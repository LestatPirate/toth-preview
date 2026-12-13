// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

use toth_core::{AlignEdge, CaptureDocument, EditOp, EditSession, NewItem, Point, Rect, Shape, Style, Uuid};

fn op(json: serde_json::Value) -> EditOp {
    serde_json::from_value(json).expect("operação inválida")
}

fn style() -> serde_json::Value {
    serde_json::to_value(Style::default()).unwrap()
}

fn rect_op(x: f64, y: f64, w: f64, h: f64) -> EditOp {
    op(serde_json::json!({ "op": "add", "shape": { "rect": { "origin": { "x": x, "y": y }, "width": w, "height": h } }, "style": style() }))
}

#[test]
fn add_move_remove_and_undo_redo() {
    let mut s = EditSession::new(CaptureDocument::new(200.0, 100.0));
    assert!(!s.can_undo() && !s.can_redo());

    let id = s.perform(&rect_op(10.0, 10.0, 40.0, 20.0)).expect("devia criar um objeto");
    assert_eq!(s.document().annotations().len(), 1);

    s.perform(&op(serde_json::json!({ "op": "move", "ids": [id.to_string()], "dx": 5, "dy": -3 })));
    assert_eq!(s.document().annotations()[0].shape.bounds(), Rect::new(15.0, 7.0, 40.0, 20.0));

    s.perform(&op(serde_json::json!({ "op": "remove", "ids": [id.to_string()] })));
    assert!(s.document().annotations().is_empty());

    assert!(s.undo());
    assert_eq!(s.document().annotations()[0].shape.bounds(), Rect::new(15.0, 7.0, 40.0, 20.0));
    assert!(s.undo());
    assert_eq!(s.document().annotations()[0].shape.bounds(), Rect::new(10.0, 10.0, 40.0, 20.0));
    assert!(s.redo());
    assert_eq!(s.document().annotations()[0].shape.bounds(), Rect::new(15.0, 7.0, 40.0, 20.0));
    // uma edição nova depois de desfazer apaga o que havia para refazer
    s.perform(&rect_op(0.0, 0.0, 5.0, 5.0));
    assert!(!s.can_redo());
}

#[test]
fn the_area_follows_the_content_and_undo_restores_it() {
    let mut s = EditSession::new(CaptureDocument::new(200.0, 100.0));
    let id = s.perform(&rect_op(180.0, 80.0, 60.0, 40.0)).unwrap();
    // 180+60+2 e 80+40+2 (meia espessura da linha)
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 242.0, 122.0));
    s.perform(&op(serde_json::json!({ "op": "remove", "ids": [id.to_string()] })));
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 200.0, 100.0));
    s.undo();
    assert_eq!(s.document().area(), Rect::new(0.0, 0.0, 242.0, 122.0));
}

#[test]
fn preview_changes_nothing_and_grows_the_area_with_the_gesture() {
    let mut s = EditSession::new(CaptureDocument::new(200.0, 100.0));
    let id = s.perform(&rect_op(10.0, 10.0, 40.0, 20.0)).unwrap();
    let before = s.document().clone();
    let (shown, _) = s.preview(&op(serde_json::json!({ "op": "move", "ids": [id.to_string()], "dx": 500, "dy": 0 })));
    assert_eq!(shown.annotations()[0].shape.bounds().min_x(), 510.0);
    // a área acompanha o objeto que sai dela…
    assert_eq!(shown.area(), Rect::new(0.0, 0.0, 552.0, 100.0)); // (com a meia espessura do traço)
    // … mas a meio do gesto não encolhe: um objeto que estava fora e volta para dentro não a faz saltar
    let wide = s.perform(&rect_op(300.0, 10.0, 40.0, 20.0)).unwrap();
    let grown = s.document().area();
    assert!(grown.width > 340.0);
    let (back, _) = s.preview(&op(serde_json::json!({ "op": "move", "ids": [wide.to_string()], "dx": -200, "dy": 0 })));
    assert_eq!(back.area(), grown);
    s.undo();
    assert_eq!(s.document(), &before);
    assert!(s.can_redo());
}

