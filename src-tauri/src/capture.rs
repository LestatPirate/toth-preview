// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Captura de ecrã: congela os ecrãs (uma imagem de cada), lista as janelas visíveis e guarda o recorte
//! escolhido como captura nova. Tudo em píxeis físicos do ecrã.

use chrono::Local;
use image::codecs::png::{CompressionType, FilterType, PngEncoder};
use image::{ExtendedColorType, ImageEncoder, RgbaImage, imageops};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use toth_core::{CaptureContainer, CaptureDocument, package};

/// Lado maior da miniatura (`preview.png`), como no Mac.
const PREVIEW_SIDE: u32 = 360;

/// Um ecrã congelado.
pub struct FrozenMonitor {
    pub x: i32,
    pub y: i32,
    pub scale: f64,
    pub image: RgbaImage,
}

impl FrozenMonitor {
    pub fn width(&self) -> u32 {
        self.image.width()
    }
    pub fn height(&self) -> u32 {
        self.image.height()
    }
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x as f64 && y >= self.y as f64 && x < (self.x + self.width() as i32) as f64 && y < (self.y + self.height() as i32) as f64
    }
}

/// Uma janela visível, em coordenadas do ambiente de trabalho (píxeis físicos), da frente para trás.
#[derive(Clone, Serialize)]
pub struct WindowBox {
    /// Identificador da janela no sistema (para a capturar sozinha).
    pub id: u32,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub title: String,
}

/// Um retângulo em píxeis (relativo ao ecrã onde foi escolhido).
#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// O ambiente de trabalho no instante da captura.
pub struct Frozen {
    pub monitors: Vec<FrozenMonitor>,
    pub windows: Vec<WindowBox>,
}

/// Fotografa todos os ecrãs e anota onde estão as janelas.
pub fn freeze() -> Result<Frozen, String> {
    let mut monitors = Vec::new();
    for m in xcap::Monitor::all().map_err(|e| format!("não foi possível ler os ecrãs: {e}"))? {
        let image = m.capture_image().map_err(|e| format!("não foi possível capturar o ecrã: {e}"))?;
        monitors.push(FrozenMonitor {
            x: m.x().map_err(|e| e.to_string())?,
            y: m.y().map_err(|e| e.to_string())?,
            scale: m.scale_factor().map(f64::from).unwrap_or(1.0),
            image,
        });
    }
    if monitors.is_empty() {
        return Err("nenhum ecrã encontrado".into());
    }
    Ok(Frozen { monitors, windows: visible_windows() })
}

/// As janelas visíveis, da frente para trás. Se a lista falhar, a captura por região continua a funcionar.
fn visible_windows() -> Vec<WindowBox> {
    let Ok(all) = xcap::Window::all() else { return Vec::new() };
    all.iter()
        .filter(|w| !w.is_minimized().unwrap_or(true))
        .filter_map(|w| {
            let b = WindowBox {
                id: w.id().ok()?,
                x: w.x().ok()?,
                y: w.y().ok()?,
                width: w.width().ok()? as i32,
                height: w.height().ok()? as i32,
                title: w.title().unwrap_or_default(),
            };
            (b.width > 1 && b.height > 1).then_some(b)
        })
        .collect()
}

impl Frozen {
    /// O ecrã onde está o ponto (ou o primeiro, se nenhum o contiver).
    pub fn monitor_at(&self, x: f64, y: f64) -> usize {
        self.monitors.iter().position(|m| m.contains(x, y)).unwrap_or(0)
    }

    /// As janelas que tocam no ecrã, em coordenadas desse ecrã e cortadas por ele.
    pub fn windows_on(&self, index: usize) -> Vec<WindowBox> {
        let Some(m) = self.monitors.get(index) else { return Vec::new() };
        self.windows
            .iter()
            .filter_map(|w| {
                let r = clamp(PixelRect { x: w.x - m.x, y: w.y - m.y, width: w.width, height: w.height }, m.width(), m.height())?;
                Some(WindowBox { id: w.id, x: r.x, y: r.y, width: r.width, height: r.height, title: w.title.clone() })
            })
            .collect()
    }

