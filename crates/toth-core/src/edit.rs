// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Edição do documento: cada operação é um passo que se pode desfazer. A interface descreve o que quer
//! (`EditOp`) e o núcleo aplica-o; assim as regras ficam num só sítio, igual em todos os sistemas.

use crate::geometry::{self, Point};
use crate::model::{Annotation, CaptureDocument, Shape, Style};
use serde::Deserialize;
use std::collections::HashMap;
use uuid::Uuid;

/// Passos de desfazer guardados (os mais antigos saem).
const UNDO_LIMIT: usize = 200;

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum EditOp {
    /// Um objeto novo, por cima de todos.
    Add { shape: Shape, style: Style },
    /// Uma etapa com o número seguinte da sequência.
    AddStep { center: Point, radius: Option<f64>, style: Style },
    /// Desloca os objetos.
    Move { ids: Vec<Uuid>, dx: f64, dy: f64 },
    /// Arrasta a alça `index` do objeto para `point` (coordenadas do documento).
    MoveHandle { id: Uuid, index: usize, point: Point, keep_aspect: bool },
    Remove { ids: Vec<Uuid> },
    SetVisible { id: Uuid, visible: bool },
    BringToFront { id: Uuid },
    SendToBack { id: Uuid },
    /// Muda o estilo (cor, espessura, opacidade…) dos objetos.
    SetStyle { ids: Vec<Uuid>, style: Style },
    /// Fim de uma edição de texto: o texto novo e, se a caixa acompanhou o texto, a altura do corpo.
    /// Um texto antigo (sem caixa) passa a caixa de texto.
    SetText { id: Uuid, string: String, body_height: Option<f64> },
    /// Tamanho da letra, onde ele vive (na forma, ou no formato de texto em retângulo/elipse).
    SetFontSize { ids: Vec<Uuid>, size: f64 },
    /// Rotação (graus, sentido dos ponteiros do relógio) de cada objeto à volta do seu centro.
    SetRotation { ids: Vec<Uuid>, degrees: f64 },
    /// Roda cada objeto mais `degrees` à volta do seu centro.
    RotateBy { ids: Vec<Uuid>, degrees: f64 },
    /// Cópias destes objetos (colar, duplicar): identificadores novos, por cima de tudo, com deslocamento.
    /// Cada grupo original passa a ser um grupo novo entre as cópias.
    InsertCopies { annotations: Vec<Annotation>, dx: f64, dy: f64 },
    /// Vários objetos novos num só passo; com `group`, ficam num grupo novo.
    AddMany { items: Vec<NewItem>, group: bool },
    /// Troca a forma do objeto (outro carimbo, Reparo que passa de preencher a clonar…).
    SetShape { id: Uuid, shape: Shape },
    /// Junta os objetos num grupo novo (substitui os grupos que tivessem).
    Group { ids: Vec<Uuid> },
    Ungroup { ids: Vec<Uuid> },
    /// Redimensiona o conjunto em proporção, à volta de `center` (o canto oposto ao que se arrasta).
    ScaleAround { ids: Vec<Uuid>, k: f64, center: Point },
    /// Roda o conjunto `degrees` à volta de `center`: cada objeto orbita o centro e roda outro tanto.
    RotateAround { ids: Vec<Uuid>, degrees: f64, center: Point },
    /// Alinha pelas caixas no documento (com rotação e espessura). Um só objeto alinha-se à área de trabalho;
    /// vários, à caixa do conjunto.
    Align { ids: Vec<Uuid>, edge: AlignEdge },
    /// Espaços iguais entre três ou mais objetos; o primeiro e o último ficam onde estão.
    Distribute { ids: Vec<Uuid>, horizontal: bool },
    /// Apaga uma zona (passa a cor de fundo, ou transparente) e ajusta a área ao conteúdo. Uma faixa retangular
    /// junto a uma borda (sem máscara) é um recorte a sério: o que fica de fora desaparece de vez.
    EraseArea { rect: AreaRect, mask: Option<String> },
    /// Cortar faixa: tira a faixa `start…end` (horizontal: de lado a lado; senão de cima a baixo) e junta as duas
    /// partes. `asset` é a imagem do que estava depois da faixa, que sobe para o lugar dela.
    CutOut { start: f64, end: f64, horizontal: bool, asset: String },
    /// Achata tudo numa só imagem (`asset`, o documento desenhado), do tamanho da área de trabalho.
    Flatten { asset: String },
    /// Linha ou seta: reta ↔ curva (a curva nasce dobrada para o lado; a reta perde a dobra).
    SetCurved { ids: Vec<Uuid>, on: bool },
    /// O número desta etapa (as outras não mudam).
    SetStepNumber { id: Uuid, number: i64 },
    /// O raio das etapas (8…400).
    SetStepRadius { ids: Vec<Uuid>, radius: f64 },
    /// O número que a próxima etapa recebe; `None` = continua a sequência.
    SetNextStep { number: Option<i64> },
    /// Tela: a área de trabalho escolhida à mão (deixa de se ajustar sozinha ao conteúdo).
    SetArea { rect: AreaRect },
    /// Tela: a área volta a ser a da imagem.
    ResetArea,
    /// Tela: a área passa a ser a imagem mais todos os objetos visíveis.
    FitArea,
    /// Tela: a área acompanha (ou não) o conteúdo sozinha.
    SetAutoExpand { on: bool },
    SetBackground { hex: String },
    SetTransparentBackground { on: bool },
    /// Tela: onde a imagem é desenhada e quanto está rodada (os píxeis originais nunca mudam).
    SetImageFrame { rect: AreaRect, rotation: f64 },
    /// Tela: a imagem volta ao sítio, tamanho e rotação naturais.
    ResetImage,
    /// Tela, ao confirmar: o que ficou fora da área desaparece de vez.
    ConfirmCanvas,
}

