// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Gravação de vídeo do ecrã, da área escolhida até ao pacote guardado na pasta das capturas. Uma moldura vermelha
//! mostra a área e uma barra só com ícones manda: gravar · pausar/retomar · parar · áudio do sistema · microfone ·
//! cancelar. Nem a moldura nem a barra entram na gravação. Segue `VideoCapture.swift`.
//!
//! O vídeo fica num pacote `Toth_aaaa-mm-dd_hh.mm.ss.tothvideo` (uma pasta com `video.mp4` lá dentro), como no Mac.
//! Grava-se no Windows e no macOS: muda só a camada de baixo (`screenrec`, `audiorec`, `mp4`).

use crate::capture::PixelRect;
use crate::{AppState, shots};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
#[cfg(not(target_os = "macos"))]
use tauri::PhysicalSize;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

const FRAME_LABEL: &str = "video-frame";
const HUD_LABEL: &str = "video-hud";
/// Espessura da moldura, em pontos: fica logo por fora da área, nunca entra na gravação.
const FRAME_BORDER: f64 = 3.0;
/// Tamanho da barra, em pontos; mais alta quando tem um aviso para mostrar.
const HUD_SIZE: (f64, f64) = (384.0, 52.0);
/// Quanto a barra cresce para mostrar um aviso, e por cada microfone da lista (mais uma margem).
const HUD_MESSAGE_EXTRA: f64 = 60.0;
const HUD_MENU_ROW: f64 = 30.0;
const HUD_MENU_MARGIN: f64 = 10.0;
pub const PACKAGE_EXTENSION: &str = "tothvideo";
/// Nome do vídeo dentro do pacote (a extensão é a do ficheiro original).
pub const INNER_NAME: &str = "video";
pub const VIDEO_EXTENSIONS: [&str; 3] = ["mp4", "mov", "m4v"];
/// A miniatura do vídeo, dentro do pacote.
pub const POSTER_FILE: &str = "preview.png";
/// O que se sabe do vídeo (duração e tamanho), dentro do pacote, para a biblioteca não ter de abrir o vídeo.
const INFO_FILE: &str = "info.json";
/// Largura máxima da miniatura, em píxeis.
const POSTER_WIDTH: u32 = 640;

#[derive(Clone, Copy, Debug, PartialEq, Serialize, serde::Deserialize)]
pub struct VideoInfo {
    pub seconds: f64,
    pub width: u32,
    pub height: u32,
}

pub fn read_info(package: &Path) -> Option<VideoInfo> {
    serde_json::from_slice(&std::fs::read(package.join(INFO_FILE)).ok()?).ok()
}

/// Guarda no pacote o que se sabe do vídeo e a sua miniatura (`poster`: uma imagem BGRA do tamanho do vídeo).
pub fn write_extras(package: &Path, info: VideoInfo, poster: Option<Vec<u8>>) {
    if let Ok(data) = serde_json::to_vec(&info) {
        let _ = std::fs::write(package.join(INFO_FILE), data);
    }
    let Some(mut pixels) = poster else { return };
    pixels.chunks_exact_mut(4).for_each(|p| {
        p.swap(0, 2);
        p[3] = 255;
    });
    if let Some(image) = image::RgbaImage::from_raw(info.width, info.height, pixels) {
        write_poster(package, &image);
    }
}

/// Guarda a miniatura do vídeo no pacote (reduzida, se for larga).
pub fn write_poster(package: &Path, image: &image::RgbaImage) {
    let (width, height) = image.dimensions();
    if width > POSTER_WIDTH {
        let _ = image::imageops::thumbnail(image, POSTER_WIDTH, (height as u64 * POSTER_WIDTH as u64 / width as u64).max(1) as u32).save(package.join(POSTER_FILE));
    } else {
        let _ = image.save(package.join(POSTER_FILE));
    }
}

#[derive(Clone, Copy, Serialize, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    #[default]
    Ready,
    /// Carregou-se em «Gravar» e o sistema ainda está a preparar o ecrã e o som.
    Starting,
    Recording,
    Paused,
    Finishing,
}

/// O estado da gravação, como a barra o mostra.
#[derive(Clone, Serialize, Default, PartialEq, Debug)]
#[serde(rename_all = "camelCase")]
pub struct VideoStatus {
    phase: Phase,
    seconds: f64,
    system: bool,
    microphone: bool,
    /// O nome do microfone que o sistema tem escolhido (o que se grava), onde se consegue saber.
    microphone_name: Option<String>,
    /// Um aviso para mostrar na barra (por exemplo, o microfone não ligou).
    message: Option<String>,
    /// O erro técnico que deu origem ao aviso (mostra-se a seguir, entre parênteses).
    detail: Option<String>,
}

