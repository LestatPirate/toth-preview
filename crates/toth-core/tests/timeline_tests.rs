// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Linha de tempo de edição de vídeo (várias linhas, clipes e espaços). São os testes do Mac (`EditTimelineTests`,
//! `…DropTests`, `…SplitTests`, `…MoveTests`).

use toth_core::timeline::{Clip, EditTimeline, EditTrack, TimeSpan};
use EditTrack::{Microphone, System, Video};

const ALL: [EditTrack; 3] = [Video, System, Microphone];

fn tl() -> EditTimeline {
    EditTimeline::new(60.0, &ALL)
}

fn span(a: f64, b: f64) -> TimeSpan {
    TimeSpan::new(a, b)
}

fn clip(a: f64, b: f64, at: f64) -> Clip {
    Clip::new(0, span(a, b), at)
}

#[test]
fn starts_with_one_clip_per_lane() {
    let t = tl();
    assert!(t.duration() == 60.0 && !t.is_edited() && t.tracks() == ALL);
    assert_eq!(t.clips(Video), [clip(0.0, 60.0, 0.0)]);
    assert!(t.gaps(Video).is_empty());
}

#[test]
fn cut_and_join_closes_the_gap_on_every_lane() {
    let mut t = tl();
    assert!(t.remove(span(20.0, 30.0), &ALL, true));
    assert!(t.duration() == 50.0 && t.is_edited());
    assert_eq!(t.clips(Video), [clip(0.0, 20.0, 0.0), clip(30.0, 60.0, 20.0)]);
    assert!(t.gaps(System).is_empty());
}

#[test]
fn cut_leaving_a_space_keeps_the_rest_where_it_is() {
    let mut t = tl();
    assert!(t.remove(span(20.0, 30.0), &ALL, false));
    assert_eq!(t.duration(), 60.0);
    assert_eq!(t.clips(Video)[1], clip(30.0, 60.0, 30.0));
    assert_eq!(t.gaps(Video), [span(20.0, 30.0)]);
    assert!(t.clip_at(25.0, Video).is_none() && t.clip_at(35.0, Video).is_some());
}

#[test]
fn cutting_only_the_audio_leaves_a_space_with_video() {
    let mut t = tl();
    assert!(t.remove(span(10.0, 20.0), &[System, Microphone], false));
    assert_eq!(t.clips(Video).len(), 1, "o vídeo continua a correr");
    assert!(t.gaps(System) == [span(10.0, 20.0)] && t.gaps(Microphone) == [span(10.0, 20.0)]);
    let mut u = tl();
    assert!(u.remove(span(10.0, 20.0), &[Video], false));
    assert!(u.gaps(Video) == [span(10.0, 20.0)] && u.gaps(System).is_empty());
}

#[test]
fn partial_cuts_split_clips_correctly() {
    let mut t = tl();
    t.remove(span(10.0, 20.0), &ALL, true);
    t.remove(span(15.0, 25.0), &ALL, true);
    assert_eq!(t.duration(), 40.0);
    assert_eq!(t.clips(Video), [clip(0.0, 10.0, 0.0), clip(20.0, 25.0, 10.0), clip(35.0, 60.0, 15.0)]);
}

#[test]
fn rejects_useless_or_total_cuts() {
    let mut t = tl();
    assert!(!t.remove(span(5.0, 5.01), &ALL, true));
    assert!(!t.remove(span(100.0, 120.0), &ALL, true));
    assert!(!t.remove(span(0.0, 60.0), &ALL, true));
    assert!(!t.is_edited());
    // retirar tudo de uma linha só é permitido enquanto sobrar conteúdo noutra
    assert!(t.remove(span(0.0, 60.0), &[Microphone], false));
    assert!(t.content_length(Microphone) == 0.0 && t.content_length(Video) == 60.0);
}

#[test]
fn extract_copies_relative_to_the_start() {
    let mut t = tl();
    t.remove(span(20.0, 30.0), &ALL, false);
    let p = t.extract(span(15.0, 35.0), &[Video]);
    assert!(p.length == 20.0 && p.lanes.len() == 1 && p.lanes[0].0 == Video);
    assert_eq!(p.clips(Video).unwrap(), [clip(15.0, 20.0, 0.0), clip(30.0, 35.0, 15.0)], "o espaço vem junto");
}

