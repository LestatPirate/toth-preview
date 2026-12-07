// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Guardar um vídeo editado (Windows): percorre a linha de tempo do princípio ao fim, vai buscar a cada clipe as
//! imagens e o som da sua média (o vídeo original, música importada, narração, trechos invertidos) e escreve um
//! ficheiro novo: MP4 (H.264 e o áudio misturado numa só faixa), GIF animado (10 imagens/s, até 640 px de largura) ou
//! só o áudio (M4A). Um trecho a outra velocidade leva o som esticado sem mudar de tom. O original nunca é alterado.
//!
//! Também cria os ficheiros dos trechos invertidos.

use crate::mediaread::{AudioReader, SAMPLE_RATE, VideoReader, audio_track_count};
use crate::mp4::{FPS, M4aWriter, Mp4Writer};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use toth_core::audio::video_bitrate;
use toth_core::recording::nv12_to_rgba;
use toth_core::timeline::{Clip, EditTimeline, EditTrack};
use toth_core::videoedit::{VideoOverlay, canvas_size, clip_gain, time_stretch};
use toth_core::videofx::{self, Layer, Veil};
use toth_core::Uuid;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Format {
    Mp4,
    Gif,
    Audio,
}

const RATE: f64 = SAMPLE_RATE as f64;
/// Imagens por segundo e largura máxima do GIF (como no Mac).
const GIF_FPS: u32 = 10;
const GIF_WIDTH: u32 = 640;
const CANCELLED: &str = "cancelado";

/// O que há para guardar.
pub struct Plan<'a> {
    /// O vídeo original (a média 0).
    pub source: &'a Path,
    pub timeline: &'a EditTimeline,
    /// As linhas que entram (as do olho ligado).
    pub enabled: &'a [EditTrack],
    /// O ficheiro de uma média acrescentada (música, narração, trecho invertido).
    pub media: &'a dyn Fn(i64) -> Option<PathBuf>,
    /// O volume de uma linha (1 = 100 %) e o fade dos seus clipes, em segundos.
    pub volume: &'a dyn Fn(EditTrack) -> f64,
    pub fade: &'a dyn Fn(EditTrack) -> f64,
    /// A tela: o tamanho com que o vídeo sai (`None`: o natural) e a rotação, em graus.
    pub output: Option<(f64, f64)>,
    pub rotation: f64,
    /// As anotações sobre o vídeo, pela ordem em que se desenham, e o desenho de cada uma: uma camada pintada pela
    /// interface, ou uma zona a pixelizar ou desfocar.
    pub overlays: &'a [VideoOverlay],
    pub layers: &'a HashMap<Uuid, Layer>,
    pub veils: &'a HashMap<Uuid, Veil>,
}

/// A faixa de áudio do ficheiro original que corresponde a uma linha: nas gravações do Toth a primeira é a mistura,
/// e seguem-se o sistema e o microfone; um vídeo com uma só faixa tem-na na linha «sistema».
pub fn audio_track_of(lane: EditTrack, tracks_in_file: usize) -> Option<usize> {
    match (lane, tracks_in_file) {
        (EditTrack::System, 3..) => Some(1),
        (EditTrack::Microphone, 3..) => Some(2),
        (EditTrack::System, 1..) => Some(0),
        _ => None,
    }
}

/// O som de uma linha: os seus clipes e um leitor por cada média que eles usam.
struct LaneAudio {
    track: EditTrack,
    clips: Vec<Clip>,
    readers: HashMap<i64, AudioReader>,
    volume: f64,
    fade: f64,
    /// O som já esticado do clipe (a outra velocidade) que se está a atravessar: `(índice do clipe, amostras)`.
    stretched: Option<(usize, Vec<i16>)>,
}

