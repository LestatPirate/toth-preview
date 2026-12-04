// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Junção de capturas sucessivas de uma região que vai rolando (captura por rolagem). Porta de `ScrollStitch.swift`.
//! Trabalha sobre bytes RGBA, sem depender de nenhuma API gráfica.
//!
//! O utilizador rola à vontade (para qualquer lado, voltando atrás se quiser) e a app vai recebendo capturas da
//! região. Entre duas capturas seguidas mede-se quanto o conteúdo andou, num eixo de cada vez (procurando o
//! deslocamento em que as linhas ou colunas coincidem), e cada captura é «carimbada» numa tela que cresce para
//! todos os lados; só se preenchem os píxeis ainda vazios, por isso passar outra vez pela mesma zona não estraga
//! nada. Faixas fixas (cabeçalho, rodapé, barras) são detetadas por não mudarem e voltam a juntar-se uma só vez,
//! nas pontas.

use std::collections::{BTreeSet, HashMap, HashSet};

/// Imagem RGBA de 8 bits (4 bytes por píxel, linha a linha, origem no canto superior esquerdo).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PixelFrame {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl PixelFrame {
    pub fn new(width: usize, height: usize, rgba: Vec<u8>) -> Self {
        assert_eq!(rgba.len(), width * height * 4, "tamanho de bytes inválido");
        PixelFrame { width, height, rgba }
    }

    /// `true` se as duas imagens são praticamente iguais (amostra uma grelha de píxeis; tolera ruído mínimo).
    pub fn is_approximately_equal(&self, other: &PixelFrame, tolerance: i32) -> bool {
        if self.width != other.width || self.height != other.height {
            return false;
        }
        let (sx, sy) = ((self.width / 64).max(1), (self.height / 64).max(1));
        let (mut total, mut same) = (0usize, 0usize);
        for y in (0..self.height).step_by(sy) {
            for x in (0..self.width).step_by(sx) {
                let i = (y * self.width + x) * 4;
                total += 1;
                if (0..3).all(|c| (self.rgba[i + c] as i32 - other.rgba[i + c] as i32).abs() <= tolerance) {
                    same += 1;
                }
            }
        }
        total > 0 && same as f64 / total as f64 >= 0.999
    }
}

/// Plano de cinzentos (para comparar mais depressa).
#[derive(Clone)]
struct GrayPlane {
    width: usize,
    height: usize,
    px: Vec<u8>,
}

impl GrayPlane {
    fn from_frame(f: &PixelFrame) -> Self {
        let px = f.rgba.chunks_exact(4).map(|p| ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8).collect();
        GrayPlane { width: f.width, height: f.height, px }
    }

    /// Reduz por `f` em cada eixo (média de cada bloco): apaga diferenças de meio píxel e ruído.
    fn downsampled(&self, f: usize) -> GrayPlane {
        if f <= 1 {
            return self.clone();
        }
        let (nw, nh) = (self.width / f, self.height / f);
        let area = (f * f) as u32;
        let mut out = vec![0u8; nw * nh];
        for y in 0..nh {
            for x in 0..nw {
                let mut sum = 0u32;
                for dy in 0..f {
                    let row = (y * f + dy) * self.width + x * f;
                    sum += self.px[row..row + f].iter().map(|&v| v as u32).sum::<u32>();
                }
                out[y * nw + x] = (sum / area) as u8;
            }
        }
        GrayPlane { width: nw, height: nh, px: out }
    }

    /// Troca linhas por colunas.
    fn transposed(&self) -> GrayPlane {
        let mut out = vec![0u8; self.px.len()];
        for y in 0..self.height {
            for x in 0..self.width {
                out[x * self.height + y] = self.px[y * self.width + x];
            }
        }
        GrayPlane { width: self.height, height: self.width, px: out }
    }

    #[inline]
    fn at(&self, x: usize, y: usize) -> i32 {
        self.px[y * self.width + x] as i32
    }
}

/// Cinzentos em tamanho real e reduzidos (para a procura grosseira).
#[derive(Clone)]
struct GrayPyramid {
    full: GrayPlane,
    coarse: GrayPlane,
    factor: usize,
}

impl GrayPyramid {
    fn new(full: GrayPlane) -> Self {
        let factor = if full.height >= 600 && full.width >= 600 {
            4
        } else if full.height >= 200 && full.width >= 200 {
            2
        } else {
            1
        };
        let coarse = full.downsampled(factor);
        GrayPyramid { full, coarse, factor }
    }

    fn transposed(&self) -> GrayPyramid {
        GrayPyramid { full: self.full.transposed(), coarse: self.coarse.transposed(), factor: self.factor }
    }
}

