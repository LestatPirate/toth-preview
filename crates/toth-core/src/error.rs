// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

use std::fmt;

/// Falhas do núcleo (ZIP, pacote e documento).
#[derive(Debug)]
pub enum CoreError {
    Io(std::io::Error),
    /// O ficheiro não é um ZIP.
    NotAZip,
    /// ZIP estragado (o texto diz o quê).
    Corrupt(String),
    /// Entrada comprimida: o Toth só lê e escreve entradas sem compressão (método 0).
    UnsupportedCompression { entry: String, method: u16 },
    TooLarge,
    /// O pacote não tem `document.json`.
    MissingDocument,
    /// Gravado por uma versão mais recente do formato.
    UnsupportedVersion(i64),
    /// `document.json` inválido.
    Json(String),
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CoreError::Io(e) => write!(f, "erro de leitura/escrita: {e}"),
            CoreError::NotAZip => write!(f, "o ficheiro não é um arquivo .capture (ZIP)"),
            CoreError::Corrupt(what) => write!(f, "arquivo corrompido: {what}"),
            CoreError::UnsupportedCompression { entry, method } => {
                write!(f, "entrada «{entry}» comprimida (método {method}), não suportado")
            }
            CoreError::TooLarge => write!(f, "arquivo demasiado grande"),
            CoreError::MissingDocument => write!(f, "falta o document.json"),
            CoreError::UnsupportedVersion(v) => {
                write!(f, "formato {v} mais recente do que esta versão do Toth")
            }
            CoreError::Json(e) => write!(f, "document.json inválido: {e}"),
        }
    }
}

impl std::error::Error for CoreError {}

impl From<std::io::Error> for CoreError {
    fn from(e: std::io::Error) -> Self {
        CoreError::Io(e)
    }
}

impl From<serde_json::Error> for CoreError {
    fn from(e: serde_json::Error) -> Self {
        CoreError::Json(e.to_string())
    }
}
