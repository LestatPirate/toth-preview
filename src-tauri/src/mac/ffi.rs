// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! As funções da camada de vídeo do macOS (`macos/tothmedia.m`), tal como o Rust as vê.

use std::ffi::{CStr, CString, c_char, c_void};
use std::path::Path;

pub type AudioCallback = extern "C" fn(context: *mut c_void, interleaved: *const f32, frames: i32, at: f64);

unsafe extern "C" {
    pub fn tm_free(pointer: *mut c_void);
    pub fn tm_host_seconds() -> f64;
    pub fn tm_microphone_status() -> i32;
    pub fn tm_microphone_name(device_id: *const c_char) -> *mut c_char;
    pub fn tm_microphones() -> *mut c_char;
    pub fn tm_microphone_request() -> i32;
    pub fn tm_test_window(x: f64, y: f64, width: f64, height: f64);
    pub fn tm_work_area(x: f64, y: f64, left: *mut f64, top: *mut f64, width: *mut f64, height: *mut f64) -> i32;

    pub fn tm_writer_open(path: *const c_char, width: i32, height: i32, bitrate: i32, fps: i32, audio_bitrates: *const i32, audio_count: i32, err: *mut *mut c_char) -> *mut c_void;
    pub fn tm_writer_video(writer: *mut c_void, nv12: *const u8, seconds: f64, err: *mut *mut c_char) -> i32;
    pub fn tm_writer_audio(writer: *mut c_void, track: i32, samples: *const i16, frames: i32, first_frame: i64, err: *mut *mut c_char) -> i32;
    pub fn tm_writer_finish(writer: *mut c_void, err: *mut *mut c_char) -> i32;
    pub fn tm_writer_cancel(writer: *mut c_void);

    pub fn tm_probe(path: *const c_char, width: *mut i32, height: *mut i32, seconds: *mut f64, audio_tracks: *mut i32, err: *mut *mut c_char) -> i32;
    pub fn tm_video_reader_open(path: *const c_char, width: *mut i32, height: *mut i32, seconds: *mut f64, err: *mut *mut c_char) -> *mut c_void;
    pub fn tm_video_reader_next(reader: *mut c_void, out: *mut u8, time: *mut f64, err: *mut *mut c_char) -> i32;
    pub fn tm_audio_reader_open(path: *const c_char, track: i32, seconds: *mut f64, err: *mut *mut c_char) -> *mut c_void;
    pub fn tm_audio_reader_next(reader: *mut c_void, data: *mut *mut i16, frames: *mut i32, time: *mut f64, err: *mut *mut c_char) -> i32;
    pub fn tm_reader_seek(reader: *mut c_void, seconds: f64, err: *mut *mut c_char) -> i32;
    pub fn tm_reader_close(reader: *mut c_void);

    pub fn tm_screen_natural(window: u32, width: i32, height: i32, natural_width: *mut i32, natural_height: *mut i32, err: *mut *mut c_char) -> i32;
    pub fn tm_screen_start(window: u32, screen_x: f64, screen_y: f64, x: i32, y: i32, width: i32, height: i32, out_width: i32, out_height: i32, fps: i32, err: *mut *mut c_char) -> *mut c_void;
    pub fn tm_screen_poll(screen: *mut c_void, out: *mut u8, out_width: i32, out_height: i32) -> i32;
    pub fn tm_screen_stop(screen: *mut c_void);

    pub fn tm_audio_start(microphone: i32, device_id: *const c_char, callback: AudioCallback, context: *mut c_void, err: *mut *mut c_char) -> *mut c_void;
    pub fn tm_audio_stop(audio: *mut c_void);
}

/// O caminho como o sistema o quer.
pub fn c_path(path: &Path) -> Result<CString, String> {
    CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "caminho inválido".to_string())
}

/// Onde a camada nativa deixa o texto de um erro.
pub struct ErrorSlot(pub *mut c_char);

impl ErrorSlot {
    pub fn new() -> Self {
        ErrorSlot(std::ptr::null_mut())
    }

    /// O erro que ficou (e liberta-o).
    pub fn take(&mut self) -> String {
        if self.0.is_null() {
            return "sem mais detalhes".into();
        }
        // SAFETY: a camada nativa deixou aqui um texto terminado em zero, que é nosso para libertar.
        let text = unsafe { CStr::from_ptr(self.0) }.to_string_lossy().into_owned();
        unsafe { tm_free(self.0.cast()) };
        self.0 = std::ptr::null_mut();
        text
    }
}

impl Drop for ErrorSlot {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: como em `take`.
            unsafe { tm_free(self.0.cast()) };
        }
    }
}

/// Um objeto da camada nativa, usado por uma linha de execução de cada vez.
pub struct Handle(pub *mut c_void);

// SAFETY: os objetos nativos não estão presos a uma linha de execução; quem os tem usa-os um de cada vez.
unsafe impl Send for Handle {}
