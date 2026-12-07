// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O ficheiro MP4 de uma gravação no Windows (Media Foundation): vídeo H.264 e áudio AAC, com os codificadores do
//! próprio sistema. Como no Mac, o áudio vai em três faixas: a mistura (a que os leitores tocam) e, para o editor, o
//! áudio do sistema e o microfone separados. Se o sistema não aceitar as três, fica só a mistura.
//!
//! O escritor tem de ser criado e usado sempre na mesma linha de execução.

use std::path::{Path, PathBuf};
use toth_core::audio::AudioChunk;
use toth_core::recording::{RecordingSink, bgra_to_nv12};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{GUID, HSTRING};

/// Fotogramas por segundo da gravação.
pub const FPS: u32 = 30;
const HNS: f64 = 10_000_000.0;

fn fail(what: &str) -> impl Fn(windows::core::Error) -> String + '_ {
    move |e| format!("Não foi possível escrever o vídeo: {what} ({e})")
}

/// Liga o Media Foundation nesta linha de execução (pode chamar-se várias vezes).
pub fn startup() -> Result<(), String> {
    unsafe {
        // (a linha pode já estar iniciada de outra forma: esse erro não interessa)
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("O Windows não tem o suporte de vídeo (Media Foundation) disponível: {e}"))
    }
}

fn pack(high: u32, low: u32) -> u64 {
    ((high as u64) << 32) | low as u64
}

unsafe fn audio_type(subtype: &GUID, bytes_per_second: u32) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48_000)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
        t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, bytes_per_second)?;
        if *subtype == MFAudioFormat_PCM {
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 4)?;
            t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        } else {
            t.SetUINT32(&MF_MT_AAC_PAYLOAD_TYPE, 0)?;
        }
        Ok(t)
    }
}

unsafe fn video_type(subtype: &GUID, width: u32, height: u32) -> windows::core::Result<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pack(FPS, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        // cores BT.709 em gama limitada, como `bgra_to_nv12` as produz
        t.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
        t.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
        Ok(t)
    }
}

unsafe fn sample(data: &[u8], time: i64, duration: i64) -> windows::core::Result<IMFSample> {
    unsafe {
        let buffer = MFCreateMemoryBuffer(data.len() as u32)?;
        let mut target = std::ptr::null_mut();
        buffer.Lock(&mut target, None, None)?;
        std::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
        buffer.Unlock()?;
        buffer.SetCurrentLength(data.len() as u32)?;
        let s = MFCreateSample()?;
        s.AddBuffer(&buffer)?;
        s.SetSampleTime(time)?;
        s.SetSampleDuration(duration)?;
        Ok(s)
    }
}

pub struct Mp4Writer {
    path: PathBuf,
    writer: Option<IMFSinkWriter>,
    width: u32,
    height: u32,
    video: u32,
    /// Faixas de áudio: a mistura e, se o sistema as aceitou, o sistema e o microfone.
    audio: Vec<u32>,
    nv12: Vec<u8>,
    pcm: Vec<u8>,
}

impl Mp4Writer {
    /// Um ficheiro com uma só faixa de áudio (a mistura): para guardar um vídeo editado.
    pub fn create_mixed(path: &Path, width: u32, height: u32, bitrate: u32) -> Result<Self, String> {
        startup()?;
        let _ = std::fs::remove_file(path);
        Self::open(path, width, height, bitrate, &crate::mediaread::TRACK_RATES[..1])
    }

    /// Um ficheiro só com imagem, sem som: para os trechos de vídeo invertidos.
    pub fn create_video_only(path: &Path, width: u32, height: u32, bitrate: u32) -> Result<Self, String> {
        startup()?;
        let _ = std::fs::remove_file(path);
        Self::open(path, width, height, bitrate, &[])
    }

    /// `width` e `height` pares (ver `toth_core::audio::video_size`).
    pub fn create(path: &Path, width: u32, height: u32, bitrate: u32) -> Result<Self, String> {
        Self::create_with_rates(path, width, height, bitrate, &crate::mediaread::TRACK_RATES)
    }

