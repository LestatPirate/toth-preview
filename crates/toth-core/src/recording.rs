// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O motor de uma gravação de vídeo: recebe fotogramas e áudio com a hora do relógio, trata das pausas, mistura o
//! áudio do sistema e do microfone (qualquer um pode ser ligado ou desligado a qualquer momento) e entrega tudo a um
//! escritor (`RecordingSink`). Não conhece o ecrã, o microfone nem o formato do ficheiro: testa-se com fotogramas e
//! sons sintéticos. Segue o `RecordingEngine` de `VideoRecorder.swift`.

use crate::audio::{AudioChunk, AudioMixer, AudioSource, RecordingClock, VoiceGain};

/// Quem escreve o ficheiro. Os tempos são segundos de gravação (já sem as pausas).
pub trait RecordingSink {
    /// Um fotograma BGRA (de cima para baixo, sem espaços entre linhas), do tamanho combinado ao criar o escritor.
    fn video(&mut self, bgra: &[u8], seconds: f64) -> Result<(), String>;
    /// Um bloco de áudio: a mistura e cada fonte sozinha, estéreo intercalado a 48 kHz.
    fn audio(&mut self, chunk: &AudioChunk) -> Result<(), String>;
    /// Fecha o ficheiro, que acaba em `end`.
    fn finish(&mut self, end: f64) -> Result<(), String>;
    /// Desiste: nada fica guardado.
    fn cancel(&mut self);
}

/// Frames de diferença abaixo dos quais um bloco de áudio se cola ao anterior (100 ms).
const RESYNC_FRAMES: i64 = 4_800;

pub struct RecordingEngine<S: RecordingSink> {
    sink: S,
    clock: RecordingClock,
    mixer: AudioMixer,
    last_video: f64,
    frames_written: u64,
    /// Onde cada fonte espera o bloco seguinte (cada fonte é um fluxo contínuo).
    next_frame: [Option<i64>; 2],
    finished: bool,
    failed: Option<String>,
    /// O ganho automático da voz do microfone (`None`: desligado, o som entra como veio).
    voice: Option<VoiceGain>,
}

fn slot(source: AudioSource) -> usize {
    match source {
        AudioSource::System => 0,
        AudioSource::Microphone => 1,
    }
}

impl<S: RecordingSink> RecordingEngine<S> {
    pub fn new(sink: S, system: bool, microphone: bool) -> Self {
        RecordingEngine { sink, clock: RecordingClock::new(), mixer: AudioMixer::new(system, microphone), last_video: -1.0, frames_written: 0, next_frame: [None; 2], finished: false, failed: None, voice: None }
    }

    /// Liga ou desliga o ganho automático da voz do microfone (ver `VoiceGain`). Por omissão está desligado.
    pub fn set_voice_gain(&mut self, on: bool) {
        self.voice = on.then(VoiceGain::default);
    }

    pub fn pause(&mut self, now: f64) {
        self.clock.pause(now);
    }

    pub fn resume(&mut self, now: f64) {
        self.clock.resume(now);
    }

    pub fn is_paused(&self) -> bool {
        self.clock.is_paused()
    }

    pub fn set_enabled(&mut self, source: AudioSource, on: bool) {
        self.mixer.set_enabled(source, on);
        self.next_frame[slot(source)] = None;
    }

    pub fn is_enabled(&self, source: AudioSource) -> bool {
        self.mixer.is_enabled(source)
    }

    /// Tempo gravado até agora (sem as pausas), em segundos.
    pub fn elapsed(&self, now: f64) -> f64 {
        self.clock.elapsed(now)
    }

    pub fn frames_written(&self) -> u64 {
        self.frames_written
    }

    /// A primeira falha do escritor, se houve (a gravação deixa de aceitar dados).
    pub fn failure(&self) -> Option<&str> {
        self.failed.as_deref()
    }

    fn usable(&self) -> bool {
        !self.finished && self.failed.is_none()
    }

    /// Um fotograma com a hora a que foi visto. O primeiro marca o início da gravação. Devolve `true` se foi escrito
    /// (em pausa, ou fora de ordem, não é).
    pub fn ingest_video(&mut self, bgra: &[u8], host: f64) -> bool {
        if !self.usable() {
            return false;
        }
        self.clock.start(host);
        let Some(t) = self.clock.adjusted(host) else { return false };
        if t <= self.last_video {
            return false;
        }
        if let Err(e) = self.sink.video(bgra, t) {
            self.failed = Some(e);
            return false;
        }
        self.last_video = t;
        self.frames_written += 1;
        self.mixer.advance((t * 48_000.0) as i64);
        self.drain(false);
        true
    }

