// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Geometria das formas e das anotações: caixas, toque, alças, mover, escalar e rodar.

use crate::geometry::{self, Point, Rect, bounds_of};
use crate::model::{Annotation, Shape};

/// Caixa normalizada a partir de origem e tamanho (que podem ser negativos).
fn norm(o: Point, w: f64, h: f64) -> Rect {
    Rect::new(o.x.min(o.x + w), o.y.min(o.y + h), w.abs(), h.abs())
}

/// Sinal do movimento; se o rato ficou exatamente alinhado, vale a direção original do canto.
fn sign(d: f64, toward: f64, fixed: f64) -> f64 {
    if d != 0.0 {
        if d > 0.0 { 1.0 } else { -1.0 }
    } else if toward >= fixed {
        1.0
    } else {
        -1.0
    }
}

impl Shape {
    /// Raio padrão do círculo de uma etapa.
    pub const DEFAULT_STEP_RADIUS: f64 = 16.0;
    pub const STEP_RADIUS_MIN: f64 = 8.0;
    pub const STEP_RADIUS_MAX: f64 = 400.0;

    pub fn is_callout(&self) -> bool {
        matches!(self, Shape::Callout { .. })
    }

    /// Nome para mostrar na lista de camadas (em português; a interface traduz).
    pub fn kind_name(&self) -> &'static str {
        match self {
            Shape::Arrow { .. } => "Seta",
            Shape::Line { .. } => "Linha",
            Shape::Zigzag { .. } => "Ziguezague",
            Shape::Curve { .. } => "Linha curva",
            Shape::CurvedArrow { .. } => "Seta curva",
            Shape::Rect { .. } => "Retângulo",
            Shape::Ellipse { .. } => "Elipse",
            Shape::Text { .. } | Shape::TextBox { .. } => "Texto",
            Shape::Step { .. } => "Etapa",
            Shape::Highlight { .. } => "Marcador",
            Shape::Blur { .. } => "Pixelização",
            Shape::Gaussian { .. } => "Blur",
            Shape::Image { asset, .. } if asset.starts_with(crate::model::POINTER_ASSET) => "Rato",
            Shape::Image { .. } => "Imagem",
            Shape::Callout { .. } => "Balão",
            Shape::Stamp { .. } => "Carimbo",
            Shape::Patch { .. } | Shape::Clone { .. } => "Reparo",
            Shape::Erase { .. } => "Apagado",
            Shape::Fill { .. } => "Pintado",
        }
    }

    /// Ficheiro da máscara (reparo, apagado ou preenchido com forma), se houver.
    pub fn mask_asset(&self) -> Option<&str> {
        match self {
            Shape::Patch { mask, .. } | Shape::Erase { mask, .. } | Shape::Fill { mask, .. } => mask.as_deref(),
            _ => None,
        }
    }

    /// Símbolo do carimbo (só para `Stamp`).
    pub fn stamp_symbol(&self) -> Option<&str> {
        if let Shape::Stamp { symbol, .. } = self { Some(symbol) } else { None }
    }

    pub fn with_stamp_symbol(&self, s: &str) -> Shape {
        match self {
            Shape::Stamp { origin, width, height, .. } => Shape::Stamp { origin: *origin, width: *width, height: *height, symbol: s.to_string() },
            _ => self.clone(),
        }
    }

    /// É um reparo (preenchimento ou clonagem)?
    pub fn is_repair(&self) -> bool {
        matches!(self, Shape::Patch { .. } | Shape::Clone { .. })
    }

    /// Origem da clonagem (só para `Clone`).
    pub fn clone_source(&self) -> Option<Point> {
        if let Shape::Clone { source, .. } = self { Some(*source) } else { None }
    }

    /// A região de origem da clonagem (mesmo tamanho que a região reparada).
    pub fn clone_source_rect(&self) -> Option<Rect> {
        if let Shape::Clone { width, height, source, .. } = self {
            Some(Rect::new(source.x, source.y, width.abs(), height.abs()))
        } else {
            None
        }
    }

    pub fn with_clone_source(&self, s: Point) -> Shape {
        match self {
            Shape::Clone { origin, width, height, .. } => Shape::Clone { origin: *origin, width: *width, height: *height, source: s },
            _ => self.clone(),
        }
    }

    /// Troca entre preenchimento e clonagem (a clonagem nasce com a origem à esquerda da região).
    pub fn as_repair(&self, clone: bool) -> Shape {
        match self {
            Shape::Patch { origin, width, height, .. } if clone => Shape::Clone {
                origin: *origin,
                width: *width,
                height: *height,
                source: Point::new(origin.x - width.abs() - 12.0, origin.y),
            },
            Shape::Clone { origin, width, height, .. } if !clone => Shape::Patch { origin: *origin, width: *width, height: *height, mask: None },
            _ => self.clone(),
        }
    }

    /// Texto editável da forma, se tiver.
    pub fn string(&self) -> Option<&str> {
        match self {
            Shape::Text { string, .. } | Shape::TextBox { string, .. } | Shape::Callout { string, .. } => Some(string),
            _ => None,
        }
    }

    pub fn font_size(&self) -> Option<f64> {
        match self {
            Shape::Text { font_size, .. } | Shape::TextBox { font_size, .. } | Shape::Callout { font_size, .. } => Some(*font_size),
            _ => None,
        }
    }

    pub fn step_number(&self) -> Option<i64> {
        if let Shape::Step { number, .. } = self { Some(*number) } else { None }
    }

    /// Raio efetivo da etapa (o padrão se o ficheiro não o guardou).
    pub fn step_radius(&self) -> Option<f64> {
        if let Shape::Step { radius, .. } = self { Some(radius.unwrap_or(Self::DEFAULT_STEP_RADIUS)) } else { None }
    }

    pub fn with_step_radius(&self, r: f64) -> Shape {
        match self {
            Shape::Step { center, number, .. } => {
                Shape::Step { center: *center, number: *number, radius: Some(r.clamp(Self::STEP_RADIUS_MIN, Self::STEP_RADIUS_MAX)) }
            }
            _ => self.clone(),
        }
    }

    pub fn with_step_number(&self, n: i64) -> Shape {
        match self {
            Shape::Step { center, radius, .. } => Shape::Step { center: *center, number: n, radius: *radius },
            _ => self.clone(),
        }
    }

    /// Intensidade do desfoque gaussiano (só para `Gaussian`).
    pub fn blur_intensity(&self) -> Option<f64> {
        if let Shape::Gaussian { intensity, .. } = self { Some(*intensity) } else { None }
    }

    pub fn with_blur_intensity(&self, i: f64) -> Shape {
        match self {
            Shape::Gaussian { origin, width, height, .. } => Shape::Gaussian { origin: *origin, width: *width, height: *height, intensity: i },
            _ => self.clone(),
        }
    }

    /// Nome do ficheiro da imagem colada (só para `Image`).
    pub fn image_asset(&self) -> Option<&str> {
        if let Shape::Image { asset, .. } = self { Some(asset) } else { None }
    }

    /// Tamanho do bloco da pixelização (só para `Blur`).
    pub fn pixel_size(&self) -> Option<f64> {
        if let Shape::Blur { radius, .. } = self { Some(*radius) } else { None }
    }

    pub fn with_pixel_size(&self, r: f64) -> Shape {
        match self {
            Shape::Blur { origin, width, height, .. } => Shape::Blur { origin: *origin, width: *width, height: *height, radius: r },
            _ => self.clone(),
        }
    }

    pub fn with_string(&self, s: &str) -> Shape {
        let mut out = self.clone();
        match &mut out {
            Shape::Text { string, .. } | Shape::TextBox { string, .. } | Shape::Callout { string, .. } => *string = s.to_string(),
            _ => {}
        }
        out
    }

    pub fn with_font_size(&self, f: f64) -> Shape {
        let mut out = self.clone();
        match &mut out {
            Shape::Text { font_size, .. } | Shape::TextBox { font_size, .. } | Shape::Callout { font_size, .. } => *font_size = f,
            _ => {}
        }
        out
    }

    /// A mesma forma com a altura do corpo `h` (o topo fica no sítio; só caixas: texto, balão, retângulo, elipse).
    pub fn with_body_height(&self, h: f64) -> Shape {
        let mut out = self.clone();
        match &mut out {
            Shape::TextBox { height, .. } | Shape::Callout { height, .. } | Shape::Rect { height, .. } | Shape::Ellipse { height, .. } => *height = h,
            _ => {}
        }
        out
    }

    /// Caixa do balão sem o ponteiro.
    pub fn callout_box(&self) -> Option<Rect> {
        if let Shape::Callout { origin, width, height, .. } = self { Some(norm(*origin, *width, *height)) } else { None }
    }

    /// A caixa do corpo da forma: no balão é a caixa sem o ponteiro; nas outras é `bounds`.
    pub fn body_bounds(&self) -> Rect {
        self.callout_box().unwrap_or_else(|| self.bounds())
    }

    /// Centro à volta do qual a forma roda.
    pub fn rotation_center(&self) -> Point {
        self.body_bounds().center()
    }

    /// O ponto da forma que não se mexe ao arrastar a alça `index` (o canto oposto, a outra ponta); `None` se não há.
    pub fn fixed_point(&self, index: usize) -> Option<Point> {
        let h = self.handles();
        match self {
            Shape::Arrow { .. } | Shape::Line { .. } | Shape::Zigzag { .. } => if index <= 1 { h.get(1 - index).copied() } else { None },
            // (a alça do meio não tem ponto fixo)
            Shape::Curve { .. } | Shape::CurvedArrow { .. } => if index < 2 { h.get(1 - index).copied() } else { None },
            Shape::Callout { .. } | Shape::Clone { .. } => if index < 4 && h.len() >= 4 { Some(h[(index + 2) % 4]) } else { None },
            Shape::Text { .. } => None,
            _ => if h.len() >= 4 && index < h.len() { Some(h[(index + 2) % 4]) } else { None },
        }
    }

    /// Caixa envolvente aproximada, em coordenadas da imagem.
    pub fn bounds(&self) -> Rect {
        match self {
            Shape::Arrow { from: a, to: b } | Shape::Line { from: a, to: b } | Shape::Zigzag { from: a, to: b } => {
                Rect::new(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
            }
            Shape::Curve { from, to, control } | Shape::CurvedArrow { from, to, control } => bounds_of(&Shape::curve_points(*from, *to, *control, 24)),
            Shape::Rect { origin, width, height }
            | Shape::Ellipse { origin, width, height }
            | Shape::Highlight { origin, width, height }
            | Shape::Blur { origin, width, height, .. }
            | Shape::TextBox { origin, width, height, .. }
            | Shape::Gaussian { origin, width, height, .. }
            | Shape::Image { origin, width, height, .. }
            | Shape::Stamp { origin, width, height, .. }
            | Shape::Patch { origin, width, height, .. }
            | Shape::Clone { origin, width, height, .. }
            | Shape::Erase { origin, width, height, .. }
            | Shape::Fill { origin, width, height, .. } => norm(*origin, *width, *height),
            Shape::Text { origin, string, font_size } => {
                // estimativa (formato antigo): a app macOS conta carateres compostos, aqui contam-se pontos de código
                let lines: Vec<&str> = string.split('\n').collect();
                let longest = lines.iter().map(|l| l.chars().count()).max().unwrap_or(1);
                let width = longest.max(1) as f64 * font_size * 0.6;
                let height = lines.len() as f64 * font_size * 1.25;
                Rect::new(origin.x, origin.y, width, height)
            }
            Shape::Step { center, radius, .. } => {
                let r = radius.unwrap_or(Self::DEFAULT_STEP_RADIUS);
                Rect::new(center.x - r, center.y - r, 2.0 * r, 2.0 * r)
            }
            Shape::Callout { origin, width, height, tail, .. } => norm(*origin, *width, *height).union(&Rect::new(tail.x, tail.y, 0.0, 0.0)),
        }
    }

    /// Aplica `m` a todos os pontos da forma (o tamanho fica como está).
    fn map_points(&self, m: impl Fn(Point) -> Point) -> Shape {
        let mut out = self.clone();
        match &mut out {
            Shape::Arrow { from, to } | Shape::Line { from, to } | Shape::Zigzag { from, to } => {
                *from = m(*from);
                *to = m(*to);
            }
            Shape::Curve { from, to, control } | Shape::CurvedArrow { from, to, control } => {
                *from = m(*from);
                *to = m(*to);
                *control = m(*control);
            }
            Shape::Rect { origin, .. }
            | Shape::Ellipse { origin, .. }
            | Shape::Text { origin, .. }
            | Shape::TextBox { origin, .. }
            | Shape::Highlight { origin, .. }
            | Shape::Blur { origin, .. }
            | Shape::Gaussian { origin, .. }
            | Shape::Image { origin, .. }
            | Shape::Stamp { origin, .. }
            | Shape::Patch { origin, .. }
            | Shape::Erase { origin, .. }
            | Shape::Fill { origin, .. } => *origin = m(*origin),
            Shape::Step { center, .. } => *center = m(*center),
            Shape::Callout { origin, tail, .. } => {
                *origin = m(*origin);
                *tail = m(*tail);
            }
            Shape::Clone { origin, source, .. } => {
                *origin = m(*origin);
                *source = m(*source);
            }
        }
        out
    }

    pub fn translated(&self, dx: f64, dy: f64) -> Shape {
        self.map_points(|p| Point::new(p.x + dx, p.y + dy))
    }

    /// A forma escalada por `k` à volta de `c` (tudo cresce: posição, tamanho, letra, raio da etapa).
    pub fn scaled(&self, k: f64, c: Point) -> Shape {
        let mut out = self.map_points(|p| Point::new(c.x + (p.x - c.x) * k, c.y + (p.y - c.y) * k));
        match &mut out {
            Shape::Rect { width, height, .. }
            | Shape::Ellipse { width, height, .. }
            | Shape::Highlight { width, height, .. }
            | Shape::Blur { width, height, .. }
            | Shape::Gaussian { width, height, .. }
            | Shape::Image { width, height, .. }
            | Shape::Stamp { width, height, .. }
            | Shape::Patch { width, height, .. }
            | Shape::Clone { width, height, .. }
            | Shape::Erase { width, height, .. }
            | Shape::Fill { width, height, .. } => {
                *width *= k;
                *height *= k;
            }
            Shape::TextBox { width, height, font_size, .. } | Shape::Callout { width, height, font_size, .. } => {
                *width *= k;
                *height *= k;
                *font_size *= k;
            }
            Shape::Text { font_size, .. } => *font_size *= k,
            Shape::Step { radius, .. } => *radius = Some(radius.unwrap_or(Self::DEFAULT_STEP_RADIUS) * k),
            Shape::Arrow { .. } | Shape::Line { .. } | Shape::Zigzag { .. } | Shape::Curve { .. } | Shape::CurvedArrow { .. } => {}
        }
        out
    }

    /// `true` se o ponto toca na forma (com tolerância em pixels da imagem).
    pub fn hits(&self, p: Point, t: f64) -> bool {
        match self {
            Shape::Arrow { from, to } | Shape::Line { from, to } | Shape::Zigzag { from, to } => Shape::distance_to_segment(p, *from, *to) <= t,
            Shape::Curve { from, to, control } | Shape::CurvedArrow { from, to, control } => {
                let pts = Shape::curve_points(*from, *to, *control, 24);
                pts.windows(2).any(|w| Shape::distance_to_segment(p, w[0], w[1]) <= t)
            }
            Shape::Callout { origin, width, height, tail, .. } => {
                let b = norm(*origin, *width, *height);
                b.inset_by(-t, -t).contains(p) || Shape::distance_to_segment(p, b.center(), *tail) <= t
            }
            _ => self.bounds().inset_by(-t, -t).contains(p),
        }
    }

    pub fn distance_to_segment(p: Point, a: Point, b: Point) -> f64 {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len2 = dx * dx + dy * dy;
        let mut t = 0.0;
        if len2 > 0.0 {
            t = (((p.x - a.x) * dx + (p.y - a.y) * dy) / len2).clamp(0.0, 1.0);
        }
        let ex = p.x - (a.x + t * dx);
        let ey = p.y - (a.y + t * dy);
        (ex * ex + ey * ey).sqrt()
    }

    /// Pontos ao longo do arco quadrático `a → b` com controlo `c` (para caixa, toque e desenho).
    pub fn curve_points(a: Point, b: Point, c: Point, steps: usize) -> Vec<Point> {
        (0..=steps)
            .map(|i| {
                let t = i as f64 / steps as f64;
                let u = 1.0 - t;
                Point::new(u * u * a.x + 2.0 * u * t * c.x + t * t * b.x, u * u * a.y + 2.0 * u * t * c.y + t * t * b.y)
            })
            .collect()
    }

    /// O controlo com que uma curva nasce: o meio, afastado para o lado (um quarto do comprimento), para já se ver curva.
    pub fn default_control(a: Point, b: Point) -> Point {
        let dx = b.x - a.x;
        let dy = b.y - a.y;
        let len = (dx * dx + dy * dy).sqrt();
        if len <= 0.0 {
            return Point::new(a.x, a.y - 20.0);
        }
        Point::new((a.x + b.x) / 2.0 - dy / len * len * 0.25, (a.y + b.y) / 2.0 + dx / len * len * 0.25)
    }

    /// É uma linha ou seta, reta ou curva?
    pub fn is_line_like(&self) -> bool {
        matches!(self, Shape::Line { .. } | Shape::Arrow { .. } | Shape::Curve { .. } | Shape::CurvedArrow { .. })
    }

    pub fn is_curved(&self) -> bool {
        matches!(self, Shape::Curve { .. } | Shape::CurvedArrow { .. })
    }

    /// Linha/seta reta ↔ curva (a curva nasce com o controlo por omissão; a reta perde-o).
    pub fn with_curved(&self, on: bool) -> Shape {
        match self {
            Shape::Line { from, to } if on => Shape::Curve { from: *from, to: *to, control: Shape::default_control(*from, *to) },
            Shape::Arrow { from, to } if on => Shape::CurvedArrow { from: *from, to: *to, control: Shape::default_control(*from, *to) },
            Shape::Curve { from, to, .. } if !on => Shape::Line { from: *from, to: *to },
            Shape::CurvedArrow { from, to, .. } if !on => Shape::Arrow { from: *from, to: *to },
            _ => self.clone(),
        }
    }

    /// Pontos de redimensionamento (extremos das linhas/setas, cantos das formas, ponteiro do balão).
    pub fn handles(&self) -> Vec<Point> {
        match self {
            Shape::Arrow { from, to } | Shape::Line { from, to } | Shape::Zigzag { from, to } => vec![*from, *to],
            // 3.ª alça: o meio da curva
            Shape::Curve { from, to, control } | Shape::CurvedArrow { from, to, control } => vec![*from, *to, *control],
            Shape::Callout { origin, width, height, tail, .. } => {
                let mut h = norm(*origin, *width, *height).corners().to_vec();
                h.push(*tail);
                h
            }
            // 5.ª alça: a origem da clonagem
            Shape::Clone { width, height, source, .. } => {
                let mut h = self.bounds().corners().to_vec();
                h.push(Point::new(source.x + width.abs() / 2.0, source.y + height.abs() / 2.0));
                h
            }
            Shape::Text { .. } => Vec::new(),
            // (na etapa são os 4 cantos: o círculo cresce mantendo a proporção)
            _ => self.bounds().corners().to_vec(),
        }
    }

    /// Índice da alça junto ao ponto, se existir.
    pub fn handle_at(&self, p: Point, t: f64) -> Option<usize> {
        self.handles().iter().position(|h| (h.x - p.x).abs() <= t && (h.y - p.y).abs() <= t)
    }

    /// Move a alça `index` para `p`; nas formas retangulares o canto oposto fica fixo. Com `keep_aspect` (imagens
    /// coladas), a caixa mantém a proporção, como o carimbo.
    pub fn moving_handle(&self, index: usize, p: Point, keep_aspect: bool) -> Shape {
        let rect_from = |fixed: Point| (Point::new(fixed.x.min(p.x), fixed.y.min(p.y)), (fixed.x - p.x).abs(), (fixed.y - p.y).abs());
        let h = self.handles();

        if keep_aspect && index < h.len() {
            if let Shape::Image { asset, .. } = self {
                let b = self.bounds();
                let stamp = Shape::Stamp { origin: b.origin_point(), width: b.width, height: b.height, symbol: String::new() };
                if let Shape::Stamp { origin, width, height, .. } = stamp.moving_handle(index, p, false) {
                    return Shape::Image { origin, width, height, asset: asset.clone() };
                }
            }
        }

        match self {
            Shape::Arrow { from, to } => if index == 0 { Shape::Arrow { from: p, to: *to } } else { Shape::Arrow { from: *from, to: p } },
            Shape::Line { from, to } => if index == 0 { Shape::Line { from: p, to: *to } } else { Shape::Line { from: *from, to: p } },
            Shape::Zigzag { from, to } => if index == 0 { Shape::Zigzag { from: p, to: *to } } else { Shape::Zigzag { from: *from, to: p } },
            Shape::Curve { from, to, control } => match index {
                0 => Shape::Curve { from: p, to: *to, control: *control },
                1 => Shape::Curve { from: *from, to: p, control: *control },
                _ => Shape::Curve { from: *from, to: *to, control: p },
            },
            Shape::CurvedArrow { from, to, control } => match index {
                0 => Shape::CurvedArrow { from: p, to: *to, control: *control },
                1 => Shape::CurvedArrow { from: *from, to: p, control: *control },
                _ => Shape::CurvedArrow { from: *from, to: *to, control: p },
            },
            Shape::Clone { width: w0, height: h0, source, .. } => {
                if index == 4 {
                    return Shape::Clone {
                        origin: self.bounds().origin_point(),
                        width: *w0,
                        height: *h0,
                        source: Point::new(p.x - w0.abs() / 2.0, p.y - h0.abs() / 2.0),
                    };
                }
                if index >= 4 {
                    return self.clone();
                }
                let (origin, width, height) = rect_from(h[(index + 2) % 4]);
                Shape::Clone { origin, width, height, source: *source }
            }
            Shape::Stamp { symbol, .. } => {
                // o carimbo mantém a proporção: o canto oposto fica fixo e o tamanho segue a maior das duas distâncias
                if index >= h.len() {
                    return self.clone();
                }
                let fixed = h[(index + 2) % 4];
                let b = self.bounds();
                let ratio = b.width / b.height.max(1e-6);
                let dx = p.x - fixed.x;
                let dy = p.y - fixed.y;
                let w = dx.abs().max(dy.abs() * ratio).max(8.0);
                let hh = w / ratio;
                let sx = sign(dx, h[index].x, fixed.x);
                let sy = sign(dy, h[index].y, fixed.y);
                Shape::Stamp {
                    origin: Point::new(fixed.x.min(fixed.x + sx * w), fixed.y.min(fixed.y + sy * hh)),
                    width: w,
                    height: hh,
                    symbol: symbol.clone(),
                }
            }
            Shape::Rect { .. }
            | Shape::Ellipse { .. }
            | Shape::Highlight { .. }
            | Shape::Blur { .. }
            | Shape::TextBox { .. }
            | Shape::Gaussian { .. }
            | Shape::Image { .. }
            | Shape::Patch { .. }
            | Shape::Erase { .. }
            | Shape::Fill { .. } => {
                if index >= h.len() {
                    return self.clone();
                }
                let (o, w, hh) = rect_from(h[(index + 2) % 4]);
                let mut out = self.clone();
                match &mut out {
                    Shape::Rect { origin, width, height }
                    | Shape::Ellipse { origin, width, height }
                    | Shape::Highlight { origin, width, height }
                    | Shape::Blur { origin, width, height, .. }
                    | Shape::TextBox { origin, width, height, .. }
                    | Shape::Gaussian { origin, width, height, .. }
                    | Shape::Image { origin, width, height, .. }
                    | Shape::Patch { origin, width, height, .. }
                    | Shape::Erase { origin, width, height, .. }
                    | Shape::Fill { origin, width, height, .. } => {
                        *origin = o;
                        *width = w;
                        *height = hh;
                    }
                    _ => {}
                }
                out
            }
            Shape::Callout { origin, width, height, tail, string, font_size } => {
                if index == 4 {
                    let b = norm(*origin, *width, *height);
                    return Shape::Callout { origin: b.origin_point(), width: b.width, height: b.height, tail: p, string: string.clone(), font_size: *font_size };
                }
                if index >= 4 {
                    return self.clone();
                }
                let (o, w, hh) = rect_from(h[(index + 2) % 4]);
                Shape::Callout { origin: o, width: w, height: hh, tail: *tail, string: string.clone(), font_size: *font_size }
            }
            Shape::Step { number, .. } => {
                if index >= h.len() {
                    return self.clone();
                }
                // O canto oposto fica fixo; o círculo cresce em proporção (sempre quadrado envolvente = círculo).
                let fixed = h[(index + 2) % 4];
                let dx = p.x - fixed.x;
                let dy = p.y - fixed.y;
                let toward = h[index];
                let sx = sign(dx, toward.x, fixed.x);
                let sy = sign(dy, toward.y, fixed.y);
                let side = dx.abs().max(dy.abs()).clamp(2.0 * Self::STEP_RADIUS_MIN, 2.0 * Self::STEP_RADIUS_MAX);
                Shape::Step { center: Point::new(fixed.x + sx * side / 2.0, fixed.y + sy * side / 2.0), number: *number, radius: Some(side / 2.0) }
            }
            Shape::Text { .. } => self.clone(),
        }
    }
}

