// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Os testes de `ScrollStitchTests` do Mac (DocumentTests.swift), com os mesmos percursos e tamanhos.

use toth_core::scroll::{MosaicStitcher, PixelFrame, ScrollTestPage, StitchResult};

fn tall() -> ScrollTestPage {
    ScrollTestPage::new(400, 2800, 7)
}

fn wide() -> ScrollTestPage {
    ScrollTestPage::new(2400, 400, 21)
}

/// Percorre `path` (posições sucessivas da janela), como se o utilizador estivesse a rolar e a app a capturar.
fn feed(s: &mut MosaicStitcher, page: &ScrollTestPage, path: &[(i64, i64)], w: usize, h: usize, bands: (usize, usize, usize)) -> Vec<StitchResult> {
    path.iter().map(|&(x, y)| s.add(page.window(x, y, w, h, bands.0, bands.1, bands.2))).collect()
}

/// Posições de `a` até `b` em passos de `step` (inclui `b`).
fn walk_y(x: i64, a: i64, b: i64, step: i64) -> Vec<(i64, i64)> {
    let mut out = Vec::new();
    let mut y = a;
    let dir = if b >= a { step } else { -step };
    while (dir > 0 && y < b) || (dir < 0 && y > b) {
        out.push((x, y));
        y += dir;
    }
    out.push((x, b));
    out
}

fn walk_x(y: i64, a: i64, b: i64, step: i64) -> Vec<(i64, i64)> {
    walk_y(y, a, b, step).into_iter().map(|(y, x)| (x, y)).collect()
}

/// Todas as linhas e colunas do resultado (a partir de `at`) coincidem com a página em `page0`.
fn matches(f: &PixelFrame, at: (usize, usize), size: (usize, usize), page: &ScrollTestPage, page0: (usize, usize)) -> bool {
    (0..size.1).all(|y| {
        (0..size.0).all(|x| {
            let a = ((at.1 + y) * f.width + at.0 + x) * 4;
            let b = ((page0.1 + y) * page.width + page0.0 + x) * 4;
            f.rgba[a..a + 3] == page.rgba[b..b + 3]
        })
    })
}

fn moved(r: &StitchResult) -> bool {
    matches!(r, StitchResult::Moved { .. })
}

#[test]
fn down_with_fixed_header_footer_sidebar() {
    let (w, h, header, footer, sidebar) = (400, 500, 50, 40, 60);
    let page = tall();
    let mut s = MosaicStitcher::new();
    let r = feed(&mut s, &page, &walk_y(0, 0, 1960, 140), w, h, (header, footer, sidebar));
    assert_eq!(r[0], StitchResult::First);
    assert!(r[1..].iter().all(moved), "{r:?}");
    // parado no fim: nada muda
    assert_eq!(s.add(page.window(0, 1960, w, h, header, footer, sidebar)), StitchResult::Unchanged);
    let out = s.result().expect("sem resultado");
    let body = 1960 + (h - header - footer);
    assert_eq!((out.width, out.height), (w, header + body + footer), "cabeçalho e rodapé uma só vez");
    assert!(matches(&out, (sidebar, header), (w - sidebar, body), &page, (sidebar, 0)));
}

#[test]
fn starts_in_the_middle_then_goes_both_ways_and_revisits() {
    // começa a meio, sobe até ao topo, desce até ao fim, volta a subir (passa outra vez pela mesma zona), desce
    let page = tall();
    let mut s = MosaicStitcher::new();
    let mut path = walk_y(0, 900, 0, 130);
    path.extend(walk_y(0, 0, 2300, 170));
    path.extend(walk_y(0, 2300, 1200, 150));
    path.extend(walk_y(0, 1200, 2300, 90));
    let r = feed(&mut s, &page, &path, 400, 500, (0, 0, 0));
    assert!(!r.contains(&StitchResult::Failed), "{r:?}");
    let out = s.result().unwrap();
    assert_eq!((out.width, out.height), (400, 2300 + 500));
    assert!(matches(&out, (0, 0), (400, 2800), &page, (0, 0)));
}

