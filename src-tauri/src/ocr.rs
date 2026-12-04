// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Reconhecimento de texto (OCR), local e sem rede. No Windows usa o motor do próprio sistema (`Windows.Media.Ocr`),
//! com os idiomas instalados no perfil do utilizador.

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
pub fn reading_order(lines: &mut [TextLine]) {
    lines.sort_by(|a, b| {
        let (ay, by) = (a.y + a.height / 2.0, b.y + b.height / 2.0);
        let same_line = (ay - by).abs() <= a.height.min(b.height) * 0.6;
        if same_line { a.x.total_cmp(&b.x) } else { ay.total_cmp(&by) }
    });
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

/// Este sistema tem reconhecimento de texto? (Por agora só o Windows; no macOS ainda não foi feito.)
pub fn supported() -> bool {
    cfg!(windows)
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

#[cfg(not(windows))]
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
