// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! «Texto» na captura: o texto reconhecido na área escolhida, já copiado, numa janela pequena onde se pode
//! corrigir, juntar numa só linha e copiar de novo. Nada vai para a biblioteca nem para o editor.

use crate::{AppState, capture, desk, ocr};
use image::RgbaImage;
use serde::Serialize;
use tauri::ipc::Response;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

const WINDOW_LABEL: &str = "text";

/// O resultado da última captura de texto (o que a janela mostra).
pub struct TextCapture {
    lines: Vec<String>,
    /// A área capturada, em PNG, para a pré-visualização.
    png: Vec<u8>,
    /// Porque não há texto, se o reconhecimento não pôde correr.
    problem: Option<String>,
}

fn copy_text(app: &AppHandle, text: &str) -> Result<(), String> {
    // os testes não tocam na área de transferência do utilizador
    if app.state::<AppState>().startup.testing() || text.is_empty() {
        return Ok(());
    }
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).map_err(|e| format!("não foi possível copiar: {e}"))
}

/// Reconhece o texto da imagem, copia-o e mostra a janela. Chamar fora da linha principal.
pub fn show(app: &AppHandle, image: &RgbaImage) {
    let (lines, problem) = match ocr::recognize(image) {
        Ok(lines) => (lines.into_iter().map(|l| l.text).collect::<Vec<_>>(), None),
        Err(e) => (Vec::new(), Some(e)),
    };
    let state = app.state::<AppState>();
    let single_line = state.settings.lock().unwrap().text_capture_single_line;
    let text = ocr::join(&lines, single_line);
    let _ = copy_text(app, &text);
    *state.text_capture.lock().unwrap() = Some(TextCapture { lines, png: capture::encode_png(image).unwrap_or_default(), problem });

    if let Some(old) = app.get_webview_window(WINDOW_LABEL) {
        let _ = old.destroy();
    }
    crate::shots::wait_closed(app, &[WINDOW_LABEL]);
    crate::shots::wait_closed(app, &crate::shots::CAPTURE_WINDOWS);
    let built = WebviewWindowBuilder::new(app, WINDOW_LABEL, WebviewUrl::App("text.html".into()))
        .title(crate::lang::tr(app, "Texto da captura"))
        .inner_size(460.0, 360.0)
        .min_inner_size(320.0, 240.0)
        .always_on_top(true)
        .center()
        .build();
    match built {
        Ok(window) => {
            let _ = window.set_focus();
        }
        Err(e) => {
            let _ = app.emit_to("main", "capture-error", format!("não foi possível abrir a janela do texto: {e}"));
        }
    }
    let _ = app.emit_to("main", "text-captured", text);
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextCaptureInfo {
    lines: Vec<String>,
    single_line: bool,
    problem: Option<String>,
    has_image: bool,
}

#[tauri::command]
pub fn text_capture_info(state: State<AppState>) -> Result<TextCaptureInfo, String> {
    let guard = state.text_capture.lock().unwrap();
    let t = guard.as_ref().ok_or("não há texto capturado")?;
    Ok(TextCaptureInfo {
        lines: t.lines.clone(),
        single_line: state.settings.lock().unwrap().text_capture_single_line,
        problem: t.problem.clone(),
        has_image: !t.png.is_empty(),
    })
}

#[tauri::command]
pub fn text_capture_image(state: State<AppState>) -> Result<Response, String> {
    let guard = state.text_capture.lock().unwrap();
    Ok(Response::new(guard.as_ref().ok_or("não há texto capturado")?.png.clone()))
}

/// Copia o texto como está na janela.
#[tauri::command]
pub fn text_capture_copy(text: String, app: AppHandle) -> Result<(), String> {
    copy_text(&app, &text)
}

#[tauri::command]
pub fn text_capture_close(window: tauri::WebviewWindow) {
    let _ = window.destroy();
}

/// Guarda a escolha «Só uma linha» para as próximas capturas de texto.
#[tauri::command]
pub fn text_capture_single_line(on: bool, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.text_capture_single_line = on;
        s.clone()
    };
    snapshot.save(&desk::settings_path(&app)?)
}
