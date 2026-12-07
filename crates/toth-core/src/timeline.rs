// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! A edição de um vídeo: para cada linha (vídeo, áudio do sistema, microfone…), os clipes (ordenados, sem
//! sobreposição) e os espaços entre eles. Cortar pode **juntar** (o que vem depois recua e toca seguido) ou **deixar
//! espaço** (o resto fica onde está; no vídeo o espaço é preto, no áudio é silêncio). Cada operação aplica-se às
//! linhas escolhidas. Não toca em vídeo nenhum: testa-se sem ficheiros. Segue `EditTimeline.swift`, e o JSON é o
//! mesmo que o Swift escreve em `edicao.json`.

use serde::{Deserialize, Serialize};

const EPS: f64 = 1e-9;

/// Intervalo de tempo em segundos.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct TimeSpan {
    pub start: f64,
    pub end: f64,
}

impl TimeSpan {
    pub fn new(start: f64, end: f64) -> Self {
        TimeSpan { start, end }
    }
    pub fn length(&self) -> f64 {
        self.end - self.start
    }
    pub fn contains(&self, t: f64) -> bool {
        t >= self.start && t < self.end
    }
    /// O intervalo com as pontas por ordem.
    fn ordered(&self) -> (f64, f64) {
        (self.start.min(self.end), self.start.max(self.end))
    }
}

/// As linhas de uma gravação: o vídeo, o áudio do sistema e o microfone. `music` e `narration` são linhas
/// acrescentadas na edição (áudio importado e narração gravada).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EditTrack {
    Video,
    System,
    Microphone,
    Music,
    Narration,
}

fn one() -> f64 {
    1.0
}

/// Um trecho de uma média (o vídeo original, ou um ficheiro gerado, por exemplo invertido) posto na linha de tempo.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Clip {
    /// 0 = o ficheiro original; os outros são ficheiros gerados (trechos invertidos, áudio importado, narração).
    pub media: i64,
    /// Que parte da média.
    pub src: TimeSpan,
    /// Onde começa na linha de tempo.
    pub at: f64,
    /// Velocidade (1 = normal; 2 = o dobro, o trecho dura metade; 0,5 = câmara lenta).
    #[serde(default = "one")]
    pub rate: f64,
}

impl Clip {
    pub fn new(media: i64, src: TimeSpan, at: f64) -> Self {
        Clip { media, src, at, rate: 1.0 }
    }
    pub fn with_rate(media: i64, src: TimeSpan, at: f64, rate: f64) -> Self {
        Clip { media, src, at, rate: rate.max(0.05) }
    }
    /// Quanto dura na linha de tempo.
    pub fn length(&self) -> f64 {
        self.src.length() / self.rate
    }
    pub fn end(&self) -> f64 {
        self.at + self.length()
    }
    /// Posição na média do instante `t` da linha de tempo.
    pub fn src_time(&self, t: f64) -> f64 {
        self.src.start + (t - self.at) * self.rate
    }
    /// A parte do clipe entre `a` e `b` (tempo da linha de tempo), posta em `new_at`.
    pub fn part(&self, a: f64, b: f64, new_at: f64) -> Clip {
        Clip::with_rate(self.media, TimeSpan::new(self.src_time(a), self.src_time(b)), new_at, self.rate)
    }
}

/// Trecho copiado: o que havia em cada linha num intervalo (com as posições relativas ao início) e o comprimento
/// total, espaços incluídos.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct EditPiece {
    pub length: f64,
    pub lanes: Vec<(EditTrack, Vec<Clip>)>,
}