#[test]
fn paste_inserts_and_pushes_the_rest_when_rippling() {
    let mut t = tl();
    let p = t.extract(span(10.0, 15.0), &ALL);
    t.insert(&p, 40.0, true);
    assert_eq!(t.duration(), 65.0);
    assert_eq!(t.clips(Video), [clip(0.0, 40.0, 0.0), clip(10.0, 15.0, 40.0), clip(40.0, 60.0, 45.0)]);
}

#[test]
fn paste_overwrites_when_not_rippling() {
    let mut t = tl();
    let p = t.extract(span(10.0, 15.0), &[System]);
    t.insert(&p, 40.0, false);
    assert_eq!(t.duration(), 60.0);
    assert_eq!(t.clips(System), [clip(0.0, 40.0, 0.0), clip(10.0, 15.0, 40.0), clip(45.0, 60.0, 45.0)]);
    assert_eq!(t.clips(Video).len(), 1, "só a linha copiada mudou");
}

#[test]
fn mirror_and_replace_for_reversing() {
    let mut t = tl();
    t.remove(span(20.0, 30.0), &[Video], false);
    let range = span(10.0, 40.0);
    let p = t.extract(range, &[Video]);
    let clips = p.clips(Video).unwrap();
    assert_eq!(clips.iter().map(|c| EditTimeline::mirrored_at(c, p.length)).collect::<Vec<_>>(), [20.0, 0.0], "trocam de lugar");
    let reversed: Vec<Clip> = clips.iter().map(|c| Clip::new(1, span(0.0, c.length()), EditTimeline::mirrored_at(c, p.length))).collect();
    t.replace(range, &[Video], &[(Video, reversed)]);
    assert_eq!(t.clips(Video).iter().map(|c| c.media).collect::<Vec<_>>(), [0, 1, 1, 0]);
    assert_eq!(t.gaps(Video), [span(20.0, 30.0)], "o espaço do meio mantém-se no meio");
    assert_eq!(t.duration(), 60.0);
}