#[test]
fn horizontal_both_ways() {
    let page = wide();
    let mut s = MosaicStitcher::new();
    let mut path = walk_x(0, 700, 0, 110);
    path.extend(walk_x(0, 0, 1900, 160));
    path.extend(walk_x(0, 1900, 1000, 120));
    let r = feed(&mut s, &page, &path, 500, 400, (0, 0, 0));
    assert!(!r.contains(&StitchResult::Failed), "{r:?}");
    let out = s.result().unwrap();
    assert_eq!((out.width, out.height), (1900 + 500, 400));
    assert!(matches(&out, (0, 0), (2400, 400), &page, (0, 0)));
}

#[test]
fn switching_axis() {
    // desce, vai para a direita, sobe: forma um «U»; confere os píxeis dentro das janelas visitadas
    let page = ScrollTestPage::new(1400, 1800, 33);
    let mut s = MosaicStitcher::new();
    let mut path = walk_y(0, 0, 700, 120);
    path.extend(walk_x(700, 0, 600, 100));
    path.extend(walk_y(600, 700, 200, 110));
    let r = feed(&mut s, &page, &path, 500, 500, (0, 0, 0));
    assert!(!r.contains(&StitchResult::Failed), "{r:?}");
    let out = s.result().unwrap();
    assert_eq!((out.width, out.height), (600 + 500, 700 + 500));
    // as três janelas extremas (início, canto, fim) coincidem com a página
    assert!(matches(&out, (0, 0), (500, 500), &page, (0, 0)));
    assert!(matches(&out, (600, 700), (500, 500), &page, (600, 700)));
    assert!(matches(&out, (600, 200), (500, 500), &page, (600, 200)));
}

#[test]
fn too_fast_is_reported_and_recovers() {
    let page = tall();
    let mut s = MosaicStitcher::new();
    s.add(page.window(0, 500, 400, 500, 0, 0, 0));
    s.add(page.window(0, 700, 400, 500, 0, 0, 0));
    // salto maior do que a janela: sem sobreposição com a anterior
    assert_eq!(s.add(page.window(0, 1900, 400, 500, 0, 0, 0)), StitchResult::Failed);
    // quando volta à zona anterior, retoma
    assert!(moved(&s.add(page.window(0, 900, 400, 500, 0, 0, 0))), "não retomou");
    let out = s.result().unwrap();
    assert_eq!(out.height, 900 - 500 + 500);
    assert!(matches(&out, (0, 0), (400, out.height), &page, (0, 500)));
}

#[test]
fn small_changes_without_scrolling_are_ignored() {
    let page = tall();
    let mut s = MosaicStitcher::new();
    s.add(page.window(0, 300, 400, 500, 0, 0, 0));
    let mut f = page.window(0, 300, 400, 500, 0, 0, 0);
    // um «relógio» pisca num canto: 20×20 píxeis diferentes
    for y in 10..30 {
        for x in 10..30 {
            let i = (y * 400 + x) * 4;
            f.rgba[i..i + 3].copy_from_slice(&[0, 0, 0]);
        }
    }
    assert_eq!(s.add(f), StitchResult::Unchanged);
    assert_eq!(s.accepted(), 0);
}

#[test]
fn one_frame_only_returns_itself() {
    let mut s = MosaicStitcher::new();
    assert!(s.result().is_none());
    let f = tall().window(0, 0, 300, 200, 0, 0, 0);
    s.add(f.clone());
    assert_eq!(s.result(), Some(f));
    assert_eq!(s.size(), (300, 200));
}

#[test]
fn a_capture_of_another_size_is_refused() {
    let page = tall();
    let mut s = MosaicStitcher::new();
    s.add(page.window(0, 0, 400, 500, 0, 0, 0));
    assert_eq!(s.add(page.window(0, 100, 380, 500, 0, 0, 0)), StitchResult::Failed);
}

#[test]
fn approximate_equality_tolerates_tiny_noise_only() {
    let page = tall();
    let a = page.window(0, 0, 300, 300, 0, 0, 0);
    let mut noisy = a.clone();
    for v in noisy.rgba.iter_mut().step_by(7) {
        *v = v.saturating_add(2);
    }
    assert!(a.is_approximately_equal(&noisy, 4));
    assert!(!a.is_approximately_equal(&page.window(0, 40, 300, 300, 0, 0, 0), 4));
    assert!(!a.is_approximately_equal(&page.window(0, 0, 200, 300, 0, 0, 0), 4));
}
