// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Captura com rolagem: a região escolhida é fotografada várias vezes por segundo enquanto o utilizador rola a
//! janela como quiser (para qualquer lado, voltando atrás se quiser); as capturas vão sendo juntas numa só imagem
//! (`toth_core::scroll`). Uma moldura azul mostra a região e uma barra mostra o tamanho já juntado, com pausa,
//! «Concluir» e «Cancelar». O Toth nunca rola a janela nem lhe toca. Segue `ScrollCapture.swift`.

use crate::capture::PixelRect;
use crate::{AppState, shots};
use image::RgbaImage;
use serde::Serialize;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, PhysicalSize, State, WebviewUrl, WebviewWindowBuilder};
use toth_core::scroll::{MosaicStitcher, PixelFrame, StitchResult};

const FRAME_LABEL: &str = "scroll-frame";
const HUD_LABEL: &str = "scroll-hud";
/// Intervalo entre capturas (30 por segundo no máximo, como no Mac).
const INTERVAL: Duration = Duration::from_millis(33);
/// Espessura da moldura, em pontos: ocupa a faixa logo por fora da região, nunca entra na captura.
const FRAME_BORDER: f64 = 3.0;
/// Tamanho da barra, em pontos; mais alta quando pergunta o que fazer por nada se ter juntado.
const HUD_SIZE: (f64, f64) = (520.0, 64.0);
const HUD_QUESTION_HEIGHT: f64 = 132.0;
/// Falhas seguidas de alinhamento a partir das quais se avisa para rolar mais devagar.
const FAILURES_TO_WARN: u32 = 3;
/// Capturas juntas abaixo das quais não há imagem de rolagem (só a captura simples).
const MIN_ACCEPTED: usize = 2;

#[derive(Clone, Copy, Serialize, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Health {
    #[default]
    Ok,
    /// Não foi possível alinhar as últimas capturas (rolou-se depressa demais ou o conteúdo mudou).
    TooFast,
    /// A imagem atingiu o tamanho máximo.
    Limit,
}

/// O estado da sessão, como a barra o mostra.
#[derive(Clone, Serialize, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct ScrollStatus {
    width: usize,
    height: usize,
    /// Capturas que já entraram na imagem.
    frames: usize,
    health: Health,
    paused: bool,
    /// Concluiu-se sem nada juntado: a barra pergunta o que fazer. `true` se houve capturas que não alinharam.
    single: Option<bool>,
    #[serde(skip)]
    failures: u32,
    #[serde(skip)]
    failed_total: u32,
}

impl ScrollStatus {
    /// Regista o que a colagem disse da última captura. Devolve `true` se o que a barra mostra mudou.
    fn track(&mut self, result: StitchResult, stitcher: &MosaicStitcher) -> bool {
        let before = self.clone();
        match result {
            StitchResult::Moved { .. } => {
                self.failures = 0;
                self.health = Health::Ok;
            }
            StitchResult::Failed => {
                self.failed_total += 1;
                self.failures += 1;
                if self.failures >= FAILURES_TO_WARN {
                    self.health = Health::TooFast;
                }
            }
            StitchResult::Limit => self.health = Health::Limit,
            StitchResult::Unchanged | StitchResult::First => {}
        }
        let (w, h) = stitcher.size();
        self.width = w;
        self.height = h;
        self.frames = stitcher.accepted();
        (self.width, self.height, self.frames, self.health) != (before.width, before.height, before.frames, before.health)
    }
}

/// Uma sessão de rolagem a decorrer.
pub struct ScrollRun {
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    stitcher: Arc<Mutex<MosaicStitcher>>,
    status: Arc<Mutex<ScrollStatus>>,
    worker: Option<std::thread::JoinHandle<()>>,
    /// Canto do ecrã no ambiente de trabalho e a região dentro dele, em píxeis físicos.
    origin: (i32, i32),
    rect: PixelRect,
    scale: f64,
    restore_main: bool,
}

fn to_frame(image: RgbaImage) -> PixelFrame {
    let (w, h) = (image.width() as usize, image.height() as usize);
    PixelFrame::new(w, h, image.into_raw())
}

fn emit_status(app: &AppHandle, status: &Arc<Mutex<ScrollStatus>>) {
    let _ = app.emit_to(HUD_LABEL, "scroll-status", status.lock().unwrap().clone());
}

/// Onde fica a barra (canto superior esquerdo, píxeis do ecrã): centrada na região; por cima dela, a 12 pt; se
/// não couber, por baixo; se também não, perto do topo do ecrã.
#[cfg(test)]
fn hud_position(rect: PixelRect, screen: (i32, i32), size: (i32, i32), scale: f64) -> (i32, i32) {
    shots::bar_position(rect, PixelRect { x: 0, y: 0, width: screen.0, height: screen.1 }, size, scale)
}

