// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! A biblioteca: as capturas da pasta das capturas, com o que a pesquisa precisa de cada uma, e a mudança de pasta.

use chrono::{Local, NaiveDateTime, TimeZone};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use toth_core::{CaptureContainer, package};

/// Texto reconhecido na imagem (OCR), guardado dentro de cada captura pelo Mac.
pub const TEXT_FILE: &str = "text.txt";
/// Subpasta dos carimbos importados dentro da pasta das capturas.
pub const STAMPS_SUBFOLDER: &str = "Carimbos";
const VIDEO_EXTENSIONS: [&str; 3] = ["mp4", "mov", "m4v"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryItem {
    pub path: String,
    /// Nome do ficheiro sem a extensão.
    pub stem: String,
    /// Nome dado pelo utilizador, se tiver.
    pub title: Option<String>,
    pub annotation_text: String,
    /// `None` = o texto da imagem ainda não foi reconhecido.
    pub recognized_text: Option<String>,
    /// A data no nome do ficheiro (hora local), em milissegundos; `None` se o nome não a tiver.
    pub name_date_ms: Option<i64>,
    pub modified_ms: i64,
    /// Captura antiga, numa pasta em vez de um ficheiro.
    pub folder_capture: bool,
    /// É um vídeo (um pacote `.tothvideo`) e não uma captura de imagem.
    pub video: bool,
    /// Duração do vídeo, em segundos, se for conhecida.
    pub seconds: Option<f64>,
}

impl LibraryItem {
    fn sort_key(&self) -> i64 {
        self.name_date_ms.unwrap_or(self.modified_ms)
    }
}

/// A data no nome do ficheiro: `Toth_2026-10-15_17.43.28[_2]`; também os antigos `Toth 2026-…` e `Capture 2026-…`.
pub fn date_from_name(stem: &str) -> Option<NaiveDateTime> {
    ["Toth_", "Toth ", "Capture "].iter().find_map(|prefix| {
        let rest = stem.strip_prefix(prefix)?;
        let stamp: String = rest.chars().take(19).collect::<String>().replace('_', " ");
        NaiveDateTime::parse_from_str(&stamp, "%Y-%m-%d %H.%M.%S").ok()
    })
}

fn extension(path: &Path) -> String {
    path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default()
}

fn modified_ms(path: &Path) -> i64 {
    std::fs::metadata(path).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64).unwrap_or(0)
}

fn read_item(path: &Path) -> LibraryItem {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let doc = CaptureContainer::read_entry(package::DOCUMENT_FILE, path).and_then(|d| package::decode(&d).ok());
    LibraryItem {
        path: path.to_string_lossy().into_owned(),
        title: doc.as_ref().and_then(|d| d.title.clone()),
        annotation_text: doc.as_ref().map(|d| d.annotation_text()).unwrap_or_default(),
        recognized_text: CaptureContainer::read_entry(TEXT_FILE, path).map(|t| String::from_utf8_lossy(&t).into_owned()),
        name_date_ms: date_from_name(&stem).and_then(|d| Local.from_local_datetime(&d).earliest()).map(|d| d.timestamp_millis()),
        modified_ms: modified_ms(path),
        folder_capture: CaptureContainer::is_folder_capture(path),
        video: false,
        seconds: None,
        stem,
    }
}

/// Um vídeo da biblioteca: não tem anotações nem texto para reconhecer.
fn read_video(path: &Path) -> LibraryItem {
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    LibraryItem {
        path: path.to_string_lossy().into_owned(),
        title: None,
        annotation_text: String::new(),
        recognized_text: Some(String::new()),
        name_date_ms: date_from_name(&stem).and_then(|d| Local.from_local_datetime(&d).earliest()).map(|d| d.timestamp_millis()),
        modified_ms: modified_ms(path),
        folder_capture: false,
        video: true,
        seconds: crate::videocap::read_info(path).map(|i| i.seconds),
        stem,
    }
}

/// As capturas da pasta, da mais recente para a mais antiga.
pub fn list(folder: &Path) -> Vec<LibraryItem> {
    let Ok(dir) = std::fs::read_dir(folder) else { return Vec::new() };
    let mut items: Vec<LibraryItem> = dir
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')))
        .filter_map(|p| match extension(&p).as_str() {
            "capture" => Some(read_item(&p)),
            // (um pacote de vídeo só conta se tiver o vídeo lá dentro)
            crate::videocap::PACKAGE_EXTENSION if crate::videocap::media_file(&p).is_some() => Some(read_video(&p)),
            _ => None,
        })
        .collect();
    items.sort_by(|a, b| b.sort_key().cmp(&a.sort_key()).then_with(|| b.stem.cmp(&a.stem)));
    items
}

/// O caminho está diretamente dentro da pasta (nunca se mexe em ficheiros fora da pasta das capturas).
pub fn is_inside(folder: &Path, path: &Path) -> bool {
    let norm = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.to_path_buf());
    path.parent().is_some_and(|parent| norm(parent) == norm(folder))
}

// ---- Mudar de pasta

/// O que pertence ao Toth dentro de uma pasta: capturas, vídeos e as suas edições, e a subpasta dos carimbos.
/// Mais nada é tocado.
pub fn owned_items(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut items: Vec<PathBuf> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let ext = extension(p);
            !name.starts_with('.') && (ext == "capture" || ext == "edicao" || ext == "tothvideo" || VIDEO_EXTENSIONS.contains(&ext.as_str()) || name == STAMPS_SUBFOLDER)
        })
        .collect();
    items.sort();
    items
}