#[test]
fn an_operation_that_changes_nothing_leaves_no_undo_step() {
    let mut s = EditSession::new(CaptureDocument::new(200.0, 100.0));
    let id = s.perform(&rect_op(10.0, 10.0, 40.0, 20.0)).unwrap();
    s.perform(&op(serde_json::json!({ "op": "move", "ids": [id.to_string()], "dx": 0, "dy": 0 })));
    s.undo();
    assert!(s.document().annotations().is_empty() && !s.can_undo());
}

#[test]
fn steps_follow_the_sequence_and_a_restart_is_used_once() {
    let mut doc = CaptureDocument::new(200.0, 100.0);
    doc.next_step_number = Some(7);
    let mut s = EditSession::new(doc);
    let step = |x: f64| op(serde_json::json!({ "op": "addStep", "center": { "x": x, "y": 20 }, "radius": 18, "style": style() }));
    s.perform(&step(20.0));
    s.perform(&step(60.0));
    let numbers: Vec<i64> = s.document().ordered().iter().filter_map(|a| a.shape.step_number()).collect();
    assert_eq!(numbers, vec![7, 8]);
    assert_eq!(s.document().next_step_number, None);
    assert_eq!(s.document().ordered()[0].shape.step_radius(), Some(18.0));
}

#[test]
fn text_edits_set_the_string_the_box_height_and_convert_old_text() {
    let mut s = EditSession::new(CaptureDocument::new(400.0, 300.0));
    let boxed = s
        .perform(&op(serde_json::json!({ "op": "add", "style": style(),
            "shape": { "textBox": { "origin": { "x": 10, "y": 10 }, "width": 240, "height": 53, "string": "", "fontSize": 24 } } })))
        .unwrap();
    // a caixa acompanhou o texto: texto e altura num só passo de desfazer
    s.perform(&op(serde_json::json!({ "op": "setText", "id": boxed.to_string(), "string": "um\ndois", "bodyHeight": 80 })));
    let a = s.document().annotations()[0].clone();
    assert!(a.editable_string() == Some("um\ndois") && a.shape.bounds() == Rect::new(10.0, 10.0, 240.0, 80.0));
    assert_eq!(a.text_area(), Some(Rect::new(20.0, 18.0, 220.0, 64.0)));
    s.undo();
    assert!(s.document().annotations()[0].editable_string() == Some("") && s.document().annotations()[0].shape.bounds().height == 53.0);

    // retângulo: o texto vai para a legenda, e o tamanho da letra só fica guardado havendo texto
    let r = s.perform(&rect_op(10.0, 120.0, 200.0, 100.0)).unwrap();
    s.perform(&op(serde_json::json!({ "op": "setText", "id": r.to_string(), "string": "dentro", "bodyHeight": null })));
    s.perform(&op(serde_json::json!({ "op": "setFontSize", "ids": [r.to_string(), boxed.to_string()], "size": 32 })));
    fn find(s: &EditSession, id: toth_core::Uuid) -> toth_core::Annotation {
        s.document().annotations().iter().find(|x| x.id == id).unwrap().clone()
    }
    assert!(find(&s, r).caption == "dentro" && find(&s, r).effective_font_size() == Some(32.0));
    assert_eq!(find(&s, boxed).effective_font_size(), Some(32.0));

    // texto antigo (sem caixa): ao editar passa a caixa de texto, com a cor da linha no texto e sem contorno
    let old = s
        .perform(&op(serde_json::json!({ "op": "add", "style": style(),
            "shape": { "text": { "origin": { "x": 250, "y": 20 }, "string": "antigo", "fontSize": 20 } } })))
        .unwrap();
    s.perform(&op(serde_json::json!({ "op": "setText", "id": old.to_string(), "string": "novo", "bodyHeight": null })));
    let converted = find(&s, old);
    assert!(matches!(converted.shape, Shape::TextBox { .. }) && converted.editable_string() == Some("novo"));
    assert!(converted.style.text.color_hex.as_deref() == Some("#FF3B30") && !converted.style.line_visible);
    assert!(converted.shape.bounds().width >= 160.0);
}

