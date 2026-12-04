// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Tradução dos testes do `CaptureCore` (Swift) que dizem respeito ao documento e ao pacote `.capture`.
//! Os nomes dos testes são os mesmos, para se poderem comparar um a um.

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::PathBuf;
use toth_core::geometry::normalized_degrees;
use toth_core::{
    Align, Annotation, CaptureContainer, CaptureDocument, Kind, ListStyle, Point, Rect, Shape, StepFormat, Style, TextFormat, Uuid,
    VAlign, WorkArea, package, zip,
};

fn p(x: f64, y: f64) -> Point {
    Point::new(x, y)
}
fn r(x: f64, y: f64, w: f64, h: f64) -> Rect {
    Rect::new(x, y, w, h)
}
fn rect(x: f64, y: f64, w: f64, h: f64) -> Shape {
    Shape::Rect { origin: p(x, y), width: w, height: h }
}
fn step(x: f64, y: f64, number: i64, radius: Option<f64>) -> Shape {
    Shape::Step { center: p(x, y), number, radius }
}
fn erase(x: f64, y: f64, w: f64, h: f64) -> Shape {
    Shape::Erase { origin: p(x, y), width: w, height: h, mask: None }
}
fn is_erase(a: &Annotation) -> bool {
    matches!(a.shape, Shape::Erase { .. })
}
fn near(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-6
}
fn json_round_trip(doc: &CaptureDocument) -> CaptureDocument {
    serde_json::from_slice(&serde_json::to_vec(doc).unwrap()).unwrap()
}

/// Caminho temporário que se apaga sozinho (ficheiro ou pasta).
struct Tmp(PathBuf);
impl Tmp {
    fn new(prefix: &str) -> Self {
        Tmp(std::env::temp_dir().join(format!("{prefix}-{}.capture", Uuid::new_v4())))
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        if self.0.is_dir() {
            let _ = fs::remove_dir_all(&self.0);
        } else {
            let _ = fs::remove_file(&self.0);
        }
    }
}

#[test]
fn remove_annotation_survives_save_and_reopen() {
    let mut doc = CaptureDocument::new(100.0, 50.0);
    let arrow = doc.add(Shape::Arrow { from: p(0.0, 0.0), to: p(10.0, 10.0) });
    let text = doc.add(Shape::Text { origin: p(5.0, 5.0), string: "oi".into(), font_size: 14.0 });
    let tmp = Tmp::new("t");
    package::write_path(&doc, Some(&[1, 2, 3]), &tmp.0).unwrap();

    let mut reopened = package::read_path(&tmp.0).unwrap();
    assert_eq!(reopened.ordered().iter().map(|a| a.id).collect::<Vec<_>>(), vec![arrow.id, text.id]);
    assert!(reopened.remove(arrow.id).is_some());
    package::write_path(&reopened, Some(&[9, 9, 9]), &tmp.0).unwrap();

    let last = package::read_path(&tmp.0).unwrap();
    assert_eq!(last.ordered().iter().map(|a| a.id).collect::<Vec<_>>(), vec![text.id]);
    let original = CaptureContainer::open(&tmp.0).unwrap().data(package::ORIGINAL_FILE);
    assert_eq!(original, Some(vec![1, 2, 3])); // original permanece intacto
}

#[test]
fn undo_by_reinsert() {
    let mut doc = CaptureDocument::new(10.0, 10.0);
    let a = doc.add(rect(0.0, 0.0, 1.0, 1.0));
    let removed = doc.remove(a.id).unwrap();
    assert!(doc.ordered().is_empty());
    doc.insert(removed);
    assert_eq!(doc.ordered(), vec![a]);
}

#[test]
fn rejects_newer_format() {
    let mut doc = CaptureDocument::new(1.0, 1.0);
    doc.format_version = 99;
    let tmp = Tmp::new("t");
    package::write_path(&doc, None, &tmp.0).unwrap();
    assert!(package::read_path(&tmp.0).is_err());
}

#[test]
fn hit_test_and_move() {
    let mut doc = CaptureDocument::new(100.0, 100.0);
    let line = doc.add(Shape::Line { from: p(0.0, 0.0), to: p(100.0, 0.0) });
    let boxed = doc.add(rect(20.0, 20.0, 10.0, 10.0));
    assert_eq!(doc.topmost(p(50.0, 2.0), 4.0).map(|a| a.id), Some(line.id));
    assert_eq!(doc.topmost(p(25.0, 25.0), 4.0).map(|a| a.id), Some(boxed.id));
    assert!(doc.topmost(p(80.0, 80.0), 4.0).is_none());
    assert_eq!(boxed.shape.translated(50.0, 0.0).bounds().min_x(), 70.0);
}

