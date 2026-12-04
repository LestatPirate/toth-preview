// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Captura de uma janela sozinha (mesmo que esteja parcialmente tapada), em píxeis reais e ao tamanho exato da
//! janela visível. No Windows pede-se à própria janela que se desenhe (`PrintWindow`).

use image::RgbaImage;

/// Uma janela capturada sozinha.
pub struct WindowShot {
    pub image: RgbaImage,
    /// O sistema desenha esta janela com os cantos arredondados (Windows 11, janela não maximizada).
    pub rounded: bool,
}

#[cfg(windows)]
pub fn capture(id: u32) -> Option<WindowShot> {
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Dwm::{DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute};
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits,
        ReleaseDC, SelectObject,
    };
    use windows::Win32::Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic, IsWindow, IsZoomed};

    /// `PW_RENDERFULLCONTENT`: inclui o conteúdo desenhado pela placa gráfica (navegadores, apps modernas).
    const RENDER_FULL_CONTENT: u32 = 2;

    unsafe {
        let hwnd = HWND(id as usize as *mut c_void);
        if !IsWindow(Some(hwnd)).as_bool() || IsIconic(hwnd).as_bool() {
            return None;
        }
        // o retângulo da janela inclui uma borda invisível para redimensionar; o da moldura é o que se vê
        let mut outer = RECT::default();
        GetWindowRect(hwnd, &mut outer).ok()?;
        let mut frame = RECT::default();
        if DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS, &mut frame as *mut RECT as *mut c_void, size_of::<RECT>() as u32).is_err() {
            frame = outer;
        }
        let (w, h) = (outer.right - outer.left, outer.bottom - outer.top);
        if w <= 0 || h <= 0 {
            return None;
        }

        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bitmap = CreateCompatibleBitmap(screen, w, h);
        let previous = SelectObject(mem, bitmap.into());
        let printed = PrintWindow(hwnd, mem, PRINT_WINDOW_FLAGS(RENDER_FULL_CONTENT)).as_bool();
        SelectObject(mem, previous);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // de cima para baixo
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bgra = vec![0u8; w as usize * h as usize * 4];
        let lines = GetDIBits(mem, bitmap, 0, h as u32, Some(bgra.as_mut_ptr() as *mut c_void), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        if !printed || lines == 0 {
            return None;
        }

        for p in bgra.chunks_exact_mut(4) {
            p.swap(0, 2);
            p[3] = 255;
        }
        let full = RgbaImage::from_raw(w as u32, h as u32, bgra)?;
        let x = (frame.left - outer.left).clamp(0, w - 1);
        let y = (frame.top - outer.top).clamp(0, h - 1);
        let cw = (frame.right - frame.left).clamp(1, w - x);
        let ch = (frame.bottom - frame.top).clamp(1, h - y);
        let image = image::imageops::crop_imm(&full, x as u32, y as u32, cw as u32, ch as u32).to_image();
        let rounded = !IsZoomed(hwnd).as_bool() && windows_version::OsVersion::current().build >= 22000;
        Some(WindowShot { image, rounded })
    }
}

/// Fora do Windows ainda não há captura de janela isolada: recorta-se do ecrã congelado.
#[cfg(not(windows))]
pub fn capture(_id: u32) -> Option<WindowShot> {
    None
}
