// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Uma gravação de vídeo a decorrer no Windows: junta as imagens do ecrã (`screenrec`), o áudio (`audiorec`) e o
//! ficheiro (`mp4`) à volta do motor de gravação (`toth_core::recording`). Uma linha de execução própria é dona do
//! motor, do ecrã e do ficheiro: a cada 1/30 s entrega a imagem mais recente; o áudio e as ordens chegam por mensagens.

use crate::audiorec::{self, AudioCapture, host_seconds};
use crate::mp4::{FPS, Mp4Writer};
use crate::screenrec::{ScreenSource, Target};
use std::path::PathBuf;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use toth_core::audio::{AudioSource, video_bitrate, video_size};
use toth_core::recording::RecordingEngine;

enum Message {
    Audio(AudioSource, Vec<f32>, f64),
    Pause,
    Resume,
    Enable(AudioSource, bool),
    Finish { discard: bool, reply: Sender<Result<Recorded, String>> },
}

/// Uma gravação terminada.
#[derive(Clone, Debug, Default)]
pub struct Recorded {
    pub seconds: f64,
    /// Uma imagem do vídeo (BGRA, do tamanho do vídeo) para a miniatura: a do primeiro segundo.
    pub poster: Option<Vec<u8>>,
}

/// O que a barra da gravação mostra.
#[derive(Clone, Debug, Default)]
pub struct Progress {
    pub seconds: f64,
    /// A gravação parou sozinha com este erro (falha do ficheiro).
    pub failure: Option<String>,
    /// O volume mais alto que cada fonte já entregou (sistema, microfone), de 0 a 1: para diagnóstico.
    pub peaks: [f32; 2],
    /// O volume do microfone agora (de 0 a 1, a descer devagar): para o medidor da barra.
    pub microphone_level: f32,
}

pub struct Recorder {
    messages: Sender<Message>,
    progress: Arc<Mutex<Progress>>,
    thread: Option<std::thread::JoinHandle<()>>,
    captures: [Option<AudioCapture>; 2],
    size: (u32, u32),
}

fn slot(source: AudioSource) -> usize {
    match source {
        AudioSource::System => 0,
        AudioSource::Microphone => 1,
    }
}