#[test]
fn resize_by_handle() {
    let s = rect(10.0, 10.0, 20.0, 20.0);
    assert_eq!(s.handle_at(p(30.0, 30.0), 2.0), Some(2));
    // arrastar o canto inferior direito mantém o superior esquerdo fixo
    assert_eq!(s.moving_handle(2, p(50.0, 40.0), false), rect(10.0, 10.0, 40.0, 30.0));
    // arrastar para além do canto oposto normaliza
    assert_eq!(s.moving_handle(2, p(0.0, 0.0), false), rect(0.0, 0.0, 10.0, 10.0));
    let arrow = Shape::Arrow { from: p(0.0, 0.0), to: p(5.0, 5.0) };
    assert_eq!(arrow.moving_handle(1, p(9.0, 9.0), false), Shape::Arrow { from: p(0.0, 0.0), to: p(9.0, 9.0) });
}

#[test]
fn callout_handles_and_tail() {
    let c = Shape::Callout { origin: p(10.0, 10.0), width: 100.0, height: 40.0, tail: p(30.0, 90.0), string: "oi".into(), font_size: 20.0 };
    assert_eq!(c.handles().len(), 5);
    assert_eq!(c.bounds().max_y(), 90.0); // inclui o ponteiro
    assert_eq!(c.moving_handle(4, p(5.0, 120.0), false).bounds().max_y(), 120.0);
    let resized = c.moving_handle(2, p(200.0, 80.0), false); // canto inferior direito
    assert_eq!(resized.callout_box(), Some(r(10.0, 10.0, 190.0, 70.0)));
    assert!(c.hits(p(40.0, 70.0), 3.0)); // sobre o ponteiro
}

#[test]
fn layer_order_and_visibility() {
    let mut doc = CaptureDocument::new(10.0, 10.0);
    let a = doc.add(rect(0.0, 0.0, 5.0, 5.0));
    let b = doc.add(rect(0.0, 0.0, 5.0, 5.0));
    doc.bring_to_front(a.id);
    assert_eq!(doc.ordered().iter().map(|x| x.id).collect::<Vec<_>>(), vec![b.id, a.id]);
    doc.send_to_back(a.id);
    assert_eq!(doc.ordered().iter().map(|x| x.id).collect::<Vec<_>>(), vec![a.id, b.id]);
    doc.set_visible(b.id, false);
    assert_eq!(doc.topmost(p(1.0, 1.0), 1.0).map(|x| x.id), Some(a.id));
}

