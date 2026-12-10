// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O editor de vídeo, do lado da app: abre um vídeo da biblioteca para edição, aplica as operações que a interface
//! envia (`toth_core::videoedit`), guarda a edição dentro do pacote (`edicao.json`, como no Mac) e exporta o
//! resultado. A edição nunca altera o vídeo original. Por agora só o Windows edita (é preciso ler o vídeo).

use crate::AppState;
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tauri::{AppHandle, State};
use toth_core::timeline::EditTrack;
use toth_core::videoedit::{VideoEdit, VideoOp};

/// O ficheiro da edição, dentro do pacote do vídeo.
const EDIT_FILE: &str = "edicao.json";
/// O que a interface recebe quando este sistema ainda não edita vídeo (abre então o leitor simples).
#[cfg_attr(video, allow(dead_code))]
pub const NO_EDITOR: &str = "sem-editor";

pub struct EditSession {
    package: PathBuf,
    media: PathBuf,
    edit: VideoEdit,
    width: u32,
    height: u32,
    /// Pasta temporária com o som de cada linha, para a pré-visualização.
    cache: PathBuf,
    /// Interrompe a exportação em curso.
    cancel: Arc<AtomicBool>,
    /// As ondas e os sons já preparados (por linha e média), para não os refazer a cada pedido.
    waves: Vec<LaneWave>,
    /// A narração que se está a gravar.
    #[cfg(video)]
    narration: Option<imp::Narration>,
    /// O desenho de cada anotação, pintado pela interface (para o ficheiro guardado).
    layers: std::collections::HashMap<toth_core::Uuid, toth_core::videofx::Layer>,
}

/// O pacote das anotações do vídeo, dentro do pacote do vídeo (uma captura normal, como no Mac).
const ANNOTATIONS_FILE: &str = "anotacoes.capture";

fn id_text(id: toth_core::Uuid) -> String {
    id.hyphenated().to_string().to_uppercase()
}

/// Uma anotação sobre o vídeo, como a interface a vê.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct OverlayView {
    id: String,
    start: f64,
    end: f64,
    /// O deslocamento no fim, se segue uma zona.
    follow: Option<toth_core::Point>,
}

/// O som de uma média numa linha, para a pré-visualização: a sua onda e o ficheiro a tocar.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaneWave {
    track: EditTrack,
    media: i64,
    /// O volume ao longo do tempo: `per_second` valores (0–255) por segundo.
    peaks: Vec<u8>,
    per_second: u32,
    /// O ficheiro com este som.
    audio: String,
}

