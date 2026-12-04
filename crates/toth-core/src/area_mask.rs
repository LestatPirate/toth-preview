// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Uma seleção de área: um retângulo do documento e, dentro dele, a cobertura de cada píxel (0…255). Retângulo e
//! elipse são máscaras cheias ou arredondadas; a varinha dá a máscara dos píxeis parecidos. Porta de
//! `AreaMask.swift`.

use crate::geometry::{Point, Rect};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AreaMask {
    pub x: i64,
    pub y: i64,
    pub width: usize,
    pub height: usize,
    /// `width × height` valores (0 = fora, 255 = dentro), por filas, de cima para baixo.
    pub alpha: Vec<u8>,
}

/// Como uma seleção nova se combina com a que já existe.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Combine {
    Replace,
    Add,
    Subtract,
}

impl AreaMask {
    fn empty_at(x: i64, y: i64) -> AreaMask {
        AreaMask { x, y, width: 0, height: 0, alpha: Vec::new() }
    }

    pub fn rect_bounds(&self) -> Rect {
        Rect::new(self.x as f64, self.y as f64, self.width as f64, self.height as f64)
    }

    pub fn is_empty(&self) -> bool {
        self.width == 0 || self.height == 0 || !self.alpha.iter().any(|&v| v > 0)
    }

    pub fn value(&self, px: i64, py: i64) -> u8 {
        let (i, j) = (px - self.x, py - self.y);
        if i < 0 || j < 0 || i >= self.width as i64 || j >= self.height as i64 {
            return 0;
        }
        self.alpha[j as usize * self.width + i as usize]
    }

    pub fn contains(&self, p: Point) -> bool {
        self.value(p.x.floor() as i64, p.y.floor() as i64) > 127
    }

    /// Quantos píxeis estão dentro (mais de metade cobertos).
    pub fn count(&self) -> usize {
        self.alpha.iter().filter(|&&v| v > 127).count()
    }

    /// `true` se a máscara é um retângulo cheio (não precisa de ficheiro de máscara).
    pub fn is_full_rect(&self) -> bool {
        !self.alpha.iter().any(|&v| v != 255)
    }

    /// Retângulo (píxeis inteiros, arredondado para fora).
    pub fn rect(r: Rect) -> AreaMask {
        let (x0, y0) = (r.min_x().floor() as i64, r.min_y().floor() as i64);
        let (x1, y1) = (r.max_x().ceil() as i64, r.max_y().ceil() as i64);
        let (w, h) = ((x1 - x0).max(0) as usize, (y1 - y0).max(0) as usize);
        AreaMask { x: x0, y: y0, width: w, height: h, alpha: vec![255; w * h] }
    }