#[test]
fn rotation_and_copies_with_new_groups() {
    let mut s = EditSession::new(CaptureDocument::new(400.0, 300.0));
    let a = s.perform(&rect_op(10.0, 10.0, 40.0, 20.0)).unwrap();
    let b = s.perform(&rect_op(100.0, 10.0, 40.0, 20.0)).unwrap();
    s.perform(&op(serde_json::json!({ "op": "setRotation", "ids": [a.to_string()], "degrees": 450 })));
    s.perform(&op(serde_json::json!({ "op": "rotateBy", "ids": [a.to_string(), b.to_string()], "degrees": 90 })));
    let rot = |s: &EditSession, id| s.document().annotations().iter().find(|x| x.id == id).unwrap().rotation;
    assert!(rot(&s, a) == 180.0 && rot(&s, b) == 90.0);

    // duas cópias de um grupo: ficam por cima, deslocadas, num grupo novo só delas
    let mut doc = s.document().clone();
    doc.group(&[a, b].into_iter().collect());
    let originals: Vec<_> = doc.ordered();
    let mut s = EditSession::new(doc);
    let created = s.perform_all(&op(serde_json::json!({ "op": "insertCopies", "annotations": originals, "dx": 24, "dy": 24 })));
    assert_eq!(created.len(), 2);
    let all = s.document().ordered();
    assert_eq!(all.len(), 4);
    let copies: Vec<_> = all.iter().filter(|x| created.contains(&x.id)).collect();
    assert!(copies.iter().all(|c| c.z > originals[1].z));
    assert_eq!(copies[0].shape.bounds().min_x(), originals[0].shape.bounds().min_x() + 24.0);
    assert!(copies[0].group.is_some() && copies[0].group == copies[1].group && copies[0].group != originals[0].group);
    assert_eq!(copies[0].rotation, originals[0].rotation);
    s.undo();
    assert_eq!(s.document().annotations().len(), 2); // um só passo de desfazer tira as duas cópias
}

#[test]
fn handles_style_visibility_and_order() {
    let mut s = EditSession::new(CaptureDocument::new(200.0, 100.0));
    let a = s.perform(&rect_op(10.0, 10.0, 20.0, 20.0)).unwrap();
    let b = s.perform(&rect_op(50.0, 10.0, 20.0, 20.0)).unwrap();

    // arrastar o canto inferior direito (alça 2)
    s.perform(&op(serde_json::json!({ "op": "moveHandle", "id": a.to_string(), "index": 2, "point": { "x": 45, "y": 60 }, "keepAspect": false })));
    let shape = s.document().annotations().iter().find(|x| x.id == a).unwrap().shape.clone();
    assert_eq!(shape, Shape::Rect { origin: Point::new(10.0, 10.0), width: 35.0, height: 50.0 });

    let mut blue = Style::default();
    blue.color_hex = "#007AFF".into();
    blue.line_width = 9.0;
    s.perform(&op(serde_json::json!({ "op": "setStyle", "ids": [a.to_string(), b.to_string()], "style": blue })));
    assert!(s.document().annotations().iter().all(|x| x.style.color_hex == "#007AFF" && x.style.line_width == 9.0));

    s.perform(&op(serde_json::json!({ "op": "setVisible", "id": b.to_string(), "visible": false })));
    assert!(!s.document().annotations().iter().find(|x| x.id == b).unwrap().visible);

    s.perform(&op(serde_json::json!({ "op": "bringToFront", "id": a.to_string() })));
    assert_eq!(s.document().ordered().last().unwrap().id, a);
    s.perform(&op(serde_json::json!({ "op": "sendToBack", "id": a.to_string() })));
    assert_eq!(s.document().ordered().first().unwrap().id, a);
}

fn rect_at(x: f64, y: f64, w: f64, h: f64) -> Shape {
    Shape::Rect { origin: Point::new(x, y), width: w, height: h }
}

/// Um estilo sem contorno: a caixa no documento é exatamente a da forma.
fn plain() -> Style {
    Style { line_visible: false, ..Style::default() }
}

fn world(s: &EditSession, id: Uuid) -> (f64, f64, f64, f64) {
    let b = s.document().annotations().iter().find(|a| a.id == id).unwrap().world_bounds();
    (b.x, b.y, b.width, b.height)
}

