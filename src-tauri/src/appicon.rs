// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O ícone da aplicação à escolha: o original, as variantes do Toth, ou uma imagem do utilizador ajustada ao formato
//! dos ícones. Aplica-se às janelas (e, com elas, à barra de tarefas) e ao ícone da área de notificação.
//! Segue `AppIcon.swift`.

use crate::{AppState, capture, desk};
use image::{RgbaImage, imageops};
use serde::Serialize;
use std::path::PathBuf;
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State};

/// As variantes que vêm com a app: identificador, nome a mostrar e a imagem (512×512).
const BUILT_IN: [(&str, &str, &[u8]); 6] = [
    ("original", "Original", include_bytes!("../appicons/original.png")),
    ("Aurora", "Aurora", include_bytes!("../appicons/Aurora.png")),
    ("Night", "Noite", include_bytes!("../appicons/Night.png")),
    ("Indigo", "Índigo", include_bytes!("../appicons/Indigo.png")),
    ("Teal", "Petróleo", include_bytes!("../appicons/Teal.png")),
    // (o ícone original até à 0.8.0)
    ("Classic", "Clássico", include_bytes!("../appicons/Classic.png")),
];
/// O ícone original para onde se vê pequeno. Na barra de menus do Mac, a figura completa (pedido do autor); no Windows
/// (área de notificação e barra de título, 16 px) um desenho simplificado, porque a figura não se lê. Geram-se com `scripts/make-icons.sh`.
#[cfg(target_os = "macos")]
const ORIGINAL_SMALL: &[u8] = include_bytes!("../appicons/original-menu.png");
#[cfg(not(target_os = "macos"))]
const ORIGINAL_SMALL: &[u8] = include_bytes!("../appicons/original-small.png");
const CUSTOM: &str = "custom";
/// Lado da imagem personalizada e a parte dele que o corpo do ícone ocupa (como na grelha de ícones do macOS).
const SIDE: u32 = 1024;
const BODY: u32 = 824;

fn custom_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(desk::settings_path(app)?.with_file_name("AppIcon-Custom.png"))
}

/// O PNG do ícone com esse identificador (o original, se não existir).
fn icon_png(app: &AppHandle, id: &str) -> Vec<u8> {
    if id == CUSTOM {
        if let Some(data) = custom_path(app).ok().and_then(|p| std::fs::read(p).ok()) {
            return data;
        }
    }
    BUILT_IN.iter().find(|(known, _, _)| *known == id).unwrap_or(&BUILT_IN[0]).2.to_vec()
}

/// Põe o ícone escolhido nas janelas e na área de notificação (no Mac: no Dock e na barra de menus).
pub fn apply(app: &AppHandle) {
    apply_choice(app, false);
}

/// `chosen`: o utilizador acabou de escolher (no Mac, o ícone vai também para o pacote `.app` no disco).
fn apply_choice(app: &AppHandle, chosen: bool) {
    let id = app.state::<AppState>().settings.lock().unwrap().app_icon.clone();
    let png = icon_png(app, &id);
    let is_original = !BUILT_IN.iter().skip(1).any(|(known, _, _)| *known == id) && !(id == CUSTOM && custom_path(app).is_ok_and(|p| p.exists()));
    let small = is_original.then_some(ORIGINAL_SMALL);
    let Ok(icon) = tauri::image::Image::from_bytes(small.unwrap_or(&png)) else { return };
    for (_, window) in app.webview_windows() {
        let _ = window.set_icon(icon.clone());
    }
    #[cfg(windows)]
    taskbar::apply(app, &png, small);
    #[cfg(target_os = "macos")]
    {
        // ao abrir: se o pacote foi substituído (uma atualização) e perdeu o ícone escolhido, volta a pô-lo
        let to_bundle = chosen || (id != "original" && !dock::bundle_has_icon());
        dock::apply(app, png.clone(), id == "original", to_bundle && !app.state::<AppState>().startup.testing());
    }
    let _ = chosen;
    if let Some(tray) = app.tray_by_id("toth") {
        let _ = tray.set_icon(Some(icon));
    }
}