impl Annotation {
    /// Do documento para o referencial da forma (desfaz a rotação).
    pub fn to_local(&self, p: Point) -> Point {
        geometry::rotate(p, self.shape.rotation_center(), -self.rotation)
    }

    /// Do referencial da forma para o documento (aplica a rotação).
    pub fn to_world(&self, p: Point) -> Point {
        geometry::rotate(p, self.shape.rotation_center(), self.rotation)
    }

    /// `true` se o ponto (do documento) toca na forma rodada.
    pub fn hits(&self, p: Point, t: f64) -> bool {
        self.shape.hits(self.to_local(p), t)
    }

    /// Alças no documento (já rodadas).
    pub fn handle_points(&self) -> Vec<Point> {
        self.shape.handles().into_iter().map(|p| self.to_world(p)).collect()
    }

    pub fn handle_at(&self, p: Point, t: f64) -> Option<usize> {
        self.shape.handle_at(self.to_local(p), t)
    }

    /// Move a alça `index` para o ponto `p` do documento. Com rotação, o canto oposto (ou a outra ponta) fica no
    /// mesmo sítio do documento, como se espera ao redimensionar um objeto rodado.
    pub fn moving_handle(&self, index: usize, p: Point, keep_aspect: bool) -> Annotation {
        let mut out = self.clone();
        let local = self.to_local(p);
        let fixed = self.shape.fixed_point(index);
        let before = fixed.map(|f| self.to_world(f));
        out.shape = self.shape.moving_handle(index, local, keep_aspect);
        if self.rotation != 0.0 {
            if let (Some(fixed), Some(before)) = (fixed, before) {
                let after = out.to_world(fixed);
                out.shape = out.shape.translated(before.x - after.x, before.y - after.y);
            }
        }
        out
    }