/// O nome de uma linha como vai nos nomes dos ficheiros (o mesmo do `edicao.json`).
#[cfg_attr(not(video), allow(dead_code))]
fn track_name(track: EditTrack) -> String {
    serde_json::to_string(&track).unwrap_or_default().trim_matches('"').to_string()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ClipView {
    media: i64,
    /// A parte da média: início e fim, em segundos.
    source_start: f64,
    source_end: f64,
    /// Onde começa e quanto dura na linha de tempo.
    at: f64,
    length: f64,
    rate: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LaneView {
    track: EditTrack,
    clips: Vec<ClipView>,
    enabled: bool,
    locked: bool,
    /// Volume (1 = 100 %) e fade dos clipes, em segundos (só nas linhas de áudio).
    volume: f64,
    fade: f64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditorView {
    path: String,
    media: String,
    /// O endereço por onde a janela toca o vídeo (macOS: o servidor interno; `None`: pelo protocolo de ficheiros).
    media_url: Option<String>,
    stem: String,
    width: u32,
    height: u32,
    fps: u32,
    source_seconds: f64,
    duration: f64,
    lanes: Vec<LaneView>,
    can_undo: bool,
    can_redo: bool,
    /// Comprimento do trecho copiado, se houver.
    clipboard: Option<f64>,
    edited: bool,
    /// Os ficheiros das médias acrescentadas (número → caminho), para a pré-visualização os tocar.
    media_files: std::collections::BTreeMap<String, String>,
    /// Está a gravar uma narração.
    narrating: bool,
    /// A tela: o tamanho com que o vídeo sai (`None`: o natural), a rotação, e o tamanho da tela (a caixa que o
    /// envolve depois de rodado).
    output_width: Option<f64>,
    output_height: Option<f64>,
    rotation: f64,
    canvas_width: u32,
    canvas_height: u32,
    overlays: Vec<OverlayView>,
    /// O pacote das anotações (pode ainda não existir).
    annotations: String,
}

impl EditSession {
    fn view(&self) -> EditorView {
        let t = self.edit.timeline();
        EditorView {
            path: self.package.to_string_lossy().into_owned(),
            media: self.media.to_string_lossy().into_owned(),
            // (no macOS o protocolo de ficheiros do Tauri falha quando o leitor cancela um pedido: ver `mediaserver`)
            media_url: if cfg!(target_os = "macos") { crate::mediaserver::url_for(&self.media) } else { None },
            stem: self.package.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default(),
            width: self.width,
            height: self.height,
            fps: 30,
            source_seconds: t.source_duration(),
            duration: t.duration(),
            lanes: t
                .lanes()
                .iter()
                .map(|lane| LaneView {
                    track: lane.track,
                    clips: lane.clips.iter().map(|c| ClipView { media: c.media, source_start: c.src.start, source_end: c.src.end, at: c.at, length: c.length(), rate: c.rate }).collect(),
                    enabled: self.edit.enabled().contains(&lane.track),
                    locked: self.edit.locked().contains(&lane.track),
                    volume: self.edit.volume(lane.track),
                    fade: self.edit.fade(lane.track),
                })
                .collect(),
            can_undo: self.edit.can_undo(),
            can_redo: self.edit.can_redo(),
            clipboard: self.edit.clipboard_length(),
            edited: t.is_edited(),
            media_files: self.media_files().into_iter().map(|(id, file)| (id.to_string(), file.to_string_lossy().into_owned())).collect(),
            #[cfg(video)]
            narrating: self.narration.is_some(),
            #[cfg(not(video))]
            narrating: false,
            output_width: self.edit.output().0.map(|o| o.0),
            output_height: self.edit.output().0.map(|o| o.1),
            rotation: self.edit.output().1,
            canvas_width: self.canvas().0,
            canvas_height: self.canvas().1,
            overlays: self.edit.overlays().iter().map(|o| OverlayView { id: id_text(o.id), start: o.start, end: o.end, follow: o.end_offset }).collect(),
            annotations: self.package.join(ANNOTATIONS_FILE).to_string_lossy().into_owned(),
        }
    }

    /// O tamanho da tela: o do vídeo, ou a caixa que o envolve depois de redimensionado e rodado.
    fn canvas(&self) -> (u32, u32) {
        let (output, rotation) = self.edit.output();
        if output.is_none() && rotation == 0.0 {
            return (self.width, self.height);
        }
        let (w, h) = output.unwrap_or((self.width as f64, self.height as f64));
        toth_core::videoedit::canvas_size(w, h, rotation)
    }

    /// Os ficheiros das médias acrescentadas que a linha de tempo usa (número → caminho dentro do pacote).
    fn media_files(&self) -> Vec<(i64, PathBuf)> {
        let mut ids: Vec<i64> = self.edit.timeline().lanes().iter().flat_map(|l| l.clips.iter().map(|c| c.media)).filter(|m| *m != 0).collect();
        ids.sort();
        ids.dedup();
        // (só o nome do ficheiro: nunca um caminho que saia do pacote)
        ids.into_iter().filter_map(|id| self.edit.media_file(id).and_then(|f| Path::new(f).file_name()).map(|f| (id, self.package.join(f)))).collect()
    }

    /// Guarda a edição no pacote (ou tira o ficheiro, se já não há nada editado).
    fn save(&self) {
        let file = self.package.join(EDIT_FILE);
        match self.edit.to_json() {
            Some(json) => {
                let _ = std::fs::write(file, json);
            }
            None => {
                let _ = std::fs::remove_file(file);
            }
        }
    }
}

/// As linhas que um vídeo tem, pelas faixas de áudio do ficheiro: uma gravação do Toth traz o sistema e o microfone
/// separados; um vídeo com um só áudio tem-no na linha «sistema».
pub fn lanes_for(audio_tracks: usize) -> Vec<EditTrack> {
    let mut lanes = vec![EditTrack::Video];
    if audio_tracks >= 1 {
        lanes.push(EditTrack::System);
    }
    if audio_tracks >= 3 {
        lanes.push(EditTrack::Microphone);
    }
    lanes
}

/// O nome do pacote para um vídeo editado: o do original com `_editado` (sem repetir o sufixo).
pub fn edited_name(stem: &str) -> String {
    format!("{}_editado", stem.replace("_editado", ""))
}

/// Fecha a edição de vídeo se for a deste pacote (antes de lhe mudar o nome). Diz se estava aberta.
pub fn close_if_open(state: &AppState, package: &Path) -> bool {
    let mut guard = state.video_edit.lock().unwrap();
    if !guard.as_ref().is_some_and(|s| s.package == package) {
        return false;
    }
    if let Some(session) = guard.take() {
        session.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        close_session(session);
    }
    true
}

fn close_session(session: EditSession) {
    let _ = std::fs::remove_dir_all(&session.cache);
}

#[cfg(video)]
mod imp {
    use super::*;
    use crate::mediaread::{AudioReader, SAMPLE_RATE, VideoReader, audio_track_count};
    use crate::videoexport::{self, Format, audio_track_of};
    use crate::{mp4, shots, videocap};
    use std::io::Write;
    use std::sync::atomic::Ordering;
    use tauri::{Emitter, Manager};

    pub fn open(path: &str, app: &AppHandle) -> Result<EditorView, String> {
        let package = crate::desk::library_path(app, path)?;
        let media = videocap::media_file(&package).filter(|_| videocap::is_package(&package)).ok_or("Este vídeo não tem o ficheiro de vídeo lá dentro.")?;
        let info = mp4::probe(&media)?;
        let lanes = lanes_for(audio_track_count(&media)?);
        let saved = std::fs::read(package.join(EDIT_FILE)).ok();
        let edit = VideoEdit::open(info.seconds, &lanes, saved.as_deref());
        // (o que ficou de uma sessão que não fechou bem: só há uma app do Toth de cada vez)
        if let Ok(entries) = std::fs::read_dir(std::env::temp_dir()) {
            for old in entries.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with("toth-editado-som-"))) {
                let _ = std::fs::remove_dir_all(old);
            }
        }
        let cache = std::env::temp_dir().join(format!("toth-editado-som-{}-{}", std::process::id(), chrono::Local::now().format("%H%M%S%3f")));
        std::fs::create_dir_all(&cache).map_err(|e| format!("não foi possível preparar a edição: {e}"))?;
        let scope = app.asset_protocol_scope();
        scope.allow_directory(&package, false).and_then(|_| scope.allow_directory(&cache, false)).map_err(|e| format!("não foi possível abrir o vídeo: {e}"))?;
        let session = EditSession { package, media, edit, width: info.width, height: info.height, cache, cancel: Arc::new(AtomicBool::new(false)), waves: Vec::new(), narration: None, layers: Default::default() };
        let view = session.view();
        if let Some(old) = app.state::<AppState>().video_edit.lock().unwrap().replace(session) {
            close_session(old);
        }
        Ok(view)
    }

    const PEAKS_PER_SECOND: u32 = 50;

    /// A onda de um ficheiro de áudio inteiro (música importada, narração, trecho invertido).
    fn peaks_of(file: &Path) -> Result<Vec<u8>, String> {
        let mut reader = AudioReader::open(file, 0)?;
        let total = (reader.seconds() * SAMPLE_RATE as f64).round() as i64;
        let window = (SAMPLE_RATE / PEAKS_PER_SECOND) as usize;
        let mut peaks = Vec::new();
        let mut at = 0i64;
        while at < total {
            let frames = (total - at).min(SAMPLE_RATE as i64) as usize;
            for chunk in reader.read(at, frames)?.chunks(window * 2) {
                peaks.push((chunk.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0) >> 7).min(255) as u8);
            }
            at += frames as i64;
        }
        Ok(peaks)
    }

    /// Descodifica uma faixa de áudio para um WAV (16 bits, estéreo, 48 kHz) e tira-lhe a onda.
    fn extract(media: &Path, track: usize, seconds: f64, wav: &Path) -> Result<Vec<u8>, String> {
        let failed = |e: std::io::Error| format!("não foi possível preparar o som: {e}");
        let total = (seconds * SAMPLE_RATE as f64).round() as i64;
        let mut reader = AudioReader::open(media, track)?;
        let mut file = std::io::BufWriter::new(std::fs::File::create(wav).map_err(failed)?);
        let bytes = (total * 4) as u32;
        let mut header = Vec::with_capacity(44);
        header.extend_from_slice(b"RIFF");
        header.extend_from_slice(&(36 + bytes).to_le_bytes());
        header.extend_from_slice(b"WAVEfmt ");
        header.extend_from_slice(&16u32.to_le_bytes());
        header.extend_from_slice(&1u16.to_le_bytes());
        header.extend_from_slice(&2u16.to_le_bytes());
        header.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
        header.extend_from_slice(&(SAMPLE_RATE * 4).to_le_bytes());
        header.extend_from_slice(&4u16.to_le_bytes());
        header.extend_from_slice(&16u16.to_le_bytes());
        header.extend_from_slice(b"data");
        header.extend_from_slice(&bytes.to_le_bytes());
        file.write_all(&header).map_err(failed)?;
        let window = (SAMPLE_RATE / PEAKS_PER_SECOND) as usize;
        let mut peaks = Vec::with_capacity((seconds * PEAKS_PER_SECOND as f64) as usize + 1);
        let mut at = 0i64;
        while at < total {
            let frames = (total - at).min(SAMPLE_RATE as i64) as usize;
            let samples = reader.read(at, frames)?;
            for chunk in samples.chunks(window * 2) {
                peaks.push((chunk.iter().map(|v| v.unsigned_abs()).max().unwrap_or(0) >> 7).min(255) as u8);
            }
            let raw: Vec<u8> = samples.iter().flat_map(|v| v.to_le_bytes()).collect();
            file.write_all(&raw).map_err(failed)?;
            at += frames as i64;
        }
        file.flush().map_err(failed)?;
        Ok(peaks)
    }

    pub fn waves(app: &AppHandle) -> Result<Vec<LaneWave>, String> {
        let state = app.state::<AppState>();
        // os sons que a linha de tempo usa (linha e média), e os que já estão preparados
        let (package, media, cache, seconds, wanted, files, mut ready) = {
            let guard = state.video_edit.lock().unwrap();
            let s = guard.as_ref().ok_or("não há vídeo em edição")?;
            let mut wanted: Vec<(EditTrack, i64)> = Vec::new();
            for lane in s.edit.timeline().lanes().iter().filter(|l| l.track != EditTrack::Video) {
                // (o som do vídeo original prepara-se sempre, mesmo que a linha tenha ficado sem clipes dele)
                for id in std::iter::once(0).chain(lane.clips.iter().map(|c| c.media)) {
                    if !wanted.contains(&(lane.track, id)) {
                        wanted.push((lane.track, id));
                    }
                }
            }
            let files: std::collections::HashMap<i64, PathBuf> = s.media_files().into_iter().collect();
            (s.package.clone(), s.media.clone(), s.cache.clone(), s.edit.timeline().source_duration(), wanted, files, s.waves.clone())
        };
        let in_file = audio_track_count(&media)?;
        for (track, id) in &wanted {
            if ready.iter().any(|w| w.track == *track && w.media == *id) {
                continue;
            }
            if *id == 0 {
                let Some(index) = audio_track_of(*track, in_file) else { continue };
                let wav = cache.join(format!("{}.wav", track_name(*track)));
                let peaks = extract(&media, index, seconds, &wav)?;
                ready.push(LaneWave { track: *track, media: 0, peaks, per_second: PEAKS_PER_SECOND, audio: wav.to_string_lossy().into_owned() });
            } else if let Some(file) = files.get(id) {
                // (um ficheiro que não se consegue ler fica sem onda e sem som, mas não impede o resto)
                if let Ok(peaks) = peaks_of(file) {
                    ready.push(LaneWave { track: *track, media: *id, peaks, per_second: PEAKS_PER_SECOND, audio: file.to_string_lossy().into_owned() });
                }
            }
        }
        let mut guard = state.video_edit.lock().unwrap();
        if let Some(s) = guard.as_mut().filter(|s| s.package == package) {
            s.waves = ready.clone();
        }
        Ok(ready.into_iter().filter(|w| wanted.contains(&(w.track, w.media))).collect())
    }

    /// «Inverter»: cada clipe do trecho é trocado por um ficheiro novo com esse bocado ao contrário.
    pub fn reverse(start: f64, end: f64, tracks: &[EditTrack], app: &AppHandle) -> Result<EditorView, String> {
        let state = app.state::<AppState>();
        let mut guard = state.video_edit.lock().unwrap();
        let s = guard.as_mut().ok_or("não há vídeo em edição")?;
        let (package, original) = (s.package.clone(), s.media.clone());
        let files: std::collections::HashMap<i64, PathBuf> = s.media_files().into_iter().collect();
        let in_file = audio_track_count(&original)?;
        let mut made = Vec::new();
        let result = s.edit.reverse(start, end, tracks, &mut |track, clip, id| {
            let source = if clip.media == 0 { original.clone() } else { files.get(&clip.media).cloned().ok_or("falta o ficheiro de um clipe")? };
            let name = if track == EditTrack::Video { format!("invertido-{id}-video.mp4") } else { format!("invertido-{id}-{}.m4a", track_name(track)) };
            let out = package.join(&name);
            if track == EditTrack::Video {
                videoexport::reverse_video(&source, clip.src.start, clip.src.end, &out)?;
            } else {
                let index = if clip.media == 0 { audio_track_of(track, in_file).ok_or("esta linha não tem som no vídeo original")? } else { 0 };
                videoexport::reverse_audio(&source, index, clip.src.start, clip.src.end, &out)?;
            }
            made.push(out);
            Ok(name)
        });
        if let Err(e) = result {
            // (o que já se tinha criado não chega a entrar na edição)
            made.iter().for_each(|f| drop(std::fs::remove_file(f)));
            return Err(format!("Não foi possível inverter: {e}"));
        }
        s.save();
        Ok(s.view())
    }

    /// «Importar música»: copia o ficheiro para dentro do pacote e põe-no na linha «Música», a começar em `at`.
    pub fn import_audio(path: &str, at: f64, app: &AppHandle) -> Result<EditorView, String> {
        let source = Path::new(path);
        let name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let seconds = AudioReader::open(source, 0).map(|r| r.seconds()).map_err(|_| format!("Não foi possível ler o áudio de {name}."))?;
        if seconds < 0.05 {
            return Err(format!("Não foi possível ler o áudio de {name}."));
        }
        let state = app.state::<AppState>();
        let mut guard = state.video_edit.lock().unwrap();
        let s = guard.as_mut().ok_or("não há vídeo em edição")?;
        let extension = source.extension().map(|x| x.to_string_lossy().to_lowercase()).filter(|x| !x.is_empty()).unwrap_or_else(|| "m4a".into());
        let file = format!("importado-{}-music.{extension}", s.edit.next_media());
        std::fs::copy(source, s.package.join(&file)).map_err(|e| format!("Não foi possível copiar o áudio: {e}"))?;
        s.edit.add_clip(EditTrack::Music, &file, seconds, at);
        s.save();
        Ok(s.view())
    }

    /// Uma narração a ser gravada: o microfone a escrever para um ficheiro dentro do pacote.
    pub struct Narration {
        capture: crate::audiorec::AudioCapture,
        done: std::sync::mpsc::Receiver<Result<f64, String>>,
        file: String,
    }

    pub fn narration_start(app: &AppHandle) -> Result<EditorView, String> {
        let state = app.state::<AppState>();
        let mut guard = state.video_edit.lock().unwrap();
        let s = guard.as_mut().ok_or("não há vídeo em edição")?;
        if s.narration.is_some() {
            return Ok(s.view());
        }
        let file = format!("narracao-{}-narration.m4a", s.edit.next_media());
        let path = s.package.join(&file);
        let (samples, inbox) = std::sync::mpsc::channel::<Vec<f32>>();
        let (report, done) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let result = (|| {
                let mut writer = mp4::M4aWriter::create(&path)?;
                let mut frame = 0i64;
                for block in inbox {
                    let pcm: Vec<i16> = block.iter().map(|v| (v.clamp(-1.0, 1.0) * 32767.0) as i16).collect();
                    if let Err(e) = writer.write_pcm(&pcm, frame) {
                        writer.discard();
                        return Err(e);
                    }
                    frame += (pcm.len() / 2) as i64;
                }
                writer.close()?;
                Ok(frame as f64 / SAMPLE_RATE as f64)
            })();
            let _ = report.send(result);
        });
        let capture = crate::audiorec::start(toth_core::audio::AudioSource::Microphone, move |block, _| {
            let _ = samples.send(block);
        })
        .map_err(|e| format!("O microfone não ligou. Confirme que há um microfone e que o Windows deixa as aplicações usá-lo (Definições › Privacidade e segurança › Microfone). ({e})"))?;
        s.narration = Some(Narration { capture, done, file });
        Ok(s.view())
    }

    /// Para a narração; com `keep`, entra na linha «Narração» a começar em `at`.
    pub fn narration_stop(at: f64, keep: bool, app: &AppHandle) -> Result<EditorView, String> {
        let state = app.state::<AppState>();
        let mut guard = state.video_edit.lock().unwrap();
        let s = guard.as_mut().ok_or("não há vídeo em edição")?;
        let Some(narration) = s.narration.take() else { return Ok(s.view()) };
        let Narration { capture, done, file } = narration;
        // (parar o microfone fecha o ficheiro)
        drop(capture);
        let seconds = done.recv().unwrap_or_else(|_| Err("a gravação da narração parou".into()));
        let path = s.package.join(&file);
        match seconds {
            Ok(seconds) if keep && seconds >= 0.2 => {
                s.edit.add_clip(EditTrack::Narration, &file, seconds, at);
                s.save();
            }
            Ok(_) => {
                let _ = std::fs::remove_file(path);
            }
            Err(e) => {
                let _ = std::fs::remove_file(path);
                return Err(format!("Não foi possível gravar a narração: {e}"));
            }
        }
        Ok(s.view())
    }

    /// Larga a narração em curso (ao fechar o editor) sem a guardar.
    pub fn narration_discard(session: &mut EditSession) {
        if let Some(Narration { capture, done, file }) = session.narration.take() {
            drop(capture);
            let _ = done.recv();
            let _ = std::fs::remove_file(session.package.join(file));
        }
    }

    /// Uma imagem do vídeo guardado, para a miniatura da biblioteca.
    fn poster(media: &Path, package: &Path) {
        let Ok(mut reader) = VideoReader::open(media) else { return };
        let (w, h) = (reader.width as usize, reader.height as usize);
        let at = (reader.seconds / 2.0).min(1.0);
        if let Ok(Some(frame)) = reader.frame_at(at) {
            let rgba = toth_core::recording::nv12_to_rgba(frame, w, h, w, h);
            if let Some(image) = image::RgbaImage::from_raw(w as u32, h as u32, rgba) {
                videocap::write_poster(package, &image);
            }
        }
    }

    /// O que é preciso para compor as imagens: a tela, as anotações pela ordem em que se desenham (a do documento
    /// das anotações) e as zonas a pixelizar ou desfocar.
    struct Drawing {
        output: Option<(f64, f64)>,
        rotation: f64,
        overlays: Vec<toth_core::videoedit::VideoOverlay>,
        veils: std::collections::HashMap<toth_core::Uuid, toth_core::videofx::Veil>,
        layers: std::collections::HashMap<toth_core::Uuid, toth_core::videofx::Layer>,
    }

    fn drawing(s: &EditSession) -> Drawing {
        use toth_core::Shape;
        use toth_core::videofx::Veil;
        let (output, rotation) = s.edit.output();
        let mut overlays = Vec::new();
        let mut veils = std::collections::HashMap::new();
        if let Ok(doc) = toth_core::package::read_path(s.package.join(ANNOTATIONS_FILE)) {
            let mut annotations: Vec<_> = doc.annotations().iter().collect();
            annotations.sort_by_key(|a| a.z);
            for a in annotations {
                let Some(overlay) = s.edit.overlays().iter().find(|o| o.id == a.id) else { continue };
                overlays.push(overlay.clone());
                match &a.shape {
                    Shape::Blur { origin, width, height, radius } => drop(veils.insert(a.id, Veil { x: origin.x, y: origin.y, width: *width, height: *height, amount: *radius, gaussian: false })),
                    Shape::Gaussian { origin, width, height, intensity } => drop(veils.insert(a.id, Veil { x: origin.x, y: origin.y, width: *width, height: *height, amount: *intensity, gaussian: true })),
                    _ => {}
                }
            }
        }
        Drawing { output, rotation, overlays, veils, layers: s.layers.clone() }
    }

    #[derive(Serialize)]
    #[serde(rename_all = "camelCase")]
    pub struct AnnotationsInfo {
        /// O pacote das anotações, pronto a abrir no editor de imagem.
        path: String,
    }

    /// Modo «Anotar»: prepara o pacote das anotações com a imagem do vídeo no instante `at` como fundo, e só com
    /// as anotações ativas nesse instante à vista.
    pub fn annotate_enter(at: f64, app: &AppHandle) -> Result<AnnotationsInfo, String> {
        let state = app.state::<AppState>();
        let guard = state.video_edit.lock().unwrap();
        let s = guard.as_ref().ok_or("não há vídeo em edição")?;
        let files: std::collections::HashMap<i64, PathBuf> = s.media_files().into_iter().collect();
        let file_of = |id: i64| files.get(&id).cloned();
        let (timeline, enabled) = (s.edit.timeline().clone(), s.edit.enabled().to_vec());
        let (output, rotation) = s.edit.output();
        let (none_layers, none_veils) = (Default::default(), Default::default());
        let plan = videoexport::Plan { source: &s.media, timeline: &timeline, enabled: &enabled, media: &file_of, volume: &|_| 1.0, fade: &|_| 0.0, output, rotation, overlays: &[], layers: &none_layers, veils: &none_veils };
        let last = (timeline.duration() - toth_core::videoedit::FRAME / 2.0).max(0.0);
        let (rgba, width, height) = videoexport::canvas_frame(&plan, at.clamp(0.0, last))?;
        let image = image::RgbaImage::from_raw(width, height, rgba).ok_or("não foi possível preparar a imagem do vídeo")?;
        let png = crate::capture::encode_png(&image)?;
        let path = s.package.join(ANNOTATIONS_FILE);
        let failed = |e: toth_core::CoreError| format!("Não foi possível abrir as anotações do vídeo: {e}");
        let mut doc = toth_core::package::read_path(&path).unwrap_or_else(|_| toth_core::CaptureDocument::new(width as f64, height as f64));
        doc.canvas_width = width as f64;
        doc.canvas_height = height as f64;
        doc.auto_expand = false;
        doc.work_area = None;
        doc.image_frame = None;
        // só as anotações ativas neste instante se veem (e editam); as outras ficam ocultas até se sair
        for mut a in doc.annotations().to_vec() {
            let active = s.edit.overlays().iter().find(|o| o.id == a.id).is_none_or(|o| o.contains(at));
            if a.visible != active {
                a.visible = active;
                doc.update(a);
            }
        }
        let encoded = toth_core::package::encode(&doc).map_err(failed)?;
        if path.exists() {
            let mut container = toth_core::CaptureContainer::open(&path).map_err(failed)?;
            container.write(toth_core::package::DOCUMENT_FILE, encoded).map_err(failed)?;
            container.write(toth_core::package::ORIGINAL_FILE, png).map_err(failed)?;
            container.flush().map_err(failed)?;
        } else {
            let entries = std::collections::BTreeMap::from([(toth_core::package::DOCUMENT_FILE.to_string(), encoded), (toth_core::package::ORIGINAL_FILE.to_string(), png)]);
            toth_core::CaptureContainer::create_archive(&path, &entries).map_err(failed)?;
        }
        Ok(AnnotationsInfo { path: path.to_string_lossy().into_owned() })
    }

    /// Sai do modo «Anotar»: as anotações novas ganham tempos a partir de `at`, as apagadas perdem-nos, e todas
    /// voltam a ficar à vista no pacote.
    pub fn annotate_leave(at: f64, app: &AppHandle) -> Result<EditorView, String> {
        let state = app.state::<AppState>();
        // (o editor de imagem larga o pacote: daqui em diante quem lhe mexe é o editor de vídeo)
        *state.session.lock().unwrap() = None;
        let mut guard = state.video_edit.lock().unwrap();
        let s = guard.as_mut().ok_or("não há vídeo em edição")?;
        let path = s.package.join(ANNOTATIONS_FILE);
        if let Ok(mut doc) = toth_core::package::read_path(&path) {
            let ids: Vec<toth_core::Uuid> = doc.annotations().iter().map(|a| a.id).collect();
            let hidden: Vec<_> = doc.annotations().iter().filter(|a| !a.visible).cloned().collect();
            if !hidden.is_empty() {
                for mut a in hidden {
                    a.visible = true;
                    doc.update(a);
                }
                let _ = toth_core::package::write_path(&doc, None, &path);
            }
            if s.edit.sync_overlays(&ids, at) {
                s.save();
            }
        }
        Ok(s.view())
    }

    /// Tira uma anotação do vídeo: sai do pacote das anotações e perde os tempos.
    pub fn remove_annotation(id: &str, app: &AppHandle) -> Result<EditorView, String> {
        let id = toth_core::Uuid::parse_str(id).map_err(|e| e.to_string())?;
        let state = app.state::<AppState>();
        *state.session.lock().unwrap() = None;
        let mut guard = state.video_edit.lock().unwrap();
        let s = guard.as_mut().ok_or("não há vídeo em edição")?;
        let path = s.package.join(ANNOTATIONS_FILE);
        let mut doc = toth_core::package::read_path(&path).map_err(|e| format!("Não foi possível abrir as anotações do vídeo: {e}"))?;
        doc.remove(id);
        toth_core::package::write_path(&doc, None, &path).map_err(|e| format!("Não foi possível guardar as anotações do vídeo: {e}"))?;
        let ids: Vec<toth_core::Uuid> = doc.annotations().iter().map(|a| a.id).collect();
        if s.edit.sync_overlays(&ids, 0.0) {
            s.save();
        }
        s.layers.remove(&id);
        Ok(s.view())
    }

    /// Guarda o desenho de uma anotação (uma camada RGBA pintada pela interface), para o ficheiro final.
    pub fn set_layer(id: &str, x: i32, y: i32, width: u32, height: u32, rgba: Vec<u8>, app: &AppHandle) -> Result<(), String> {
        let id = toth_core::Uuid::parse_str(id).map_err(|e| e.to_string())?;
        if rgba.len() != (width as usize) * (height as usize) * 4 {
            return Err("camada com o tamanho errado".into());
        }
        let state = app.state::<AppState>();
        let mut guard = state.video_edit.lock().unwrap();
        let s = guard.as_mut().ok_or("não há vídeo em edição")?;
        s.layers.insert(id, toth_core::videofx::Layer { x, y, width, height, rgba });
        Ok(())
    }

    pub fn clear_layers(app: &AppHandle) {
        if let Some(s) = app.state::<AppState>().video_edit.lock().unwrap().as_mut() {
            s.layers.clear();
        }
    }

    /// A imagem do instante `at` guardada como captura nova na biblioteca (para anotar e partilhar como imagem).
    pub fn frame_capture(at: f64, app: &AppHandle) -> Result<String, String> {
        let state = app.state::<AppState>();
        let (media, timeline, enabled, files, output, rotation) = {
            let guard = state.video_edit.lock().unwrap();
            let s = guard.as_ref().ok_or("não há vídeo em edição")?;
            let files: std::collections::HashMap<i64, PathBuf> = s.media_files().into_iter().collect();
            (s.media.clone(), s.edit.timeline().clone(), s.edit.enabled().to_vec(), files, s.edit.output().0, s.edit.output().1)
        };
        let file_of = |id: i64| files.get(&id).cloned();
        let (none_layers, none_veils) = (Default::default(), Default::default());
        let plan = videoexport::Plan { source: &media, timeline: &timeline, enabled: &enabled, media: &file_of, volume: &|_| 1.0, fade: &|_| 0.0, output, rotation, overlays: &[], layers: &none_layers, veils: &none_veils };
        let last = (timeline.duration() - toth_core::videoedit::FRAME / 2.0).max(0.0);
        let (rgba, width, height) = videoexport::canvas_frame(&plan, at.clamp(0.0, last))?;
        let image = image::RgbaImage::from_raw(width, height, rgba).ok_or("não foi possível preparar a imagem do vídeo")?;
        let made = crate::capture::save_new(&shots::library_folder(app)?, &image, false)?;
        Ok(made.to_string_lossy().into_owned())
    }

    /// `range`: só esse trecho da linha de tempo (o que está marcado na barra); `None`: o vídeo todo.
    pub fn export(format: &str, destination: Option<String>, range: Option<(f64, f64)>, app: &AppHandle) -> Result<String, String> {
        let state = app.state::<AppState>();
        let (media, package, timeline, enabled, cancel, files, volumes, fades, draw) = {
            let guard = state.video_edit.lock().unwrap();
            let s = guard.as_ref().ok_or("não há vídeo em edição")?;
            s.cancel.store(false, Ordering::SeqCst);
            let tracks = s.edit.timeline().tracks();
            let files: std::collections::HashMap<i64, PathBuf> = s.media_files().into_iter().collect();
            let volumes: Vec<(EditTrack, f64)> = tracks.iter().map(|t| (*t, s.edit.volume(*t))).collect();
            let fades: Vec<(EditTrack, f64)> = tracks.iter().map(|t| (*t, s.edit.fade(*t))).collect();
            (s.media.clone(), s.package.clone(), s.edit.timeline().clone(), s.edit.enabled().to_vec(), s.cancel.clone(), files, volumes, fades, drawing(s))
        };
        let mut timeline = timeline;
        let mut draw = draw;
        if let Some((start, end)) = range {
            // fica só o trecho: tira-se o que vem depois e o que vem antes (e as anotações acompanham)
            let (start, end) = (start.max(0.0), end.min(timeline.duration()));
            if end - start < toth_core::videoedit::FRAME {
                return Err("O trecho marcado é curto demais.".into());
            }
            let tracks = timeline.tracks();
            timeline.remove(toth_core::timeline::TimeSpan::new(end, timeline.duration().max(end)), &tracks, true);
            timeline.remove(toth_core::timeline::TimeSpan::new(0.0, start), &tracks, true);
            draw.overlays.retain(|o| o.end > start && o.start < end);
            for o in draw.overlays.iter_mut() {
                o.start = (o.start - start).max(0.0);
                o.end = (o.end - start).min(end - start);
            }
        }
        let lookup = |list: &[(EditTrack, f64)], track: EditTrack, default: f64| list.iter().find(|v| v.0 == track).map(|v| v.1).unwrap_or(default);
        let (file_of, volume_of, fade_of) = (|id: i64| files.get(&id).cloned(), |t: EditTrack| lookup(&volumes, t, 1.0), |t: EditTrack| lookup(&fades, t, 0.0));
        let plan = videoexport::Plan { source: &media, timeline: &timeline, enabled: &enabled, media: &file_of, volume: &volume_of, fade: &fade_of, output: draw.output, rotation: draw.rotation, overlays: &draw.overlays, layers: &draw.layers, veils: &draw.veils };
        let last = std::sync::Mutex::new(-1i64);
        let progress = |fraction: f64| {
            // (de 1 em 1 %)
            let percent = (fraction * 100.0) as i64;
            let mut seen = last.lock().unwrap();
            if percent != *seen {
                *seen = percent;
                let _ = app.emit_to("main", "video-export-progress", fraction);
            }
        };
        match format {
            "mp4" => {
                let temp = std::env::temp_dir().join(format!("toth-editado-{}-{}.mp4", std::process::id(), chrono::Local::now().format("%H%M%S%3f")));
                videoexport::export(&plan, Format::Mp4, &temp, &progress, &cancel)?;
                let stem = package.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
                let made = videocap::make_package(&shots::library_folder(app)?, &temp, &edited_name(&stem));
                let _ = std::fs::remove_file(&temp);
                let made = made?;
                if let Some(file) = videocap::media_file(&made) {
                    if let Ok(info) = mp4::probe(&file) {
                        videocap::write_extras(&made, videocap::VideoInfo { seconds: info.seconds, width: info.width, height: info.height }, None);
                    }
                    poster(&file, &made);
                }
                Ok(made.to_string_lossy().into_owned())
            }
            "file" => {
                // «Exportar»: um MP4 onde o utilizador escolheu. Sem nada editado nem marcado é o próprio vídeo,
                // copiado tal e qual (não se volta a codificar).
                let destination = destination.ok_or("falta escolher onde guardar")?;
                let untouched = range.is_none() && !timeline.is_edited() && draw.output.is_none() && draw.rotation == 0.0 && draw.overlays.is_empty() && timeline.tracks().iter().all(|t| enabled.contains(t) && (volume_of(*t) - 1.0).abs() < 1e-9 && fade_of(*t) <= 0.0);
                if untouched {
                    std::fs::copy(&media, &destination).map_err(|e| format!("Não foi possível exportar o vídeo: {e}"))?;
                } else {
                    videoexport::export(&plan, Format::Mp4, Path::new(&destination), &progress, &cancel)?;
                }
                Ok(destination)
            }
            "gif" | "audio" => {
                let destination = destination.ok_or("falta escolher onde guardar")?;
                let kind = if format == "gif" { Format::Gif } else { Format::Audio };
                videoexport::export(&plan, kind, Path::new(&destination), &progress, &cancel)?;
                Ok(destination)
            }
            other => Err(format!("formato desconhecido: {other}")),
        }
    }

    pub fn was_cancelled(error: &str) -> bool {
        videoexport::was_cancelled(error)
    }
}