/// Diferença de cinzento aceite como «igual» ao detetar faixas fixas (d = 0).
const FIXED_TOLERANCE: i32 = 6;

#[derive(Clone)]
struct Analysis {
    unchanged: bool,
    /// Fração de píxeis amostrados iguais sem deslocamento.
    same_fraction: f64,
    /// Faixas iguais sem deslocamento (para carimbar com prioridade baixa).
    fixed_top: usize,
    fixed_bottom: usize,
    /// Idem, sem as linhas uniformes (para procurar o deslocamento: linhas em branco não contam).
    match_top: usize,
    match_bottom: usize,
    /// Colunas usadas para comparar (sem as fixas), amostradas.
    columns: Vec<usize>,
    /// Todas as colunas equivalentes (para o refinamento).
    dense: Vec<usize>,
}

fn sample_columns(w: usize) -> Vec<usize> {
    let s = (w / 96).max(1);
    (s / 2..w).step_by(s).collect()
}

/// Fica com um em cada `k` elementos, de forma a não passar de `cap`.
fn thin(items: Vec<usize>, cap: usize) -> Vec<usize> {
    if items.len() <= cap {
        return items;
    }
    let k = items.len().div_ceil(cap);
    items.into_iter().step_by(k).collect()
}

/// Compara as duas imagens sem deslocamento: diz se são iguais e quais as faixas que não mudam.
fn analyze(a: &GrayPlane, b: &GrayPlane) -> Analysis {
    let (w, h) = (a.width, a.height);
    let xs = sample_columns(w);
    let mut row_same = vec![false; h];
    let (mut same_count, mut total) = (0usize, 0usize);
    for y in 0..h {
        let s = xs.iter().filter(|&&x| (a.at(x, y) - b.at(x, y)).abs() <= FIXED_TOLERANCE).count();
        same_count += s;
        total += xs.len();
        // tolera um elemento a piscar (relógio, cursor) dentro da faixa
        row_same[y] = s as f64 >= 0.96 * xs.len() as f64;
    }
    let same_fraction = if total > 0 { same_count as f64 / total as f64 } else { 1.0 };
    let unchanged = same_fraction >= 0.998;

    let cap = (h as f64 * 0.3) as usize;
    let mut top = 0;
    while top < cap && row_same[top] {
        top += 1;
    }
    let mut bottom = 0;
    while bottom < cap && row_same[h - 1 - bottom] {
        bottom += 1;
    }

    // Para procurar o deslocamento só contam as faixas com conteúdo: margens em branco iguais nas duas imagens
    // não são «cabeçalho», e se contassem encolhiam a zona de procura.
    let uniform = |y: usize| {
        let (mut lo, mut hi) = (255, 0);
        for &x in &xs {
            let v = b.at(x, y);
            lo = lo.min(v);
            hi = hi.max(v);
        }
        hi - lo <= 20
    };
    let (mut match_top, mut match_bottom) = (top, bottom);
    while match_top > 0 && uniform(match_top - 1) {
        match_top -= 1;
    }
    while match_bottom > 0 && uniform(h - match_bottom) {
        match_bottom -= 1;
    }

    // colunas que não mudam em (quase) nenhuma linha: barras laterais fixas
    let mut usable: Vec<usize> = Vec::new();
    let ystep = ((h - top - bottom) / 120).max(1);
    for &x in &xs {
        let (mut s, mut n) = (0usize, 0usize);
        let mut y = top;
        while y < h - bottom {
            if (a.at(x, y) - b.at(x, y)).abs() <= FIXED_TOLERANCE {
                s += 1;
            }
            n += 1;
            y += ystep;
        }
        if n == 0 || (s as f64 / n as f64) < 0.98 {
            usable.push(x);
        }
    }
    if usable.len() < 8 {
        usable = xs.clone();
    }
    // todas as colunas cuja amostra mais próxima não é fixa
    let stride = (w / 96).max(1);
    let ok: HashSet<usize> = usable.iter().copied().collect();
    let dense = (0..w).filter(|&x| ok.contains(&xs[(x / stride).min(xs.len() - 1)])).collect();
    Analysis { unchanged, same_fraction, fixed_top: top, fixed_bottom: bottom, match_top, match_bottom, columns: usable, dense }
}

