// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Mistura de áudio e linha do tempo da gravação de vídeo. Os testes do misturador são os do Mac (`AudioMixerTests`).

use toth_core::audio::{AudioChunk, AudioMixer, AudioSource, RecordingClock, video_bitrate, video_size};

/// Tom estéreo intercalado (`freq` Hz) com `frames` frames a começar na posição `from`.
fn tone(freq: f64, from: i64, frames: usize, amp: f32) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    for i in 0..frames {
        let v = amp * (2.0 * std::f64::consts::PI * freq * (from + i as i64) as f64 / 48_000.0).sin() as f32;
        out[2 * i] = v;
        out[2 * i + 1] = v;
    }
    out
}

/// Energia do tom `freq` (Goertzel) num trecho do canal esquerdo da mistura, normalizada pelo comprimento.
fn energy(chunks: &[AudioChunk], freq: f64, frames: std::ops::RangeInclusive<i64>) -> f64 {
    let mut s = Vec::new();
    for c in chunks {
        for i in 0..c.mixed.len() / 2 {
            if frames.contains(&(c.frame + i as i64)) {
                s.push(c.mixed[2 * i] as f64);
            }
        }
    }
    if s.is_empty() {
        return 0.0;
    }
    let k = 2.0 * (2.0 * std::f64::consts::PI * freq / 48_000.0).cos();
    let (mut a, mut b) = (0.0, 0.0);
    for x in &s {
        let n = x + k * a - b;
        b = a;
        a = n;
    }
    (a * a + b * b - k * a * b) / (s.len() * s.len()) as f64
}

fn joined(chunks: &[AudioChunk]) -> i64 {
    chunks.iter().map(|c| (c.mixed.len() / 2) as i64).sum()
}

#[test]
fn both_sources_are_mixed_and_aligned() {
    let mut m = AudioMixer::new(true, true);
    let mut out = Vec::new();
    let mut f = 0;
    while f < 48_000 {
        m.push(AudioSource::System, &tone(440.0, f, 1024, 0.4), f);
        m.push(AudioSource::Microphone, &tone(880.0, f, 1024, 0.4), f);
        f += 1024;
        m.advance(f);
        out.extend(m.pop(false));
    }
    out.extend(m.pop(true));
    assert!(joined(&out) >= 48_000);
    assert!(energy(&out, 440.0, 4_800..=43_200) > 0.01 && energy(&out, 880.0, 4_800..=43_200) > 0.01);
    assert!(energy(&out, 1_500.0, 4_800..=43_200) < 0.001, "nenhum tom estranho");
    // cada fonte também sai sozinha, para as faixas separadas
    assert!(out.iter().any(|c| c.system.iter().any(|v| *v != 0.0)) && out.iter().any(|c| c.microphone.iter().any(|v| *v != 0.0)));
}

#[test]
fn microphone_can_be_switched_off_and_on_anytime() {
    let mut m = AudioMixer::new(true, true);
    let mut out = Vec::new();
    let mut f = 0;
    while f < 96_000 {
        if f == 32_768 {
            m.set_enabled(AudioSource::Microphone, false);
        }
        if f == 65_536 {
            m.set_enabled(AudioSource::Microphone, true);
        }
        m.push(AudioSource::System, &tone(440.0, f, 1024, 0.4), f);
        m.push(AudioSource::Microphone, &tone(880.0, f, 1024, 0.4), f);
        f += 1024;
        m.advance(f);
        out.extend(m.pop(false));
    }
    out.extend(m.pop(true));
    assert!(energy(&out, 880.0, 2_000..=30_000) > 0.01, "antes: microfone presente");
    assert!(energy(&out, 880.0, 36_000..=62_000) < 0.0005, "desligado: ausente");
    assert!(energy(&out, 880.0, 68_000..=94_000) > 0.01, "religado: presente");
    assert!(energy(&out, 440.0, 36_000..=62_000) > 0.01, "o sistema nunca parou");
}

#[test]
fn gaps_become_silence_and_positions_are_kept() {
    let mut m = AudioMixer::new(true, false);
    m.push(AudioSource::System, &tone(440.0, 0, 9_600, 0.4), 0);
    m.push(AudioSource::System, &tone(440.0, 19_200, 9_600, 0.4), 19_200);
    m.advance(28_800);
    let mut out = m.pop(false);
    out.extend(m.pop(true));
    assert!(energy(&out, 440.0, 1_000..=8_000) > 0.01);
    assert!(energy(&out, 440.0, 10_500..=18_500) < 0.0001, "a falha ficou em silêncio");
    assert!(energy(&out, 440.0, 20_000..=28_000) > 0.01);
}

#[test]
fn overlaps_are_trimmed() {
    let mut m = AudioMixer::new(true, false);
    m.push(AudioSource::System, &tone(440.0, 0, 4_800, 0.4), 0);
    m.push(AudioSource::System, &tone(440.0, 2_400, 4_800, 0.4), 2_400);
    m.advance(7_200);
    let mut out = m.pop(false);
    out.extend(m.pop(true));
    assert!((7_200..=7_200 + 960).contains(&joined(&out)), "o último bloco completa-se com silêncio");
    let flat: Vec<f32> = out.iter().flat_map(|c| c.mixed.iter().copied()).collect();
    let max_jump = (2..7_200 * 2).step_by(2).map(|i| (flat[i] - flat[i - 2]).abs()).fold(0.0f32, f32::max);
    assert!(max_jump < 0.1, "contínuo, sem saltos");
}