    /// Com os débitos (bytes por segundo) de cada faixa de áudio: a mistura, o sistema e o microfone.
    pub fn create_with_rates(path: &Path, width: u32, height: u32, bitrate: u32, rates: &[u32]) -> Result<Self, String> {
        startup()?;
        let _ = std::fs::remove_file(path);
        match Self::open(path, width, height, bitrate, rates) {
            Ok(w) => Ok(w),
            Err(_) => {
                // sem as faixas separadas (há sistemas que só aceitam uma faixa de áudio por ficheiro)
                let _ = std::fs::remove_file(path);
                Self::open(path, width, height, bitrate, &rates[..1])
            }
        }
    }

    fn open(path: &Path, width: u32, height: u32, bitrate: u32, rates: &[u32]) -> Result<Self, String> {
        unsafe {
            let mut attributes = None;
            MFCreateAttributes(&mut attributes, 4).map_err(fail("atributos"))?;
            let attributes = attributes.ok_or("Não foi possível escrever o vídeo: atributos")?;
            attributes.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1).map_err(fail("atributos"))?;
            // (gravação em tempo real: o escritor não deve travar quem lhe entrega os fotogramas)
            attributes.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1).map_err(fail("atributos"))?;
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &attributes).map_err(fail("criar o ficheiro"))?;

            let output = video_type(&MFVideoFormat_H264, width, height).map_err(fail("formato do vídeo"))?;
            output.SetUINT32(&MF_MT_AVG_BITRATE, bitrate).map_err(fail("formato do vídeo"))?;
            output.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32).map_err(fail("formato do vídeo"))?;
            let video = writer.AddStream(&output).map_err(fail("faixa de vídeo"))?;
            let input = video_type(&MFVideoFormat_NV12, width, height).map_err(fail("formato do vídeo"))?;
            writer.SetInputMediaType(video, &input, None).map_err(fail("o codificador H.264 não aceitou este tamanho"))?;

            let mut audio = Vec::new();
            // (a mistura a 128 kbit/s, o sistema a 160 e o microfone a 96: ver `mediaread::TRACK_RATES`)
            for &rate in rates {
                let stream = writer.AddStream(&audio_type(&MFAudioFormat_AAC, rate).map_err(fail("formato do áudio"))?).map_err(fail("faixa de áudio"))?;
                writer.SetInputMediaType(stream, &audio_type(&MFAudioFormat_PCM, 192_000).map_err(fail("formato do áudio"))?, None).map_err(fail("o codificador AAC não aceitou o áudio"))?;
                audio.push(stream);
            }
            writer.BeginWriting().map_err(fail("começar a escrever"))?;
            Ok(Mp4Writer { path: path.to_path_buf(), writer: Some(writer), width, height, video, audio, nv12: Vec::new(), pcm: Vec::new() })
        }
    }

    /// Quantas faixas de áudio o ficheiro tem (3 com as separadas, 1 só com a mistura).
    #[allow(dead_code)]
    pub fn audio_tracks(&self) -> usize {
        self.audio.len()
    }

    fn write_audio(&mut self, stream: u32, samples: &[f32], frame: i64) -> Result<(), String> {
        self.pcm.clear();
        self.pcm.extend(samples.iter().flat_map(|v| ((v.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes()));
        self.write_pcm_bytes(stream, samples.len() / 2, frame)
    }

    /// Escreve o que está em `self.pcm` (16 bits, estéreo) na faixa `stream`, a começar no frame `frame`.
    fn write_pcm_bytes(&mut self, stream: u32, frames: usize, frame: i64) -> Result<(), String> {
        let Some(writer) = &self.writer else { return Ok(()) };
        let time = (frame as f64 * HNS / 48_000.0).round() as i64;
        let duration = (frames as f64 * HNS / 48_000.0).round() as i64;
        unsafe {
            let s = sample(&self.pcm, time, duration).map_err(fail("áudio"))?;
            writer.WriteSample(stream, &s).map_err(fail("áudio"))
        }
    }

    /// Áudio já em 16 bits (estéreo intercalado a 48 kHz) para a primeira faixa, a começar no frame `frame`.
    pub fn write_pcm(&mut self, samples: &[i16], frame: i64) -> Result<(), String> {
        let Some(&stream) = self.audio.first() else { return Ok(()) };
        self.pcm.clear();
        self.pcm.extend(samples.iter().flat_map(|v| v.to_le_bytes()));
        self.write_pcm_bytes(stream, samples.len() / 2, frame)
    }

    /// Uma imagem já em NV12 compacto (`width` × `height`), no instante `seconds`.
    pub fn write_nv12(&mut self, nv12: &[u8], seconds: f64) -> Result<(), String> {
        let Some(writer) = &self.writer else { return Ok(()) };
        if nv12.len() < (self.width * self.height * 3 / 2) as usize {
            return Err("Não foi possível escrever o vídeo: fotograma com o tamanho errado".into());
        }
        unsafe {
            let s = sample(nv12, (seconds * HNS).round() as i64, (HNS / FPS as f64) as i64).map_err(fail("vídeo"))?;
            writer.WriteSample(self.video, &s).map_err(fail("vídeo"))
        }
    }

    /// Fecha o ficheiro.
    pub fn close(&mut self) -> Result<(), String> {
        RecordingSink::finish(self, 0.0)
    }

    /// Desiste do ficheiro e apaga-o.
    pub fn discard(&mut self) {
        RecordingSink::cancel(self)
    }
}

impl RecordingSink for Mp4Writer {
    fn video(&mut self, bgra: &[u8], seconds: f64) -> Result<(), String> {
        let Some(writer) = &self.writer else { return Ok(()) };
        let (w, h) = (self.width as usize, self.height as usize);
        if bgra.len() < w * h * 4 {
            return Err("Não foi possível escrever o vídeo: fotograma com o tamanho errado".into());
        }
        bgra_to_nv12(bgra, w, h, &mut self.nv12);
        unsafe {
            let s = sample(&self.nv12, (seconds * HNS).round() as i64, (HNS / FPS as f64) as i64).map_err(fail("vídeo"))?;
            writer.WriteSample(self.video, &s).map_err(fail("vídeo"))
        }
    }

    fn audio(&mut self, chunk: &AudioChunk) -> Result<(), String> {
        let streams = self.audio.clone();
        for (stream, samples) in streams.into_iter().zip([&chunk.mixed, &chunk.system, &chunk.microphone]) {
            self.write_audio(stream, samples, chunk.frame)?;
        }
        Ok(())
    }

    fn finish(&mut self, _end: f64) -> Result<(), String> {
        match self.writer.take() {
            Some(writer) => unsafe { writer.Finalize().map_err(fail("fechar o ficheiro")) },
            None => Ok(()),
        }
    }

    fn cancel(&mut self) {
        self.writer = None;
        let _ = std::fs::remove_file(&self.path);
    }
}

/// Um ficheiro só com áudio (M4A: AAC a 128 kbit/s).
pub struct M4aWriter {
    path: PathBuf,
    writer: Option<IMFSinkWriter>,
    stream: u32,
    pcm: Vec<u8>,
}

impl M4aWriter {
    pub fn create(path: &Path) -> Result<Self, String> {
        startup()?;
        let _ = std::fs::remove_file(path);
        unsafe {
            let writer = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, None).map_err(fail("criar o ficheiro"))?;
            let stream = writer.AddStream(&audio_type(&MFAudioFormat_AAC, 16_000).map_err(fail("formato do áudio"))?).map_err(fail("faixa de áudio"))?;
            writer.SetInputMediaType(stream, &audio_type(&MFAudioFormat_PCM, 192_000).map_err(fail("formato do áudio"))?, None).map_err(fail("o codificador AAC não aceitou o áudio"))?;
            writer.BeginWriting().map_err(fail("começar a escrever"))?;
            Ok(M4aWriter { path: path.to_path_buf(), writer: Some(writer), stream, pcm: Vec::new() })
        }
    }

    pub fn write_pcm(&mut self, samples: &[i16], frame: i64) -> Result<(), String> {
        let Some(writer) = &self.writer else { return Ok(()) };
        self.pcm.clear();
        self.pcm.extend(samples.iter().flat_map(|v| v.to_le_bytes()));
        let time = (frame as f64 * HNS / 48_000.0).round() as i64;
        let duration = ((samples.len() / 2) as f64 * HNS / 48_000.0).round() as i64;
        unsafe {
            let s = sample(&self.pcm, time, duration).map_err(fail("áudio"))?;
            writer.WriteSample(self.stream, &s).map_err(fail("áudio"))
        }
    }

    pub fn close(&mut self) -> Result<(), String> {
        match self.writer.take() {
            Some(writer) => unsafe { writer.Finalize().map_err(fail("fechar o ficheiro")) },
            None => Ok(()),
        }
    }

    pub fn discard(&mut self) {
        self.writer = None;
        let _ = std::fs::remove_file(&self.path);
    }
}

