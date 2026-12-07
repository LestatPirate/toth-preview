// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Ler vídeos no macOS (AVAssetReader), para o editor de vídeo: o áudio de cada faixa em amostras (estéreo a
//! 48 kHz, 16 bits) e as imagens do vídeo uma a uma, a partir de qualquer instante. A mesma interface de
//! `mediaread.rs` (Windows); a lógica de «saltar e continuar» é a mesma.

use crate::ffi::{self, ErrorSlot, Handle, c_path};
use std::path::Path;

pub const SAMPLE_RATE: u32 = 48_000;

/// Os débitos (bytes por segundo) com que o Toth grava as três faixas de áudio: a mistura, o sistema e o
/// microfone. São diferentes de propósito: é por eles que o Windows reconhece qual é qual.
pub const TRACK_RATES: [u32; 3] = [16_000, 20_000, 12_000];

fn fail(detail: String) -> String {
    format!("Não foi possível ler o vídeo: {detail}")
}

/// Um leitor do sistema, fechado ao ser largado.
struct Reader(Handle);

impl Reader {
    fn seek(&self, seconds: f64) -> Result<(), String> {
        let mut err = ErrorSlot::new();
        // SAFETY: o leitor está vivo e só esta linha de execução o usa.
        if unsafe { ffi::tm_reader_seek(self.0.0, seconds.max(0.0), &mut err.0) } == 1 { Ok(()) } else { Err(fail(err.take())) }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // SAFETY: o leitor não volta a ser usado.
        unsafe { ffi::tm_reader_close(self.0.0) };
    }
}

/// Quantas faixas de áudio o ficheiro tem.
pub fn audio_track_count(path: &Path) -> Result<usize, String> {
    let c = c_path(path)?;
    let (mut width, mut height, mut seconds, mut audio_tracks) = (0i32, 0i32, 0f64, 0i32);
    let mut err = ErrorSlot::new();
    // SAFETY: os destinos vivem durante a chamada.
    if unsafe { ffi::tm_probe(c.as_ptr(), &mut width, &mut height, &mut seconds, &mut audio_tracks, &mut err.0) } != 1 {
        return Err(fail(err.take()));
    }
    Ok(audio_tracks as usize)
}

/// O áudio de uma faixa do ficheiro, lido em sequência a partir de qualquer instante.
pub struct AudioReader {
    reader: Reader,
    /// O que já foi descodificado e ainda não foi pedido, e a posição (em frames) da sua primeira amostra.
    pending: Vec<i16>,
    position: i64,
    ended: bool,
    /// Onde o ficheiro acaba, em frames (não se salta para lá do fim).
    end: i64,
}

impl AudioReader {
    /// `track`: 0 é a primeira faixa de áudio do ficheiro.
    pub fn open(path: &Path, track: usize) -> Result<Self, String> {
        let c = c_path(path)?;
        let mut seconds = 0f64;
        let mut err = ErrorSlot::new();
        // SAFETY: o caminho e o destino vivem durante a chamada.
        let handle = unsafe { ffi::tm_audio_reader_open(c.as_ptr(), track as i32, &mut seconds, &mut err.0) };
        if handle.is_null() {
            return Err(fail(err.take()));
        }
        let end = (seconds.max(0.0) * SAMPLE_RATE as f64) as i64;
        Ok(AudioReader { reader: Reader(Handle(handle)), pending: Vec::new(), position: 0, ended: false, end })
    }

    /// A duração do ficheiro, em segundos.
    pub fn seconds(&self) -> f64 {
        self.end as f64 / SAMPLE_RATE as f64
    }

