// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Reconhecimento de texto (OCR), local e sem rede, com o motor do próprio sistema: no Windows o
//! `Windows.Media.Ocr`, com os idiomas instalados no perfil do utilizador; no macOS o Vision (`macos/tothocr.m`), em
//! português e inglês, como no Toth para Mac.

use image::RgbaImage;

/// Uma linha de texto reconhecida, com a caixa das letras em píxeis da imagem.
#[derive(Clone, Debug, PartialEq)]
pub struct TextLine {
    pub text: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Junta as linhas reconhecidas: uma por linha, ou tudo numa só (espaços simples) com `single_line`.
pub fn join(lines: &[String], single_line: bool) -> String {
    let clean: Vec<&str> = lines.iter().map(|l| l.trim_matches(' ')).filter(|l| !l.is_empty()).collect();
    if single_line { clean.join(" ").split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ") } else { clean.join("\n") }
}

/// Ordem de leitura: de cima para baixo e, na mesma linha, da esquerda para a direita.
///
/// Primeiro por altura; depois as que ficam à mesma altura da primeira de cada fila (centros a menos de 60 % da
/// altura da mais baixa) juntam-se nessa fila e ordenam-se pela esquerda. (Comparar duas a duas «à mesma altura»
/// não chega: A pode estar à altura de B, e B à de C, sem A estar à de C, e a ordenação não tem como acabar.)
pub fn reading_order(lines: &mut [TextLine]) {
    let center = |l: &TextLine| l.y + l.height / 2.0;
    lines.sort_by(|a, b| center(a).total_cmp(&center(b)));
    let mut start = 0;
    while start < lines.len() {
        let (first_center, first_height) = (center(&lines[start]), lines[start].height);
        let mut end = start + 1;
        while end < lines.len() && (center(&lines[end]) - first_center).abs() <= first_height.min(lines[end].height) * 0.6 {
            end += 1;
        }
        lines[start..end].sort_by(|a, b| a.x.total_cmp(&b.x));
        start = end;
    }
}

/// As faixas (início, altura) em que uma imagem alta é reconhecida: cada uma com `tile` de altura no máximo e
/// `overlap` em comum com a seguinte, para nenhuma linha de texto ficar cortada ao meio.
pub fn tiles(height: u32, tile: u32, overlap: u32) -> Vec<(u32, u32)> {
    if height <= tile {
        return vec![(0, height)];
    }
    let step = tile - overlap;
    let mut out = Vec::new();
    let mut y = 0;
    loop {
        let h = tile.min(height - y);
        out.push((y, h));
        if y + h >= height {
            return out;
        }
        y += step;
    }
}

/// Este sistema tem reconhecimento de texto?
pub fn supported() -> bool {
    cfg!(any(windows, target_os = "macos"))
}

/// Reconhece as linhas de texto da imagem. As imagens altas (capturas com rolagem) vão às faixas.
pub fn recognize(image: &RgbaImage) -> Result<Vec<TextLine>, String> {
    const TILE: u32 = 4000;
    const OVERLAP: u32 = 200;
    let bands = tiles(image.height(), TILE, OVERLAP);
    let mut out = Vec::new();
    for (i, &(y0, h)) in bands.iter().enumerate() {
        let band = if bands.len() == 1 { image.clone() } else { image::imageops::crop_imm(image, 0, y0, image.width(), h).to_image() };
        // uma linha na zona comum a duas faixas fica só com a faixa onde está mais longe da borda
        let keep_from = if i == 0 { 0.0 } else { OVERLAP as f64 / 2.0 };
        let keep_to = if i + 1 == bands.len() { h as f64 } else { h as f64 - OVERLAP as f64 / 2.0 };
        for mut line in platform::recognize(&band)? {
            let center = line.y + line.height / 2.0;
            if center >= keep_from && center < keep_to {
                line.y += y0 as f64;
                out.push(line);
            }
        }
    }
    reading_order(&mut out);
    Ok(out)
}

#[cfg(windows)]
mod platform {
    use super::TextLine;
    use image::RgbaImage;
    use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapPixelFormat, SoftwareBitmap};
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::Streams::DataWriter;
    use windows::Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize};