/// Abre um vídeo da biblioteca no editor.
#[tauri::command(async)]
pub fn video_edit_open(path: String, app: AppHandle) -> Result<EditorView, String> {
    #[cfg(video)]
    return imp::open(&path, &app);
    #[cfg(not(video))]
    {
        let _ = (path, app);
        Err(NO_EDITOR.into())
    }
}

/// Aplica uma operação de edição e devolve o estado novo. Cada alteração fica logo guardada no pacote.
#[tauri::command]
pub fn video_edit(op: VideoOp, state: State<AppState>) -> Result<EditorView, String> {
    let mut guard = state.video_edit.lock().unwrap();
    let session = guard.as_mut().ok_or("não há vídeo em edição")?;
    if session.edit.apply(op) {
        session.save();
    }
    Ok(session.view())
}

/// Onde um bloco arrastado deve pousar: a junção mais próxima (em tempo de antes de mover).
#[tauri::command]
pub fn video_edit_snap(start: f64, end: f64, tracks: Vec<EditTrack>, at: f64, state: State<AppState>) -> Result<f64, String> {
    let guard = state.video_edit.lock().unwrap();
    let session = guard.as_ref().ok_or("não há vídeo em edição")?;
    Ok(session.edit.timeline().snap_drop(toth_core::timeline::TimeSpan::new(start, end), &tracks, at))
}