    /// Caixa que o objeto realmente ocupa, incluindo a espessura da linha.
    pub fn paint_bounds(&self) -> Rect {
        let b = self.shape.bounds();
        let pad = match self.shape {
            Shape::Highlight { .. }
            | Shape::Blur { .. }
            | Shape::Gaussian { .. }
            | Shape::Image { .. }
            | Shape::Step { .. }
            | Shape::Stamp { .. }
            | Shape::Patch { .. }
            | Shape::Clone { .. }
            | Shape::Erase { .. }
            | Shape::Fill { .. } => 0.0,
            _ => if self.style.line_visible { self.style.line_width / 2.0 } else { 0.0 },
        };
        b.inset_by(-pad, -pad)
    }

    /// Caixa envolvente no documento, com a rotação e a espessura da linha.
    pub fn world_bounds(&self) -> Rect {
        let b = self.paint_bounds();
        if self.rotation == 0.0 {
            return b;
        }
        let c = self.shape.rotation_center();
        bounds_of(&b.corners().map(|p| geometry::rotate(p, c, self.rotation)))
    }

    /// O elemento escalado por `k` à volta de `c` (a letra do retângulo/elipse também cresce).
    pub fn scaled(&self, k: f64, c: Point) -> Annotation {
        let mut out = self.clone();
        out.shape = self.shape.scaled(k, c);
        if matches!(self.shape, Shape::Rect { .. } | Shape::Ellipse { .. }) {
            if let Some(f) = self.style.text.size {
                out.style.text.size = Some(f * k);
            }
        }
        out
    }

