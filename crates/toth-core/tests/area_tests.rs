// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Os testes de `AreaMaskTests` do Mac (DocumentTests.swift) e as operações de área do editor.

use toth_core::area_mask::{AreaMask, Combine, area_after_erasing};
use toth_core::{CaptureDocument, EditOp, EditSession, Point, Rect, Shape, Style};

#[test]
fn rect_and_ellipse() {
    let r = AreaMask::rect(Rect::new(10.2, 10.7, 20.0, 10.0));
    assert!(r.x == 10 && r.y == 10 && r.width == 21 && r.height == 11 && r.is_full_rect() && r.contains(Point::new(15.0, 15.0)));
    let e = AreaMask::ellipse(Rect::new(0.0, 0.0, 100.0, 50.0));
    assert!(e.value(0, 0) == 0 && e.value(50, 25) == 255 && !e.is_full_rect());
    assert!(e.value(50, 0) > 100, "meio da borda de cima: metade dentro");
}

#[test]
fn wand_contiguous_and_global() {
    let (w, h) = (10usize, 10usize);
    let mut px = vec![255u8; w * h * 4]; // branco
    let mut paint = |x: usize, y: usize| px[(y * w + x) * 4..(y * w + x) * 4 + 3].copy_from_slice(&[0, 0, 255]);
    for y in 2..=4 {
        for x in 2..=4 {
            paint(x, y); // quadrado azul
        }
    }
    paint(8, 8); // píxel azul solto
    let c = AreaMask::wand(&px, w, h, Point::new(3.0, 3.0), 10, true).unwrap();
    assert!(c.x == 2 && c.y == 2 && c.width == 3 && c.height == 3 && c.count() == 9);
    let g = AreaMask::wand(&px, w, h, Point::new(3.0, 3.0), 10, false).unwrap();
    assert!(g.count() == 10 && g.width == 7);
    let bg = AreaMask::wand(&px, w, h, Point::new(0.0, 0.0), 10, true).unwrap();
    assert_eq!(bg.count(), 100 - 10);
    assert!(AreaMask::wand(&px, w, h, Point::new(20.0, 3.0), 10, true).is_none());
}

#[test]
fn combine_add_subtract_trim() {
    let a = AreaMask::rect(Rect::new(0.0, 0.0, 10.0, 10.0));
    let b = AreaMask::rect(Rect::new(5.0, 5.0, 10.0, 10.0));
    let u = a.combined(&b, Combine::Add);
    assert!(u.rect_bounds() == Rect::new(0.0, 0.0, 15.0, 15.0) && u.count() == 175 && u.value(12, 2) == 0);
    let d = u.combined(&b, Combine::Subtract);
    assert!(d.count() == 75 && d.value(7, 7) == 0 && d.value(2, 2) == 255);
    assert!(a.combined(&a, Combine::Subtract).is_empty());
    assert_eq!(a.combined(&b, Combine::Replace), b);
}

#[test]
fn area_mask_clips_to_rect() {
    let m = AreaMask::rect(Rect::new(-10.0, -10.0, 30.0, 30.0));
    let c = m.clipped(Rect::new(0.0, 0.0, 100.0, 50.0));
    assert!(c.rect_bounds() == Rect::new(0.0, 0.0, 20.0, 20.0) && c.is_full_rect());
    assert!(m.clipped(Rect::new(50.0, 50.0, 10.0, 10.0)).is_empty());
    assert_eq!(m.clipped(Rect::new(-20.0, -20.0, 100.0, 100.0)), m);
}

#[test]
fn erasing_a_band_at_an_edge_is_a_crop() {
    let area = Rect::new(0.0, 0.0, 600.0, 400.0);
    // uma faixa de lado a lado junto ao topo (com 4 px de folga): sobra o resto
    assert_eq!(area_after_erasing(area, Rect::new(3.0, 2.0, 595.0, 98.0)), Some(Rect::new(0.0, 100.0, 600.0, 300.0)));
    // junto à direita, de cima a baixo
    assert_eq!(area_after_erasing(area, Rect::new(450.0, 0.0, 150.0, 400.0)), Some(Rect::new(0.0, 0.0, 450.0, 400.0)));
    // no meio, ou a área toda, não é recorte
    assert_eq!(area_after_erasing(area, Rect::new(0.0, 100.0, 600.0, 50.0)), None);
    assert_eq!(area_after_erasing(area, area), None);
    // tem de sobrar pelo menos 8 px
    assert_eq!(area_after_erasing(area, Rect::new(0.0, 0.0, 600.0, 395.0)), None);
}

fn rect_shape(x: f64, y: f64, w: f64, h: f64) -> Shape {
    Shape::Rect { origin: Point::new(x, y), width: w, height: h }
}

