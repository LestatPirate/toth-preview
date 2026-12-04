// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Preenchimento por vizinhança (ferramenta Reparo). Porta de `Inpaint.swift`.
//!
//! A região escolhida é preenchida a partir dos píxeis que a rodeiam: por difusão (cada píxel desconhecido tende
//! para a média dos vizinhos, com a borda fixa, resolvida de grosso para fino) ou, quando à volta há textura, por
//! exemplos (PatchMatch com votação: copia pedaços parecidos da vizinhança). Trabalha sobre um buffer RGBA de 8 bits.

/// O buraco a preencher, em píxeis do buffer (origem no canto superior esquerdo).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hole {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}

struct Region {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

fn region(width: usize, height: usize, hole: Hole) -> Option<Region> {
    let x0 = hole.x.max(0);
    let y0 = hole.y.max(0);
    let x1 = (hole.x + hole.w).min(width as i64);
    let y1 = (hole.y + hole.h).min(height as i64);
    (x1 > x0 && y1 > y0).then_some(Region { x0: x0 as usize, y0: y0 as usize, x1: x1 as usize, y1: y1 as usize })
}

/// O píxel é desconhecido? Sem máscara, todos os do buraco; com ela, só os cobertos (> 127).
fn covered(mask: Option<&[u8]>, hole: Hole, x: usize, y: usize) -> bool {
    let Some(mask) = mask else { return true };
    let i = (y as i64 - hole.y) * hole.w + (x as i64 - hole.x);
    i >= 0 && (i as usize) < mask.len() && mask[i as usize] > 127
}

fn known_map(width: usize, height: usize, hole: Hole, mask: Option<&[u8]>, r: &Region) -> Vec<bool> {
    let mut known = vec![true; width * height];
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            if covered(mask, hole, x, y) {
                known[y * width + x] = false;
            }
        }
    }
    known
}

fn write_back(pixels: &mut [u8], img: &[f32], width: usize, hole: Hole, mask: Option<&[u8]>, r: &Region) {
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            if covered(mask, hole, x, y) {
                for c in 0..4 {
                    let i = (y * width + x) * 4 + c;
                    pixels[i] = img[i].round().clamp(0.0, 255.0) as u8;
                }
            }
        }
    }
}

/// Preenche `hole` a partir do que está à volta, por difusão. `pixels`: RGBA intercalado, `width × height × 4`.
/// `mask`: cobertura (`hole.w × hole.h`, 0…255) dentro do buraco; `None` = todos os píxeis do buraco.
pub fn fill(pixels: &mut [u8], width: usize, height: usize, hole: Hole, mask: Option<&[u8]>) {
    let Some(r) = region(width, height, hole) else { return };
    let mut img: Vec<f32> = pixels.iter().map(|&v| v as f32).collect();
    let known = known_map(width, height, hole, mask, &r);
    solve(&mut img, &known, width, height);
    write_back(pixels, &img, width, hole, mask, &r);
}

/// Resolve por níveis: reduz a metade até caber em ~32 px, resolve lá (muitas iterações baratas), amplia a solução
/// como ponto de partida do nível seguinte e afina com menos iterações.
fn solve(img: &mut [f32], known: &[bool], width: usize, height: usize) {
    if width.max(height) > 32 && width >= 4 && height >= 4 {
        let (mut s, small_known, w2, h2) = downsample(img, known, width, height);
        solve(&mut s, &small_known, w2, h2);
        // ampliação bilinear da solução para os píxeis desconhecidos
        for y in 0..height {
            for x in 0..width {
                if known[y * width + x] {
                    continue;
                }
                let fx = (x as f32 + 0.5) / width as f32 * w2 as f32 - 0.5;
                let fy = (y as f32 + 0.5) / height as f32 * h2 as f32 - 0.5;
                let ix = (fx.floor() as i64).clamp(0, w2 as i64 - 1) as usize;
                let iy = (fy.floor() as i64).clamp(0, h2 as i64 - 1) as usize;
                let (jx, jy) = ((ix + 1).min(w2 - 1), (iy + 1).min(h2 - 1));
                let tx = (fx - ix as f32).clamp(0.0, 1.0);
                let ty = (fy - iy as f32).clamp(0.0, 1.0);
                for c in 0..4 {
                    let a = s[(iy * w2 + ix) * 4 + c];
                    let b = s[(iy * w2 + jx) * 4 + c];
                    let d = s[(jy * w2 + ix) * 4 + c];
                    let e = s[(jy * w2 + jx) * 4 + c];
                    img[(y * width + x) * 4 + c] = (a * (1.0 - tx) + b * tx) * (1.0 - ty) + (d * (1.0 - tx) + e * tx) * ty;
                }
            }
        }
        relax(img, known, width, height, 24);
    } else {
        // nível mais grosso: começa pela média da borda conhecida e itera até estabilizar
        let mut sum = [0f32; 4];
        let mut n = 0f32;
        for i in 0..width * height {
            if known[i] {
                for c in 0..4 {
                    sum[c] += img[i * 4 + c];
                }
                n += 1.0;
            }
        }
        if n > 0.0 {
            for i in 0..width * height {
                if !known[i] {
                    for c in 0..4 {
                        img[i * 4 + c] = sum[c] / n;
                    }
                }
            }
        }
        relax(img, known, width, height, 400);
    }
}

