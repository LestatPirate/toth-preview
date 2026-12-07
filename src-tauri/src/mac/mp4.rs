// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O ficheiro MP4 de uma gravação no macOS (AVAssetWriter): vídeo H.264 e áudio AAC, com os codificadores do
//! sistema. Como no Windows, o áudio vai em três faixas: a mistura (a que os leitores tocam) e, para o editor, o
//! áudio do sistema e o microfone separados. A mesma interface de `mp4.rs` (Windows).

use crate::ffi::{self, ErrorSlot, Handle, c_path};
use std::path::{Path, PathBuf};
use toth_core::audio::AudioChunk;
use toth_core::recording::{RecordingSink, bgra_to_nv12};

/// Fotogramas por segundo da gravação.
pub const FPS: u32 = 30;

/// (No Windows liga o Media Foundation; aqui não há nada a ligar.)
#[allow(dead_code)]
pub fn startup() -> Result<(), String> {
    Ok(())
}

fn fail(what: String) -> String {
    format!("Não foi possível escrever o vídeo: {what}")
}

/// Abre um escritor: com `size` leva vídeo; `rates`: os débitos das faixas de áudio, em bytes por segundo.
fn open(path: &Path, size: Option<(u32, u32, u32)>, rates: &[u32]) -> Result<Handle, String> {
    let _ = std::fs::remove_file(path);
    let c = c_path(path)?;
    let bits: Vec<i32> = rates.iter().map(|r| (*r * 8) as i32).collect();
    let (width, height, bitrate) = size.unwrap_or((0, 0, 0));
    let mut err = ErrorSlot::new();
    // SAFETY: o caminho e a lista de débitos vivem durante a chamada.
    let handle = unsafe { ffi::tm_writer_open(c.as_ptr(), width as i32, height as i32, bitrate as i32, FPS as i32, bits.as_ptr(), bits.len() as i32, &mut err.0) };
    if handle.is_null() { Err(fail(err.take())) } else { Ok(Handle(handle)) }
}

fn write_audio(writer: &Handle, track: usize, samples: &[i16], frame: i64) -> Result<(), String> {
    let mut err = ErrorSlot::new();
    // SAFETY: `samples` tem `len / 2` frames estéreo e vive durante a chamada (a camada nativa copia-os).
    let ok = unsafe { ffi::tm_writer_audio(writer.0, track as i32, samples.as_ptr(), (samples.len() / 2) as i32, frame, &mut err.0) };
    if ok == 1 { Ok(()) } else { Err(fail(err.take())) }
}

fn finish(writer: Handle) -> Result<(), String> {
    let mut err = ErrorSlot::new();
    // SAFETY: o escritor é largado por esta chamada e não volta a ser usado.
    if unsafe { ffi::tm_writer_finish(writer.0, &mut err.0) } == 1 { Ok(()) } else { Err(fail(err.take())) }
}

pub struct Mp4Writer {
    path: PathBuf,
    writer: Option<Handle>,
    width: u32,
    height: u32,
    audio: usize,
    nv12: Vec<u8>,
    pcm: Vec<i16>,
}

impl Mp4Writer {
    /// Um MP4 com uma só faixa de áudio (a mistura): o que se exporta.
    pub fn create_mixed(path: &Path, width: u32, height: u32, bitrate: u32) -> Result<Self, String> {
        Self::create_with_rates(path, width, height, bitrate, &crate::mediaread::TRACK_RATES[..1])
    }

    /// Um MP4 só com imagem (um trecho invertido).
    pub fn create_video_only(path: &Path, width: u32, height: u32, bitrate: u32) -> Result<Self, String> {
        Self::create_with_rates(path, width, height, bitrate, &[])
    }

    pub fn create(path: &Path, width: u32, height: u32, bitrate: u32) -> Result<Self, String> {
        Self::create_with_rates(path, width, height, bitrate, &crate::mediaread::TRACK_RATES)
    }

    pub fn create_with_rates(path: &Path, width: u32, height: u32, bitrate: u32, rates: &[u32]) -> Result<Self, String> {
        let writer = open(path, Some((width, height, bitrate)), rates)?;
        Ok(Mp4Writer { path: path.to_path_buf(), writer: Some(writer), width, height, audio: rates.len(), nv12: Vec::new(), pcm: Vec::new() })
    }

    #[allow(dead_code)]
    pub fn audio_tracks(&self) -> usize {
        self.audio
    }

    /// Um bloco de áudio já em 16 bits (estéreo intercalado), para a primeira faixa.
    pub fn write_pcm(&mut self, samples: &[i16], frame: i64) -> Result<(), String> {
        match &self.writer {
            Some(writer) if self.audio > 0 => write_audio(writer, 0, samples, frame),
            _ => Ok(()),
        }
    }