/// O som de cada linha de áudio (para tocar na pré-visualização) e a sua onda. Demora um pouco em vídeos longos.
#[tauri::command(async)]
pub fn video_edit_waves(app: AppHandle) -> Result<Vec<LaneWave>, String> {
    #[cfg(video)]
    return imp::waves(&app);
    #[cfg(not(video))]
    {
        let _ = app;
        Err(NO_EDITOR.into())
    }
}

/// «Inverter» o trecho marcado (cria ficheiros novos dentro do pacote com esse bocado ao contrário).
#[tauri::command(async)]
pub fn video_edit_reverse(start: f64, end: f64, tracks: Vec<EditTrack>, app: AppHandle) -> Result<EditorView, String> {
    #[cfg(video)]
    return imp::reverse(start, end, &tracks, &app);
    #[cfg(not(video))]
    {
        let _ = (start, end, tracks, app);
        Err(NO_EDITOR.into())
    }
}

/// «Importar música»: põe um ficheiro de áudio na linha «Música», a começar em `at`.
#[tauri::command(async)]
pub fn video_edit_import_audio(path: String, at: f64, app: AppHandle) -> Result<EditorView, String> {
    #[cfg(video)]
    return imp::import_audio(&path, at, &app);
    #[cfg(not(video))]
    {
        let _ = (path, at, app);
        Err(NO_EDITOR.into())
    }
}