/// O som de todas as linhas somado, para os `frames` frames a partir de `start` (frames da linha de tempo).
fn mix(lanes: &mut [LaneAudio], start: i64, frames: usize) -> Result<Vec<i16>, String> {
    let mut sum = vec![0f32; frames * 2];
    for lane in lanes.iter_mut() {
        for (index, clip) in lane.clips.iter().enumerate() {
            let (clip_start, clip_end) = ((clip.at * RATE).round() as i64, (clip.end() * RATE).round() as i64);
            let (a, b) = (clip_start.max(start), clip_end.min(start + frames as i64));
            if b <= a {
                continue;
            }
            let Some(reader) = lane.readers.get_mut(&clip.media) else { continue };
            let count = (b - a) as usize;
            let data = if (clip.rate - 1.0).abs() < 1e-9 {
                reader.read((clip.src.start * RATE).round() as i64 + (a - clip_start), count)?
            } else {
                // a outra velocidade: o som do clipe inteiro é esticado de uma vez (sem mudar de tom) e depois
                // vai-se buscar o bocado pedido
                if lane.stretched.as_ref().is_none_or(|s| s.0 != index) {
                    let whole = reader.read((clip.src.start * RATE).round() as i64, (clip.src.length() * RATE).round() as usize)?;
                    lane.stretched = Some((index, time_stretch(&whole, clip.rate)));
                }
                let stretched = &lane.stretched.as_ref().unwrap().1;
                let from = ((a - clip_start) as usize * 2).min(stretched.len());
                let mut part = stretched[from..(from + count * 2).min(stretched.len())].to_vec();
                part.resize(count * 2, 0);
                part
            };
            let target = &mut sum[(a - start) as usize * 2..(a - start) as usize * 2 + count * 2];
            let plain = lane.fade <= 0.0;
            for (i, (t, s)) in target.chunks_exact_mut(2).zip(data.chunks_exact(2)).enumerate() {
                let gain = if plain { lane.volume } else { clip_gain(lane.volume, lane.fade, clip, (a + i as i64) as f64 / RATE) } as f32;
                t[0] += s[0] as f32 * gain;
                t[1] += s[1] as f32 * gain;
            }
        }
        let _ = lane.track;
    }
    Ok(sum.into_iter().map(|v| v.clamp(i16::MIN as f32, i16::MAX as f32) as i16).collect())
}

fn audio_lanes(plan: &Plan) -> Result<Vec<LaneAudio>, String> {
    let tracks_in_file = audio_track_count(plan.source)?;
    let mut lanes = Vec::new();
    for lane in plan.timeline.lanes().iter().filter(|l| plan.enabled.contains(&l.track) && l.track != EditTrack::Video) {
        let mut readers = HashMap::new();
        for clip in &lane.clips {
            if readers.contains_key(&clip.media) {
                continue;
            }
            // a média 0 é o vídeo original (cada linha tem lá a sua faixa); as outras são ficheiros só com esse som
            let reader = if clip.media == 0 {
                audio_track_of(lane.track, tracks_in_file).map(|track| AudioReader::open(plan.source, track))
            } else {
                (plan.media)(clip.media).map(|file| AudioReader::open(&file, 0))
            };
            if let Some(reader) = reader {
                readers.insert(clip.media, reader?);
            }
        }
        if !readers.is_empty() {
            lanes.push(LaneAudio { track: lane.track, clips: lane.clips.clone(), readers, volume: (plan.volume)(lane.track), fade: (plan.fade)(lane.track), stretched: None });
        }
    }
    Ok(lanes)
}

/// As imagens: um leitor por cada média que a linha do vídeo usa.
struct Pictures {
    readers: HashMap<i64, VideoReader>,
    /// O tamanho do vídeo original.
    source: (u32, u32),
    /// O tamanho do que sai (a tela).
    width: u32,
    height: u32,
    /// O tamanho do vídeo dentro da tela (antes de rodar) e a rotação.
    placed: (f64, f64),
    rotation: f64,
    /// A tela é diferente do vídeo original (há que o redimensionar ou rodar).
    transformed: bool,
}

impl Pictures {
    fn open(plan: &Plan) -> Result<Self, String> {
        let original = VideoReader::open(plan.source)?;
        let (width, height) = (original.width, original.height);
        let mut readers = HashMap::from([(0, original)]);
        for clip in plan.timeline.clips(EditTrack::Video) {
            if let (false, Some(file)) = (readers.contains_key(&clip.media), (plan.media)(clip.media)) {
                let reader = VideoReader::open(&file)?;
                // (só serve se tiver o tamanho do vídeo)
                if (reader.width, reader.height) == (width, height) {
                    readers.insert(clip.media, reader);
                }
            }
        }
        let placed = plan.output.unwrap_or((width as f64, height as f64));
        let transformed = plan.output.is_some() || plan.rotation != 0.0;
        let (canvas_w, canvas_h) = if transformed { canvas_size(placed.0, placed.1, plan.rotation) } else { (width, height) };
        Ok(Pictures { readers, source: (width, height), width: canvas_w, height: canvas_h, placed, rotation: plan.rotation, transformed })
    }

