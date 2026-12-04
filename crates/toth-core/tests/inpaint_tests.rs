// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Os testes de `InpaintTests` do Mac (DocumentTests.swift).

use toth_core::inpaint::{Hole, fill, fill_exemplar, surrounding_texture};

/// Buffer RGBA `w×h` com a metade esquerda de uma cor e a direita de outra.
fn halves(w: usize, h: usize, left: [u8; 4], right: [u8; 4]) -> Vec<u8> {
    let mut px = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(if x < w / 2 { &left } else { &right });
        }
    }
    px
}

fn hole(x: i64, y: i64, w: i64, h: i64) -> Hole {
    Hole { x, y, w, h }
}

#[test]
fn uniform_hole_keeps_color() {
    let (w, h) = (24, 24);
    let mut px = halves(w, h, [200, 100, 50, 255], [200, 100, 50, 255]);
    let i = (12 * w + 12) * 4;
    px[i..i + 3].copy_from_slice(&[0, 0, 0]); // uma mancha
    fill(&mut px, w, h, hole(8, 8, 8, 8), None);
    assert!((px[i] as i32 - 200).abs() <= 1 && (px[i + 1] as i32 - 100).abs() <= 1 && (px[i + 2] as i32 - 50).abs() <= 1 && px[i + 3] == 255);
}

#[test]
fn hole_across_edge_follows_each_side() {
    let (w, h) = (40, 20);
    let mut px = halves(w, h, [255, 0, 0, 255], [0, 0, 255, 255]);
    for y in 5..15 {
        for x in 10..30 {
            px[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[128, 128, 128]); // mancha cinzenta
        }
    }
    fill(&mut px, w, h, hole(10, 5, 20, 10), None);
    let (l, r) = ((10 * w + 12) * 4, (10 * w + 27) * 4);
    assert!(px[l] > 200 && px[l + 2] < 60, "perto da esquerda: vermelho");
    assert!(px[r + 2] > 200 && px[r] < 60, "perto da direita: azul");
}

/// Riscas verticais (textura): a difusão daria cinzento; o preenchimento por exemplos continua as riscas.
#[test]
fn exemplar_fill_continues_stripes() {
    let (w, h) = (96usize, 64usize);
    let mut px = vec![255u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let v = if (x / 4) % 2 == 0 { 30 } else { 230 };
            px[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[v, v, v]);
        }
    }
    let expected = px.clone();
    let stain = |px: &mut Vec<u8>| {
        for y in 20..44 {
            for x in 36..60 {
                px[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[128, 128, 128]);
            }
        }
    };
    stain(&mut px);
    let the_hole = hole(36, 20, 24, 24);
    assert!(surrounding_texture(&px, w, h, the_hole, 12) > 20.0);
    fill_exemplar(&mut px, w, h, the_hole, None);
    // dentro do buraco, as colunas voltam a ser escuras/claras como as riscas (compara-se com a imagem original)
    let error = |got: &[u8]| {
        let (mut err, mut n) = (0i64, 0i64);
        for y in 22..42 {
            for x in 38..58 {
                err += (got[(y * w + x) * 4] as i64 - expected[(y * w + x) * 4] as i64).abs();
                n += 1;
            }
        }
        err / n
    };
    let err = error(&px);
    assert!(err < 40, "erro médio {err}");
    // e a difusão sozinha dá cinzento (para se ver que o exemplo acrescenta algo)
    let mut diff = expected.clone();
    stain(&mut diff);
    fill(&mut diff, w, h, the_hole, None);
    assert!(error(&diff) > err);
    // fundo liso e gradiente têm pouca rugosidade: ficam para a difusão
    let flat = vec![200u8; w * h * 4];
    assert!(surrounding_texture(&flat, w, h, the_hole, 12) < 1.0);
    let mut grad = vec![255u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            grad[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[(x * 2) as u8, (y * 3) as u8, 100]);
        }
    }
    assert!(surrounding_texture(&grad, w, h, the_hole, 12) < 4.0);
}

/// Zona apagada grande: num nível reduzido não sobra nenhum pedaço de origem inteiro fora do buraco, mas no nível
/// seguinte já sobra. Não pode rebentar.
#[test]
fn exemplar_fill_survives_level_without_sources() {
    for (w, h, the_hole) in [(100usize, 100usize, hole(15, 15, 70, 70)), (120, 90, hole(8, 8, 104, 74)), (64, 64, hole(0, 0, 64, 64)), (200, 60, hole(10, 6, 180, 48))] {
        let mut px = vec![255u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if ((x / 3) + (y / 5)) % 2 == 0 { 40 } else { 220 };
                px[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[v, v, v]);
            }
        }
        fill_exemplar(&mut px, w, h, the_hole, None);
        assert_eq!(px.len(), w * h * 4);
    }
}

#[test]
fn large_hole_is_solved_by_levels() {
    let (w, h) = (160, 120);
    let mut px = halves(w, h, [10, 200, 10, 255], [10, 200, 10, 255]);
    for y in 20..100 {
        for x in 30..130 {
            px[(y * w + x) * 4] = 250;
            px[(y * w + x) * 4 + 1] = 0;
        }
    }
    fill(&mut px, w, h, hole(30, 20, 100, 80), None);
    let c = (60 * w + 80) * 4;
    assert!((px[c] as i32 - 10).abs() <= 2 && (px[c + 1] as i32 - 200).abs() <= 2);
}

#[test]
fn a_mask_limits_what_is_filled() {
    let (w, h) = (24, 24);
    let mut px = halves(w, h, [200, 100, 50, 255], [200, 100, 50, 255]);
    let (a, b) = ((10 * w + 10) * 4, (13 * w + 13) * 4);
    px[a..a + 3].copy_from_slice(&[0, 0, 0]);
    px[b..b + 3].copy_from_slice(&[0, 0, 0]);
    // a máscara do buraco (8×8 a partir de 8,8) só cobre o píxel (10,10)
    let mut mask = vec![0u8; 64];
    mask[2 * 8 + 2] = 255;
    fill(&mut px, w, h, hole(8, 8, 8, 8), Some(&mask));
    assert!((px[a] as i32 - 200).abs() <= 1, "o píxel coberto foi preenchido");
    assert_eq!(&px[b..b + 3], &[0, 0, 0], "o que a máscara não cobre fica como estava");
}