/// Um retângulo vindo da interface.
#[derive(Debug, Clone, Copy, Deserialize)]
pub struct AreaRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

impl From<crate::geometry::Rect> for AreaRect {
    fn from(r: crate::geometry::Rect) -> Self {
        AreaRect { x: r.x, y: r.y, width: r.width, height: r.height }
    }
}

/// Um objeto a criar: a forma e o estilo.
#[derive(Debug, Clone, Deserialize)]
pub struct NewItem {
    pub shape: Shape,
    pub style: Style,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum AlignEdge {
    Left,
    Center,
    Right,
    Top,
    Middle,
    Bottom,
}

/// A caixa que contém todas as caixas dadas.
fn union_of(boxes: &[crate::geometry::Rect]) -> Option<crate::geometry::Rect> {
    let mut it = boxes.iter();
    let first = *it.next()?;
    Some(it.fold(first, |acc, r| acc.union(r)))
}

/// Aplica a operação ao documento. Devolve os objetos criados (pela ordem em que ficaram).
pub fn apply(doc: &mut CaptureDocument, op: &EditOp) -> Vec<Uuid> {
    apply_inner(doc, op).unwrap_or_default()
}

fn apply_inner(doc: &mut CaptureDocument, op: &EditOp) -> Option<Vec<Uuid>> {
    let find = |doc: &CaptureDocument, id: &Uuid| -> Option<Annotation> { doc.annotations().iter().find(|a| a.id == *id).cloned() };
    match op {
        EditOp::Add { shape, style } => Some(vec![doc.add_styled(shape.clone(), style.clone()).id]),
        EditOp::AddStep { center, radius, style } => {
            let number = doc.upcoming_step_number();
            let id = doc.add_styled(Shape::Step { center: *center, number, radius: *radius }, style.clone()).id;
            doc.next_step_number = None;
            Some(vec![id])
        }
        EditOp::Move { ids, dx, dy } => {
            for id in ids {
                if let Some(mut a) = find(doc, id) {
                    a.shape = a.shape.translated(*dx, *dy);
                    doc.update(a);
                }
            }
            None
        }
        EditOp::MoveHandle { id, index, point, keep_aspect } => {
            if let Some(a) = find(doc, id) {
                doc.update(a.moving_handle(*index, *point, *keep_aspect));
            }
            None
        }
        EditOp::Remove { ids } => {
            for id in ids {
                doc.remove(*id);
            }
            None
        }
        EditOp::SetVisible { id, visible } => {
            doc.set_visible(*id, *visible);
            None
        }
        EditOp::BringToFront { id } => {
            doc.bring_to_front(*id);
            None
        }
        EditOp::SendToBack { id } => {
            doc.send_to_back(*id);
            None
        }
        EditOp::SetStyle { ids, style } => {
            for id in ids {
                if let Some(mut a) = find(doc, id) {
                    a.style = style.clone();
                    doc.update(a);
                }
            }
            None
        }
        EditOp::SetText { id, string, body_height } => {
            if let Some(mut a) = find(doc, id) {
                a.convert_legacy_text();
                a.set_editable_string(string);
                if let Some(h) = body_height {
                    a.shape = a.shape.with_body_height(*h);
                }
                doc.update(a);
            }
            None
        }
        EditOp::SetRotation { ids, degrees } => {
            for id in ids {
                if let Some(mut a) = find(doc, id) {
                    a.rotation = geometry::normalized_degrees(*degrees);
                    doc.update(a);
                }
            }
            None
        }
        EditOp::RotateBy { ids, degrees } => {
            for id in ids {
                if let Some(mut a) = find(doc, id) {
                    a.rotation = geometry::normalized_degrees(a.rotation + *degrees);
                    doc.update(a);
                }
            }
            None
        }
        EditOp::InsertCopies { annotations, dx, dy } => {
            let mut groups: HashMap<Uuid, Uuid> = HashMap::new();
            let mut created = Vec::with_capacity(annotations.len());
            for a in annotations {
                let group = a.group.map(|g| *groups.entry(g).or_insert_with(Uuid::new_v4));
                created.push(doc.insert_copy(a, *dx, *dy, group).id);
            }
            Some(created)
        }
        EditOp::AddMany { items, group } => {
            let created: Vec<Uuid> = items.iter().map(|i| doc.add_styled(i.shape.clone(), i.style.clone()).id).collect();
            if *group && created.len() > 1 {
                doc.group(&created.iter().copied().collect());
            }
            Some(created)
        }
        EditOp::SetShape { id, shape } => {
            if let Some(mut a) = find(doc, id) {
                a.shape = shape.clone();
                doc.update(a);
            }
            None
        }
        EditOp::Group { ids } => {
            if ids.len() >= 2 {
                doc.group(&ids.iter().copied().collect());
            }
            None
        }
        EditOp::Ungroup { ids } => {
            doc.ungroup(&ids.iter().copied().collect());
            None
        }
        EditOp::ScaleAround { ids, k, center } => {
            for id in ids {
                if let Some(a) = find(doc, id) {
                    doc.update(a.scaled(k.max(0.02), *center));
                }
            }
            None
        }
        EditOp::RotateAround { ids, degrees, center } => {
            for id in ids {
                if let Some(a) = find(doc, id) {
                    doc.update(a.rotated(*degrees, *center));
                }
            }
            None
        }
        EditOp::Align { ids, edge } => {
            let items: Vec<Annotation> = ids.iter().filter_map(|id| find(doc, id)).collect();
            let boxes: Vec<_> = items.iter().map(|a| a.world_bounds()).collect();
            let reference = if items.len() == 1 { Some(doc.area()) } else { union_of(&boxes) };
            if let Some(r) = reference {
                for (mut a, b) in items.into_iter().zip(boxes) {
                    let (dx, dy) = match edge {
                        AlignEdge::Left => (r.x - b.x, 0.0),
                        AlignEdge::Center => (r.x + r.width / 2.0 - (b.x + b.width / 2.0), 0.0),
                        AlignEdge::Right => (r.x + r.width - (b.x + b.width), 0.0),
                        AlignEdge::Top => (0.0, r.y - b.y),
                        AlignEdge::Middle => (0.0, r.y + r.height / 2.0 - (b.y + b.height / 2.0)),
                        AlignEdge::Bottom => (0.0, r.y + r.height - (b.y + b.height)),
                    };
                    a.shape = a.shape.translated(dx, dy);
                    doc.update(a);
                }
            }
            None
        }
        EditOp::Distribute { ids, horizontal } => {
            let mut items: Vec<(Annotation, crate::geometry::Rect)> = ids.iter().filter_map(|id| find(doc, id)).map(|a| (a.clone(), a.world_bounds())).collect();
            if items.len() >= 3 {
                // (início, comprimento) de cada caixa ao longo do eixo
                let start = |r: &crate::geometry::Rect| if *horizontal { (r.x, r.width) } else { (r.y, r.height) };
                items.sort_by(|a, b| start(&a.1).0.total_cmp(&start(&b.1).0));
                let first = start(&items[0].1).0;
                let last = start(&items[items.len() - 1].1);
                let total = last.0 + last.1 - first;
                let used: f64 = items.iter().map(|i| start(&i.1).1).sum();
                let gap = (total - used) / (items.len() - 1) as f64;
                let mut at = first;
                for (mut a, b) in items {
                    let (s, len) = start(&b);
                    let d = at - s;
                    a.shape = if *horizontal { a.shape.translated(d, 0.0) } else { a.shape.translated(0.0, d) };
                    doc.update(a);
                    at += len + gap;
                }
            }
            None
        }
        EditOp::EraseArea { rect, mask } => {
            let r = crate::geometry::Rect::new(rect.x, rect.y, rect.width, rect.height);
            if let (None, Some(keep)) = (mask, crate::area_mask::area_after_erasing(doc.area(), r)) {
                doc.discard_outside(keep);
                doc.fit_area_to_content();
                return None;
            }
            let id = doc.add(Shape::Erase { origin: Point::new(r.x, r.y), width: r.width, height: r.height, mask: mask.clone() }).id;
            // depois de apagar, a área fica sempre ajustada ao conteúdo
            doc.fit_area_to_content();
            Some(vec![id])
        }
        EditOp::CutOut { start, end, horizontal, asset } => {
            let a = doc.area();
            let (lo, hi) = if *horizontal { (a.min_y(), a.max_y()) } else { (a.min_x(), a.max_x()) };
            let (b0, b1) = (start.round().max(lo), end.round().min(hi));
            // a faixa tem de estar dentro da área, sem tocar nas bordas
            if b1 - b0 < 1.0 || b0 <= lo + 0.5 || b1 >= hi - 0.5 {
                return None;
            }
            // o que estava todo depois da faixa já vai nos píxeis levantados
            let gone: Vec<Uuid> = doc.annotations().iter().filter(|x| x.visible && (if *horizontal { x.world_bounds().min_y() } else { x.world_bounds().min_x() }) >= b1 - 0.5).map(|x| x.id).collect();
            for id in gone {
                doc.remove(id);
            }
            let (erased, dest, tail_w, tail_h) = if *horizontal {
                (
                    crate::geometry::Rect::new(a.min_x(), b0, a.width, a.max_y() - b0),
                    Point::new(a.min_x(), b0),
                    a.width,
                    a.max_y() - b1,
                )
            } else {
                (
                    crate::geometry::Rect::new(b0, a.min_y(), a.max_x() - b0, a.height),
                    Point::new(b0, a.min_y()),
                    a.max_x() - b1,
                    a.height,
                )
            };
            let mut created = vec![doc.add(Shape::Erase { origin: Point::new(erased.x, erased.y), width: erased.width, height: erased.height, mask: None }).id];
            created.push(doc.add_styled(Shape::Image { origin: dest, width: tail_w, height: tail_h, asset: asset.clone() }, Style { line_visible: false, ..Style::default() }).id);
            doc.group(&created.iter().copied().collect());
            // a área encolhe o que se cortou. Com o ajuste automático isso acontece sozinho (a faixa apagada ao fundo
            // deixa de contar como conteúdo); com uma área escolhida à mão tem de se dizer.
            if !doc.auto_expand {
                let cut = b1 - b0;
                doc.resize_area(if *horizontal {
                    crate::geometry::Rect::new(a.x, a.y, a.width, a.height - cut)
                } else {
                    crate::geometry::Rect::new(a.x, a.y, a.width - cut, a.height)
                });
            }
            Some(created)
        }
        EditOp::Flatten { asset } => {
            let area = doc.area();
            Some(vec![doc.flatten(asset, area).id])
        }
        EditOp::SetCurved { ids, on } => {
            for id in ids {
                if let Some(mut a) = find(doc, id) {
                    if a.shape.is_line_like() && a.shape.is_curved() != *on {
                        a.shape = a.shape.with_curved(*on);
                        doc.update(a);
                    }
                }
            }
            None
        }
        EditOp::SetStepNumber { id, number } => {
            if let Some(mut a) = find(doc, id) {
                if a.shape.step_number().is_some() {
                    a.shape = a.shape.with_step_number((*number).max(0));
                    doc.update(a);
                }
            }
            None
        }
        EditOp::SetStepRadius { ids, radius } => {
            for id in ids {
                if let Some(mut a) = find(doc, id) {
                    if a.shape.step_number().is_some() {
                        a.shape = a.shape.with_step_radius(radius.clamp(8.0, 400.0));
                        doc.update(a);
                    }
                }
            }
            None
        }
        EditOp::SetNextStep { number } => {
            doc.next_step_number = number.map(|n| n.max(0));
            None
        }
        EditOp::SetArea { rect } => {
            doc.set_area_manual(crate::geometry::Rect::new(rect.x, rect.y, rect.width, rect.height));
            None
        }
        EditOp::ResetArea => {
            doc.reset_area();
            None
        }
        EditOp::FitArea => {
            doc.fit_area_to_content();
            None
        }
        EditOp::SetAutoExpand { on } => {
            doc.auto_expand = *on;
            None
        }
        EditOp::SetBackground { hex } => {
            doc.background_hex = hex.clone();
            None
        }
        EditOp::SetTransparentBackground { on } => {
            doc.transparent_background = *on;
            None
        }
        EditOp::SetImageFrame { rect, rotation } => {
            doc.set_image_frame(crate::geometry::Rect::new(rect.x, rect.y, rect.width, rect.height), *rotation);
            None
        }
        EditOp::ResetImage => {
            doc.reset_image();
            None
        }
        EditOp::ConfirmCanvas => {
            let area = doc.area();
            doc.discard_outside(area);
            // Depois de um corte, o que ficou de fora já não existe: a área pode voltar a crescer sozinha com o que se
            // juntar (colar, desenhar) sem que a parte cortada reapareça. Só se a área é mesmo um corte, ajustado ao
            // que ficou: uma área com margens à volta do conteúdo (a tela aumentada à mão), ou um objeto que atravessa
            // a borda, continuam como foram escolhidos.
            if !doc.auto_expand && doc.content_bounds() == doc.area() {
                doc.auto_expand = true;
            }
            None
        }
        EditOp::SetFontSize { ids, size } => {
            for id in ids {
                if let Some(mut a) = find(doc, id) {
                    a.set_effective_font_size(size.clamp(4.0, 400.0));
                    doc.update(a);
                }
            }
            None
        }
    }
}

/// O documento em edição, com a história para desfazer e refazer.
#[derive(Debug, Clone)]
pub struct EditSession {
    doc: CaptureDocument,
    undo: Vec<CaptureDocument>,
    redo: Vec<CaptureDocument>,
}

impl EditSession {
    pub fn new(doc: CaptureDocument) -> Self {
        EditSession { doc, undo: Vec::new(), redo: Vec::new() }
    }