    /// O bloco seguinte: a hora e as amostras. `None` no fim do ficheiro.
    fn next(&mut self) -> Result<Option<(f64, Vec<i16>)>, String> {
        let (mut data, mut frames, mut time) = (std::ptr::null_mut::<i16>(), 0i32, 0f64);
        let mut err = ErrorSlot::new();
        // SAFETY: os destinos vivem durante a chamada.
        match unsafe { ffi::tm_audio_reader_next(self.reader.0.0, &mut data, &mut frames, &mut time, &mut err.0) } {
            1 => {
                // SAFETY: a camada nativa entregou `frames` frames estéreo num bloco que é nosso para libertar.
                let samples = unsafe { std::slice::from_raw_parts(data, frames as usize * 2) }.to_vec();
                unsafe { ffi::tm_free(data.cast()) };
                Ok(Some((time, samples)))
            }
            0 => Ok(None),
            _ => Err(fail(err.take())),
        }
    }

    /// Lê `frames` frames estéreo a começar na posição `start` (em frames de 48 kHz). O que passar do fim do
    /// ficheiro vem em silêncio.
    pub fn read(&mut self, start: i64, frames: usize) -> Result<Vec<i16>, String> {
        if start >= self.end {
            return Ok(vec![0; frames * 2]);
        }
        let buffered = (self.pending.len() / 2) as i64;
        // fora do que está em memória (ou para trás): recomeça a ler um pouco antes do sítio pedido
        if start < self.position || start > self.position + buffered + SAMPLE_RATE as i64 {
            self.reader.seek((start as f64 / SAMPLE_RATE as f64 - 0.1).max(0.0))?;
            self.pending.clear();
            self.position = -1;
            self.ended = false;
        }
        let mut out = vec![0i16; frames * 2];
        loop {
            if self.position >= 0 {
                // deita fora o que fica antes do pedido
                let skip = (start - self.position).clamp(0, (self.pending.len() / 2) as i64) as usize;
                self.pending.drain(..skip * 2);
                self.position += skip as i64;
                if self.position == start && (self.pending.len() / 2 >= frames || self.ended) {
                    let have = self.pending.len().min(frames * 2);
                    out[..have].copy_from_slice(&self.pending[..have]);
                    self.pending.drain(..have);
                    self.position += (have / 2) as i64;
                    return Ok(out);
                }
                if self.position > start {
                    // (o leitor recomeçou depois do sítio pedido: o que falta antes fica em silêncio)
                    let gap = ((self.position - start) as usize).min(frames);
                    let have = self.pending.len().min((frames - gap) * 2);
                    if self.pending.len() / 2 >= frames - gap || self.ended {
                        out[gap * 2..gap * 2 + have].copy_from_slice(&self.pending[..have]);
                        self.pending.drain(..have);
                        self.position += (have / 2) as i64;
                        return Ok(out);
                    }
                }
            }
            if self.ended {
                // o pedido começa depois do fim (ou num buraco): silêncio
                self.position = start + frames as i64;
                self.pending.clear();
                return Ok(out);
            }
            match self.next()? {
                Some((time, samples)) => {
                    let at = (time * SAMPLE_RATE as f64).round() as i64;
                    if self.position < 0 || self.pending.is_empty() {
                        self.position = at;
                    }
                    self.pending.extend(samples);
                }
                None => self.ended = true,
            }
        }
    }
}

/// O volume ao longo de uma faixa de áudio, para desenhar a onda: `per_second` valores por segundo, cada um o pico
/// (0–255) desse bocadinho. Devolve também a duração, em segundos.
#[cfg_attr(not(test), allow(dead_code))]
pub fn audio_peaks(path: &Path, track: usize, per_second: u32) -> Result<(Vec<u8>, f64), String> {
    let mut reader = AudioReader::open(path, track)?;
    let total = reader.end;
    let window = (SAMPLE_RATE / per_second.max(1)) as usize;
    let mut peaks = Vec::new();
    let mut at = 0i64;
    while at < total {
        let frames = (total - at).min(SAMPLE_RATE as i64) as usize;
        for chunk in reader.read(at, frames)?.chunks(window * 2) {
            peaks.push((chunk.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0) >> 7).min(255) as u8);
        }
        at += frames as i64;
    }
    Ok((peaks, total as f64 / SAMPLE_RATE as f64))
}

