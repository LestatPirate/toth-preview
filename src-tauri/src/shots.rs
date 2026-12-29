// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O fluxo da captura de ecrã: atalho global, ícone na área de notificação, as janelas de seleção por cima dos
//! ecrãs congelados e o que acontece no fim (guardar, copiar, abrir no editor).

use crate::AppState;
use crate::capture::{self, Frozen, PixelRect, Pointer, WindowBox};
use crate::settings::KeyCombo;
use crate::window_shot;
use image::RgbaImage;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::time::{Duration, Instant};
use tauri::ipc::Response;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, Wry};
use tauri_plugin_global_shortcut::{Code, GlobalShortcutExt, Shortcut, ShortcutState};

/// Uma captura a decorrer: do instante em que os ecrãs são congelados até a seleção fechar.
static BUSY: AtomicBool = AtomicBool::new(false);

const OVERLAY_PREFIX: &str = "overlay-";
/// O número da seleção em curso, que entra no nome das suas janelas: cada seleção tem nomes novos.
static SELECTION: AtomicU32 = AtomicU32::new(0);

/// Marca (ou desmarca) uma captura em curso: enquanto durar, o atalho e os menus não começam outra.
/// Há uma seleção, uma gravação ou uma captura com rolagem a decorrer?
pub fn is_busy() -> bool {
    BUSY.load(Ordering::SeqCst)
}

pub fn set_busy(busy: bool) {
    BUSY.store(busy, Ordering::SeqCst);
}

/// Os ecrãs congelados à espera da seleção.
pub struct CaptureRun {
    frozen: Frozen,
    /// O ecrã onde estava o rato: é o que recebe o teclado.
    focus: usize,
    /// A janela do Toth estava à vista: volta se a captura for cancelada.
    restore_main: bool,
    /// Autoteste: o que a janela de seleção deve fazer sozinha.
    script: Option<String>,
    /// «Capturar janela»: a janela debaixo do rato é proposta. Nas outras capturas a área é só a que se desenha.
    pick_window: bool,
}

/// Diagnóstico: com `TOTH_TRACE=1`, os passos da captura saem no stderr.
pub fn trace(step: &str) {
    if std::env::var_os("TOTH_TRACE").is_some() {
        eprintln!("[captura] {step}");
    }
}

/// A zona útil de um ecrã, em píxeis desse ecrã: sem a Dock (em baixo ou de lado) nem a barra de menus do macOS,
/// onde uma barra nossa ficava tapada. `origin`: o canto do ecrã no ambiente de trabalho; `screen`: o seu tamanho
/// em píxeis. Nos outros sistemas (e se o ecrã não se encontrar) é o ecrã todo.
pub fn work_area(origin: (i32, i32), screen: (u32, u32), scale: f64) -> PixelRect {
    let whole = PixelRect { x: 0, y: 0, width: screen.0 as i32, height: screen.1 as i32 };
    #[cfg(target_os = "macos")]
    {
        let (mut left, mut top, mut width, mut height) = (0f64, 0f64, 0f64, 0f64);
        // SAFETY: os destinos vivem durante a chamada.
        if unsafe { crate::ffi::tm_work_area(origin.0 as f64, origin.1 as f64, &mut left, &mut top, &mut width, &mut height) } == 1 && width > 0.0 && height > 0.0 {
            let px = |points: f64| (points * scale).round() as i32;
            return PixelRect { x: px(left).clamp(0, whole.width), y: px(top).clamp(0, whole.height), width: px(width).min(whole.width), height: px(height).min(whole.height) };
        }
    }
    let _ = (origin, scale);
    whole
}

/// Onde fica uma barra flutuante (canto superior esquerdo, píxeis do ecrã): centrada na área escolhida; por cima
/// dela, a 12 pt; se não couber, por baixo; se também não, perto do topo. Sempre dentro de `area` (a zona útil).
pub fn bar_position(rect: PixelRect, area: PixelRect, size: (i32, i32), scale: f64) -> (i32, i32) {
    let px = |points: f64| (points * scale).round() as i32;
    let right = (area.x + area.width - size.0 - px(8.0)).max(area.x);
    let x = (rect.x + rect.width / 2 - size.0 / 2).clamp((area.x + px(8.0)).min(right), right);
    let above = rect.y - px(12.0) - size.1;
    let below = rect.y + rect.height + px(12.0);
    let y = if above >= area.y + px(4.0) {
        above
    } else if below + size.1 <= area.y + area.height - px(4.0) {
        below
    } else {
        area.y + px(40.0)
    };
    (x, y)
}

