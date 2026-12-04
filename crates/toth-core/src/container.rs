// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Onde vive uma captura: um **arquivo** `.capture` (ZIP, formato novo) ou uma **pasta** `.capture` (formato
//! antigo, que continua a abrir). Quem usa o contentor não precisa de saber qual dos dois é.
//!
//! Entradas: `document.json`, `assets/original.png` (imutável), `assets/<uuid>.png` (imagens coladas), `preview.png`.

use crate::error::CoreError;
use crate::zip;
use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Folder,
    Archive,
}

pub struct CaptureContainer {
    path: PathBuf,
    kind: Kind,
    /// Só no arquivo (em memória até ao `flush`).
    entries: BTreeMap<String, Vec<u8>>,
    dirty: bool,
}

/// Gravação atómica: escreve num ficheiro temporário ao lado e troca-o de uma vez (nunca fica meio-escrito).
pub(crate) fn write_atomic(path: &Path, data: &[u8]) -> Result<(), CoreError> {
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    let result = (|| -> std::io::Result<()> {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    Ok(result?)
}

fn entry_path(root: &Path, rel: &str) -> PathBuf {
    let mut p = root.to_path_buf();
    for part in rel.split('/') {
        p.push(part);
    }
    p
}

impl CaptureContainer {
    /// Abre uma captura existente (pasta ou arquivo).
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let path = path.as_ref().to_path_buf();
        let meta = fs::metadata(&path)?;
        if meta.is_dir() {
            Ok(CaptureContainer { path, kind: Kind::Folder, entries: BTreeMap::new(), dirty: false })
        } else {
            let entries = zip::read_all(&path)?;
            Ok(CaptureContainer { path, kind: Kind::Archive, entries, dirty: false })
        }
    }

    /// Cria um arquivo novo com estas entradas.
    pub fn create_archive(path: impl AsRef<Path>, entries: &BTreeMap<String, Vec<u8>>) -> Result<Self, CoreError> {
        write_atomic(path.as_ref(), &zip::make(entries)?)?;
        Self::open(path)
    }

    pub fn is_folder_capture(path: impl AsRef<Path>) -> bool {
        let p = path.as_ref();
        p.extension().is_some_and(|e| e == "capture") && p.is_dir()
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }

    pub fn data(&self, rel: &str) -> Option<Vec<u8>> {
        match self.kind {
            Kind::Archive => self.entries.get(rel).cloned(),
            Kind::Folder => fs::read(entry_path(&self.path, rel)).ok(),
        }
    }

    pub fn exists(&self, rel: &str) -> bool {
        match self.kind {
            Kind::Archive => self.entries.contains_key(rel),
            Kind::Folder => entry_path(&self.path, rel).exists(),
        }
    }

    /// Num arquivo só fica gravado após `flush()`; numa pasta grava logo.
    pub fn write(&mut self, rel: &str, data: Vec<u8>) -> Result<(), CoreError> {
        match self.kind {
            Kind::Archive => {
                self.entries.insert(rel.to_string(), data);
                self.dirty = true;
                Ok(())
            }
            Kind::Folder => {
                let file = entry_path(&self.path, rel);
                if let Some(dir) = file.parent() {
                    fs::create_dir_all(dir)?;
                }
                write_atomic(&file, &data)
            }
        }
    }

    pub fn flush(&mut self) -> Result<(), CoreError> {
        if self.kind != Kind::Archive || !self.dirty {
            return Ok(());
        }
        write_atomic(&self.path, &zip::make(&self.entries)?)?;
        self.dirty = false;
        Ok(())
    }

    /// Caminhos das entradas, relativos e com `/`, por ordem alfabética.
    pub fn paths(&self) -> Vec<String> {
        match self.kind {
            Kind::Archive => self.entries.keys().cloned().collect(),
            Kind::Folder => {
                let mut out = Vec::new();
                walk(&self.path, "", &mut out);
                out.sort();
                out
            }
        }
    }

    /// Lê uma entrada sem abrir o contentor inteiro (miniaturas): numa pasta lê o ficheiro, num arquivo só aquela entrada.
    pub fn read_entry(rel: &str, path: impl AsRef<Path>) -> Option<Vec<u8>> {
        let path = path.as_ref();
        let meta = fs::metadata(path).ok()?;
        if meta.is_dir() { fs::read(entry_path(path, rel)).ok() } else { zip::read_entry(rel, path) }
    }

    /// Compacta uma captura em pasta num arquivo `.capture` em `destination` (a pasta não é tocada).
    /// Confere o resultado entrada a entrada antes de devolver.
    pub fn archive(folder: impl AsRef<Path>, destination: impl AsRef<Path>) -> Result<(), CoreError> {
        let destination = destination.as_ref();
        let src = Self::open(folder)?;
        let mut all: BTreeMap<String, Vec<u8>> = BTreeMap::new();
        for p in src.paths() {
            if let Some(d) = src.data(&p) {
                all.insert(p, d);
            }
        }
        if !all.contains_key(crate::package::DOCUMENT_FILE) {
            return Err(CoreError::MissingDocument);
        }
        let made = Self::create_archive(destination, &all)?;
        for (p, d) in &all {
            if made.entries.get(p) != Some(d) {
                let _ = fs::remove_file(destination);
                return Err(CoreError::Corrupt(format!("verificação falhou em {p}")));
            }
        }
        if made.paths() != all.keys().cloned().collect::<Vec<_>>() {
            let _ = fs::remove_file(destination);
            return Err(CoreError::Corrupt("lista de entradas diferente".into()));
        }
        Ok(())
    }
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(read) = fs::read_dir(dir) else { return };
    for item in read.flatten() {
        let name = item.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let path = item.path();
        if path.is_dir() {
            walk(&path, &rel, out);
        } else {
            out.push(rel);
        }
    }
}
