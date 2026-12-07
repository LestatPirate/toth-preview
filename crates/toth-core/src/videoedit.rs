// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Uma sessão de edição de vídeo: a linha de tempo, as linhas ligadas (olho) e protegidas (cadeado), o volume e o
//! fade de cada linha de áudio, as médias acrescentadas (música, narração, trechos invertidos), desfazer e refazer,
//! o trecho copiado, e o ficheiro `edicao.json` que guarda a edição dentro do pacote do vídeo (o mesmo formato que o
//! Toth do Mac escreve, para os dois abrirem as edições um do outro).

use crate::Uuid;
use crate::geometry::{Point, Rect, bounding_box, normalized_degrees};
use crate::timeline::{Clip, EditPiece, EditTimeline, EditTrack, TimeSpan};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// As velocidades que a interface oferece.
pub const RATES: [f64; 8] = [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 4.0];
/// Volume máximo de uma linha (200 %).
pub const MAX_VOLUME: f64 = 2.0;
/// Fade máximo, em segundos.
pub const MAX_FADE: f64 = 10.0;
/// A duração de um quadro (30 por segundo): o mínimo que uma anotação dura.
pub const FRAME: f64 = 1.0 / 30.0;
/// Quanto dura uma anotação nova, em segundos.
pub const OVERLAY_LENGTH: f64 = 3.0;
/// Lado mínimo da tela do vídeo, em píxeis.
pub const MIN_OUTPUT: f64 = 16.0;

/// Uma anotação sobre o vídeo, com início e fim (em tempo da linha de tempo). O desenho em si é uma anotação normal do
/// editor de imagem (seta, texto, carimbo, pixelização…), guardada no pacote `anotacoes.capture` da edição, com o
/// mesmo `id`. `end_offset`: se existir, a anotação desloca-se em linha reta até esse deslocamento no fim.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoOverlay {
    pub id: Uuid,
    pub start: f64,
    pub end: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_offset: Option<Point>,
}

impl VideoOverlay {
    pub fn contains(&self, t: f64) -> bool {
        t >= self.start - 1e-6 && t < self.end
    }
    /// Quanto a anotação já se deslocou no instante `t` (zero se não segue nada).
    pub fn offset_at(&self, t: f64) -> (f64, f64) {
        let length = self.end - self.start;
        match self.end_offset {
            Some(o) if length > 1e-6 => {
                let k = ((t - self.start) / length).clamp(0.0, 1.0);
                (o.x * k, o.y * k)
            }
            _ => (0.0, 0.0),
        }
    }
}

/// O tamanho da tela (em píxeis pares) de um vídeo de `width` × `height` rodado `rotation` graus: a caixa que o
/// envolve.
pub fn canvas_size(width: f64, height: f64, rotation: f64) -> (u32, u32) {
    let b = bounding_box(&Rect::new(0.0, 0.0, width, height), rotation);
    let even = |v: f64| (((v - 1e-6).ceil() as u32).max(2) + 1) / 2 * 2;
    (even(b.width), even(b.height))
}

