// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! As contas para compor cada imagem de um vídeo editado: pôr o vídeo na tela (redimensionado e rodado), pixelizar ou
//! desfocar zonas, e desenhar por cima as anotações (já pintadas pela interface em camadas com transparência). Tudo
//! sobre imagens RGBA de cima para baixo, sem depender do sistema.

/// Uma camada com transparência (RGBA não pré-multiplicado) e a sua posição na tela.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// Uma zona da tela a esconder: pixelizada em blocos de `amount` píxeis, ou desfocada com esse raio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Veil {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub amount: f64,
    pub gaussian: bool,
}

/// Desenha `layer` sobre a tela (`width` × `height`), deslocada `(dx, dy)` píxeis.
pub fn blend(canvas: &mut [u8], width: usize, height: usize, layer: &Layer, dx: f64, dy: f64) {
    let (ox, oy) = (layer.x as i64 + dx.round() as i64, layer.y as i64 + dy.round() as i64);
    let (lw, lh) = (layer.width as i64, layer.height as i64);
    for ly in 0.max(-oy)..lh.min(height as i64 - oy) {
        let row = ((oy + ly) as usize) * width;
        for lx in 0.max(-ox)..lw.min(width as i64 - ox) {
            let s = ((ly * lw + lx) * 4) as usize;
            let a = layer.rgba[s + 3] as u32;
            if a == 0 {
                continue;
            }
            let d = (row + (ox + lx) as usize) * 4;
            for c in 0..3 {
                canvas[d + c] = ((layer.rgba[s + c] as u32 * a + canvas[d + c] as u32 * (255 - a) + 127) / 255) as u8;
            }
            canvas[d + 3] = 255;
        }
    }
}

/// A zona de um véu cortada pela tela: `(x0, y0, x1, y1)` em píxeis, ou `None` se ficar vazia.
fn clipped(veil: &Veil, dx: f64, dy: f64, width: usize, height: usize) -> Option<(usize, usize, usize, usize)> {
    let x0 = (veil.x + dx).round().clamp(0.0, width as f64) as usize;
    let y0 = (veil.y + dy).round().clamp(0.0, height as f64) as usize;
    let x1 = (veil.x + dx + veil.width).round().clamp(0.0, width as f64) as usize;
    let y1 = (veil.y + dy + veil.height).round().clamp(0.0, height as f64) as usize;
    (x1 > x0 && y1 > y0).then_some((x0, y0, x1, y1))
}

/// Esconde uma zona da tela (pixelização ou desfoque), deslocada `(dx, dy)`.
pub fn veil(canvas: &mut [u8], width: usize, height: usize, veil: &Veil, dx: f64, dy: f64) {
    let Some((x0, y0, x1, y1)) = clipped(veil, dx, dy, width, height) else { return };
    if veil.gaussian {
        // três passagens de média em caixa aproximam bem um desfoque gaussiano
        let radius = (veil.amount.max(1.0) * 0.6).round().max(1.0) as usize;
        for _ in 0..3 {
            box_blur(canvas, width, (x0, y0, x1, y1), radius, true);
            box_blur(canvas, width, (x0, y0, x1, y1), radius, false);
        }
        return;
    }
    let block = veil.amount.round().max(2.0) as usize;
    let mut by = y0;
    while by < y1 {
        let bottom = (by + block).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let right = (bx + block).min(x1);
            let mut sum = [0u32; 3];
            for y in by..bottom {
                for x in bx..right {
                    let i = (y * width + x) * 4;
                    for c in 0..3 {
                        sum[c] += canvas[i + c] as u32;
                    }
                }
            }
            let count = ((bottom - by) * (right - bx)) as u32;
            for y in by..bottom {
                for x in bx..right {
                    let i = (y * width + x) * 4;
                    for c in 0..3 {
                        canvas[i + c] = (sum[c] / count) as u8;
                    }
                }
            }
            bx = right;
        }
        by = bottom;
    }
}

