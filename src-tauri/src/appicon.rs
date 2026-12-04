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
const BUILT_IN: [(&str, &str, &[u8]); 5] = [
    ("original", "Original", include_bytes!("../appicons/original.png")),
    ("Aurora", "Aurora", include_bytes!("../appicons/Aurora.png")),
    ("Night", "Noite", include_bytes!("../appicons/Night.png")),
    ("Indigo", "Índigo", include_bytes!("../appicons/Indigo.png")),
    ("Teal", "Petróleo", include_bytes!("../appicons/Teal.png")),
];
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

/// Põe o ícone escolhido nas janelas e na área de notificação.
pub fn apply(app: &AppHandle) {
    let id = app.state::<AppState>().settings.lock().unwrap().app_icon.clone();
    let png = icon_png(app, &id);
    let Ok(icon) = tauri::image::Image::from_bytes(&png) else { return };
    for (_, window) in app.webview_windows() {
        let _ = window.set_icon(icon.clone());
    }
    #[cfg(windows)]
    taskbar::apply(app, &png);
    if let Some(tray) = app.tray_by_id("toth") {
        let _ = tray.set_icon(Some(icon));
    }
}

/// A barra de tarefas do Windows (e o Alt+Tab) mostra o ícone «grande» da janela, que o `set_icon` do Tauri não muda:
/// põe-se aqui à mão. O ícone de uma app fixada na barra, com ela fechada, é sempre o do executável.
#[cfg(windows)]
mod taskbar {
    use std::sync::Mutex;
    use tauri::{AppHandle, Manager};
    use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{CreateIconFromResourceEx, DestroyIcon, HICON, ICON_BIG, LR_DEFAULTCOLOR, SendMessageW, WM_SETICON};

    /// O ícone em uso (para o libertar quando se escolhe outro).
    static CURRENT: Mutex<isize> = Mutex::new(0);
    const SIDE: u32 = 256;

    pub fn apply(app: &AppHandle, png: &[u8]) {
        let Ok(image) = image::load_from_memory(png) else { return };
        let small = image::imageops::resize(&image.to_rgba8(), SIDE, SIDE, image::imageops::FilterType::Lanczos3);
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
    apply(app);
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
