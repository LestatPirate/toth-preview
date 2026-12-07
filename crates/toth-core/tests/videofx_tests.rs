// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Compor as imagens de um vídeo editado (tela, véus e camadas) e as anotações no tempo.

use toth_core::timeline::EditTrack::{Microphone, System, Video};
use toth_core::videoedit::{VideoEdit, VideoOp, canvas_size};
use toth_core::videofx::{Layer, Veil, blend, place, rgba_to_nv12, veil};
use toth_core::{Point, Uuid};

fn solid(width: usize, height: usize, colour: [u8; 4]) -> Vec<u8> {
    colour.repeat(width * height)
}

fn pixel(image: &[u8], width: usize, x: usize, y: usize) -> [u8; 4] {
    let i = (y * width + x) * 4;
    [image[i], image[i + 1], image[i + 2], image[i + 3]]
}

#[test]
fn layers_blend_with_their_alpha_where_they_are() {
    let mut canvas = solid(8, 6, [0, 0, 0, 255]);
    // 2×2: vermelho opaco, vermelho a metade, transparente, verde opaco
    let layer = Layer { x: 3, y: 2, width: 2, height: 2, rgba: vec![255, 0, 0, 255, 255, 0, 0, 128, 9, 9, 9, 0, 0, 255, 0, 255] };
    blend(&mut canvas, 8, 6, &layer, 0.0, 0.0);
    assert_eq!(pixel(&canvas, 8, 3, 2), [255, 0, 0, 255]);
    assert_eq!(pixel(&canvas, 8, 4, 2), [128, 0, 0, 255]);
    assert_eq!(pixel(&canvas, 8, 3, 3), [0, 0, 0, 255], "transparente: fica o que estava");
    assert_eq!(pixel(&canvas, 8, 4, 3), [0, 255, 0, 255]);
    // deslocada (a seguir uma zona), e a sair da tela sem rebentar
    let mut moved = solid(8, 6, [0, 0, 0, 255]);
    blend(&mut moved, 8, 6, &layer, 2.4, -1.0);
    assert_eq!(pixel(&moved, 8, 5, 1), [255, 0, 0, 255]);
    blend(&mut moved, 8, 6, &layer, 4.0, 4.0);
    blend(&mut moved, 8, 6, &layer, -20.0, -20.0);
    assert_eq!(pixel(&moved, 8, 7, 5), [0, 0, 0, 255], "só a parte que cabe se desenha");
    blend(&mut moved, 8, 6, &layer, 3.0, 3.0);
    assert_eq!(pixel(&moved, 8, 6, 5), [255, 0, 0, 255]);
}