/// Linhas que informam sobre a posição vertical: têm contraste e mudam em relação às vizinhas. (Uma linha dentro
/// de um gradiente horizontal liso tem contraste mas é igual à de cima e à de baixo: alinha com tudo.)
fn informative_rows(p: &GrayPlane, lo: usize, hi: usize, threshold: i32, cols: &[usize], cap: usize, step: usize) -> Vec<usize> {
    let (mut rows, mut contrast_only) = (Vec::new(), Vec::new());
    for y in lo..hi {
        let (mut mn, mut mx, mut vert) = (255, 0, 0i64);
        let y2: Option<usize> = if y + step < p.height { Some(y + step) } else { y.checked_sub(step) };
        for &x in cols {
            let v = p.at(x, y);
            mn = mn.min(v);
            mx = mx.max(v);
            if let Some(y2) = y2 {
                vert += (v - p.at(x, y2)).abs() as i64;
            }
        }
        if mx - mn > threshold {
            contrast_only.push(y);
            if vert as f64 / cols.len().max(1) as f64 >= 0.5 {
                rows.push(y);
            }
        }
    }
    // Zona quase toda lisa (caixas de cor, fundos): sem linhas que variem na vertical, valem as de contraste.
    if rows.len() < 12 {
        rows = contrast_only;
    }
    thin(rows, cap)
}