/// No macOS as janelas não têm ícone: o que se vê é o da app, no Dock e no ⌘Tab. Como em `AppIcon.swift`, aplica-se
/// de duas maneiras: à app a correr (`applicationIconImage`) e, quando o utilizador escolhe, ao pacote `.app` no disco,
/// como ícone personalizado do Finder (é o que o Dock e o Finder mostram com a app fechada). Esse ícone fica *ao lado*
/// do conteúdo assinado (ficheiro `Icon\r` + atributo do Finder): o executável e a sua assinatura não mudam.
#[cfg(target_os = "macos")]
mod dock {
    use objc2::{AnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage, NSWorkspace, NSWorkspaceIconCreationOptions};
    use objc2_foundation::{NSData, NSString, NSURL};
    use tauri::AppHandle;

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        /// Volta a registar a app no sistema: é o que faz o Dock e o Launchpad irem buscar o ícone novo.
        fn LSRegisterURL(url: *const std::ffi::c_void, update: u8) -> i32;
    }

    /// O pacote já tem um ícone personalizado do Finder?
    pub fn bundle_has_icon() -> bool {
        bundle().is_some_and(|b| std::path::Path::new(&b).join("Icon\r").exists())
    }

    /// O pacote `.app` de onde a app corre (`None` num executável solto, como em desenvolvimento).
    fn bundle() -> Option<String> {
        let exe = std::env::current_exe().ok()?;
        exe.ancestors().find(|p| p.extension().is_some_and(|x| x == "app")).map(|p| p.to_string_lossy().into_owned())
    }

    pub fn apply(app: &AppHandle, png: Vec<u8>, original: bool, to_bundle: bool) {
        let _ = app.run_on_main_thread(move || {
            let Some(mtm) = MainThreadMarker::new() else { return };
            let Some(image) = NSImage::initWithData(NSImage::alloc(), &NSData::with_bytes(&png)) else { return };
            // (o original é o ícone do pacote, com um desenho próprio para cada tamanho. Entrega-se o ficheiro, em vez de
            // `None`: com `None` a Dock mostra o que tem guardado, que depois de uma atualização pode ser o antigo)
            let file = bundle().filter(|_| original).map(|b| NSString::from_str(&format!("{b}/Contents/Resources/icon.icns")));
            let sized = file.and_then(|f| NSImage::initWithContentsOfFile(NSImage::alloc(), &f));
            // SAFETY: na linha principal, com uma imagem válida.
            unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(sized.as_deref().unwrap_or(&image))) };
            if !to_bundle {
                return;
            }
            if let Some(path) = bundle() {
                let path = NSString::from_str(&path);
                let workspace = NSWorkspace::sharedWorkspace();
                // (o original volta a ser o ícone que vem dentro do pacote: tira-se o personalizado)
                if workspace.setIcon_forFile_options(if original { None } else { Some(&image) }, &path, NSWorkspaceIconCreationOptions(0)) {
                    workspace.noteFileSystemChanged_(&path);
                    // (com a app fechada, o Dock mostra o ícone que o sistema tem registado para o pacote)
                    let url = NSURL::fileURLWithPath(&path);
                    // SAFETY: um NSURL é também um CFURL; fica vivo durante a chamada.
                    unsafe { LSRegisterURL(objc2::rc::Retained::as_ptr(&url).cast(), 1) };
                }
            }
        });
    }
}