/// As imagens do vídeo, em NV12, lidas em sequência a partir de qualquer instante.
pub struct VideoReader {
    reader: Reader,
    pub width: u32,
    pub height: u32,
    /// A imagem lida a seguir à última devolvida (para saber até quando a última vale).
    ahead: Option<(f64, Vec<u8>)>,
    current: Option<(f64, Vec<u8>)>,
    ended: bool,
    /// Duração do ficheiro, em segundos.
    pub seconds: f64,
}

impl VideoReader {
    pub fn open(path: &Path) -> Result<Self, String> {
        let c = c_path(path)?;
        let (mut width, mut height, mut seconds) = (0i32, 0i32, 0f64);
        let mut err = ErrorSlot::new();
        // SAFETY: o caminho e os destinos vivem durante a chamada.
        let handle = unsafe { ffi::tm_video_reader_open(c.as_ptr(), &mut width, &mut height, &mut seconds, &mut err.0) };
        if handle.is_null() {
            return Err(fail(err.take()));
        }
        if width <= 0 || height <= 0 {
            return Err(fail("o ficheiro não tem imagem".into()));
        }
        Ok(VideoReader { reader: Reader(Handle(handle)), width: width as u32, height: height as u32, ahead: None, current: None, ended: false, seconds })
    }

    /// A imagem seguinte do descodificador, em NV12 compacto (`width` × `height`, sem enchimento).
    fn next_raw(&mut self) -> Result<Option<(f64, Vec<u8>)>, String> {
        let mut out = vec![0u8; (self.width * self.height * 3 / 2) as usize];
        let mut time = 0f64;
        let mut err = ErrorSlot::new();
        // SAFETY: `out` tem o tamanho que a camada nativa preenche (largura × altura × 3/2).
        match unsafe { ffi::tm_video_reader_next(self.reader.0.0, out.as_mut_ptr(), &mut time, &mut err.0) } {
            1 => Ok(Some((time, out))),
            0 => Ok(None),
            _ => Err(fail(err.take())),
        }
    }