    /// Áudio de uma fonte, estéreo intercalado a 48 kHz, com a hora da primeira amostra.
    pub fn ingest_audio(&mut self, source: AudioSource, samples: &[f32], host: f64) {
        if !self.usable() {
            return;
        }
        let Some(t) = self.clock.adjusted(host) else { return };
        let mut start = (t * 48_000.0).round() as i64;
        // Os blocos de uma fonte entram seguidos (pô-los pela hora deixaria silêncios e estalidos). Só se volta a
        // sincronizar pela hora quando há um salto maior que 100 ms (por exemplo, depois de uma pausa).
        if let Some(next) = self.next_frame[slot(source)] {
            if (start - next).abs() < RESYNC_FRAMES {
                start = next;
            }
        }
        self.next_frame[slot(source)] = Some(start + (samples.len() / AudioMixer::CHANNELS) as i64);
        match (source, self.voice.as_mut()) {
            (AudioSource::Microphone, Some(voice)) => {
                let mut louder = samples.to_vec();
                voice.process(&mut louder);
                self.mixer.push(source, &louder, start);
            }
            _ => self.mixer.push(source, samples, start),
        }
        self.drain(false);
    }

    /// Avança o relógio do áudio mesmo sem fotogramas novos (chama-se várias vezes por segundo).
    pub fn pump(&mut self, now: f64) {
        if !self.usable() || !self.clock.started() {
            return;
        }
        if let Some(t) = self.clock.adjusted(now) {
            self.mixer.advance((t * 48_000.0) as i64);
        }
        self.drain(false);
    }

    fn drain(&mut self, flush: bool) {
        for chunk in self.mixer.pop(flush) {
            if self.failed.is_none() {
                if let Err(e) = self.sink.audio(&chunk) {
                    self.failed = Some(e);
                }
            }
        }
    }

    /// Termina o ficheiro. `discard`: desiste dele em vez de o guardar. Devolve a duração gravada.
    pub fn finish(&mut self, now: f64, discard: bool) -> Result<f64, String> {
        if self.finished {
            return Ok(self.last_video.max(0.0));
        }
        self.finished = true;
        if discard || !self.clock.started() || self.frames_written == 0 {
            self.sink.cancel();
            return if discard { Ok(0.0) } else { Err("Não chegou nenhuma imagem do ecrã: o vídeo ficou vazio.".into()) };
        }
        if let Some(e) = self.failed.clone() {
            self.sink.cancel();
            return Err(e);
        }
        let end = self.last_video.max(self.clock.elapsed(now));
        self.mixer.advance((end * 48_000.0) as i64);
        self.drain(true);
        if let Some(e) = self.failed.clone() {
            self.sink.cancel();
            return Err(e);
        }
        self.sink.finish(end)?;
        Ok(end)
    }

    pub fn sink(&self) -> &S {
        &self.sink
    }
}

/// Converte um fotograma BGRA (de cima para baixo) em NV12 (BT.709, gama limitada 16–235), o formato que o
/// codificador H.264 recebe: o plano Y inteiro e depois U e V intercalados a meia resolução. `width` e `height` pares.
pub fn bgra_to_nv12(bgra: &[u8], width: usize, height: usize, out: &mut Vec<u8>) {
    out.clear();
    out.resize(width * height * 3 / 2, 0);
    let (luma, chroma) = out.split_at_mut(width * height);
    for (row, line) in bgra.chunks_exact(width * 4).take(height).enumerate() {
        let target = &mut luma[row * width..(row + 1) * width];
        for (y, px) in target.iter_mut().zip(line.chunks_exact(4)) {
            let (b, g, r) = (px[0] as i32, px[1] as i32, px[2] as i32);
            *y = (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16) as u8;
        }
    }
    for row in 0..height / 2 {
        let top = &bgra[row * 2 * width * 4..];
        let bottom = &bgra[(row * 2 + 1) * width * 4..];
        let target = &mut chroma[row * width..(row + 1) * width];
        for col in 0..width / 2 {
            let i = col * 8;
            // média dos quatro píxeis
            let sum = |c: usize| (top[i + c] as i32 + top[i + 4 + c] as i32 + bottom[i + c] as i32 + bottom[i + 4 + c] as i32 + 2) >> 2;
            let (b, g, r) = (sum(0), sum(1), sum(2));
            target[col * 2] = (((-26 * r - 86 * g + 112 * b + 128) >> 8) + 128) as u8;
            target[col * 2 + 1] = (((112 * r - 102 * g - 10 * b + 128) >> 8) + 128) as u8;
        }
    }
}
/// Converte uma imagem NV12 compacta (BT.709, gama limitada) em RGBA, reduzida para `out_width` × `out_height`
/// (vizinho mais próximo). Para as miniaturas e para o GIF.
pub fn nv12_to_rgba(nv12: &[u8], width: usize, height: usize, out_width: usize, out_height: usize) -> Vec<u8> {
    let mut out = vec![255u8; out_width * out_height * 4];
    let chroma = &nv12[width * height..];
    for oy in 0..out_height {
        let sy = oy * height / out_height;
        for ox in 0..out_width {
            let sx = ox * width / out_width;
            let y = nv12[sy * width + sx] as i32 - 16;
            let i = (sy / 2) * width + (sx / 2) * 2;
            let (u, v) = (chroma[i] as i32 - 128, chroma[i + 1] as i32 - 128);
            let c = 298 * y + 128;
            let px = &mut out[(oy * out_width + ox) * 4..];
            px[0] = ((c + 459 * v) >> 8).clamp(0, 255) as u8;
            px[1] = ((c - 55 * u - 136 * v) >> 8).clamp(0, 255) as u8;
            px[2] = ((c + 541 * u) >> 8).clamp(0, 255) as u8;
        }
    }
    out
}