/// Uma passagem de média em caixa, na horizontal ou na vertical, só dentro da zona.
fn box_blur(canvas: &mut [u8], width: usize, (x0, y0, x1, y1): (usize, usize, usize, usize), radius: usize, horizontal: bool) {
    let (lines, length) = if horizontal { (y1 - y0, x1 - x0) } else { (x1 - x0, y1 - y0) };
    let mut line = vec![[0u32; 3]; length];
    for l in 0..lines {
        let index = |i: usize| if horizontal { ((y0 + l) * width + x0 + i) * 4 } else { ((y0 + i) * width + x0 + l) * 4 };
        for (i, px) in line.iter_mut().enumerate() {
            let at = index(i);
            *px = [canvas[at] as u32, canvas[at + 1] as u32, canvas[at + 2] as u32];
        }
        for i in 0..length {
            let (from, to) = (i.saturating_sub(radius), (i + radius + 1).min(length));
            let mut sum = [0u32; 3];
            for px in &line[from..to] {
                for c in 0..3 {
                    sum[c] += px[c];
                }
            }
            let at = index(i);
            for c in 0..3 {
                canvas[at + c] = (sum[c] / (to - from) as u32) as u8;
            }
        }
    }
}

/// Põe a imagem do vídeo (`sw` × `sh`) na tela: esticada para `out_w` × `out_h` e rodada `rotation` graus (sentido
/// dos ponteiros do relógio) à volta do centro. A tela (`canvas_w` × `canvas_h`, a caixa que envolve o vídeo rodado)
/// fica preta onde o vídeo não chega.
#[allow(clippy::too_many_arguments)]
pub fn place(source: &[u8], sw: usize, sh: usize, out_w: f64, out_h: f64, rotation: f64, canvas_w: usize, canvas_h: usize) -> Vec<u8> {
    let mut out = vec![0u8; canvas_w * canvas_h * 4];
    out.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    let (sin, cos) = rotation.to_radians().sin_cos();
    let (cx, cy) = (canvas_w as f64 / 2.0, canvas_h as f64 / 2.0);
    let (kx, ky) = (sw as f64 / out_w, sh as f64 / out_h);
    for y in 0..canvas_h {
        for x in 0..canvas_w {
            // de volta: tira-se a rotação, e depois a escala, para saber de que ponto do vídeo vem este píxel
            let (px, py) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
            let (ux, uy) = (px * cos + py * sin, -px * sin + py * cos);
            let (sx, sy) = ((ux + out_w / 2.0) * kx - 0.5, (uy + out_h / 2.0) * ky - 0.5);
            if sx < -0.5 || sy < -0.5 || sx > sw as f64 - 0.5 || sy > sh as f64 - 0.5 {
                continue;
            }
            let (fx, fy) = (sx.clamp(0.0, sw as f64 - 1.0), sy.clamp(0.0, sh as f64 - 1.0));
            let (x0, y0) = (fx as usize, fy as usize);
            let (x1, y1) = ((x0 + 1).min(sw - 1), (y0 + 1).min(sh - 1));
            let (tx, ty) = (fx - x0 as f64, fy - y0 as f64);
            let d = (y * canvas_w + x) * 4;
            for c in 0..3 {
                let at = |xx: usize, yy: usize| source[(yy * sw + xx) * 4 + c] as f64;
                let top = at(x0, y0) * (1.0 - tx) + at(x1, y0) * tx;
                let bottom = at(x0, y1) * (1.0 - tx) + at(x1, y1) * tx;
                out[d + c] = (top * (1.0 - ty) + bottom * ty).round() as u8;
            }
        }
    }
    out
}

/// Converte uma imagem RGBA em NV12 (BT.709, gama limitada), para o codificador. `width` e `height` pares.
pub fn rgba_to_nv12(rgba: &[u8], width: usize, height: usize, out: &mut Vec<u8>) {
    out.clear();
    out.resize(width * height * 3 / 2, 0);
    let (luma, chroma) = out.split_at_mut(width * height);
    for (y, px) in luma.iter_mut().zip(rgba.chunks_exact(4)) {
        let (r, g, b) = (px[0] as i32, px[1] as i32, px[2] as i32);
        *y = (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16) as u8;
    }
    for row in 0..height / 2 {
        for col in 0..width / 2 {
            let mut sum = [0i32; 3];
            for (yy, xx) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let i = ((row * 2 + yy) * width + col * 2 + xx) * 4;
                for c in 0..3 {
                    sum[c] += rgba[i + c] as i32;
                }
            }
            let (r, g, b) = ((sum[0] + 2) >> 2, (sum[1] + 2) >> 2, (sum[2] + 2) >> 2);
            chroma[row * width + col * 2] = (((-26 * r - 86 * g + 112 * b + 128) >> 8) + 128) as u8;
            chroma[row * width + col * 2 + 1] = (((112 * r - 102 * g - 10 * b + 128) >> 8) + 128) as u8;
        }
    }
}