    /// Um fotograma já em NV12.
    pub fn write_nv12(&mut self, nv12: &[u8], seconds: f64) -> Result<(), String> {
        let Some(writer) = &self.writer else { return Ok(()) };
        if nv12.len() < (self.width * self.height * 3 / 2) as usize {
            return Err(fail("fotograma com o tamanho errado".into()));
        }
        let mut err = ErrorSlot::new();
        // SAFETY: o fotograma tem pelo menos largura × altura × 3/2 bytes e vive durante a chamada.
        if unsafe { ffi::tm_writer_video(writer.0, nv12.as_ptr(), seconds, &mut err.0) } == 1 { Ok(()) } else { Err(fail(err.take())) }
    }

    pub fn close(&mut self) -> Result<(), String> {
        RecordingSink::finish(self, 0.0)
    }

    pub fn discard(&mut self) {
        RecordingSink::cancel(self)
    }
}

impl RecordingSink for Mp4Writer {
    fn video(&mut self, bgra: &[u8], seconds: f64) -> Result<(), String> {
        if self.writer.is_none() {
            return Ok(());
        }
        let (w, h) = (self.width as usize, self.height as usize);
        if bgra.len() < w * h * 4 {
            return Err(fail("fotograma com o tamanho errado".into()));
        }
        let mut nv12 = std::mem::take(&mut self.nv12);
        bgra_to_nv12(bgra, w, h, &mut nv12);
        let result = self.write_nv12(&nv12, seconds);
        self.nv12 = nv12;
        result
    }

    fn audio(&mut self, chunk: &AudioChunk) -> Result<(), String> {
        let Some(writer) = &self.writer else { return Ok(()) };
        for (track, samples) in [&chunk.mixed, &chunk.system, &chunk.microphone].into_iter().enumerate().take(self.audio) {
            self.pcm.clear();
            self.pcm.extend(samples.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16));
            write_audio(writer, track, &self.pcm, chunk.frame)?;
        }
        Ok(())
    }

    fn finish(&mut self, _end: f64) -> Result<(), String> {
        match self.writer.take() {
            Some(writer) => finish(writer),
            None => Ok(()),
        }
    }

    fn cancel(&mut self) {
        if let Some(writer) = self.writer.take() {
            // SAFETY: o escritor é largado por esta chamada e não volta a ser usado.
            unsafe { ffi::tm_writer_cancel(writer.0) };
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Drop for Mp4Writer {
    fn drop(&mut self) {
        // (um escritor largado sem fechar: não fica nada a meio no disco)
        if self.writer.is_some() {
            RecordingSink::cancel(self);
        }
    }
}

/// Um ficheiro só de áudio (AAC num M4A): o que se exporta com «Só áudio», e as narrações.
pub struct M4aWriter {
    path: PathBuf,
    writer: Option<Handle>,
}

impl M4aWriter {
    pub fn create(path: &Path) -> Result<Self, String> {
        Ok(M4aWriter { path: path.to_path_buf(), writer: Some(open(path, None, &crate::mediaread::TRACK_RATES[..1])?) })
    }

    pub fn write_pcm(&mut self, samples: &[i16], frame: i64) -> Result<(), String> {
        match &self.writer {
            Some(writer) => write_audio(writer, 0, samples, frame),
            None => Ok(()),
        }
    }

    pub fn close(&mut self) -> Result<(), String> {
        match self.writer.take() {
            Some(writer) => finish(writer),
            None => Ok(()),
        }
    }

    pub fn discard(&mut self) {
        if let Some(writer) = self.writer.take() {
            // SAFETY: o escritor é largado por esta chamada e não volta a ser usado.
            unsafe { ffi::tm_writer_cancel(writer.0) };
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Drop for M4aWriter {
    fn drop(&mut self) {
        if self.writer.is_some() {
            self.discard();
        }
    }
}

/// O que se sabe de um vídeo sem o descodificar.
#[derive(Clone, Debug, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub seconds: f64,
    pub audio_tracks: usize,
}

pub fn probe(path: &Path) -> Result<VideoInfo, String> {
    let c = c_path(path)?;
    let (mut width, mut height, mut seconds, mut audio_tracks) = (0i32, 0i32, 0f64, 0i32);
    let mut err = ErrorSlot::new();
    // SAFETY: os destinos vivem durante a chamada.
    if unsafe { ffi::tm_probe(c.as_ptr(), &mut width, &mut height, &mut seconds, &mut audio_tracks, &mut err.0) } != 1 {
        return Err(format!("Não foi possível ler o vídeo: {}", err.take()));
    }
    if width <= 0 || height <= 0 {
        return Err("Não foi possível ler o vídeo: o ficheiro não tem imagem".into());
    }
    Ok(VideoInfo { width: width as u32, height: height as u32, seconds, audio_tracks: audio_tracks as usize })
}

/// A imagem do instante `seconds`, só a luz (um byte por píxel): para diagnóstico.
#[allow(dead_code)]
pub fn luma_frame(path: &Path, seconds: f64) -> Result<(u32, u32, Vec<u8>), String> {
    let mut reader = crate::mediaread::VideoReader::open(path)?;
    let (width, height) = (reader.width, reader.height);
    let frame = reader.frame_at(seconds)?.ok_or("Não foi possível ler o vídeo: sem imagem nesse instante")?;
    Ok((width, height, frame[..(width * height) as usize].to_vec()))
}