/// Deslocamento (com sinal) de `next` em relação a `prev` ao longo das linhas: `> 0` = o conteúdo subiu esse
/// número de píxeis (`next[y] ≈ prev[y + shift]`); `< 0` = desceu.
///
/// Em vez de exigir que as linhas coincidam quase na perfeição (um navegador desenha o conteúdo rolado com meios
/// píxeis e ruído, e isso nunca coincide), mede-se o erro médio de cada deslocamento: primeiro nas imagens
/// reduzidas (a média apaga o meio píxel), depois refina-se ao píxel. Só aceita se o melhor deslocamento for
/// claramente melhor do que o típico (sem isso, não há alinhamento fiável).
/// `hint`: último deslocamento com sinal; desempata conteúdo repetido pela continuidade do movimento.
fn estimate(prev: &GrayPyramid, next: &GrayPyramid, top: usize, bottom: usize, columns: &[usize], dense: &[usize], hint: Option<i64>) -> Option<i64> {
    let f = next.factor;
    let (cw, ch) = (next.coarse.width, next.coarse.height);
    let c_top = top.div_ceil(f);
    let c_end = ch as i64 - bottom.div_ceil(f) as i64;
    let region = c_end - c_top as i64;
    if region < 12 || columns.is_empty() {
        return None;
    }
    let c_end = c_end as usize;
    let region = region as usize;

    let cc: Vec<usize> = columns.iter().map(|&x| (x / f).min(cw - 1)).collect::<BTreeSet<_>>().into_iter().collect();
    let cc = thin(cc, 80);

    let min_overlap = (region / 10).max(8);
    if region <= min_overlap {
        return None;
    }
    let max_d = region - min_overlap;

    // erros por deslocamento: índice `i` para um deslocamento de `i + 1`; `ref[y] ≈ other[y + d]`
    let errors = |reference: &GrayPlane, other: &GrayPlane| -> Vec<f64> {
        let rows = informative_rows(reference, c_top, c_end, 12, &cc, 160, 1);
        let mut out = vec![f64::INFINITY; max_d];
        if rows.len() < 6 {
            return out;
        }
        for d in 1..=max_d {
            let (mut sum, mut n) = (0i64, 0usize);
            for &y in &rows {
                if y + d >= c_end {
                    break;
                }
                let (ri, oi) = (y * cw, (y + d) * cw);
                for &x in &cc {
                    sum += (reference.px[ri + x] as i64 - other.px[oi + x] as i64).abs();
                }
                n += cc.len();
            }
            if n >= 6 * cc.len() {
                out[d - 1] = sum as f64 / n as f64;
            }
        }
        out
    };
    let pos = errors(&next.coarse, &prev.coarse); // next[y] ≈ prev[y + d]  ⇒ deslocamento +d
    let neg = errors(&prev.coarse, &next.coarse); // prev[y] ≈ next[y + d]  ⇒ deslocamento −d
    let mut all: Vec<(i64, f64)> = Vec::new();
    for i in 0..max_d {
        if pos[i].is_finite() {
            all.push((i as i64 + 1, pos[i]));
        }
        if neg[i].is_finite() {
            all.push((-(i as i64 + 1), neg[i]));
        }
    }
    if all.len() < 8 {
        return None;
    }
    let min_err = all.iter().map(|e| e.1).fold(f64::INFINITY, f64::min);
    let mut sorted: Vec<f64> = all.iter().map(|e| e.1).collect();
    sorted.sort_by(f64::total_cmp);
    let baseline = sorted[sorted.len() / 2];
    // Só vale se o melhor for claramente melhor do que o típico. (Sem limite absoluto: com um deslocamento ímpar e
    // redução por 2, o contorno nítido fica meio píxel desalinhado e o erro grosseiro sobe mesmo com alinhamento
    // perfeito; o tamanho real é verificado a seguir.)
    if min_err > 0.45 * baseline {
        return None;
    }

    // Entre os quase tão bons como o melhor (conteúdo repetido), o mais próximo do último deslocamento.
    let reference = hint.unwrap_or(0);
    let fi = f as i64;
    let c = all.iter().filter(|e| e.1 <= min_err * 1.25 + 0.5).min_by_key(|e| (e.0 * fi - reference).abs())?.0;

    // Refinamento ao píxel, em tamanho real, com todas as colunas.
    let (fw, fh) = (next.full.width, next.full.height);
    let f_top = top;
    let f_end = fh.checked_sub(bottom)?;
    let dcols = thin(dense.to_vec(), 700);
    let ref_plane = if c > 0 { &next.full } else { &prev.full };
    let frows = informative_rows(ref_plane, f_top, f_end, 20, columns, 300, 3);
    // O refinamento compara todas as linhas da sobreposição (as de contorno sozinhas deixam passar um desvio de
    // 2 px em arte plana); as «informativas» servem só para decidir se há por onde alinhar.
    if frows.len() < 6 || dcols.is_empty() {
        return None;
    }
    let full_error = |fs: i64| -> Option<f64> {
        let d = fs.unsigned_abs() as usize;
        if d < 1 || (d as i64) >= f_end as i64 - f_top as i64 - 16 {
            return None;
        }
        let (r, o) = if fs > 0 { (&next.full, &prev.full) } else { (&prev.full, &next.full) };
        let (mut sum, mut n) = (0i64, 0usize);
        for y in (f_top..f_end).step_by(2) {
            if y + d >= f_end {
                break;
            }
            let (ri, oi) = (y * fw, (y + d) * fw);
            for &x in &dcols {
                sum += (r.px[ri + x] as i64 - o.px[oi + x] as i64).abs();
            }
            n += dcols.len();
        }
        (n >= 6 * dcols.len()).then(|| sum as f64 / n as f64)
    };
    let (mut best_shift, mut best_err) = (c * fi, f64::INFINITY);
    for fs in (c * fi - fi)..=(c * fi + fi) {
        if fs == 0 || (fs > 0) != (c > 0) {
            continue;
        }
        if let Some(e) = full_error(fs) {
            if e < best_err {
                best_err = e;
                best_shift = fs;
            }
        }
    }
    if !best_err.is_finite() || best_err > 25.0 {
        return None;
    }
    // Contra falsos alinhamentos (texto parecido com texto): o melhor tem de ser muito melhor do que deslocamentos
    // errados nas proximidades.
    let wrong: Vec<f64> = [-97, -41, 37, 83, 151].iter().filter_map(|delta| full_error(best_shift + delta)).collect();
    if wrong.len() >= 3 {
        let w = wrong.iter().sum::<f64>() / wrong.len() as f64;
        // Medido: alinhamentos verdadeiros (mesmo com meios píxeis e ruído) dão ~0,1; texto contra texto sem nada
        // em comum, ~0,4.
        if best_err > 0.28 * w {
            return None;
        }
    }
    // Um alinhamento verdadeiro concorda em (quase) todas as linhas da sobreposição; um falso pode concordar só nas
    // zonas lisas (um gradiente alinha com qualquer deslocamento) e falhar nas linhas de texto.
    let d = best_shift.unsigned_abs() as usize;
    let (r, o) = if best_shift > 0 { (&next.full, &prev.full) } else { (&prev.full, &next.full) };
    let cols: Vec<usize> = dcols.iter().copied().step_by(4).collect();
    let (mut good, mut active) = (0usize, 0usize);
    let mut y = f_top;
    while y + d < f_end {
        let (mut sum, mut lo, mut hi, mut lo2, mut hi2) = (0i64, 255, 0, 255, 0);
        for &x in &cols {
            let (a, b) = (r.at(x, y), o.at(x, y + d));
            sum += (a - b).abs() as i64;
            lo = lo.min(a);
            hi = hi.max(a);
            lo2 = lo2.min(b);
            hi2 = hi2.max(b);
        }
        if hi - lo > 20 || hi2 - lo2 > 20 {
            active += 1;
            if sum as f64 / cols.len().max(1) as f64 <= 14.0 {
                good += 1;
            }
        }
        y += 3;
    }
    if active < 8 || (good as f64) < 0.75 * active as f64 {
        return None;
    }
    Some(best_shift)
}