    /// O recorte do ecrã congelado (`None` se o retângulo ficar vazio).
    pub fn crop(&self, index: usize, rect: PixelRect) -> Option<RgbaImage> {
        let m = self.monitors.get(index)?;
        let r = clamp(rect, m.width(), m.height())?;
        Some(imageops::crop_imm(&m.image, r.x as u32, r.y as u32, r.width as u32, r.height as u32).to_image())
    }
}

/// Corta o retângulo pelos limites `largura × altura`; `None` se não sobrar nada.
pub fn clamp(r: PixelRect, width: u32, height: u32) -> Option<PixelRect> {
    let x0 = r.x.max(0);
    let y0 = r.y.max(0);
    let x1 = (r.x.saturating_add(r.width)).min(width as i32);
    let y1 = (r.y.saturating_add(r.height)).min(height as i32);
    (x1 > x0 && y1 > y0).then_some(PixelRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 })
}

pub fn encode_png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    PngEncoder::new_with_quality(&mut out, CompressionType::Fast, FilterType::Adaptive)
        .write_image(image.as_raw(), image.width(), image.height(), ExtendedColorType::Rgba8)
        .map_err(|e| format!("não foi possível codificar o PNG: {e}"))?;
    Ok(out)
}

fn preview_png(image: &RgbaImage) -> Result<Vec<u8>, String> {
    let side = image.width().max(image.height());
    if side <= PREVIEW_SIDE {
        return encode_png(image);
    }
    let k = PREVIEW_SIDE as f64 / side as f64;
    let w = ((image.width() as f64 * k).round() as u32).max(1);
    let h = ((image.height() as f64 * k).round() as u32).max(1);
    encode_png(&imageops::thumbnail(image, w, h))
}

/// Guarda a imagem como captura nova (`Toth_AAAA-MM-DD_HH.MM.SS.capture`) na pasta das capturas:
/// original imutável + `document.json` + miniatura. Devolve o caminho.
pub fn save_new(folder: &Path, image: &RgbaImage, transparent_background: bool) -> Result<PathBuf, String> {
    std::fs::create_dir_all(folder).map_err(|e| format!("não foi possível criar {}: {e}", folder.display()))?;
    let stamp = Local::now().format("%Y-%m-%d_%H.%M.%S").to_string();
    // Nome único: duas capturas no mesmo segundo não se podem juntar.
    let mut path = folder.join(format!("Toth_{stamp}.capture"));
    let mut n = 2;
    while path.exists() {
        path = folder.join(format!("Toth_{stamp}_{n}.capture"));
        n += 1;
    }
    let mut doc = CaptureDocument::new(image.width() as f64, image.height() as f64);
    doc.transparent_background = transparent_background;
    let mut entries = BTreeMap::new();
    entries.insert(package::DOCUMENT_FILE.to_string(), package::encode(&doc).map_err(|e| e.to_string())?);
    entries.insert(package::ORIGINAL_FILE.to_string(), encode_png(image)?);
    entries.insert(package::PREVIEW_FILE.to_string(), preview_png(image)?);
    CaptureContainer::create_archive(&path, &entries).map_err(|e| format!("não foi possível gravar a captura: {e}"))?;
    Ok(path)
}

// ---- Janela sozinha: cantos e sombra

/// Margem transparente à volta da janela onde cabe a sombra, em pontos (como no Mac).
pub const SHADOW_MARGIN: f64 = 40.0;

/// Arredonda os cantos da imagem (os píxeis fora do arco ficam transparentes, com a borda suavizada).
pub fn round_corners(image: &mut RgbaImage, radius: f64) {
    let (w, h) = (image.width(), image.height());
    let r = radius.min(w as f64 / 2.0).min(h as f64 / 2.0);
    let n = r.ceil() as u32;
    for y in 0..n {
        for x in 0..n {
            let d = (r - (x as f64 + 0.5)).hypot(r - (y as f64 + 0.5));
            let cover = (r + 0.5 - d).clamp(0.0, 1.0);
            if cover >= 1.0 {
                continue;
            }
            for (px, py) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                let p = image.get_pixel_mut(px, py);
                p.0[3] = (p.0[3] as f64 * cover).round() as u8;
            }
        }
    }
}

