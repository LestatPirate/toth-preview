// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Preferências da app (um ficheiro JSON na pasta de configuração) e a combinação de teclas do atalho de captura.

use serde::{Deserialize, Serialize};
use std::path::Path;

/// Combinação de teclas para o atalho global. `code` é o código físico da tecla como o navegador o dá
/// (`Digit4`, `KeyC`, `F5`, `PrintScreen`); `label` é o texto a mostrar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KeyCombo {
    #[serde(default)]
    pub ctrl: bool,
    #[serde(default)]
    pub alt: bool,
    #[serde(default)]
    pub shift: bool,
    /// Tecla Windows (⌘ no Mac).
    #[serde(default)]
    pub meta: bool,
    pub code: String,
    pub label: String,
}

#[derive(Debug, PartialEq)]
pub enum Problem {
    /// Sem Ctrl, Alt ou Windows (e não é uma tecla de função): escrever normalmente dispararia o atalho.
    NeedsModifier,
    /// Combinação que o sistema já usa.
    ReservedBySystem(String),
    /// A tecla não serve (só modificadores, ou desconhecida).
    BadKey,
}

impl Default for KeyCombo {
    /// Ctrl+Shift+4, o mesmo do Mac (⌃⇧4).
    fn default() -> Self {
        KeyCombo { ctrl: true, alt: false, shift: true, meta: false, code: "Digit4".into(), label: "4".into() }
    }
}

impl KeyCombo {
    fn is_function_key(&self) -> bool {
        self.code == "PrintScreen" || self.code.strip_prefix('F').is_some_and(|n| n.parse::<u8>().is_ok_and(|n| (1..=24).contains(&n)))
    }

    /// Como se mostra: `Ctrl+Shift+4` (no Mac, `⌃⇧4`).
    pub fn shown(&self) -> String {
        if cfg!(target_os = "macos") {
            let mut s = String::new();
            for (on, sym) in [(self.ctrl, "⌃"), (self.alt, "⌥"), (self.shift, "⇧"), (self.meta, "⌘")] {
                if on {
                    s.push_str(sym);
                }
            }
            return s + &self.label;
        }
        let mut parts: Vec<&str> = Vec::new();
        for (on, name) in [(self.ctrl, "Ctrl"), (self.alt, "Alt"), (self.shift, "Shift"), (self.meta, "Win")] {
            if on {
                parts.push(name);
            }
        }
        parts.push(&self.label);
        parts.join("+")
    }

    /// A combinação no formato do registo de atalhos: `control+shift+Digit4`.
    pub fn accelerator(&self) -> String {
        let mut parts: Vec<&str> = Vec::new();
        for (on, name) in [(self.ctrl, "control"), (self.alt, "alt"), (self.shift, "shift"), (self.meta, "super")] {
            if on {
                parts.push(name);
            }
        }
        parts.push(&self.code);
        parts.join("+")
    }

    pub fn problem(&self) -> Option<Problem> {
        const MODIFIER_CODES: [&str; 8] = ["ControlLeft", "ControlRight", "ShiftLeft", "ShiftRight", "AltLeft", "AltRight", "MetaLeft", "MetaRight"];
        if self.code.is_empty() || self.label.is_empty() || MODIFIER_CODES.contains(&self.code.as_str()) {
            return Some(Problem::BadKey);
        }
        if !self.is_function_key() && !(self.ctrl || self.alt || self.meta) {
            return Some(Problem::NeedsModifier);
        }
        // combinações do sistema: o Windows fica com elas e o atalho nunca dispararia
        let reserved: [(&str, bool, bool, bool, bool, &str); 9] = [
            ("Tab", false, true, false, false, "Alt+Tab"),
            ("F4", false, true, false, false, "Alt+F4"),
            ("Escape", false, true, false, false, "Alt+Esc"),
            ("Escape", true, false, false, false, "Ctrl+Esc"),
            ("Escape", true, false, true, false, "Ctrl+Shift+Esc"),
            ("Delete", true, true, false, false, "Ctrl+Alt+Delete"),
            ("KeyL", false, false, false, true, "Win+L"),
            ("KeyD", false, false, false, true, "Win+D"),
            ("Tab", false, false, false, true, "Win+Tab"),
        ];
        if cfg!(not(target_os = "macos")) {
            for (code, ctrl, alt, shift, meta, name) in reserved {
                if self.code == code && self.ctrl == ctrl && self.alt == alt && self.shift == shift && self.meta == meta {
                    return Some(Problem::ReservedBySystem(name.to_string()));
                }
            }
        }
        None
    }

