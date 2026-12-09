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

/// O microfone escolhido pelo utilizador (o seu identificador); `None`: o que o sistema tem como entrada.
static CHOSEN: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Escolhe o microfone das capturas que começarem a seguir (`None`: o do sistema).
pub fn set_microphone(id: Option<String>) {
    *CHOSEN.lock().unwrap() = id.filter(|i| !i.is_empty());
}

fn chosen() -> Option<std::ffi::CString> {
    CHOSEN.lock().unwrap().as_deref().and_then(|id| std::ffi::CString::new(id).ok())
}

/// Um texto que a camada nativa entregou (e que é nosso para libertar).
fn take_text(raw: *mut std::ffi::c_char) -> Option<String> {
    if raw.is_null() {
        return None;
    }
    // SAFETY: um texto terminado em zero que é nosso para libertar.
    let text = unsafe { std::ffi::CStr::from_ptr(raw) }.to_string_lossy().into_owned();
    unsafe { ffi::tm_free(raw.cast()) };
    Some(text)
}

/// O nome do microfone que se vai gravar: o escolhido, ou o que o sistema tem como entrada.
pub fn microphone_name() -> Option<String> {
    let id = chosen();
    // SAFETY: o identificador (se houver) vive durante a chamada.
    take_text(unsafe { ffi::tm_microphone_name(id.as_ref().map_or(std::ptr::null(), |i| i.as_ptr())) })
}

/// Os microfones que há: identificador e nome.
pub fn microphones() -> Vec<(String, String)> {
    // SAFETY: função sem argumentos que devolve um texto nosso.
    let text = take_text(unsafe { ffi::tm_microphones() }).unwrap_or_default();
    text.lines().filter_map(|line| line.split_once('\t')).map(|(id, name)| (id.to_string(), name.to_string())).collect()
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
    if std::env::var_os("TOTH_TRACE").is_some() {
        static SEEN: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let n = SEEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if n < 6 || n % 50 == 0 {
            let peak = samples.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            eprintln!("[som] bloco {n}: {frames} frames, hora {at:.3} (agora {:.3}, diferença {:+.3} s), volume {peak:.4}", host_seconds(), at - host_seconds());
        }
    }
    sink(samples, at);
}

/// Começa a capturar `source`; cada bloco é entregue a `sink` (amostras estéreo intercaladas a 48 kHz e a hora da
/// primeira). Falha se não houver dispositivo ou se o macOS não der acesso (privacidade do microfone).
pub fn start(source: AudioSource, sink: impl Fn(Vec<f32>, f64) + Send + 'static) -> Result<AudioCapture, String> {
    let sink: *mut Sink = Box::into_raw(Box::new(Box::new(sink)));
    let mut err = ErrorSlot::new();
    // SAFETY: `sink` fica vivo até a captura parar (em `drop`, ou já aqui se não arrancou).
    let id = chosen();
    let capture = unsafe { ffi::tm_audio_start(matches!(source, AudioSource::Microphone) as i32, id.as_ref().map_or(std::ptr::null(), |i| i.as_ptr()), deliver, sink.cast(), &mut err.0) };
    if capture.is_null() {
        // SAFETY: a captura não arrancou: ninguém ficou com o destino.
        drop(unsafe { Box::from_raw(sink) });
        return Err(err.take());
    }
    Ok(AudioCapture { capture: Handle(capture), sink })
}
