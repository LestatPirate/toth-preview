// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Modelo do documento. Os nomes e a forma do JSON são os do `document.json` da app macOS.

use crate::geometry::{self, Point, Rect};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use uuid::Uuid;

/// Os identificadores escrevem-se em maiúsculas, como na app macOS (ao ler aceita-se qualquer das formas).
mod uuid_upper {
    use serde::{Deserialize, Deserializer, Serializer};
    use uuid::Uuid;

    pub fn serialize<S: Serializer>(id: &Uuid, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&id.hyphenated().to_string().to_uppercase())
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Uuid, D::Error> {
        let text = String::deserialize(d)?;
        Uuid::parse_str(&text).map_err(serde::de::Error::custom)
    }

    pub mod option {
        use super::*;
        pub fn serialize<S: Serializer>(id: &Option<Uuid>, s: S) -> Result<S::Ok, S::Error> {
            match id {
                Some(id) => super::serialize(id, s),
                None => s.serialize_none(),
            }
        }
        pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Uuid>, D::Error> {
            match Option::<String>::deserialize(d)? {
                Some(text) => Uuid::parse_str(&text).map(Some).map_err(serde::de::Error::custom),
                None => Ok(None),
            }
        }
    }
}

fn yes() -> bool {
    true
}
fn one() -> f64 {
    1.0
}
fn version_one() -> i64 {
    1
}
fn white() -> String {
    "#FFFFFF".to_string()
}

/// Formato da numeração das etapas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StepFormat {
    #[default]
    Arabic,
    RomanUpper,
    RomanLower,
    AlphaUpper,
    AlphaLower,
}

impl StepFormat {
    pub const ALL: [StepFormat; 5] =
        [StepFormat::Arabic, StepFormat::RomanUpper, StepFormat::RomanLower, StepFormat::AlphaUpper, StepFormat::AlphaLower];

    pub fn label(&self, n: i64) -> String {
        match self {
            StepFormat::Arabic => n.to_string(),
            StepFormat::RomanUpper => Self::roman(n),
            StepFormat::RomanLower => Self::roman(n).to_lowercase(),
            StepFormat::AlphaUpper => Self::alpha(n),
            StepFormat::AlphaLower => Self::alpha(n).to_lowercase(),
        }
    }

    /// Algarismos romanos (1…3999; fora disto, cai para árabe).
    fn roman(n: i64) -> String {
        if !(1..=3999).contains(&n) {
            return n.to_string();
        }
        let mut n = n;
        let mut out = String::new();
        for (v, sym) in [
            (1000, "M"), (900, "CM"), (500, "D"), (400, "CD"), (100, "C"), (90, "XC"),
            (50, "L"), (40, "XL"), (10, "X"), (9, "IX"), (5, "V"), (4, "IV"), (1, "I"),
        ] {
            while n >= v {
                out.push_str(sym);
                n -= v;
            }
        }
        out
    }

    /// A, B … Z, AA, AB …
    fn alpha(n: i64) -> String {
        if n <= 0 {
            return n.to_string();
        }
        let mut n = n;
        let mut out = String::new();
        while n > 0 {
            n -= 1;
            out.insert(0, (b'A' + (n % 26) as u8) as char);
            n /= 26;
        }
        out
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum VAlign {
    #[default]
    Top,
    Middle,
    Bottom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ListStyle {
    #[default]
    None,
    Bullet,
    Numbered,
}

/// Formatação básica de texto (aplica-se ao objeto inteiro).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TextFormat {
    /// `None` = fonte do sistema.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub font_name: Option<String>,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub align: Align,
    pub v_align: VAlign,
    pub list: ListStyle,
    /// `None` = cor padrão do texto.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color_hex: Option<String>,
    /// Tamanho do texto nas formas que não o guardam (retângulo, elipse). `None` = padrão.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    /// Cor da linha (contorno, seta, linha).
    pub color_hex: String,
    pub line_width: f64,
    /// `false` = sem contorno (retângulo, elipse, callout, caixa de texto).
    #[serde(default = "yes")]
    pub line_visible: bool,
    #[serde(default)]
    pub shadow: bool,
    /// Preenchimento opcional. `None` = sem preenchimento.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill_hex: Option<String>,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default)]
    pub text: TextFormat,
    /// Formato da numeração (só para etapas).
    #[serde(default)]
    pub step_format: StepFormat,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            color_hex: "#FF3B30".to_string(),
            line_width: 4.0,
            line_visible: true,
            shadow: false,
            fill_hex: None,
            opacity: 1.0,
            text: TextFormat::default(),
            step_format: StepFormat::Arabic,
        }
    }
}