/// Modo «Anotar»: prepara o pacote das anotações com a imagem do instante `at` e devolve o seu caminho, para se
/// abrir no editor de imagem.
#[cfg(video)]
#[tauri::command(async)]
pub fn video_annotate_enter(at: f64, app: AppHandle) -> Result<imp::AnnotationsInfo, String> {
    imp::annotate_enter(at, &app)
}

#[cfg(not(video))]
#[tauri::command(async)]
pub fn video_annotate_enter(at: f64, app: AppHandle) -> Result<(), String> {
    let _ = (at, app);
    Err(NO_EDITOR.into())
}

/// Sai do modo «Anotar» e acerta os tempos das anotações com o que ficou no pacote.
#[tauri::command(async)]
pub fn video_annotate_leave(at: f64, app: AppHandle) -> Result<EditorView, String> {
    #[cfg(video)]
    return imp::annotate_leave(at, &app);
    #[cfg(not(video))]
    {
        let _ = (at, app);
        Err(NO_EDITOR.into())
    }
}

/// Tira uma anotação do vídeo.
#[tauri::command(async)]
pub fn video_annotation_remove(id: String, app: AppHandle) -> Result<EditorView, String> {
    #[cfg(video)]
    return imp::remove_annotation(&id, &app);
    #[cfg(not(video))]
    {
        let _ = (id, app);
        Err(NO_EDITOR.into())
    }
}