/// O que um ficheiro de vídeo tem (para a biblioteca, o leitor e os testes).
#[derive(Clone, Debug, PartialEq)]
pub struct VideoInfo {
    pub width: u32,
    pub height: u32,
    pub seconds: f64,
    pub audio_tracks: usize,
}

pub fn probe(path: &Path) -> Result<VideoInfo, String> {
    startup()?;
    let fail = |e: windows::core::Error| format!("Não foi possível ler o vídeo: {e}");
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None).map_err(fail)?;
        let (mut size, mut audio_tracks) = (None, 0);
        for stream in 0.. {
            let Ok(kind) = reader.GetNativeMediaType(stream, 0) else { break };
            let major = kind.GetGUID(&MF_MT_MAJOR_TYPE).map_err(fail)?;
            if major == MFMediaType_Video && size.is_none() {
                let packed = kind.GetUINT64(&MF_MT_FRAME_SIZE).map_err(fail)?;
                size = Some(((packed >> 32) as u32, packed as u32));
            } else if major == MFMediaType_Audio {
                audio_tracks += 1;
            }
        }
        let (width, height) = size.ok_or("Não foi possível ler o vídeo: o ficheiro não tem imagem")?;
        let duration = reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).map_err(fail)?;
        let seconds = u64::try_from(&duration).map_err(fail)? as f64 / HNS;
        Ok(VideoInfo { width, height, seconds, audio_tracks })
    }
}

