// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Gravação de vídeo, a parte que não depende do sistema: a mistura do áudio do sistema e do microfone
//! (`AudioMixer`, segue `AudioMixer.swift`) e a linha do tempo da gravação com as pausas (`RecordingClock`, a mesma
//! conta do `RecordingEngine` do Mac). Testa-se sem áudio nem ecrã reais.

/// De onde vem o áudio de uma gravação de vídeo.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AudioSource {
    System,
    Microphone,
}

impl AudioSource {
    pub const ALL: [AudioSource; 2] = [AudioSource::System, AudioSource::Microphone];

    fn index(self) -> usize {
        match self {
            AudioSource::System => 0,
            AudioSource::Microphone => 1,
        }
    }
}

/// Ganho automático da voz: um microfone (sobretudo o de uns auriculares) entrega a voz muito mais baixa do que o
/// som do sistema, e na mistura quase não se ouvia. Aqui a voz é levada para perto de `TARGET` (o pico), sem nunca
/// passar do máximo.
///
/// - Segue-se o pico da voz (sobe logo, desce devagar: cerca de 1,5 s).
/// - O ganho é o que leva esse pico ao alvo, entre 1× e `MAX_GAIN`. Baixa logo que a voz sobe (para não distorcer)
///   e sobe devagar (meio segundo), para não «bombear».
/// - Sem voz no bloco (pico abaixo de `FLOOR`) o ganho fica como estava: não se amplifica o ruído de fundo, nem
///   o ganho dispara nas pausas entre palavras.
/// - No fim, um limitador suave: o que passar de 0,9 é dobrado para dentro em vez de cortado.
#[derive(Clone, Debug)]
pub struct VoiceGain {
    envelope: f32,
    gain: f32,
}

impl Default for VoiceGain {
    fn default() -> Self {
        VoiceGain { envelope: 0.0, gain: 1.0 }
    }
}

impl VoiceGain {
    const TARGET: f32 = 0.5;
    const MAX_GAIN: f32 = 6.0;
    const FLOOR: f32 = 0.01;
    const RELEASE_SECONDS: f32 = 1.5;
    const RISE_SECONDS: f32 = 0.5;

    /// O ganho em vigor (1 = sem alteração).
    pub fn gain(&self) -> f32 {
        self.gain
    }

    /// Aplica o ganho a um bloco (estéreo intercalado, 48 kHz), no próprio sítio.
    pub fn process(&mut self, samples: &mut [f32]) {
        let frames = samples.len() / AudioMixer::CHANNELS;
        if frames == 0 {
            return;
        }
        let seconds = frames as f32 / AudioMixer::SAMPLE_RATE as f32;
        let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        self.envelope = peak.max(self.envelope * (-seconds / Self::RELEASE_SECONDS).exp());
        let before = self.gain;
        // (só se mexe no ganho com voz neste bloco: numa pausa entre palavras o pico vai descendo, e segui-lo
        // punha o ganho no máximo mesmo antes da palavra seguinte)
        if peak >= Self::FLOOR {
            let wanted = (Self::TARGET / self.envelope).clamp(1.0, Self::MAX_GAIN);
            self.gain = if wanted < self.gain { wanted } else { self.gain + (wanted - self.gain) * (seconds / Self::RISE_SECONDS).min(1.0) };
        }
        // (o ganho muda aos poucos ao longo do bloco, para não se ouvir um degrau)
        let step = (self.gain - before) / frames as f32;
        for (i, frame) in samples.chunks_exact_mut(AudioMixer::CHANNELS).enumerate() {
            let gain = before + step * (i + 1) as f32;
            for v in frame {
                let x = *v * gain;
                let size = x.abs();
                *v = if size <= 0.9 { x } else { x.signum() * (0.9 + 0.1 * ((size - 0.9) / 0.1).tanh()) };
            }
        }
    }
}

#[derive(Clone, Default)]
struct Track {
    enabled: bool,
    /// Posição (em frames) da primeira amostra de `data`.
    start: i64,
    /// Estéreo intercalado.
    data: Vec<f32>,
    /// Fim (exclusivo, em frames) do que já se recebeu.
    filled_until: i64,
}

/// Um bloco pronto: a mistura e também cada fonte sozinha (para gravar faixas separadas e poder editá-las depois).
#[derive(Clone, Debug, PartialEq)]
pub struct AudioChunk {
    pub frame: i64,
    pub mixed: Vec<f32>,
    pub system: Vec<f32>,
    pub microphone: Vec<f32>,
}