/// Uma passagem de média móvel (raio `r`) ao longo de linhas de comprimento `len`, com passo `stride`.
fn box_pass(src: &[f32], dst: &mut [f32], len: usize, stride: usize, lines: usize, line_stride: usize, r: usize) {
    let norm = 1.0 / (2 * r + 1) as f32;
    for line in 0..lines {
        let base = line * line_stride;
        let at = |i: isize| if i < 0 || i as usize >= len { 0.0 } else { src[base + i as usize * stride] };
        let mut sum: f32 = (0..=r as isize).map(at).sum();
        for i in 0..len {
            dst[base + i * stride] = sum * norm;
            sum += at(i as isize + r as isize + 1) - at(i as isize - r as isize);
        }
    }
}

/// A imagem numa tela maior e transparente, com uma sombra suave por baixo: margem de 40 pt, sombra 8 pt para
/// baixo, desfoque de 28 pt, preto a 50% (os valores do Mac). `scale`: píxeis por ponto.
pub fn with_shadow(image: &RgbaImage, scale: f64) -> RgbaImage {
    let m = (SHADOW_MARGIN * scale) as u32;
    let (w, h) = (image.width() + 2 * m, image.height() + 2 * m);
    let (wu, hu) = (w as usize, h as usize);
    let offset = (8.0 * scale).round() as u32;
    // a silhueta da janela, deslocada para baixo
    let mut mask = vec![0f32; wu * hu];
    for (x, y, p) in image.enumerate_pixels() {
        let (tx, ty) = (x + m, y + m + offset);
        if ty < h {
            mask[ty as usize * wu + tx as usize] = p.0[3] as f32 / 255.0;
        }
    }
    // três médias móveis seguidas aproximam um desfoque gaussiano (σ = metade do «blur» do Core Graphics)
    let sigma = 14.0 * scale;
    let r = ((((12.0 * sigma * sigma / 3.0 + 1.0).sqrt() - 1.0) / 2.0).round() as usize).max(1);
    let mut tmp = vec![0f32; wu * hu];
    for _ in 0..3 {
        box_pass(&mask, &mut tmp, wu, 1, hu, wu, r);
        box_pass(&tmp, &mut mask, hu, wu, wu, 1, r);
    }
    let mut out = RgbaImage::new(w, h);
    for (i, p) in out.pixels_mut().enumerate() {
        p.0[3] = (mask[i].clamp(0.0, 1.0) * 0.5 * 255.0).round() as u8;
    }
    // a janela por cima da sombra
    for (x, y, p) in image.enumerate_pixels() {
        let dst = out.get_pixel_mut(x + m, y + m);
        let a = p.0[3] as f32 / 255.0;
        let s = dst.0[3] as f32 / 255.0;
        let total = a + s * (1.0 - a);
        if total > 0.0 {
            for c in 0..3 {
                dst.0[c] = (p.0[c] as f32 * a / total).round() as u8;
            }
        }
        dst.0[3] = (total * 255.0).round() as u8;
    }
    out
}

/// A imagem está toda preta (uma captura que falhou sem dar erro)? Vê uma amostra.
pub fn looks_blank(image: &RgbaImage) -> bool {
    let step = ((image.width() * image.height()) as usize / 4000).max(1);
    image.pixels().step_by(step).all(|p| p.0[0] == 0 && p.0[1] == 0 && p.0[2] == 0)
}

// ---- Quadro automático

/// Deteta o retângulo do conteúdo sob um ponto, pelos píxeis do ecrã congelado: a zona de cor parecida à volta
/// (o fundo de um painel, um botão, um campo). Usa uma cópia reduzida para ser rápido a cada movimento do rato.
/// Porta do `FrameDetector` do Mac.
pub struct FrameDetector {
    w: i32,
    h: i32,
    rgba: Vec<u8>,
    /// Píxeis do ecrã por píxel da cópia reduzida.
    scale: f64,
    /// Píxeis do ecrã por ponto.
    point: f64,
}

#[derive(Clone, Copy)]
struct Zone {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}

impl Zone {
    fn w(&self) -> i32 {
        self.x1 - self.x0 + 1
    }
    fn h(&self) -> i32 {
        self.y1 - self.y0 + 1
    }
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x0 && x <= self.x1 && y >= self.y0 && y <= self.y1
    }
}