/// Espera que as janelas desta lista (nomes ou começos de nome), já mandadas fechar, fechem mesmo. Chamar sempre
/// antes de abrir janelas novas, e fora da linha principal. No macOS o Tauri reconhece uma janela pelo endereço de
/// memória: se a nova ocupar o da que ainda se está a fechar, o aviso «fechou» da antiga vai parar à nova, que
/// desaparece, e o nome da antiga fica preso até a app reabrir («a webview with label … already exists»).
pub fn wait_closed(app: &AppHandle, names: &[&str]) {
    let limit = Instant::now() + Duration::from_secs(2);
    while app.webview_windows().keys().any(|label| names.iter().any(|n| label.starts_with(n))) {
        if Instant::now() > limit {
            trace("uma janela anterior não chegou a fechar");
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// As janelas de uma captura (seleção, moldura e barra), para `wait_closed`.
pub const CAPTURE_WINDOWS: [&str; 5] = [OVERLAY_PREFIX, "scroll-frame", "scroll-hud", "video-frame", "video-hud"];

/// Põe uma janela nossa no ecrã que começa em `origin`: canto em `at` e tamanho `size`, em píxeis desse ecrã. No Mac
/// o ambiente de trabalho mede-se em pontos (e `origin` já vem em pontos): converte-se com a escala do ecrã.
pub fn place(window: &WebviewWindow, origin: (i32, i32), at: (i32, i32), size: (i32, i32), scale: f64) {
    #[cfg(target_os = "macos")]
    {
        let _ = window.set_size(tauri::LogicalSize::new(size.0 as f64 / scale, size.1 as f64 / scale));
        let _ = window.set_position(tauri::LogicalPosition::new(origin.0 as f64 + at.0 as f64 / scale, origin.1 as f64 + at.1 as f64 / scale));
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = scale;
        let _ = window.set_position(PhysicalPosition::new(origin.0 + at.0, origin.1 + at.1));
        let _ = window.set_size(tauri::PhysicalSize::new(size.0 as u32, size.1 as u32));
    }
}

/// macOS: põe uma janela nossa (a barra ou a moldura de uma gravação) por cima da Dock e da barra de menus, para
/// nunca ficar tapada por elas. Nos outros sistemas «sempre por cima» já chega.
pub fn raise(window: &WebviewWindow) {
    #[cfg(target_os = "macos")]
    {
        let target = window.clone();
        let _ = window.run_on_main_thread(move || {
            if let Ok(ptr) = target.ns_window() {
                // SAFETY: na linha principal; o ponteiro é a NSWindow desta janela, viva enquanto `target` existir.
                let ns: &objc2_app_kit::NSWindow = unsafe { &*ptr.cast() };
                // (logo acima da barra de menus, que está no 24, e da Dock, no 20)
                ns.setLevel(25);
            }
        });
    }
    let _ = window;
}

/// O atalho global do Esc: fica ligado enquanto houver alguma coisa nossa à espera que se possa cancelar (a seleção,
/// ou a barra de uma gravação que ainda não começou), mesmo que outra aplicação tenha o teclado.
pub fn watch_escape(app: &AppHandle, on: bool) {
    if app.state::<AppState>().startup.testing() {
        return;
    }
    let _ = if on { app.global_shortcut().register(escape_shortcut()) } else { app.global_shortcut().unregister(escape_shortcut()) };
}

fn escape_shortcut() -> Shortcut {
    Shortcut::new(None, Code::Escape)
}

fn to_shortcut(combo: &KeyCombo) -> Option<Shortcut> {
    combo.accelerator().parse().ok()
}

fn current_combo(app: &AppHandle) -> KeyCombo {
    app.state::<AppState>().settings.lock().unwrap().capture_shortcut.clone()
}

pub fn shortcut_plugin() -> tauri::plugin::TauriPlugin<Wry> {
    tauri_plugin_global_shortcut::Builder::new()
        .with_handler(|app, shortcut, event| {
            if event.state() != ShortcutState::Pressed {
                return;
            }
            // só há dois atalhos registados: Esc (durante a seleção) e o de captura
            if shortcut == &escape_shortcut() {
                // (a seleção, se estiver aberta; senão a gravação de vídeo que ainda não começou)
                if app.state::<AppState>().capture.lock().unwrap().is_some() {
                    cancel(app);
                } else {
                    crate::videocap::escape(app);
                }
            } else {
                begin(app.clone(), "region".into(), None);
            }
        })
        .build()
}

/// Regista o atalho de captura guardado; se não der (já em uso), tenta o padrão e avisa.
pub fn register_capture_shortcut(app: &AppHandle) {
    let combo = current_combo(app);
    let registered = to_shortcut(&combo).is_some_and(|s| app.global_shortcut().register(s).is_ok());
    if registered {
        return;
    }
    let fallback = KeyCombo::default();
    let fallback_ok = combo != fallback && to_shortcut(&fallback).is_some_and(|s| app.global_shortcut().register(s).is_ok());
    if fallback_ok {
        app.state::<AppState>().settings.lock().unwrap().capture_shortcut = fallback;
        refresh_tray(app);
    }
    let _ = app.emit_to(
        "main",
        "capture-error",
        format!("O atalho {} já está a ser usado por outra aplicação. A captura continua disponível no botão e no ícone da área de notificação; pode escolher outro atalho nas Preferências.", combo.shown()),
    );
}

/// Troca o atalho de captura registado no sistema. Se o novo não puder ser registado, o anterior volta.
pub fn replace_capture_shortcut(app: &AppHandle, previous: &KeyCombo, new: &KeyCombo) -> Result<(), String> {
    if app.state::<AppState>().startup.testing() {
        return Ok(());
    }
    let shortcuts = app.global_shortcut();
    let target = to_shortcut(new).ok_or("Esta tecla não pode ser usada.")?;
    if let Some(old) = to_shortcut(previous) {
        let _ = shortcuts.unregister(old);
    }
    if shortcuts.register(target).is_err() {
        if let Some(old) = to_shortcut(previous) {
            let _ = shortcuts.register(old);
        }
        return Err(format!("{} já está em uso (por outra aplicação ou pelo sistema). Escolha outra combinação.", new.shown()));
    }
    Ok(())
}

pub fn suspend_capture_shortcut(app: &AppHandle, suspended: bool) {
    if app.state::<AppState>().startup.testing() {
        return;
    }
    let Some(shortcut) = to_shortcut(&current_combo(app)) else { return };
    let shortcuts = app.global_shortcut();
    if suspended {
        let _ = shortcuts.unregister(shortcut);
    } else if !shortcuts.is_registered(shortcut) {
        let _ = shortcuts.register(shortcut);
    }
}

/// O menu do ícone da área de notificação, no idioma em vigor e com o atalho em vigor.
fn tray_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, crate::lang::tr(app, text), true, None::<&str>);
    let region = MenuItem::with_id(app, "region", format!("{}  ({})", crate::lang::tr(app, "Capturar região"), current_combo(app).shown()), true, None::<&str>)?;
    Menu::with_items(
        app,
        &[
            &item("show", "Abrir janela do Toth")?,
            &PredefinedMenuItem::separator(app)?,
            &region,
            &item("window", "Capturar janela")?,
            &item("screen", "Capturar ecrã inteiro")?,
            &PredefinedMenuItem::separator(app)?,
            &item("library", "Abrir Biblioteca")?,
            &item("folder", "Abrir pasta de capturas")?,
            &PredefinedMenuItem::separator(app)?,
            &item("prefs", "Preferências…")?,
            &item("updates", "Procurar atualizações…")?,
            &item("quit", "Sair")?,
        ],
    )
}

/// Refaz o menu do ícone (mudou o atalho ou o idioma).
pub fn refresh_tray(app: &AppHandle) {
    if let (Some(tray), Ok(menu)) = (app.tray_by_id("toth"), tray_menu(app)) {
        let _ = tray.set_menu(Some(menu));
    }
}

/// Mostra a janela principal e abre lá um painel (`show-library`, `show-prefs`).
fn show_panel(app: &AppHandle, event: &str) {
    show_main(app);
    let _ = app.emit_to("main", event, ());
}
pub fn install_tray(app: &AppHandle) -> tauri::Result<()> {
    let menu = tray_menu(app)?;
    let mut tray = TrayIconBuilder::with_id("toth")
        .tooltip("Toth Preview")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "show" => show_main(app),
            "library" => show_panel(app, "show-library"),
            "prefs" => show_panel(app, "show-prefs"),
            "updates" => show_panel(app, "check-updates"),
            "region" | "window" | "screen" => begin(app.clone(), event.id().as_ref().to_string(), None),
            "folder" => {
                if let Err(e) = reveal_folder(app) {
                    let _ = app.emit_to("main", "capture-error", e);
                }
            }
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Mostra a janela principal e traz-a para a frente.
pub fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// A pasta das capturas: a de `--library` (testes), a escolhida nas Preferências, ou `Imagens\TothCapture`.
pub fn library_folder(app: &AppHandle) -> Result<PathBuf, String> {
    if let Some(dir) = &app.state::<AppState>().startup.library {
        return Ok(PathBuf::from(dir));
    }
    // os autotestes nunca tocam na pasta das capturas do utilizador
    if app.state::<AppState>().startup.testing() {
        return Ok(std::env::temp_dir().join("toth-biblioteca-de-teste"));
    }
    if let Some(dir) = &app.state::<AppState>().settings.lock().unwrap().capture_folder {
        return Ok(PathBuf::from(dir));
    }
    crate::desk::default_folder(app)
}

fn reveal_folder(app: &AppHandle) -> Result<(), String> {
    let folder = library_folder(app)?;
    std::fs::create_dir_all(&folder).map_err(|e| format!("não foi possível criar {}: {e}", folder.display()))?;
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program).arg(&folder).spawn().map(|_| ()).map_err(|e| format!("não foi possível abrir a pasta: {e}"))
}

#[tauri::command]
pub fn open_captures_folder(app: AppHandle) -> Result<(), String> {
    reveal_folder(&app)
}

fn overlays(app: &AppHandle) -> Vec<WebviewWindow> {
    app.webview_windows().into_iter().filter(|(label, _)| label.starts_with(OVERLAY_PREFIX)).map(|(_, w)| w).collect()
}

fn overlay_index(window: &WebviewWindow) -> Result<usize, String> {
    window.label().strip_prefix(OVERLAY_PREFIX).and_then(|n| n.rsplit('-').next()?.parse().ok()).ok_or_else(|| "esta janela não é de seleção".to_string())
}

/// Começa uma captura: `region` e `window` abrem a seleção; `screen` captura logo o ecrã onde está o rato.
/// Corre fora da linha principal (criar janelas a partir dela bloqueia no Windows).
pub fn begin(app: AppHandle, mode: String, script: Option<String>) {
    if BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    // macOS: sem a permissão «Gravação de ecrã» a captura sairia vazia; mostra-se o guia em vez de tentar.
    trace(&format!("início ({mode}); permissão: {}", crate::permission::granted()));
    if !crate::permission::granted() && std::env::var_os("TOTH_SEM_PERMISSAO").is_none() {
        BUSY.store(false, Ordering::SeqCst);
        show_main(&app);
        let _ = app.emit_to("main", "screen-permission", ());
        return;
    }
    std::thread::spawn(move || {
        if let Err(message) = run(&app, &mode, script) {
            close_selection(&app);
            show_main(&app);
            let _ = app.emit_to("main", "capture-error", message);
        }
    });
}

fn run(app: &AppHandle, mode: &str, script: Option<String>) -> Result<(), String> {
    // A janela do Toth sai do ecrã antes da fotografia (e espera-se que o sistema a tire mesmo de lá).
    let main = app.get_webview_window("main");
    let restore_main = main.as_ref().is_some_and(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false));
    if restore_main {
        if let Some(w) = &main {
            let _ = w.hide();
        }
        std::thread::sleep(Duration::from_millis(220));
    }
    trace("a congelar os ecrãs");
    let frozen = capture::freeze()?;
    trace(&format!("ecrãs: {:?}; janelas: {}", frozen.monitors.iter().map(|m| (m.x, m.y, m.width(), m.height(), m.scale)).collect::<Vec<_>>(), frozen.windows.len()));
    let cursor = app.cursor_position().unwrap_or(PhysicalPosition::new(0.0, 0.0));
    let focus = frozen.monitor_at(cursor.x, cursor.y);

    if mode == "screen" {
        let m = &frozen.monitors[focus];
        let all = PixelRect { x: 0, y: 0, width: m.width() as i32, height: m.height() as i32 };
        return finish_with_pointer(app, &m.image, false, wanted_pointer(app, &frozen, focus, all));
    }

    let frames: Vec<(i32, i32, u32, u32, f64)> = frozen.monitors.iter().map(|m| (m.x, m.y, m.width(), m.height(), m.scale)).collect();
    *app.state::<AppState>().capture.lock().unwrap() = Some(CaptureRun { pick_window: mode == "window", frozen, focus, restore_main, script });
    wait_closed(app, &CAPTURE_WINDOWS);
    let selection = SELECTION.fetch_add(1, Ordering::SeqCst);
    for (i, (x, y, width, height, scale)) in frames.into_iter().enumerate() {
        let builder = WebviewWindowBuilder::new(app, format!("{OVERLAY_PREFIX}{selection}-{i}"), WebviewUrl::App("overlay.html".into()));
        // macOS: a janela nasce já no sítio e com o tamanho do ecrã. Mudar o tamanho de uma janela ainda invisível não
        // chega à área da página (ficava com a altura inicial e o ecrã congelado aparecia espremido no topo). No Mac
        // a posição dos ecrãs vem em pontos e a imagem em píxeis: o tamanho em pontos é o da imagem a dividir pela escala.
        #[cfg(target_os = "macos")]
        let builder = builder.position(x as f64, y as f64).inner_size(width as f64 / scale.max(0.1), height as f64 / scale.max(0.1));
        let _ = scale;
        let window = builder
            .title("Toth Preview")
            .decorations(false)
            .resizable(false)
            .shadow(false)
            .always_on_top(true)
            .skip_taskbar(true)
            // (macOS: o primeiro clique já conta, mesmo num ecrã cuja janela ainda não está ativa)
            .accept_first_mouse(true)
            .visible(false)
            .build()
            .map_err(|e| format!("não foi possível abrir a seleção: {e}"))?;
        #[cfg(not(target_os = "macos"))]
        {
            let _ = window.set_position(PhysicalPosition::new(x, y));
            let _ = window.set_size(tauri::PhysicalSize::new(width, height));
        }
        // macOS: por cima da barra de menus e do Dock (senão ficavam à frente da imagem congelada e a receber cliques)
        #[cfg(target_os = "macos")]
        {
            let target = window.clone();
            let _ = window.run_on_main_thread(move || {
                if let Ok(ptr) = target.ns_window() {
                    // SAFETY: na linha principal; o ponteiro é a NSWindow desta janela, viva enquanto `target` existir.
                    let ns: &objc2_app_kit::NSWindow = unsafe { &*ptr.cast() };
                    // (o nível das proteções de ecrã: acima de tudo o que é do sistema)
                    ns.setLevel(1000);
                }
            });
        }
        trace(&format!("janela de seleção {i} criada em ({x}, {y}) {width}×{height}"));
    }
    // Esc cancela mesmo que outra aplicação fique com o teclado.
    if !app.state::<AppState>().startup.testing() {
        let _ = app.global_shortcut().register(escape_shortcut());
    }
    Ok(())
}