/// Uma gravação: da barra à vista até ao ficheiro guardado.
pub struct VideoRun {
    status: Arc<Mutex<VideoStatus>>,
    /// Canto do ecrã no ambiente de trabalho e a área dentro dele, em píxeis físicos.
    origin: (i32, i32),
    rect: PixelRect,
    scale: f64,
    /// A janela a gravar sozinha (em vez da área do ecrã).
    window: Option<u32>,
    restore_main: bool,
    temp: PathBuf,
    ticking: Arc<AtomicBool>,
    /// Quantos microfones a lista aberta na barra está a mostrar (0: fechada).
    menu_rows: usize,
    /// O volume do microfone enquanto não se grava (de 0 a 1, em bits de `f32`): para o medidor da barra.
    level: Arc<std::sync::atomic::AtomicU32>,
    /// A escuta do microfone antes de gravar, só para o medidor.
    #[cfg(video)]
    monitor: Option<crate::audiorec::AudioCapture>,
    #[cfg(video)]
    recorder: Option<crate::recorder::Recorder>,
}

impl VideoRun {
    /// (diagnóstico) O estado da gravação por extenso.
    pub fn status_text(&self) -> String {
        format!("{:?}", self.status.lock().unwrap())
    }
}

/// O vídeo de dentro de um pacote (`None` se não o tiver).
pub fn media_file(package: &Path) -> Option<PathBuf> {
    let entries = std::fs::read_dir(package).ok()?;
    entries.filter_map(|e| e.ok().map(|e| e.path())).find(|p| {
        p.file_stem().is_some_and(|s| s == INNER_NAME) && p.extension().is_some_and(|x| VIDEO_EXTENSIONS.iter().any(|v| x.eq_ignore_ascii_case(v)))
    })
}

pub fn is_package(path: &Path) -> bool {
    path.extension().is_some_and(|x| x.eq_ignore_ascii_case(PACKAGE_EXTENSION))
}

/// Cria um pacote novo em `folder` com o vídeo `video` lá dentro (movido). `name`: nome do pacote sem extensão; se
/// já existir, leva `_2`, `_3`…
pub fn make_package(folder: &Path, video: &Path, name: &str) -> Result<PathBuf, String> {
    let failed = |e: std::io::Error| format!("Não foi possível guardar o vídeo: {e}");
    std::fs::create_dir_all(folder).map_err(failed)?;
    let mut package = folder.join(format!("{name}.{PACKAGE_EXTENSION}"));
    let mut n = 2;
    while package.exists() {
        package = folder.join(format!("{name}_{n}.{PACKAGE_EXTENSION}"));
        n += 1;
    }
    std::fs::create_dir(&package).map_err(failed)?;
    let extension = video.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_else(|| "mp4".into());
    let inner = package.join(format!("{INNER_NAME}.{extension}"));
    // (mover falha entre discos diferentes: nesse caso copia e apaga)
    let moved = std::fs::rename(video, &inner).or_else(|_| std::fs::copy(video, &inner).map(|_| ()).and_then(|_| std::fs::remove_file(video)));
    if let Err(e) = moved {
        let _ = std::fs::remove_dir_all(&package);
        return Err(failed(e));
    }
    Ok(package)
}

fn emit_status(app: &AppHandle, status: &Arc<Mutex<VideoStatus>>) {
    let _ = app.emit_to(HUD_LABEL, "video-status", status.lock().unwrap().clone());
}

/// Acerta a altura da barra ao que ela mostra: a linha dos botões, o aviso (se houver) e a lista de microfones.
fn layout_hud(app: &AppHandle, run: &VideoRun) {
    let with_message = run.status.lock().unwrap().message.is_some();
    let menu = if run.menu_rows > 0 { run.menu_rows as f64 * HUD_MENU_ROW + HUD_MENU_MARGIN } else { 0.0 };
    let height = HUD_SIZE.1 + if with_message { HUD_MESSAGE_EXTRA } else { 0.0 } + menu;
    if let Some(hud) = app.get_webview_window(HUD_LABEL) {
        #[cfg(target_os = "macos")]
        let _ = hud.set_size(tauri::LogicalSize::new(HUD_SIZE.0, height));
        #[cfg(not(target_os = "macos"))]
        let _ = hud.set_size(PhysicalSize::new((HUD_SIZE.0 * run.scale).round() as u32, (height * run.scale).round() as u32));
    }
}