impl FrameDetector {
    /// `point`: píxeis por ponto do ecrã. A cópia fica a meio píxel por ponto (um ecrã de 1440 pt → 720 px).
    pub fn new(image: &RgbaImage, point: f64) -> Self {
        let point = point.max(0.5);
        let w = ((image.width() as f64 / point * 0.5) as u32).clamp(8, image.width().max(8));
        let h = ((image.height() as f64 / point * 0.5) as u32).clamp(8, image.height().max(8));
        let small = imageops::thumbnail(image, w, h);
        FrameDetector { w: w as i32, h: h as i32, rgba: small.into_raw(), scale: image.width() as f64 / w as f64, point }
    }

    fn px(&self, x: i32, y: i32) -> (i32, i32, i32) {
        let o = ((y * self.w + x) * 4) as usize;
        (self.rgba[o] as i32, self.rgba[o + 1] as i32, self.rgba[o + 2] as i32)
    }

    /// Caixa (em píxeis do ecrã) da zona de cor uniforme à volta do ponto, limitada a `limit`. Sobre texto ou
    /// ícones (zonas minúsculas) experimenta pontos à volta e fica com a maior caixa que contenha o ponto.
    /// `None` se for quase o limite todo (o fundo) ou nada de jeito.
    pub fn frame(&self, x: f64, y: f64, limit: PixelRect) -> Option<PixelRect> {
        let s = self.scale;
        let lx0 = ((limit.x as f64 / s) as i32).max(0);
        let ly0 = ((limit.y as f64 / s) as i32).max(0);
        let lx1 = (((limit.x + limit.width) as f64 / s) as i32 - 1).min(self.w - 1);
        let ly1 = (((limit.y + limit.height) as f64 / s) as i32 - 1).min(self.h - 1);
        if lx1 <= lx0 || ly1 <= ly0 {
            return None;
        }
        let (sx, sy) = ((x / s) as i32, (y / s) as i32);
        if sx < lx0 || sx > lx1 || sy < ly0 || sy > ly1 {
            return None;
        }
        const MIN_SIDE: i32 = 10; // px reduzidos (≈ 20 pt)
        let mut best: Option<Zone> = None;
        // primeiro a zona do próprio ponto (um botão dentro de um painel é o botão); só se não servir, as zonas à volta
        for (dx, dy) in [(0, 0), (6, 0), (-6, 0), (0, 6), (0, -6), (12, 12), (-12, -12), (12, -12), (-12, 12)] {
            let (px, py) = (sx + dx, sy + dy);
            if px < lx0 || px > lx1 || py < ly0 || py > ly1 {
                continue;
            }
            let Some(zone) = self.region(px, py, lx0, ly0, lx1, ly1) else { continue };
            if !zone.contains(sx, sy) || zone.w() < MIN_SIDE || zone.h() < MIN_SIDE {
                continue;
            }
            // quase o limite todo (o fundo) não interessa
            if zone.w() >= (lx1 - lx0 + 1) * 97 / 100 && zone.h() >= (ly1 - ly0 + 1) * 97 / 100 {
                continue;
            }
            if dx == 0 && dy == 0 {
                best = Some(zone);
                break;
            }
            if best.is_none_or(|b| zone.w() * zone.h() > b.w() * b.h()) {
                best = Some(zone);
            }
        }
        let b = best?;
        // cresce 1 pt e fica dentro do limite
        let grow = self.point;
        let x0 = ((b.x0 as f64 * s - grow).round() as i32).max(limit.x);
        let y0 = ((b.y0 as f64 * s - grow).round() as i32).max(limit.y);
        let x1 = (((b.x1 + 1) as f64 * s + grow).round() as i32).min(limit.x + limit.width);
        let y1 = (((b.y1 + 1) as f64 * s + grow).round() as i32).min(limit.y + limit.height);
        (x1 > x0 && y1 > y0).then_some(PixelRect { x: x0, y: y0, width: x1 - x0, height: y1 - y0 })
    }

