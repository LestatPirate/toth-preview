// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O motor de gravação com um escritor falso e um relógio simulado.

use toth_core::audio::{AudioChunk, AudioSource};
use toth_core::recording::{RecordingEngine, RecordingSink};

#[derive(Default)]
struct Fake {
    video: Vec<f64>,
    audio: Vec<AudioChunk>,
    finished: Option<f64>,
    cancelled: bool,
    fail_video_at: Option<usize>,
}

impl RecordingSink for Fake {
    fn video(&mut self, bgra: &[u8], seconds: f64) -> Result<(), String> {
        assert_eq!(bgra.len(), 16);
        if self.fail_video_at == Some(self.video.len()) {
            return Err("disco cheio".into());
        }
        self.video.push(seconds);
        Ok(())
    }
    fn audio(&mut self, chunk: &AudioChunk) -> Result<(), String> {
        self.audio.push(chunk.clone());
        Ok(())
    }
    fn finish(&mut self, end: f64) -> Result<(), String> {
        self.finished = Some(end);
        Ok(())
    }
    fn cancel(&mut self) {
        self.cancelled = true;
    }
}

const FRAME: [u8; 16] = [0; 16];

fn constant(value: f32, frames: usize) -> Vec<f32> {
    vec![value; frames * 2]
}

/// A amostra (canal esquerdo) da mistura na posição `frame`.
fn mixed_at(audio: &[AudioChunk], frame: i64) -> f32 {
    audio.iter().find(|c| frame >= c.frame && frame < c.frame + (c.mixed.len() / 2) as i64).map(|c| c.mixed[((frame - c.frame) * 2) as usize]).unwrap_or(f32::NAN)
}

#[test]
fn video_and_audio_follow_the_clock_and_pauses_are_cut_out() {
    let mut e = RecordingEngine::new(Fake::default(), true, false);
    // 2 s a gravar, 3 s em pausa, 2 s a gravar: 30 fotogramas e 100 blocos de áudio (480 frames) por segundo
    let host = 1000.0;
    for i in 0..(7 * 300) {
        let now = host + i as f64 / 300.0;
        if i == 600 {
            e.pause(now);
            assert!(e.is_paused());
        }
        if i == 1500 {
            e.resume(now);
        }
        if i % 10 == 0 {
            e.ingest_video(&FRAME, now);
        }
        if i % 3 == 0 {
            let value = if i < 600 { 0.25 } else { 0.5 };
            e.ingest_audio(AudioSource::System, &constant(value, 480), now);
        }
        e.pump(now);
    }
    assert!((e.elapsed(host + 7.0) - 4.0).abs() < 0.02, "tempo gravado: {}", e.elapsed(host + 7.0));
    let end = e.finish(host + 7.0, false).unwrap();
    assert!((end - 4.0).abs() < 0.05, "duração {end}");
    let s = e.sink();
    assert_eq!(s.finished, Some(end));
    assert_eq!(s.video.len(), 120, "os fotogramas da pausa não entram");
    assert!(s.video.windows(2).all(|w| w[1] > w[0]), "tempos sempre a crescer");
    assert!(s.video.windows(2).all(|w| w[1] - w[0] < 0.05), "sem buraco no sítio da pausa");
    // o áudio é contínuo e cobre a duração; o de antes da pausa encosta ao de depois
    let frames: i64 = s.audio.iter().map(|c| (c.mixed.len() / 2) as i64).sum();
    assert!((frames - 4 * 48_000).abs() <= 2_000, "áudio: {frames} frames");
    assert!(s.audio.windows(2).all(|w| w[1].frame == w[0].frame + 960));
    assert!((mixed_at(&s.audio, 48_000) - 0.25).abs() < 1e-6);
    assert!((mixed_at(&s.audio, 3 * 48_000) - 0.5).abs() < 1e-6);
    assert!(s.audio.iter().all(|c| c.microphone.iter().all(|v| *v == 0.0)), "microfone desligado: silêncio na faixa dele");
}

#[test]
fn nothing_is_recorded_before_the_first_frame() {
    let mut e = RecordingEngine::new(Fake::default(), true, true);
    e.ingest_audio(AudioSource::System, &constant(0.3, 480), 10.0);
    e.pump(10.5);
    assert_eq!(e.elapsed(11.0), 0.0);
    assert!(e.sink().audio.is_empty());
    assert_eq!(e.finish(12.0, false), Err("Não chegou nenhuma imagem do ecrã: o vídeo ficou vazio.".to_string()));
    assert!(e.sink().cancelled && e.sink().finished.is_none());
}

#[test]
fn discarding_cancels_the_file() {
    let mut e = RecordingEngine::new(Fake::default(), false, false);
    e.ingest_video(&FRAME, 5.0);
    e.ingest_video(&FRAME, 5.1);
    assert_eq!(e.finish(6.0, true), Ok(0.0));
    assert!(e.sink().cancelled && e.sink().finished.is_none());
    assert!(!e.ingest_video(&FRAME, 6.5), "depois de terminar não entra mais nada");
}

