// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! A permissão «Gravação de ecrã» do macOS. Segue `Permissions.swift`.
//!
//! Dois detalhes do macOS explicam quase todos os «autorizei e continua a pedir»:
//! 1. a permissão só passa a valer quando a app **volta a abrir** (o processo que já estava a correr continua sem
//!    ela), e fechar a janela do Toth não o fecha: fica na barra de menus. Por isso se oferece «Reiniciar»;
//! 2. o macOS liga a autorização à assinatura da app. Com assinatura *ad hoc*, cada versão nova é «outra app»: a
//!    entrada que ficou ligada nas Definições pode ser da versão anterior. Por isso se oferece «Repor a permissão».
//!
//! Nos outros sistemas não há nada a pedir: `granted()` é sempre `true`.

use tauri::AppHandle;

#[cfg(target_os = "macos")]
mod mac {
    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        pub fn CGPreflightScreenCaptureAccess() -> bool;
        pub fn CGRequestScreenCaptureAccess() -> bool;
    }

    /// O pacote `.app` de onde a app corre (`None` num executável solto, como em desenvolvimento).
    pub fn bundle() -> Option<std::path::PathBuf> {
        let exe = std::env::current_exe().ok()?;
        exe.ancestors().find(|p| p.extension().is_some_and(|x| x == "app")).map(|p| p.to_path_buf())
    }
}

/// Pode-se capturar o ecrã? (Consulta rápida, sem mostrar nada.)
pub fn granted() -> bool {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: função do sistema sem argumentos, que só lê o estado da permissão.
        unsafe { mac::CGPreflightScreenCaptureAccess() }
    }
    #[cfg(not(target_os = "macos"))]
    {
        true
    }
}

#[tauri::command]
pub fn screen_permission() -> bool {
    granted()
}

/// Uma permissão do sistema de que o Toth precisa, como a lista de permissões a mostra.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PermissionView {
    /// `screen` ou `microphone`.
    id: &'static str,
    /// `granted` (dada), `ask` (ainda não foi pedida) ou `denied` (recusada: só se muda nas Definições).
    state: &'static str,
    /// Sem ela a app não faz o essencial (capturar). As outras são para funções à parte (gravar a voz).
    required: bool,
}

/// As permissões de que o Toth precisa neste sistema e o estado de cada uma. Onde não há permissões a pedir (o
/// Windows), a lista vem vazia e a app não mostra nada.
#[tauri::command]
pub fn permissions() -> Vec<PermissionView> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: função do sistema sem argumentos, que só lê o estado da permissão.
        let microphone = match unsafe { crate::ffi::tm_microphone_status() } {
            1 => "granted",
            0 => "ask",
            _ => "denied",
        };
        // (a gravação de ecrã não tem «ainda não pedida»: ou está ligada nas Definições, ou não está)
        vec![PermissionView { id: "screen", state: if granted() { "granted" } else { "denied" }, required: true }, PermissionView { id: "microphone", state: microphone, required: false }]
    }
    #[cfg(not(target_os = "macos"))]
    {
        Vec::new()
    }
}

/// Pede uma permissão: o macOS mostra o seu aviso se ainda a pode pedir; se já foi recusada (ou é a gravação de
/// ecrã, que só se liga lá), abre a página certa das Definições.
#[tauri::command(async)]
pub fn permission_request(id: String) {
    #[cfg(target_os = "macos")]
    match id.as_str() {
        "microphone" => {
            // SAFETY: funções do sistema sem argumentos; o pedido espera pela resposta do utilizador.
            if unsafe { crate::ffi::tm_microphone_status() } == 0 {
                unsafe { crate::ffi::tm_microphone_request() };
            } else {
                let _ = std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_Microphone").spawn();
            }
        }
        _ => screen_permission_request(),
    }
    let _ = id;
}

/// Pede a permissão ao macOS (que mostra o seu aviso na primeira vez) e abre já a lista das Definições.
#[tauri::command]
pub fn screen_permission_request() {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: função do sistema sem argumentos.
        unsafe { mac::CGRequestScreenCaptureAccess() };
        let _ = std::process::Command::new("/usr/bin/open").arg("x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture").spawn();
    }
}

/// Apaga a entrada desta app na lista (fica presa à versão anterior quando a assinatura muda). Depois pede-se de novo.
#[tauri::command(async)]
pub fn screen_permission_reset(app: AppHandle) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        let id = app.config().identifier.clone();
        let status = std::process::Command::new("/usr/bin/tccutil").args(["reset", "ScreenCapture", &id]).status().map_err(|e| format!("não foi possível repor a permissão: {e}"))?;
        if !status.success() {
            return Err("não foi possível repor a permissão".into());
        }
    }
    let _ = &app;
    Ok(())
}

/// Volta a abrir a app (já com a permissão, ou com o ícone novo) e fecha esta instância. `open` e `panel` são a
/// captura e o painel com que a nova abre (`--open`, `--panel`), para se continuar onde se estava.
#[tauri::command]
pub fn app_relaunch(open: Option<String>, panel: Option<String>, app: AppHandle) {
    #[cfg(target_os = "macos")]
    if let Some(bundle) = mac::bundle() {
        let mut extra: Vec<String> = Vec::new();
        for (flag, value) in [("--open", open), ("--panel", panel)] {
            if let Some(value) = value {
                extra.extend([flag.to_string(), value]);
            }
        }
        // Espera-se que esta instância feche (10 s no máximo) e só então se abre a app, da forma normal: aberta
        // como «instância nova» (`open -n`), a Dock mostrava-a num segundo ícone em vez de usar o que está fixado.
        // Se o sistema ainda a der como aberta nesse instante, o pedido não abre nada: tenta-se outra vez.
        let script = "i=0; while /bin/kill -0 \"$1\" 2>/dev/null && [ $i -lt 50 ]; do /bin/sleep 0.2; i=$((i+1)); done; b=\"$0\"; shift; for n in 1 2 3 4 5; do /bin/sleep 0.4; if [ $# -gt 0 ]; then /usr/bin/open \"$b\" --args \"$@\"; else /usr/bin/open \"$b\"; fi; /bin/sleep 1.5; /usr/bin/pgrep -f \"$b/Contents/MacOS/\" >/dev/null && break; done";
        let _ = std::process::Command::new("/bin/sh").args(["-c", script]).arg(bundle).arg(std::process::id().to_string()).args(extra).spawn();
        app.exit(0);
        return;
    }
    let _ = (open, panel);
    app.restart();
}