#[derive(Default, Serialize, Debug)]
pub struct MoveResult {
    pub moved: usize,
    /// O que ficou na pasta antiga (já existia no destino, ou não se conseguiu mover).
    pub failed: Vec<String>,
}

fn copy_tree(from: &Path, to: &Path) -> std::io::Result<()> {
    if from.is_dir() {
        std::fs::create_dir_all(to)?;
        for entry in std::fs::read_dir(from)? {
            let entry = entry?;
            copy_tree(&entry.path(), &to.join(entry.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(from, to).map(|_| ())
    }
}

/// Move um item; entre discos diferentes copia e só depois apaga a origem.
fn move_item(from: &Path, to: &Path) -> std::io::Result<()> {
    if std::fs::rename(from, to).is_ok() {
        return Ok(());
    }
    if let Err(e) = copy_tree(from, to) {
        let _ = if to.is_dir() { std::fs::remove_dir_all(to) } else { std::fs::remove_file(to) };
        return Err(e);
    }
    if from.is_dir() { std::fs::remove_dir_all(from) } else { std::fs::remove_file(from) }
}

/// Move o que é do Toth de `from` para `to`, item a item. Nada é apagado sem estar no destino; se já existir lá
/// um item com o mesmo nome, esse fica onde está e é reportado. Os carimbos juntam-se aos que já lá estejam.
pub fn move_contents(from: &Path, to: &Path) -> MoveResult {
    let mut r = MoveResult::default();
    if from == to || !from.exists() || std::fs::create_dir_all(to).is_err() {
        return r;
    }
    for item in owned_items(from) {
        let name = item.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let dest = to.join(&name);
        if name == STAMPS_SUBFOLDER && dest.exists() {
            let sub = move_stamp_files(&item, &dest);
            r.moved += sub.moved;
            r.failed.extend(sub.failed);
            continue;
        }
        if dest.exists() {
            r.failed.push(name);
            continue;
        }
        match move_item(&item, &dest) {
            Ok(()) if dest.exists() => r.moved += 1,
            _ => r.failed.push(name),
        }
    }
    r
}

fn move_stamp_files(from: &Path, to: &Path) -> MoveResult {
    let mut r = MoveResult::default();
    let Ok(entries) = std::fs::read_dir(from) else { return r };
    for path in entries.filter_map(|e| e.ok().map(|e| e.path())) {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let dest = to.join(&name);
        if dest.exists() || move_item(&path, &dest).is_err() {
            r.failed.push(name);
        } else {
            r.moved += 1;
        }
    }
    let _ = std::fs::remove_dir(from); // só sai se ficou vazia
    r
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capture;
    use image::RgbaImage;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("toth-library-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn dates_come_from_the_file_name() {
        let d = date_from_name("Toth_2026-10-15_17.43.28_2").unwrap();
        assert_eq!(d.to_string(), "2026-10-15 17:43:28");
        assert!(date_from_name("Toth 2025-01-02 03.04.05").is_some());
        assert!(date_from_name("Capture 2025-01-02 03.04.05").is_some());
        assert_eq!(date_from_name("Férias"), None);
        assert_eq!(date_from_name("Toth_2026-13-40_99.99.99"), None);
    }

    #[test]
    fn lists_captures_newest_first_and_moves_them() {
        let from = temp("from");
        let to = temp("to");
        let image = RgbaImage::from_pixel(40, 30, image::Rgba([200, 30, 30, 255]));
        let made = capture::save_new(&from, &image, false).unwrap();
        std::fs::rename(&made, from.join("Toth_2026-01-01_10.00.00.capture")).unwrap();
        let made = capture::save_new(&from, &image, false).unwrap();
        std::fs::rename(&made, from.join("Toth_2026-03-01_10.00.00.capture")).unwrap();
        std::fs::write(from.join("notas.txt"), "não é do Toth").unwrap();
        std::fs::create_dir_all(from.join(STAMPS_SUBFOLDER)).unwrap();
        std::fs::write(from.join(STAMPS_SUBFOLDER).join("selo.png"), "png").unwrap();
        // no destino já existe uma captura com o mesmo nome: essa não é substituída
        std::fs::write(to.join("Toth_2026-01-01_10.00.00.capture"), "outra").unwrap();

        let items = list(&from);
        assert_eq!(items.iter().map(|i| i.stem.as_str()).collect::<Vec<_>>(), ["Toth_2026-03-01_10.00.00", "Toth_2026-01-01_10.00.00"]);
        assert!(items[0].name_date_ms.is_some() && items[0].title.is_none() && items[0].recognized_text.is_none() && !items[0].folder_capture);
        assert!(is_inside(&from, Path::new(&items[0].path)) && !is_inside(&to, Path::new(&items[0].path)));
        assert_eq!(owned_items(&from).len(), 3);

        let r = move_contents(&from, &to);
        assert_eq!(r.moved, 2, "{r:?}");
        assert_eq!(r.failed, ["Toth_2026-01-01_10.00.00.capture"]);
        assert!(to.join("Toth_2026-03-01_10.00.00.capture").exists() && to.join(STAMPS_SUBFOLDER).join("selo.png").exists());
        assert!(from.join("notas.txt").exists() && from.join("Toth_2026-01-01_10.00.00.capture").exists());
        assert_eq!(std::fs::read_to_string(to.join("Toth_2026-01-01_10.00.00.capture")).unwrap(), "outra");
        std::fs::remove_dir_all(&from).unwrap();
        std::fs::remove_dir_all(&to).unwrap();
    }
}