    /// A mensagem a mostrar quando a combinação não serve.
    pub fn problem_message(&self) -> Option<String> {
        Some(match self.problem()? {
            Problem::NeedsModifier => "Use também Ctrl, Alt ou a tecla Windows (ou uma tecla de função, como F5).".to_string(),
            Problem::ReservedBySystem(name) => format!("{name} é usado pelo Windows. Escolha outra combinação."),
            Problem::BadKey => "Esta tecla não pode ser usada.".to_string(),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// Pasta das capturas escolhida pelo utilizador; `None` = a pasta por omissão.
    pub capture_folder: Option<String>,
    pub capture_shortcut: KeyCombo,
    /// Capturar uma janela com a sombra à volta, em fundo transparente.
    pub capture_window_shadow: bool,
    /// O rato entra na captura, como objeto à parte (só macOS).
    pub capture_pointer: bool,
    /// «Só uma linha» na janela do texto capturado.
    pub text_capture_single_line: bool,
    /// Idioma da app: `system`, `pt` ou `en`.
    pub language: String,
    /// O ícone da aplicação escolhido (`original`, uma variante, ou `custom`).
    pub app_icon: String,
    /// Procurar atualizações automaticamente (no máximo uma vez por dia).
    pub update_auto_check: bool,
    /// Quando foi a última verificação de atualizações com resposta (segundos Unix).
    pub update_last_check: Option<i64>,
    /// A versão que o utilizador mandou ignorar.
    pub update_skipped_tag: Option<String>,
    /// Os relatórios de falha até este instante (segundos Unix) já foram vistos.
    pub crash_seen_until: Option<f64>,
    /// A faixa de capturas recentes por baixo do editor está à vista.
    pub library_strip_visible: bool,
    /// Capturas ocultas da faixa (nomes de ficheiro); continuam na biblioteca.
    pub strip_hidden: Vec<String>,
    /// Gravar o áudio do sistema nos vídeos (a última escolha na barra da gravação).
    pub video_system_audio: bool,
    /// Gravar o microfone nos vídeos.
    pub video_microphone: bool,
    /// O microfone escolhido para os vídeos (o identificador que o sistema lhe dá); `None`: o do sistema.
    pub video_microphone_id: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { capture_folder: None, capture_shortcut: KeyCombo::default(), capture_window_shadow: true, capture_pointer: true,
            text_capture_single_line: false,
            language: "system".into(),
            app_icon: "original".into(),
            update_auto_check: true,
            update_last_check: None,
            update_skipped_tag: None,
            crash_seen_until: None,
            library_strip_visible: true,
            strip_hidden: Vec::new(),
            video_system_audio: true,
            video_microphone: false,
            video_microphone_id: None,
        }
    }
}

impl Settings {
    /// Lê as preferências; sem ficheiro (ou com um ilegível) ficam as de omissão. Um atalho inválido volta ao padrão.
    pub fn load(path: &Path) -> Settings {
        let mut s: Settings = std::fs::read(path).ok().and_then(|d| serde_json::from_slice(&d).ok()).unwrap_or_default();
        if s.capture_shortcut.problem().is_some() {
            s.capture_shortcut = KeyCombo::default();
        }
        s
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("não foi possível criar {}: {e}", dir.display()))?;
        }
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        std::fs::write(path, data).map_err(|e| format!("não foi possível guardar as preferências: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn combo(ctrl: bool, alt: bool, shift: bool, meta: bool, code: &str, label: &str) -> KeyCombo {
        KeyCombo { ctrl, alt, shift, meta, code: code.into(), label: label.into() }
    }

    #[test]
    fn shortcut_rules() {
        assert_eq!(KeyCombo::default().problem(), None);
        assert_eq!(KeyCombo::default().accelerator(), "control+shift+Digit4");
        assert_eq!(combo(false, false, true, false, "KeyA", "A").problem(), Some(Problem::NeedsModifier));
        assert_eq!(combo(false, false, false, false, "F5", "F5").problem(), None);
        assert_eq!(combo(false, false, false, false, "PrintScreen", "PrtSc").problem(), None);
        assert_eq!(combo(true, false, false, false, "ControlLeft", "Ctrl").problem(), Some(Problem::BadKey));
        if cfg!(windows) {
            assert_eq!(KeyCombo::default().shown(), "Ctrl+Shift+4");
            assert_eq!(combo(false, true, false, false, "F4", "F4").problem(), Some(Problem::ReservedBySystem("Alt+F4".into())));
        }
    }

    #[test]
    fn settings_round_trip_and_defaults() {
        let dir = std::env::temp_dir().join(format!("toth-settings-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        assert_eq!(Settings::load(&path), Settings::default());
        let mut s = Settings::default();
        s.capture_folder = Some("D:\\Capturas".into());
        s.capture_window_shadow = false;
        s.capture_shortcut = combo(true, true, false, false, "KeyK", "K");
        s.save(&path).unwrap();
        assert_eq!(Settings::load(&path), s);
        // um atalho inválido no ficheiro volta ao padrão; o resto fica
        std::fs::write(&path, r#"{"captureShortcut":{"code":"KeyA","label":"A"},"captureWindowShadow":false}"#).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded.capture_shortcut, KeyCombo::default());
        assert!(!loaded.capture_window_shadow);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