/// Uma operação de edição, como a interface a envia.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "op", rename_all = "camelCase")]
pub enum VideoOp {
    /// Cortar: com `ripple` junta o que vem depois; sem, deixa um espaço.
    Remove { start: f64, end: f64, tracks: Vec<EditTrack>, ripple: bool },
    /// Quebra: divide o clipe em dois blocos sem cortar nada.
    Split { at: f64, tracks: Vec<EditTrack> },
    /// Mover um trecho: com `ripple` entra entre os blocos; sem, pousa por cima.
    Move { start: f64, end: f64, tracks: Vec<EditTrack>, to: f64, ripple: bool },
    /// Copiar um trecho (não altera a edição).
    Copy { start: f64, end: f64, tracks: Vec<EditTrack> },
    /// Colar o trecho copiado: com `ripple` inserindo; sem, por cima.
    Paste { at: f64, ripple: bool },
    /// Velocidade de um trecho: os clipes partem-se nas pontas e só ele muda (o resto desloca-se).
    SetRate { start: f64, end: f64, tracks: Vec<EditTrack>, rate: f64 },
    /// O olho: a linha entra (ou não) na reprodução e no ficheiro guardado.
    SetEnabled { track: EditTrack, on: bool },
    /// O cadeado: a linha fica protegida de alterações.
    SetLocked { track: EditTrack, on: bool },
    /// Volume de uma linha de áudio (1 = 100 %; até 2).
    SetVolume { track: EditTrack, value: f64 },
    /// Fade de entrada e de saída de cada clipe da linha, em segundos (0 = sem fade).
    SetFade { track: EditTrack, seconds: f64 },
    /// Tira uma linha acrescentada na edição (música ou narração).
    RemoveLane { track: EditTrack },
    /// A tela do vídeo: o tamanho com que ele sai (sem `width`/`height`, o natural) e a rotação, em graus.
    SetOutput { width: Option<f64>, height: Option<f64>, rotation: f64 },
    /// Os tempos de uma anotação (início ≥ 0, fim ≤ duração, pelo menos um quadro).
    SetOverlayRange { id: Uuid, start: Option<f64>, end: Option<f64> },
    /// «Seguir»: a anotação desloca-se em linha reta até `dx`,`dy` no fim; sem eles, deixa de seguir.
    SetOverlayFollow { id: Uuid, dx: Option<f64>, dy: Option<f64> },
    Undo,
    Redo,
}

#[derive(Clone, Debug, PartialEq)]
struct State {
    timeline: EditTimeline,
    enabled: Vec<EditTrack>,
    locked: Vec<EditTrack>,
    volumes: BTreeMap<EditTrack, f64>,
    fades: BTreeMap<EditTrack, f64>,
    /// O tamanho com que o vídeo sai (`None`: o natural) e a rotação.
    output: Option<(f64, f64)>,
    rotation: f64,
    overlays: Vec<VideoOverlay>,
}

/// O conteúdo de `edicao.json`. Os campos que este editor ainda não usa (tela, anotações) são guardados tal como
/// vieram, para uma edição feita no Mac não os perder.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct EditFile {
    timeline: EditTimeline,
    #[serde(default)]
    media: BTreeMap<String, String>,
    #[serde(default = "one")]
    next_media: i64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    enabled: Option<Vec<EditTrack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    locked: Option<Vec<EditTrack>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    volumes: Option<BTreeMap<EditTrack, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    fades: Option<BTreeMap<EditTrack, f64>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_width: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_height: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    output_rotation: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    overlays: Option<Vec<VideoOverlay>>,
    #[serde(flatten)]
    other: BTreeMap<String, serde_json::Value>,
}

fn one() -> i64 {
    1
}

/// Quanto se ouve de um clipe no instante `t`: o volume da linha, a subir no início do clipe e a descer no fim
/// durante `fade` segundos.
pub fn clip_gain(volume: f64, fade: f64, clip: &Clip, t: f64) -> f64 {
    if fade <= 0.0 {
        return volume;
    }
    let edge = ((t - clip.at) / fade).min((clip.end() - t) / fade).clamp(0.0, 1.0);
    volume * edge
}

pub struct VideoEdit {
    state: State,
    undo: Vec<State>,
    redo: Vec<State>,
    clipboard: Option<EditPiece>,
    /// Os ficheiros das médias acrescentadas (número → nome do ficheiro dentro do pacote). A 0 é o vídeo original.
    media: BTreeMap<String, String>,
    next_media: i64,
    /// O que veio no ficheiro e este editor não mexe.
    other: BTreeMap<String, serde_json::Value>,
}

impl VideoEdit {
    /// Uma edição nova: o vídeo inteiro em cada linha, todas ligadas.
    pub fn new(source_duration: f64, tracks: &[EditTrack]) -> Self {
        let state = State { timeline: EditTimeline::new(source_duration, tracks), enabled: tracks.to_vec(), locked: Vec::new(), volumes: BTreeMap::new(), fades: BTreeMap::new(), output: None, rotation: 0.0, overlays: Vec::new() };
        VideoEdit { state, undo: Vec::new(), redo: Vec::new(), clipboard: None, media: BTreeMap::new(), next_media: 1, other: BTreeMap::new() }
    }

