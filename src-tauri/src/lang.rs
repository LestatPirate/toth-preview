// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Idioma da app: português ou inglês, ou o do sistema. As frases da interface traduzem-se do lado da interface
//! (as chaves são as frases em português, como no Mac); aqui ficam só as que o núcleo escreve: o menu do ícone da
//! área de notificação e os títulos das janelas.

use crate::AppState;
use tauri::{AppHandle, Manager};

/// `pt` ou `en` a partir da escolha (`system`, `pt`, `en`) e do idioma do sistema: português se este começar por
/// «pt», senão inglês.
pub fn resolve(choice: &str, system_locale: Option<&str>) -> &'static str {
    match choice {
        "pt" => "pt",
        "en" => "en",
        _ => {
            if system_locale.is_some_and(|l| l.to_lowercase().starts_with("pt")) {
                "pt"
            } else {
                "en"
            }
        }
    }
}

/// O idioma em vigor. `--lang <código>` no arranque manda; os testes correm em português.
pub fn effective(app: &AppHandle) -> &'static str {
    let state = app.state::<AppState>();
    if let Some(forced) = &state.startup.lang {
        return resolve(forced, None);
    }
    if state.startup.testing() {
        return "pt";
    }
    let choice = state.settings.lock().unwrap().language.clone();
    resolve(&choice, sys_locale::get_locale().as_deref())
}

const EN: [(&str, &str); 12] = [
    ("Abrir janela do Toth", "Open Toth window"),
    ("Capturar região", "Capture region"),
    ("Capturar janela", "Capture window"),
    ("Capturar ecrã inteiro", "Capture full screen"),
    ("Abrir Biblioteca", "Open Library"),
    ("Abrir pasta de capturas", "Open captures folder"),
    ("Preferências…", "Preferences…"),
    ("Procurar atualizações…", "Check for Updates…"),
    ("Sair", "Quit"),
    ("Texto da captura", "Captured text"),
    ("Original", "Original"),
    ("Personalizado", "Custom"),
];

/// A frase no idioma dado (a própria frase, se não houver tradução).
pub fn translate(lang: &str, pt: &str) -> String {
    if lang == "en" {
        if let Some((_, en)) = EN.iter().find(|(key, _)| *key == pt) {
            return en.to_string();
        }
    }
    pt.to_string()
}

/// A frase no idioma em vigor.
pub fn tr(app: &AppHandle, pt: &str) -> String {
    translate(effective(app), pt)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_follows_the_choice_or_the_system() {
        assert_eq!(resolve("pt", Some("en-US")), "pt");
        assert_eq!(resolve("en", Some("pt-PT")), "en");
        assert_eq!(resolve("system", Some("pt-BR")), "pt");
        assert_eq!(resolve("system", Some("PT")), "pt");
        assert_eq!(resolve("system", Some("es-ES")), "en");
        assert_eq!(resolve("system", None), "en");
        assert_eq!(resolve("qualquer", Some("pt-PT")), "pt");
    }

    #[test]
    fn menu_texts_have_english() {
        assert_eq!(translate("en", "Capturar região"), "Capture region");
        assert_eq!(translate("pt", "Capturar região"), "Capturar região");
        assert_eq!(translate("en", "frase sem tradução"), "frase sem tradução");
    }
}
