// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! O áudio de uma gravação de vídeo no Windows (WASAPI): o que o computador está a tocar (áudio do sistema) e o
//! microfone predefinido. Cada fonte tem a sua linha de execução e entrega blocos estéreo a 48 kHz com a hora a que
//! foram ouvidos (o Windows converte do formato do dispositivo).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;
use toth_core::audio::AudioSource;
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient, IAudioClient,
    IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eCapture, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};

/// Hora do relógio do sistema, em segundos (a mesma base das horas que o WASAPI dá aos blocos de áudio).
pub fn host_seconds() -> f64 {
    let (mut ticks, mut frequency) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut ticks);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    ticks as f64 / frequency.max(1) as f64
}

const WAVE_FORMAT_IEEE_FLOAT: u16 = 3;

/// Uma fonte de áudio a ser capturada. Para ao ser largada.
pub struct AudioCapture {
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for AudioCapture {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn open(source: AudioSource) -> windows::core::Result<(IAudioClient, IAudioCaptureClient)> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let device = devices.GetDefaultAudioEndpoint(if source == AudioSource::System { eRender } else { eCapture }, eConsole)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        let format = WAVEFORMATEX { wFormatTag: WAVE_FORMAT_IEEE_FLOAT, nChannels: 2, nSamplesPerSec: 48_000, nAvgBytesPerSec: 48_000 * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        let mut flags = AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        if source == AudioSource::System {
            flags |= AUDCLNT_STREAMFLAGS_LOOPBACK;
        }
        // (memória para 200 ms)
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, flags, 2_000_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        Ok((client, capture))
    }
}

/// Começa a capturar `source`; cada bloco é entregue a `sink` (amostras estéreo intercaladas a 48 kHz e a hora da
/// primeira). Falha se não houver dispositivo ou se o Windows não der acesso (privacidade do microfone).
pub fn start(source: AudioSource, sink: impl Fn(Vec<f32>, f64) + Send + 'static) -> Result<AudioCapture, String> {
    let stop = Arc::new(AtomicBool::new(false));
    let (ready, opened) = mpsc::channel::<Result<(), String>>();
    let flag = stop.clone();
    let thread = std::thread::spawn(move || {
        let (client, capture) = match open(source) {
            Ok(pair) => {
                let _ = ready.send(Ok(()));
                pair
            }
            Err(e) => {
                let _ = ready.send(Err(e.to_string()));
                return;
            }
        };
        'capture: while !flag.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(10));
            loop {
                let Ok(pending) = (unsafe { capture.GetNextPacketSize() }) else { break 'capture };
                if pending == 0 {
                    break;
                }
                let (mut data, mut frames, mut flags, mut heard) = (std::ptr::null_mut(), 0u32, 0u32, 0u64);
                if unsafe { capture.GetBuffer(&mut data, &mut frames, &mut flags, None, Some(&mut heard)) }.is_err() {
                    break 'capture;
                }
                let count = frames as usize * 2;
                let samples = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    vec![0.0; count]
                } else {
                    unsafe { std::slice::from_raw_parts(data as *const f32, count) }.to_vec()
                };
                let _ = unsafe { capture.ReleaseBuffer(frames) };
                if !samples.is_empty() {
                    sink(samples, heard as f64 / 10_000_000.0);
                }
            }
        }
        let _ = unsafe { client.Stop() };
    });
    match opened.recv() {
        Ok(Ok(())) => Ok(AudioCapture { stop, thread: Some(thread) }),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("a captura de áudio não arrancou".into()),
    }
}