/// Fecha as janelas de seleção e esquece os ecrãs congelados. Devolve o que estava em curso.
fn close_selection(app: &AppHandle) -> Option<CaptureRun> {
    let run = app.state::<AppState>().capture.lock().unwrap().take();
    let _ = app.global_shortcut().unregister(escape_shortcut());
    for w in overlays(app) {
        let _ = w.destroy();
    }
    BUSY.store(false, Ordering::SeqCst);
    run
}

fn cancel(app: &AppHandle) {
    if let Some(run) = close_selection(app) {
        if run.restore_main {
            show_main(app);
        }
        let _ = app.emit_to("main", "capture-cancelled", ());
    }
}

/// «Copiar»: a área escolhida vai só para a área de transferência (não se guarda nem se abre no editor), e tudo
/// volta a ficar como estava antes da seleção.
#[tauri::command]
pub fn capture_copy(rect: PixelRect, window_id: Option<u32>, window: WebviewWindow, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let index = overlay_index(&window)?;
    let shadow = state.settings.lock().unwrap().capture_window_shadow;
    let (image, picked, pointer) = {
        let guard = state.capture.lock().unwrap();
        let run = guard.as_ref().ok_or("não há captura em curso")?;
        let image = run.frozen.crop(index, rect).ok_or("a seleção está vazia")?;
        let scale = (run.frozen.monitors[index].scale * 100.0).round() / 100.0;
        let picked = window_id.map(|id| (id, run.frozen.windows.iter().find(|w| w.id == id).map(|w| (w.width, w.height)), scale));
        (image, picked, wanted_pointer(&app, &run.frozen, index, rect))
    };
    std::thread::spawn(move || {
        let image = match picked {
            Some((id, expected, scale)) => window_image(id, image, expected, scale, shadow),
            None => image,
        };
        let pointer = if picked.is_some() { pointer.map(|p| inside_shadow(p, &image, rect)) } else { pointer };
        let image = pointer.map_or(image.clone(), |p| p.drawn_on(&image));
        let restore = close_selection(&app).is_some_and(|run| run.restore_main);
        let copied = if app.state::<AppState>().startup.testing() { Ok(()) } else { copy_to_clipboard(&image) };
        if restore {
            show_main(&app);
        }
        let _ = match copied {
            Ok(()) => app.emit_to("main", "capture-copied", ()),
            Err(e) => {
                show_main(&app);
                app.emit_to("main", "capture-error", format!("Não foi possível copiar para a área de transferência: {e}"))
            }
        };
    });
    Ok(())
}