/// Tela que cresce para todos os lados. O alfa de cada píxel é a prioridade de quem o escreveu: 0 = vazio,
/// 1 = veio de uma faixa que parece fixa (cabeçalho, rodapé…), 255 = conteúdo normal. Só se escreve por cima de
/// prioridade menor.
#[derive(Default)]
struct MosaicCanvas {
    x0: i64,
    y0: i64,
    width: i64,
    height: i64,
    data: Vec<u8>,
    /// Retângulo com píxeis carimbados (x0, y0, x1, y1), em coordenadas da tela.
    used: Option<(i64, i64, i64, i64)>,
}

impl MosaicCanvas {
    const MAX_PIXELS: i64 = 150_000_000; // ~600 MB
    const MAX_SIDE: i64 = 30_000;

    fn fits(w: i64, h: i64) -> bool {
        w <= Self::MAX_SIDE && h <= Self::MAX_SIDE && w * h <= Self::MAX_PIXELS
    }

    /// Garante espaço para `[rx0, rx1) × [ry0, ry1)`; devolve `false` se passaria dos limites.
    fn ensure(&mut self, rx0: i64, ry0: i64, rx1: i64, ry1: i64) -> bool {
        if self.width > 0 && rx0 >= self.x0 && ry0 >= self.y0 && rx1 <= self.x0 + self.width && ry1 <= self.y0 + self.height {
            return true;
        }
        let (mut nx0, mut ny0, mut nx1, mut ny1) = (rx0, ry0, rx1, ry1);
        if self.width > 0 {
            let (slack_x, slack_y) = ((self.width / 4).max(64), (self.height / 4).max(256));
            nx0 = if rx0 < self.x0 { rx0 - slack_x } else { self.x0 };
            ny0 = if ry0 < self.y0 { ry0 - slack_y } else { self.y0 };
            nx1 = if rx1 > self.x0 + self.width { rx1 + slack_x } else { self.x0 + self.width };
            ny1 = if ry1 > self.y0 + self.height { ry1 + slack_y } else { self.y0 + self.height };
        }
        if !Self::fits(nx1 - nx0, ny1 - ny0) {
            // Sem folga ainda cabe?
            let (ex0, ey0) = (self.x0.min(rx0), self.y0.min(ry0));
            let (ex1, ey1) = ((self.x0 + self.width).max(rx1), (self.y0 + self.height).max(ry1));
            if self.width <= 0 || !Self::fits(ex1 - ex0, ey1 - ey0) {
                return false;
            }
            self.regrow(ex0, ey0, ex1, ey1);
            return true;
        }
        self.regrow(nx0, ny0, nx1, ny1);
        true
    }

    fn regrow(&mut self, nx0: i64, ny0: i64, nx1: i64, ny1: i64) {
        let (nw, nh) = (nx1 - nx0, ny1 - ny0);
        let mut out = vec![0u8; (nw * nh * 4) as usize];
        if self.width > 0 {
            let row_bytes = (self.width * 4) as usize;
            for y in 0..self.height {
                let d = (((y + self.y0 - ny0) * nw + (self.x0 - nx0)) * 4) as usize;
                let s = (y * self.width * 4) as usize;
                out[d..d + row_bytes].copy_from_slice(&self.data[s..s + row_bytes]);
            }
        }
        self.data = out;
        self.x0 = nx0;
        self.y0 = ny0;
        self.width = nw;
        self.height = nh;
    }

    /// Carimba `frame`, com o canto superior esquerdo em `(px, py)`. As faixas (`top`, `bottom`, `left`, `right`:
    /// as que parecem fixas) entram com prioridade baixa: o conteúdo de qualquer outra captura passa por cima
    /// delas. Assim, um cabeçalho ou rodapé verdadeiro fica nas pontas (mais nada cobre essas linhas) e uma faixa
    /// mal detetada não estraga nada.
    #[allow(clippy::too_many_arguments)]
    fn stamp(&mut self, frame: &PixelFrame, px: i64, py: i64, top: usize, bottom: usize, left: usize, right: usize) {
        let (w, h) = (frame.width, frame.height);
        if w == 0 || h == 0 {
            return;
        }
        for fy in 0..h {
            let row_band = fy < top || fy + bottom >= h;
            let mut s = fy * w * 4;
            let mut d = ((((py + fy as i64) - self.y0) * self.width + (px - self.x0)) * 4) as usize;
            for fx in 0..w {
                let prio: u8 = if row_band || fx < left || fx + right >= w { 1 } else { 255 };
                if self.data[d + 3] < prio {
                    self.data[d..d + 3].copy_from_slice(&frame.rgba[s..s + 3]);
                    self.data[d + 3] = prio;
                }
                s += 4;
                d += 4;
            }
        }
        let r = (px, py, px + w as i64, py + h as i64);
        self.used = Some(match self.used {
            Some(u) => (u.0.min(r.0), u.1.min(r.1), u.2.max(r.2), u.3.max(r.3)),
            None => r,
        });
    }

