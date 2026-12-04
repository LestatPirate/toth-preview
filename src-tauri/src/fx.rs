// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Contas pesadas sobre píxeis que o editor pede ao núcleo: o preenchimento do Reparo e o reconhecimento do texto
//! da imagem.

use crate::ocr;
use image::RgbaImage;
use serde::Serialize;
use tauri::ipc::{InvokeBody, Request, Response};
use toth_core::inpaint::{self, Hole};

fn header(request: &Request, name: &str) -> Result<i64, String> {
    request.headers().get(name).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).ok_or_else(|| format!("falta o valor «{name}»"))
}

fn body<'a>(request: &'a Request) -> Result<&'a [u8], String> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(bytes),
        _ => Err("esperavam-se os píxeis da imagem".into()),
    }
}

/// A partir desta rugosidade à volta do buraco vale a pena copiar pedaços (texturas); abaixo, a difusão fica mais limpa.
const TEXTURE_THRESHOLD: f64 = 4.0;

/// O preenchimento escolhido pelo que rodeia o buraco, como no Mac.
pub fn inpaint_pixels(pixels: &mut [u8], width: usize, height: usize, hole: Hole, mask: Option<&[u8]>) {
    if inpaint::surrounding_texture(pixels, width, height, hole, 12) >= TEXTURE_THRESHOLD {
        inpaint::fill_exemplar(pixels, width, height, hole, mask);
    } else {
        inpaint::fill(pixels, width, height, hole, mask);
    }
}

/// Reparo: recebe os píxeis RGBA da zona (com margem à volta), seguidos da máscara do buraco se a houver, e
/// devolve os píxeis RGBA do buraco já preenchido.
#[tauri::command]
pub async fn inpaint_region(request: Request<'_>) -> Result<Response, String> {
    let (w, h) = (header(&request, "w")? as usize, header(&request, "h")? as usize);
    let hole = Hole { x: header(&request, "hx")?, y: header(&request, "hy")?, w: header(&request, "hw")?, h: header(&request, "hh")? };
    let has_mask = header(&request, "mask")? == 1;
    let data = body(&request)?;
    let pixel_bytes = w.checked_mul(h).and_then(|n| n.checked_mul(4)).ok_or("imagem demasiado grande")?;
    let mask_bytes = if has_mask { (hole.w * hole.h) as usize } else { 0 };
    if w == 0 || h == 0 || hole.w <= 0 || hole.h <= 0 || hole.x < 0 || hole.y < 0 || hole.x + hole.w > w as i64 || hole.y + hole.h > h as i64 || data.len() != pixel_bytes + mask_bytes {
        return Err("os píxeis recebidos não batem com o tamanho indicado".into());
    }
    let mut pixels = data[..pixel_bytes].to_vec();
    let mask = has_mask.then(|| data[pixel_bytes..].to_vec());
    let out = tauri::async_runtime::spawn_blocking(move || {
        inpaint_pixels(&mut pixels, w, h, hole, mask.as_deref());
        let mut out = Vec::with_capacity((hole.w * hole.h * 4) as usize);
        for y in hole.y as usize..(hole.y + hole.h) as usize {
            let row = (y * w + hole.x as usize) * 4;
            out.extend_from_slice(&pixels[row..row + hole.w as usize * 4]);
        }
        out
    })
    .await
    .map_err(|e| e.to_string())?;
    Ok(Response::new(out))
}

#[derive(Serialize)]
pub struct TextLineView {
    text: String,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

/// Texto da imagem: recebe os píxeis RGBA do documento desenhado e devolve as linhas de texto, com a caixa de
/// cada uma em píxeis dessa imagem, por ordem de leitura.
#[tauri::command]
pub async fn recognize_pixels(request: Request<'_>) -> Result<Vec<TextLineView>, String> {
    let (w, h) = (header(&request, "w")? as u32, header(&request, "h")? as u32);
    let image = RgbaImage::from_raw(w, h, body(&request)?.to_vec()).ok_or("os píxeis recebidos não batem com o tamanho indicado")?;
    let lines = tauri::async_runtime::spawn_blocking(move || ocr::recognize(&image)).await.map_err(|e| e.to_string())??;
    Ok(lines.into_iter().map(|l| TextLineView { text: l.text, x: l.x, y: l.y, width: l.width, height: l.height }).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_surroundings_use_diffusion_and_textured_ones_copy_patches() {
        // fundo liso com uma mancha: fica liso
        let (w, h) = (64usize, 48usize);
        let mut flat = vec![255u8; w * h * 4];
        for p in flat.chunks_exact_mut(4) {
            p.copy_from_slice(&[40, 120, 200, 255]);
        }
        for y in 16..32 {
            for x in 20..44 {
                flat[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[255, 0, 0]);
            }
        }
        let hole = Hole { x: 20, y: 16, w: 24, h: 16 };
        inpaint_pixels(&mut flat, w, h, hole, None);
        assert_eq!(&flat[(24 * w + 32) * 4..(24 * w + 32) * 4 + 4], &[40, 120, 200, 255]);

        // riscas com uma mancha: as riscas continuam (a difusão daria cinzento)
        let mut stripes = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if (x / 4) % 2 == 0 { 30 } else { 230 };
                stripes[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[v, v, v]);
            }
        }
        let expected = stripes.clone();
        for y in 16..32 {
            for x in 20..44 {
                stripes[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[128, 128, 128]);
            }
        }
        inpaint_pixels(&mut stripes, w, h, hole, None);
        let (mut err, mut n) = (0i64, 0i64);
        for y in 18..30 {
            for x in 22..42 {
                err += (stripes[(y * w + x) * 4] as i64 - expected[(y * w + x) * 4] as i64).abs();
                n += 1;
            }
        }
        assert!(err / n < 40, "erro médio {}", err / n);
    }
}