/// O rato dentro do recorte, se nas Preferências se quer o rato nas capturas.
fn wanted_pointer(app: &AppHandle, frozen: &Frozen, index: usize, rect: PixelRect) -> Option<Pointer> {
    let wanted = app.state::<AppState>().settings.lock().unwrap().capture_pointer;
    wanted.then(|| frozen.pointer_in(index, rect))?
}

/// Uma janela com sombra ganha uma margem igual de todos os lados: o rato acompanha-a.
fn inside_shadow(mut pointer: Pointer, image: &RgbaImage, rect: PixelRect) -> Pointer {
    pointer.x += (image.width() as i32 - rect.width).max(0) / 2;
    pointer.y += (image.height() as i32 - rect.height).max(0) / 2;
    pointer
}

/// O fim de uma captura de imagem, como no Mac: guarda, copia para a área de transferência e abre no editor.
pub fn finish(app: &AppHandle, image: &RgbaImage, transparent_background: bool) -> Result<(), String> {
    finish_with_pointer(app, image, transparent_background, None)
}

/// Como `finish`, com o rato por cima da imagem: objeto à parte na captura, e já desenhado na área de transferência.
fn finish_with_pointer(app: &AppHandle, image: &RgbaImage, transparent_background: bool, pointer: Option<Pointer>) -> Result<(), String> {
    close_selection(app);
    let path = capture::save_with_pointer(&library_folder(app)?, image, transparent_background, pointer.as_ref())?;
    if !app.state::<AppState>().startup.testing() {
        let copied = match &pointer {
            Some(p) => copy_to_clipboard(&p.drawn_on(image)),
            None => copy_to_clipboard(image),
        };
        if let Err(e) = copied {
            eprintln!("a captura não foi copiada para a área de transferência: {e}");
        }
    }
    show_main(app);
    app.emit_to("main", "capture-created", path.to_string_lossy().into_owned()).map_err(|e| e.to_string())
}