    /// Retoma a edição guardada em `json`, se for deste vídeo (mesma duração e as mesmas linhas no princípio);
    /// senão começa uma nova.
    pub fn open(source_duration: f64, tracks: &[EditTrack], json: Option<&[u8]>) -> Self {
        let mut edit = Self::new(source_duration, tracks);
        let Some(file) = json.and_then(|j| serde_json::from_slice::<EditFile>(j).ok()) else { return edit };
        let saved = file.timeline.tracks();
        if (file.timeline.source_duration() - source_duration).abs() >= 0.5 || !saved.starts_with(tracks) {
            return edit;
        }
        edit.state.enabled = file.enabled.unwrap_or_else(|| saved.clone()).into_iter().filter(|t| saved.contains(t)).collect();
        edit.state.locked = file.locked.unwrap_or_default().into_iter().filter(|t| saved.contains(t)).collect();
        edit.state.volumes = file.volumes.unwrap_or_default();
        edit.state.fades = file.fades.unwrap_or_default();
        if let (Some(w), Some(h)) = (file.output_width, file.output_height) {
            if w >= MIN_OUTPUT && h >= MIN_OUTPUT {
                edit.state.output = Some((w, h));
            }
        }
        edit.state.rotation = normalized_degrees(file.output_rotation.unwrap_or(0.0));
        edit.state.overlays = file.overlays.unwrap_or_default();
        edit.state.timeline = file.timeline;
        (edit.media, edit.next_media, edit.other) = (file.media, file.next_media, file.other);
        edit
    }

    /// O `edicao.json` a guardar; `None` se não há nada editado (o ficheiro deve então ser apagado).
    pub fn to_json(&self) -> Option<Vec<u8>> {
        let s = &self.state;
        let untouched = !s.timeline.is_edited() && s.enabled.len() == s.timeline.tracks().len() && s.locked.is_empty() && s.volumes.is_empty() && s.fades.is_empty() && s.output.is_none() && s.rotation == 0.0 && s.overlays.is_empty() && self.other.is_empty();
        if untouched {
            return None;
        }
        let file = EditFile {
            timeline: s.timeline.clone(),
            media: self.media.clone(),
            next_media: self.next_media,
            enabled: Some(s.enabled.clone()),
            locked: (!s.locked.is_empty()).then(|| s.locked.clone()),
            volumes: (!s.volumes.is_empty()).then(|| s.volumes.clone()),
            fades: (!s.fades.is_empty()).then(|| s.fades.clone()),
            output_width: s.output.map(|o| o.0),
            output_height: s.output.map(|o| o.1),
            output_rotation: (s.rotation != 0.0).then_some(s.rotation),
            overlays: (!s.overlays.is_empty()).then(|| s.overlays.clone()),
            other: self.other.clone(),
        };
        serde_json::to_vec(&file).ok()
    }

    pub fn timeline(&self) -> &EditTimeline {
        &self.state.timeline
    }
    pub fn enabled(&self) -> &[EditTrack] {
        &self.state.enabled
    }
    pub fn locked(&self) -> &[EditTrack] {
        &self.state.locked
    }
    /// O volume de uma linha (1 = 100 %).
    pub fn volume(&self, track: EditTrack) -> f64 {
        self.state.volumes.get(&track).copied().unwrap_or(1.0)
    }
    /// O fade dos clipes de uma linha, em segundos.
    pub fn fade(&self, track: EditTrack) -> f64 {
        self.state.fades.get(&track).copied().unwrap_or(0.0)
    }
    /// O tamanho com que o vídeo sai (`None`: o natural) e a rotação, em graus.
    pub fn output(&self) -> (Option<(f64, f64)>, f64) {
        (self.state.output, self.state.rotation)
    }
    pub fn overlays(&self) -> &[VideoOverlay] {
        &self.state.overlays
    }