/// A barra de tarefas do Windows (e o Alt+Tab) mostra o ícone «grande» da janela, que o `set_icon` do Tauri não muda:
/// põe-se aqui à mão. Para a app fixada na barra ficar com o mesmo ícone (e não aparecer um segundo botão ao lado, com
/// o ícone do executável), a janela diz ao Windows como se chama, como se volta a abrir e que ícone usar.
#[cfg(windows)]
mod taskbar {
    use std::sync::Mutex;
    use tauri::{AppHandle, Manager};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_AppUserModel_RelaunchCommand, PKEY_AppUserModel_RelaunchDisplayNameResource, PKEY_AppUserModel_RelaunchIconResource};
    use windows::Win32::System::Variant::VT_LPWSTR;
    use windows::Win32::UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow};
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, IPersistFile, STGM_READWRITE};
    use windows::Win32::UI::Shell::{IShellLinkW, SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, ShellLink};
    use windows::core::{HSTRING, Interface, PCWSTR};
    use std::path::{Path, PathBuf};
    use windows::Win32::System::Com::StructuredStorage::{PROPVAR_CHANGE_FLAGS, PROPVARIANT, PropVariantChangeType};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, DestroyIcon, HICON, ICON_BIG, LR_DEFAULTCOLOR, SendMessageW, WM_SETICON};

    /// O ícone em uso (para o libertar quando se escolhe outro).
    static CURRENT: Mutex<isize> = Mutex::new(0);
    const SIDE: u32 = 256;

    /// Um ficheiro .ico com a imagem em vários tamanhos (cada um guardado em PNG).
    /// `small`: o desenho simplificado, se houver, para os tamanhos até 32.
    pub fn ico(image: &image::RgbaImage, small: Option<&image::RgbaImage>) -> Vec<u8> {
        const SIZES: [u32; 6] = [16, 24, 32, 48, 64, 256];
        let pngs: Vec<Vec<u8>> = SIZES
            .iter()
            .filter_map(|&s| crate::capture::encode_png(&image::imageops::resize(small.filter(|_| s <= 32).unwrap_or(image), s, s, image::imageops::FilterType::Lanczos3)).ok())
            .collect();
        let mut out = vec![0, 0, 1, 0, pngs.len() as u8, 0];
        let mut offset = 6 + 16 * pngs.len();
        for (png, &size) in pngs.iter().zip(&SIZES) {
            // (0 quer dizer 256)
            out.extend_from_slice(&[size as u8, size as u8, 0, 0, 1, 0, 32, 0]);
            out.extend_from_slice(&(png.len() as u32).to_le_bytes());
            out.extend_from_slice(&(offset as u32).to_le_bytes());
            offset += png.len();
        }
        pngs.iter().for_each(|png| out.extend_from_slice(png));
        out
    }

    /// Os atalhos que o Windows pode mostrar para esta app: menu Iniciar, ambiente de trabalho e os fixados na
    /// barra de tarefas.
    fn shortcut_candidates(app: &AppHandle) -> Vec<PathBuf> {
        let name = format!("{}.lnk", app.package_info().name);
        let mut out = Vec::new();
        if let Ok(roaming) = app.path().data_dir() {
            out.push(roaming.join("Microsoft\\Windows\\Start Menu\\Programs").join(&name));
            if let Ok(pinned) = std::fs::read_dir(roaming.join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar")) {
                out.extend(pinned.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lnk"))));
            }
        }
        if let Ok(desktop) = app.path().desktop_dir() {
            out.push(desktop.join(&name));
        }
        out
    }

    /// Põe o ícone num atalho, se ele abrir este executável (os atalhos de outras apps não são tocados).
    fn set_shortcut_icon(shortcut: &Path, exe: &Path, icon: &Path) -> Option<()> {
        if !shortcut.is_file() {
            return None;
        }
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
            let file: IPersistFile = link.cast().ok()?;
            file.Load(&HSTRING::from(shortcut), STGM_READWRITE).ok()?;
            let mut target = [0u16; 1024];
            link.GetPath(&mut target, std::ptr::null_mut(), 0).ok()?;
            let target = String::from_utf16_lossy(&target[..target.iter().position(|&c| c == 0).unwrap_or(0)]);
            if !target.eq_ignore_ascii_case(&exe.to_string_lossy()) {
                return None;
            }
            let mut current = [0u16; 1024];
            let mut index = 0;
            let _ = link.GetIconLocation(&mut current, &mut index);
            let current = String::from_utf16_lossy(&current[..current.iter().position(|&c| c == 0).unwrap_or(0)]);
            if current.eq_ignore_ascii_case(&icon.to_string_lossy()) {
                return Some(());
            }
            link.SetIconLocation(&HSTRING::from(icon), 0).ok()?;
            file.Save(PCWSTR::null(), true).ok()?;
        }
        Some(())
    }

    /// Diz ao Windows que ícone mostrar para esta app fora da janela: nos atalhos (é o ícone deles que a barra de
    /// tarefas usa quando a app está fixada) e, na janela principal, o que fixar: esta app, com o ícone escolhido.
    fn set_pin_identity(app: &AppHandle, image: &image::RgbaImage, small: Option<&image::RgbaImage>) -> Option<()> {
        let hwnd = app.get_webview_window("main")?.hwnd().ok()?;
        let exe = std::env::current_exe().ok()?;
        // (um nome por imagem: o Windows guarda os ícones em memória pelo caminho do ficheiro)
        let data = ico(image, small);
        let stamp: String = { use sha2::Digest; sha2::Sha256::digest(&data).iter().take(4).map(|b| format!("{b:02x}")).collect() };
        let folder = crate::desk::settings_path(app).ok()?.parent()?.to_path_buf();
        let file = folder.join(format!("AppIcon-Taskbar-{stamp}.ico"));
        std::fs::create_dir_all(&folder).ok()?;
        if !file.exists() {
            std::fs::write(&file, data).ok()?;
        }
        if let Ok(entries) = std::fs::read_dir(&folder) {
            for old in entries.filter_map(|e| e.ok().map(|e| e.path())) {
                let name = old.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                if name.starts_with("AppIcon-Taskbar") && name.ends_with(".ico") && old != file {
                    let _ = std::fs::remove_file(old);
                }
            }
        }
        for shortcut in shortcut_candidates(app) {
            let _ = set_shortcut_icon(&shortcut, &exe, &file);
        }
        let text = |s: &str| -> Option<PROPVARIANT> {
            let mut out = PROPVARIANT::default();
            unsafe { PropVariantChangeType(&mut out, &PROPVARIANT::from(s), PROPVAR_CHANGE_FLAGS(0), VT_LPWSTR) }.ok()?;
            Some(out)
        };
        unsafe {
            let store: IPropertyStore = SHGetPropertyStoreForWindow(HWND(hwnd.0 as _)).ok()?;
            store.SetValue(&PKEY_AppUserModel_ID, &text(&app.config().identifier)?).ok()?;
            store.SetValue(&PKEY_AppUserModel_RelaunchCommand, &text(&format!("\"{}\"", exe.display()))?).ok()?;
            store.SetValue(&PKEY_AppUserModel_RelaunchDisplayNameResource, &text(&app.package_info().name)?).ok()?;
            store.SetValue(&PKEY_AppUserModel_RelaunchIconResource, &text(&format!("{},0", file.display()))?).ok()?;
            store.Commit().ok()?;
            // (para os ícones já fixados irem buscar a imagem nova)
            SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None);
        }
        Some(())
    }

    pub fn apply(app: &AppHandle, png: &[u8], small: Option<&[u8]>) {
        let Ok(image) = image::load_from_memory(png) else { return };
        let image = image.to_rgba8();
        let simple = small.and_then(|data| image::load_from_memory(data).ok()).map(|i| i.to_rgba8());
        if !app.state::<crate::AppState>().startup.testing() {
            let (handle, copy) = (app.clone(), image.clone());
            let _ = app.run_on_main_thread(move || {
                let _ = set_pin_identity(&handle, &copy, simple.as_ref());
            });
        }
        let small = image::imageops::resize(&image, SIDE, SIDE, image::imageops::FilterType::Lanczos3);
        let Ok(data) = crate::capture::encode_png(&small) else { return };
        // (um PNG serve de recurso de ícone desde o Windows Vista)
        let Ok(icon) = (unsafe { CreateIconFromResourceEx(&data, true, 0x0003_0000, SIDE as i32, SIDE as i32, LR_DEFAULTCOLOR) }) else { return };
        for (_, window) in app.webview_windows() {
            if let Ok(hwnd) = window.hwnd() {
                unsafe { SendMessageW(HWND(hwnd.0 as _), WM_SETICON, Some(WPARAM(ICON_BIG as usize)), Some(LPARAM(icon.0 as isize))) };
            }
        }
        let old = std::mem::replace(&mut *CURRENT.lock().unwrap(), icon.0 as isize);
        if old != 0 {
            let _ = unsafe { DestroyIcon(HICON(old as _)) };
        }
    }
}