/// Geometria em coordenadas da imagem original (independente de resolução).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Shape {
    Arrow { from: Point, to: Point },
    Line { from: Point, to: Point },
    Rect { origin: Point, width: f64, height: f64 },
    Ellipse { origin: Point, width: f64, height: f64 },
    /// Texto simples sem caixa (formato antigo; ao editar converte-se em `TextBox`).
    Text { origin: Point, string: String, font_size: f64 },
    /// Caixa de texto: o alinhamento horizontal/vertical é relativo à caixa.
    TextBox { origin: Point, width: f64, height: f64, string: String, font_size: f64 },
    /// Círculo numerado. `radius == None` = tamanho padrão; ficheiros antigos não têm raio.
    Step {
        center: Point,
        number: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        radius: Option<f64>,
    },
    Highlight { origin: Point, width: f64, height: f64 },
    /// Pixelização (`radius` = tamanho dos blocos).
    Blur { origin: Point, width: f64, height: f64, radius: f64 },
    /// Desfoque gaussiano da região (`intensity` = raio do desfoque, em pixels da imagem).
    Gaussian { origin: Point, width: f64, height: f64, intensity: f64 },
    /// Imagem colada; o ficheiro fica em `assets/<asset>` dentro do pacote.
    Image { origin: Point, width: f64, height: f64, asset: String },
    /// Caixa de texto com ponteiro (`tail`) apontando para algo na imagem.
    Callout { origin: Point, width: f64, height: f64, tail: Point, string: String, font_size: f64 },
    /// Carimbo: um símbolo (`"sf:nome"`, pintado com a cor do estilo) ou um emoji/texto curto, ajustado à caixa.
    Stamp { origin: Point, width: f64, height: f64, symbol: String },
    /// Reparo por preenchimento: a região é preenchida a partir do que a rodeia.
    /// `mask`: ficheiro em `assets/` com a cobertura; `None` = o retângulo todo.
    Patch {
        origin: Point,
        width: f64,
        height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mask: Option<String>,
    },
    /// Apagar: a região (ou a parte coberta pela `mask`) passa a ser a cor de fundo do documento (ou transparente).
    Erase {
        origin: Point,
        width: f64,
        height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mask: Option<String>,
    },
    /// Preencher: a região (ou a parte coberta pela `mask`) passa a ser a cor do estilo.
    Fill {
        origin: Point,
        width: f64,
        height: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mask: Option<String>,
    },
    /// Linha em ziguezague (a «linha de corte» do Cortar faixa).
    Zigzag { from: Point, to: Point },
    /// Linha curva (arco quadrático): `control` é a alça do meio.
    Curve { from: Point, to: Point, control: Point },
    /// Seta curva: como `Curve`, com a ponta no fim (tangente à curva).
    CurvedArrow { from: Point, to: Point, control: Point },
    /// Reparo por clonagem: a região é coberta com o que está por baixo noutro sítio
    /// (`source` = canto superior esquerdo da origem).
    Clone { origin: Point, width: f64, height: f64, source: Point },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    #[serde(with = "uuid_upper")]
    pub id: Uuid,
    pub z: i64,
    #[serde(default = "yes")]
    pub visible: bool,
    pub shape: Shape,
    pub style: Style,
    /// Texto dentro de retângulos e elipses (as outras formas guardam o texto na própria forma).
    #[serde(default)]
    pub caption: String,
    /// Rotação em graus (sentido dos ponteiros do relógio), à volta do centro da forma. A geometria da forma fica
    /// sem rodar; quem roda é o desenho, o teste de toque e as alças.
    #[serde(default)]
    pub rotation: f64,
    /// Grupo a que pertence (`None` = solto): clicar num membro seleciona o grupo inteiro.
    #[serde(default, with = "uuid_upper::option", skip_serializing_if = "Option::is_none")]
    pub group: Option<Uuid>,
}