    /// O elemento rodado por `d` graus à volta de `c` (o centro do elemento gira à volta de `c` e ele roda sobre si).
    pub fn rotated(&self, d: f64, c: Point) -> Annotation {
        let mut out = self.clone();
        let before = self.shape.rotation_center();
        let after = geometry::rotate(before, c, d);
        out.shape = self.shape.translated(after.x - before.x, after.y - before.y);
        out.rotation = geometry::normalized_degrees(self.rotation + d);
        out
    }

    /// Texto editável no objeto, se a forma o suporta (vazio ≠ não suportado).
    pub fn editable_string(&self) -> Option<&str> {
        match self.shape {
            Shape::Rect { .. } | Shape::Ellipse { .. } => Some(&self.caption),
            _ => self.shape.string(),
        }
    }

    pub fn set_editable_string(&mut self, s: &str) {
        match self.shape {
            Shape::Rect { .. } | Shape::Ellipse { .. } => self.caption = s.to_string(),
            _ => self.shape = self.shape.with_string(s),
        }
    }

    /// Margem entre a caixa e o texto.
    pub const TEXT_PAD_X: f64 = 10.0;
    pub const TEXT_PAD_Y: f64 = 8.0;

    /// Área onde o texto do objeto é desenhado/editado (`None` se o objeto não tem caixa de texto).
    /// Na elipse usa-se o retângulo inscrito.
    pub fn text_area(&self) -> Option<Rect> {
        let pad = |r: Rect| r.inset_by(Self::TEXT_PAD_X, Self::TEXT_PAD_Y);
        match self.shape {
            Shape::TextBox { .. } | Shape::Rect { .. } => Some(pad(self.shape.bounds())),
            Shape::Callout { .. } => self.shape.callout_box().map(pad),
            Shape::Ellipse { .. } => {
                let b = self.shape.bounds();
                Some(pad(b.inset_by(b.width * 0.146, b.height * 0.146)))
            }
            _ => None,
        }
    }