/// Ajusta uma imagem qualquer ao formato dos ícones: tela de 1024 com o corpo em 824. Uma imagem com transparência
/// (um logótipo) é centrada pelo que tem de opaco; uma fotografia é cortada em quadrado e fica com os cantos redondos.
pub fn normalize(source: &RgbaImage) -> RgbaImage {
    let long = source.width().max(source.height()).max(1);
    let small = if long > SIDE {
        let k = SIDE as f64 / long as f64;
        imageops::resize(source, ((source.width() as f64 * k).round() as u32).max(1), ((source.height() as f64 * k).round() as u32).max(1), imageops::FilterType::Lanczos3)
    } else {
        source.clone()
    };
    let total = (small.width() * small.height()) as f64;
    let transparent = small.pixels().filter(|p| p.0[3] <= 128).count() as f64;
    let mut out = RgbaImage::new(SIDE, SIDE);
    let margin = ((SIDE - BODY) / 2) as i64;
    if transparent / total > 0.01 {
        // a caixa do que é opaco, ampliada até o lado maior ocupar o corpo; o resto da imagem acompanha
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for (x, y, p) in small.enumerate_pixels() {
            if p.0[3] > 128 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
        if x0 >= x1 || y0 >= y1 {
            return out;
        }
        let k = BODY as f64 / (x1 - x0).max(y1 - y0) as f64;
        let scaled = imageops::resize(&small, ((small.width() as f64 * k).round() as u32).max(1), ((small.height() as f64 * k).round() as u32).max(1), imageops::FilterType::Lanczos3);
        let cx = (x0 + x1) as f64 / 2.0 * k;
        let cy = (y0 + y1) as f64 / 2.0 * k;
        imageops::overlay(&mut out, &scaled, (SIDE as f64 / 2.0 - cx).round() as i64, (SIDE as f64 / 2.0 - cy).round() as i64);
    } else {
        let side = small.width().min(small.height());
        let square = imageops::crop_imm(&small, (small.width() - side) / 2, (small.height() - side) / 2, side, side).to_image();
        let mut body = imageops::resize(&square, BODY, BODY, imageops::FilterType::Lanczos3);
        capture::round_corners(&mut body, 0.225 * BODY as f64);
        imageops::overlay(&mut out, &body, margin, margin);
    }
    out
}

#[derive(Serialize)]
pub struct IconChoice {
    id: String,
    label: String,
}

#[derive(Serialize)]
pub struct IconChoices {
    selected: String,
    choices: Vec<IconChoice>,
}

/// As escolhas do seletor; «Personalizado» só aparece depois de se ter escolhido uma imagem.
#[tauri::command]
pub fn app_icons(app: AppHandle, state: State<AppState>) -> Result<IconChoices, String> {
    let mut choices: Vec<IconChoice> = BUILT_IN.iter().map(|(id, label, _)| IconChoice { id: id.to_string(), label: label.to_string() }).collect();
    if custom_path(&app)?.exists() {
        choices.push(IconChoice { id: CUSTOM.into(), label: "Personalizado".into() });
    }
    let selected = state.settings.lock().unwrap().app_icon.clone();
    let selected = if choices.iter().any(|c| c.id == selected) { selected } else { "original".into() };
    Ok(IconChoices { selected, choices })
}

#[tauri::command]
pub fn app_icon_image(id: String, app: AppHandle) -> Response {
    Response::new(icon_png(&app, &id))
}

fn select(app: &AppHandle, id: &str) -> Result<(), String> {
    let known = BUILT_IN.iter().any(|(k, _, _)| *k == id) || (id == CUSTOM && custom_path(app)?.exists());
    if !known {
        return Err(format!("ícone desconhecido: {id}"));
    }
    let state = app.state::<AppState>();
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.app_icon = id.to_string();
        s.clone()
    };
    snapshot.save(&desk::settings_path(app)?)?;
    apply_choice(app, true);
    Ok(())
}