#[test]
fn cutting_a_band_joins_the_two_parts_in_one_undo_step() {
    let mut s = EditSession::new(CaptureDocument::new(600.0, 400.0));
    let above = s.perform(&EditOp::Add { shape: rect_shape(20.0, 20.0, 50.0, 30.0), style: Style::default() }).unwrap();
    let below = s.perform(&EditOp::Add { shape: rect_shape(20.0, 320.0, 50.0, 30.0), style: Style::default() }).unwrap();
    let steps = |s: &EditSession| {
        let mut probe = s.clone();
        let mut n = 0;
        while probe.undo() {
            n += 1;
        }
        n
    };
    let before = steps(&s);

    // corta as linhas 100…200: o que estava depois sobe 100 px e a área encolhe
    let created = s.perform_all(&EditOp::CutOut { start: 100.0, end: 200.0, horizontal: true, asset: "TAIL.png".into() });
    assert_eq!(created.len(), 2, "apagado e imagem, sem linha de corte");
    let doc = s.document();
    assert!(doc.annotations().iter().all(|a| a.id != below), "o que estava todo depois da faixa vai nos píxeis levantados");
    assert!(doc.annotations().iter().any(|a| a.id == above));
    let image = doc.annotations().iter().find(|a| a.id == created[1]).unwrap();
    assert!(matches!(&image.shape, Shape::Image { origin, width, height, asset } if *origin == Point::new(0.0, 100.0) && *width == 600.0 && *height == 200.0 && asset == "TAIL.png"));
    let group = image.group.expect("as peças do corte ficam agrupadas");
    assert!(created.iter().all(|id| doc.annotations().iter().find(|a| a.id == *id).unwrap().group == Some(group)));
    assert_eq!(doc.area(), Rect::new(0.0, 0.0, 600.0, 300.0), "a área encolhe a altura da faixa");

    // achatar tudo numa imagem só faz parte do mesmo passo: desfazer uma vez repõe tudo como estava
    s.amend(&EditOp::Flatten { asset: "FLAT.png".into() });
    assert_eq!(steps(&s), before + 1);
    let doc = s.document();
    assert_eq!(doc.area(), Rect::new(0.0, 0.0, 600.0, 300.0));
    assert!(doc.annotations().iter().any(|a| matches!(&a.shape, Shape::Image { asset, .. } if asset == "FLAT.png")));
    assert!(s.undo());
    assert_eq!(s.document().annotations().len(), 2);
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 600.0, 400.0));

    // uma faixa encostada à borda (ou fora da área) não se corta
    assert!(s.perform_all(&EditOp::CutOut { start: 0.0, end: 50.0, horizontal: true, asset: "X.png".into() }).is_empty());
    assert!(s.perform_all(&EditOp::CutOut { start: 550.0, end: 700.0, horizontal: false, asset: "X.png".into() }).is_empty());
    // na vertical
    let v = s.perform_all(&EditOp::CutOut { start: 200.0, end: 350.0, horizontal: false, asset: "V.png".into() });
    assert_eq!(v.len(), 2);
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 450.0, 400.0));
}

/// Um corte como a app o faz: tirar a faixa e achatar o resultado, no mesmo passo.
fn cut_and_flatten(s: &mut EditSession, start: f64, end: f64, horizontal: bool, n: usize) {
    assert_eq!(s.perform_all(&EditOp::CutOut { start, end, horizontal, asset: format!("TAIL{n}.png") }).len(), 2);
    let area = s.document().area();
    s.amend(&EditOp::Flatten { asset: format!("FLAT{n}.png") });
    assert_eq!(s.document().area(), area, "achatar não muda a área");
}

#[test]
fn consecutive_cuts_keep_shrinking_the_area() {
    // com um objeto a atravessar a faixa, que também não pode segurar a área
    let mut s = EditSession::new(CaptureDocument::new(600.0, 400.0));
    s.perform(&EditOp::Add { shape: rect_shape(20.0, 50.0, 50.0, 340.0), style: Style::default() }).unwrap();
    cut_and_flatten(&mut s, 100.0, 200.0, true, 1);
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 600.0, 300.0));
    cut_and_flatten(&mut s, 50.0, 100.0, true, 2);
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 600.0, 250.0));
    cut_and_flatten(&mut s, 200.0, 350.0, false, 3);
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 450.0, 250.0));
    cut_and_flatten(&mut s, 10.0, 60.0, false, 4);
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 400.0, 250.0));
    // cada corte desfaz-se num só passo
    for expected in [(450.0, 250.0), (600.0, 250.0), (600.0, 300.0), (600.0, 400.0)] {
        assert!(s.undo());
        assert_eq!(s.document().area(), Rect::new(0.0, 0.0, expected.0, expected.1));
    }
}

#[test]
fn cuts_also_shrink_an_area_chosen_by_hand() {
    let mut s = EditSession::new(CaptureDocument::new(600.0, 400.0));
    s.perform(&EditOp::SetArea { rect: Rect::new(-50.0, -50.0, 700.0, 500.0).into() });
    cut_and_flatten(&mut s, 100.0, 200.0, true, 1);
    assert_eq!(s.document().area(), Rect::new(-50.0, -50.0, 700.0, 400.0));
    cut_and_flatten(&mut s, 100.0, 200.0, false, 2);
    assert_eq!(s.document().area(), Rect::new(-50.0, -50.0, 600.0, 400.0));
}

#[test]
fn erasing_an_area_leaves_the_canvas_fitted_and_an_edge_band_is_cropped() {
    let mut s = EditSession::new(CaptureDocument::new(600.0, 400.0));
    // uma zona no meio: fica um «Apagado» (com a máscara, se a houver)
    let id = s.perform(&EditOp::EraseArea { rect: Rect::new(100.0, 100.0, 50.0, 40.0).into(), mask: Some("mask-1.png".into()) }).unwrap();
    assert!(matches!(&s.document().annotations().iter().find(|a| a.id == id).unwrap().shape, Shape::Erase { mask: Some(m), .. } if m == "mask-1.png"));
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 600.0, 400.0));
    // uma faixa de borda (sem máscara): recorta a sério
    assert!(s.perform(&EditOp::EraseArea { rect: Rect::new(0.0, 0.0, 600.0, 100.0).into(), mask: None }).is_none());
    assert_eq!(s.document().area(), Rect::new(0.0, 100.0, 600.0, 300.0));
    assert!(s.undo());
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 600.0, 400.0));
}