/// Como começa o nome do ficheiro (em `assets/`) da imagem do rato que vem com uma captura.
pub const POINTER_ASSET: &str = "cursor-";

impl Annotation {
    pub fn new(z: i64, shape: Shape) -> Self {
        Self::with_style(z, shape, Style::default())
    }

    pub fn with_style(z: i64, shape: Shape, style: Style) -> Self {
        Annotation { id: Uuid::new_v4(), z, visible: true, shape, style, caption: String::new(), rotation: 0.0, group: None }
    }
}

/// Onde a imagem original é desenhada no documento: pode ser deslocada, redimensionada e rodada.
/// Os píxeis originais nunca mudam; isto é só o enquadramento.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ImageFrame {
    pub origin: Point,
    pub width: f64,
    pub height: f64,
    /// Graus, sentido dos ponteiros do relógio, à volta do centro.
    #[serde(default)]
    pub rotation: f64,
}

impl ImageFrame {
    pub fn from_rect(r: Rect, rotation: f64) -> Self {
        ImageFrame { origin: r.origin_point(), width: r.width, height: r.height, rotation }
    }
    pub fn rect(&self) -> Rect {
        Rect::new(self.origin.x, self.origin.y, self.width, self.height)
    }
}

/// Área de trabalho: a parte do mundo (imagem + espaço extra) que é exportada.
/// Pode ser maior que a imagem original (expandida) ou menor (recorte), e a imagem original nunca é alterada.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WorkArea {
    pub origin: Point,
    pub width: f64,
    pub height: f64,
}

impl WorkArea {
    pub fn from_rect(r: Rect) -> Self {
        WorkArea { origin: r.origin_point(), width: r.width, height: r.height }
    }
    pub fn rect(&self) -> Rect {
        Rect::new(self.origin.x, self.origin.y, self.width, self.height)
    }
}

/// O `document.json` tal como está no ficheiro.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DocumentWire {
    #[serde(default = "version_one")]
    format_version: i64,
    canvas_width: f64,
    canvas_height: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    work_area: Option<WorkArea>,
    /// Nome antigo da área de trabalho (só se lê).
    #[serde(default, skip_serializing)]
    crop: Option<WorkArea>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image_frame: Option<ImageFrame>,
    /// Mesmo formato da área: origem + tamanho.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    image_crop: Option<WorkArea>,
    #[serde(default = "white")]
    background_hex: String,
    #[serde(default)]
    transparent_background: bool,
    #[serde(default = "yes")]
    auto_expand: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    next_step_number: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(default)]
    annotations: Vec<Annotation>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(from = "DocumentWire", into = "DocumentWire")]
pub struct CaptureDocument {
    pub format_version: i64,
    pub canvas_width: f64,
    pub canvas_height: f64,
    /// `None` = a área é a própria imagem original.
    pub work_area: Option<WorkArea>,
    /// Enquadramento da imagem original (posição, tamanho e rotação). `None` = na origem, ao tamanho natural, sem rodar.
    pub image_frame: Option<ImageFrame>,
    /// Parte da imagem original que conta, em píxeis da original (`None` = toda). É o recorte a sério: depois de
    /// recortar, «a imagem» passa a ser só esta parte. Os píxeis do ficheiro original não mudam.
    pub image_crop: Option<Rect>,
    /// Cor de fundo onde a área vai além da imagem.
    pub background_hex: String,
    pub transparent_background: bool,
    /// A área ajusta-se sempre ao conteúdo (imagem + objetos visíveis). Mudar a área à mão desliga-a.
    pub auto_expand: bool,
    /// Número da próxima etapa, se foi reiniciado/definido pelo utilizador; `None` = continuar a sequência.
    pub next_step_number: Option<i64>,
    /// Nome dado pelo utilizador (`None` = o nome do ficheiro, a data da captura).
    pub title: Option<String>,
    annotations: Vec<Annotation>,
}

