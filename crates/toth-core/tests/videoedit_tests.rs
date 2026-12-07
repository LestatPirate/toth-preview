// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! A sessão de edição de vídeo: operações, cadeado e olho, desfazer/refazer, copiar/colar e o `edicao.json`.

use toth_core::timeline::EditTrack::{self, Microphone, System, Video};
use toth_core::videoedit::{VideoEdit, VideoOp};

const ALL: [EditTrack; 3] = [Video, System, Microphone];

fn op(json: &str) -> VideoOp {
    serde_json::from_str(json).unwrap()
}

#[test]
fn operations_come_as_json_and_can_be_undone_and_redone() {
    let mut e = VideoEdit::new(60.0, &ALL);
    assert!(!e.can_undo() && e.to_json().is_none(), "nada editado: nada para guardar");
    assert!(e.apply(op(r#"{"op":"remove","start":20,"end":30,"tracks":["video","system","microphone"],"ripple":true}"#)));
    assert_eq!(e.timeline().duration(), 50.0);
    assert!(e.apply(op(r#"{"op":"split","at":10,"tracks":["video"]}"#)));
    assert_eq!(e.timeline().clips(Video).len(), 3);
    assert!(!e.apply(op(r#"{"op":"split","at":10,"tracks":["video"]}"#)), "repetir a mesma quebra não muda nada");
    assert!(!e.apply(op(r#"{"op":"remove","start":5,"end":5.01,"tracks":["video"],"ripple":true}"#)), "corte curto demais");
    assert!(e.can_undo() && !e.can_redo());
    assert!(e.apply(VideoOp::Undo));
    assert_eq!(e.timeline().clips(Video).len(), 2);
    assert!(e.apply(VideoOp::Undo));
    assert!(e.timeline().duration() == 60.0 && !e.can_undo() && e.can_redo());
    assert!(!e.apply(VideoOp::Undo));
    assert!(e.apply(VideoOp::Redo) && e.apply(VideoOp::Redo) && !e.apply(VideoOp::Redo));
    assert_eq!(e.timeline().clips(Video).len(), 3);
    // uma operação nova apaga o que havia para refazer
    e.apply(VideoOp::Undo);
    assert!(e.apply(op(r#"{"op":"move","start":0,"end":20,"tracks":["video"],"to":40,"ripple":false}"#)));
    assert!(!e.can_redo());
}

#[test]
fn locked_lanes_are_left_alone_and_the_eye_only_marks() {
    let mut e = VideoEdit::new(60.0, &ALL);
    assert!(e.apply(op(r#"{"op":"setLocked","track":"microphone","on":true}"#)));
    assert_eq!(e.locked(), [Microphone]);
    assert!(e.apply(op(r#"{"op":"remove","start":10,"end":20,"tracks":["video","system","microphone"],"ripple":true}"#)));
    assert_eq!(e.timeline().clips(Video).len(), 2);
    assert_eq!(e.timeline().clips(Microphone).len(), 1, "a linha protegida não foi cortada");
    assert!(!e.apply(op(r#"{"op":"split","at":30,"tracks":["microphone"]}"#)));
    // o olho
    assert_eq!(e.enabled(), ALL);
    assert!(e.apply(op(r#"{"op":"setEnabled","track":"system","on":false}"#)));
    assert_eq!(e.enabled(), [Video, Microphone]);
    assert!(!e.apply(op(r#"{"op":"setEnabled","track":"system","on":false}"#)));
    assert!(e.apply(op(r#"{"op":"setEnabled","track":"system","on":true}"#)));
    assert_eq!(e.enabled(), ALL, "volta ao seu lugar na ordem das linhas");
    assert!(!e.apply(op(r#"{"op":"setEnabled","track":"music","on":true}"#)), "uma linha que não existe não se liga");
    // desfazer também repõe o olho e o cadeado
    e.apply(VideoOp::Undo);
    assert_eq!(e.enabled(), [Video, Microphone]);
}

#[test]
fn copy_and_paste_inserting_or_over() {
    let mut e = VideoEdit::new(60.0, &ALL);
    assert!(!e.apply(op(r#"{"op":"paste","at":10,"ripple":true}"#)), "nada copiado");
    assert!(!e.apply(op(r#"{"op":"copy","start":10,"end":15,"tracks":["video","system"]}"#)), "copiar não altera a edição");
    assert_eq!(e.clipboard_length(), Some(5.0));
    assert!(!e.can_undo());
    assert!(e.apply(op(r#"{"op":"paste","at":40,"ripple":true}"#)));
    assert_eq!(e.timeline().clips(Video).len(), 3);
    assert_eq!(e.timeline().clips(Microphone).len(), 1, "o microfone não vinha no trecho copiado");
    assert_eq!(e.timeline().duration(), 65.0);
    e.apply(VideoOp::Undo);
    assert!(e.apply(op(r#"{"op":"paste","at":40,"ripple":false}"#)));
    assert_eq!(e.timeline().duration(), 60.0);
    // colar respeita o cadeado
    let mut locked = VideoEdit::new(60.0, &ALL);
    locked.apply(op(r#"{"op":"copy","start":10,"end":15,"tracks":["video","system"]}"#));
    locked.apply(op(r#"{"op":"setLocked","track":"video","on":true}"#));
    assert!(locked.apply(op(r#"{"op":"paste","at":40,"ripple":true}"#)));
    assert!(locked.timeline().clips(Video).len() == 1 && locked.timeline().clips(System).len() == 3);
}

#[test]
fn the_edit_is_saved_and_reopened_like_the_mac_does() {
    let mut e = VideoEdit::new(60.0, &ALL);
    e.apply(op(r#"{"op":"remove","start":20,"end":30,"tracks":["video","system","microphone"],"ripple":true}"#));
    e.apply(op(r#"{"op":"setEnabled","track":"microphone","on":false}"#));
    e.apply(op(r#"{"op":"setLocked","track":"system","on":true}"#));
    let json = e.to_json().unwrap();
    let text = String::from_utf8(json.clone()).unwrap();
    assert!(text.contains(r#""nextMedia":1"#) && text.contains(r#""enabled":["video","system"]"#) && text.contains(r#""locked":["system"]"#) && text.contains(r#""media":{}"#), "{text}");
    let back = VideoEdit::open(60.2, &ALL, Some(&json));
    assert_eq!(back.timeline(), e.timeline());
    assert_eq!((back.enabled(), back.locked()), (&[Video, System][..], &[System][..]));
    assert!(!back.can_undo(), "ao reabrir não há nada para desfazer");
    // de outro vídeo (duração diferente, ou outras linhas) não se aproveita
    assert!(!VideoEdit::open(45.0, &ALL, Some(&json)).timeline().is_edited());
    assert!(!VideoEdit::open(60.0, &[Video, Microphone, System], Some(&json)).timeline().is_edited(), "linhas por outra ordem: é outro vídeo");
    assert!(!VideoEdit::open(60.0, &ALL, Some(b"lixo")).timeline().is_edited());
    // desfazer tudo deixa de haver ficheiro
    e.apply(VideoOp::Undo);
    e.apply(VideoOp::Undo);
    e.apply(VideoOp::Undo);
    assert!(e.to_json().is_none());

    // um ficheiro do Mac com coisas que este editor ainda não usa: ficam guardadas tal e qual
    let mac = br#"{"timeline":{"sourceDuration":60,"lanes":[{"track":"video","clips":[{"media":0,"src":{"start":0,"end":60},"at":0}]},{"track":"system","clips":[{"media":0,"src":{"start":0,"end":60},"at":0}]},{"track":"microphone","clips":[{"media":0,"src":{"start":0,"end":60},"at":0}]},{"track":"music","clips":[{"media":2,"src":{"start":0,"end":12},"at":3}]}]},"media":{"2":"importado-2-music.mp3"},"nextMedia":3,"outputWidth":1280,"outputHeight":720,"volumes":{"music":0.5}}"#;
    let mut from_mac = VideoEdit::open(60.0, &ALL, Some(mac));
    assert_eq!(from_mac.timeline().tracks().len(), 4);
    assert_eq!(from_mac.enabled().len(), 4, "sem lista de ligadas, estão todas");
    from_mac.apply(op(r#"{"op":"split","at":30,"tracks":["video"]}"#));
    let saved = String::from_utf8(from_mac.to_json().unwrap()).unwrap();
    assert!(saved.contains(r#""2":"importado-2-music.mp3""#) && saved.contains(r#""nextMedia":3"#) && saved.contains(r#""outputWidth":1280.0,"outputHeight":720.0"#) && saved.contains(r#""volumes":{"music":0.5}"#), "{saved}");
}

#[test]
fn speed_splits_at_the_ends_and_only_the_part_changes() {
    let mut e = VideoEdit::new(60.0, &ALL);
    assert!(e.apply(op(r#"{"op":"setRate","start":20,"end":40,"tracks":["video","system","microphone"],"rate":2}"#)));
    let v = e.timeline().clips(Video);
    assert_eq!(v.iter().map(|c| c.rate).collect::<Vec<_>>(), [1.0, 2.0, 1.0]);
    assert_eq!(e.timeline().duration(), 50.0, "20 s a 2× passam a 10 s");
    assert_eq!(e.timeline().clips(Microphone).len(), 3, "todas as linhas acompanham");
    assert!(!e.apply(op(r#"{"op":"setRate","start":20,"end":30,"tracks":["video","system","microphone"],"rate":2}"#)), "já estava a 2×: nada muda, nem quebras novas");
    assert_eq!(e.timeline().clips(Video).len(), 3);
    // o vídeo todo, e fora dos limites fica no máximo permitido
    let mut whole = VideoEdit::new(60.0, &ALL);
    assert!(whole.apply(op(r#"{"op":"setRate","start":0,"end":60,"tracks":["video","system","microphone"],"rate":9}"#)));
    assert_eq!(whole.timeline().clips(Video)[0].rate, 4.0);
    assert_eq!(whole.timeline().duration(), 15.0);
    whole.apply(VideoOp::Undo);
    assert_eq!(whole.timeline().duration(), 60.0);
}

#[test]
fn volume_and_fade_belong_to_audio_lanes_and_are_saved() {
    use toth_core::timeline::{Clip, TimeSpan};
    use toth_core::videoedit::clip_gain;
    let mut e = VideoEdit::new(60.0, &ALL);
    assert_eq!((e.volume(System), e.fade(System)), (1.0, 0.0));
    assert!(e.apply(op(r#"{"op":"setVolume","track":"system","value":0.5}"#)));
    assert!(e.apply(op(r#"{"op":"setFade","track":"microphone","seconds":2}"#)));
    assert!(e.apply(op(r#"{"op":"setVolume","track":"microphone","value":7}"#)));
    assert_eq!((e.volume(System), e.volume(Microphone), e.fade(Microphone)), (0.5, 2.0, 2.0));
    assert!(!e.apply(op(r#"{"op":"setVolume","track":"video","value":0.5}"#)), "o vídeo não tem volume");
    let text = String::from_utf8(e.to_json().unwrap()).unwrap();
    assert!(text.contains(r#""volumes":{"system":0.5,"microphone":2.0}"#) && text.contains(r#""fades":{"microphone":2.0}"#), "{text}");
    let back = VideoEdit::open(60.0, &ALL, Some(text.as_bytes()));
    assert_eq!((back.volume(System), back.fade(Microphone)), (0.5, 2.0));
    // voltar a 100 % e a 0 s tira-os do ficheiro
    e.apply(op(r#"{"op":"setVolume","track":"system","value":1}"#));
    e.apply(op(r#"{"op":"setVolume","track":"microphone","value":1}"#));
    e.apply(op(r#"{"op":"setFade","track":"microphone","seconds":0}"#));
    assert!(e.to_json().is_none());
    // o fade sobe no início de cada clipe e desce no fim
    let clip = Clip::new(0, TimeSpan::new(0.0, 10.0), 5.0);
    assert_eq!(clip_gain(0.8, 0.0, &clip, 5.0), 0.8);
    assert_eq!(clip_gain(1.0, 2.0, &clip, 5.0), 0.0);
    assert_eq!(clip_gain(1.0, 2.0, &clip, 6.0), 0.5);
    assert_eq!(clip_gain(0.5, 2.0, &clip, 10.0), 0.5);
    assert_eq!(clip_gain(1.0, 2.0, &clip, 14.5), 0.25);
}

#[test]
fn added_media_gets_a_lane_and_reversing_swaps_files_in() {
    use toth_core::timeline::EditTrack::{Music, Narration};
    let mut e = VideoEdit::new(60.0, &ALL);
    assert_eq!(e.next_media(), 1);
    let id = e.add_clip(Music, "importado-1-music.mp3", 12.0, 5.0);
    assert_eq!((id, e.media_file(1), e.next_media()), (1, Some("importado-1-music.mp3"), 2));
    assert_eq!(e.timeline().tracks().len(), 4);
    assert!(e.enabled().contains(&Music), "a linha nova entra ligada");
    assert_eq!(e.timeline().clips(Music)[0].at, 5.0);
    let second = e.add_clip(Music, "importado-2-music.wav", 3.0, 30.0);
    assert_eq!((second, e.timeline().clips(Music).len()), (2, 2));
    assert!(e.can_undo());
    let text = String::from_utf8(e.to_json().unwrap()).unwrap();
    assert!(text.contains(r#""media":{"1":"importado-1-music.mp3","2":"importado-2-music.wav"}"#) && text.contains(r#""nextMedia":3"#), "{text}");
    // tirar a linha (só as acrescentadas se podem tirar)
    assert!(!e.apply(op(r#"{"op":"removeLane","track":"system"}"#)));
    assert!(e.apply(op(r#"{"op":"removeLane","track":"music"}"#)));
    assert!(e.timeline().tracks().len() == 3 && !e.enabled().contains(&Music));
    e.apply(VideoOp::Undo);
    assert_eq!(e.timeline().clips(Music).len(), 2);

    // inverter 10–40 do vídeo, que tem uma quebra aos 20: dois ficheiros novos, que trocam de lugar
    let mut r = VideoEdit::new(60.0, &ALL);
    r.apply(op(r#"{"op":"split","at":20,"tracks":["video"]}"#));
    let mut asked = Vec::new();
    let done = r.reverse(10.0, 40.0, &[Video, Narration], &mut |track, clip, id| {
        asked.push((track, clip.src.start, clip.src.end, id));
        Ok(format!("invertido-{id}-video.mp4"))
    });
    assert_eq!(done, Ok(true));
    assert_eq!(asked, [(Video, 10.0, 20.0, 1), (Video, 20.0, 40.0, 2)]);
    let v = r.timeline().clips(Video);
    assert_eq!(v.iter().map(|c| (c.media, c.at, c.src.end)).collect::<Vec<_>>(), [(0, 0.0, 10.0), (2, 10.0, 20.0), (1, 30.0, 10.0), (0, 40.0, 60.0)]);
    assert_eq!(r.media_file(2), Some("invertido-2-video.mp4"));
    assert_eq!(r.timeline().duration(), 60.0);
    // uma falha a criar o ficheiro não altera a edição
    let mut bad = VideoEdit::new(60.0, &ALL);
    assert!(bad.reverse(10.0, 20.0, &[Video], &mut |_, _, _| Err("sem espaço".into())).is_err());
    assert!(!bad.timeline().is_edited() && !bad.can_undo());
    // numa linha protegida não há nada a inverter
    bad.apply(op(r#"{"op":"setLocked","track":"video","on":true}"#));
    assert_eq!(bad.reverse(10.0, 20.0, &[Video], &mut |_, _, _| Ok("x".into())), Ok(false));
}

#[test]
fn stretching_changes_the_length_but_not_the_pitch() {
    use toth_core::videoedit::time_stretch;
    // 2 s de um tom de 440 Hz
    let tone: Vec<i16> = (0..96_000).flat_map(|i| [((i as f64 * 440.0 * std::f64::consts::TAU / 48_000.0).sin() * 12_000.0) as i16; 2]).collect();
    // as passagens por zero (a subir) por segundo dão a frequência
    let pitch = |s: &[i16]| {
        let left: Vec<i16> = s.chunks_exact(2).map(|f| f[0]).collect();
        let crossings = left.windows(2).filter(|w| w[0] < 0 && w[1] >= 0).count();
        crossings as f64 / (left.len() as f64 / 48_000.0)
    };
    for rate in [0.5, 1.5, 2.0, 4.0] {
        let out = time_stretch(&tone, rate);
        let frames = out.len() / 2;
        assert!((frames as f64 - 96_000.0 / rate).abs() < 2.0, "{rate}×: {frames} frames");
        let middle = &out[frames / 4 * 2..frames * 3 / 4 * 2];
        assert!((pitch(middle) - 440.0).abs() < 12.0, "{rate}×: o tom ficou em {} Hz", pitch(middle));
        let peak = middle.iter().map(|v| v.unsigned_abs()).max().unwrap();
        assert!((9_000..=15_500).contains(&peak), "{rate}×: volume {peak}");
    }
    assert_eq!(time_stretch(&tone, 1.0), tone);
    assert_eq!(time_stretch(&tone[..2_000], 2.0).len(), 1_000, "um som muito curto só encurta");
}