    /// O píxel em coordenadas da tela, se já foi carimbado.
    fn pixel(&self, x: i64, y: i64) -> Option<[u8; 3]> {
        let (cx, cy) = (x - self.x0, y - self.y0);
        if cx < 0 || cy < 0 || cx >= self.width || cy >= self.height {
            return None;
        }
        let s = ((cy * self.width + cx) * 4) as usize;
        (self.data[s + 3] != 0).then(|| [self.data[s], self.data[s + 1], self.data[s + 2]])
    }
}

/// O que aconteceu a uma captura entregue ao [`MosaicStitcher`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StitchResult {
    First,
    /// Nada de relevante mudou (ou só mudou algo pequeno, sem rolagem).
    Unchanged,
    /// A captura entrou na imagem, deslocada `(dx, dy)` da anterior.
    Moved { dx: i64, dy: i64 },
    /// Não foi possível alinhar com nenhuma captura recente.
    Failed,
    /// A imagem atingiu o tamanho máximo.
    Limit,
}

/// Captura já aceite, guardada (só em cinzentos) para se poder retomar a partir dela.
struct Anchor {
    pyramid: GrayPyramid,
    pos: (i64, i64),
}

struct Found {
    vertical: bool,
    shift: i64,
    analysis: Analysis,
}

/// Junta capturas sucessivas, vindas de uma rolagem feita pelo utilizador (qualquer eixo, qualquer sentido, com
/// idas e voltas), numa única imagem.
#[derive(Default)]
pub struct MosaicStitcher {
    prev: Option<PixelFrame>,
    prev_pyramid: Option<GrayPyramid>,
    prev_pyramid_t: Option<GrayPyramid>,
    anchors: Vec<Anchor>,
    pos: (i64, i64),
    canvas: MosaicCanvas,
    last_axis_horizontal: bool,
    last_shift: HashMap<bool, i64>,
    // Faixas fixas (cabeçalho, rodapé, barras), bloqueadas na primeira rolagem em cada eixo.
    locked_v: bool,
    locked_h: bool,
    top: usize,
    bottom: usize,
    left: usize,
    right: usize,
    match_top_v: usize,
    match_bottom_v: usize,
    match_left: usize,
    match_right: usize,
    accepted: usize,
}

impl MosaicStitcher {
    const MAX_ANCHORS: usize = 6;

    pub fn new() -> Self {
        Self::default()
    }

    /// Quantas capturas entraram na imagem.
    pub fn accepted(&self) -> usize {
        self.accepted
    }

    /// Tamanho atual da imagem final.
    pub fn size(&self) -> (usize, usize) {
        match (&self.prev, self.canvas.used) {
            (None, _) => (0, 0),
            (Some(p), None) => (p.width, p.height),
            (Some(_), Some(u)) => ((u.2 - u.0) as usize, (u.3 - u.1) as usize),
        }
    }

    /// Procura o deslocamento de `pyr` em relação a `reference` (a captura anterior ou uma âncora).
    fn align(&self, pyr: &GrayPyramid, reference: &GrayPyramid, reference_t: Option<&GrayPyramid>) -> Option<(Found, Option<GrayPyramid>)> {
        let a = analyze(&reference.full, &pyr.full);
        let last_vertical = !self.last_axis_horizontal;
        // Igual à referência (típico de uma âncora: voltou-se exatamente ao mesmo sítio): deslocamento 0.
        if a.unchanged {
            return Some((Found { vertical: last_vertical, shift: 0, analysis: a }, None));
        }
        let mut pyr_t: Option<GrayPyramid> = None;
        for vertical in [last_vertical, !last_vertical] {
            let found = if vertical {
                let t = if self.locked_v { self.match_top_v } else { a.match_top };
                let b = if self.locked_v { self.match_bottom_v } else { a.match_bottom };
                estimate(reference, pyr, t, b, &a.columns, &a.dense, self.last_shift.get(&true).copied()).map(|shift| Found { vertical, shift, analysis: a.clone() })
            } else {
                let bt = pyr_t.get_or_insert_with(|| pyr.transposed());
                let owned;
                let at = match reference_t {
                    Some(t) => t,
                    None => {
                        owned = reference.transposed();
                        &owned
                    }
                };
                let an = analyze(&at.full, &bt.full);
                let t = if self.locked_h { self.match_left } else { an.match_top };
                let b = if self.locked_h { self.match_right } else { an.match_bottom };
                estimate(at, bt, t, b, &an.columns, &an.dense, self.last_shift.get(&false).copied()).map(|shift| Found { vertical, shift, analysis: an })
            };
            if let Some(found) = found {
                return Some((found, pyr_t));
            }
        }
        None
    }