    /// A imagem (NV12) do vídeo original no instante `t` da linha de tempo; `None` num espaço sem vídeo.
    fn raw(&mut self, plan: &Plan, t: f64) -> Result<Option<&[u8]>, String> {
        if !plan.enabled.contains(&EditTrack::Video) {
            return Ok(None);
        }
        let Some(clip) = plan.timeline.clip_at(t, EditTrack::Video) else { return Ok(None) };
        match self.readers.get_mut(&clip.media) {
            Some(reader) => reader.frame_at(clip.src_time(t)),
            None => Ok(None),
        }
    }

    /// O vídeo posto na tela (RGBA) no instante `t`, sem anotações: preto num espaço sem vídeo.
    fn canvas(&mut self, plan: &Plan, t: f64) -> Result<Vec<u8>, String> {
        let (sw, sh) = (self.source.0 as usize, self.source.1 as usize);
        let (cw, ch) = (self.width as usize, self.height as usize);
        let (placed, rotation, transformed) = (self.placed, self.rotation, self.transformed);
        Ok(match self.raw(plan, t)? {
            Some(frame) => {
                let rgba = nv12_to_rgba(frame, sw, sh, sw, sh);
                if transformed { videofx::place(&rgba, sw, sh, placed.0, placed.1, rotation, cw, ch) } else { rgba }
            }
            None => [0u8, 0, 0, 255].repeat(cw * ch),
        })
    }

    /// A imagem final (NV12, do tamanho da tela) do instante `t`: o vídeo na tela e as anotações por cima.
    fn at(&mut self, plan: &Plan, t: f64, black: &[u8]) -> Result<Vec<u8>, String> {
        let active: Vec<&VideoOverlay> = plan.overlays.iter().filter(|o| o.contains(t)).collect();
        if !self.transformed && active.is_empty() {
            // (o caso comum: a imagem segue como veio, sem passar por RGBA)
            return Ok(self.raw(plan, t)?.map(<[u8]>::to_vec).unwrap_or_else(|| black.to_vec()));
        }
        let (cw, ch) = (self.width as usize, self.height as usize);
        let mut canvas = self.canvas(plan, t)?;
        for overlay in active {
            let (dx, dy) = overlay.offset_at(t);
            if let Some(v) = plan.veils.get(&overlay.id) {
                videofx::veil(&mut canvas, cw, ch, v, dx, dy);
            } else if let Some(layer) = plan.layers.get(&overlay.id) {
                videofx::blend(&mut canvas, cw, ch, layer, dx, dy);
            }
        }
        let mut nv12 = Vec::new();
        videofx::rgba_to_nv12(&canvas, cw, ch, &mut nv12);
        Ok(nv12)
    }
}