/// Mostra (ou tira) um aviso na barra: o texto e, se houver, o erro técnico.
fn set_message(app: &AppHandle, run: &VideoRun, message: Option<(String, String)>) {
    {
        let mut s = run.status.lock().unwrap();
        s.detail = message.as_ref().map(|m| m.1.clone()).filter(|d| !d.is_empty());
        s.message = message.map(|m| m.0);
    }
    layout_hud(app, run);
    emit_status(app, &run.status);
}

/// Onde fica a barra (canto superior esquerdo, píxeis do ecrã): centrada na área; por cima dela, a 12 pt; se não
/// couber, por baixo; se também não, perto do topo do ecrã.
#[cfg(test)]
fn hud_position(rect: PixelRect, screen: (i32, i32), size: (i32, i32), scale: f64) -> (i32, i32) {
    shots::bar_position(rect, PixelRect { x: 0, y: 0, width: screen.0, height: screen.1 }, size, scale)
}

/// Abre a moldura e a barra sobre a área escolhida: `rect` em píxeis físicos do ecrã que começa em `origin` e mede
/// `screen`. A gravação só começa quando se carrega em «Gravar».
pub fn start(app: &AppHandle, origin: (i32, i32), screen: (u32, u32), rect: PixelRect, window: Option<u32>, scale: f64, restore_main: bool) -> Result<(), String> {
    if cfg!(not(video)) {
        return Err("A gravação de vídeo ainda não está disponível nesta versão para este sistema.".into());
    }
    let state = app.state::<AppState>();
    let (system, microphone) = {
        let s = state.settings.lock().unwrap();
        #[cfg(target_os = "macos")]
        crate::audiorec::set_microphone(s.video_microphone_id.clone());
        (s.video_system_audio, s.video_microphone)
    };
    let status = Arc::new(Mutex::new(VideoStatus { system, microphone, microphone_name: microphone_name(), ..VideoStatus::default() }));
    let temp = std::env::temp_dir().join(format!("toth-gravacao-{}-{}.mp4", std::process::id(), chrono::Local::now().format("%H%M%S%3f")));

    // (a sessão existe antes das janelas: a barra pergunta por ela assim que abre)
    *state.video.lock().unwrap() = Some(VideoRun {
        status,
        origin,
        rect,
        scale,
        window,
        restore_main,
        temp,
        ticking: Arc::new(AtomicBool::new(false)),
        menu_rows: 0,
        level: Arc::new(std::sync::atomic::AtomicU32::new(0)),
        #[cfg(video)]
        monitor: None,
        #[cfg(video)]
        recorder: None,
    });
    if let Err(message) = open_windows(app, origin, screen, rect, scale) {
        end(app);
        return Err(message);
    }
    // enquanto a gravação não começa, Esc desiste dela
    shots::watch_escape(app, true);
    // o medidor do microfone: escuta-o já (se estiver ligado) e manda o volume à barra várias vezes por segundo
    listen_to_microphone(app);
    let meter = app.clone();
    std::thread::spawn(move || {
        loop {
            std::thread::sleep(std::time::Duration::from_millis(80));
            let state = meter.state::<AppState>();
            let level = {
                let guard = state.video.lock().unwrap();
                let Some(run) = guard.as_ref() else { return };
                #[cfg(video)]
                let recording = run.recorder.as_ref().map(|r| r.progress().microphone_level);
                #[cfg(not(video))]
                let recording: Option<f32> = None;
                recording.unwrap_or_else(|| {
                    // (o que a escuta deixou, a descer devagar entre blocos)
                    let now = f32::from_bits(run.level.load(Ordering::Relaxed));
                    run.level.store((now * 0.8).to_bits(), Ordering::Relaxed);
                    now
                })
            };
            let _ = meter.emit_to(HUD_LABEL, "video-level", level);
        }
    });
    Ok(())
}

