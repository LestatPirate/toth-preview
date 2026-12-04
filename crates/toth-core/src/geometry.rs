// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

impl Point {
    pub const fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
}

/// Retângulo do núcleo (não depende de nenhuma biblioteca gráfica).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl Rect {
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Rect { x, y, width, height }
    }
    pub fn min_x(&self) -> f64 {
        self.x
    }
    pub fn min_y(&self) -> f64 {
        self.y
    }
    pub fn max_x(&self) -> f64 {
        self.x + self.width
    }
    pub fn max_y(&self) -> f64 {
        self.y + self.height
    }
    pub fn origin_point(&self) -> Point {
        Point::new(self.x, self.y)
    }
    pub fn center(&self) -> Point {
        Point::new(self.x + self.width / 2.0, self.y + self.height / 2.0)
    }
    pub fn inset_by(&self, dx: f64, dy: f64) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.width - 2.0 * dx, self.height - 2.0 * dy)
    }
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.min_x() && p.x <= self.max_x() && p.y >= self.min_y() && p.y <= self.max_y()
    }
    pub fn union(&self, o: &Rect) -> Rect {
        let x0 = self.min_x().min(o.min_x());
        let y0 = self.min_y().min(o.min_y());
        Rect::new(x0, y0, self.max_x().max(o.max_x()) - x0, self.max_y().max(o.max_y()) - y0)
    }
    /// `true` se as duas caixas se sobrepõem (com área, não só a tocar-se na borda).
    pub fn intersects(&self, o: &Rect) -> bool {
        self.min_x() < o.max_x()
            && o.min_x() < self.max_x()
            && self.min_y() < o.max_y()
            && o.min_y() < self.max_y()
    }
    pub(crate) fn corners(&self) -> [Point; 4] {
        [
            Point::new(self.min_x(), self.min_y()),
            Point::new(self.max_x(), self.min_y()),
            Point::new(self.max_x(), self.max_y()),
            Point::new(self.min_x(), self.max_y()),
        ]
    }
}

/// Caixa que envolve um conjunto de pontos (não vazio).
pub(crate) fn bounds_of(points: &[Point]) -> Rect {
    let mut x0 = f64::INFINITY;
    let mut y0 = f64::INFINITY;
    let mut x1 = f64::NEG_INFINITY;
    let mut y1 = f64::NEG_INFINITY;
    for p in points {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    Rect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Roda `p` à volta de `c` por `degrees` (sentido dos ponteiros do relógio, com o eixo y para baixo).
pub fn rotate(p: Point, around: Point, degrees: f64) -> Point {
    if degrees == 0.0 {
        return p;
    }
    let a = degrees * std::f64::consts::PI / 180.0;
    // múltiplos de 90° exatos (sem os restos de vírgula flutuante do seno/cosseno, que arredondariam as caixas para fora)
    fn clean(v: f64) -> f64 {
        if v.abs() < 1e-12 {
            0.0
        } else if (v.abs() - 1.0).abs() < 1e-12 {
            if v < 0.0 { -1.0 } else { 1.0 }
        } else {
            v
        }
    }
    let s = clean(a.sin());
    let co = clean(a.cos());
    let dx = p.x - around.x;
    let dy = p.y - around.y;
    Point::new(around.x + dx * co - dy * s, around.y + dx * s + dy * co)
}

/// Caixa envolvente de `r` rodado por `degrees` à volta do seu centro.
pub fn bounding_box(r: &Rect, degrees: f64) -> Rect {
    if degrees == 0.0 {
        return *r;
    }
    let c = r.center();
    let pts = r.corners().map(|p| rotate(p, c, degrees));
    bounds_of(&pts)
}

/// Graus no intervalo (-180, 180], com os valores quase inteiros arredondados.
pub fn normalized_degrees(d: f64) -> f64 {
    let mut v = d % 360.0;
    if v <= -180.0 {
        v += 360.0;
    } else if v > 180.0 {
        v -= 360.0;
    }
    let r = v.round();
    if (v - r).abs() < 1e-9 {
        if r == 0.0 { 0.0 } else { r }
    } else {
        v
    }
}

/// Ângulo (graus) do ponto `p` visto do centro `c`, com 0° para a direita e 90° para baixo.
pub fn degrees_between(c: Point, p: Point) -> f64 {
    (p.y - c.y).atan2(p.x - c.x) * 180.0 / std::f64::consts::PI
}