/// Iterações de Gauss-Seidel: cada píxel desconhecido passa a ser a média dos 4 vizinhos.
fn relax(img: &mut [f32], known: &[bool], width: usize, height: usize, iterations: usize) {
    let unknown: Vec<usize> = (0..width * height).filter(|&i| !known[i]).collect();
    if unknown.is_empty() {
        return;
    }
    let mut step = |i: usize| {
        let (x, y) = (i % width, i / width);
        let mut sum = [0f32; 4];
        let mut k = 0f32;
        let mut add = |j: usize| {
            for c in 0..4 {
                sum[c] += img[j * 4 + c];
            }
            k += 1.0;
        };
        if x > 0 {
            add(i - 1);
        }
        if x < width - 1 {
            add(i + 1);
        }
        if y > 0 {
            add(i - width);
        }
        if y < height - 1 {
            add(i + width);
        }
        if k > 0.0 {
            for c in 0..4 {
                img[i * 4 + c] = sum[c] / k;
            }
        }
    };
    for it in 0..iterations {
        // alterna a ordem para a solução não se inclinar para um lado
        if it % 2 == 0 {
            unknown.iter().for_each(|&i| step(i));
        } else {
            unknown.iter().rev().for_each(|&i| step(i));
        }
    }
}

/// Metade do tamanho: cada píxel é a média dos conhecidos do bloco 2×2 (desconhecido só se todos o forem).
fn downsample(img: &[f32], known: &[bool], width: usize, height: usize) -> (Vec<f32>, Vec<bool>, usize, usize) {
    let (w2, h2) = ((width / 2).max(1), (height / 2).max(1));
    let mut out = vec![0f32; w2 * h2 * 4];
    let mut k2 = vec![false; w2 * h2];
    for y in 0..h2 {
        for x in 0..w2 {
            let (mut sum, mut any) = ([0f32; 4], [0f32; 4]);
            let (mut n, mut m) = (0f32, 0f32);
            for dy in 0..2 {
                for dx in 0..2 {
                    let i = (y * 2 + dy).min(height - 1) * width + (x * 2 + dx).min(width - 1);
                    for c in 0..4 {
                        any[c] += img[i * 4 + c];
                    }
                    m += 1.0;
                    if known[i] {
                        for c in 0..4 {
                            sum[c] += img[i * 4 + c];
                        }
                        n += 1.0;
                    }
                }
            }
            let o = y * w2 + x;
            k2[o] = n > 0.0;
            for c in 0..4 {
                out[o * 4 + c] = if n > 0.0 { sum[c] / n } else { any[c] / m };
            }
        }
    }
    (out, k2, w2, h2)
}