/// Abre a moldura e a barra da gravação.
fn open_windows(app: &AppHandle, origin: (i32, i32), screen: (u32, u32), rect: PixelRect, scale: f64) -> Result<(), String> {
    // (a seleção acabou de fechar: ver `wait_closed`)
    shots::wait_closed(app, &shots::CAPTURE_WINDOWS);
    // (só para testes da versão de desenvolvimento: com TOTH_HUD_VISIVEL a moldura e a barra deixam-se capturar)
    let protect = !(cfg!(debug_assertions) && std::env::var_os("TOTH_HUD_VISIVEL").is_some());
    // a moldura: uma janela transparente à volta da área, que deixa passar os cliques e não entra na gravação
    let pad = (FRAME_BORDER * scale).round() as i32;
    let frame = WebviewWindowBuilder::new(app, FRAME_LABEL, WebviewUrl::App("videoframe.html".into()))
        .title("Toth Preview")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .content_protected(protect)
        .visible(false)
        .build()
        .map_err(|e| format!("não foi possível abrir a moldura da gravação: {e}"))?;
    let _ = frame.set_ignore_cursor_events(true);
    shots::place(&frame, origin, (rect.x - pad, rect.y - pad), (rect.width + 2 * pad, rect.height + 2 * pad), scale);
    let _ = frame.show();

    // a barra: nunca fica com o teclado (a janela que se grava continua ativa) nem entra na gravação
    let size = ((HUD_SIZE.0 * scale).round() as i32, (HUD_SIZE.1 * scale).round() as i32);
    // (dentro da zona útil do ecrã: nunca atrás da Dock, esteja ela em baixo ou de lado, nem da barra de menus)
    let (hx, hy) = shots::bar_position(rect, shots::work_area(origin, screen, scale), size, scale);
    let hud = WebviewWindowBuilder::new(app, HUD_LABEL, WebviewUrl::App("videohud.html".into()))
        .title("Toth Preview")
        .decorations(false)
        .resizable(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .focused(false)
        .focusable(false)
        // (macOS: sem isto o primeiro clique só ativava a janela e perdia-se)
        .accept_first_mouse(true)
        .content_protected(protect)
        .visible(false)
        .build()
        .map_err(|e| format!("não foi possível abrir a barra da gravação: {e}"))?;
    shots::place(&hud, origin, (hx, hy), size, scale);
    shots::raise(&frame);
    shots::raise(&hud);
    let _ = hud.show();
    Ok(())
}

/// Fecha a sessão: tira a moldura e a barra.
fn end(app: &AppHandle) -> Option<VideoRun> {
    shots::watch_escape(app, false);
    let run = app.state::<AppState>().video.lock().unwrap().take()?;
    run.ticking.store(false, Ordering::SeqCst);
    for label in [FRAME_LABEL, HUD_LABEL] {
        if let Some(w) = app.get_webview_window(label) {
            let _ = w.destroy();
        }
    }
    shots::set_busy(false);
    Some(run)
}

fn save_audio_choice(app: &AppHandle, system: bool, microphone: bool) {
    let state = app.state::<AppState>();
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.video_system_audio = system;
        s.video_microphone = microphone;
        s.clone()
    };
    if let Ok(path) = crate::desk::settings_path(app) {
        let _ = snapshot.save(&path);
    }
}

#[cfg(video)]
fn microphone_denied(error: &str) -> (String, String) {
    ("O microfone não ligou. Confirme que há um microfone e que o Windows deixa as aplicações usá-lo (Definições › Privacidade e segurança › Microfone). O vídeo grava sem microfone.".into(), error.to_string())
}

/// O microfone que se vai gravar: o escolhido na barra, ou o que o sistema tem como entrada.
fn microphone_name() -> Option<String> {
    #[cfg(target_os = "macos")]
    return crate::audiorec::microphone_name();
    #[cfg(not(target_os = "macos"))]
    None
}

/// Liga (ou desliga, se o microfone não está ligado ou já se está a gravar) a escuta do microfone que alimenta o
/// medidor da barra antes de gravar. Abrir um microfone pode demorar (uns auriculares sem fios mudam de modo): faz-se
/// numa linha de execução à parte, para a barra não ficar presa.
fn listen_to_microphone(app: &AppHandle) {
    #[cfg(target_os = "macos")]
    {
        let app = app.clone();
        std::thread::spawn(move || {
            let state = app.state::<AppState>();
            let (wanted, level) = {
                let mut guard = state.video.lock().unwrap();
                let Some(run) = guard.as_mut() else { return };
                run.monitor = None;
                let s = run.status.lock().unwrap();
                (s.microphone && s.phase == Phase::Ready, run.level.clone())
            };
            level.store(0, Ordering::Relaxed);
            // (só com a permissão já dada: o pedido ao utilizador faz-se pela lista de permissões ou ao gravar)
            // SAFETY: função do sistema sem argumentos, que só lê o estado da permissão.
            if !wanted || unsafe { crate::ffi::tm_microphone_status() } != 1 {
                return;
            }
            let heard = level.clone();
            let Ok(capture) = crate::audiorec::start(toth_core::audio::AudioSource::Microphone, move |samples, _| {
                let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                if peak > f32::from_bits(heard.load(Ordering::Relaxed)) {
                    heard.store(peak.to_bits(), Ordering::Relaxed);
                }
            }) else {
                return;
            };
            let mut guard = state.video.lock().unwrap();
            // (entretanto pode ter-se começado a gravar, ou fechado a barra: aí a escuta já não serve)
            if let Some(run) = guard.as_mut() {
                let still = {
                    let s = run.status.lock().unwrap();
                    s.microphone && s.phase == Phase::Ready
                };
                if still {
                    run.monitor = Some(capture);
                }
            }
        });
    }
    let _ = app;
}

