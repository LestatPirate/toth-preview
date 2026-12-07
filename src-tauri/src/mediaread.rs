// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Ler vídeos no Windows (Media Foundation), para o editor de vídeo: o áudio de cada faixa em amostras (estéreo a
//! 48 kHz, 16 bits) e as imagens do vídeo uma a uma, a partir de qualquer instante.
//!
//! Cada leitor tem de ser criado e usado na mesma linha de execução.

use crate::mp4::startup;
use std::path::Path;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::core::{GUID, HSTRING};

const HNS: f64 = 10_000_000.0;
const ALL_STREAMS: u32 = 0xFFFF_FFFE;
pub const SAMPLE_RATE: u32 = 48_000;

fn fail(e: windows::core::Error) -> String {
    format!("Não foi possível ler o vídeo: {e}")
}

fn open(path: &Path) -> Result<IMFSourceReader, String> {
    startup()?;
    unsafe { MFCreateSourceReaderFromURL(&HSTRING::from(path), None) }.map_err(fail)
}

/// Os débitos (bytes por segundo) com que o Toth grava as três faixas de áudio: a mistura, o sistema e o
/// microfone. São diferentes de propósito, para se saber qual é qual ao ler o ficheiro.
pub const TRACK_RATES: [u32; 3] = [16_000, 20_000, 12_000];

/// Os números (do leitor) das faixas de um certo tipo (vídeo ou áudio), pela ordem em que estão no ficheiro.
///
/// O leitor do Windows não as numera por essa ordem (dá-as ao contrário) nem diz o número que têm no ficheiro. Por
/// isso: as três faixas de áudio de uma gravação do Toth reconhecem-se pelo débito; nos outros ficheiros (gravações
/// antigas, vídeos do Mac) usa-se a ordem do leitor invertida.
fn streams_of(reader: &IMFSourceReader, major: &GUID) -> Vec<u32> {
    let mut found: Vec<(u32, u32)> = Vec::new();
    for stream in 0.. {
        let Ok(kind) = (unsafe { reader.GetNativeMediaType(stream, 0) }) else { break };
        if unsafe { kind.GetGUID(&MF_MT_MAJOR_TYPE) }.is_ok_and(|m| m == *major) {
            found.push((stream, unsafe { kind.GetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND) }.unwrap_or(0)));
        }
    }
    let by_rate: Vec<u32> = TRACK_RATES.iter().filter_map(|rate| found.iter().find(|f| f.1 == *rate).map(|f| f.0)).collect();
    if found.len() == 3 && by_rate.len() == 3 {
        return by_rate;
    }
    found.iter().rev().map(|f| f.0).collect()
}
fn select_only(reader: &IMFSourceReader, stream: u32) -> Result<(), String> {
    unsafe {
        reader.SetStreamSelection(ALL_STREAMS, false).map_err(fail)?;
        reader.SetStreamSelection(stream, true).map_err(fail)
    }
}

fn seek(reader: &IMFSourceReader, seconds: f64) -> Result<(), String> {
    let position = PROPVARIANT::from((seconds.max(0.0) * HNS) as i64);
    unsafe { reader.SetCurrentPosition(&GUID::zeroed(), &position) }.map_err(fail)
}

/// A duração do ficheiro, em segundos.
fn duration(reader: &IMFSourceReader) -> f64 {
    unsafe { reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION) }.ok().and_then(|d| u64::try_from(&d).ok()).map(|d| d as f64 / HNS).unwrap_or(0.0)
}

/// Uma amostra lida: a hora e os bytes. `None` no fim do ficheiro.
fn read(reader: &IMFSourceReader, stream: u32) -> Result<Option<(f64, Vec<u8>)>, String> {
    // (o leitor pode devolver «nada ainda» várias vezes seguidas enquanto o descodificador arranca)
    for _ in 0..2000 {
        let (mut flags, mut time, mut sample) = (0u32, 0i64, None);
        unsafe { reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut sample)) }.map_err(fail)?;
        if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
            return Ok(None);
        }
        let Some(sample) = sample else { continue };
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().map_err(fail)?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut data, None, Some(&mut length)).map_err(fail)?;
            let bytes = std::slice::from_raw_parts(data, length as usize).to_vec();
            let _ = buffer.Unlock();
            return Ok(Some((time as f64 / HNS, bytes)));
        }
    }
    Err("Não foi possível ler o vídeo: o descodificador não respondeu.".into())
}

/// Quantas faixas de áudio o ficheiro tem.
pub fn audio_track_count(path: &Path) -> Result<usize, String> {
    Ok(streams_of(&open(path)?, &MFMediaType_Audio).len())
}