impl From<DocumentWire> for CaptureDocument {
    fn from(w: DocumentWire) -> Self {
        CaptureDocument {
            format_version: w.format_version,
            canvas_width: w.canvas_width,
            canvas_height: w.canvas_height,
            work_area: w.work_area.or(w.crop),
            image_frame: w.image_frame,
            image_crop: w.image_crop.map(|a| a.rect()),
            background_hex: w.background_hex,
            transparent_background: w.transparent_background,
            auto_expand: w.auto_expand,
            next_step_number: w.next_step_number,
            title: w.title,
            annotations: w.annotations,
        }
    }
}

impl From<CaptureDocument> for DocumentWire {
    fn from(d: CaptureDocument) -> Self {
        DocumentWire {
            format_version: d.format_version,
            canvas_width: d.canvas_width,
            canvas_height: d.canvas_height,
            work_area: d.work_area,
            crop: None,
            image_frame: d.image_frame,
            image_crop: d.image_crop.map(WorkArea::from_rect),
            background_hex: d.background_hex,
            transparent_background: d.transparent_background,
            auto_expand: d.auto_expand,
            next_step_number: d.next_step_number,
            title: d.title,
            annotations: d.annotations,
        }
    }
}

/// Formas que são efeitos ou apagados: não contam como conteúdo para a área.
fn is_effect_or_erase(shape: &Shape) -> bool {
    matches!(
        shape,
        Shape::Erase { .. }
            | Shape::Patch { .. }
            | Shape::Clone { .. }
            | Shape::Blur { .. }
            | Shape::Gaussian { .. }
            | Shape::Fill { .. }
            | Shape::Zigzag { .. }
    )
}

impl CaptureDocument {
    pub const CURRENT_FORMAT_VERSION: i64 = 1;

    pub fn new(canvas_width: f64, canvas_height: f64) -> Self {
        CaptureDocument {
            format_version: Self::CURRENT_FORMAT_VERSION,
            canvas_width,
            canvas_height,
            work_area: None,
            image_frame: None,
            image_crop: None,
            background_hex: white(),
            transparent_background: false,
            auto_expand: true,
            next_step_number: None,
            title: None,
            annotations: Vec::new(),
        }
    }

    pub fn annotations(&self) -> &[Annotation] {
        &self.annotations
    }

    /// A imagem ao natural: a parte que conta (`image_crop`, ou toda), no sítio e com o tamanho que tem na original.
    pub fn natural_image_rect(&self) -> Rect {
        self.image_crop.unwrap_or(Rect::new(0.0, 0.0, self.canvas_width, self.canvas_height))
    }

    /// Onde a imagem original **inteira** teria de ser desenhada para a parte que conta cair em `image_placement`
    /// (quem desenha recorta a `image_placement`).
    pub fn full_image_placement(&self) -> Rect {
        let p = self.image_placement();
        let s = self.natural_image_rect();
        let kx = p.width / s.width.max(1e-9);
        let ky = p.height / s.height.max(1e-9);
        Rect::new(p.x - s.x * kx, p.y - s.y * ky, self.canvas_width * kx, self.canvas_height * ky)
    }

    /// Onde a imagem é desenhada (antes de rodar), em coordenadas do documento.
    pub fn image_placement(&self) -> Rect {
        self.image_frame.map(|f| f.rect()).unwrap_or_else(|| self.natural_image_rect())
    }

    pub fn image_rotation(&self) -> f64 {
        self.image_frame.map(|f| f.rotation).unwrap_or(0.0)
    }

    /// Caixa envolvente da imagem no documento (com a rotação). Sem enquadramento, é a própria imagem na origem.
    pub fn image_rect(&self) -> Rect {
        geometry::bounding_box(&self.image_placement(), self.image_rotation())
    }

    /// Muda o enquadramento da imagem (tamanho mínimo 8 px). Voltar ao natural limpa o campo.
    pub fn set_image_frame(&mut self, r: Rect, rotation: f64) {
        let rr = Rect::new(r.x, r.y, r.width.max(8.0), r.height.max(8.0));
        let rot = geometry::normalized_degrees(rotation);
        self.image_frame =
            if rr == self.natural_image_rect() && rot == 0.0 { None } else { Some(ImageFrame::from_rect(rr, rot)) };
    }