/// Quanta textura (rugosidade local) há na vizinhança conhecida do buraco: diferença média entre píxeis vizinhos,
/// numa moldura de `ring` píxeis à volta (0…255). Um fundo liso ou um gradiente dão quase zero (a difusão chega e
/// fica mais limpa); ruído, padrões e riscas dão valores altos (vale a pena copiar pedaços).
pub fn surrounding_texture(pixels: &[u8], width: usize, height: usize, hole: Hole, ring: i64) -> f64 {
    let x0 = (hole.x - ring).max(0);
    let y0 = (hole.y - ring).max(0);
    let x1 = (hole.x + hole.w + ring).min(width as i64 - 1);
    let y1 = (hole.y + hole.h + ring).min(height as i64 - 1);
    if x1 <= x0 || y1 <= y0 {
        return 0.0;
    }
    let in_hole = |x: i64, y: i64| x >= hole.x && x < hole.x + hole.w && y >= hole.y && y < hole.y + hole.h;
    let (mut sum, mut n) = (0f64, 0f64);
    for y in y0..y1 {
        for x in x0..x1 {
            if in_hole(x, y) || in_hole(x + 1, y) || in_hole(x, y + 1) {
                continue;
            }
            let o = (y as usize * width + x as usize) * 4;
            let (r, d) = (o + 4, o + width * 4);
            let mut e = 0i64;
            for c in 0..3 {
                e += (pixels[o + c] as i64 - pixels[r + c] as i64).abs() + (pixels[o + c] as i64 - pixels[d + c] as i64).abs();
            }
            sum += e as f64 / 6.0;
            n += 1.0;
        }
    }
    if n > 0.0 { sum / n } else { 0.0 }
}

struct Level {
    img: Vec<f32>,
    known: Vec<bool>,
    w: usize,
    h: usize,
}

/// O lado maior da caixa dos píxeis desconhecidos.
fn hole_size(known: &[bool], w: usize, h: usize) -> usize {
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (w, 0usize, h, 0usize);
    let mut any = false;
    for y in 0..h {
        for x in 0..w {
            if !known[y * w + x] {
                any = true;
                min_x = min_x.min(x);
                max_x = max_x.max(x);
                min_y = min_y.min(y);
                max_y = max_y.max(y);
            }
        }
    }
    if any { (max_x - min_x + 1).max(max_y - min_y + 1) } else { 0 }
}