    /// A imagem que está no ecrã no instante `seconds` do vídeo (NV12 compacto). Pedidos por ordem crescente são
    /// rápidos; para trás, ou muito para a frente, o leitor salta primeiro. `None` se o vídeo não tem imagem aí.
    pub fn frame_at(&mut self, seconds: f64) -> Result<Option<&[u8]>, String> {
        // (para lá do fim vale a última imagem)
        let seconds = seconds.min((self.seconds - 0.05).max(0.0));
        let back = self.current.as_ref().is_some_and(|c| seconds < c.0 - 1e-3);
        let far = self.ahead.as_ref().is_some_and(|a| seconds > a.0 + 2.0);
        if self.current.is_none() || back || far {
            // (um pouco antes, para a primeira imagem lida ser a que está no ecrã nesse instante)
            self.reader.seek((seconds - 0.1).max(0.0))?;
            (self.current, self.ahead, self.ended) = (None, None, false);
        }
        loop {
            // a imagem seguinte ainda não começou: a atual é a que vale
            if self.current.is_some() && self.ahead.as_ref().is_some_and(|a| a.0 > seconds + 1e-3) {
                break;
            }
            if self.ended {
                break;
            }
            match self.ahead.take() {
                Some(next) => self.current = Some(next),
                None if self.current.is_none() => match self.next_raw()? {
                    Some(first) => self.current = Some(first),
                    None => self.ended = true,
                },
                None => {}
            }
            if !self.ended && self.ahead.is_none() {
                match self.next_raw()? {
                    Some(next) => self.ahead = Some(next),
                    None => self.ended = true,
                }
            }
        }
        Ok(self.current.as_ref().map(|c| c.1.as_slice()))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::mp4::Mp4Writer;
    use toth_core::audio::{AudioSource, video_bitrate};
    use toth_core::recording::RecordingEngine;

    /// Um vídeo de 4 s: a imagem clareia com o tempo (cinzento = 40 + 40 por segundo); no sistema toca um tom forte
    /// só no 2.º segundo, e no microfone um tom fraco o tempo todo.
    pub fn sample_video(path: &Path) -> bool {
        sample_video_with(path, &TRACK_RATES)
    }

    /// `rates`: os débitos das três faixas de áudio (as gravações da versão 0.2.0 usavam 16 000, 12 000 e 12 000).
    pub fn sample_video_with(path: &Path, rates: &[u32]) -> bool {
        let (width, height) = (320u32, 200u32);
        let Ok(writer) = Mp4Writer::create_with_rates(path, width, height, video_bitrate(width, height), rates) else { return false };
        let mut engine = RecordingEngine::new(writer, true, true);
        for i in 0..400 {
            let now = 100.0 + i as f64 / 100.0;
            if i % 3 == 0 {
                let level = (40.0 + 40.0 * (i as f64 / 100.0)) as u8;
                engine.ingest_video(&[level, level, level, 255].repeat((width * height) as usize), now);
            }
            let tone = |amp: f32| -> Vec<f32> { (0..480).flat_map(|n| [((i * 480 + n) as f32 * 0.05).sin() * amp; 2]).collect() };
            engine.ingest_audio(AudioSource::System, &tone(if (100..200).contains(&i) { 0.8 } else { 0.0 }), now);
            engine.ingest_audio(AudioSource::Microphone, &tone(0.1), now);
            engine.pump(now);
        }
        engine.finish(104.0, false).is_ok()
    }

    #[test]
    fn reads_audio_tracks_peaks_and_frames_from_any_point() {
        let path = std::env::temp_dir().join(format!("toth-teste-ler-{}.mp4", std::process::id()));
        if !sample_video(&path) {
            eprintln!("sem codificadores de vídeo neste sistema");
            return;
        }
        assert_eq!(audio_track_count(&path).unwrap(), 3);
        // as faixas vêm pela ordem do ficheiro: mistura, sistema, microfone. Na mistura ouve-se o tom fraco sempre e
        // o forte por cima no 2.º segundo
        let (mix, _) = audio_peaks(&path, 0, 10).unwrap();
        assert!(mix[5] > 10 && mix[5] < 60 && mix[14] > 200, "mistura: {:?}", &mix[..mix.len().min(24)]);
        // a faixa do sistema (a 2.ª): silêncio, depois o tom forte no 2.º segundo, depois silêncio
        let (peaks, seconds) = audio_peaks(&path, 1, 10).unwrap();
        assert!((seconds - 4.0).abs() < 0.3, "duração do áudio {seconds}");
        assert!(peaks[3] < 10 && peaks[14] > 150 && peaks[30] < 10, "ondas: {:?}", &peaks[..peaks.len().min(40)]);
        let (mic, _) = audio_peaks(&path, 2, 10).unwrap();
        assert!(mic[5] > 10 && mic[5] < 60 && mic[14] < 60 && mic[30] > 10, "microfone fraco o tempo todo, sem o som do sistema: {:?}", &mic[..mic.len().min(24)]);

        // ler um trecho a meio, depois outro antes (obriga a saltar), e para lá do fim
        let mut audio = AudioReader::open(&path, 1).unwrap();
        let loud = audio.read(72_000, 4_800).unwrap();
        assert_eq!(loud.len(), 9_600);
        assert!(loud.iter().map(|v| v.unsigned_abs()).max().unwrap() > 15_000, "a 1,5 s o tom está a tocar");
        let quiet = audio.read(24_000, 4_800).unwrap();
        assert!(quiet.iter().map(|v| v.unsigned_abs()).max().unwrap() < 1_500, "a 0,5 s é silêncio");
        let after = audio.read(48_000 * 10, 4_800).unwrap();
        assert!(after.iter().all(|v| *v == 0), "depois do fim: silêncio");
        // seguido: dois pedidos colados dão o mesmo que um só
        let mut again = AudioReader::open(&path, 1).unwrap();
        let whole = again.read(60_000, 9_600).unwrap();
        let mut parts = AudioReader::open(&path, 1).unwrap();
        let mut joined = parts.read(60_000, 4_800).unwrap();
        joined.extend(parts.read(64_800, 4_800).unwrap());
        assert_eq!(whole, joined);

        // as imagens: mais claras com o tempo, a pedir para a frente e para trás
        let mut video = VideoReader::open(&path).unwrap();
        assert_eq!((video.width, video.height), (320, 200));
        let mut luma = |t: f64| video.frame_at(t).unwrap().map(|f| f[320 * 100 + 160] as f64).unwrap();
        let (a, b, c) = (luma(0.5), luma(2.0), luma(3.5));
        assert!(a < b && b < c, "clareia: {a} {b} {c}");
        assert!((b - a - 51.0).abs() < 12.0, "1,5 s depois está ~60 níveis mais claro (51 em gama limitada): {a} {b}");
        let back = luma(0.5);
        assert!((back - a).abs() < 3.0, "voltar atrás dá a mesma imagem: {a} {back}");
        let _ = std::fs::remove_file(&path);

        // uma gravação antiga (sistema e microfone com o mesmo débito): a ordem continua a ser a do ficheiro
        let old = std::env::temp_dir().join(format!("toth-teste-ler-antigo-{}.mp4", std::process::id()));
        assert!(sample_video_with(&old, &[16_000, 12_000, 12_000]));
        let level = |track: usize| audio_peaks(&old, track, 10).unwrap().0[14];
        let (mix, system, microphone) = (level(0), level(1), level(2));
        assert!(mix > 200 && system > 150 && system < 215 && microphone < 60, "antigo: mistura {mix}, sistema {system}, microfone {microphone}");
        let _ = std::fs::remove_file(&old);
    }
    /// Um WAV de 2 s com um tom de 440 Hz, a `rate` Hz e com `channels` canais (para testar áudio importado).
    pub fn sample_wav(path: &Path, rate: u32, channels: u16) {
        let frames = rate * 2;
        let mut data = Vec::new();
        for i in 0..frames {
            let v = ((i as f64 * 440.0 * std::f64::consts::TAU / rate as f64).sin() * 12_000.0) as i16;
            for _ in 0..channels {
                data.extend_from_slice(&v.to_le_bytes());
            }
        }
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        wav.extend_from_slice(&(channels * 2).to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        std::fs::write(path, wav).unwrap();
    }

    #[test]
    fn imported_audio_of_any_rate_is_read_as_48k_stereo() {
        let path = std::env::temp_dir().join(format!("toth-teste-som-{}.wav", std::process::id()));
        sample_wav(&path, 44_100, 1);
        let mut reader = AudioReader::open(&path, 0).expect("abrir um WAV mono a 44,1 kHz");
        assert!((reader.seconds() - 2.0).abs() < 0.05, "duração {}", reader.seconds());
        let samples = reader.read(24_000, 48_000).unwrap();
        let left: Vec<i16> = samples.chunks_exact(2).map(|f| f[0]).collect();
        let crossings = left.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        assert!((crossings as i64 - 440).abs() <= 3, "um segundo do tom tem 440 ciclos: {crossings}");
        assert!(samples.chunks_exact(2).all(|f| (f[0] as i32 - f[1] as i32).abs() < 200), "o mono vai para os dois canais");
        assert!(left.iter().map(|v| v.unsigned_abs()).max().unwrap() > 10_000);
        let _ = std::fs::remove_file(&path);
    }
}