/// Guarda a edição em `out`. `progress` recebe de 0 a 1; pôr `cancel` a verdadeiro interrompe (e o ficheiro é
/// apagado).
pub fn export(plan: &Plan, format: Format, out: &Path, progress: &dyn Fn(f64), cancel: &AtomicBool) -> Result<(), String> {
    let duration = plan.timeline.duration();
    if duration < 0.05 {
        return Err("O vídeo editado ficou vazio: não há nada para guardar.".into());
    }
    let cancelled = || cancel.load(Ordering::SeqCst);
    let total_audio = (duration * RATE).round() as i64;

    match format {
        Format::Audio => {
            let mut lanes = audio_lanes(plan)?;
            if lanes.is_empty() {
                return Err("Este vídeo não tem nenhuma linha de áudio ligada para guardar.".into());
            }
            let mut writer = M4aWriter::create(out)?;
            let mut at = 0i64;
            while at < total_audio {
                if cancelled() {
                    writer.discard();
                    return Err(CANCELLED.into());
                }
                let frames = (total_audio - at).min(4_800) as usize;
                let result = mix(&mut lanes, at, frames).and_then(|samples| writer.write_pcm(&samples, at));
                if let Err(e) = result {
                    writer.discard();
                    return Err(e);
                }
                at += frames as i64;
                progress(at as f64 / total_audio as f64);
            }
            writer.close()
        }
        Format::Mp4 => {
            let mut pictures = Pictures::open(plan)?;
            let (width, height) = (pictures.width, pictures.height);
            if width % 2 != 0 || height % 2 != 0 {
                return Err("Não foi possível guardar: o vídeo tem um tamanho ímpar.".into());
            }
            let mut lanes = audio_lanes(plan)?;
            let mut writer = Mp4Writer::create_mixed(out, width, height, video_bitrate(width, height))?;
            let mut black = vec![16u8; (width * height) as usize];
            black.resize((width * height * 3 / 2) as usize, 128);
            let frames = (duration * FPS as f64).ceil() as i64;
            let mut audio_at = 0i64;
            let mut work = || -> Result<(), String> {
                for n in 0..frames {
                    if cancelled() {
                        return Err(CANCELLED.into());
                    }
                    let t = n as f64 / FPS as f64;
                    writer.write_nv12(&pictures.at(plan, t, &black)?, t)?;
                    // o som acompanha a imagem (até ao fim deste fotograma)
                    let until = ((((n + 1) as f64 / FPS as f64) * RATE).round() as i64).min(total_audio);
                    if until > audio_at {
                        let samples = mix(&mut lanes, audio_at, (until - audio_at) as usize)?;
                        writer.write_pcm(&samples, audio_at)?;
                        audio_at = until;
                    }
                    progress((n + 1) as f64 / frames as f64);
                }
                Ok(())
            };
            match work() {
                Ok(()) => writer.close(),
                Err(e) => {
                    writer.discard();
                    Err(e)
                }
            }
        }
        Format::Gif => {
            use image::codecs::gif::{GifEncoder, Repeat};
            use image::{Delay, Frame, RgbaImage};
            let mut pictures = Pictures::open(plan)?;
            let (width, height) = (pictures.width as usize, pictures.height as usize);
            let out_width = width.min(GIF_WIDTH as usize);
            let out_height = (height * out_width / width).max(1);
            let file = std::fs::File::create(out).map_err(|e| format!("Não foi possível guardar o GIF: {e}"))?;
            let mut black = vec![16u8; width * height];
            black.resize(width * height * 3 / 2, 128);
            let mut encoder = GifEncoder::new_with_speed(std::io::BufWriter::new(file), 10);
            let failed = |e: image::ImageError| format!("Não foi possível guardar o GIF: {e}");
            let frames = (duration * GIF_FPS as f64).ceil() as i64;
            let mut work = || -> Result<(), String> {
                encoder.set_repeat(Repeat::Infinite).map_err(failed)?;
                for n in 0..frames {
                    if cancelled() {
                        return Err(CANCELLED.into());
                    }
                    let rgba = nv12_to_rgba(&pictures.at(plan, n as f64 / GIF_FPS as f64, &black)?, width, height, out_width, out_height);
                    let image = RgbaImage::from_raw(out_width as u32, out_height as u32, rgba).ok_or("Não foi possível guardar o GIF: imagem inválida")?;
                    encoder.encode_frame(Frame::from_parts(image, 0, 0, Delay::from_numer_denom_ms(1000, GIF_FPS))).map_err(failed)?;
                    progress((n + 1) as f64 / frames as f64);
                }
                Ok(())
            };
            let result = work();
            drop(encoder);
            if result.is_err() {
                let _ = std::fs::remove_file(out);
            }
            result
        }
    }
}

/// O vídeo posto na tela no instante `t`, sem anotações (RGBA): o fundo sobre o qual se anota. Devolve também o
/// tamanho da tela.
pub fn canvas_frame(plan: &Plan, t: f64) -> Result<(Vec<u8>, u32, u32), String> {
    let mut pictures = Pictures::open(plan)?;
    let rgba = pictures.canvas(plan, t)?;
    Ok((rgba, pictures.width, pictures.height))
}

/// O erro de uma exportação interrompida pelo utilizador (não é para mostrar como falha).
pub fn was_cancelled(error: &str) -> bool {
    error == CANCELLED
}

/// Quantas imagens se leem de cada vez ao inverter um vídeo (cabem todas em memória ao mesmo tempo).
const REVERSE_CHUNK: i64 = 45;

