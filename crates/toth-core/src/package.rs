// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Uma captura `.capture` guarda: `document.json`, `assets/original.png` (imutável), `assets/*.png`
//! (imagens coladas) e `preview.png`. Ver `CaptureContainer` para o formato (arquivo ZIP ou pasta antiga).

use crate::container::CaptureContainer;
use crate::error::CoreError;
use crate::model::CaptureDocument;
use std::collections::BTreeMap;
use std::path::Path;

pub const DOCUMENT_FILE: &str = "document.json";
pub const ORIGINAL_FILE: &str = "assets/original.png";
pub const PREVIEW_FILE: &str = "preview.png";

/// `document.json`: indentado e com as chaves por ordem alfabética, como na app macOS.
pub fn encode(doc: &CaptureDocument) -> Result<Vec<u8>, CoreError> {
    // `Value` guarda os objetos num mapa ordenado, por isso as chaves saem por ordem alfabética
    let mut value = serde_json::to_value(doc)?;
    whole_numbers_as_integers(&mut value);
    Ok(serde_json::to_vec_pretty(&value)?)
}

/// A app macOS escreve `4` e não `4.0` quando o número é inteiro: faz-se o mesmo.
fn whole_numbers_as_integers(value: &mut serde_json::Value) {
    use serde_json::Value;
    match value {
        Value::Number(n) => {
            if let Some(f) = n.as_f64().filter(|_| n.is_f64()) {
                if f.fract() == 0.0 && f.abs() < 9.0e15 {
                    *value = Value::from(f as i64);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(whole_numbers_as_integers),
        Value::Object(map) => map.values_mut().for_each(whole_numbers_as_integers),
        _ => {}
    }
}

pub fn decode(data: &[u8]) -> Result<CaptureDocument, CoreError> {
    let doc: CaptureDocument = serde_json::from_slice(data)?;
    if doc.format_version > CaptureDocument::CURRENT_FORMAT_VERSION {
        return Err(CoreError::UnsupportedVersion(doc.format_version));
    }
    Ok(doc)
}

/// Grava o documento no contentor (e o original, só se ainda não existir: nunca é sobrescrito).
pub fn save(doc: &CaptureDocument, original_image: Option<&[u8]>, container: &mut CaptureContainer) -> Result<(), CoreError> {
    container.write(DOCUMENT_FILE, encode(doc)?)?;
    if let Some(data) = original_image {
        if !container.exists(ORIGINAL_FILE) {
            container.write(ORIGINAL_FILE, data.to_vec())?;
        }
    }
    container.flush()
}

pub fn read(container: &CaptureContainer) -> Result<CaptureDocument, CoreError> {
    let data = container.data(DOCUMENT_FILE).ok_or(CoreError::MissingDocument)?;
    decode(&data)
}

/// Atalho por caminho: se não existe cria um **arquivo** novo; se for uma pasta antiga, continua a usá-la.
pub fn write_path(doc: &CaptureDocument, original_image: Option<&[u8]>, path: impl AsRef<Path>) -> Result<(), CoreError> {
    let path = path.as_ref();
    let mut container = if path.exists() {
        CaptureContainer::open(path)?
    } else {
        let mut entries = BTreeMap::new();
        entries.insert(DOCUMENT_FILE.to_string(), encode(doc)?);
        CaptureContainer::create_archive(path, &entries)?
    };
    save(doc, original_image, &mut container)
}

pub fn read_path(path: impl AsRef<Path>) -> Result<CaptureDocument, CoreError> {
    read(&CaptureContainer::open(path)?)
}