/// Um microfone da lista da barra.
#[derive(Serialize)]
pub struct MicrophoneView {
    id: String,
    name: String,
    selected: bool,
}

/// Os microfones que há (para a lista da barra), com o que está em uso marcado. Vazia onde não se pode escolher.
#[tauri::command]
pub fn video_microphones(state: State<AppState>) -> Vec<MicrophoneView> {
    #[cfg(target_os = "macos")]
    {
        let chosen = state.settings.lock().unwrap().video_microphone_id.clone();
        let current = microphone_name();
        let list = crate::audiorec::microphones();
        // (marca-se o escolhido; sem escolha, ou se o escolhido já não existe, o que o sistema está a usar)
        let by_id = chosen.as_ref().is_some_and(|id| list.iter().any(|m| &m.0 == id));
        return list.into_iter().map(|(id, name)| MicrophoneView { selected: if by_id { chosen.as_deref() == Some(id.as_str()) } else { current.as_deref() == Some(name.as_str()) }, id, name }).collect();
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = state;
        Vec::new()
    }
}

/// Abre ou fecha a lista de microfones da barra (que cresce para a mostrar).
#[tauri::command(async)]
pub fn video_microphone_menu(rows: usize, app: AppHandle, state: State<AppState>) {
    let mut guard = state.video.lock().unwrap();
    if let Some(run) = guard.as_mut() {
        run.menu_rows = rows.min(12);
        layout_hud(&app, run);
    }
}

/// Escolhe o microfone a gravar (fica guardado para as gravações seguintes) e liga-o. A meio de uma gravação a
/// troca faz-se logo.
#[tauri::command]
pub fn video_microphone_select(id: String, app: AppHandle) {
    #[cfg(target_os = "macos")]
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        crate::audiorec::set_microphone(Some(id.clone()));
        let (system_on, recording) = {
            let mut guard = state.video.lock().unwrap();
            let Some(run) = guard.as_mut() else { return };
            if run.status.lock().unwrap().phase == Phase::Starting {
                return;
            }
            run.menu_rows = 0;
            let mut message = None;
            if let Some(recorder) = run.recorder.as_mut() {
                // (desliga e volta a ligar: a fonte passa a ser o microfone novo)
                let _ = recorder.set_enabled(toth_core::audio::AudioSource::Microphone, false);
                if let Err(error) = recorder.set_enabled(toth_core::audio::AudioSource::Microphone, true) {
                    message = Some(microphone_denied(&error));
                }
            }
            let system_on = {
                let mut s = run.status.lock().unwrap();
                s.microphone = message.is_none();
                s.microphone_name = microphone_name();
                s.system
            };
            set_message(&app, run, message);
            (system_on, run.recorder.is_some())
        };
        {
            let snapshot = {
                let mut s = state.settings.lock().unwrap();
                s.video_microphone_id = Some(id);
                s.video_system_audio = system_on;
                s.video_microphone = true;
                s.clone()
            };
            if let Ok(path) = crate::desk::settings_path(&app) {
                let _ = snapshot.save(&path);
            }
        }
        if !recording {
            listen_to_microphone(&app);
        }
    });
    #[cfg(not(target_os = "macos"))]
    let _ = (id, app);
}

/// O aviso de um microfone que está ligado mas não dá som nenhum.
#[cfg(video)]
const MICROPHONE_SILENT: &str = "O microfone não está a dar som. Se o portátil está fechado, o microfone interno fica desligado: escolha outro microfone nas definições de som do sistema.";

#[cfg(video)]
fn system_audio_failed(error: &str) -> (String, String) {
    ("O áudio do sistema não ligou: o vídeo grava sem ele.".into(), error.to_string())
}

#[tauri::command(async)]
pub fn video_status(state: State<AppState>) -> Result<VideoStatus, String> {
    let guard = state.video.lock().unwrap();
    Ok(guard.as_ref().ok_or("não há gravação em curso")?.status.lock().unwrap().clone())
}