impl Recorder {
    /// Começa a gravar `target` para o ficheiro `path`. As fontes de áudio pedidas que não arrancarem ficam
    /// desligadas: os seus erros vêm na lista devolvida, e a gravação segue sem elas.
    pub fn start(target: Target, path: PathBuf, system: bool, microphone: bool) -> Result<(Recorder, Vec<(AudioSource, String)>), String> {
        let (messages, inbox) = mpsc::channel::<Message>();
        let (ready, started) = mpsc::channel::<Result<(u32, u32), String>>();
        let progress = Arc::new(Mutex::new(Progress::default()));
        let shared = progress.clone();
        let thread = std::thread::spawn(move || {
            let opened = (|| {
                let (mut screen, natural) = ScreenSource::start(target)?;
                let (width, height) = video_size(natural.0 as f64, natural.1 as f64);
                screen.set_output(width, height);
                let writer = Mp4Writer::create(&path, width, height, video_bitrate(width, height))?;
                let mut engine = RecordingEngine::new(writer, false, false);
                // (a voz do microfone é levada para um volume que se ouça ao lado do som do sistema)
                engine.set_voice_gain(true);
                Ok::<_, String>((screen, engine, (width, height)))
            })();
            let (mut screen, mut engine) = match opened {
                Ok((screen, engine, size)) => {
                    let _ = ready.send(Ok(size));
                    (screen, engine)
                }
                Err(e) => {
                    let _ = ready.send(Err(e));
                    return;
                }
            };
            let period = Duration::from_secs_f64(1.0 / FPS as f64);
            // a miniatura: a primeira imagem e, quando lá chegar, a do primeiro segundo
            let (mut poster, mut poster_final) = (None::<Vec<u8>>, false);
            let mut next = Instant::now();
            loop {
                match inbox.recv_timeout(next.saturating_duration_since(Instant::now())) {
                    Ok(Message::Audio(source, samples, at)) => {
                        let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
                        {
                            let mut p = shared.lock().unwrap();
                            p.peaks[slot(source)] = p.peaks[slot(source)].max(peak);
                            if source == AudioSource::Microphone {
                                p.microphone_level = peak.max(p.microphone_level * 0.9);
                            }
                        }
                        engine.ingest_audio(source, &samples, at)
                    }
                    Ok(Message::Pause) => engine.pause(host_seconds()),
                    Ok(Message::Resume) => engine.resume(host_seconds()),
                    Ok(Message::Enable(source, on)) => engine.set_enabled(source, on),
                    Ok(Message::Finish { discard, reply }) => {
                        drop(screen);
                        let _ = reply.send(engine.finish(host_seconds(), discard).map(|seconds| Recorded { seconds, poster }));
                        return;
                    }
                    Err(RecvTimeoutError::Timeout) => {
                        let now = host_seconds();
                        if let Some(frame) = screen.poll() {
                            if engine.ingest_video(frame, now) && !poster_final {
                                poster_final = engine.elapsed(now) >= 1.0;
                                if poster.is_none() || poster_final {
                                    poster = Some(frame.to_vec());
                                }
                            }
                        }
                        engine.pump(now);
                        let mut p = shared.lock().unwrap();
                        p.seconds = engine.elapsed(now);
                        p.failure = engine.failure().map(str::to_string);
                        next += period;
                        if next < Instant::now() {
                            // (atrasou-se: não tenta recuperar os fotogramas perdidos)
                            next = Instant::now() + period;
                        }
                    }
                    Err(RecvTimeoutError::Disconnected) => {
                        let _ = engine.finish(host_seconds(), true);
                        return;
                    }
                }
            }
        });
        let size = match started.recv() {
            Ok(Ok(size)) => size,
            Ok(Err(e)) => return Err(e),
            Err(_) => return Err("Não foi possível gravar o ecrã: a gravação não arrancou.".into()),
        };
        let mut recorder = Recorder { messages, progress, thread: Some(thread), captures: [None, None], size };
        let mut problems = Vec::new();
        for (source, wanted) in [(AudioSource::System, system), (AudioSource::Microphone, microphone)] {
            if wanted {
                if let Err(e) = recorder.set_enabled(source, true) {
                    problems.push((source, e));
                }
            }
        }
        Ok((recorder, problems))
    }

    /// Tamanho do vídeo, em píxeis.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    pub fn progress(&self) -> Progress {
        self.progress.lock().unwrap().clone()
    }

    pub fn pause(&self) {
        let _ = self.messages.send(Message::Pause);
    }

    pub fn resume(&self) {
        let _ = self.messages.send(Message::Resume);
    }

    pub fn is_enabled(&self, source: AudioSource) -> bool {
        self.captures[slot(source)].is_some()
    }

    /// Liga ou desliga uma fonte de áudio com a gravação a correr. Ligar pode falhar (sem dispositivo, ou o Windows
    /// não dá acesso ao microfone): a fonte fica desligada.
    pub fn set_enabled(&mut self, source: AudioSource, on: bool) -> Result<(), String> {
        if on == self.is_enabled(source) {
            return Ok(());
        }
        if on {
            let messages = self.messages.clone();
            let capture = audiorec::start(source, move |samples, at| {
                let _ = messages.send(Message::Audio(source, samples, at));
            })?;
            self.captures[slot(source)] = Some(capture);
        } else {
            self.captures[slot(source)] = None;
        }
        let _ = self.messages.send(Message::Enable(source, on));
        Ok(())
    }

    /// Termina a gravação e fecha o ficheiro (`discard`: apaga-o).
    pub fn finish(mut self, discard: bool) -> Result<Recorded, String> {
        self.captures = [None, None];
        let (reply, answer) = mpsc::channel();
        let _ = self.messages.send(Message::Finish { discard, reply });
        let result = answer.recv().unwrap_or_else(|_| Err("Não foi possível escrever o vídeo: a gravação parou.".into()));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        result
    }
}