    /// Elipse inscrita em `r`, com a borda suavizada (cobertura aproximada por 4×4 amostras por píxel).
    pub fn ellipse(r: Rect) -> AreaMask {
        let mut m = Self::rect(r);
        if m.width == 0 || m.height == 0 {
            return m;
        }
        let (cx, cy) = (r.min_x() + r.width / 2.0, r.min_y() + r.height / 2.0);
        let (a, b) = ((r.width / 2.0).max(0.5), (r.height / 2.0).max(0.5));
        for j in 0..m.height {
            for i in 0..m.width {
                let mut inside = 0u32;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let px = (m.x + i as i64) as f64 + (sx as f64 + 0.5) / 4.0;
                        let py = (m.y + j as i64) as f64 + (sy as f64 + 0.5) / 4.0;
                        let (dx, dy) = ((px - cx) / a, (py - cy) / b);
                        if dx * dx + dy * dy <= 1.0 {
                            inside += 1;
                        }
                    }
                }
                m.alpha[j * m.width + i] = (inside * 255 / 16) as u8;
            }
        }
        m
    }

    /// Varinha: os píxeis de cor parecida com a do ponto (`tolerance` 0…255 na maior diferença entre canais),
    /// contíguos (4 vizinhos) ou em toda a imagem. `pixels`: RGBA intercalado de `width × height`.
    pub fn wand(pixels: &[u8], width: usize, height: usize, at: Point, tolerance: i32, contiguous: bool) -> Option<AreaMask> {
        let (sx, sy) = (at.x.floor() as i64, at.y.floor() as i64);
        if sx < 0 || sy < 0 || sx >= width as i64 || sy >= height as i64 || pixels.len() < width * height * 4 {
            return None;
        }
        let (sx, sy) = (sx as usize, sy as usize);
        let o = (sy * width + sx) * 4;
        let seed = [pixels[o] as i32, pixels[o + 1] as i32, pixels[o + 2] as i32, pixels[o + 3] as i32];
        let tol = tolerance.clamp(0, 255);
        let similar = |i: usize| (0..4).all(|c| (pixels[i * 4 + c] as i32 - seed[c]).abs() <= tol);
        let mut hit = vec![false; width * height];
        if contiguous {
            let mut stack = vec![sy * width + sx];
            hit[sy * width + sx] = true;
            while let Some(i) = stack.pop() {
                let (x, y) = (i % width, i / width);
                let mut visit = |n: usize| {
                    if !hit[n] && similar(n) {
                        hit[n] = true;
                        stack.push(n);
                    }
                };
                if x > 0 {
                    visit(i - 1);
                }
                if x + 1 < width {
                    visit(i + 1);
                }
                if y > 0 {
                    visit(i - width);
                }
                if y + 1 < height {
                    visit(i + width);
                }
            }
        } else {
            for (i, h) in hit.iter_mut().enumerate() {
                *h = similar(i);
            }
        }
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (width, height, 0usize, 0usize);
        let mut any = false;
        for (i, _) in hit.iter().enumerate().filter(|(_, h)| **h) {
            let (x, y) = (i % width, i / width);
            any = true;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
        }
        if !any {
            return None;
        }
        let (w, h) = (max_x - min_x + 1, max_y - min_y + 1);
        let mut alpha = vec![0u8; w * h];
        for y in min_y..=max_y {
            for x in min_x..=max_x {
                if hit[y * width + x] {
                    alpha[(y - min_y) * w + (x - min_x)] = 255;
                }
            }
        }
        Some(AreaMask { x: min_x as i64, y: min_y as i64, width: w, height: h, alpha })
    }

    /// Junta (`Add`), tira (`Subtract`) ou substitui (`Replace`) com `other`.
    pub fn combined(&self, other: &AreaMask, op: Combine) -> AreaMask {
        match op {
            Combine::Replace => other.clone(),
            Combine::Add => {
                let (x0, y0) = (self.x.min(other.x), self.y.min(other.y));
                let x1 = (self.x + self.width as i64).max(other.x + other.width as i64);
                let y1 = (self.y + self.height as i64).max(other.y + other.height as i64);
                let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
                let mut alpha = vec![0u8; w * h];
                for j in 0..h {
                    for i in 0..w {
                        let (px, py) = (x0 + i as i64, y0 + j as i64);
                        alpha[j * w + i] = self.value(px, py).max(other.value(px, py));
                    }
                }
                AreaMask { x: x0, y: y0, width: w, height: h, alpha }
            }
            Combine::Subtract => {
                let mut out = self.clone();
                for j in 0..self.height {
                    for i in 0..self.width {
                        let v = self.alpha[j * self.width + i] as i32 - other.value(self.x + i as i64, self.y + j as i64) as i32;
                        out.alpha[j * self.width + i] = v.max(0) as u8;
                    }
                }
                out.trimmed()
            }
        }
    }

    /// A parte da máscara dentro de `r` (píxeis inteiros, arredondados para fora); vazia se não se tocarem.
    pub fn clipped(&self, r: Rect) -> AreaMask {
        let cx0 = self.x.max(r.min_x().floor() as i64);
        let cy0 = self.y.max(r.min_y().floor() as i64);
        let cx1 = (self.x + self.width as i64).min(r.max_x().ceil() as i64);
        let cy1 = (self.y + self.height as i64).min(r.max_y().ceil() as i64);
        if cx1 <= cx0 || cy1 <= cy0 {
            return Self::empty_at(self.x, self.y);
        }
        if cx0 == self.x && cy0 == self.y && cx1 == self.x + self.width as i64 && cy1 == self.y + self.height as i64 {
            return self.clone();
        }
        let (w, h) = ((cx1 - cx0) as usize, (cy1 - cy0) as usize);
        let mut alpha = vec![0u8; w * h];
        for j in 0..h {
            for i in 0..w {
                alpha[j * w + i] = self.alpha[((cy0 - self.y) as usize + j) * self.width + (cx0 - self.x) as usize + i];
            }
        }
        AreaMask { x: cx0, y: cy0, width: w, height: h, alpha }
    }

    /// Tira as filas e colunas vazias à volta.
    pub fn trimmed(&self) -> AreaMask {
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (self.width, self.height, 0usize, 0usize);
        let mut any = false;
        for j in 0..self.height {
            for i in 0..self.width {
                if self.alpha[j * self.width + i] > 0 {
                    any = true;
                    min_x = min_x.min(i);
                    max_x = max_x.max(i);
                    min_y = min_y.min(j);
                    max_y = max_y.max(j);
                }
            }
        }
        if !any {
            return Self::empty_at(self.x, self.y);
        }
        let (w, h) = (max_x - min_x + 1, max_y - min_y + 1);
        let mut alpha = vec![0u8; w * h];
        for j in 0..h {
            for i in 0..w {
                alpha[j * w + i] = self.alpha[(j + min_y) * self.width + i + min_x];
            }
        }
        AreaMask { x: self.x + min_x as i64, y: self.y + min_y as i64, width: w, height: h, alpha }
    }
}