/// Mistura o áudio do sistema e do microfone numa só faixa estéreo a 48 kHz, em blocos de tempo fixo.
///
/// Cada fonte entrega amostras com a sua posição na linha do tempo da gravação (em frames de 48 kHz, já sem as
/// pausas); o misturador alinha-as por essa posição, por isso uma fonte que chega atrasada ou com falhas não
/// desalinha a outra. Qualquer fonte pode ser ligada ou desligada em qualquer momento: uma fonte desligada não conta
/// (nem se espera por ela).
#[derive(Clone)]
pub struct AudioMixer {
    chunk_frames: usize,
    /// Quanto uma fonte ligada pode atrasar-se antes de se emitir o bloco sem ela (em frames).
    max_latency_frames: i64,
    tracks: [Track; 2],
    /// Frames já emitidos.
    emitted: i64,
    /// «Agora» na linha do tempo (por exemplo, pelo vídeo).
    clock: i64,
}

impl AudioMixer {
    pub const SAMPLE_RATE: u32 = 48_000;
    pub const CHANNELS: usize = 2;

    pub fn new(system: bool, microphone: bool) -> Self {
        Self::with_limits(960, 14_400, system, microphone)
    }

    pub fn with_limits(chunk_frames: usize, max_latency_frames: i64, system: bool, microphone: bool) -> Self {
        let track = |enabled| Track { enabled, ..Track::default() };
        AudioMixer { chunk_frames, max_latency_frames, tracks: [track(system), track(microphone)], emitted: 0, clock: 0 }
    }

    pub fn is_enabled(&self, source: AudioSource) -> bool {
        self.tracks[source.index()].enabled
    }

    /// Liga ou desliga uma fonte. Ao desligar, o que ainda não foi misturado dessa fonte é descartado (fica
    /// silêncio); ao ligar, só entra áudio a partir daí.
    pub fn set_enabled(&mut self, source: AudioSource, on: bool) {
        let at = self.emitted.max(self.clock);
        let t = &mut self.tracks[source.index()];
        if t.enabled == on {
            return;
        }
        t.enabled = on;
        t.data.clear();
        t.start = at;
        t.filled_until = at;
    }

    /// Recebe amostras estéreo intercaladas, cuja primeira amostra está na posição `start_frame`.
    pub fn push(&mut self, source: AudioSource, samples: &[f32], start_frame: i64) {
        let emitted = self.emitted;
        let t = &mut self.tracks[source.index()];
        if !t.enabled || samples.is_empty() {
            return;
        }
        let mut from = start_frame;
        let mut body = samples;
        if from < t.filled_until {
            // sobreposição: descarta o que já se tinha
            let skip = ((t.filled_until - from) as usize).min(body.len() / Self::CHANNELS);
            body = &body[skip * Self::CHANNELS..];
            from += skip as i64;
        }
        if body.is_empty() {
            return;
        }
        if from < emitted {
            // tarde demais: esse trecho já saiu
            let skip = ((emitted - from) as usize).min(body.len() / Self::CHANNELS);
            body = &body[skip * Self::CHANNELS..];
            from += skip as i64;
            if body.is_empty() {
                t.filled_until = t.filled_until.max(from);
                return;
            }
        }
        if t.data.is_empty() {
            t.start = from;
            t.filled_until = from;
        }
        if from > t.filled_until {
            // falha: preenche com silêncio
            t.data.resize(t.data.len() + (from - t.filled_until) as usize * Self::CHANNELS, 0.0);
        }
        t.data.extend_from_slice(body);
        t.filled_until = from + (body.len() / Self::CHANNELS) as i64;
    }

    /// Diz onde vai a linha do tempo (por exemplo, o instante do último fotograma de vídeo): sem fontes ligadas,
    /// emite-se silêncio até aí.
    pub fn advance(&mut self, to_frame: i64) {
        self.clock = self.clock.max(to_frame);
    }