/// Fotografa a região em ciclo e entrega cada captura à colagem, até mandarem parar.
fn spawn_worker(app: &AppHandle, run: &ScrollRun) -> std::thread::JoinHandle<()> {
    let (stop, paused, stitcher, status, app) = (run.stop.clone(), run.paused.clone(), run.stitcher.clone(), run.status.clone(), app.clone());
    let (origin, rect, scale) = (run.origin, run.rect, run.scale);
    std::thread::spawn(move || {
        // (no Mac o canto do ecrã vem em pontos e a área em píxeis: o ponto dentro do ecrã tem de ir em pontos)
        let inside = if cfg!(target_os = "macos") { (origin.0 + (rect.x as f64 / scale) as i32, origin.1 + (rect.y as f64 / scale) as i32) } else { (origin.0 + rect.x, origin.1 + rect.y) };
        let Ok(monitor) = xcap::Monitor::from_point(inside.0, inside.1) else {
            let _ = app.emit_to("main", "capture-error", "não foi possível encontrar o ecrã da rolagem");
            return;
        };
        // (dá tempo à moldura e à barra para aparecerem antes da primeira captura ao vivo)
        std::thread::sleep(Duration::from_millis(150));
        let mut failures = 0u32;
        while !stop.load(Ordering::SeqCst) {
            let began = Instant::now();
            // em pausa as capturas continuam a chegar mas são deitadas fora
            if !paused.load(Ordering::SeqCst) {
                let grabbed = crate::capture::grab_region(&monitor, rect, scale);
                // (uma captura que falha sempre não pode passar em silêncio: ao fim de um segundo diz-se porquê)
                match &grabbed {
                    Ok(_) => failures = 0,
                    Err(error) => {
                        failures += 1;
                        if failures == 30 {
                            shots::trace(&format!("rolagem: {error}"));
                            let _ = app.emit_to("main", "capture-error", format!("A captura com rolagem não está a conseguir ler o ecrã: {error}"));
                        }
                    }
                }
                if let Ok(image) = grabbed {
                    let (changed, limit) = {
                        let mut s = stitcher.lock().unwrap();
                        let r = s.add(to_frame(image));
                        let mut st = status.lock().unwrap();
                        (st.track(r, &s), st.health == Health::Limit)
                    };
                    if changed {
                        emit_status(&app, &status);
                    }
                    if limit {
                        // tamanho máximo: conclui sozinha com o que há
                        scroll_finish(app.clone());
                        break;
                    }
                }
            }
            std::thread::sleep(INTERVAL.saturating_sub(began.elapsed()));
        }
    })
}

/// Começa a sessão: `rect` em píxeis físicos do ecrã que começa em `origin` e mede `screen`; `first` é essa área no
/// ecrã congelado (a primeira captura, ainda sem moldura nem barra por cima).
pub fn start(app: &AppHandle, origin: (i32, i32), screen: (u32, u32), rect: PixelRect, first: RgbaImage, scale: f64, restore_main: bool) -> Result<(), String> {
    let stitcher = Arc::new(Mutex::new(MosaicStitcher::new()));
    let status = Arc::new(Mutex::new(ScrollStatus::default()));
    {
        let mut s = stitcher.lock().unwrap();
        let r = s.add(to_frame(first));
        status.lock().unwrap().track(r, &s);
    }
    let run = ScrollRun {
        stop: Arc::new(AtomicBool::new(false)),
        paused: Arc::new(AtomicBool::new(false)),
        stitcher,
        status,
        worker: None,
        origin,
        rect,
        scale,
        restore_main,
    };
    // (a sessão existe antes das janelas: a barra pergunta por ela assim que abre)
    *app.state::<AppState>().scroll.lock().unwrap() = Some(run);
    if let Err(message) = open_windows(app, origin, screen, rect, scale) {
        end(app);
        return Err(message);
    }
    if let Some(run) = app.state::<AppState>().scroll.lock().unwrap().as_mut() {
        run.worker = Some(spawn_worker(app, run));
    }
    Ok(())
}