/// Gerador próprio (SplitMix64): o resultado é sempre o mesmo para a mesma imagem.
fn rand(s: &mut u64) -> u64 {
    *s = s.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *s;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Preenche `hole` copiando pedaços parecidos da vizinhança (PatchMatch com votação, de grosso para fino), como o
/// «content-aware fill»: texturas, padrões e linhas continuam em vez de ficarem esborratados. Parte da difusão como
/// estimativa inicial. Determinístico. `mask`: como em [`fill`].
pub fn fill_exemplar(pixels: &mut [u8], width: usize, height: usize, hole: Hole, mask: Option<&[u8]>) {
    let Some(r) = region(width, height, hole) else { return };
    if width < 8 || height < 8 {
        return;
    }
    let mut img: Vec<f32> = pixels.iter().map(|&v| v as f32).collect();
    let known = known_map(width, height, hole, mask, &r);
    // 1) estimativa inicial por difusão (dá a cor média certa; o PatchMatch põe-lhe a textura)
    solve(&mut img, &known, width, height);
    // 2) pirâmide: até o buraco caber em ~24 px ou a imagem em 48
    let mut levels = vec![Level { img, known, w: width, h: height }];
    loop {
        let top = levels.last().expect("há sempre um nível");
        if !(top.w.max(top.h) > 48 && hole_size(&top.known, top.w, top.h) > 24 && levels.len() < 4) {
            break;
        }
        let (img, known, w, h) = downsample(&top.img, &top.known, top.w, top.h);
        levels.push(Level { img, known, w, h });
    }
    let mut rng: u64 = 0x9E37_79B9_7F4A_7C15;
    // por píxel do nível: índice do centro de origem (ou −1)
    let mut nnf: Vec<i32> = Vec::new();
    let count = levels.len();
    for li in (0..count).rev() {
        if li < count - 1 {
            // a solução do nível mais grosso entra como estimativa (só nos desconhecidos)
            let (fine, coarse) = levels.split_at_mut(li + 1);
            let (lvl, coarse) = (&mut fine[li], &coarse[0]);
            for y in 0..lvl.h {
                for x in 0..lvl.w {
                    if !lvl.known[y * lvl.w + x] {
                        let (cx, cy) = ((x / 2).min(coarse.w - 1), (y / 2).min(coarse.h - 1));
                        for c in 0..4 {
                            lvl.img[(y * lvl.w + x) * 4 + c] = coarse.img[(cy * coarse.w + cx) * 4 + c];
                        }
                    }
                }
            }
        }
        let rounds = if li == count - 1 { 5 } else if li == 0 { 3 } else { 4 };
        let seed = if li == count - 1 { None } else { Some((nnf.as_slice(), levels[li + 1].w, levels[li + 1].h)) };
        let seed_owned = seed.map(|(n, w, h)| (n.to_vec(), w, h));
        let lvl = &mut levels[li];
        nnf = patch_match(&mut lvl.img, &lvl.known, lvl.w, lvl.h, rounds, seed_owned.as_ref().map(|(n, w, h)| (n.as_slice(), *w, *h)), &mut rng);
    }
    write_back(pixels, &levels[0].img, width, hole, mask, &r);
}

const HALF: i64 = 3;

/// Diferença entre os pedaços centrados em `t` e em `s` (soma dos quadrados, RGB); para logo que passa de `cutoff`.
fn patch_distance(img: &[f32], w: usize, h: usize, t: usize, s: usize, cutoff: f32) -> f32 {
    let (tx, ty) = ((t % w) as i64, (t / w) as i64);
    let (sx, sy) = ((s % w) as i64, (s / w) as i64);
    let mut d = 0f32;
    for dy in -HALF..=HALF {
        let (ty2, sy2) = (ty + dy, sy + dy);
        if ty2 < 0 || ty2 >= h as i64 {
            continue;
        }
        for dx in -HALF..=HALF {
            let tx2 = tx + dx;
            if tx2 < 0 || tx2 >= w as i64 {
                continue;
            }
            let ti = ((ty2 * w as i64 + tx2) * 4) as usize;
            let si = ((sy2 * w as i64 + sx + dx) * 4) as usize;
            for c in 0..3 {
                let e = img[ti + c] - img[si + c];
                d += e * e;
            }
        }
        if d >= cutoff {
            return d;
        }
    }
    d
}

/// Um nível do PatchMatch: para cada píxel desconhecido procura o pedaço 7×7 conhecido mais parecido (propagação +
/// procura aleatória), e os desconhecidos passam a ser a média dos pedaços que lhes calham (votação). Repete
/// `rounds` vezes. Devolve o campo de correspondências (para semear o nível seguinte, mais fino).
fn patch_match(img: &mut [f32], known: &[bool], w: usize, h: usize, rounds: usize, seed: Option<(&[i32], usize, usize)>, rng: &mut u64) -> Vec<i32> {
    let half = HALF as usize;
    if w <= 2 * half || h <= 2 * half {
        return Vec::new();
    }
    // origens válidas: pedaços inteiramente dentro da imagem e sem píxeis desconhecidos
    let mut hole_sum = vec![0i64; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = 0i64;
        for x in 0..w {
            row += if known[y * w + x] { 0 } else { 1 };
            hole_sum[(y + 1) * (w + 1) + (x + 1)] = hole_sum[y * (w + 1) + (x + 1)] + row;
        }
    }
    let holes = |x0: usize, y0: usize, x1: usize, y1: usize| hole_sum[y1 * (w + 1) + x1] - hole_sum[y0 * (w + 1) + x1] - hole_sum[y1 * (w + 1) + x0] + hole_sum[y0 * (w + 1) + x0];
    let mut valid = vec![false; w * h];
    let mut sources: Vec<usize> = Vec::new();
    for y in half..h - half {
        for x in half..w - half {
            if holes(x - half, y - half, x + half + 1, y + half + 1) == 0 {
                valid[y * w + x] = true;
                sources.push(y * w + x);
            }
        }
    }
    let targets: Vec<usize> = (0..w * h).filter(|&i| !known[i]).collect();
    if targets.is_empty() || sources.is_empty() {
        return Vec::new();
    }
    let mut nnf = vec![-1i32; w * h];
    let mut best = vec![f32::MAX; w * h];
    // semente: aleatória, ou herdada do nível grosso (coordenadas a dobrar)
    for &t in &targets {
        let mut s: Option<usize> = None;
        // (um nível grosso sem pedaços de origem não devolve correspondências: a lista vem vazia e não serve de semente)
        if let Some((coarse, cw, ch)) = seed {
            if cw > 0 && ch > 0 && coarse.len() == cw * ch {
                let (cx, cy) = (((t % w) / 2).min(cw - 1), ((t / w) / 2).min(ch - 1));
                let cs = coarse[cy * cw + cx];
                if cs >= 0 {
                    let cs = cs as usize;
                    let sx = ((cs % cw) * 2).clamp(half, w - half - 1);
                    let sy = ((cs / cw) * 2).clamp(half, h - half - 1);
                    if valid[sy * w + sx] {
                        s = Some(sy * w + sx);
                    }
                }
            }
        }
        let s = s.unwrap_or_else(|| sources[(rand(rng) % sources.len() as u64) as usize]);
        nnf[t] = s as i32;
        best[t] = patch_distance(img, w, h, t, s, f32::MAX);
    }
    let max_radius = w.max(h) as i64;
    let total = (w * h) as i64;
    for round in 0..rounds {
        // propagação + procura aleatória, alternando o sentido
        let step: i64 = if round % 2 == 0 { -1 } else { 1 };
        let order: Vec<usize> = if round % 2 == 0 { targets.clone() } else { targets.iter().rev().copied().collect() };
        for t in order {
            let (tx, ty) = ((t % w) as i64, (t / w) as i64);
            let try_candidate =|s: i64, nnf: &mut [i32], best: &mut [f32]| {
                if s < 0 || s >= total || !valid[s as usize] {
                    return;
                }
                let d = patch_distance(img, w, h, t, s as usize, best[t]);
                if d < best[t] {
                    best[t] = d;
                    nnf[t] = s as i32;
                }
            };
            if tx - step >= 0 && tx - step < w as i64 {
                let n = (t as i64 - step) as usize;
                if nnf[n] >= 0 {
                    try_candidate(nnf[n] as i64 + step, &mut nnf, &mut best);
                }
            }
            if ty - step >= 0 && ty - step < h as i64 {
                let n = (t as i64 - step * w as i64) as usize;
                if nnf[n] >= 0 {
                    try_candidate(nnf[n] as i64 + step * w as i64, &mut nnf, &mut best);
                }
            }
            let mut radius = max_radius;
            let cur = nnf[t] as i64;
            let (cx, cy) = (cur % w as i64, cur / w as i64);
            while radius >= 1 {
                let rx = (rand(rng) % (2 * radius + 1) as u64) as i64 - radius;
                let ry = (rand(rng) % (2 * radius + 1) as u64) as i64 - radius;
                let (sx, sy) = (cx + rx, cy + ry);
                if sx >= HALF && sx < w as i64 - HALF && sy >= HALF && sy < h as i64 - HALF {
                    try_candidate(sy * w as i64 + sx, &mut nnf, &mut best);
                }
                radius /= 2;
            }
        }
        // votação: cada desconhecido = o que os pedaços que o cobrem trazem, pesado pela qualidade do pedaço (os
        // maus quase não contam); na última ronda vence o melhor pedaço, para a textura ficar nítida em vez de uma
        // média baça
        let mut acc = vec![0f32; w * h * 4];
        let mut cnt = vec![0f32; w * h];
        let mut best_d = vec![f32::MAX; w * h];
        let mean_d = (targets.iter().map(|&t| best[t].min(1e9)).sum::<f32>() / targets.len() as f32).max(1.0);
        let last = round == rounds - 1;
        for &t in &targets {
            if nnf[t] < 0 {
                continue;
            }
            let s = nnf[t] as usize;
            let (tx, ty) = ((t % w) as i64, (t / w) as i64);
            let (sx, sy) = ((s % w) as i64, (s / w) as i64);
            let weight = if last { 1.0 } else { (-best[t] / (mean_d * 0.5)).exp() };
            for dy in -HALF..=HALF {
                for dx in -HALF..=HALF {
                    let (px, py) = (tx + dx, ty + dy);
                    if px < 0 || px >= w as i64 || py < 0 || py >= h as i64 {
                        continue;
                    }
                    let pi = (py * w as i64 + px) as usize;
                    if known[pi] {
                        continue;
                    }
                    let si = ((sy + dy) * w as i64 + sx + dx) as usize;
                    if last {
                        if best[t] < best_d[pi] {
                            best_d[pi] = best[t];
                            acc[pi * 4..pi * 4 + 4].copy_from_slice(&img[si * 4..si * 4 + 4]);
                            cnt[pi] = 1.0;
                        }
                    } else {
                        for c in 0..4 {
                            acc[pi * 4 + c] += img[si * 4 + c] * weight;
                        }
                        cnt[pi] += weight;
                    }
                }
            }
        }
        for &t in &targets {
            if cnt[t] > 0.0 {
                for c in 0..4 {
                    img[t * 4 + c] = acc[t * 4 + c] / cnt[t];
                }
            }
        }
        // as distâncias mudaram com a nova estimativa
        for &t in &targets {
            if nnf[t] >= 0 {
                best[t] = patch_distance(img, w, h, t, nnf[t] as usize, f32::MAX);
            }
        }
    }
    nnf
}