/// Recebe o desenho de uma anotação (RGBA no corpo; identificador, posição e tamanho nos cabeçalhos). Sem
/// identificador, esquece todas as camadas (antes de as mandar de novo).
#[tauri::command]
pub fn video_edit_layer(request: tauri::ipc::Request, app: AppHandle) -> Result<(), String> {
    #[cfg(video)]
    {
        let header = |name: &str| request.headers().get(name).and_then(|v| v.to_str().ok()).map(str::to_string);
        let Some(id) = header("id") else {
            imp::clear_layers(&app);
            return Ok(());
        };
        let number = |name: &str| header(name).and_then(|v| v.parse::<i64>().ok()).ok_or(format!("falta {name}"));
        let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else { return Err("esperavam-se os píxeis da camada".into()) };
        imp::set_layer(&id, number("x")? as i32, number("y")? as i32, number("width")? as u32, number("height")? as u32, bytes.clone(), &app)
    }
    #[cfg(not(video))]
    {
        let _ = (request, app);
        Err(NO_EDITOR.into())
    }
}

/// Começa a gravar uma narração com o microfone.
#[tauri::command(async)]
pub fn video_edit_narration_start(app: AppHandle) -> Result<EditorView, String> {
    #[cfg(video)]
    return imp::narration_start(&app);
    #[cfg(not(video))]
    {
        let _ = app;
        Err(NO_EDITOR.into())
    }
}