/// «Gravar»: começa a gravação da área (ou da janela) com o áudio escolhido na barra.
#[tauri::command]
pub fn video_record(app: AppHandle) {
    #[cfg(video)]
    std::thread::spawn(move || {
        use crate::recorder::Recorder;
        use crate::screenrec::Target;
        use toth_core::audio::AudioSource;
        let state = app.state::<AppState>();
        let mut guard = state.video.lock().unwrap();
        let Some(run) = guard.as_mut() else { return };
        // (a barra mostra logo que o clique contou: preparar o ecrã e o som pode demorar um ou dois segundos)
        let (system, microphone) = {
            let mut s = run.status.lock().unwrap();
            if s.phase != Phase::Ready {
                return;
            }
            s.phase = Phase::Starting;
            (s.system, s.microphone)
        };
        emit_status(&app, &run.status);
        #[cfg(windows)]
        let target = match run.window {
            Some(id) => Target::Window { hwnd: id as usize as isize },
            None => Target::Region { screen_x: run.origin.0 + run.rect.x, screen_y: run.origin.1 + run.rect.y, x: run.rect.x as u32, y: run.rect.y as u32, width: run.rect.width as u32, height: run.rect.height as u32 },
        };
        // (no Mac o canto do ecrã vem em pontos e a área em píxeis desse ecrã)
        #[cfg(target_os = "macos")]
        let target = match run.window {
            Some(id) => Target::Window { id },
            None => Target::Region { screen_x: run.origin.0, screen_y: run.origin.1, x: run.rect.x as u32, y: run.rect.y as u32, width: run.rect.width as u32, height: run.rect.height as u32 },
        };
        // (a escuta do medidor dá lugar ao gravador, que passa a dar o volume)
        run.monitor = None;
        let temp = run.temp.clone();
        // (a sessão fica livre enquanto se espera: assim a barra responde e pode cancelar-se)
        drop(guard);
        let started = Recorder::start(target, temp.clone(), system, microphone);
        if started.is_ok() {
            // (a gravar, o Esc volta a ser da aplicação que se está a gravar; faz-se sem a sessão presa, porque
            // espera pela linha principal)
            shots::watch_escape(&app, false);
        }
        let mut guard = state.video.lock().unwrap();
        let Some(run) = guard.as_mut().filter(|run| run.temp == temp) else {
            // cancelou-se entretanto: o que começou deita-se fora
            drop(guard);
            if let Ok((recorder, _)) = started {
                let _ = recorder.finish(true);
            }
            let _ = std::fs::remove_file(&temp);
            return;
        };
        match started {
            Ok((recorder, problems)) => {
                run.recorder = Some(recorder);
                let mut message = None;
                {
                    let mut s = run.status.lock().unwrap();
                    s.phase = Phase::Recording;
                    // (o microfone escolhido pode ter mudado desde que a barra abriu: uns auriculares que se ligaram)
                    s.microphone_name = microphone_name();
                    for (source, error) in problems {
                        match source {
                            AudioSource::System => {
                                s.system = false;
                                message = Some(system_audio_failed(&error));
                            }
                            AudioSource::Microphone => {
                                s.microphone = false;
                                message = Some(microphone_denied(&error));
                            }
                        }
                    }
                }
                set_message(&app, run, message);
                // o tempo na barra, quatro vezes por segundo
                run.ticking.store(true, Ordering::SeqCst);
                let (ticking, app2) = (run.ticking.clone(), app.clone());
                std::thread::spawn(move || {
                    let mut warned = false;
                    while ticking.load(Ordering::SeqCst) {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        let state = app2.state::<AppState>();
                        let failure = {
                            let guard = state.video.lock().unwrap();
                            let Some(run) = guard.as_ref() else { return };
                            let Some(recorder) = run.recorder.as_ref() else { return };
                            let progress = recorder.progress();
                            // o microfone está ligado mas só dá silêncio absoluto: avisa-se uma vez (o caso típico é
                            // um portátil fechado, em que o sistema desliga o microfone interno)
                            let microphone_on = run.status.lock().unwrap().microphone;
                            if !warned && microphone_on && progress.seconds > 3.0 && progress.peaks[1] == 0.0 {
                                warned = true;
                                // (com o nome do microfone que está a ser usado, para se ver se é o esperado)
                                set_message(&app2, run, Some((MICROPHONE_SILENT.into(), microphone_name().unwrap_or_default())));
                            }
                            run.status.lock().unwrap().seconds = progress.seconds;
                            emit_status(&app2, &run.status);
                            progress.failure
                        };
                        if failure.is_some() {
                            // o ficheiro falhou (por exemplo, disco cheio): para e diz porquê
                            video_stop(app2.clone());
                            return;
                        }
                    }
                });
            }
            Err(message) => {
                run.status.lock().unwrap().phase = Phase::Ready;
                set_message(&app, run, Some((message, String::new())));
                drop(guard);
                listen_to_microphone(&app);
            }
        }
    });
    #[cfg(not(video))]
    let _ = app;
}