    /// Blocos prontos a escrever. Com `flush`, emite também o que falta até ao fim (gravação terminada).
    pub fn pop(&mut self, flush: bool) -> Vec<AudioChunk> {
        let mut out = Vec::new();
        let len = self.chunk_frames * Self::CHANNELS;
        loop {
            let end = self.emitted + self.chunk_frames as i64;
            let newest = self.clock.max(self.tracks.iter().map(|t| t.filled_until).max().unwrap_or(0));
            let mut enabled = self.tracks.iter().filter(|t| t.enabled).peekable();
            let ready = if flush && newest > self.emitted {
                true // fim: esvazia
            } else if enabled.peek().is_none() {
                self.clock >= end // nada ligado: silêncio até ao relógio
            } else if enabled.all(|t| t.filled_until >= end) {
                true // todas as fontes ligadas já chegaram
            } else {
                newest - end >= self.max_latency_frames // uma fonte atrasou-se demais: segue sem ela
            };
            if !ready {
                break;
            }
            let mut per = [vec![0.0f32; len], vec![0.0f32; len]];
            for (track, chunk) in self.tracks.iter().zip(per.iter_mut()) {
                if !track.enabled || track.data.is_empty() {
                    continue;
                }
                let offset = (self.emitted - track.start) * Self::CHANNELS as i64;
                for (i, sample) in chunk.iter_mut().enumerate() {
                    let j = offset + i as i64;
                    if j >= 0 && (j as usize) < track.data.len() {
                        *sample = track.data[j as usize];
                    }
                }
            }
            let mixed = per[0].iter().zip(&per[1]).map(|(a, b)| (a + b).clamp(-1.0, 1.0)).collect();
            let [system, microphone] = per;
            out.push(AudioChunk { frame: self.emitted, mixed, system, microphone });
            self.emitted = end;
            for t in &mut self.tracks {
                // liberta o que já foi usado
                if t.data.is_empty() {
                    continue;
                }
                let drop = (self.emitted - t.start).clamp(0, (t.data.len() / Self::CHANNELS) as i64) as usize;
                if drop > 0 {
                    t.data.drain(..drop * Self::CHANNELS);
                    t.start += drop as i64;
                }
            }
        }
        out
    }

    /// Frames já emitidos (a posição da linha do tempo até onde o áudio está escrito).
    pub fn emitted_frames(&self) -> i64 {
        self.emitted
    }
}

/// A linha do tempo de uma gravação: converte a hora do relógio (segundos) em tempo gravado, sem as pausas.
#[derive(Clone, Debug, Default)]
pub struct RecordingClock {
    /// Hora do primeiro fotograma.
    start: Option<f64>,
    /// As pausas: (início, fim); a última pode estar ainda aberta.
    pauses: Vec<(f64, Option<f64>)>,
}

impl RecordingClock {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn started(&self) -> bool {
        self.start.is_some()
    }

    /// Marca o início (a hora do primeiro fotograma). Só a primeira chamada conta.
    pub fn start(&mut self, at: f64) {
        self.start.get_or_insert(at);
    }

    pub fn pause(&mut self, at: f64) {
        if !self.is_paused() {
            self.pauses.push((at, None));
        }
    }

    pub fn resume(&mut self, at: f64) {
        if let Some(last) = self.pauses.last_mut() {
            if last.1.is_none() {
                last.1 = Some(at);
            }
        }
    }

    pub fn is_paused(&self) -> bool {
        self.pauses.last().is_some_and(|p| p.1.is_none())
    }

    /// Tempo gravado (sem pausas) de um instante do relógio; `None` antes do início ou dentro de uma pausa.
    pub fn adjusted(&self, t: f64) -> Option<f64> {
        let start = self.start?;
        let mut skipped = 0.0;
        for &(from, to) in &self.pauses {
            if t >= from && to.is_none_or(|to| t < to) {
                return None;
            }
            if let Some(to) = to {
                if to <= t {
                    skipped += to - from;
                }
            }
        }
        Some(t - start - skipped)
    }

    /// Tempo gravado até `now`: durante uma pausa fica parado no início dessa pausa.
    pub fn elapsed(&self, now: f64) -> f64 {
        if self.start.is_none() {
            return 0.0;
        }
        match self.adjusted(now) {
            Some(t) => t.max(0.0),
            None => self.pauses.last().and_then(|p| self.adjusted(p.0 - 1e-6)).unwrap_or(0.0).max(0.0),
        }
    }
}

/// Tamanho em píxeis a gravar para uma área de `width` × `height` píxeis: reduzido se passar do que o H.264 aceita
/// (4096 × 2304), e sempre par.
pub fn video_size(width: f64, height: f64) -> (u32, u32) {
    let k = (4096.0 / width).min(2304.0 / height).min(1.0);
    let even = |v: f64| ((v as u32) / 2 * 2).max(2);
    (even(width * k), even(height * k))
}

/// Débito do vídeo: cerca de 6 bits por píxel e segundo (texto nítido), entre 2 e 60 Mbit/s.
pub fn video_bitrate(width: u32, height: u32) -> u32 {
    ((width as f64 * height as f64 * 6.0) as u32).clamp(2_000_000, 60_000_000)
}