    pub fn recognize(image: &RgbaImage) -> Result<Vec<TextLine>, String> {
        let fail = |e: windows::core::Error| format!("o reconhecimento de texto falhou: {e}");
        // (a linha de execução pode já estar iniciada: o erro, nesse caso, não interessa)
        let _ = unsafe { RoInitialize(RO_INIT_MULTITHREADED) };
        let max = OcrEngine::MaxImageDimension().map_err(fail)?;
        if image.width() == 0 || image.height() == 0 || image.width() > max || image.height() > max {
            return Ok(Vec::new());
        }
        let engine = OcrEngine::TryCreateFromUserProfileLanguages()
            .map_err(|_| "O Windows não tem nenhum idioma de reconhecimento de texto instalado (Definições › Hora e idioma › Idioma).".to_string())?;
        let writer = DataWriter::new().map_err(fail)?;
        writer.WriteBytes(image.as_raw()).map_err(fail)?;
        let buffer = writer.DetachBuffer().map_err(fail)?;
        let bitmap = SoftwareBitmap::CreateCopyWithAlphaFromBuffer(&buffer, BitmapPixelFormat::Rgba8, image.width() as i32, image.height() as i32, BitmapAlphaMode::Premultiplied)
            .map_err(fail)?;
        let result = engine.RecognizeAsync(&bitmap).map_err(fail)?.join().map_err(fail)?;
        let mut out = Vec::new();
        for line in result.Lines().map_err(fail)? {
            let text = line.Text().map_err(fail)?.to_string();
            if text.trim().is_empty() {
                continue;
            }
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for word in line.Words().map_err(fail)? {
                let r = word.BoundingRect().map_err(fail)?;
                x0 = x0.min(r.X as f64);
                y0 = y0.min(r.Y as f64);
                x1 = x1.max((r.X + r.Width) as f64);
                y1 = y1.max((r.Y + r.Height) as f64);
            }
            if x1 > x0 && y1 > y0 {
                out.push(TextLine { text, x: x0, y: y0, width: x1 - x0, height: y1 - y0 });
            }
        }
        Ok(out)
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::TextLine;
    use image::RgbaImage;
    use std::ffi::{CStr, c_char};

    #[repr(C)]
    struct RawLine {
        text: *mut c_char,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
    }

    unsafe extern "C" {
        fn tm_ocr(rgba: *const u8, width: i32, height: i32, lines: *mut *mut RawLine, err: *mut *mut c_char) -> i32;
        fn tm_ocr_free(lines: *mut RawLine, count: i32);
        fn tm_free(pointer: *mut std::ffi::c_void);
    }

    pub fn recognize(image: &RgbaImage) -> Result<Vec<TextLine>, String> {
        let (mut lines, mut err) = (std::ptr::null_mut::<RawLine>(), std::ptr::null_mut::<c_char>());
        // SAFETY: a imagem tem largura × altura × 4 bytes e vive durante a chamada; os destinos também.
        let count = unsafe { tm_ocr(image.as_raw().as_ptr(), image.width() as i32, image.height() as i32, &mut lines, &mut err) };
        if count < 0 {
            let detail = if err.is_null() {
                "erro desconhecido".to_string()
            } else {
                // SAFETY: um texto terminado em zero que é nosso para libertar.
                let text = unsafe { CStr::from_ptr(err) }.to_string_lossy().into_owned();
                unsafe { tm_free(err.cast()) };
                text
            };
            return Err(format!("o reconhecimento de texto falhou: {detail}"));
        }
        let mut out = Vec::with_capacity(count as usize);
        if !lines.is_null() {
            // SAFETY: a camada nativa entregou `count` linhas, cada uma com um texto terminado em zero.
            for raw in unsafe { std::slice::from_raw_parts(lines, count as usize) } {
                let text = unsafe { CStr::from_ptr(raw.text) }.to_string_lossy().into_owned();
                if !text.trim().is_empty() && raw.width > 0.0 && raw.height > 0.0 {
                    out.push(TextLine { text, x: raw.x, y: raw.y, width: raw.width, height: raw.height });
                }
            }
            // SAFETY: as linhas não voltam a ser usadas.
            unsafe { tm_ocr_free(lines, count) };
        }
        Ok(out)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod platform {
    use super::TextLine;
    use image::RgbaImage;

    pub fn recognize(_image: &RgbaImage) -> Result<Vec<TextLine>, String> {
        Err("O reconhecimento de texto ainda não está disponível nesta versão para este sistema.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joins_lines_like_the_mac() {
        let lines = vec!["  Olá  mundo ".to_string(), "".to_string(), "segunda   linha".to_string()];
        assert_eq!(join(&lines, false), "Olá  mundo\nsegunda   linha");
        assert_eq!(join(&lines, true), "Olá mundo segunda linha");
        assert_eq!(join(&[], true), "");
    }

    #[test]
    fn tall_images_are_split_with_overlap() {
        assert_eq!(tiles(900, 4000, 200), [(0, 900)]);
        assert_eq!(tiles(4000, 4000, 200), [(0, 4000)]);
        assert_eq!(tiles(9000, 4000, 200), [(0, 4000), (3800, 4000), (7600, 1400)]);
    }

    #[test]
    fn reading_order_is_top_to_bottom_then_left_to_right() {
        let line = |text: &str, x: f64, y: f64| TextLine { text: text.into(), x, y, width: 50.0, height: 20.0 };
        let mut lines = vec![line("c", 10.0, 60.0), line("b", 200.0, 12.0), line("a", 10.0, 10.0)];
        reading_order(&mut lines);
        assert_eq!(lines.iter().map(|l| l.text.as_str()).collect::<String>(), "abc");
    }
}