/// Abre a moldura e a barra da sessão.
fn open_windows(app: &AppHandle, origin: (i32, i32), screen: (u32, u32), rect: PixelRect, scale: f64) -> Result<(), String> {
    // (a seleção acabou de fechar: ver `wait_closed`)
    shots::wait_closed(app, &shots::CAPTURE_WINDOWS);
    // a moldura: uma janela transparente à volta da região, que deixa passar os cliques e não entra nas capturas
    let pad = (FRAME_BORDER * scale).round() as i32;
    let frame = WebviewWindowBuilder::new(app, FRAME_LABEL, WebviewUrl::App("scrollframe.html".into()))
        .title("Toth Preview")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .content_protected(true)
        .visible(false)
        .build()
        .map_err(|e| format!("não foi possível abrir a moldura da rolagem: {e}"))?;
    let _ = frame.set_ignore_cursor_events(true);
    shots::place(&frame, origin, (rect.x - pad, rect.y - pad), (rect.width + 2 * pad, rect.height + 2 * pad), scale);
    let _ = frame.show();

    // a barra: não fica com o teclado (a janela que se rola continua com o foco) nem entra nas capturas
    let size = ((HUD_SIZE.0 * scale).round() as i32, (HUD_SIZE.1 * scale).round() as i32);
    // (dentro da zona útil do ecrã: nunca atrás da Dock nem da barra de menus)
    let (hx, hy) = shots::bar_position(rect, shots::work_area(origin, screen, scale), size, scale);
    let hud = WebviewWindowBuilder::new(app, HUD_LABEL, WebviewUrl::App("scrollhud.html".into()))
        .title("Toth Preview")
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        // (macOS: sem isto o primeiro clique só ativava a janela e perdia-se)
        .accept_first_mouse(true)
        .content_protected(true)
        .visible(false)
        .build()
        .map_err(|e| format!("não foi possível abrir a barra da rolagem: {e}"))?;
    shots::place(&hud, origin, (hx, hy), size, scale);
    shots::raise(&frame);
    shots::raise(&hud);
    let _ = hud.show();
    Ok(())
}

/// Para as capturas (a sessão continua aberta, com a moldura e a barra).
fn stop_worker(run: &mut ScrollRun) {
    run.stop.store(true, Ordering::SeqCst);
    if let Some(worker) = run.worker.take() {
        // (quando é a própria captura a concluir, por ter chegado ao tamanho máximo, não espera por si mesma)
        if worker.thread().id() != std::thread::current().id() {
            let _ = worker.join();
        }
    }
}

/// Fecha a sessão: para as capturas e tira a moldura e a barra.
fn end(app: &AppHandle) -> Option<ScrollRun> {
    let mut run = app.state::<AppState>().scroll.lock().unwrap().take()?;
    stop_worker(&mut run);
    for label in [FRAME_LABEL, HUD_LABEL] {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.destroy();
        }
    }
    shots::set_busy(false);
    Some(run)
}

fn result_image(run: &ScrollRun) -> Option<RgbaImage> {
    let frame = run.stitcher.lock().unwrap().result()?;
    RgbaImage::from_raw(frame.width as u32, frame.height as u32, frame.rgba)
}

/// A imagem segue o caminho de qualquer captura: guardar, copiar e abrir no editor.
fn deliver(app: &AppHandle, run: ScrollRun) {
    let outcome = match result_image(&run) {
        Some(image) => shots::finish(app, &image, false),
        None => Err("a rolagem não produziu nenhuma imagem".to_string()),
    };
    if let Err(message) = outcome {
        shots::show_main(app);
        let _ = app.emit_to("main", "capture-error", message);
    }
}

#[tauri::command]
pub fn scroll_status(state: State<AppState>) -> Result<ScrollStatus, String> {
    let guard = state.scroll.lock().unwrap();
    Ok(guard.as_ref().ok_or("não há rolagem em curso")?.status.lock().unwrap().clone())
}

#[tauri::command]
pub fn scroll_pause(paused: bool, app: AppHandle, state: State<AppState>) {
    if let Some(run) = state.scroll.lock().unwrap().as_ref() {
        run.paused.store(paused, Ordering::SeqCst);
        run.status.lock().unwrap().paused = paused;
        emit_status(&app, &run.status);
    }
}

/// «Concluir»: com pelo menos duas capturas juntas, a imagem está feita. Com menos, nada se juntou: a barra
/// pergunta se é para tentar de novo, guardar só a captura simples ou cancelar.
#[tauri::command]
pub fn scroll_finish(app: AppHandle) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        let enough = {
            let mut guard = state.scroll.lock().unwrap();
            let Some(run) = guard.as_mut() else { return };
            if run.status.lock().unwrap().single.is_some() {
                return;
            }
            stop_worker(run);
            let mut status = run.status.lock().unwrap();
            let enough = status.frames >= MIN_ACCEPTED;
            if !enough {
                status.single = Some(status.failed_total > 0);
                status.paused = false;
                if let Some(hud) = app.get_webview_window(HUD_LABEL) {
                    let size = PhysicalSize::new((HUD_SIZE.0 * run.scale).round() as u32, (HUD_QUESTION_HEIGHT * run.scale).round() as u32);
                    let _ = hud.set_size(size);
                }
            }
            enough
        };
        if enough {
            if let Some(run) = end(&app) {
                deliver(&app, run);
            }
        } else if let Some(run) = state.scroll.lock().unwrap().as_ref() {
            emit_status(&app, &run.status);
        }
    });
}