    /// Caixa da zona contígua de cor parecida com a do ponto (tolerância 12 por canal), dentro do limite.
    fn region(&self, sx: i32, sy: i32, lx0: i32, ly0: i32, lx1: i32, ly1: i32) -> Option<Zone> {
        const TOL: i32 = 12;
        let c0 = self.px(sx, sy);
        let mut seen = vec![false; (self.w * self.h) as usize];
        let mut stack = vec![(sx, sy)];
        seen[(sy * self.w + sx) as usize] = true;
        let mut zone = Zone { x0: sx, y0: sy, x1: sx, y1: sy };
        let mut count = 0;
        while let Some((x, y)) = stack.pop() {
            count += 1;
            zone.x0 = zone.x0.min(x);
            zone.x1 = zone.x1.max(x);
            zone.y0 = zone.y0.min(y);
            zone.y1 = zone.y1.max(y);
            for (nx, ny) in [(x + 1, y), (x - 1, y), (x, y + 1), (x, y - 1)] {
                if nx < lx0 || nx > lx1 || ny < ly0 || ny > ly1 || seen[(ny * self.w + nx) as usize] {
                    continue;
                }
                let c = self.px(nx, ny);
                if (c.0 - c0.0).abs() > TOL || (c.1 - c0.1).abs() > TOL || (c.2 - c0.2).abs() > TOL {
                    continue;
                }
                seen[(ny * self.w + nx) as usize] = true;
                stack.push((nx, ny));
            }
        }
        // uma zona esburacada (texto) ou uma faixa de um gradiente tem poucos píxeis para a caixa: não serve
        (count * 100 >= zone.w() * zone.h() * 80).then_some(zone)
    }
}

/// Os pontos (unidades do ambiente de trabalho do macOS) que cobrem um intervalo de píxeis, e quantos píxeis sobram
/// à esquerda: `(primeiro ponto, quantos pontos, píxeis a mais no início)`.
pub fn points_covering(start: i32, length: i32, scale: f64) -> (u32, u32, u32) {
    let scale = scale.max(0.1);
    let first = (start as f64 / scale).floor().max(0.0);
    let last = ((start + length) as f64 / scale).ceil();
    (first as u32, (last - first).max(1.0) as u32, (start as f64 - first * scale).round().max(0.0) as u32)
}

/// Fotografa agora uma área de um ecrã: `rect` em píxeis físicos desse ecrã, e a imagem sai exatamente com esse
/// tamanho. (Para a captura com rolagem, que fotografa a mesma área muitas vezes por segundo.)
///
/// No macOS a biblioteca de captura quer a área em pontos e devolve a imagem em píxeis: num ecrã Retina (2 píxeis
/// por ponto) pedir em píxeis dava uma área fora do ecrã e a captura falhava. Pede-se então a área em pontos que
/// cobre os píxeis pretendidos e recorta-se o que sobra.
pub fn grab_region(monitor: &xcap::Monitor, rect: PixelRect, scale: f64) -> Result<RgbaImage, String> {
    let failed = |e: xcap::XCapError| format!("não foi possível capturar o ecrã: {e}");
    if cfg!(target_os = "macos") {
        let (x, width, left) = points_covering(rect.x, rect.width, scale);
        let (y, height, top) = points_covering(rect.y, rect.height, scale);
        let image = monitor.capture_region(x, y, width, height).map_err(failed)?;
        if (image.width(), image.height()) == (rect.width as u32, rect.height as u32) {
            return Ok(image);
        }
        if left + rect.width as u32 > image.width() || top + rect.height as u32 > image.height() {
            return Err(format!("a captura veio com {}×{} píxeis, menos do que a área pedida", image.width(), image.height()));
        }
        return Ok(image::imageops::crop_imm(&image, left, top, rect.width as u32, rect.height as u32).to_image());
    }
    monitor.capture_region(rect.x as u32, rect.y as u32, rect.width as u32, rect.height as u32).map_err(failed)
}

#[cfg(test)]
mod tests {
    #[test]
    fn pixels_are_covered_by_whole_points() {
        // escala 1: os pontos são os píxeis
        assert_eq!(points_covering(100, 560, 1.0), (100, 560, 0));
        // Retina (2 píxeis por ponto): a área em pontos é metade; píxeis ímpares pedem um ponto a mais e recortam-se
        assert_eq!(points_covering(200, 1120, 2.0), (100, 560, 0));
        assert_eq!(points_covering(201, 1119, 2.0), (100, 560, 1));
        assert_eq!(points_covering(201, 1120, 2.0), (100, 561, 1));
    }

    use super::*;

    fn fill(image: &mut RgbaImage, r: PixelRect, color: [u8; 4]) {
        for y in r.y..r.y + r.height {
            for x in r.x..r.x + r.width {
                image.put_pixel(x as u32, y as u32, image::Rgba(color));
            }
        }
    }