impl EditPiece {
    pub fn is_empty(&self) -> bool {
        self.lanes.iter().all(|(_, clips)| clips.is_empty())
    }
    pub fn clips(&self, track: EditTrack) -> Option<&[Clip]> {
        self.lanes.iter().find(|(t, _)| *t == track).map(|(_, c)| c.as_slice())
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lane {
    pub track: EditTrack,
    pub clips: Vec<Clip>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EditTimeline {
    source_duration: f64,
    lanes: Vec<Lane>,
}

fn sorted(mut clips: Vec<Clip>) -> Vec<Clip> {
    clips.sort_by(|a, b| a.at.total_cmp(&b.at));
    clips
}

fn removing(s: f64, e: f64, clips: &[Clip], ripple: bool) -> Vec<Clip> {
    let len = e - s;
    let mut out = Vec::new();
    for c in clips {
        if c.end() <= s + EPS {
            out.push(*c);
            continue;
        }
        if c.at >= e - EPS {
            let mut m = *c;
            if ripple {
                m.at -= len;
            }
            out.push(m);
            continue;
        }
        if c.at < s - EPS {
            // parte da esquerda
            out.push(c.part(c.at, s, c.at));
        }
        if c.end() > e + EPS {
            // parte da direita
            out.push(c.part(e, c.end(), if ripple { s } else { e }));
        }
    }
    sorted(out)
}

impl EditTimeline {
    pub const MIN_CUT: f64 = 0.05;
    pub const MIN_KEPT: f64 = 0.1;

    /// Cada linha começa com um só clipe: o original inteiro, em `0`.
    pub fn new(source_duration: f64, tracks: &[EditTrack]) -> Self {
        let d = source_duration.max(0.0);
        EditTimeline { source_duration: d, lanes: tracks.iter().map(|&track| Lane { track, clips: vec![Clip::new(0, TimeSpan::new(0.0, d), 0.0)] }).collect() }
    }

    pub fn source_duration(&self) -> f64 {
        self.source_duration
    }

    pub fn lanes(&self) -> &[Lane] {
        &self.lanes
    }

    pub fn tracks(&self) -> Vec<EditTrack> {
        self.lanes.iter().map(|l| l.track).collect()
    }

    pub fn clips(&self, track: EditTrack) -> &[Clip] {
        self.lanes.iter().find(|l| l.track == track).map(|l| l.clips.as_slice()).unwrap_or(&[])
    }

    /// Acrescenta uma linha (áudio importado, narração) com estes clipes; se já existir, só junta os clipes.
    pub fn add_lane(&mut self, track: EditTrack, clips: Vec<Clip>) {
        match self.lanes.iter_mut().find(|l| l.track == track) {
            Some(lane) => {
                lane.clips.extend(clips);
                lane.clips = sorted(std::mem::take(&mut lane.clips));
            }
            None => self.lanes.push(Lane { track, clips: sorted(clips) }),
        }
    }

    /// Tira uma linha inteira.
    pub fn remove_lane(&mut self, track: EditTrack) {
        self.lanes.retain(|l| l.track != track);
    }

    /// Muda a velocidade dos clipes das linhas `tracks` que estão **inteiros** dentro de `range` (os que mudam de
    /// duração empurram ou puxam o que vem depois). Devolve `false` se nenhum mudou.
    pub fn set_rate(&mut self, rate: f64, range: TimeSpan, tracks: &[EditTrack]) -> bool {
        let (s, e) = range.ordered();
        let (s, e) = (s - 1e-6, e + 1e-6);
        let mut changed = false;
        for lane in self.lanes.iter_mut().filter(|l| tracks.contains(&l.track)) {
            let mut shift = 0.0;
            for c in lane.clips.iter_mut() {
                let before = *c;
                c.at += shift;
                if before.at >= s && before.end() <= e && (before.rate - rate).abs() > EPS {
                    c.rate = rate.max(0.05);
                    shift += c.length() - before.length();
                    changed = true;
                }
            }
        }
        changed
    }

    /// Comprimento da linha de tempo: onde acaba o último clipe de qualquer linha.
    pub fn duration(&self) -> f64 {
        self.lanes.iter().flat_map(|l| l.clips.iter()).map(Clip::end).fold(0.0, f64::max)
    }

    /// Alguma linha foi editada (já não é um só clipe original inteiro em 0)?
    pub fn is_edited(&self) -> bool {
        self.lanes.iter().any(|l| {
            !(l.clips.len() == 1 && {
                let c = &l.clips[0];
                c.media == 0 && c.at == 0.0 && c.src.start.abs() < EPS && (c.src.end - self.source_duration).abs() < 1e-6 && (c.rate - 1.0).abs() < EPS
            })
        })
    }

    /// O clipe da linha `track` que cobre o instante `time`, se houver.
    pub fn clip_at(&self, time: f64, track: EditTrack) -> Option<Clip> {
        self.clips(track).iter().find(|c| time >= c.at - EPS && time < c.end() - EPS).copied()
    }

    /// Os espaços (sem clipe) de uma linha, dentro de `0…duration`.
    pub fn gaps(&self, track: EditTrack) -> Vec<TimeSpan> {
        let mut out = Vec::new();
        let mut cursor: f64 = 0.0;
        for c in self.clips(track) {
            if c.at > cursor + EPS {
                out.push(TimeSpan::new(cursor, c.at));
            }
            cursor = cursor.max(c.end());
        }
        let duration = self.duration();
        if duration > cursor + EPS {
            out.push(TimeSpan::new(cursor, duration));
        }
        out
    }

    /// Quanto conteúdo (soma dos clipes) tem a linha.
    pub fn content_length(&self, track: EditTrack) -> f64 {
        self.clips(track).iter().map(Clip::length).sum()
    }

    /// Retira o intervalo `range` das linhas `tracks`. Com `ripple`, o que vem depois recua (junta-se); sem, fica um
    /// espaço. Devolve `false` se o corte for curto demais, ficar fora, ou deixasse tudo vazio.
    pub fn remove(&mut self, range: TimeSpan, tracks: &[EditTrack], ripple: bool) -> bool {
        let (a, b) = range.ordered();
        let (s, e) = (a.max(0.0), b.min(self.duration()));
        if e - s < Self::MIN_CUT {
            return false;
        }
        let mut next = self.lanes.clone();
        for lane in next.iter_mut().filter(|l| tracks.contains(&l.track)) {
            lane.clips = removing(s, e, &lane.clips, ripple);
        }
        if !next.iter().any(|l| l.clips.iter().map(Clip::length).sum::<f64>() >= Self::MIN_KEPT) {
            return false;
        }
        self.lanes = next;
        true
    }

    /// O que há em `range` nas linhas `tracks`, com posições relativas ao início do intervalo.
    pub fn extract(&self, range: TimeSpan, tracks: &[EditTrack]) -> EditPiece {
        let (a, b) = range.ordered();
        let (s, e) = (a.max(0.0), b.min(self.duration()));
        let mut lanes = Vec::new();
        for l in self.lanes.iter().filter(|l| tracks.contains(&l.track)) {
            let clips = l.clips.iter().filter(|c| c.end() > s + EPS && c.at < e - EPS).map(|c| {
                let (from, to) = (c.at.max(s), c.end().min(e));
                c.part(from, to, from - s)
            });
            lanes.push((l.track, clips.collect()));
        }
        EditPiece { length: (e - s).max(0.0), lanes }
    }

    /// Cola `piece` no instante `t` (nas linhas que ele traz). Com `ripple`, o que está a partir de `t` avança para
    /// dar lugar (um clipe cortado ao meio é dividido); sem, o trecho substitui o que lá estiver.
    pub fn insert(&mut self, piece: &EditPiece, t: f64, ripple: bool) {
        // (por cima pode passar do fim: a linha de tempo cresce)
        let t = if ripple { t.clamp(0.0, self.duration()) } else { t.max(0.0) };
        for lane in self.lanes.iter_mut() {
            let Some(new) = piece.clips(lane.track) else { continue };
            let mut clips = if ripple {
                let mut out = Vec::new();
                for c in &lane.clips {
                    if c.end() <= t + EPS {
                        out.push(*c);
                    } else if c.at >= t - EPS {
                        let mut m = *c;
                        m.at += piece.length;
                        out.push(m);
                    } else {
                        // divide em t
                        out.push(c.part(c.at, t, c.at));
                        out.push(c.part(t, c.end(), t + piece.length));
                    }
                }
                out
            } else {
                removing(t, t + piece.length, &lane.clips, false)
            };
            clips.extend(new.iter().map(|c| Clip::with_rate(c.media, c.src, c.at + t, c.rate)));
            lane.clips = sorted(clips);
        }
    }

    /// Insere uma quebra no instante `t` das linhas `tracks`: o clipe que lá está divide-se em dois, lado a lado, sem
    /// cortar nada. Devolve `false` se nenhuma linha tinha clipe a dividir (ou a quebra ficaria a menos de `MIN_CUT`
    /// de uma ponta).
    pub fn split(&mut self, t: f64, tracks: &[EditTrack]) -> bool {
        let mut done = false;
        for lane in self.lanes.iter_mut().filter(|l| tracks.contains(&l.track)) {
            let Some(k) = lane.clips.iter().position(|c| t - c.at >= Self::MIN_CUT && c.end() - t >= Self::MIN_CUT) else { continue };
            let c = lane.clips[k];
            lane.clips[k] = c.part(c.at, t, c.at);
            lane.clips.insert(k + 1, c.part(t, c.end(), t));
            done = true;
        }
        done
    }

    /// Os sítios onde um bloco pode ser largado sem partir nenhum clipe: as pontas dos clipes das linhas `tracks` (e
    /// o início), menos as que ficam dentro do próprio trecho `range` que se move.
    pub fn drop_points(&self, excluding: TimeSpan, tracks: &[EditTrack]) -> Vec<f64> {
        let (s, e) = excluding.ordered();
        let mut points = vec![0.0, s, e];
        let inside = |t: f64| t > s + 1e-6 && t < e - 1e-6;
        for l in self.lanes.iter().filter(|l| tracks.contains(&l.track)) {
            for c in &l.clips {
                if !inside(c.at) {
                    points.push(c.at);
                }
                if !inside(c.end()) {
                    points.push(c.end());
                }
            }
        }
        points.sort_by(f64::total_cmp);
        points.dedup();
        points
    }

    /// O ponto de largada (em tempo de antes de mover) mais perto do bloco que se arrasta com início em `start`:
    /// conta a ponta do bloco (início ou fim) que fica mais perto de uma junção.
    pub fn snap_drop(&self, range: TimeSpan, tracks: &[EditTrack], start: f64) -> f64 {
        let len = (range.end - range.start).abs();
        let distance = |p: f64| (p - start).abs().min((p - (start + len)).abs());
        self.drop_points(range, tracks).into_iter().min_by(|a, b| distance(*a).total_cmp(&distance(*b))).unwrap_or(start)
    }

    /// Muda de sítio o conteúdo de `range` (nas linhas `tracks`) para que comece em `new_start`. Sem `ripple`
    /// (levantar e pousar): onde estava fica um espaço e no destino substitui o que lá estiver. Com `ripple`
    /// (inserir): onde estava fecha-se e no destino o resto avança para lhe dar lugar; `new_start` conta-se na linha
    /// de tempo de antes. Devolve o novo início, ou `None` se não houve nada a mover.
    pub fn move_range(&mut self, range: TimeSpan, tracks: &[EditTrack], new_start: f64, ripple: bool) -> Option<f64> {
        let (a, b) = range.ordered();
        let (s, e) = (a.max(0.0), b.min(self.duration()));
        if e - s < Self::MIN_CUT {
            return None;
        }
        let target = new_start.max(0.0);
        if (target - s).abs() < 1e-6 {
            return Some(s);
        }
        let piece = self.extract(TimeSpan::new(s, e), tracks);
        if piece.is_empty() || !self.remove(TimeSpan::new(s, e), tracks, ripple) {
            return None;
        }
        let at = if ripple && target > e { target - (e - s) } else { target };
        self.insert(&piece, at, ripple);
        Some(at)
    }

    /// Posição de cada clipe depois de inverter um intervalo de comprimento `length`: o que estava no fim passa ao
    /// início.
    pub fn mirrored_at(clip: &Clip, length: f64) -> f64 {
        length - (clip.at + clip.length())
    }

    /// Põe `pieces` (já invertidos, com posições relativas) no intervalo `range`, em vez do que lá estava.
    pub fn replace(&mut self, range: TimeSpan, tracks: &[EditTrack], pieces: &[(EditTrack, Vec<Clip>)]) {
        let (a, b) = range.ordered();
        let (s, e) = (a.max(0.0), b.min(self.duration()));
        for lane in self.lanes.iter_mut().filter(|l| tracks.contains(&l.track)) {
            let mut clips = removing(s, e, &lane.clips, false);
            if let Some((_, new)) = pieces.iter().find(|(t, _)| *t == lane.track) {
                clips.extend(new.iter().map(|c| Clip::with_rate(c.media, c.src, c.at + s, c.rate)));
            }
            lane.clips = sorted(clips);
        }
    }

    /// As linhas ficam todas com o mesmo comprimento?
    pub fn is_balanced(&self) -> bool {
        let d = self.duration();
        self.lanes.iter().all(|l| l.clips.iter().map(Clip::end).fold(0.0, f64::max) >= d - 1e-6)
    }
}