fn copy_to_clipboard(image: &RgbaImage) -> Result<(), String> {
    let data = arboard::ImageData { width: image.width() as usize, height: image.height() as usize, bytes: image.as_raw().into() };
    arboard::Clipboard::new().and_then(|mut c| c.set_image(data)).map_err(|e| e.to_string())
}

/// O que ficou na área de transferência depois de `copy_image`.
#[derive(Serialize)]
pub struct CopiedImage {
    width: u32,
    height: u32,
    serial: i64,
}

/// «Copiar» no editor: a imagem final (PNG, no corpo do pedido) vai para a área de transferência.
#[tauri::command(async)]
pub fn copy_image(request: tauri::ipc::Request<'_>, state: State<'_, AppState>) -> Result<CopiedImage, String> {
    let image = image::load_from_memory(&crate::raw_body(&request)?).map_err(|e| e.to_string())?.into_rgba8();
    // (os testes não mexem na área de transferência do utilizador)
    if !state.startup.testing() {
        copy_to_clipboard(&image)?;
    }
    Ok(CopiedImage { width: image.width(), height: image.height(), serial: clipboard_number() })
}

/// O número da área de transferência: muda sempre que alguma app lá põe alguma coisa. Não se lê o que lá está.
#[tauri::command(async)]
pub fn clipboard_serial() -> i64 {
    clipboard_number()
}