    /// Texto antigo (sem caixa): converte-se em caixa de texto ao editar.
    pub fn convert_legacy_text(&mut self) {
        if let Shape::Text { origin, string, font_size } = &self.shape {
            let b = self.shape.bounds();
            self.shape = Shape::TextBox {
                origin: *origin,
                width: (b.width + 24.0).max(160.0),
                height: b.height + 16.0,
                string: string.clone(),
                font_size: *font_size,
            };
            if self.style.text.color_hex.is_none() {
                self.style.text.color_hex = Some(self.style.color_hex.clone());
            }
            self.style.line_visible = false;
        }
    }

    /// Define o tamanho da letra onde ele vive (na forma, ou no formato de texto em retângulo/elipse).
    pub fn set_effective_font_size(&mut self, f: f64) {
        match self.shape {
            Shape::Rect { .. } | Shape::Ellipse { .. } => {
                if self.style.text.size.is_some() || !self.caption.is_empty() {
                    self.style.text.size = Some(f);
                }
            }
            Shape::Text { .. } | Shape::TextBox { .. } | Shape::Callout { .. } => self.shape = self.shape.with_font_size(f),
            _ => {}
        }
    }

    /// Tamanho da letra: o da forma ou, em retângulo/elipse, o do formato de texto.
    pub fn effective_font_size(&self) -> Option<f64> {
        match self.shape {
            Shape::Rect { .. } | Shape::Ellipse { .. } => Some(self.style.text.size.unwrap_or(20.0)),
            _ => self.shape.font_size(),
        }
    }
}
