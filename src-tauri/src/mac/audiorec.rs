// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O áudio de uma gravação de vídeo no macOS: o que o computador está a tocar (ScreenCaptureKit) e o microfone
//! predefinido (AVCaptureSession). Cada fonte entrega blocos estéreo a 48 kHz com a hora a que foram ouvidos. A
//! mesma interface de `audiorec.rs` (Windows).

use crate::ffi::{self, ErrorSlot, Handle};
use std::ffi::c_void;
use toth_core::audio::AudioSource;

/// Hora do relógio do sistema, em segundos (a mesma base das horas dos blocos de áudio).
pub fn host_seconds() -> f64 {
    // SAFETY: função sem argumentos que só lê o relógio.
    unsafe { ffi::tm_host_seconds() }
}

type Sink = Box<dyn Fn(Vec<f32>, f64) + Send>;

/// Uma fonte de áudio a ser capturada. Para ao ser largada.
pub struct AudioCapture {
    capture: Handle,
    sink: *mut Sink,
}

// SAFETY: o destino dos blocos só é usado pela fila da captura, e só é libertado depois de ela parar.
unsafe impl Send for AudioCapture {}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        // SAFETY: depois de `tm_audio_stop` voltar já não há mais chamadas ao destino, que pode ser libertado.
        unsafe {
            ffi::tm_audio_stop(self.capture.0);
            drop(Box::from_raw(self.sink));
        }
    }
}

extern "C" fn deliver(context: *mut c_void, interleaved: *const f32, frames: i32, at: f64) {
    if context.is_null() || interleaved.is_null() || frames <= 0 {
        return;
    }
    // SAFETY: `context` é o destino criado em `start`, vivo enquanto a captura corre; o bloco tem `frames` frames
    // estéreo e só vale durante a chamada (por isso se copia).
    let sink = unsafe { &*(context as *const Sink) };
    let samples = unsafe { std::slice::from_raw_parts(interleaved, frames as usize * 2) }.to_vec();
    sink(samples, at);
}

/// Começa a capturar `source`; cada bloco é entregue a `sink` (amostras estéreo intercaladas a 48 kHz e a hora da
/// primeira). Falha se não houver dispositivo ou se o macOS não der acesso (privacidade do microfone).
pub fn start(source: AudioSource, sink: impl Fn(Vec<f32>, f64) + Send + 'static) -> Result<AudioCapture, String> {
    let sink: *mut Sink = Box::into_raw(Box::new(Box::new(sink)));
    let mut err = ErrorSlot::new();
    // SAFETY: `sink` fica vivo até a captura parar (em `drop`, ou já aqui se não arrancou).
    let capture = unsafe { ffi::tm_audio_start(matches!(source, AudioSource::Microphone) as i32, deliver, sink.cast(), &mut err.0) };
    if capture.is_null() {
        // SAFETY: a captura não arrancou: ninguém ficou com o destino.
        drop(unsafe { Box::from_raw(sink) });
        return Err(err.take());
    }
    Ok(AudioCapture { capture: Handle(capture), sink })
}