#[test]
fn veils_pixelate_or_blur_only_their_zone() {
    // xadrez de 1 px preto e branco: pixelizado em blocos de 4, cada bloco fica cinzento
    let (w, h) = (16, 8);
    let mut image: Vec<u8> = (0..w * h).flat_map(|i| if (i % w + i / w) % 2 == 0 { [255, 255, 255, 255] } else { [0, 0, 0, 255] }).collect();
    let original = image.clone();
    veil(&mut image, w, h, &Veil { x: 4.0, y: 0.0, width: 8.0, height: 8.0, amount: 4.0, gaussian: false }, 0.0, 0.0);
    assert_eq!(pixel(&image, w, 5, 3), [127, 127, 127, 255]);
    assert_eq!(pixel(&image, w, 11, 7), [127, 127, 127, 255]);
    assert_eq!(pixel(&image, w, 3, 3), pixel(&original, w, 3, 3), "fora da zona nada muda");
    assert_eq!(pixel(&image, w, 12, 0), pixel(&original, w, 12, 0));
    // desfoque: uma aresta dura passa a ser uma rampa
    let mut edge: Vec<u8> = (0..32 * 4).flat_map(|i| if i % 32 < 16 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
    veil(&mut edge, 32, 4, &Veil { x: 0.0, y: 0.0, width: 32.0, height: 4.0, amount: 5.0, gaussian: true }, 0.0, 0.0);
    let (near, middle, far) = (pixel(&edge, 32, 12, 2)[0], pixel(&edge, 32, 16, 2)[0], pixel(&edge, 32, 20, 2)[0]);
    assert!(near > 5 && near < middle && middle < far && far < 250, "rampa: {near} {middle} {far}");
    assert!(pixel(&edge, 32, 1, 2)[0] < 5 && pixel(&edge, 32, 30, 2)[0] > 250, "longe da aresta fica igual");
    // um véu fora da tela, ou deslocado para fora, não faz nada
    let mut same = original.clone();
    veil(&mut same, w, h, &Veil { x: 100.0, y: 0.0, width: 8.0, height: 8.0, amount: 4.0, gaussian: false }, 0.0, 0.0);
    veil(&mut same, w, h, &Veil { x: 4.0, y: 0.0, width: 8.0, height: 8.0, amount: 4.0, gaussian: true }, 0.0, 50.0);
    assert_eq!(same, original);
}

#[test]
fn the_video_is_scaled_and_rotated_into_its_canvas() {
    // 4×2: metade esquerda vermelha, metade direita azul
    let source: Vec<u8> = (0..8).flat_map(|i| if i % 4 < 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
    // sem alterações fica igual
    assert_eq!(place(&source, 4, 2, 4.0, 2.0, 0.0, 4, 2), source);
    // ao dobro: 8×4, com as mesmas metades
    let big = place(&source, 4, 2, 8.0, 4.0, 0.0, 8, 4);
    assert_eq!(pixel(&big, 8, 1, 1), [255, 0, 0, 255]);
    assert_eq!(pixel(&big, 8, 6, 2), [0, 0, 255, 255]);
    // rodado 90° (sentido dos ponteiros): a tela fica 2×4 e o que estava à esquerda fica em cima
    assert_eq!(canvas_size(4.0, 2.0, 90.0), (2, 4));
    let turned = place(&source, 4, 2, 4.0, 2.0, 90.0, 2, 4);
    assert_eq!(pixel(&turned, 2, 0, 0), [255, 0, 0, 255]);
    assert_eq!(pixel(&turned, 2, 1, 3), [0, 0, 255, 255]);
    // rodado 45°: a caixa cresce e os cantos ficam pretos
    let (cw, ch) = canvas_size(100.0, 100.0, 45.0);
    assert_eq!((cw, ch), (142, 142));
    let diamond = place(&solid(100, 100, [200, 200, 200, 255]), 100, 100, 100.0, 100.0, 45.0, 142, 142);
    assert_eq!(pixel(&diamond, 142, 2, 2), [0, 0, 0, 255]);
    assert_eq!(pixel(&diamond, 142, 71, 71), [200, 200, 200, 255]);
    assert_eq!(canvas_size(801.0, 601.0, 0.0), (802, 602), "a tela tem sempre medidas pares");
    assert_eq!(canvas_size(800.0, 600.0, 180.0), (800, 600));
}

#[test]
fn rgba_goes_to_nv12_like_bgra_does() {
    use toth_core::recording::bgra_to_nv12;
    let rgba: Vec<u8> = (0..8 * 4).flat_map(|i| [(i * 7 % 256) as u8, (i * 13 % 256) as u8, (i * 29 % 256) as u8, 255]).collect();
    let bgra: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
    let (mut a, mut b) = (Vec::new(), Vec::new());
    rgba_to_nv12(&rgba, 8, 4, &mut a);
    bgra_to_nv12(&bgra, 8, 4, &mut b);
    assert_eq!(a, b);
}

#[test]
fn overlays_have_times_follow_and_are_saved() {
    let all = [Video, System, Microphone];
    let mut e = VideoEdit::new(10.0, &all);
    let (first, second) = (Uuid::from_u128(1), Uuid::from_u128(2));
    // duas anotações novas no pacote: ganham início na posição de reprodução e 3 s (ou até ao fim)
    assert!(e.sync_overlays(&[first], 2.0));
    assert!(e.sync_overlays(&[first, second], 9.0));
    assert!(!e.sync_overlays(&[first, second], 5.0), "já estavam: nada muda");
    let o = e.overlays();
    assert_eq!((o[0].start, o[0].end), (2.0, 5.0));
    assert_eq!((o[1].start, o[1].end), (9.0, 10.0));
    assert!(o[0].contains(2.0) && o[0].contains(4.99) && !o[0].contains(5.0));
    // mudar os tempos: dentro do vídeo e com pelo menos um quadro
    let op = |json: String| serde_json::from_str::<VideoOp>(&json).unwrap();
    assert!(e.apply(op(format!(r#"{{"op":"setOverlayRange","id":"{first}","start":1,"end":99}}"#))));
    assert_eq!((e.overlays()[0].start, e.overlays()[0].end), (1.0, 10.0));
    assert!(e.apply(op(format!(r#"{{"op":"setOverlayRange","id":"{first}","end":0.5}}"#))));
    assert!((e.overlays()[0].end - e.overlays()[0].start - 1.0 / 30.0).abs() < 1e-9, "o fim nunca fica antes do início");
    e.apply(VideoOp::Undo);
    // seguir: desloca-se em linha reta até ao deslocamento final
    assert!(e.apply(op(format!(r#"{{"op":"setOverlayFollow","id":"{first}","dx":90,"dy":-45}}"#))));
    assert_eq!(e.overlays()[0].end_offset, Some(Point::new(90.0, -45.0)));
    assert_eq!(e.overlays()[0].offset_at(1.0), (0.0, 0.0));
    assert_eq!(e.overlays()[0].offset_at(4.0), (30.0, -15.0));
    assert_eq!(e.overlays()[0].offset_at(50.0), (90.0, -45.0));
    assert_eq!(e.overlays()[1].offset_at(9.5), (0.0, 0.0), "a outra não segue nada");
    // a tela
    assert!(e.apply(op(r#"{"op":"setOutput","width":640,"height":360,"rotation":450}"#.into())));
    assert_eq!(e.output(), (Some((640.0, 360.0)), 90.0));
    // fica tudo no ficheiro, no formato do Mac, e volta igual
    let text = String::from_utf8(e.to_json().unwrap()).unwrap();
    assert!(text.contains(r#""outputWidth":640.0,"outputHeight":360.0,"outputRotation":90.0"#), "{text}");
    assert!(text.contains(r#""endOffset":{"x":90.0,"y":-45.0}"#) && text.contains(r#""overlays":[{"id":"#), "{text}");
    let back = VideoEdit::open(10.0, &all, Some(text.as_bytes()));
    assert_eq!(back.overlays(), e.overlays());
    assert_eq!(back.output(), e.output());
    // o que o Mac escreve (identificador em maiúsculas, sem deslocamento) também se lê
    let mac = br#"{"timeline":{"sourceDuration":10,"lanes":[{"track":"video","clips":[{"media":0,"src":{"start":0,"end":10},"at":0}]},{"track":"system","clips":[{"media":0,"src":{"start":0,"end":10},"at":0}]},{"track":"microphone","clips":[{"media":0,"src":{"start":0,"end":10},"at":0}]}]},"media":{},"nextMedia":1,"overlays":[{"id":"6B1F7C3E-8A2D-4E5B-9C10-0A1B2C3D4E00","start":1.5,"end":4.5}],"outputRotation":180}"#;
    let from_mac = VideoEdit::open(10.0, &all, Some(mac));
    assert_eq!(from_mac.overlays().len(), 1);
    assert_eq!((from_mac.overlays()[0].start, from_mac.output().1), (1.5, 180.0));
    // uma anotação apagada no pacote perde os tempos; sem tela nem anotações, e sem seguir, não sobra nada
    assert!(e.sync_overlays(&[], 0.0));
    assert!(e.overlays().is_empty());
    e.apply(op(r#"{"op":"setOutput","rotation":0}"#.into()));
    assert!(e.to_json().is_none());
    e.apply(VideoOp::Undo);
    e.apply(VideoOp::Undo);
    assert_eq!(e.overlays().len(), 2, "desfazer repõe as anotações");
    assert!(e.apply(op(format!(r#"{{"op":"setOverlayFollow","id":"{first}"}}"#))));
    assert_eq!(e.overlays()[0].end_offset, None);
}