#[test]
fn old_style_without_new_fields_still_decodes() {
    let s: Style = serde_json::from_str(r##"{"colorHex":"#FF0000","lineWidth":3,"shadow":true}"##).unwrap();
    assert!(s.opacity == 1.0 && s.fill_hex.is_none() && s.line_visible && s.shadow);
}

#[test]
fn text_box_behaves_like_box_and_keeps_format() {
    let t = Shape::TextBox { origin: p(0.0, 0.0), width: 100.0, height: 40.0, string: "a".into(), font_size: 20.0 };
    assert_eq!(t.handles().len(), 4);
    assert_eq!(t.moving_handle(2, p(150.0, 60.0), false).bounds(), r(0.0, 0.0, 150.0, 60.0));
    assert_eq!(t.with_string("b").string(), Some("b"));

    let style = Style {
        line_visible: false,
        text: TextFormat { font_name: Some("Georgia".into()), bold: true, align: Align::Center, v_align: VAlign::Middle, list: ListStyle::Numbered, ..TextFormat::default() },
        ..Style::default()
    };
    let mut doc = CaptureDocument::new(10.0, 10.0);
    doc.add_styled(t, style);
    let back = json_round_trip(&doc);
    assert_eq!(back.annotations()[0].style.text.list, ListStyle::Numbered);
    assert_eq!(back.annotations()[0].style.text.v_align, VAlign::Middle);
    assert!(!back.annotations()[0].style.line_visible);
}

#[test]
fn pixel_size_and_names() {
    let b = Shape::Blur { origin: p(0.0, 0.0), width: 10.0, height: 10.0, radius: 12.0 };
    assert_eq!(b.pixel_size(), Some(12.0));
    assert_eq!(b.with_pixel_size(30.0).pixel_size(), Some(30.0));
    assert_eq!(rect(0.0, 0.0, 1.0, 1.0).pixel_size(), None);
    assert_eq!(b.kind_name(), "Pixelização");
    assert_eq!(Shape::Highlight { origin: p(0.0, 0.0), width: 1.0, height: 1.0 }.kind_name(), "Marcador");
    let c = Shape::Callout { origin: p(0.0, 0.0), width: 1.0, height: 1.0, tail: p(0.0, 5.0), string: String::new(), font_size: 10.0 };
    assert_eq!(c.kind_name(), "Balão");
}

#[test]
fn step_formats() {
    assert_eq!(StepFormat::Arabic.label(7), "7");
    assert_eq!(StepFormat::RomanUpper.label(4), "IV");
    assert_eq!(StepFormat::RomanUpper.label(1994), "MCMXCIV");
    assert_eq!(StepFormat::RomanLower.label(9), "ix");
    assert_eq!(StepFormat::AlphaUpper.label(1), "A");
    assert_eq!(StepFormat::AlphaUpper.label(27), "AA");
    assert_eq!(StepFormat::AlphaLower.label(26), "z");
}

#[test]
fn step_sequence_and_restart() {
    let mut doc = CaptureDocument::new(10.0, 10.0);
    assert_eq!(doc.upcoming_step_number(), 1);
    let n = doc.upcoming_step_number();
    doc.add(step(1.0, 1.0, n, None));
    let n = doc.upcoming_step_number();
    doc.add(step(2.0, 2.0, n, None));
    assert_eq!(doc.upcoming_step_number(), 3);
    doc.next_step_number = Some(1); // reiniciar sequência
    assert_eq!(doc.upcoming_step_number(), 1);
    assert_eq!(json_round_trip(&doc).upcoming_step_number(), 1); // o reinício sobrevive a guardar/reabrir
}

#[test]
fn rect_and_ellipse_carry_caption() {
    let mut doc = CaptureDocument::new(10.0, 10.0);
    let mut a = doc.add(rect(0.0, 0.0, 10.0, 10.0));
    assert_eq!(a.editable_string(), Some(""));
    a.set_editable_string("dentro");
    doc.update(a);
    assert_eq!(json_round_trip(&doc).annotations()[0].editable_string(), Some("dentro"));
    assert_eq!(Annotation::new(0, Shape::Arrow { from: p(0.0, 0.0), to: p(1.0, 1.0) }).editable_string(), None);
}

#[test]
fn area_expands_and_shrinks_without_touching_image() {
    let mut doc = CaptureDocument::new(100.0, 50.0);
    assert_eq!(doc.area(), r(0.0, 0.0, 100.0, 50.0));
    // objeto dentro: nada muda
    doc.add_styled(rect(10.0, 10.0, 20.0, 20.0), Style { line_width: 2.0, line_visible: false, ..Style::default() });
    assert!(!doc.auto_fit_area());
    // objeto sai pela direita e por baixo: a área cresce, com origem inalterada
    let out = doc.add_styled(rect(90.0, 40.0, 40.0, 30.0), Style { line_width: 4.0, ..Style::default() });
    assert!(doc.auto_fit_area());
    assert_eq!(doc.area(), r(0.0, 0.0, 132.0, 72.0)); // 90+40+2 e 40+30+2 (meia linha)
    // objeto sai pela esquerda/cima: origem negativa
    let arrow = doc.add_styled(Shape::Arrow { from: p(-20.0, -10.0), to: p(5.0, 5.0) }, Style { line_width: 2.0, ..Style::default() });
    doc.auto_fit_area();
    assert!(doc.area().min_x() == -21.0 && doc.area().min_y() == -11.0);
    // a área segue o conteúdo: apagar o objeto da direita encolhe-a outra vez
    doc.remove(out.id);
    assert!(doc.auto_fit_area());
    assert!(doc.area().max_x() == 100.0 && doc.area().min_x() == -21.0);
    // um objeto escondido não conta
    doc.set_visible(arrow.id, false);
    doc.auto_fit_area();
    assert_eq!(doc.area(), doc.image_rect());
    doc.set_visible(arrow.id, true);
    doc.auto_fit_area();
    assert_eq!(doc.area().min_x(), -21.0);
    // sem auto_expand não mexe (nem cresce nem encolhe)
    doc.auto_expand = false;
    doc.work_area = Some(WorkArea { origin: p(0.0, 0.0), width: 60.0, height: 40.0 });
    assert!(!doc.auto_fit_area() && doc.area() == r(0.0, 0.0, 60.0, 40.0));
    doc.add(rect(500.0, 500.0, 5.0, 5.0));
    assert!(!doc.auto_fit_area());
    // ajustar ao conteúdo e restaurar
    doc.fit_area_to_content();
    assert!(doc.area().max_x() >= 505.0 && doc.area().min_x() <= -20.0);
    assert_eq!(doc.image_rect(), r(0.0, 0.0, 100.0, 50.0)); // a imagem original nunca muda
    doc.work_area = None;
    assert_eq!(doc.area(), doc.image_rect());
}

#[test]
fn erased_edge_bands_shrink_the_area_and_never_grow_it() {
    let mut doc = CaptureDocument::new(100.0, 50.0);
    // um apagado que sai da imagem não a faz crescer
    let big = doc.add(erase(-20.0, -20.0, 50.0, 90.0));
    doc.auto_fit_area();
    assert_eq!(doc.area(), r(30.0, 0.0, 70.0, 50.0)); // e a faixa esquerda (0…30) apagada de cima a baixo desaparece
    doc.remove(big.id);
    doc.auto_fit_area();
    assert_eq!(doc.area(), doc.image_rect());
    // faixa de baixo apagada de lado a lado: a área encolhe; uma apagada só a meio não conta
    let bottom = doc.add(erase(0.0, 40.0, 100.0, 10.0));
    doc.auto_fit_area();
    assert_eq!(doc.area(), r(0.0, 0.0, 100.0, 40.0));
    let middle = doc.add(erase(0.0, 20.0, 100.0, 5.0));
    doc.auto_fit_area();
    assert_eq!(doc.area(), r(0.0, 0.0, 100.0, 40.0));
    // um objeto por cima da faixa apagada é conteúdo: a área encolhe só até onde ele chega (y 47)
    let obj = doc.add_styled(rect(10.0, 42.0, 10.0, 5.0), Style { line_visible: false, ..Style::default() });
    doc.auto_fit_area();
    assert_eq!(doc.area(), r(0.0, 0.0, 100.0, 47.0));
    doc.remove(obj.id);
    doc.remove(middle.id);
    doc.remove(bottom.id);
    // Reparo, Blur e Pintado nunca fazem a área crescer
    doc.add(Shape::Patch { origin: p(90.0, 0.0), width: 50.0, height: 10.0, mask: None });
    doc.add(Shape::Fill { origin: p(-30.0, 0.0), width: 50.0, height: 10.0, mask: None });
    doc.auto_fit_area();
    assert_eq!(doc.area(), doc.image_rect());
}

#[test]
fn legacy_crop_decodes_as_work_area() {
    let json = r##"{"formatVersion":1,"canvasWidth":100,"canvasHeight":50,"crop":{"origin":{"x":10,"y":5},"width":40,"height":20},"annotations":[]}"##;
    let doc: CaptureDocument = serde_json::from_str(json).unwrap();
    assert_eq!(doc.area(), r(10.0, 5.0, 40.0, 20.0));
    assert!(doc.auto_expand && !doc.transparent_background);
}

#[test]
fn gaussian_and_image_shapes() {
    let g = Shape::Gaussian { origin: p(0.0, 0.0), width: 10.0, height: 10.0, intensity: 8.0 };
    assert!(g.blur_intensity() == Some(8.0) && g.with_blur_intensity(20.0).blur_intensity() == Some(20.0));
    assert!(g.handles().len() == 4 && g.kind_name() == "Blur");
    let img = Shape::Image { origin: p(0.0, 0.0), width: 10.0, height: 10.0, asset: "a.png".into() };
    assert_eq!(img.image_asset(), Some("a.png"));
    assert_eq!(img.moving_handle(2, p(30.0, 20.0), false).bounds(), r(0.0, 0.0, 30.0, 20.0));
}

#[test]
fn insert_copy_gets_new_id_and_offset() {
    let mut doc = CaptureDocument::new(10.0, 10.0);
    let a = doc.add(rect(1.0, 1.0, 5.0, 5.0));
    let c = doc.insert_copy(&a, 20.0, 20.0, None);
    assert!(c.id != a.id && c.z > a.z && c.shape.bounds().min_x() == 21.0);
    assert_eq!(doc.annotations().len(), 2);
}

// ---- Arquivo .capture (ZIP) e compatibilidade com pastas antigas

#[test]
fn zip_round_trip_and_standard_compliance() {
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    entries.insert("document.json".into(), b"{}".to_vec());
    entries.insert("assets/original.png".into(), (0..5000u32).map(|i| (i % 251) as u8).collect());
    entries.insert("vazio.bin".into(), Vec::new());
    let tmp = Tmp::new("z");
    fs::write(&tmp.0, zip::make(&entries).unwrap()).unwrap();
    assert_eq!(zip::read_all(&tmp.0).unwrap(), entries);
    assert_eq!(zip::read_entry("assets/original.png", &tmp.0).as_ref(), entries.get("assets/original.png"));
    assert_eq!(zip::read_entry("nao-existe", &tmp.0), None);
    // CRC de referência (valor conhecido de "123456789")
    assert_eq!(zip::crc32(b"123456789"), 0xCBF4_3926);
}

#[test]
fn zip_detects_corruption_and_non_zip() {
    let tmp = Tmp::new("c");
    fs::write(&tmp.0, "isto não é um zip").unwrap();
    assert!(zip::read_all(&tmp.0).is_err());
    // um byte alterado nos dados: o CRC apanha
    let mut one = BTreeMap::new();
    one.insert("a.bin".to_string(), vec![1u8, 2, 3, 4, 5, 6, 7, 8]);
    let mut bytes = zip::make(&one).unwrap();
    bytes[31 + 5] ^= 0xFF;
    fs::write(&tmp.0, bytes).unwrap();
    assert!(zip::read_all(&tmp.0).is_err());
}

/// Os bytes do ZIP são os que a app macOS escreve (cabeçalhos, data fixa, sem compressão).
#[test]
fn zip_bytes_match_the_mac_writer() {
    let mut one = BTreeMap::new();
    one.insert("a".to_string(), vec![0x41u8]);
    let bytes = zip::make(&one).unwrap();
    #[rustfmt::skip]
    let expected: Vec<u8> = vec![
        // cabeçalho local
        0x50, 0x4b, 0x03, 0x04, 20, 0, 0x00, 0x08, 0, 0, 0, 0, 0x21, 0x58,
        0x8b, 0x9e, 0xd9, 0xd3, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, b'a', 0x41,
        // diretório central
        0x50, 0x4b, 0x01, 0x02, 20, 0, 20, 0, 0x00, 0x08, 0, 0, 0, 0, 0x21, 0x58,
        0x8b, 0x9e, 0xd9, 0xd3, 1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, b'a',
        // fim do diretório
        0x50, 0x4b, 0x05, 0x06, 0, 0, 0, 0, 1, 0, 1, 0, 47, 0, 0, 0, 32, 0, 0, 0, 0, 0,
    ];
    assert_eq!(bytes, expected);
}

#[test]
fn new_captures_are_archives_and_survive_editing() {
    let mut doc = CaptureDocument::new(10.0, 10.0);
    let a = doc.add(rect(0.0, 0.0, 5.0, 5.0));
    let tmp = Tmp::new("n");
    package::write_path(&doc, Some(&[7, 7, 7]), &tmp.0).unwrap();

    assert!(tmp.0.is_file()); // ficheiro único
    let mut c = CaptureContainer::open(&tmp.0).unwrap();
    assert!(c.kind() == Kind::Archive && c.data(package::ORIGINAL_FILE) == Some(vec![7, 7, 7]));

    let mut d2 = package::read(&c).unwrap();
    d2.remove(a.id);
    c.write("assets/colada.png", vec![9]).unwrap();
    package::save(&d2, Some(&[0, 0, 0]), &mut c).unwrap(); // não sobrescreve o original
    let again = CaptureContainer::open(&tmp.0).unwrap();
    assert!(package::read(&again).unwrap().annotations().is_empty());
    assert_eq!(again.data(package::ORIGINAL_FILE), Some(vec![7, 7, 7]));
    assert_eq!(again.data("assets/colada.png"), Some(vec![9]));
}

#[test]
fn old_folder_captures_still_open_and_can_be_archived() {
    let mut doc = CaptureDocument::new(10.0, 10.0);
    doc.add(rect(0.0, 0.0, 5.0, 5.0));
    let folder = Tmp::new("f");
    let archive = Tmp::new("a");
    // pasta antiga (formato anterior)
    fs::create_dir_all(folder.0.join("assets")).unwrap();
    fs::write(folder.0.join("document.json"), package::encode(&doc).unwrap()).unwrap();
    fs::write(folder.0.join("assets").join("original.png"), [1, 2, 3]).unwrap();
    fs::write(folder.0.join("preview.png"), [4]).unwrap();

    assert!(CaptureContainer::is_folder_capture(&folder.0));
    assert_eq!(package::read_path(&folder.0).unwrap().annotations().len(), 1); // continua a abrir
    CaptureContainer::archive(&folder.0, &archive.0).unwrap(); // compactar (com verificação)
    let c = CaptureContainer::open(&archive.0).unwrap();
    assert!(c.kind() == Kind::Archive && !CaptureContainer::is_folder_capture(&archive.0));
    assert_eq!(c.paths(), vec!["assets/original.png", "document.json", "preview.png"]);
    assert_eq!(package::read(&c).unwrap().annotations().len(), 1);
    assert_eq!(CaptureContainer::read_entry("preview.png", &archive.0), Some(vec![4]));
    assert_eq!(CaptureContainer::read_entry("preview.png", &folder.0), Some(vec![4]));
}

// ---- Rotação, enquadramento e etapas

#[test]
fn rotated_annotation_hits_handles_and_bounds() {
    // retângulo 200×100 centrado em (300, 200), rodado 90°: ocupa 100×200 à volta do mesmo centro
    let mut a = Annotation::with_style(0, rect(200.0, 150.0, 200.0, 100.0), Style { line_width: 0.0, ..Style::default() });
    a.rotation = 90.0;
    let wb = a.world_bounds();
    assert!(near(wb.x, 250.0) && near(wb.y, 100.0) && near(wb.width, 100.0) && near(wb.height, 200.0));
    assert!(a.hits(p(300.0, 290.0), 1.0) && !a.hits(p(390.0, 200.0), 1.0));
    // a alça do canto superior esquerdo (200,150) roda para (350,100)
    let h0 = a.handle_points()[0];
    assert!(near(h0.x, 350.0) && near(h0.y, 100.0));
    assert_eq!(a.handle_at(p(350.0, 100.0), 2.0), Some(0));
    // arrastar o canto inferior direito (índice 2, no documento em (250,300)) para (250, 340): o canto oposto (350,100) não se mexe
    let moved = a.moving_handle(2, p(250.0, 340.0), false);
    let o = moved.handle_points()[0];
    assert!(near(o.x, 350.0) && near(o.y, 100.0));
    assert!(near(moved.shape.bounds().width, 240.0) && near(moved.shape.bounds().height, 100.0));
    // sem rotação, nada muda face ao comportamento antigo
    let plain = Annotation::new(0, rect(0.0, 0.0, 10.0, 10.0));
    assert_eq!(plain.moving_handle(2, p(30.0, 40.0), false).shape.bounds(), r(0.0, 0.0, 30.0, 40.0));
    assert!(normalized_degrees(450.0) == 90.0 && normalized_degrees(-180.0) == 180.0 && normalized_degrees(360.0) == 0.0);
}

#[test]
fn rotation_survives_saving_and_old_files_have_none() {
    let mut doc = CaptureDocument::new(100.0, 50.0);
    let mut a = doc.add(Shape::Ellipse { origin: p(10.0, 10.0), width: 20.0, height: 10.0 });
    a.rotation = 33.5;
    doc.update(a);
    let back = package::decode(&package::encode(&doc).unwrap()).unwrap();
    assert_eq!(back.annotations().first().map(|a| a.rotation), Some(33.5));
    let old = format!(
        r##"{{"canvasWidth":100,"canvasHeight":50,"annotations":[{{"id":"{}","z":0,"shape":{{"rect":{{"origin":{{"x":0,"y":0}},"width":5,"height":5}}}},"style":{{"colorHex":"#FF0000","lineWidth":2}}}}]}}"##,
        Uuid::new_v4().hyphenated().to_string().to_uppercase()
    );
    let legacy: CaptureDocument = serde_json::from_str(&old).unwrap();
    assert!(legacy.annotations().first().map(|a| a.rotation) == Some(0.0) && legacy.image_frame.is_none());
}

#[test]
fn image_frame_rotates_resizes_and_drives_the_area() {
    let mut doc = CaptureDocument::new(1000.0, 600.0);
    assert!(doc.image_rect() == doc.natural_image_rect() && doc.area() == doc.natural_image_rect());
    // rodar 90°: a caixa envolvente passa a 600×1000, centrada no mesmo ponto, e a área (sem área própria) segue
    doc.set_image_frame(doc.natural_image_rect(), 90.0);
    let ir = doc.image_rect();
    assert!(near(ir.x, 200.0) && near(ir.y, -200.0) && near(ir.width, 600.0) && near(ir.height, 1000.0));
    assert_eq!(doc.area(), doc.image_rect());
    // redimensionar a metade, sem rodar: o enquadramento é esse e a imagem natural não muda
    doc.set_image_frame(r(0.0, 0.0, 500.0, 300.0), 0.0);
    assert!(doc.image_placement() == r(0.0, 0.0, 500.0, 300.0) && doc.canvas_width == 1000.0);
    // voltar ao natural limpa o campo; 360° conta como 0
    doc.set_image_frame(doc.natural_image_rect(), 360.0);
    assert!(doc.image_frame.is_none());
    // com área própria e expansão automática, mover a imagem para fora alarga a área
    doc.work_area = Some(WorkArea::from_rect(r(0.0, 0.0, 1000.0, 600.0)));
    doc.set_image_frame(r(200.0, 100.0, 1000.0, 600.0), 0.0);
    let grew = doc.auto_fit_area();
    assert!(grew && doc.area().max_x() == 1200.0 && doc.area().max_y() == 700.0);
    // gravar e reler
    let back = package::decode(&package::encode(&doc).unwrap()).unwrap();
    assert_eq!(back.image_frame, doc.image_frame);
}

#[test]
fn step_resizes_proportionally_and_keeps_opposite_corner() {
    let s = step(100.0, 100.0, 3, None); // raio padrão (16)
    assert!(s.step_radius() == Some(16.0) && s.bounds() == r(84.0, 84.0, 32.0, 32.0));
    assert_eq!(s.handles().len(), 4);
    // canto inferior direito (índice 2) arrastado para (180, 140): lado = max(|dx|,|dy|) = 96 → raio 48
    let big = s.moving_handle(2, p(180.0, 140.0), false);
    assert_eq!(big.step_radius(), Some(48.0));
    assert_eq!(big.bounds(), r(84.0, 84.0, 96.0, 96.0)); // quadrado: proporção mantida
    assert_eq!(big.step_number(), Some(3));
    // arrastar o canto superior esquerdo (0) em direção ao centro encolhe, mantendo o inferior direito (116, 116)
    let small = s.moving_handle(0, p(100.0, 100.0), false);
    assert!(small.bounds().max_x() == 116.0 && small.bounds().max_y() == 116.0 && small.step_radius() == Some(8.0)); // mínimo
    // passar para o outro lado do canto fixo vira o círculo, sem deformar
    let flipped = s.moving_handle(2, p(60.0, 70.0), false);
    assert!(flipped.bounds().max_x() == 84.0 && flipped.bounds().max_y() == 84.0); // o canto fixo não se mexe
    assert_eq!(flipped.bounds().width, flipped.bounds().height);
    // limites
    assert!(s.moving_handle(2, p(5000.0, 5000.0), false).step_radius().unwrap_or(0.0) <= 400.0);
}

#[test]
fn old_steps_without_radius_still_decode_and_size_survives_saving() {
    let old = r##"{"formatVersion":1,"canvasWidth":10,"canvasHeight":10,"annotations":[{"id":"6B1F7C3E-8A2D-4E5B-9C10-0A1B2C3D4E5F","z":0,"visible":true,"shape":{"step":{"center":{"x":5,"y":5},"number":2}},"style":{"colorHex":"#FF3B30","lineWidth":4}}]}"##;
    let mut doc: CaptureDocument = serde_json::from_str(old).unwrap();
    assert!(doc.annotations()[0].shape.step_number() == Some(2) && doc.annotations()[0].shape.step_radius() == Some(16.0)); // raio padrão
    let mut a = doc.annotations()[0].clone();
    a.shape = a.shape.with_step_radius(30.0);
    doc.update(a);
    let back = json_round_trip(&doc);
    assert!(back.annotations()[0].shape.step_radius() == Some(30.0) && back.annotations()[0].shape.bounds().width == 60.0);
    assert_eq!(step(0.0, 0.0, 1, None).translated(5.0, 5.0).step_radius(), Some(16.0));
    assert_eq!(step(0.0, 0.0, 1, Some(40.0)).translated(5.0, 5.0).step_radius(), Some(40.0));
}

// ---- Grupos e transformações

#[test]
fn scaled_shape_grows_around_point() {
    let s = Shape::TextBox { origin: p(10.0, 10.0), width: 100.0, height: 50.0, string: "x".into(), font_size: 20.0 }.scaled(2.0, p(0.0, 0.0));
    assert!(s.bounds() == r(20.0, 20.0, 200.0, 100.0) && s.font_size() == Some(40.0));
    let st = step(50.0, 50.0, 1, None).scaled(0.5, p(50.0, 50.0));
    assert!(st.step_radius() == Some(Shape::DEFAULT_STEP_RADIUS / 2.0) && st.bounds().min_x() == 42.0);
}

#[test]
fn rotated_annotation_orbits_center() {
    let a = Annotation::new(0, rect(100.0, 0.0, 20.0, 20.0));
    let rotated = a.rotated(90.0, p(0.0, 0.0));
    assert_eq!(rotated.rotation, 90.0);
    let c = rotated.shape.rotation_center();
    assert!((c.x - (-10.0)).abs() < 1e-9 && (c.y - 110.0).abs() < 1e-9);
}

#[test]
fn groups_round_trip_and_members() {
    let mut d = CaptureDocument::new(10.0, 10.0);
    let a = d.add(rect(0.0, 0.0, 1.0, 1.0));
    let b = d.add(rect(2.0, 2.0, 1.0, 1.0));
    let c = d.add(rect(4.0, 4.0, 1.0, 1.0));
    let pair: HashSet<Uuid> = [a.id, b.id].into_iter().collect();
    d.group(&pair);
    assert_eq!(d.group_members(a.id).into_iter().collect::<HashSet<_>>(), pair);
    assert_eq!(d.group_members(c.id), vec![c.id]);
    let back = package::decode(&package::encode(&d).unwrap()).unwrap();
    assert_eq!(back.group_members(a.id).into_iter().collect::<HashSet<_>>(), pair);
    d.ungroup(&pair);
    assert_eq!(d.group_members(a.id), vec![a.id]);
}

// ---- Recorte a sério e achatar

#[test]
fn discard_outside_removes_what_is_left_out_for_good() {
    let mut doc = CaptureDocument::new(600.0, 400.0);
    let outside = doc.add(rect(500.0, 50.0, 60.0, 40.0));
    let inside = doc.add(rect(50.0, 50.0, 60.0, 40.0));
    let crossing = doc.add(rect(280.0, 300.0, 60.0, 40.0));
    let keep = r(0.0, 0.0, 300.0, 400.0);
    doc.discard_outside(keep);
    assert!(!doc.annotations().iter().any(|a| a.id == outside.id));
    assert!(doc.annotations().iter().any(|a| a.id == inside.id) && doc.annotations().iter().any(|a| a.id == crossing.id));
    // a imagem passa a ser só a parte de dentro, sem «Apagados»
    assert!(doc.image_crop == Some(keep) && doc.image_placement() == keep && doc.image_rect() == keep);
    assert!(!doc.annotations().iter().any(is_erase));
    // «ajustar ao conteúdo» só cresce até ao objeto que atravessa a borda, nunca até à imagem recortada
    doc.fit_area_to_content();
    let area = doc.area();
    assert!(area.min_x() == 0.0 && area.max_x() >= 340.0 && area.max_x() <= 348.0 && area.height == 400.0);
    doc.remove(crossing.id);
    doc.fit_area_to_content();
    assert_eq!(doc.area(), keep);
    // grava-se e relê-se
    let back = json_round_trip(&doc);
    assert!(back.image_crop == Some(keep) && back == doc);
}

#[test]
fn cropped_image_is_the_image_from_then_on() {
    let mut doc = CaptureDocument::new(600.0, 400.0);
    // imagem a metade do tamanho, deslocada: ocupa 100…400 × 50…250
    doc.set_image_frame(r(100.0, 50.0, 300.0, 200.0), 0.0);
    doc.discard_outside(r(100.0, 50.0, 150.0, 200.0)); // fica a metade esquerda
    assert_eq!(doc.image_crop, Some(r(0.0, 0.0, 300.0, 400.0))); // em píxeis da original
    assert_eq!(doc.image_placement(), r(100.0, 50.0, 150.0, 200.0));
    assert_eq!(doc.natural_image_rect(), r(0.0, 0.0, 300.0, 400.0));
    // a original inteira teria de ser desenhada em 100…400 para a parte que conta cair no sítio
    assert_eq!(doc.full_image_placement(), r(100.0, 50.0, 300.0, 200.0));
    // recortar outra vez parte da já recortada
    doc.discard_outside(r(100.0, 50.0, 150.0, 100.0));
    assert_eq!(doc.image_crop, Some(r(0.0, 0.0, 300.0, 200.0)));
    // «repor» (sem enquadramento) dá a recortada ao tamanho natural, não a original
    doc.set_image_frame(doc.natural_image_rect(), 0.0);
    assert!(doc.image_frame.is_none() && doc.image_rect() == r(0.0, 0.0, 300.0, 200.0));
}

#[test]
fn rotated_image_is_covered_instead_of_cropped() {
    let mut doc = CaptureDocument::new(600.0, 400.0);
    doc.set_image_frame(r(0.0, 0.0, 600.0, 400.0), 30.0);
    doc.discard_outside(r(0.0, 0.0, 300.0, 400.0));
    assert!(doc.image_crop.is_none());
    assert!(doc.annotations().iter().any(is_erase));
}

#[test]
fn flatten_leaves_one_image_over_the_hidden_base() {
    let mut doc = CaptureDocument::new(600.0, 400.0);
    doc.add(rect(50.0, 50.0, 60.0, 40.0));
    let area = r(0.0, 0.0, 600.0, 300.0);
    let image = doc.flatten("flat.png", area);
    let rest: Vec<&Annotation> = doc.annotations().iter().filter(|a| !is_erase(a)).collect();
    assert!(rest.len() == 1 && rest[0].id == image.id && rest[0].shape.bounds() == area);
    doc.fit_area_to_content();
    assert_eq!(doc.area(), area);
}

// ---- Conformidade com o document.json da app macOS

/// Um `document.json` com os campos e valores que a app macOS escreve (chaves por ordem alfabética,
/// identificadores em maiúsculas, números inteiros sem casa decimal, campos opcionais omitidos), com todos os
/// tipos de forma. Escrito à mão a partir do código Swift: falta ainda confirmar com ficheiros gravados por um Mac.
const MAC_DOCUMENT: &str = include_str!("fixtures/mac-document.json");

#[test]
fn reads_a_document_written_like_the_mac_app() {
    let doc = package::decode(MAC_DOCUMENT.as_bytes()).unwrap();
    assert_eq!(doc.annotations().len(), 20);
    assert_eq!(doc.title.as_deref(), Some("Exemplo"));
    assert_eq!(doc.area(), r(-10.0, -10.0, 820.0, 620.0));
    assert_eq!(doc.image_crop, Some(r(0.0, 0.0, 800.0, 600.0)));
    let kinds: Vec<&str> = doc.ordered().iter().map(|a| a.shape.kind_name()).collect();
    assert_eq!(
        kinds,
        vec![
            "Seta", "Linha", "Retângulo", "Elipse", "Texto", "Texto", "Etapa", "Marcador", "Pixelização", "Blur", "Imagem", "Balão",
            "Carimbo", "Reparo", "Apagado", "Pintado", "Ziguezague", "Linha curva", "Seta curva", "Reparo"
        ]
    );
    let boxed = &doc.ordered()[2];
    assert!(boxed.caption == "dentro" && boxed.rotation == 15.0 && boxed.group.is_some());
    assert!(boxed.style.fill_hex.as_deref() == Some("#FFFFFF") && boxed.style.text.bold && boxed.style.text.size == Some(18.0));
    assert_eq!(doc.ordered()[6].style.step_format, StepFormat::RomanUpper);
    assert_eq!(doc.ordered()[15].shape.mask_asset(), Some("mask-1.png"));
}

/// Gravar e reler não perde nada, e o que se grava usa os mesmos nomes de campos.
#[test]
fn writes_back_the_same_document() {
    let doc = package::decode(MAC_DOCUMENT.as_bytes()).unwrap();
    let written = package::encode(&doc).unwrap();
    assert_eq!(package::decode(&written).unwrap(), doc);
    let original: serde_json::Value = serde_json::from_str(MAC_DOCUMENT).unwrap();
    let ours: serde_json::Value = serde_json::from_slice(&written).unwrap();
    assert_eq!(ours, original);
    // identificadores em maiúsculas, como no Mac
    let text = String::from_utf8(written).unwrap();
    assert!(text.contains("6B1F7C3E-8A2D-4E5B-9C10-0A1B2C3D4E01"));
}