/// Para a narração: com `keep`, entra na linha «Narração» a começar em `at`; sem, é deitada fora.
#[tauri::command(async)]
pub fn video_edit_narration_stop(at: f64, keep: bool, app: AppHandle) -> Result<EditorView, String> {
    #[cfg(video)]
    return imp::narration_stop(at, keep, &app);
    #[cfg(not(video))]
    {
        let _ = (at, keep, app);
        Err(NO_EDITOR.into())
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Exported {
    /// O pacote novo (MP4) ou o ficheiro guardado (GIF, áudio). `None` se foi interrompido.
    path: Option<String>,
}

/// Guarda o vídeo editado: `mp4` cria um vídeo novo na biblioteca; `file` (um MP4), `gif` e `audio` vão para
/// `destination`. Com `start` e `end`, só esse trecho.
#[tauri::command(async)]
pub fn video_edit_export(format: String, destination: Option<String>, start: Option<f64>, end: Option<f64>, app: AppHandle) -> Result<Exported, String> {
    #[cfg(video)]
    return match imp::export(&format, destination, start.zip(end), &app) {
        Ok(path) => Ok(Exported { path: Some(path) }),
        Err(e) if imp::was_cancelled(&e) => Ok(Exported { path: None }),
        Err(e) => Err(e),
    };
    #[cfg(not(video))]
    {
        let _ = (format, destination, start, end, app);
        Err(NO_EDITOR.into())
    }
}

/// «Guardar imagem»: a imagem do instante `at` passa a ser uma captura nova na biblioteca. Devolve o seu caminho.
#[tauri::command(async)]
pub fn video_edit_frame(at: f64, app: AppHandle) -> Result<String, String> {
    #[cfg(video)]
    return imp::frame_capture(at, &app);
    #[cfg(not(video))]
    {
        let _ = (at, app);
        Err(NO_EDITOR.into())
    }
}

#[tauri::command]
pub fn video_edit_export_cancel(state: State<AppState>) {
    if let Some(session) = state.video_edit.lock().unwrap().as_ref() {
        session.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    }
}

/// Fecha o editor (a edição já está guardada no pacote).
#[tauri::command]
pub fn video_edit_close(state: State<AppState>) {
    #[allow(unused_mut)]
    if let Some(mut session) = state.video_edit.lock().unwrap().take() {
        session.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
        #[cfg(video)]
        imp::narration_discard(&mut session);
        close_session(session);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use EditTrack::{Microphone, System, Video};

    #[test]
    fn lanes_follow_the_audio_tracks_of_the_file() {
        assert_eq!(lanes_for(3), [Video, System, Microphone]);
        assert_eq!(lanes_for(1), [Video, System]);
        assert_eq!(lanes_for(0), [Video]);
        assert_eq!(lanes_for(2), [Video, System]);
    }

    #[test]
    fn edited_videos_get_the_suffix_once() {
        assert_eq!(edited_name("Toth_2026-01-02_03.04.05"), "Toth_2026-01-02_03.04.05_editado");
        assert_eq!(edited_name("Toth_2026-01-02_03.04.05_editado"), "Toth_2026-01-02_03.04.05_editado");
    }
}