#[test]
fn json_is_the_one_the_mac_writes() {
    let mut t = tl();
    t.remove(span(20.0, 30.0), &ALL, true);
    let json = serde_json::to_string(&t).unwrap();
    assert_eq!(serde_json::from_str::<EditTimeline>(&json).unwrap(), t);
    // o que o Swift escreve (JSONEncoder): `sourceDuration`, `lanes`, `track` em minúsculas; `rate` pode faltar
    let mac = r#"{"sourceDuration":60,"lanes":[{"track":"video","clips":[{"media":0,"src":{"start":0,"end":20},"at":0},{"media":0,"src":{"start":30,"end":60},"at":20,"rate":1}]},{"track":"system","clips":[]},{"track":"narration","clips":[{"media":3,"src":{"start":0,"end":4},"at":2,"rate":2}]}]}"#;
    let read: EditTimeline = serde_json::from_str(mac).unwrap();
    assert_eq!(read.clips(Video), t.clips(Video));
    assert_eq!(read.tracks(), [Video, System, EditTrack::Narration]);
    assert_eq!(read.clips(EditTrack::Narration)[0].length(), 2.0);
    assert!(json.contains(r#""sourceDuration":60.0"#) && json.contains(r#""track":"microphone""#));
}

#[test]
fn drop_snaps_to_junctions_and_never_splits_a_clip() {
    let mut t = EditTimeline::new(60.0, &[Video]);
    t.split(20.0, &[Video]);
    t.split(40.0, &[Video]);
    let block = span(0.0, 20.0);
    assert_eq!(t.drop_points(block, &[Video]), [0.0, 20.0, 40.0, 60.0]);
    let b = t.snap_drop(block, &[Video], 28.0);
    assert!(b == 20.0 || b == 40.0);
    let before = t.clips(Video).len();
    assert!(t.move_range(block, &[Video], b, true).is_some());
    assert_eq!(t.clips(Video).len(), before, "nenhum clipe foi partido");
}

#[test]
fn split_makes_two_adjacent_clips_in_one_lane() {
    let mut t = EditTimeline::new(60.0, &[Video, System]);
    assert!(t.split(20.0, &[Video]));
    assert!(t.clips(Video).len() == 2 && t.clips(System).len() == 1);
    let v = t.clips(Video);
    assert!(v[0].src.end == 20.0 && v[1].at == 20.0 && v[1].src.start == 20.0);
    assert!(t.duration() == 60.0 && t.gaps(Video).is_empty());
}

#[test]
fn split_then_move_only_the_part_shifts_the_rest() {
    let mut t = EditTimeline::new(60.0, &[Video]);
    t.split(20.0, &[Video]);
    t.split(40.0, &[Video]);
    assert_eq!(t.move_range(span(20.0, 40.0), &[Video], 60.0, true), Some(40.0));
    let c = t.clips(Video);
    assert_eq!(c.iter().map(|c| c.src.start).collect::<Vec<_>>(), [0.0, 40.0, 20.0]);
    assert_eq!(c.iter().map(|c| c.at).collect::<Vec<_>>(), [0.0, 20.0, 40.0]);
    assert_eq!(t.duration(), 60.0);
}

#[test]
fn split_rejects_near_edges_and_empty_spots() {
    let mut t = EditTimeline::new(60.0, &[Video]);
    assert!(!t.split(0.01, &[Video]) && !t.split(59.99, &[Video]) && !t.split(10.0, &[]));
}

#[test]
fn moving_leaves_a_gap_and_overwrites_the_destination() {
    let mut t = tl();
    assert_eq!(t.move_range(span(10.0, 20.0), &ALL, 40.0, false), Some(40.0));
    assert_eq!(t.duration(), 60.0);
    assert_eq!(t.gaps(Video), [span(10.0, 20.0)], "onde estava ficou um espaço");
    assert_eq!(t.clips(Video), [clip(0.0, 10.0, 0.0), clip(20.0, 40.0, 20.0), clip(10.0, 20.0, 40.0), clip(50.0, 60.0, 50.0)], "40–50 foi substituído");
}

#[test]
fn moving_with_ripple_closes_the_source_and_pushes_the_destination() {
    let mut t = tl();
    assert_eq!(t.move_range(span(10.0, 20.0), &ALL, 40.0, true), Some(30.0), "40 − 10: o espaço de origem fechou");
    assert!(t.duration() == 60.0 && t.gaps(Video).is_empty());
    assert_eq!(t.clips(Video), [clip(0.0, 10.0, 0.0), clip(20.0, 40.0, 10.0), clip(10.0, 20.0, 30.0), clip(40.0, 60.0, 40.0)]);
}

#[test]
fn moving_backward_and_only_one_lane() {
    let mut t = tl();
    assert_eq!(t.move_range(span(30.0, 40.0), &[System], 5.0, false), Some(5.0));
    assert!(t.clips(Video).len() == 1 && t.clips(Microphone).len() == 1, "só a linha escolhida mexeu");
    assert_eq!(t.clip_at(7.0, System), Some(clip(30.0, 40.0, 5.0)));
    assert_eq!(t.gaps(System), [span(30.0, 40.0)]);
}

#[test]
fn moving_past_the_end_grows_the_timeline() {
    let mut t = tl();
    assert_eq!(t.move_range(span(50.0, 60.0), &ALL, 70.0, false), Some(70.0));
    assert_eq!(t.duration(), 80.0);
    assert_eq!(t.gaps(Video), [span(50.0, 70.0)]);
}

#[test]
fn noops_and_rejections() {
    let mut t = tl();
    assert_eq!(t.move_range(span(10.0, 10.01), &ALL, 20.0, false), None, "curto demais");
    assert_eq!(t.move_range(span(10.0, 20.0), &ALL, 10.0, false), Some(10.0), "já está lá");
    assert!(!t.is_edited());
    assert_eq!(t.move_range(span(10.0, 20.0), &[], 30.0, false), None, "nenhuma linha");
}

#[test]
fn speed_changes_only_whole_clips_inside_the_range_and_shifts_the_rest() {
    let mut t = EditTimeline::new(60.0, &[Video, System]);
    t.split(20.0, &[Video, System]);
    t.split(40.0, &[Video, System]);
    assert!(t.set_rate(2.0, span(20.0, 40.0), &[Video, System]));
    let v = t.clips(Video);
    assert_eq!(v.iter().map(|c| c.rate).collect::<Vec<_>>(), [1.0, 2.0, 1.0]);
    assert_eq!(v.iter().map(|c| c.at).collect::<Vec<_>>(), [0.0, 20.0, 30.0], "o trecho dura metade e o resto recua");
    assert_eq!(t.duration(), 50.0);
    assert_eq!(v[1].src_time(25.0), 30.0, "a meio do trecho rápido está-se 10 s dentro dele");
    assert!(!t.set_rate(2.0, span(20.0, 30.0), &[Video]), "já estava a 2×");
    assert!(!t.set_rate(0.5, span(5.0, 15.0), &[Video]), "nenhum clipe inteiro lá dentro");
}