#[tauri::command(async)]
pub fn video_pause(app: AppHandle, state: State<AppState>) {
    #[cfg(video)]
    if let Some(run) = state.video.lock().unwrap().as_ref() {
        if let Some(recorder) = run.recorder.as_ref() {
            let mut s = run.status.lock().unwrap();
            match s.phase {
                Phase::Recording => {
                    recorder.pause();
                    s.phase = Phase::Paused;
                }
                Phase::Paused => {
                    recorder.resume();
                    s.phase = Phase::Recording;
                }
                _ => {}
            }
        }
        emit_status(&app, &run.status);
    }
    #[cfg(not(video))]
    let _ = (app, state);
}

/// Liga ou desliga o áudio do sistema (`system`) ou o microfone (`microphone`), antes ou durante a gravação. A
/// escolha fica guardada para a gravação seguinte.
#[tauri::command(async)]
pub fn video_toggle(source: String, app: AppHandle, state: State<AppState>) {
    let mut guard = state.video.lock().unwrap();
    let Some(run) = guard.as_mut() else { return };
    // (durante o arranque a barra tem estes botões apagados: a troca não chegaria ao gravador)
    if run.status.lock().unwrap().phase == Phase::Starting {
        return;
    }
    let microphone = source == "microphone";
    let wanted = {
        let s = run.status.lock().unwrap();
        !(if microphone { s.microphone } else { s.system })
    };
    #[allow(unused_mut)]
    let mut message = None;
    #[allow(unused_mut)]
    let mut on = wanted;
    #[cfg(video)]
    if let Some(recorder) = run.recorder.as_mut() {
        use toth_core::audio::AudioSource;
        let which = if microphone { AudioSource::Microphone } else { AudioSource::System };
        if let Err(error) = recorder.set_enabled(which, wanted) {
            on = false;
            message = Some(if microphone { microphone_denied(&error) } else { system_audio_failed(&error) });
        }
    }
    let (system_on, microphone_on) = {
        let mut s = run.status.lock().unwrap();
        if microphone {
            s.microphone = on;
        } else {
            s.system = on;
        }
        (s.system, s.microphone)
    };
    set_message(&app, run, message);
    drop(guard);
    save_audio_choice(&app, system_on, microphone_on);
    // (antes de gravar, o medidor acompanha: escuta o microfone quando ele se liga, larga-o quando se desliga)
    if microphone {
        listen_to_microphone(&app);
    }
}

/// «Parar»: fecha o ficheiro, guarda-o num pacote na pasta das capturas e abre-o no Toth.
#[tauri::command]
pub fn video_stop(app: AppHandle) {
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        {
            let guard = state.video.lock().unwrap();
            let Some(run) = guard.as_ref() else { return };
            let mut s = run.status.lock().unwrap();
            if !matches!(s.phase, Phase::Recording | Phase::Paused) {
                return;
            }
            s.phase = Phase::Finishing;
            drop(s);
            run.ticking.store(false, Ordering::SeqCst);
            emit_status(&app, &run.status);
        }
        let Some(run) = end(&app) else { return };
        #[cfg(video)]
        let outcome = match run.recorder {
            Some(recorder) => {
                let (width, height) = recorder.size();
                recorder.finish(false).and_then(|recorded| {
                    let package = make_package(&shots::library_folder(&app)?, &run.temp, &format!("Toth_{}", chrono::Local::now().format("%Y-%m-%d_%H.%M.%S")))?;
                    write_extras(&package, VideoInfo { seconds: recorded.seconds, width, height }, recorded.poster);
                    Ok(package)
                })
            }
            None => Err("a gravação não chegou a começar".to_string()),
        };
        #[cfg(not(video))]
        let outcome: Result<PathBuf, String> = Err("A gravação de vídeo ainda não está disponível nesta versão para este sistema.".into());
        let _ = std::fs::remove_file(&run.temp);
        shots::show_main(&app);
        let _ = match outcome {
            Ok(package) => app.emit_to("main", "video-created", package.to_string_lossy().into_owned()),
            Err(message) => app.emit_to("main", "capture-error", message),
        };
    });
}

/// Esc: desiste da gravação se ela ainda não começou (a meio de gravar não faz nada: para-se pela barra).
pub fn escape(app: &AppHandle) {
    let ready = app.state::<AppState>().video.lock().unwrap().as_ref().is_some_and(|run| matches!(run.status.lock().unwrap().phase, Phase::Ready | Phase::Starting));
    if ready {
        video_cancel(app.clone());
    }
}