#[test]
fn a_late_source_does_not_block_the_others() {
    let mut m = AudioMixer::with_limits(960, 4_800, true, true);
    let mut out = Vec::new();
    let mut f = 0;
    while f < 48_000 {
        m.push(AudioSource::System, &tone(440.0, f, 960, 0.4), f);
        f += 960;
        m.advance(f);
        out.extend(m.pop(false));
    }
    assert!(joined(&out) >= 48_000 - 4_800 - 960);
    assert!(energy(&out, 440.0, 2_000..=30_000) > 0.01);
}

#[test]
fn silence_when_nothing_is_enabled() {
    let mut m = AudioMixer::new(false, false);
    m.advance(9_600);
    let out = m.pop(false);
    assert_eq!(joined(&out), 9_600);
    assert!(out.iter().all(|c| c.mixed.iter().all(|v| *v == 0.0)));
    assert_eq!(m.emitted_frames(), 9_600);
}

#[test]
fn clips_instead_of_overflowing() {
    let mut m = AudioMixer::new(true, true);
    m.push(AudioSource::System, &tone(440.0, 0, 4_800, 0.9), 0);
    m.push(AudioSource::Microphone, &tone(440.0, 0, 4_800, 0.9), 0);
    m.advance(4_800);
    assert!(m.pop(false).iter().all(|c| c.mixed.iter().all(|v| v.abs() <= 1.0)));
}

#[test]
fn the_clock_skips_pauses() {
    let mut c = RecordingClock::new();
    assert_eq!(c.adjusted(5.0), None, "antes do início");
    assert_eq!(c.elapsed(5.0), 0.0);
    c.start(100.0);
    c.start(150.0);
    assert_eq!(c.adjusted(103.0), Some(3.0), "só o primeiro início conta");
    c.pause(110.0);
    assert!(c.is_paused());
    assert_eq!(c.adjusted(112.0), None, "dentro da pausa");
    assert!((c.elapsed(112.0) - 10.0).abs() < 1e-3, "em pausa o tempo fica parado");
    c.pause(111.0);
    c.resume(115.0);
    assert!(!c.is_paused());
    assert_eq!(c.adjusted(118.0), Some(13.0), "os 5 s de pausa não contam");
    c.pause(120.0);
    c.resume(121.0);
    assert_eq!(c.adjusted(125.0), Some(19.0));
    assert_eq!(c.adjusted(109.0), Some(9.0), "antes da primeira pausa");
}

#[test]
fn video_size_is_even_and_fits_h264() {
    assert_eq!(video_size(801.0, 601.0), (800, 600));
    assert_eq!(video_size(1.0, 1.0), (2, 2));
    assert_eq!(video_size(5120.0, 2880.0), (4096, 2304));
    let (w, h) = video_size(8000.0, 1000.0);
    assert_eq!((w, h), (4096, 512));
    assert_eq!(video_bitrate(100, 100), 2_000_000);
    assert_eq!(video_bitrate(1920, 1080), 12_441_600);
    assert_eq!(video_bitrate(4096, 2304), 56_623_104);
}

#[test]
fn voice_gain_lifts_a_quiet_voice_and_never_clips() {
    use toth_core::audio::VoiceGain;
    let tone = |amp: f32, blocks: usize| -> Vec<Vec<f32>> { (0..blocks).map(|b| (0..960).flat_map(|n| [(((b * 960 + n) as f32) * 0.05).sin() * amp; 2]).collect()).collect() };
    let peak = |block: &[f32]| block.iter().fold(0.0f32, |m, v| m.max(v.abs()));
    // uma voz baixa (pico 0,1) durante 3 s: acaba perto do alvo (0,5)
    let mut voice = VoiceGain::default();
    let mut last = 0.0;
    for mut block in tone(0.1, 150) {
        voice.process(&mut block);
        last = peak(&block);
    }
    assert!((0.42..=0.58).contains(&last), "voz baixa levada para perto de 0,5: {last}");
    assert!((voice.gain() - 5.0).abs() < 0.6, "ganho {}", voice.gain());
    // silêncio a seguir: fica silêncio e o ganho não dispara
    let held = voice.gain();
    for _ in 0..200 {
        let mut silent = vec![0.0f32; 1920];
        voice.process(&mut silent);
        assert!(silent.iter().all(|v| *v == 0.0));
    }
    assert!(voice.gain() <= held + 1e-3, "em silêncio o ganho não sobe");
    // de repente uma voz alta (0,8): o ganho baixa logo e nada passa de 1
    for mut block in tone(0.8, 50) {
        voice.process(&mut block);
        assert!(peak(&block) <= 1.0);
    }
    assert!(voice.gain() < 1.05, "voz alta: sem ganho ({})", voice.gain());
    // uma voz que já vem a bom volume não é alterada
    let mut plain = VoiceGain::default();
    let mut block = tone(0.6, 1).remove(0);
    let original = block.clone();
    plain.process(&mut block);
    assert_eq!(block, original);
}