/// Apagar uma seleção retangular que vai (quase) de lado a lado junto a uma borda é um recorte: a área fica sem
/// essa faixa, em vez de ficar lá um espaço vazio. Devolve a área que sobra, ou `None` se a seleção não é uma faixa
/// de borda. A folga (1 % do lado, no mínimo 6 px) perdoa uma seleção que não chegou mesmo à borda.
pub fn area_after_erasing(area: Rect, b: Rect) -> Option<Rect> {
    let a = area;
    let (tx, ty) = ((a.width * 0.01).max(6.0), (a.height * 0.01).max(6.0));
    let spans_x = b.min_x() <= a.min_x() + tx && b.max_x() >= a.max_x() - tx;
    let spans_y = b.min_y() <= a.min_y() + ty && b.max_y() >= a.max_y() - ty;
    if spans_x && spans_y {
        return None; // apagar tudo não é recortar
    }
    if spans_x {
        if b.min_y() <= a.min_y() + ty && a.max_y() - b.max_y() >= 8.0 {
            return Some(Rect::new(a.min_x(), b.max_y(), a.width, a.max_y() - b.max_y()));
        }
        if b.max_y() >= a.max_y() - ty && b.min_y() - a.min_y() >= 8.0 {
            return Some(Rect::new(a.min_x(), a.min_y(), a.width, b.min_y() - a.min_y()));
        }
    }
    if spans_y {
        if b.min_x() <= a.min_x() + tx && a.max_x() - b.max_x() >= 8.0 {
            return Some(Rect::new(b.max_x(), a.min_y(), a.max_x() - b.max_x(), a.height));
        }
        if b.max_x() >= a.max_x() - tx && b.min_x() - a.min_x() >= 8.0 {
            return Some(Rect::new(a.min_x(), a.min_y(), b.min_x() - a.min_x(), a.height));
        }
    }
    None
}