    /// Área que será exportada.
    pub fn area(&self) -> Rect {
        self.work_area.map(|a| a.rect()).unwrap_or_else(|| self.image_rect())
    }

    /// Se `auto_expand` estiver ligado, ajusta a área ao conteúdo: cresce para conter o que saiu e encolhe quando
    /// algo voltou ou foi apagado. Devolve `true` se a área mudou.
    pub fn auto_fit_area(&mut self) -> bool {
        if !self.auto_expand {
            return false;
        }
        let before = self.area();
        self.fit_area_to_content();
        self.area() != before
    }

    /// A meio de um gesto (se `auto_expand` estiver ligado): a área cresce para conter o que está a sair dela, mas
    /// não encolhe, para a vista não saltar debaixo do rato. O ajuste completo faz-se quando o gesto acaba.
    pub fn grow_area_to_content(&mut self) {
        if !self.auto_expand {
            return;
        }
        let before = self.area();
        self.fit_area_to_content();
        let grown = before.union(&self.area());
        self.set_area_rounded_out(grown);
    }

    /// Área = imagem original + todos os objetos visíveis («ajustar ao conteúdo»). Os efeitos (Reparo, Blur…) e o
    /// «Apagado» não contam como conteúdo: nunca fazem a área crescer. Pelo contrário: uma faixa apagada que vá de
    /// lado a lado junto a uma borda tira-se à área.
    pub fn fit_area_to_content(&mut self) {
        let bounds = self.content_bounds();
        self.set_area_rounded_out(bounds);
    }

    /// Muda a área sem mexer na escolha de a ajustar (ou não) sozinha ao conteúdo.
    pub fn resize_area(&mut self, r: Rect) {
        self.set_area_rounded_out(r);
    }

    /// Recorte a sério: o que fica fora de `keep` desaparece de vez. Os objetos todos de fora são removidos e a
    /// imagem passa a ser só a parte de dentro (`image_crop`). Com a imagem rodada não se pode recortar a direito:
    /// o que sobra é tapado por faixas «Apagado» por baixo de tudo. Um objeto que atravesse a borda fica inteiro.
    pub fn discard_outside(&mut self, keep: Rect) {
        self.annotations.retain(|a| matches!(a.shape, Shape::Erase { .. }) || a.world_bounds().intersects(&keep));
        // a imagem (sem rotação) recorta-se mesmo: passa a contar só a parte que fica dentro de `keep`
        if self.image_rotation() == 0.0 {
            let p = self.image_placement();
            let x0 = p.min_x().max(keep.min_x());
            let y0 = p.min_y().max(keep.min_y());
            let x1 = p.max_x().min(keep.max_x());
            let y1 = p.max_y().min(keep.max_y());
            if x1 - x0 >= 1.0 && y1 - y0 >= 1.0 {
                let vis = Rect::new(x0, y0, x1 - x0, y1 - y0);
                if vis != p {
                    let s = self.natural_image_rect();
                    let kx = s.width / p.width;
                    let ky = s.height / p.height;
                    let crop = Rect::new(s.x + (vis.x - p.x) * kx, s.y + (vis.y - p.y) * ky, vis.width * kx, vis.height * ky);
                    self.image_crop = Some(crop);
                    self.image_frame = if vis == crop { None } else { Some(ImageFrame::from_rect(vis, 0.0)) };
                }
                return;
            }
        }
        // imagem rodada (ou toda de fora): não dá para a recortar a direito; tapa-se o que sobra com faixas «Apagado»
        let img = self.image_rect();
        let mut ext = img.union(&keep);
        for a in &self.annotations {
            ext = ext.union(&a.world_bounds());
        }
        ext = ext.inset_by(-2.0, -2.0);
        let mut bands: Vec<Rect> = Vec::new();
        if img.min_y() < keep.min_y() - 0.5 {
            bands.push(Rect::new(ext.min_x(), ext.min_y(), ext.width, keep.min_y() - ext.min_y()));
        }
        if img.max_y() > keep.max_y() + 0.5 {
            bands.push(Rect::new(ext.min_x(), keep.max_y(), ext.width, ext.max_y() - keep.max_y()));
        }
        if img.min_x() < keep.min_x() - 0.5 {
            bands.push(Rect::new(ext.min_x(), ext.min_y(), keep.min_x() - ext.min_x(), ext.height));
        }
        if img.max_x() > keep.max_x() + 0.5 {
            bands.push(Rect::new(keep.max_x(), ext.min_y(), ext.max_x() - keep.max_x(), ext.height));
        }
        if bands.is_empty() {
            return;
        }
        // apagados antigos (retângulos simples) que cabem numa faixa nova já não fazem falta
        self.annotations.retain(|a| {
            if !matches!(a.shape, Shape::Erase { mask: None, .. }) {
                return true;
            }
            let b = a.world_bounds();
            !bands
                .iter()
                .any(|band| band.min_x() <= b.min_x() && band.min_y() <= b.min_y() && band.max_x() >= b.max_x() && band.max_y() >= b.max_y())
        });
        let mut z = self.annotations.iter().map(|a| a.z).min().unwrap_or(0) - 1;
        for b in bands {
            self.annotations.push(Annotation::new(z, Shape::Erase { origin: b.origin_point(), width: b.width, height: b.height, mask: None }));
            z -= 1;
        }
    }