#[cfg(target_os = "macos")]
fn clipboard_number() -> i64 {
    unsafe extern "C" {
        fn tm_clipboard_serial() -> i64;
    }
    // SAFETY: sem argumentos; só lê um contador do sistema.
    unsafe { tm_clipboard_serial() }
}

#[cfg(windows)]
fn clipboard_number() -> i64 {
    // SAFETY: sem argumentos; só lê um contador do sistema.
    i64::from(unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() })
}

#[cfg(not(any(windows, target_os = "macos")))]
fn clipboard_number() -> i64 {
    0
}

#[tauri::command]
pub fn start_capture(mode: String, script: Option<String>, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    if !matches!(mode.as_str(), "region" | "window" | "screen") {
        return Err(format!("modo de captura desconhecido: {mode}"));
    }
    // o guião só existe nos autotestes
    begin(app, mode, script.filter(|_| state.startup.testing()));
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverlayInfo {
    index: usize,
    /// Tamanho do ecrã em píxeis físicos (o da imagem congelada).
    width: u32,
    height: u32,
    scale: f64,
    /// A zona útil deste ecrã (sem a Dock nem a barra de menus), em píxeis físicos: a barra de ações fica lá dentro.
    area: PixelRect,
    /// Este é o ecrã onde estava o rato.
    focus: bool,
    /// Janelas que se podem escolher neste ecrã, da frente para trás (vazio se não for «Capturar janela»).
    windows: Vec<WindowBox>,
    script: Option<String>,
}

#[tauri::command]
pub fn overlay_info(window: WebviewWindow, state: State<AppState>) -> Result<OverlayInfo, String> {
    let index = overlay_index(&window)?;
    trace(&format!("overlay_info {index}"));
    let guard = state.capture.lock().unwrap();
    let run = guard.as_ref().ok_or("não há captura em curso")?;
    let m = run.frozen.monitors.get(index).ok_or("ecrã desconhecido")?;
    Ok(OverlayInfo {
        index,
        width: m.width(),
        height: m.height(),
        scale: m.scale,
        area: work_area((m.x, m.y), (m.width(), m.height()), m.scale),
        focus: index == run.focus,
        windows: if run.pick_window { run.frozen.windows_on(index) } else { Vec::new() },
        script: if index == run.focus { run.script.clone() } else { None },
    })
}

/// A imagem congelada do ecrã desta janela: RGBA, linha a linha, sem cabeçalho.
#[tauri::command]
pub fn overlay_image(window: WebviewWindow, state: State<AppState>) -> Result<Response, String> {
    let index = overlay_index(&window)?;
    let guard = state.capture.lock().unwrap();
    let run = guard.as_ref().ok_or("não há captura em curso")?;
    let m = run.frozen.monitors.get(index).ok_or("ecrã desconhecido")?;
    Ok(Response::new(m.image.as_raw().clone()))
}

/// A janela de seleção já desenhou o ecrã congelado: pode aparecer.
#[tauri::command]
pub fn overlay_ready(window: WebviewWindow, state: State<AppState>) -> Result<(), String> {
    let index = overlay_index(&window)?;
    let focus = state.capture.lock().unwrap().as_ref().is_some_and(|r| r.focus == index);
    trace(&format!("overlay_ready {index}"));
    window.show().map_err(|e| e.to_string())?;
    if focus {
        let _ = window.set_focus();
    }
    trace(&format!("janela {index} à vista: posição {:?}, tamanho {:?}, interior {:?}", window.outer_position().ok(), window.outer_size().ok(), window.inner_size().ok()));
    Ok(())
}

/// Diagnóstico (`TOTH_TRACE=1`): o que a janela de seleção mede do seu lado.
#[tauri::command]
pub fn overlay_trace(message: String) {
    trace(&message);
}

/// Começou uma seleção neste ecrã: os outros largam a sua (só há uma de cada vez).
#[tauri::command]
pub fn overlay_selecting(window: WebviewWindow, app: AppHandle) {
    let _ = window.set_focus();
    for other in overlays(&app) {
        if other.label() != window.label() {
            let _ = other.emit("overlay-clear", ());
        }
    }
}

/// A janela escolhida, capturada sozinha (mesmo tapada) e com sombra numa margem transparente, como no Mac.
/// Se a janela não se deixar capturar, usa-se o recorte do ecrã congelado.
fn window_image(id: u32, fallback: RgbaImage, expected: Option<(i32, i32)>, scale: f64, shadow: bool) -> RgbaImage {
    let shot = window_shot::capture(id).filter(|s| {
        let size_ok = expected.is_none_or(|(w, h)| (s.image.width() as i32 - w).abs() <= 4 && (s.image.height() as i32 - h).abs() <= 4);
        size_ok && !capture::looks_blank(&s.image)
    });
    let mut image = match shot {
        Some(s) => {
            let mut image = s.image;
            if s.rounded {
                capture::round_corners(&mut image, 8.0 * scale);
            }
            image
        }
        None => fallback,
    };
    if shadow {
        image = capture::with_shadow(&image, scale);
    }
    image
}

/// A seleção foi confirmada: `rect` em píxeis físicos do ecrã desta janela. Com `window`, a seleção é essa janela
/// inteira e captura-se sozinha.
#[tauri::command]
pub fn capture_confirm(rect: PixelRect, window_id: Option<u32>, window: WebviewWindow, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let index = overlay_index(&window)?;
    // com a sombra desligada nas Preferências, a janela sai ao tamanho exato
    let shadow = state.settings.lock().unwrap().capture_window_shadow;
    let (image, picked, pointer) = {
        let guard = state.capture.lock().unwrap();
        let run = guard.as_ref().ok_or("não há captura em curso")?;
        let image = run.frozen.crop(index, rect).ok_or("a seleção está vazia")?;
        let scale = (run.frozen.monitors[index].scale * 100.0).round() / 100.0;
        let picked = window_id.map(|id| (id, run.frozen.windows.iter().find(|w| w.id == id).map(|w| (w.width, w.height)), scale));
        (image, picked, wanted_pointer(&app, &run.frozen, index, rect))
    };
    // capturar a janela e guardar pode demorar: fora da linha principal
    std::thread::spawn(move || {
        let (image, transparent) = match picked {
            Some((id, expected, scale)) => (window_image(id, image, expected, scale, shadow), shadow),
            None => (image, false),
        };
        let pointer = if picked.is_some() { pointer.map(|p| inside_shadow(p, &image, rect)) } else { pointer };
        if let Err(message) = finish_with_pointer(&app, &image, transparent, pointer) {
            show_main(&app);
            let _ = app.emit_to("main", "capture-error", message);
        }
    });
    Ok(())
}
/// «Rolagem»: a seleção fecha e começa a sessão de captura com rolagem sobre a área escolhida.
#[tauri::command]
pub fn capture_scroll(rect: PixelRect, window: WebviewWindow, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let index = overlay_index(&window)?;
    let (first, rect, origin, screen, scale) = {
        let guard = state.capture.lock().unwrap();
        let run = guard.as_ref().ok_or("não há captura em curso")?;
        let m = run.frozen.monitors.get(index).ok_or("ecrã desconhecido")?;
        // a área cortada pelo ecrã: todas as capturas seguintes têm exatamente este tamanho
        let rect = capture::clamp(rect, m.width(), m.height()).ok_or("a seleção está vazia")?;
        let first = run.frozen.crop(index, rect).ok_or("a seleção está vazia")?;
        (first, rect, (m.x, m.y), (m.width(), m.height()), (m.scale * 100.0).round() / 100.0)
    };
    std::thread::spawn(move || {
        let restore_main = close_selection(&app).is_some_and(|r| r.restore_main);
        set_busy(true);
        if let Err(message) = crate::scrollcap::start(&app, origin, screen, rect, first, scale, restore_main) {
            set_busy(false);
            show_main(&app);
            let _ = app.emit_to("main", "capture-error", message);
        }
    });
    Ok(())
}

/// «Vídeo»: a seleção fecha e aparece a barra da gravação sobre a área escolhida (ou a janela escolhida, que é
/// então gravada sozinha, mesmo tapada).
#[tauri::command]
pub fn capture_video(rect: PixelRect, window_id: Option<u32>, window: WebviewWindow, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let index = overlay_index(&window)?;
    let (rect, origin, screen, scale) = {
        let guard = state.capture.lock().unwrap();
        let run = guard.as_ref().ok_or("não há captura em curso")?;
        let m = run.frozen.monitors.get(index).ok_or("ecrã desconhecido")?;
        let rect = capture::clamp(rect, m.width(), m.height()).ok_or("a seleção está vazia")?;
        (rect, (m.x, m.y), (m.width(), m.height()), (m.scale * 100.0).round() / 100.0)
    };
    std::thread::spawn(move || {
        let restore_main = close_selection(&app).is_some_and(|r| r.restore_main);
        set_busy(true);
        if let Err(message) = crate::videocap::start(&app, origin, screen, rect, window_id, scale, restore_main) {
            set_busy(false);
            show_main(&app);
            let _ = app.emit_to("main", "capture-error", message);
        }
    });
    Ok(())
}

/// «Texto»: reconhece o texto da área escolhida e mostra-o já copiado, sem guardar captura nem abrir o editor.
#[tauri::command]
pub fn capture_text(rect: PixelRect, window: WebviewWindow, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let index = overlay_index(&window)?;
    let image = {
        let guard = state.capture.lock().unwrap();
        let run = guard.as_ref().ok_or("não há captura em curso")?;
        run.frozen.crop(index, rect).ok_or("a seleção está vazia")?
    };
    std::thread::spawn(move || {
        let run = close_selection(&app);
        // a janela do Toth volta ao sítio, sem passar à frente da janela do texto
        if run.is_some_and(|r| r.restore_main) {
            if let Some(main) = app.get_webview_window("main") {
                let _ = main.show();
            }
        }
        crate::textcap::show(&app, &image);
    });
    Ok(())
}

#[tauri::command]
pub fn capture_cancel(app: AppHandle) {
    cancel(&app);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_bars_stay_inside_the_useful_part_of_the_screen() {
        let rect = |y: i32, height: i32| PixelRect { x: 800, y, width: 400, height };
        let size = (336, 52);
        // ecrã de 2000×1200 com a barra de menus em cima (30) e a Dock em baixo (70): zona útil de 30 a 1130
        let bottom = PixelRect { x: 0, y: 30, width: 2000, height: 1100 };
        assert_eq!(bar_position(rect(300, 400), bottom, size, 1.0), (832, 300 - 12 - 52), "por cima");
        assert_eq!(bar_position(rect(40, 400), bottom, size, 1.0), (832, 40 + 400 + 12), "sem espaço em cima (a barra de menus conta): por baixo");
        assert_eq!(bar_position(rect(40, 1060), bottom, size, 1.0), (832, 30 + 40), "a área vai até à Dock: perto do topo da zona útil, nunca atrás dela");
        // a Dock à esquerda (80 de largura): a barra não entra por baixo dela
        let left = PixelRect { x: 80, y: 30, width: 1920, height: 1170 };
        assert_eq!(bar_position(PixelRect { x: 0, y: 300, width: 100, height: 300 }, left, size, 1.0).0, 88);
        // e à direita
        let right = PixelRect { x: 0, y: 30, width: 1920, height: 1170 };
        assert_eq!(bar_position(PixelRect { x: 1900, y: 300, width: 100, height: 300 }, right, size, 1.0).0, 1920 - 336 - 8);
    }

    #[test]
    fn the_useful_area_of_this_screen_is_inside_it() {
        // (no Mac lê a Dock e a barra de menus do ecrã principal; nos outros sistemas é o ecrã todo)
        let area = work_area((0, 0), (100_000, 100_000), 1.0);
        eprintln!("zona útil do ecrã principal: {area:?}");
        assert!(area.x >= 0 && area.y >= 0 && area.width > 0 && area.height > 0);
    }
}