#[test]
fn groups_align_and_distribute() {
    let mut s = EditSession::new(CaptureDocument::new(400.0, 300.0));
    let a = s.perform(&EditOp::Add { shape: rect_at(10.0, 10.0, 20.0, 20.0), style: plain() }).unwrap();
    let b = s.perform(&EditOp::Add { shape: rect_at(100.0, 60.0, 40.0, 10.0), style: plain() }).unwrap();
    let c = s.perform(&EditOp::Add { shape: rect_at(300.0, 200.0, 20.0, 50.0), style: plain() }).unwrap();

    // agrupar e desagrupar; um só objeto não faz um grupo
    s.perform(&EditOp::Group { ids: vec![a] });
    assert_eq!(s.document().group_members(a), vec![a]);
    s.perform(&EditOp::Group { ids: vec![a, b] });
    assert_eq!(s.document().group_members(a).len(), 2);
    assert_eq!(s.document().group_members(c), vec![c]);
    s.perform(&EditOp::Ungroup { ids: vec![a] });
    assert_eq!(s.document().group_members(b), vec![b], "o outro membro continua no grupo, agora sozinho");
    s.perform(&EditOp::Ungroup { ids: vec![b] });

    // vários: alinham-se à caixa do conjunto (10…320 × 10…250)
    s.perform(&EditOp::Align { ids: vec![a, b, c], edge: AlignEdge::Right });
    assert_eq!((world(&s, a).0, world(&s, b).0, world(&s, c).0), (300.0, 280.0, 300.0));
    s.perform(&EditOp::Align { ids: vec![a, b, c], edge: AlignEdge::Middle });
    assert_eq!((world(&s, a).1, world(&s, b).1, world(&s, c).1), (120.0, 125.0, 105.0));
    // um só: alinha-se à área de trabalho
    s.perform(&EditOp::Align { ids: vec![b], edge: AlignEdge::Left });
    s.perform(&EditOp::Align { ids: vec![b], edge: AlignEdge::Top });
    assert_eq!((world(&s, b).0, world(&s, b).1), (0.0, 0.0));
    s.perform(&EditOp::Align { ids: vec![b], edge: AlignEdge::Center });
    assert_eq!(world(&s, b).0, 180.0);

    // distribuir: o primeiro e o último ficam; os espaços ficam iguais
    let mut d = EditSession::new(CaptureDocument::new(400.0, 300.0));
    let ids: Vec<Uuid> = [(0.0, 20.0), (30.0, 40.0), (180.0, 20.0)].iter().map(|&(x, w)| d.perform(&EditOp::Add { shape: rect_at(x, 0.0, w, 10.0), style: plain() }).unwrap()).collect();
    d.perform(&EditOp::Distribute { ids: ids.clone(), horizontal: true });
    assert_eq!((world(&d, ids[0]).0, world(&d, ids[1]).0, world(&d, ids[2]).0), (0.0, 80.0, 180.0), "espaços de 60");
    let before = world(&d, ids[1]);
    d.perform(&EditOp::Distribute { ids: ids[..2].to_vec(), horizontal: true });
    assert_eq!(world(&d, ids[1]), before, "com dois não há o que distribuir");
}