#[tauri::command]
pub fn video_cancel(app: AppHandle) {
    std::thread::spawn(move || {
        if let Some(run) = end(&app) {
            #[cfg(video)]
            if let Some(recorder) = run.recorder {
                let _ = recorder.finish(true);
            }
            let _ = std::fs::remove_file(&run.temp);
            if run.restore_main {
                shots::show_main(&app);
            }
            let _ = app.emit_to("main", "capture-cancelled", ());
        }
    });
}

/// O que o leitor precisa para mostrar um vídeo da biblioteca.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoView {
    path: String,
    /// O ficheiro de vídeo dentro do pacote.
    media: String,
    stem: String,
    seconds: Option<f64>,
    width: Option<u32>,
    height: Option<u32>,
}

/// Abre um vídeo da biblioteca no leitor: dá o ficheiro a tocar e deixa a janela lê-lo.
#[tauri::command]
pub fn video_open(path: String, app: AppHandle) -> Result<VideoView, String> {
    let package = crate::desk::library_path(&app, &path)?;
    let media = media_file(&package).filter(|_| is_package(&package)).ok_or("Este vídeo não tem o ficheiro de vídeo lá dentro.")?;
    app.asset_protocol_scope().allow_directory(&package, false).map_err(|e| format!("não foi possível abrir o vídeo: {e}"))?;
    let info = read_info(&package);
    Ok(VideoView {
        path,
        media: media.to_string_lossy().into_owned(),
        stem: package.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
        seconds: info.map(|i| i.seconds),
        width: info.map(|i| i.width),
        height: info.map(|i| i.height),
    })
}

/// «Exportar»: copia o vídeo do pacote para onde o utilizador escolheu.
#[tauri::command(async)]
pub fn video_export(path: String, destination: String, app: AppHandle) -> Result<(), String> {
    let package = crate::desk::library_path(&app, &path)?;
    let media = media_file(&package).ok_or("Este vídeo não tem o ficheiro de vídeo lá dentro.")?;
    std::fs::copy(&media, &destination).map(|_| ()).map_err(|e| format!("Não foi possível exportar o vídeo: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_hold_the_video_and_never_overwrite_each_other() {
        let dir = std::env::temp_dir().join(format!("toth-teste-pacotes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let folder = dir.join("biblioteca");
        let clip = |name: &str| {
            let p = dir.join(name);
            std::fs::write(&p, name).unwrap();
            p
        };
        let first = make_package(&folder, &clip("a.mp4"), "Toth_2026-01-02_03.04.05").unwrap();
        assert_eq!(first, folder.join("Toth_2026-01-02_03.04.05.tothvideo"));
        assert!(is_package(&first) && !dir.join("a.mp4").exists(), "o ficheiro foi movido para dentro");
        assert_eq!(media_file(&first), Some(first.join("video.mp4")));
        assert_eq!(std::fs::read_to_string(first.join("video.mp4")).unwrap(), "a.mp4");
        let second = make_package(&folder, &clip("b.MOV"), "Toth_2026-01-02_03.04.05").unwrap();
        assert_eq!(second, folder.join("Toth_2026-01-02_03.04.05_2.tothvideo"));
        assert_eq!(media_file(&second), Some(second.join("video.mov")));
        assert!(!is_package(&folder.join("x.capture")));
        assert_eq!(media_file(&folder), None);
        assert!(make_package(&folder, &dir.join("não existe.mp4"), "x").is_err());
        assert!(!folder.join("x.tothvideo").exists(), "um pacote que falhou não fica para trás");
        // a duração e a miniatura (uma imagem BGRA: azul puro passa a ser azul no PNG)
        assert_eq!(read_info(&first), None);
        let info = VideoInfo { seconds: 12.5, width: 4, height: 2 };
        write_extras(&first, info, Some([255u8, 0, 0, 0].repeat(8)));
        assert_eq!(read_info(&first), Some(info));
        let poster = image::open(first.join(POSTER_FILE)).unwrap().to_rgba8();
        assert_eq!((poster.dimensions(), poster.get_pixel(0, 0).0), ((4, 2), [0, 0, 255, 255]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_bar_sits_above_the_area_or_wherever_it_fits() {
        let (screen, size) = ((2000, 1200), (336, 52));
        let area = |y: i32, height: i32| PixelRect { x: 600, y, width: 800, height };
        assert_eq!(hud_position(area(300, 400), screen, size, 1.0), (832, 300 - 12 - 52));
        assert_eq!(hud_position(area(20, 400), screen, size, 1.0), (832, 20 + 400 + 12));
        assert_eq!(hud_position(area(20, 1170), screen, size, 1.0), (832, 40));
    }
}