/// «Tentar de novo»: recomeça na mesma área, sem a captura inicial (o ecrã já mudou desde então).
#[tauri::command]
pub fn scroll_retry(app: AppHandle, state: State<AppState>) {
    let mut guard = state.scroll.lock().unwrap();
    let Some(run) = guard.as_mut() else { return };
    stop_worker(run);
    *run.stitcher.lock().unwrap() = MosaicStitcher::new();
    *run.status.lock().unwrap() = ScrollStatus::default();
    run.stop = Arc::new(AtomicBool::new(false));
    run.paused.store(false, Ordering::SeqCst);
    if let Some(hud) = app.get_webview_window(HUD_LABEL) {
        let _ = hud.set_size(PhysicalSize::new((HUD_SIZE.0 * run.scale).round() as u32, (HUD_SIZE.1 * run.scale).round() as u32));
    }
    run.worker = Some(spawn_worker(&app, run));
    emit_status(&app, &run.status);
}

/// «Guardar captura simples»: fica só a imagem da região, sem rolagem.
#[tauri::command]
pub fn scroll_save_single(app: AppHandle) {
    std::thread::spawn(move || {
        if let Some(run) = end(&app) {
            deliver(&app, run);
        }
    });
}

#[tauri::command]
pub fn scroll_cancel(app: AppHandle) {
    std::thread::spawn(move || {
        if let Some(run) = end(&app) {
            if run.restore_main {
                shots::show_main(&app);
            }
            let _ = app.emit_to("main", "capture-cancelled", ());
        }
    });
}

/// Autoteste: abre uma janela com uma página que rola sozinha, numa posição conhecida (em pontos do ecrã).
#[tauri::command]
pub fn open_scroll_test(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    if !state.startup.testing() {
        return Err("só nos autotestes".into());
    }
    let app2 = app.clone();
    std::thread::spawn(move || {
        let _ = WebviewWindowBuilder::new(&app2, "scroll-test", WebviewUrl::App("scrolltest.html".into()))
            .title("Toth: página de teste da rolagem")
            .decorations(false)
            .resizable(false)
            .always_on_top(true)
            .position(60.0, 60.0)
            .inner_size(700.0, 600.0)
            .build();
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use toth_core::scroll::ScrollTestPage;

    #[test]
    fn status_follows_the_stitcher_and_warns_after_three_failures_in_a_row() {
        let page = ScrollTestPage::new(400, 2800, 7);
        let other = ScrollTestPage::new(400, 2800, 99);
        let mut s = MosaicStitcher::new();
        let mut status = ScrollStatus::default();
        let mut step = |frame: PixelFrame, status: &mut ScrollStatus| {
            let r = s.add(frame);
            status.track(r, &s)
        };
        assert!(step(page.window(0, 0, 400, 500, 0, 0, 0), &mut status));
        assert_eq!((status.width, status.height, status.frames), (400, 500, 0));
        assert!(!step(page.window(0, 0, 400, 500, 0, 0, 0), &mut status), "parado: nada muda");
        assert!(step(page.window(0, 140, 400, 500, 0, 0, 0), &mut status));
        assert_eq!((status.height, status.frames, status.health), (640, 1, Health::Ok));
        // conteúdo sem nada em comum: só avisa à terceira falha seguida
        for i in 0..3 {
            step(other.window(0, 900 + i * 200, 400, 500, 0, 0, 0), &mut status);
            assert_eq!(status.health == Health::TooFast, i == 2, "falha {i}");
        }
        assert_eq!(status.failed_total, 3);
        // voltar ao sítio retoma e apaga o aviso
        assert!(step(page.window(0, 280, 400, 500, 0, 0, 0), &mut status));
        assert_eq!((status.height, status.frames, status.health), (780, 2, Health::Ok));
    }

    #[test]
    fn the_bar_sits_above_the_region_or_wherever_it_fits() {
        let screen = (2000, 1200);
        let size = (520, 64);
        let region = |y: i32, height: i32| PixelRect { x: 600, y, width: 800, height };
        assert_eq!(hud_position(region(300, 400), screen, size, 1.0), (740, 300 - 12 - 64), "por cima, centrada");
        assert_eq!(hud_position(region(20, 400), screen, size, 1.0), (740, 20 + 400 + 12), "sem espaço em cima: por baixo");
        assert_eq!(hud_position(region(20, 1170), screen, size, 1.0), (740, 40), "sem espaço: perto do topo");
        let left = PixelRect { x: 0, y: 300, width: 100, height: 400 };
        assert_eq!(hud_position(left, screen, size, 1.0).0, 8, "não sai do ecrã");
    }
}