#[test]
fn a_set_is_resized_and_rotated_as_one_and_created_in_one_step() {
    let mut s = EditSession::new(CaptureDocument::new(400.0, 300.0));
    let created = s.perform_all(&EditOp::AddMany {
        items: vec![NewItem { shape: rect_at(100.0, 100.0, 40.0, 20.0), style: plain() }, NewItem { shape: rect_at(160.0, 100.0, 20.0, 20.0), style: plain() }],
        group: true,
    });
    assert_eq!(created.len(), 2);
    assert_eq!(s.document().group_members(created[0]).len(), 2, "ficam agrupados");
    // o dobro, à volta do canto de cima à esquerda do conjunto
    s.perform(&EditOp::ScaleAround { ids: created.clone(), k: 2.0, center: Point::new(100.0, 100.0) });
    assert_eq!(world(&s, created[0]), (100.0, 100.0, 80.0, 40.0));
    assert_eq!(world(&s, created[1]), (220.0, 100.0, 40.0, 40.0));
    // um fator absurdo fica limitado a 2 %
    s.perform(&EditOp::ScaleAround { ids: created.clone(), k: -3.0, center: Point::new(100.0, 100.0) });
    assert!((world(&s, created[0]).2 - 1.6).abs() < 1e-9);
    s.undo();
    // rodar 90° à volta de um ponto: o centro de cada objeto orbita e o objeto roda outro tanto
    s.perform(&EditOp::RotateAround { ids: created.clone(), degrees: 90.0, center: Point::new(100.0, 100.0) });
    let first = s.document().annotations().iter().find(|a| a.id == created[0]).unwrap().clone();
    assert_eq!(first.rotation, 90.0);
    let c = first.shape.rotation_center();
    assert!((c.x - 80.0).abs() < 1e-9 && (c.y - 140.0).abs() < 1e-9, "{c:?}");
    // desfazer tira os dois objetos de uma vez
    s.undo();
    s.undo();
    s.undo();
    assert!(s.document().annotations().is_empty());

    // trocar a forma (outro carimbo)
    let stamp = s.perform(&EditOp::Add { shape: Shape::Stamp { origin: Point::new(0.0, 0.0), width: 64.0, height: 64.0, symbol: "sf:star.fill".into() }, style: plain() }).unwrap();
    s.perform(&EditOp::SetShape { id: stamp, shape: Shape::Stamp { origin: Point::new(0.0, 0.0), width: 64.0, height: 64.0, symbol: "🎯".into() } });
    assert!(matches!(&s.document().annotations()[0].shape, Shape::Stamp { symbol, .. } if symbol == "🎯"));
}
#[test]
fn curves_steps_and_the_canvas() {
    let mut s = EditSession::new(CaptureDocument::new(400.0, 300.0));
    // linha reta ↔ curva
    let line = s.perform(&EditOp::Add { shape: Shape::Line { from: Point::new(0.0, 0.0), to: Point::new(100.0, 0.0) }, style: plain() }).unwrap();
    s.perform(&EditOp::SetCurved { ids: vec![line], on: true });
    assert!(matches!(&s.document().annotations()[0].shape, Shape::Curve { control, .. } if *control == Point::new(50.0, 25.0)), "dobra para o lado, um quarto do comprimento");
    let depth = s.undo_depth();
    s.perform(&EditOp::SetCurved { ids: vec![line], on: true });
    assert_eq!(s.undo_depth(), depth, "já era curva: nada muda");
    s.perform(&EditOp::SetCurved { ids: vec![line], on: false });
    assert!(matches!(&s.document().annotations()[0].shape, Shape::Line { .. }));
    s.perform(&EditOp::Remove { ids: vec![line] });

    // etapas: a seguinte continua a partir da de cima; pode fixar-se o próximo número; mudar um número não mexe nos outros
    let a = s.perform(&EditOp::AddStep { center: Point::new(50.0, 50.0), radius: None, style: plain() }).unwrap();
    let b = s.perform(&EditOp::AddStep { center: Point::new(90.0, 50.0), radius: Some(30.0), style: plain() }).unwrap();
    let number = |s: &EditSession, id: Uuid| s.document().annotations().iter().find(|x| x.id == id).unwrap().shape.step_number().unwrap();
    assert_eq!((number(&s, a), number(&s, b), s.document().upcoming_step_number()), (1, 2, 3));
    s.perform(&EditOp::SetStepNumber { id: b, number: 7 });
    assert_eq!((number(&s, a), number(&s, b), s.document().upcoming_step_number()), (1, 7, 8));
    s.perform(&EditOp::SetNextStep { number: Some(1) });
    assert_eq!(s.document().upcoming_step_number(), 1);
    let c = s.perform(&EditOp::AddStep { center: Point::new(130.0, 50.0), radius: None, style: plain() }).unwrap();
    assert_eq!((number(&s, c), s.document().upcoming_step_number()), (1, 2), "depois de usar o número fixado, a sequência continua");
    s.perform(&EditOp::SetStepRadius { ids: vec![a], radius: 1000.0 });
    assert_eq!(world(&s, a).2, 800.0, "o raio fica limitado a 400");
    s.undo();

    // tela: a área escolhida à mão deixa de se ajustar sozinha; confirmar deita fora o que ficou de fora
    let mut d = EditSession::new(CaptureDocument::new(400.0, 300.0));
    let inside = d.perform(&EditOp::Add { shape: rect_at(20.0, 20.0, 30.0, 30.0), style: plain() }).unwrap();
    let outside = d.perform(&EditOp::Add { shape: rect_at(300.0, 200.0, 50.0, 50.0), style: plain() }).unwrap();
    d.perform(&EditOp::SetArea { rect: toth_core::Rect::new(0.4, 0.0, 200.2, 4.0).into() });
    assert_eq!(d.document().area(), toth_core::Rect::new(0.0, 0.0, 200.0, 8.0), "arredonda e tem 8 px no mínimo");
    assert!(!d.document().auto_expand && d.document().has_work_area());
    d.perform(&EditOp::SetArea { rect: toth_core::Rect::new(0.0, 0.0, 200.0, 150.0).into() });
    assert_eq!(d.document().annotations().len(), 2, "mudar a área não mexe nos objetos");
    d.perform(&EditOp::ConfirmCanvas);
    let ids: Vec<Uuid> = d.document().annotations().iter().map(|x| x.id).collect();
    assert!(ids.contains(&inside) && !ids.contains(&outside));
    assert!(d.document().auto_expand, "depois do corte a área volta a acompanhar o conteúdo");
    // colar um objeto fora da área cortada: a área cresce para o mostrar, e a imagem cortada não volta
    d.perform(&EditOp::Add { shape: rect_at(250.0, 100.0, 40.0, 20.0), style: plain() });
    let grown = d.document().area();
    assert!(grown.max_x() >= 290.0 && grown.max_y() <= 150.0, "cresce só até ao objeto novo: {grown:?}");
    assert_eq!(d.document().image_rect(), toth_core::Rect::new(0.0, 0.0, 200.0, 150.0), "a parte cortada da imagem continua fora");
    d.undo();
    d.undo();
    assert_eq!(d.document().annotations().len(), 2, "desfazer o corte traz de volta o que ficou de fora");
    // uma tela aumentada à mão (com margem à volta do conteúdo) não volta a ajustar-se sozinha
    let mut wide = EditSession::new(CaptureDocument::new(200.0, 100.0));
    wide.perform(&EditOp::SetArea { rect: toth_core::Rect::new(-20.0, -20.0, 240.0, 140.0).into() });
    wide.perform(&EditOp::ConfirmCanvas);
    assert!(!wide.document().auto_expand && wide.document().area() == toth_core::Rect::new(-20.0, -20.0, 240.0, 140.0));
    d.perform(&EditOp::FitArea);
    assert_eq!(d.document().area(), toth_core::Rect::new(0.0, 0.0, 400.0, 300.0));
    d.perform(&EditOp::ResetArea);
    assert!(!d.document().has_work_area());
    // ligar o ajuste automático ajusta logo
    d.perform(&EditOp::SetArea { rect: toth_core::Rect::new(0.0, 0.0, 100.0, 100.0).into() });
    d.perform(&EditOp::SetAutoExpand { on: true });
    assert_eq!(d.document().area(), toth_core::Rect::new(0.0, 0.0, 400.0, 300.0));
    // a imagem move-se e roda; a área acompanha; repor volta ao natural
    d.perform(&EditOp::SetImageFrame { rect: toth_core::Rect::new(100.0, 0.0, 400.0, 300.0).into(), rotation: 0.0 });
    assert!(d.document().has_image_frame());
    assert_eq!(d.document().area(), toth_core::Rect::new(20.0, 0.0, 480.0, 300.0), "a imagem deslocada mais os objetos");
    d.perform(&EditOp::ResetImage);
    assert!(!d.document().has_image_frame());
    d.perform(&EditOp::SetBackground { hex: "#112233".into() });
    d.perform(&EditOp::SetTransparentBackground { on: true });
    assert!(d.document().background_hex == "#112233" && d.document().transparent_background);
}