/// O áudio de uma faixa do ficheiro, lido em sequência a partir de qualquer instante.
pub struct AudioReader {
    reader: IMFSourceReader,
    stream: u32,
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
        let reader = open(path)?;
        let stream = *streams_of(&reader, &MFMediaType_Audio).get(track).ok_or("Não foi possível ler o vídeo: não tem essa faixa de áudio.")?;
        select_only(&reader, stream)?;
        unsafe {
            let wanted = MFCreateMediaType().map_err(fail)?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio).map_err(fail)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFAudioFormat_PCM).map_err(fail)?;
            wanted.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16).map_err(fail)?;
            wanted.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, SAMPLE_RATE).map_err(fail)?;
            wanted.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2).map_err(fail)?;
            reader.SetCurrentMediaType(stream, None, &wanted).map_err(|e| format!("Não foi possível ler o áudio deste vídeo (só áudio estéreo a 48 kHz, por agora): {e}"))?;
        }
        let end = (duration(&reader) * SAMPLE_RATE as f64) as i64;
        Ok(AudioReader { reader, stream, pending: Vec::new(), position: 0, ended: false, end })
    }

    /// A duração do ficheiro, em segundos.
    pub fn seconds(&self) -> f64 {
        self.end as f64 / SAMPLE_RATE as f64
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
            seek(&self.reader, (start as f64 / SAMPLE_RATE as f64 - 0.1).max(0.0))?;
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
            }
            if self.ended {
                // o pedido começa depois do fim (ou num buraco): silêncio
                self.position = start + frames as i64;
                self.pending.clear();
                return Ok(out);
            }
            match read(&self.reader, self.stream)? {
                Some((time, bytes)) => {
                    let at = (time * SAMPLE_RATE as f64).round() as i64;
                    if self.position < 0 || self.pending.is_empty() {
                        self.position = at;
                    }
                    self.pending.extend(bytes.chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]])));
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
    let window = (SAMPLE_RATE / per_second.max(1)) as usize;
    let mut peaks = Vec::new();
    let (mut peak, mut count, mut frames) = (0u16, 0usize, 0u64);
    seek(&reader.reader, 0.0)?;
    while let Some((_, bytes)) = read(&reader.reader, reader.stream)? {
        for frame in bytes.chunks_exact(4) {
            let level = i16::from_le_bytes([frame[0], frame[1]]).unsigned_abs().max(i16::from_le_bytes([frame[2], frame[3]]).unsigned_abs());
            peak = peak.max(level);
            count += 1;
            frames += 1;
            if count == window {
                peaks.push((peak >> 7).min(255) as u8);
                (peak, count) = (0, 0);
            }
        }
    }
    reader.ended = true;
    if count > 0 {
        peaks.push((peak >> 7).min(255) as u8);
    }
    Ok((peaks, frames as f64 / SAMPLE_RATE as f64))
}

/// As imagens do vídeo, em NV12, lidas em sequência a partir de qualquer instante.
pub struct VideoReader {
    reader: IMFSourceReader,
    stream: u32,
    pub width: u32,
    pub height: u32,
    /// Bytes por linha no que o descodificador entrega, e quantas linhas o plano Y ocupa lá.
    stride: usize,
    rows: usize,
    /// A imagem lida a seguir à última devolvida (para saber até quando a última vale).
    ahead: Option<(f64, Vec<u8>)>,
    current: Option<(f64, Vec<u8>)>,
    ended: bool,
    /// Duração do ficheiro, em segundos.
    pub seconds: f64,
}

impl VideoReader {
    pub fn open(path: &Path) -> Result<Self, String> {
        let reader = open(path)?;
        let stream = *streams_of(&reader, &MFMediaType_Video).first().ok_or("Não foi possível ler o vídeo: o ficheiro não tem imagem")?;
        select_only(&reader, stream)?;
        unsafe {
            let wanted = MFCreateMediaType().map_err(fail)?;
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(fail)?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(fail)?;
            reader.SetCurrentMediaType(stream, None, &wanted).map_err(fail)?;
            let current = reader.GetCurrentMediaType(stream).map_err(fail)?;
            let packed = current.GetUINT64(&MF_MT_FRAME_SIZE).map_err(fail)?;
            let (width, height) = ((packed >> 32) as u32, packed as u32);
            let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32 as usize).unwrap_or(width as usize).max(width as usize);
            let seconds = duration(&reader);
            Ok(VideoReader { reader, stream, width, height, stride, rows: height as usize, ahead: None, current: None, ended: false, seconds })
        }
    }

    /// Uma imagem do descodificador, arrumada em NV12 compacto (`width` × `height`, sem enchimento).
    fn next_raw(&mut self) -> Result<Option<(f64, Vec<u8>)>, String> {
        let Some((time, bytes)) = read(&self.reader, self.stream)? else { return Ok(None) };
        let (w, h) = (self.width as usize, self.height as usize);
        // o descodificador pode alinhar a altura (por exemplo 600 → 608): o plano das cores começa depois dessas linhas
        if bytes.len() >= self.stride * 3 / 2 {
            let total_rows = bytes.len() * 2 / (self.stride * 3);
            self.rows = total_rows.max(h);
        }
        let mut out = vec![0u8; w * h * 3 / 2];
        for row in 0..h {
            let from = row * self.stride;
            if from + w <= bytes.len() {
                out[row * w..(row + 1) * w].copy_from_slice(&bytes[from..from + w]);
            }
        }
        for row in 0..h / 2 {
            let from = (self.rows + row) * self.stride;
            if from + w <= bytes.len() {
                out[w * h + row * w..w * h + (row + 1) * w].copy_from_slice(&bytes[from..from + w]);
            } else {
                out[w * h + row * w..w * h + (row + 1) * w].fill(128);
            }
        }
        Ok(Some((time, out)))
    }

    /// A imagem que está no ecrã no instante `seconds` do vídeo (NV12 compacto). Pedidos por ordem crescente são
    /// rápidos; para trás, ou muito para a frente, o leitor salta primeiro. `None` se o vídeo não tem imagem aí.
    pub fn frame_at(&mut self, seconds: f64) -> Result<Option<&[u8]>, String> {
        // (para lá do fim vale a última imagem)
        let seconds = seconds.min((self.seconds - 0.05).max(0.0));
        let back = self.current.as_ref().is_some_and(|c| seconds < c.0 - 1e-3);
        let far = self.ahead.as_ref().is_some_and(|a| seconds > a.0 + 2.0);
        if self.current.is_none() || back || far {
            seek(&self.reader, seconds)?;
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
        if startup().is_err() {
            return;
        }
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