    /// Achata tudo numa só imagem: tira todos os objetos e põe `asset` (a imagem final já desenhada) a ocupar
    /// `area`. A imagem de base fica tapada por baixo, para não aparecer através de zonas transparentes nem voltar
    /// com a área. Devolve a imagem nova.
    pub fn flatten(&mut self, asset: &str, area: Rect) -> Annotation {
        self.annotations.clear();
        self.annotations.push(Annotation::new(0, Shape::Erase { origin: area.origin_point(), width: area.width, height: area.height, mask: None }));
        let image = Annotation::with_style(
            1,
            Shape::Image { origin: area.origin_point(), width: area.width, height: area.height, asset: asset.to_string() },
            Style { line_visible: false, ..Style::default() },
        );
        self.annotations.push(image.clone());
        self.discard_outside(area);
        image
    }

    /// Caixa do conteúdo: imagem + objetos visíveis, menos as faixas apagadas junto às bordas.
    pub fn content_bounds(&self) -> Rect {
        let mut union = self.image_rect();
        let mut erased: Vec<(i64, Rect)> = Vec::new();
        // só conta como conteúdo o que está por cima do apagado: o que ele tapa já não se vê (por exemplo a imagem que
        // ficou de um corte anterior, por baixo da faixa apagada do corte seguinte)
        let mut objects: Vec<(i64, Rect)> = Vec::new();
        for a in self.annotations.iter().filter(|a| a.visible) {
            if matches!(a.shape, Shape::Erase { .. }) {
                erased.push((a.z, a.world_bounds()));
            } else if !is_effect_or_erase(&a.shape) {
                let b = a.world_bounds();
                union = union.union(&b);
                objects.push((a.z, b));
            }
        }
        let mut r = union;
        let mut changed = true;
        while changed && !erased.is_empty() {
            changed = false;
            for (depth, e) in &erased {
                let e = e.inset_by(-0.5, -0.5); // tolerância de meio píxel nas bordas
                let spans_x = e.min_x() <= r.min_x() && e.max_x() >= r.max_x();
                let spans_y = e.min_y() <= r.min_y() && e.max_y() >= r.max_y();
                // a faixa encolhe até ao objeto que mais entra nela (os objetos por cima do apagado são conteúdo)
                if spans_x && e.min_y() <= r.min_y() && e.max_y() > r.min_y() && e.max_y() < r.max_y() - 1.0 {
                    let band = Rect::new(r.min_x(), r.min_y(), r.width, e.max_y() - r.min_y());
                    let limit = objects.iter().filter(|(z, o)| z > depth && o.intersects(&band)).map(|(_, o)| o.min_y()).fold(e.max_y(), f64::min);
                    let top = e.max_y().min(limit);
                    if top > r.min_y() + 0.5 {
                        r = Rect::new(r.min_x(), top, r.width, r.max_y() - top);
                        changed = true;
                    }
                }
                if spans_x && e.max_y() >= r.max_y() && e.min_y() < r.max_y() && e.min_y() > r.min_y() + 1.0 {
                    let band = Rect::new(r.min_x(), e.min_y(), r.width, r.max_y() - e.min_y());
                    let limit = objects.iter().filter(|(z, o)| z > depth && o.intersects(&band)).map(|(_, o)| o.max_y()).fold(e.min_y(), f64::max);
                    let bottom = e.min_y().max(limit);
                    if bottom < r.max_y() - 0.5 {
                        r = Rect::new(r.min_x(), r.min_y(), r.width, bottom - r.min_y());
                        changed = true;
                    }
                }
                if spans_y && e.min_x() <= r.min_x() && e.max_x() > r.min_x() && e.max_x() < r.max_x() - 1.0 {
                    let band = Rect::new(r.min_x(), r.min_y(), e.max_x() - r.min_x(), r.height);
                    let limit = objects.iter().filter(|(z, o)| z > depth && o.intersects(&band)).map(|(_, o)| o.min_x()).fold(e.max_x(), f64::min);
                    let left = e.max_x().min(limit);
                    if left > r.min_x() + 0.5 {
                        r = Rect::new(left, r.min_y(), r.max_x() - left, r.height);
                        changed = true;
                    }
                }
                if spans_y && e.max_x() >= r.max_x() && e.min_x() < r.max_x() && e.min_x() > r.min_x() + 1.0 {
                    let band = Rect::new(e.min_x(), r.min_y(), r.max_x() - e.min_x(), r.height);
                    let limit = objects.iter().filter(|(z, o)| z > depth && o.intersects(&band)).map(|(_, o)| o.max_x()).fold(e.min_x(), f64::max);
                    let right = e.min_x().max(limit);
                    if right < r.max_x() - 0.5 {
                        r = Rect::new(r.min_x(), r.min_y(), right - r.min_x(), r.height);
                        changed = true;
                    }
                }
            }
        }
        r
    }