    #[test]
    fn detector_finds_the_button_then_the_panel_and_ignores_the_background() {
        // um ecrã a 2 px por ponto: fundo cinzento, um painel branco e, dentro dele, um botão azul
        let mut screen = RgbaImage::from_pixel(1600, 1000, image::Rgba([200, 200, 200, 255]));
        let panel = PixelRect { x: 200, y: 160, width: 800, height: 600 };
        let button = PixelRect { x: 400, y: 400, width: 240, height: 80 };
        fill(&mut screen, panel, [255, 255, 255, 255]);
        fill(&mut screen, button, [30, 90, 220, 255]);
        let d = FrameDetector::new(&screen, 2.0);
        let all = PixelRect { x: 0, y: 0, width: 1600, height: 1000 };
        let close = |a: PixelRect, b: PixelRect| (a.x - b.x).abs() <= 6 && (a.y - b.y).abs() <= 6 && (a.width - b.width).abs() <= 12 && (a.height - b.height).abs() <= 12;
        let found = d.frame(500.0, 440.0, all).expect("o botão");
        assert!(close(found, button), "{found:?}");
        let found = d.frame(260.0, 220.0, all).expect("o painel");
        assert!(close(found, panel), "{found:?}");
        assert_eq!(d.frame(60.0, 60.0, all), None, "o fundo todo não é um elemento");
        // limitado ao painel, o próprio painel passa a ser o fundo
        assert_eq!(d.frame(260.0, 220.0, panel), None);
        assert!(close(d.frame(500.0, 440.0, panel).unwrap(), button));
    }

    #[test]
    fn shadow_adds_a_transparent_margin_and_keeps_the_window() {
        let mut window = RgbaImage::from_pixel(300, 200, image::Rgba([250, 250, 250, 255]));
        round_corners(&mut window, 16.0);
        assert_eq!(window.get_pixel(0, 0).0[3], 0, "canto fora do arco");
        assert_eq!(window.get_pixel(150, 0).0[3], 255);
        let out = with_shadow(&window, 2.0);
        assert_eq!((out.width(), out.height()), (460, 360));
        assert_eq!(out.get_pixel(230, 180).0, [250, 250, 250, 255], "a janela fica intacta");
        assert_eq!(out.get_pixel(0, 0).0[3], 0, "o canto da margem é transparente");
        let below = out.get_pixel(230, 80 + 200 + 10).0;
        let above = out.get_pixel(230, 80 - 10).0;
        assert_eq!(&below[..3], &[0, 0, 0]);
        assert!(below[3] > above[3] && below[3] > 30 && below[3] <= 128, "sombra mais forte por baixo: {below:?} {above:?}");
        assert!(!looks_blank(&out) && looks_blank(&RgbaImage::from_pixel(50, 50, image::Rgba([0, 0, 0, 255]))));
    }

    #[test]
    fn clamp_cuts_to_the_screen() {
        assert_eq!(clamp(PixelRect { x: -10, y: 5, width: 50, height: 50 }, 100, 40), Some(PixelRect { x: 0, y: 5, width: 40, height: 35 }));
        assert_eq!(clamp(PixelRect { x: 100, y: 0, width: 10, height: 10 }, 100, 40), None);
        assert_eq!(clamp(PixelRect { x: 10, y: 10, width: 0, height: 10 }, 100, 40), None);
    }

    #[test]
    fn saved_capture_opens_with_the_image_size() {
        let dir = std::env::temp_dir().join(format!("toth-capture-test-{}", std::process::id()));
        let image = RgbaImage::from_pixel(800, 300, image::Rgba([10, 120, 200, 255]));
        let first = save_new(&dir, &image, false).unwrap();
        let second = save_new(&dir, &image, false).unwrap();
        assert_ne!(first, second, "o mesmo segundo dá nomes diferentes");
        let container = CaptureContainer::open(&first).unwrap();
        let doc = package::read(&container).unwrap();
        assert_eq!((doc.canvas_width, doc.canvas_height), (800.0, 300.0));
        let preview = image::load_from_memory(&container.data(package::PREVIEW_FILE).unwrap()).unwrap();
        assert_eq!((preview.width(), preview.height()), (360, 135));
        let original = image::load_from_memory(&container.data(package::ORIGINAL_FILE).unwrap()).unwrap();
        assert_eq!((original.width(), original.height()), (800, 300));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