/// Cria em `out` um vídeo (sem som) com o trecho `start…end` (segundos) de `source` ao contrário.
pub fn reverse_video(source: &Path, start: f64, end: f64, out: &Path) -> Result<(), String> {
    let mut reader = VideoReader::open(source)?;
    let (width, height) = (reader.width, reader.height);
    let mut writer = Mp4Writer::create_video_only(out, width, height, video_bitrate(width, height))?;
    let total = ((end - start) * FPS as f64).round().max(1.0) as i64;
    let mut work = || -> Result<(), String> {
        let mut written = 0i64;
        // do fim para o princípio, aos bocados: cada bocado lê-se para a frente e escreve-se para trás
        let mut chunk_end = total;
        while chunk_end > 0 {
            let chunk_start = (chunk_end - REVERSE_CHUNK).max(0);
            let mut frames = Vec::with_capacity((chunk_end - chunk_start) as usize);
            for n in chunk_start..chunk_end {
                frames.push(reader.frame_at(start + n as f64 / FPS as f64)?.map(<[u8]>::to_vec));
            }
            for frame in frames.into_iter().rev().flatten() {
                writer.write_nv12(&frame, written as f64 / FPS as f64)?;
                written += 1;
            }
            chunk_end = chunk_start;
        }
        Ok(())
    };
    match work() {
        Ok(()) => writer.close(),
        Err(e) => {
            writer.discard();
            Err(e)
        }
    }
}