    /// Todo o texto escrito nas anotações (para a pesquisa da biblioteca).
    pub fn annotation_text(&self) -> String {
        self.annotations
            .iter()
            .filter_map(|a| {
                let s = a.editable_string().or_else(|| if a.caption.is_empty() { None } else { Some(a.caption.as_str()) })?;
                if s.trim().is_empty() { None } else { Some(s) }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Arredonda para fora (pixels inteiros) e grava, se diferente da área atual.
    fn set_area_rounded_out(&mut self, r: Rect) -> bool {
        let x0 = r.min_x().floor();
        let y0 = r.min_y().floor();
        let x1 = r.max_x().ceil();
        let y1 = r.max_y().ceil();
        let grown = Rect::new(x0, y0, x1 - x0, y1 - y0);
        if grown == self.area() {
            return false;
        }
        self.work_area = if grown == self.image_rect() { None } else { Some(WorkArea::from_rect(grown)) };
        true
    }

    /// A área de trabalho escolhida à mão (ferramenta Tela): medidas inteiras, 8 px no mínimo. Deixa de se ajustar
    /// sozinha ao conteúdo. Se coincidir com a imagem, volta a ser «a da imagem».
    pub fn set_area_manual(&mut self, r: Rect) {
        let rr = Rect::new(r.x.round(), r.y.round(), r.width.round().max(8.0), r.height.round().max(8.0));
        self.auto_expand = false;
        self.work_area = if rr == self.image_rect() { None } else { Some(WorkArea::from_rect(rr)) };
    }

    /// A área volta a ser a da imagem (e deixa de se ajustar sozinha).
    pub fn reset_area(&mut self) {
        self.auto_expand = false;
        self.work_area = None;
    }

    /// A área foi escolhida à mão (não é simplesmente a da imagem)?
    pub fn has_work_area(&self) -> bool {
        self.work_area.is_some()
    }

    /// A imagem está fora do seu enquadramento natural (deslocada, redimensionada ou rodada)?
    pub fn has_image_frame(&self) -> bool {
        self.image_frame.is_some()
    }

    /// A imagem volta ao sítio, tamanho e rotação naturais (um recorte já feito mantém-se).
    pub fn reset_image(&mut self) {
        self.image_frame = None;
    }

    /// Número que a próxima etapa vai receber.
    pub fn upcoming_step_number(&self) -> i64 {
        if let Some(n) = self.next_step_number {
            return n;
        }
        self.ordered().iter().rev().find_map(|a| a.shape.step_number()).unwrap_or(0) + 1
    }

    /// Anotações por ordem de desenho.
    pub fn ordered(&self) -> Vec<Annotation> {
        let mut out = self.annotations.clone();
        out.sort_by_key(|a| a.z);
        out
    }

    /// Anotação mais acima que toca no ponto.
    pub fn topmost(&self, p: Point, tolerance: f64) -> Option<Annotation> {
        self.ordered().into_iter().rev().find(|a| a.visible && a.hits(p, tolerance))
    }

    fn top_z(&self) -> Option<i64> {
        self.annotations.iter().map(|a| a.z).max()
    }

    pub fn add(&mut self, shape: Shape) -> Annotation {
        self.add_styled(shape, Style::default())
    }

    pub fn add_styled(&mut self, shape: Shape, style: Style) -> Annotation {
        let a = Annotation::with_style(self.top_z().unwrap_or(-1) + 1, shape, style);
        self.annotations.push(a.clone());
        a
    }

    pub fn remove(&mut self, id: Uuid) -> Option<Annotation> {
        let i = self.annotations.iter().position(|a| a.id == id)?;
        Some(self.annotations.remove(i))
    }

    pub fn update(&mut self, annotation: Annotation) {
        if let Some(slot) = self.annotations.iter_mut().find(|a| a.id == annotation.id) {
            *slot = annotation;
        }
    }

    pub fn bring_to_front(&mut self, id: Uuid) {
        let z = self.top_z().unwrap_or(0) + 1;
        if let Some(a) = self.annotations.iter_mut().find(|a| a.id == id) {
            a.z = z;
        }
    }

    pub fn send_to_back(&mut self, id: Uuid) {
        let z = self.annotations.iter().map(|a| a.z).min().unwrap_or(0) - 1;
        if let Some(a) = self.annotations.iter_mut().find(|a| a.id == id) {
            a.z = z;
        }
    }

    pub fn set_visible(&mut self, id: Uuid, visible: bool) {
        if let Some(a) = self.annotations.iter_mut().find(|a| a.id == id) {
            a.visible = visible;
        }
    }

    /// Reinsere uma anotação removida (usado por desfazer).
    pub fn insert(&mut self, annotation: Annotation) {
        if !self.annotations.iter().any(|a| a.id == annotation.id) {
            self.annotations.push(annotation);
        }
    }

    /// Insere uma cópia (ex.: colar): novo id, no topo, com deslocamento. `group`: o grupo da cópia (`None` = solta).
    pub fn insert_copy(&mut self, of: &Annotation, dx: f64, dy: f64, group: Option<Uuid>) -> Annotation {
        let mut n = of.clone();
        n.id = Uuid::new_v4();
        n.z = self.top_z().unwrap_or(-1) + 1;
        n.shape = of.shape.translated(dx, dy);
        n.group = group;
        self.annotations.push(n.clone());
        n
    }

    /// Os membros do grupo de `id` (o próprio incluído); só ele, se estiver solto.
    pub fn group_members(&self, id: Uuid) -> Vec<Uuid> {
        match self.annotations.iter().find(|a| a.id == id).and_then(|a| a.group) {
            Some(g) => self.ordered().iter().filter(|a| a.group == Some(g)).map(|a| a.id).collect(),
            None => vec![id],
        }
    }

    /// Junta `ids` num grupo novo (desfazendo grupos anteriores desses elementos).
    pub fn group(&mut self, ids: &HashSet<Uuid>) {
        let g = Uuid::new_v4();
        for a in self.annotations.iter_mut().filter(|a| ids.contains(&a.id)) {
            a.group = Some(g);
        }
    }

    pub fn ungroup(&mut self, ids: &HashSet<Uuid>) {
        for a in self.annotations.iter_mut().filter(|a| ids.contains(&a.id)) {
            a.group = None;
        }
    }
}