/// O brilho (plano Y) do primeiro fotograma a partir de `seconds`: `(largura, altura, píxeis)`. Para os testes e
/// para as miniaturas.
pub fn luma_frame(path: &Path, seconds: f64) -> Result<(u32, u32, Vec<u8>), String> {
    startup()?;
    let fail = |e: windows::core::Error| format!("Não foi possível ler o vídeo: {e}");
    unsafe {
        let reader = MFCreateSourceReaderFromURL(&HSTRING::from(path), None).map_err(fail)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let wanted = MFCreateMediaType().map_err(fail)?;
        wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(fail)?;
        wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(fail)?;
        reader.SetCurrentMediaType(stream, None, &wanted).map_err(fail)?;
        let current = reader.GetCurrentMediaType(stream).map_err(fail)?;
        let packed = current.GetUINT64(&MF_MT_FRAME_SIZE).map_err(fail)?;
        let (width, height) = ((packed >> 32) as u32, packed as u32);
        // (o descodificador pode alinhar as linhas a mais do que a largura)
        let stride = current.GetUINT32(&MF_MT_DEFAULT_STRIDE).map(|s| s as i32 as usize).unwrap_or(width as usize).max(width as usize);
        for _ in 0..600 {
            let (mut flags, mut time, mut frame) = (0u32, 0i64, None);
            reader.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut frame)).map_err(fail)?;
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                break;
            }
            let Some(frame) = frame else { continue };
            if (time as f64) / HNS + 1e-3 < seconds {
                continue;
            }
            let buffer = frame.ConvertToContiguousBuffer().map_err(fail)?;
            let (mut data, mut length) = (std::ptr::null_mut(), 0u32);
            buffer.Lock(&mut data, None, Some(&mut length)).map_err(fail)?;
            let bytes = std::slice::from_raw_parts(data, length as usize);
            let mut luma = Vec::with_capacity((width * height) as usize);
            for row in 0..height as usize {
                let from = row * stride;
                if from + width as usize <= bytes.len() {
                    luma.extend_from_slice(&bytes[from..from + width as usize]);
                }
            }
            let _ = buffer.Unlock();
            return Ok((width, height, luma));
        }
        Err("Não foi possível ler o vídeo: não tem fotogramas nesse instante".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use toth_core::audio::{AudioSource, video_bitrate};
    use toth_core::recording::RecordingEngine;

    /// Metade de cima branca, metade de baixo preta, com uma coluna cinzenta à esquerda.
    fn picture(width: usize, height: usize) -> Vec<u8> {
        let mut bgra = vec![0u8; width * height * 4];
        for y in 0..height {
            for x in 0..width {
                let v = if x < width / 8 { 128 } else if y < height / 2 { 255 } else { 0 };
                bgra[(y * width + x) * 4..(y * width + x) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        bgra
    }

    #[test]
    fn records_a_playable_mp4_with_the_right_duration_picture_and_tracks() {
        let path = std::env::temp_dir().join(format!("toth-teste-mp4-{}.mp4", std::process::id()));
        let (width, height) = (320u32, 240u32);
        let writer = match Mp4Writer::create(&path, width, height, video_bitrate(width, height)) {
            Ok(w) => w,
            Err(e) => {
                // (máquinas sem os codificadores do Windows, como alguns servidores: nada a testar)
                eprintln!("sem codificadores de vídeo neste sistema: {e}");
                return;
            }
        };
        let tracks = writer.audio_tracks();
        let mut engine = RecordingEngine::new(writer, true, true);
        let frame = picture(width as usize, height as usize);
        // 3 s: 30 fotogramas por segundo, áudio em blocos de 10 ms; 1 s de pausa a meio que não conta
        for i in 0..400 {
            let now = 500.0 + i as f64 / 100.0;
            if i == 150 {
                engine.pause(now);
            }
            if i == 250 {
                engine.resume(now);
            }
            if i % 3 == 0 {
                engine.ingest_video(&frame, now);
            }
            let tone: Vec<f32> = (0..480).flat_map(|n| [(n as f32 * 0.06).sin() * 0.3; 2]).collect();
            engine.ingest_audio(AudioSource::System, &tone, now);
            engine.ingest_audio(AudioSource::Microphone, &tone, now);
            engine.pump(now);
        }
        let end = engine.finish(504.0, false).expect("fechar o ficheiro");
        assert!((end - 3.0).abs() < 0.05, "duração gravada {end}");
        assert_eq!(engine.failure(), None);

        let info = probe(&path).expect("ler o ficheiro");
        assert_eq!((info.width, info.height), (width, height));
        assert!((info.seconds - 3.0).abs() < 0.2, "duração do ficheiro {}", info.seconds);
        assert_eq!(info.audio_tracks, tracks);
        assert!(tracks == 3 || tracks == 1);
        eprintln!("faixas de áudio no ficheiro: {tracks}");

        let (w, h, luma) = luma_frame(&path, 1.0).expect("descodificar um fotograma");
        assert_eq!((w, h), (width, height));
        let at = |x: u32, y: u32| luma[(y * w + x) as usize] as i32;
        assert!(at(200, 40) > 200, "em cima é branco: {}", at(200, 40));
        assert!(at(200, 200) < 50, "em baixo é preto (a imagem não ficou de pernas para o ar): {}", at(200, 200));
        assert!((at(10, 60) - 126).abs() < 25, "a coluna cinzenta está à esquerda: {}", at(10, 60));
        let _ = std::fs::remove_file(&path);
    }
}