#[tauri::command]
pub fn select_app_icon(id: String, app: AppHandle) -> Result<(), String> {
    select(&app, &id)
}

/// «Escolher imagem…»: ajusta a imagem ao formato dos ícones, guarda-a e passa a usá-la.
#[tauri::command(async)]
pub fn import_app_icon(path: String, app: AppHandle) -> Result<(), String> {
    let source = image::open(&path).map_err(|e| format!("não foi possível ler a imagem: {e}"))?.to_rgba8();
    let png = capture::encode_png(&normalize(&source))?;
    let target = custom_path(&app)?;
    if let Some(dir) = target.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&target, png).map_err(|e| format!("não foi possível guardar o ícone: {e}"))?;
    select(&app, CUSTOM)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn built_in_icons_are_square_pngs() {
        for (id, _, data) in BUILT_IN {
            let image = image::load_from_memory(data).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert_eq!((image.width(), image.height()), (512, 512), "{id}");
        }
    }

    #[test]
    fn a_photo_is_cropped_square_with_round_corners_inside_the_margin() {
        let photo = RgbaImage::from_pixel(1600, 900, Rgba([20, 140, 90, 255]));
        let icon = normalize(&photo);
        assert_eq!((icon.width(), icon.height()), (1024, 1024));
        assert_eq!(icon.get_pixel(512, 512).0, [20, 140, 90, 255]);
        assert_eq!(icon.get_pixel(50, 512).0[3], 0, "margem transparente");
        assert_eq!(icon.get_pixel(104, 104).0[3], 0, "canto arredondado");
        assert_eq!(icon.get_pixel(100 + 412, 104).0[3], 255, "o corpo começa aos 100 px");
    }

    #[test]
    fn a_logo_with_transparency_is_centred_by_its_opaque_part() {
        // um logótipo pequeno, fora do centro, numa imagem transparente
        let mut logo = RgbaImage::new(400, 300);
        for y in 200..260 {
            for x in 20..140 {
                logo.put_pixel(x, y, Rgba([200, 40, 40, 255]));
            }
        }
        let icon = normalize(&logo);
        // 120×60 opacos → o lado maior passa a 824 (×6,87): 824×412, ao centro
        let opaque = |x: u32, y: u32| icon.get_pixel(x, y).0[3] > 128;
        assert!(opaque(512, 512) && opaque(110, 512) && opaque(914, 512));
        assert!(!opaque(90, 512) && !opaque(934, 512));
        assert!(opaque(512, 320) && !opaque(512, 290) && opaque(512, 705) && !opaque(512, 735));
    }
}