    pub fn add(&mut self, frame: PixelFrame) -> StitchResult {
        let Some(pp) = self.prev_pyramid.clone() else {
            let pyr = GrayPyramid::new(GrayPlane::from_frame(&frame));
            self.anchors = vec![Anchor { pyramid: pyr.clone(), pos: self.pos }];
            self.prev = Some(frame);
            self.prev_pyramid = Some(pyr);
            return StitchResult::First;
        };
        let (pw, ph) = self.prev.as_ref().map(|p| (p.width, p.height)).unwrap_or((0, 0));
        if frame.width != pw || frame.height != ph {
            return StitchResult::Failed;
        }
        let pyr = GrayPyramid::new(GrayPlane::from_frame(&frame));
        let a = analyze(&pp.full, &pyr.full);
        if a.unchanged {
            return StitchResult::Unchanged;
        }

        // 1) contra a captura anterior (os dois eixos); 2) contra as âncoras, da mais recente para a mais antiga
        //    (é o que permite retomar depois de uma pausa, de rolar depressa demais ou de voltar atrás).
        if self.prev_pyramid_t.is_none() && self.last_axis_horizontal {
            self.prev_pyramid_t = Some(pp.transposed());
        }
        let mut result = self.align(&pyr, &pp, self.prev_pyramid_t.as_ref()).map(|(f, t)| (f, self.pos, t));
        if result.is_none() {
            for anchor in self.anchors.iter().rev() {
                if let Some((f, t)) = self.align(&pyr, &anchor.pyramid, None) {
                    result = Some((f, anchor.pos, t));
                    break;
                }
            }
        }
        let Some((f, ref_pos, pyr_t)) = result else {
            // Sem alinhamento: se quase tudo está igual, foi só uma mudança pequena (cursor, relógio, vídeo).
            // (0,99: uma página quase toda branca tem sempre muitos píxeis iguais, mesmo depois de rolar muito.)
            return if a.same_fraction >= 0.99 { StitchResult::Unchanged } else { StitchResult::Failed };
        };

        // Bloqueia as faixas fixas deste eixo na primeira vez (com um deslocamento real).
        if f.shift != 0 {
            if f.vertical && !self.locked_v {
                self.locked_v = true;
                self.top = f.analysis.fixed_top;
                self.bottom = f.analysis.fixed_bottom;
                self.match_top_v = f.analysis.match_top;
                self.match_bottom_v = f.analysis.match_bottom;
            } else if !f.vertical && !self.locked_h {
                // (as «linhas» do plano transposto são colunas)
                self.locked_h = true;
                self.left = f.analysis.fixed_top;
                self.right = f.analysis.fixed_bottom;
                self.match_left = f.analysis.match_top;
                self.match_right = f.analysis.match_bottom;
            }
        }

        let new_pos = if f.vertical { (ref_pos.0, ref_pos.1 + f.shift) } else { (ref_pos.0 + f.shift, ref_pos.1) };
        // Primeira rolagem: a captura inicial só agora entra na tela (já sem as faixas fixas).
        if self.canvas.used.is_none() {
            let first = self.prev.take().expect("há uma captura anterior");
            let ok = self.stamp(&first, self.pos);
            self.prev = Some(first);
            if !ok {
                return StitchResult::Limit;
            }
        }
        if !self.stamp(&frame, new_pos) {
            return StitchResult::Limit;
        }

        let (dx, dy) = (new_pos.0 - self.pos.0, new_pos.1 - self.pos.1);
        self.last_axis_horizontal = !f.vertical;
        self.last_shift.insert(f.vertical, if f.vertical { dy } else { dx });
        self.pos = new_pos;
        let extent = (if f.vertical { frame.height } else { frame.width }) as i64;
        self.prev = Some(frame);
        self.prev_pyramid_t = if f.vertical { None } else { Some(pyr_t.unwrap_or_else(|| pyr.transposed())) };
        self.accepted += 1;
        // âncora nova quando já andou o suficiente desde a última
        if let Some(last) = self.anchors.last() {
            let (ax, ay) = ((self.pos.0 - last.pos.0).abs(), (self.pos.1 - last.pos.1).abs());
            if ax >= extent / 4 || ay >= extent / 4 {
                self.anchors.push(Anchor { pyramid: pyr.clone(), pos: self.pos });
                if self.anchors.len() > Self::MAX_ANCHORS {
                    self.anchors.remove(0);
                }
            }
        }
        self.prev_pyramid = Some(pyr);
        StitchResult::Moved { dx, dy }
    }