    pub fn document(&self) -> &CaptureDocument {
        &self.doc
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Quantos passos há para desfazer (a Tela guarda este número ao entrar, para se poder cancelar).
    pub fn undo_depth(&self) -> usize {
        self.undo.len()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Uma edição completa: ponto de desfazer, alteração e área a seguir o conteúdo (se ligado).
    /// Se a operação não mudar nada, não fica ponto de desfazer. Devolve o último objeto criado, se houver.
    pub fn perform(&mut self, op: &EditOp) -> Option<Uuid> {
        self.perform_all(op).last().copied()
    }

    /// Continua a edição anterior sem novo ponto de desfazer (por exemplo achatar o resultado de um corte: desfazer
    /// uma vez repõe tudo como estava antes do corte).
    pub fn amend(&mut self, op: &EditOp) -> Vec<Uuid> {
        let created = apply(&mut self.doc, op);
        self.doc.auto_fit_area();
        created
    }

    /// Como `perform`, mas devolve todos os objetos criados.
    pub fn perform_all(&mut self, op: &EditOp) -> Vec<Uuid> {
        let before = self.doc.clone();
        let created = apply(&mut self.doc, op);
        self.doc.auto_fit_area();
        if self.doc != before {
            self.undo.push(before);
            if self.undo.len() > UNDO_LIMIT {
                self.undo.remove(0);
            }
            self.redo.clear();
        }
        created
    }

    /// O documento como ficaria com a operação, sem a aplicar (para mostrar um gesto enquanto decorre).
    /// A área acompanha o gesto: cresce logo para conter o que se arrasta para fora dela (mas só encolhe quando o
    /// gesto acaba).
    pub fn preview(&self, op: &EditOp) -> (CaptureDocument, Vec<Uuid>) {
        let mut doc = self.doc.clone();
        let created = apply(&mut doc, op);
        doc.grow_area_to_content();
        (doc, created)
    }

    pub fn undo(&mut self) -> bool {
        match self.undo.pop() {
            Some(previous) => {
                self.redo.push(std::mem::replace(&mut self.doc, previous));
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.redo.pop() {
            Some(next) => {
                self.undo.push(std::mem::replace(&mut self.doc, next));
                true
            }
            None => false,
        }
    }
}