#[test]
fn a_source_switched_on_later_only_enters_from_there() {
    let mut e = RecordingEngine::new(Fake::default(), true, false);
    for i in 0..300 {
        let now = 50.0 + i as f64 / 100.0;
        if i == 100 {
            e.set_enabled(AudioSource::Microphone, true);
            assert!(e.is_enabled(AudioSource::Microphone));
        }
        if i % 3 == 0 {
            e.ingest_video(&FRAME, now);
        }
        e.ingest_audio(AudioSource::System, &constant(0.1, 480), now);
        e.ingest_audio(AudioSource::Microphone, &constant(0.2, 480), now);
        e.pump(now);
    }
    e.finish(53.0, false).unwrap();
    let s = e.sink();
    assert!((mixed_at(&s.audio, 24_000) - 0.1).abs() < 1e-6, "antes: só o sistema");
    assert!((mixed_at(&s.audio, 2 * 48_000) - 0.3).abs() < 1e-6, "depois: os dois somados");
    let mic_at = |frame: i64| s.audio.iter().find(|c| frame >= c.frame && frame < c.frame + 960).map(|c| c.microphone[((frame - c.frame) * 2) as usize]).unwrap();
    assert_eq!(mic_at(24_000), 0.0);
    assert!((mic_at(2 * 48_000) - 0.2).abs() < 1e-6);
}

#[test]
fn a_writer_failure_stops_the_recording_and_is_reported() {
    let mut e = RecordingEngine::new(Fake { fail_video_at: Some(2), ..Fake::default() }, false, false);
    assert!(e.ingest_video(&FRAME, 1.0));
    assert!(e.ingest_video(&FRAME, 1.1));
    assert!(!e.ingest_video(&FRAME, 1.2));
    assert_eq!(e.failure(), Some("disco cheio"));
    assert!(!e.ingest_video(&FRAME, 1.3));
    assert_eq!(e.frames_written(), 2);
    assert_eq!(e.finish(2.0, false), Err("disco cheio".to_string()));
    assert!(e.sink().cancelled);
}

#[test]
fn bgra_becomes_nv12_in_limited_range() {
    use toth_core::recording::bgra_to_nv12;
    // 4×2: branco, preto, vermelho e azul em blocos de 2×2... aqui dois blocos: branco e vermelho
    let (white, red) = ([255u8, 255, 255, 255], [0u8, 0, 255, 255]);
    let mut bgra = Vec::new();
    for _ in 0..2 {
        bgra.extend_from_slice(&white);
        bgra.extend_from_slice(&white);
        bgra.extend_from_slice(&red);
        bgra.extend_from_slice(&red);
    }
    let mut out = Vec::new();
    bgra_to_nv12(&bgra, 4, 2, &mut out);
    assert_eq!(out.len(), 4 * 2 * 3 / 2);
    assert_eq!(&out[0..4], &[235, 235, 63, 63], "Y: branco 235, vermelho 63");
    assert_eq!(&out[8..10], &[128, 128], "branco não tem cor");
    assert_eq!(&out[10..12], &[102, 240], "vermelho: U baixo, V no máximo");
    let black = vec![0u8; 2 * 2 * 4];
    bgra_to_nv12(&black, 2, 2, &mut out);
    assert_eq!(out, [16, 16, 16, 16, 128, 128]);
}
#[test]
fn nv12_comes_back_as_the_same_colours() {
    use toth_core::recording::{bgra_to_nv12, nv12_to_rgba};
    // quatro blocos de 2×2: vermelho, verde, azul e cinzento
    let colours = [[255u8, 0, 0], [0, 255, 0], [0, 0, 255], [128, 128, 128]];
    let mut bgra = vec![0u8; 8 * 2 * 4];
    for y in 0..2 {
        for x in 0..8 {
            let [r, g, b] = colours[x / 2];
            bgra[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4].copy_from_slice(&[b, g, r, 255]);
        }
    }
    let mut nv12 = Vec::new();
    bgra_to_nv12(&bgra, 8, 2, &mut nv12);
    let rgba = nv12_to_rgba(&nv12, 8, 2, 8, 2);
    for (i, colour) in colours.iter().enumerate() {
        let px = &rgba[i * 2 * 4..i * 2 * 4 + 4];
        for c in 0..3 {
            assert!((px[c] as i32 - colour[c] as i32).abs() <= 4, "bloco {i}: {px:?} em vez de {colour:?}");
        }
        assert_eq!(px[3], 255);
    }
    // reduzida a metade: um píxel por bloco
    let small = nv12_to_rgba(&nv12, 8, 2, 4, 1);
    assert!(small[0] > 250 && small[5] > 250 && small[10] > 250);
}