    /// Acerta as anotações com o que está no pacote das anotações: as que foram apagadas lá perdem os tempos, e as
    /// novas ganham início em `playhead` e 3 s de duração (ou até ao fim do vídeo). Devolve `true` se mudou algo.
    pub fn sync_overlays(&mut self, ids: &[Uuid], playhead: f64) -> bool {
        let before = self.state.clone();
        self.state.overlays.retain(|o| ids.contains(&o.id));
        let duration = self.state.timeline.duration();
        for id in ids {
            if !self.state.overlays.iter().any(|o| o.id == *id) {
                let start = playhead.clamp(0.0, (duration - FRAME).max(0.0));
                self.state.overlays.push(VideoOverlay { id: *id, start, end: (start + OVERLAY_LENGTH).min(duration.max(start + 0.1)), end_offset: None });
            }
        }
        self.commit(before)
    }

    /// O ficheiro (dentro do pacote) de uma média acrescentada.
    pub fn media_file(&self, media: i64) -> Option<&str> {
        self.media.get(&media.to_string()).map(String::as_str)
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    /// Comprimento do trecho copiado, se houver.
    pub fn clipboard_length(&self) -> Option<f64> {
        self.clipboard.as_ref().map(|p| p.length)
    }

    /// As linhas pedidas que se podem alterar (as protegidas ficam de fora).
    fn editable(&self, tracks: &[EditTrack]) -> Vec<EditTrack> {
        tracks.iter().copied().filter(|t| !self.state.locked.contains(t)).collect()
    }

    /// Regista o estado de antes de uma alteração (para desfazer). Devolve `false` se afinal nada mudou.
    fn commit(&mut self, before: State) -> bool {
        if self.state == before {
            return false;
        }
        self.undo.push(before);
        self.redo.clear();
        true
    }

    fn enable_in_order(&mut self, track: EditTrack) {
        if !self.state.enabled.contains(&track) {
            self.state.enabled.push(track);
        }
        let order = self.state.timeline.tracks();
        self.state.enabled.sort_by_key(|t| order.iter().position(|o| o == t));
    }

    /// Põe um ficheiro novo (música importada, narração) na linha `track`, a começar em `at`: fica registado como
    /// uma média do pacote e entra como um clipe. Devolve o número da média.
    pub fn add_clip(&mut self, track: EditTrack, file: &str, length: f64, at: f64) -> i64 {
        let before = self.state.clone();
        let id = self.next_media;
        self.next_media += 1;
        self.media.insert(id.to_string(), file.to_string());
        self.state.timeline.add_lane(track, vec![Clip::new(id, TimeSpan::new(0.0, length.max(0.0)), at.max(0.0))]);
        self.enable_in_order(track);
        self.commit(before);
        id
    }

    /// O número que a próxima média acrescentada vai ter (para dar nome ao ficheiro antes de o criar).
    pub fn next_media(&self) -> i64 {
        self.next_media
    }

    /// Inverte o trecho `start…end` das linhas `tracks`: cada clipe lá dentro é trocado por um ficheiro novo com
    /// esse bocado ao contrário (criado por `make`, que recebe a linha, o clipe e o número da média nova, e devolve o
    /// nome do ficheiro), e os clipes trocam de posição dentro do trecho. Devolve `false` se não havia nada.
    pub fn reverse(&mut self, start: f64, end: f64, tracks: &[EditTrack], make: &mut dyn FnMut(EditTrack, &Clip, i64) -> Result<String, String>) -> Result<bool, String> {
        let tracks = self.editable(tracks);
        let range = TimeSpan::new(start, end);
        let piece = self.state.timeline.extract(range, &tracks);
        if piece.is_empty() {
            return Ok(false);
        }
        let before = self.state.clone();
        let mut reversed = Vec::new();
        for (track, clips) in &piece.lanes {
            let mut out = Vec::new();
            for clip in clips {
                let id = self.next_media;
                let file = make(*track, clip, id)?;
                self.next_media += 1;
                self.media.insert(id.to_string(), file);
                out.push(Clip::with_rate(id, TimeSpan::new(0.0, clip.src.length()), EditTimeline::mirrored_at(clip, piece.length), clip.rate));
            }
            reversed.push((*track, out));
        }
        self.state.timeline.replace(range, &tracks, &reversed);
        Ok(self.commit(before))
    }

    /// Aplica uma operação. Devolve `true` se a edição mudou (e há então algo novo para guardar).
    pub fn apply(&mut self, op: VideoOp) -> bool {
        let before = self.state.clone();
        match op {
            VideoOp::Undo => {
                let Some(previous) = self.undo.pop() else { return false };
                self.redo.push(std::mem::replace(&mut self.state, previous));
                return true;
            }
            VideoOp::Redo => {
                let Some(next) = self.redo.pop() else { return false };
                self.undo.push(std::mem::replace(&mut self.state, next));
                return true;
            }
            VideoOp::Copy { start, end, tracks } => {
                let piece = self.state.timeline.extract(TimeSpan::new(start, end), &tracks);
                if !piece.is_empty() {
                    self.clipboard = Some(piece);
                }
                return false;
            }
            VideoOp::Remove { start, end, tracks, ripple } => {
                let tracks = self.editable(&tracks);
                self.state.timeline.remove(TimeSpan::new(start, end), &tracks, ripple);
            }
            VideoOp::Split { at, tracks } => {
                let tracks = self.editable(&tracks);
                self.state.timeline.split(at, &tracks);
            }
            VideoOp::Move { start, end, tracks, to, ripple } => {
                let tracks = self.editable(&tracks);
                self.state.timeline.move_range(TimeSpan::new(start, end), &tracks, to, ripple);
            }
            VideoOp::Paste { at, ripple } => {
                if let Some(piece) = &self.clipboard {
                    // só nas linhas que se podem alterar
                    let lanes = piece.lanes.iter().filter(|(t, _)| !self.state.locked.contains(t)).cloned().collect();
                    self.state.timeline.insert(&EditPiece { length: piece.length, lanes }, at, ripple);
                }
            }
            VideoOp::SetRate { start, end, tracks, rate } => {
                let tracks = self.editable(&tracks);
                let rate = rate.clamp(RATES[0], RATES[RATES.len() - 1]);
                // os clipes partem-se nas pontas do trecho, para só ele mudar
                self.state.timeline.split(start.min(end), &tracks);
                self.state.timeline.split(start.max(end), &tracks);
                if !self.state.timeline.set_rate(rate, TimeSpan::new(start, end), &tracks) {
                    // (nada mudou de velocidade: as quebras também não ficam)
                    self.state = before.clone();
                }
            }
            VideoOp::SetEnabled { track, on } => {
                self.state.enabled.retain(|t| *t != track);
                if on && self.state.timeline.tracks().contains(&track) {
                    self.enable_in_order(track);
                }
            }
            VideoOp::SetLocked { track, on } => {
                self.state.locked.retain(|t| *t != track);
                if on {
                    self.state.locked.push(track);
                }
            }
            VideoOp::SetVolume { track, value } => {
                let value = value.clamp(0.0, MAX_VOLUME);
                if (value - 1.0).abs() < 1e-6 {
                    self.state.volumes.remove(&track);
                } else if track != EditTrack::Video {
                    self.state.volumes.insert(track, value);
                }
            }
            VideoOp::SetFade { track, seconds } => {
                let seconds = seconds.clamp(0.0, MAX_FADE);
                if seconds < 1e-6 {
                    self.state.fades.remove(&track);
                } else if track != EditTrack::Video {
                    self.state.fades.insert(track, seconds);
                }
            }
            VideoOp::SetOutput { width, height, rotation } => {
                self.state.output = match (width, height) {
                    (Some(w), Some(h)) if w >= MIN_OUTPUT && h >= MIN_OUTPUT => Some((w.round(), h.round())),
                    _ => None,
                };
                self.state.rotation = normalized_degrees(rotation);
            }
            VideoOp::SetOverlayRange { id, start, end } => {
                let duration = self.state.timeline.duration();
                if let Some(o) = self.state.overlays.iter_mut().find(|o| o.id == id) {
                    if let Some(start) = start {
                        o.start = start.clamp(0.0, (duration - FRAME).max(0.0));
                    }
                    if let Some(end) = end {
                        o.end = end.max(o.start + FRAME).min(duration.max(o.start + FRAME));
                    }
                    if o.start > o.end - FRAME {
                        o.start = (o.end - FRAME).max(0.0);
                    }
                }
            }
            VideoOp::SetOverlayFollow { id, dx, dy } => {
                if let Some(o) = self.state.overlays.iter_mut().find(|o| o.id == id) {
                    o.end_offset = match (dx, dy) {
                        (Some(x), Some(y)) if x.abs() + y.abs() > 1e-6 => Some(Point::new(x, y)),
                        _ => None,
                    };
                }
            }
            VideoOp::RemoveLane { track } => {
                if matches!(track, EditTrack::Music | EditTrack::Narration) {
                    self.state.timeline.remove_lane(track);
                    self.state.enabled.retain(|t| *t != track);
                    self.state.locked.retain(|t| *t != track);
                    self.state.volumes.remove(&track);
                    self.state.fades.remove(&track);
                }
            }
        }
        self.commit(before)
    }
}

/// Estica ou encolhe um som sem lhe mudar o tom (WSOLA): `rate` 2 dá metade da duração, 0,5 o dobro. `input` e o
/// resultado são estéreo intercalado. Usa-se ao guardar um trecho a outra velocidade.
pub fn time_stretch(input: &[i16], rate: f64) -> Vec<i16> {
    const WINDOW: usize = 1920; // 40 ms
    const HOP: usize = WINDOW / 2;
    const SEARCH: isize = 480; // ±10 ms
    let frames = input.len() / 2;
    let out_frames = (frames as f64 / rate.max(0.05)).round() as usize;
    if (rate - 1.0).abs() < 1e-9 || frames < WINDOW * 2 {
        // (curto demais para esticar com qualidade: fica como está, ou repete/salta amostras)
        return (0..out_frames).flat_map(|i| {
            let j = ((i as f64 * rate) as usize).min(frames.saturating_sub(1));
            [input.get(j * 2).copied().unwrap_or(0), input.get(j * 2 + 1).copied().unwrap_or(0)]
        }).collect();
    }
    // a soma dos dois canais, para comparar bocados
    let mono: Vec<f32> = input.chunks_exact(2).map(|f| f[0] as f32 + f[1] as f32).collect();
    let at = |i: isize| if i >= 0 && (i as usize) < frames { mono[i as usize] } else { 0.0 };
    let window: Vec<f32> = (0..WINDOW).map(|i| 0.5 - 0.5 * (2.0 * std::f32::consts::PI * i as f32 / WINDOW as f32).cos()).collect();
    let mut out = vec![0f32; (out_frames + WINDOW) * 2];
    let mut previous: isize = 0;
    let mut k = 0usize;
    while k * HOP < out_frames {
        let mut position = (k as f64 * HOP as f64 * rate).round() as isize;
        if k > 0 {
            // o bocado que melhor continua o anterior, à volta do sítio onde este devia começar
            let natural = previous + HOP as isize;
            let (mut best, mut best_score) = (position, f32::MIN);
            let mut offset = -SEARCH;
            while offset <= SEARCH {
                let candidate = position + offset;
                let mut score = 0.0;
                let mut i = 0isize;
                while i < HOP as isize {
                    score += at(candidate + i) * at(natural + i);
                    i += 8;
                }
                if score > best_score {
                    (best, best_score) = (candidate, score);
                }
                offset += 4;
            }
            position = best;
        }
        for i in 0..WINDOW {
            let source = position + i as isize;
            if source >= 0 && (source as usize) < frames {
                let w = window[i];
                out[(k * HOP + i) * 2] += input[source as usize * 2] as f32 * w;
                out[(k * HOP + i) * 2 + 1] += input[source as usize * 2 + 1] as f32 * w;
            }
        }
        previous = position;
        k += 1;
    }
    out.truncate(out_frames * 2);
    out.into_iter().map(|v| v.clamp(i16::MIN as f32, i16::MAX as f32) as i16).collect()
}