/// Cria em `out` (M4A) o som do trecho `start…end` (segundos) da faixa `track` de `source`, ao contrário.
pub fn reverse_audio(source: &Path, track: usize, start: f64, end: f64, out: &Path) -> Result<(), String> {
    let mut reader = AudioReader::open(source, track)?;
    let samples = reader.read((start * RATE).round() as i64, ((end - start) * RATE).round().max(1.0) as usize)?;
    let reversed: Vec<i16> = samples.chunks_exact(2).rev().flat_map(|f| [f[0], f[1]]).collect();
    let mut writer = M4aWriter::create(out)?;
    let mut at = 0usize;
    for chunk in reversed.chunks(9_600) {
        if let Err(e) = writer.write_pcm(chunk, at as i64) {
            writer.discard();
            return Err(e);
        }
        at += chunk.len() / 2;
    }
    writer.close()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mediaread::audio_peaks;
    use crate::mediaread::tests::{sample_video, sample_wav};
    use crate::mp4::probe;
    use toth_core::timeline::TimeSpan;
    use EditTrack::{Microphone, Music, System, Video};

    #[test]
    fn tracks_of_the_file_match_the_lanes() {
        assert_eq!(audio_track_of(System, 3), Some(1));
        assert_eq!(audio_track_of(Microphone, 3), Some(2));
        assert_eq!(audio_track_of(System, 1), Some(0));
        assert_eq!(audio_track_of(Microphone, 1), None);
        assert_eq!(audio_track_of(Video, 3), None);
        assert_eq!(audio_track_of(System, 0), None);
    }

    /// Um plano simples: sem médias acrescentadas, volumes a 100 % e sem fades.
    fn plain<'a>(source: &'a Path, timeline: &'a EditTimeline, enabled: &'a [EditTrack]) -> Plan<'a> {
        static NO_LAYERS: std::sync::LazyLock<HashMap<Uuid, Layer>> = std::sync::LazyLock::new(HashMap::new);
        static NO_VEILS: std::sync::LazyLock<HashMap<Uuid, Veil>> = std::sync::LazyLock::new(HashMap::new);
        Plan { source, timeline, enabled, media: &|_| None, volume: &|_| 1.0, fade: &|_| 0.0, output: None, rotation: 0.0, overlays: &[], layers: &NO_LAYERS, veils: &NO_VEILS }
    }

    fn luma(reader: &mut VideoReader, t: f64) -> f64 {
        reader.frame_at(t).unwrap().map(|f| f[320 * 100 + 160] as f64).unwrap()
    }

    #[test]
    fn exports_the_edited_video_as_mp4_gif_and_audio() {
        let dir = std::env::temp_dir().join(format!("toth-teste-exportar-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("original.mp4");
        if !sample_video(&source) {
            eprintln!("sem codificadores de vídeo neste sistema");
            return;
        }
        // o original: 4 s, a clarear; o sistema toca um tom forte só no 2.º segundo; o microfone, fraco, sempre.
        // Edição: tira-se o 1.º segundo de todas as linhas (junta) e silencia-se o microfone.
        let mut timeline = EditTimeline::new(4.0, &[Video, System, Microphone]);
        assert!(timeline.remove(TimeSpan::new(0.0, 1.0), &[Video, System, Microphone], true));
        let never = AtomicBool::new(false);
        let seen = std::cell::Cell::new(0.0);
        let progress = |p: f64| seen.set(p);

        let mp4 = dir.join("editado.mp4");
        export(&plain(&source, &timeline, &[Video, System]), Format::Mp4, &mp4, &progress, &never).unwrap();
        assert!((seen.get() - 1.0).abs() < 1e-9, "o progresso chega ao fim");
        let info = probe(&mp4).unwrap();
        assert_eq!((info.width, info.height, info.audio_tracks), (320, 200, 1));
        assert!((info.seconds - 3.0).abs() < 0.2, "ficaram 3 s: {}", info.seconds);
        // o tom forte, que estava no 2.º segundo, está agora no 1.º; sem microfone, o resto é silêncio
        let (peaks, _) = audio_peaks(&mp4, 0, 10).unwrap();
        assert!(peaks[4] > 150 && peaks[15] < 10 && peaks[25] < 10, "som do editado: {:?}", &peaks[..peaks.len().min(30)]);
        // a imagem do início do editado é a do 1.º segundo do original (mais clara do que o início do original)
        let mut original = VideoReader::open(&source).unwrap();
        let mut edited = VideoReader::open(&mp4).unwrap();
        let (start_original, start_edited, later_original) = (luma(&mut original, 0.1), luma(&mut edited, 0.1), luma(&mut original, 1.1));
        assert!((start_edited - later_original).abs() < 6.0 && start_edited > start_original + 20.0, "imagem: {start_original} {start_edited} {later_original}");

        // com o microfone ligado e sem o sistema: só áudio, e ouve-se o tom fraco o tempo todo
        let m4a = dir.join("som.m4a");
        export(&plain(&source, &timeline, &[Microphone]), Format::Audio, &m4a, &progress, &never).unwrap();
        let (mic, seconds) = audio_peaks(&m4a, 0, 10).unwrap();
        assert!((seconds - 3.0).abs() < 0.2 && mic[5] > 10 && mic[5] < 60 && mic[25] > 10, "só áudio: {seconds} {:?}", &mic[..10]);
        assert!(export(&plain(&source, &timeline, &[Video]), Format::Audio, &dir.join("vazio.m4a"), &progress, &never).is_err(), "sem áudio ligado não há o que guardar");

        // GIF: 10 imagens por segundo durante 3 s, do tamanho do vídeo (menor que 640)
        let gif = dir.join("editado.gif");
        export(&plain(&source, &timeline, &[Video, System]), Format::Gif, &gif, &progress, &never).unwrap();
        use image::AnimationDecoder;
        let decoder = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(std::fs::File::open(&gif).unwrap())).unwrap();
        let frames: Vec<_> = decoder.into_frames().collect::<Result<_, _>>().unwrap();
        assert_eq!(frames.len(), 30);
        assert_eq!(frames[0].buffer().dimensions(), (320, 200));
        assert!(frames[29].buffer().get_pixel(160, 100).0[0] > frames[0].buffer().get_pixel(160, 100).0[0] + 40, "o GIF também clareia");

        // interromper apaga o ficheiro
        let stop = AtomicBool::new(true);
        let aborted = dir.join("interrompido.mp4");
        let result = export(&plain(&source, &timeline, &[Video, System]), Format::Mp4, &aborted, &progress, &stop);
        assert!(result.is_err_and(|e| was_cancelled(&e)) && !aborted.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn exports_speed_volume_fades_music_and_reversed_parts() {
        let dir = std::env::temp_dir().join(format!("toth-teste-exportar2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("original.mp4");
        if !sample_video(&source) {
            eprintln!("sem codificadores de vídeo neste sistema");
            return;
        }
        let never = AtomicBool::new(false);
        let quiet = |_: f64| {};
        let all = [Video, System, Microphone];

        // o vídeo todo a 2×: dura metade, a imagem anda ao dobro e o tom do microfone não muda
        let mut fast = EditTimeline::new(4.0, &all);
        assert!(fast.set_rate(2.0, TimeSpan::new(0.0, 4.0), &all));
        let out = dir.join("rapido.mp4");
        export(&plain(&source, &fast, &[Video, Microphone]), Format::Mp4, &out, &quiet, &never).unwrap();
        assert!((probe(&out).unwrap().seconds - 2.0).abs() < 0.2);
        let mut original = VideoReader::open(&source).unwrap();
        let mut edited = VideoReader::open(&out).unwrap();
        let (half, same) = (luma(&mut edited, 1.0), luma(&mut original, 2.0));
        assert!((half - same).abs() < 8.0, "1 s do rápido é 2 s do original: {half} {same}");
        let mut sound = AudioReader::open(&out, 0).unwrap();
        let second = sound.read(24_000, 48_000).unwrap();
        let cycles = |s: &[i16]| s.chunks_exact(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count() as i64;
        let mut before = AudioReader::open(&source, 2).unwrap();
        let reference = cycles(&before.read(24_000, 48_000).unwrap());
        assert!((cycles(&second) - reference).abs() <= reference / 20 + 3, "o tom mantém-se: {} e {reference}", cycles(&second));

        // volume a 50 % no microfone com fade de 1 s: fraco a meio, quase nada nas pontas
        let timeline = EditTimeline::new(4.0, &all);
        let faded = Plan { volume: &|t| if t == Microphone { 0.5 } else { 1.0 }, fade: &|t| if t == Microphone { 1.0 } else { 0.0 }, ..plain(&source, &timeline, &[Microphone]) };
        let out = dir.join("volume.m4a");
        export(&faded, Format::Audio, &out, &quiet, &never).unwrap();
        let (peaks, _) = audio_peaks(&out, 0, 10).unwrap();
        // (a 100 % o microfone dá ~25; a 50 %, ~12)
        assert!(peaks[20] > 8 && peaks[20] < 17 && peaks[1] < 5 && peaks[38] < 5, "volume e fade: {:?}", &peaks[..peaks.len().min(40)]);

        // música importada (um WAV a 44,1 kHz) na sua linha, a começar a 1 s
        let wav = dir.join("musica.wav");
        sample_wav(&wav, 44_100, 1);
        let mut with_music = EditTimeline::new(4.0, &all);
        with_music.add_lane(Music, vec![Clip::new(1, TimeSpan::new(0.0, 2.0), 1.0)]);
        let media = |id: i64| (id == 1).then(|| wav.clone());
        let plan = Plan { media: &media, ..plain(&source, &with_music, &[Music]) };
        let out = dir.join("musica.m4a");
        export(&plan, Format::Audio, &out, &quiet, &never).unwrap();
        let (peaks, _) = audio_peaks(&out, 0, 10).unwrap();
        assert!(peaks[4] < 5 && peaks[15] > 60 && peaks[25] > 60 && peaks[35] < 5, "a música toca de 1 s a 3 s: {:?}", &peaks[..peaks.len().min(40)]);

        // inverter: o vídeo ao contrário escurece em vez de clarear, e o som do sistema troca de segundo
        let backwards = dir.join("invertido-1-video.mp4");
        reverse_video(&source, 0.0, 4.0, &backwards).unwrap();
        let info = probe(&backwards).unwrap();
        assert!((info.seconds - 4.0).abs() < 0.2 && info.audio_tracks == 0, "{info:?}");
        let mut reversed = VideoReader::open(&backwards).unwrap();
        let (first, last) = (luma(&mut reversed, 0.3), luma(&mut reversed, 3.5));
        assert!(first > last + 60.0, "ao contrário escurece: {first} {last}");
        let sound = dir.join("invertido-2-system.m4a");
        reverse_audio(&source, 1, 0.0, 4.0, &sound).unwrap();
        let (peaks, seconds) = audio_peaks(&sound, 0, 10).unwrap();
        assert!((seconds - 4.0).abs() < 0.2 && peaks[14] < 10 && peaks[25] > 150, "o tom do 2.º segundo passa para o 3.º: {:?}", &peaks[..peaks.len().min(40)]);
        // e entra na edição como outra média qualquer
        let mut swapped = EditTimeline::new(4.0, &all);
        swapped.replace(TimeSpan::new(0.0, 4.0), &[Video], &[(Video, vec![Clip::new(1, TimeSpan::new(0.0, 4.0), 0.0)])]);
        let media = |id: i64| (id == 1).then(|| backwards.clone());
        let plan = Plan { media: &media, ..plain(&source, &swapped, &[Video, System]) };
        let out = dir.join("com-invertido.mp4");
        export(&plan, Format::Mp4, &out, &quiet, &never).unwrap();
        let mut result = VideoReader::open(&out).unwrap();
        assert!(luma(&mut result, 0.3) > luma(&mut result, 3.5) + 60.0, "o vídeo guardado também escurece");
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn exports_the_canvas_and_the_annotations_over_the_video() {
        let dir = std::env::temp_dir().join(format!("toth-teste-exportar3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let source = dir.join("original.mp4");
        if !sample_video(&source) {
            eprintln!("sem codificadores de vídeo neste sistema");
            return;
        }
        let never = AtomicBool::new(false);
        let quiet = |_: f64| {};
        let timeline = EditTimeline::new(4.0, &[Video, System, Microphone]);
        // (o original tem 320×200 e clareia de cinzento escuro a claro)

        // uma anotação: um quadrado branco de 40 px de 1 s a 3 s, que se desloca 100 px para a direita; e uma zona
        // desfocada o tempo todo, que aqui não muda nada de visível (a imagem é lisa) mas tem de não estragar
        let (square, zone) = (Uuid::from_u128(1), Uuid::from_u128(2));
        let overlays = [
            VideoOverlay { id: zone, start: 0.0, end: 4.0, end_offset: None },
            VideoOverlay { id: square, start: 1.0, end: 3.0, end_offset: Some(toth_core::Point::new(100.0, 0.0)) },
        ];
        let layers = HashMap::from([(square, Layer { x: 20, y: 80, width: 40, height: 40, rgba: [255u8, 255, 255, 255].repeat(1600) })]);
        let veils = HashMap::from([(zone, Veil { x: 200.0, y: 20.0, width: 80.0, height: 60.0, amount: 6.0, gaussian: true })]);
        let plan = Plan { overlays: &overlays, layers: &layers, veils: &veils, ..plain(&source, &timeline, &[Video]) };
        let out = dir.join("anotado.mp4");
        export(&plan, Format::Mp4, &out, &quiet, &never).unwrap();
        let mut reader = VideoReader::open(&out).unwrap();
        let mut at = |t: f64, x: usize, y: usize| reader.frame_at(t).unwrap().map(|f| f[320 * y + x] as i32).unwrap();
        assert!(at(0.5, 40, 100) < 120, "antes de 1 s não há quadrado: {}", at(0.5, 40, 100));
        assert!(at(1.1, 40, 100) > 215, "a 1 s o quadrado está no início: {}", at(1.1, 40, 100));
        assert!(at(2.0, 40, 100) < 190 && at(2.0, 90, 100) > 215, "a meio já andou 50 px: {} {}", at(2.0, 40, 100), at(2.0, 90, 100));
        assert!(at(2.9, 138, 100) > 215, "no fim está quase 100 px à direita: {}", at(2.9, 138, 100));
        assert!(at(3.5, 138, 100) < 215 && at(3.5, 40, 100) < 215, "depois de 3 s desaparece");
        assert!((at(2.0, 240, 50) - at(2.0, 240, 150)).abs() < 8, "a zona desfocada de uma imagem lisa fica igual ao resto");

        // a tela: metade do tamanho e rodada 90° → 100×160
        let plan = Plan { output: Some((160.0, 100.0)), rotation: 90.0, ..plain(&source, &timeline, &[Video]) };
        let out = dir.join("tela.mp4");
        export(&plan, Format::Mp4, &out, &quiet, &never).unwrap();
        let info = probe(&out).unwrap();
        assert_eq!((info.width, info.height), (100, 160));
        let mut turned = VideoReader::open(&out).unwrap();
        let mut original = VideoReader::open(&source).unwrap();
        let (a, b) = (turned.frame_at(2.0).unwrap().map(|f| f[100 * 80 + 50] as i32).unwrap(), luma(&mut original, 2.0) as i32);
        assert!((a - b).abs() < 8, "a imagem é a mesma, só mais pequena e rodada: {a} {b}");
        // o GIF sai com o tamanho da tela
        let gif = dir.join("tela.gif");
        export(&plan, Format::Gif, &gif, &quiet, &never).unwrap();
        assert_eq!(image::image_dimensions(&gif).unwrap(), (100, 160));
        let _ = std::fs::remove_dir_all(&dir);
    }
}