    fn stamp(&mut self, f: &PixelFrame, p: (i64, i64)) -> bool {
        if !self.canvas.ensure(p.0, p.1, p.0 + f.width as i64, p.1 + f.height as i64) {
            return false;
        }
        self.canvas.stamp(f, p.0, p.1, self.top, self.bottom, self.left, self.right);
        true
    }

    /// A imagem final. Sem rolagem, a única captura. Zonas sem nada (cantos de um percurso em «L») ficam com a cor
    /// do canto superior esquerdo, ou branco.
    pub fn result(&self) -> Option<PixelFrame> {
        let p = self.prev.as_ref()?;
        let Some(u) = self.canvas.used else { return Some(p.clone()) };
        let (w, h) = ((u.2 - u.0) as usize, (u.3 - u.1) as usize);
        if w == 0 || h == 0 {
            return Some(p.clone());
        }
        let fill = self.canvas.pixel(u.0, u.1).unwrap_or([255, 255, 255]);
        let mut out = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let c = self.canvas.pixel(u.0 + x as i64, u.1 + y as i64).unwrap_or(fill);
                let d = (y * w + x) * 4;
                out[d..d + 3].copy_from_slice(&c);
            }
        }
        Some(PixelFrame::new(w, h, out))
    }
}

/// Página sintética (determinística) para testar a captura por rolagem sem tocar no ecrã real. Desenha «linhas de
/// texto» de blocos aleatórios e caixas de cor, de forma a não haver zonas repetidas.
pub struct ScrollTestPage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

impl ScrollTestPage {
    pub fn new(width: usize, height: usize, seed: u64) -> Self {
        let mut rgba = vec![245u8; width * height * 4];
        let mut rng = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let mut next = move || {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (rng >> 33) as usize
        };
        let mut fill = |x0: usize, y0: usize, w: usize, h: usize, r: usize, g: usize, b: usize| {
            for y in y0..(y0 + h).min(height) {
                for x in x0..(x0 + w).min(width) {
                    let i = (y * width + x) * 4;
                    rgba[i..i + 4].copy_from_slice(&[r as u8, g as u8, b as u8, 255]);
                }
            }
        };
        let mut y = 8;
        while y + 20 < height {
            if next() % 5 == 0 {
                // caixa colorida
                let h = 30 + next() % 60;
                let x0 = 10 + next() % 40;
                let w = 80 + next() % width.saturating_sub(160).max(1);
                fill(x0, y, w, h, 40 + next() % 200, 40 + next() % 200, 40 + next() % 200);
                y += h + 10;
            } else {
                // linha de «texto»: blocos de largura variável
                let mut x = 12;
                let line_h = 10 + next() % 6;
                while x + 30 < width {
                    let w = 6 + next() % 40;
                    let g = 20 + next() % 120;
                    fill(x, y, w, line_h, g, g, g + next() % 40);
                    x += w + 4 + next() % 10;
                }
                y += line_h + 8 + next() % 10;
            }
        }
        ScrollTestPage { width, height, rgba }
    }

    /// Uma janela de `w × h` sobre a página, com o conteúdo desviado `(ox, oy)` e faixas fixas: cabeçalho, rodapé
    /// (cada um de cor e padrão próprios) e barra lateral esquerda.
    #[allow(clippy::too_many_arguments)]
    pub fn window(&self, ox: i64, oy: i64, w: usize, h: usize, header: usize, footer: usize, sidebar: usize) -> PixelFrame {
        let mut out = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let (mut r, mut g, mut b) = (255u8, 255u8, 255u8);
                if y < header {
                    r = (30 + (x * 7 + y * 13) % 90) as u8;
                    g = 60;
                    b = (120 + (x * 3) % 100) as u8;
                } else if y + footer >= h {
                    r = (90 + (x * 5 + y * 11) % 100) as u8;
                    g = (40 + (x * 9) % 60) as u8;
                    b = 80;
                } else if x < sidebar {
                    r = (200 - (y * 3 + x) % 60) as u8;
                    g = (210 - (x * 5) % 40) as u8;
                    b = 230;
                } else {
                    let (px, py) = (x as i64 + ox, y as i64 - header as i64 + oy);
                    if px >= 0 && (px as usize) < self.width && py >= 0 && (py as usize) < self.height {
                        let s = (py as usize * self.width + px as usize) * 4;
                        r = self.rgba[s];
                        g = self.rgba[s + 1];
                        b = self.rgba[s + 2];
                    }
                }
                let i = (y * w + x) * 4;
                out[i..i + 4].copy_from_slice(&[r, g, b, 255]);
            }
        }
        PixelFrame::new(w, h, out)
    }
}
