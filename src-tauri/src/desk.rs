// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Comandos da biblioteca e das preferências.

use crate::library::{self, LibraryItem, MoveResult};
use crate::settings::{KeyCombo, Settings};
use crate::{AppState, capture, ocr, shots};
use std::collections::VecDeque;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::Emitter;
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::ipc::Response;
use tauri::{AppHandle, Manager, State};
use toth_core::{CaptureContainer, package};

/// Onde ficam as preferências. Nos testes ficam na pasta de teste, para não tocar nas do utilizador.
pub fn settings_path(app: &AppHandle) -> Result<PathBuf, String> {
    let state = app.state::<AppState>();
    if state.startup.testing() {
        let dir = state.startup.library.clone().map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
        return Ok(dir.join("settings-test.json"));
    }
    let dir = app.path().app_config_dir().map_err(|e| format!("não foi possível encontrar a pasta de configuração: {e}"))?;
    Ok(dir.join("settings.json"))
}

pub fn default_folder(app: &AppHandle) -> Result<PathBuf, String> {
    let pictures = app.path().picture_dir().map_err(|e| format!("não foi possível encontrar a pasta Imagens: {e}"))?;
    Ok(pictures.join("TothCapture"))
}

fn store(app: &AppHandle, settings: &Settings) -> Result<(), String> {
    settings.save(&settings_path(app)?)
}

/// Caminho para mostrar: a pasta pessoal fica `~`.
pub fn short_path(app: &AppHandle, path: &Path) -> String {
    let text = path.to_string_lossy().into_owned();
    match app.path().home_dir() {
        Ok(home) => match text.strip_prefix(&*home.to_string_lossy()) {
            Some(rest) => format!("~{rest}"),
            None => text,
        },
        Err(_) => text,
    }
}

// ---- Biblioteca

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LibraryView {
    folder: String,
    items: Vec<LibraryItem>,
    /// Como se mostra o atalho de captura (para o texto da biblioteca vazia).
    shortcut: String,
    /// Quantas capturas ainda estão à espera de reconhecimento de texto.
    pending: usize,
}

/// O reconhecimento do texto das capturas da biblioteca, em segundo plano e uma de cada vez. O texto fica guardado
/// em `text.txt` dentro de cada captura (o original nunca muda, por isso nunca fica desatualizado).
#[derive(Default)]
pub struct Indexer {
    running: AtomicBool,
    queue: Mutex<VecDeque<PathBuf>>,
    /// Preso enquanto o texto é gravado numa captura (apagar uma captura espera por isto).
    writing: Mutex<()>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Indexed {
    path: String,
    /// `None` = não foi possível reconhecer (fica para a próxima vez).
    text: Option<String>,
    pending: usize,
    problem: Option<String>,
}

fn recognize_capture(path: &Path) -> Result<String, String> {
    let data = CaptureContainer::read_entry(package::ORIGINAL_FILE, path).ok_or("a captura não tem imagem")?;
    let image = image::load_from_memory(&data).map_err(|e| e.to_string())?.to_rgba8();
    Ok(ocr::recognize(&image)?.into_iter().map(|l| l.text).collect::<Vec<_>>().join("\n"))
}

/// Põe na fila as capturas sem texto reconhecido e arranca o trabalho, se não estiver já a correr.
fn index(app: &AppHandle, paths: Vec<PathBuf>) -> usize {
    // sem reconhecimento de texto neste sistema, não há nada para fazer em segundo plano
    if !ocr::supported() {
        return 0;
    }
    let state = app.state::<AppState>();
    let pending = {
        let mut queue = state.indexer.queue.lock().unwrap();
        *queue = paths.into();
        queue.len()
    };
    if pending == 0 || state.indexer.running.swap(true, Ordering::SeqCst) {
        return pending;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let state = app.state::<AppState>();
        loop {
            let (next, pending) = {
                let mut queue = state.indexer.queue.lock().unwrap();
                (queue.pop_front(), queue.len())
            };
            let Some(path) = next else { break };
            let result = recognize_capture(&path);
            if let Ok(text) = &result {
                // a captura aberta no editor não é reescrita por baixo dele
                let open = state.session.lock().unwrap().as_ref().is_some_and(|s| s.path == path);
                // (nem uma que entretanto tenha ido para a Reciclagem: gravá-la voltava a criá-la)
                let _guard = state.indexer.writing.lock().unwrap();
                if !open && path.exists() {
                    if let Ok(mut container) = CaptureContainer::open(&path) {
                        if container.exists(package::DOCUMENT_FILE) && container.write(library::TEXT_FILE, text.clone().into_bytes()).is_ok() {
                            let _ = container.flush();
                        }
                    }
                }
            }
            let stop = result.as_ref().is_err_and(|e| e.contains("idioma"));
            let event = Indexed {
                path: path.to_string_lossy().into_owned(),
                pending: if stop { 0 } else { pending },
                problem: result.as_ref().err().cloned(),
                text: result.ok(),
            };
            let _ = app.emit_to("main", "library-indexed", event);
            if stop {
                // sem motor de reconhecimento não vale a pena insistir nas restantes
                state.indexer.queue.lock().unwrap().clear();
                break;
            }
        }
        state.indexer.running.store(false, Ordering::SeqCst);
    });
    pending
}

#[tauri::command]
pub fn library_list(app: AppHandle, state: State<AppState>) -> Result<LibraryView, String> {
    let folder = shots::library_folder(&app)?;
    let items = library::list(&folder);
    let pending = index(&app, items.iter().filter(|i| i.recognized_text.is_none()).map(|i| PathBuf::from(&i.path)).collect());
    Ok(LibraryView {
        pending,
        items,
        folder: folder.to_string_lossy().into_owned(),
        shortcut: state.settings.lock().unwrap().capture_shortcut.shown(),
    })
}

/// O caminho, se for uma captura da pasta das capturas.
pub fn library_path(app: &AppHandle, path: &str) -> Result<PathBuf, String> {
    let path = PathBuf::from(path);
    let ours = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("capture")) || crate::videocap::is_package(&path);
    if !library::is_inside(&shots::library_folder(app)?, &path) || !ours {
        return Err("esta captura não está na pasta das capturas".into());
    }
    Ok(path)
}

/// O nome que o utilizador escreveu, pronto para ser um nome de ficheiro nos dois sistemas: sem espaços nas pontas,
/// sem os caracteres que um deles não aceita, sem começar por ponto (ficava escondido) e com um tamanho razoável.
pub fn clean_name(name: &str) -> Result<String, String> {
    let name = name.trim().trim_end_matches('.').trim();
    if name.is_empty() {
        return Err("Escreva um nome.".into());
    }
    if name.starts_with('.') || name.chars().any(|c| c.is_control() || "/\\:*?\"<>|".contains(c)) {
        return Err("O nome não pode ter / \\ : * ? \" < > | nem começar por ponto.".into());
    }
    if name.chars().count() > 120 {
        return Err("O nome é comprido demais (120 letras no máximo).".into());
    }
    Ok(name.to_string())
}

/// Muda o nome de uma captura ou de um vídeo da biblioteca (a extensão fica a mesma). Devolve o caminho novo.
/// Se estava aberta, a sessão fecha-se: quem chamou volta a abri-la pelo caminho novo.
#[tauri::command]
pub fn library_rename(path: String, name: String, app: AppHandle, state: State<AppState>) -> Result<String, String> {
    let from = library_path(&app, &path)?;
    let name = clean_name(&name)?;
    let extension = from.extension().map(|x| x.to_string_lossy().into_owned()).unwrap_or_default();
    let to = from.with_file_name(format!("{name}.{extension}"));
    if to == from {
        return Ok(path);
    }
    // (num disco que não distingue maiúsculas, mudar só a caixa do nome é o mesmo ficheiro: isso pode-se)
    let same_file = to.to_string_lossy().to_lowercase() == from.to_string_lossy().to_lowercase();
    if to.exists() && !same_file {
        return Err("Já existe uma captura com esse nome.".into());
    }
    {
        let mut session = state.session.lock().unwrap();
        if session.as_ref().is_some_and(|s| s.path == from) {
            *session = None;
        }
    }
    crate::videoedit::close_if_open(&state, &from);
    // o reconhecimento de texto em segundo plano não pode estar a gravar nesta captura, nem voltar ao nome antigo
    state.indexer.queue.lock().unwrap().retain(|p| *p != from);
    let _guard = state.indexer.writing.lock().unwrap();
    std::fs::rename(&from, &to).map_err(|e| format!("Não foi possível mudar o nome: {e}"))?;
    // quem estava oculto da faixa de baixo continua oculto, com o nome novo
    let (old, new) = (from.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(), to.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        if s.strip_hidden.iter().any(|n| *n == old) {
            s.strip_hidden.retain(|n| *n != old);
            s.strip_hidden.push(new);
            s.strip_hidden.sort();
            Some(s.clone())
        } else {
            None
        }
    };
    if let Some(snapshot) = snapshot {
        let _ = store(&app, &snapshot);
    }
    Ok(to.to_string_lossy().into_owned())
}

/// O lado maior que uma imagem nova pode ter, em píxeis.
const NEW_IMAGE_MAX: u32 = 16_000;

/// «Imagem em branco»: uma captura nova, vazia, com esse tamanho, de fundo branco ou transparente. Devolve o caminho.
#[tauri::command(async)]
pub fn new_blank_capture(width: u32, height: u32, transparent: bool, app: AppHandle) -> Result<String, String> {
    if width == 0 || height == 0 || width > NEW_IMAGE_MAX || height > NEW_IMAGE_MAX {
        return Err(format!("O tamanho tem de estar entre 1 e {NEW_IMAGE_MAX} píxeis de cada lado."));
    }
    let fill = if transparent { image::Rgba([0, 0, 0, 0]) } else { image::Rgba([255, 255, 255, 255]) };
    let image = image::RgbaImage::from_pixel(width, height, fill);
    capture::save_new(&shots::library_folder(&app)?, &image, transparent).map(|p| p.to_string_lossy().into_owned())
}

/// «Nova imagem da área de transferência»: a imagem que lá estiver passa a ser uma captura nova. Devolve o caminho.
#[tauri::command(async)]
pub fn new_capture_from_clipboard(app: AppHandle) -> Result<String, String> {
    let none = || "A área de transferência não tem nenhuma imagem.".to_string();
    let data = arboard::Clipboard::new().and_then(|mut c| c.get_image()).map_err(|_| none())?;
    let image = image::RgbaImage::from_raw(data.width as u32, data.height as u32, data.bytes.into_owned()).ok_or_else(none)?;
    if image.width() == 0 || image.height() == 0 {
        return Err(none());
    }
    let transparent = image.pixels().any(|p| p.0[3] < 255);
    capture::save_new(&shots::library_folder(&app)?, &image, transparent).map(|p| p.to_string_lossy().into_owned())
}

/// A miniatura atual da captura (com as anotações): `preview.png`, ou o original se ainda não a tiver.
#[tauri::command]
pub fn library_preview(path: String, app: AppHandle) -> Result<Response, String> {
    let path = library_path(&app, &path)?;
    if crate::videocap::is_package(&path) {
        return std::fs::read(path.join(crate::videocap::POSTER_FILE)).map(Response::new).map_err(|_| "o vídeo não tem miniatura".to_string());
    }
    let data = CaptureContainer::read_entry(package::PREVIEW_FILE, &path)
        .or_else(|| CaptureContainer::read_entry(package::ORIGINAL_FILE, &path))
        .ok_or("a captura não tem imagem")?;
    Ok(Response::new(data))
}

/// Manda a captura para a Reciclagem. Devolve `true` se era a que estava aberta no editor (que fica sem captura).
#[tauri::command]
pub fn library_trash(path: String, app: AppHandle, state: State<AppState>) -> Result<bool, String> {
    let path = library_path(&app, &path)?;
    let was_open = {
        let mut session = state.session.lock().unwrap();
        let open = session.as_ref().is_some_and(|s| s.path == path);
        if open {
            *session = None;
        }
        open
    };
    // o reconhecimento de texto em segundo plano não pode estar a gravar nesta captura, nem voltar a ela
    state.indexer.queue.lock().unwrap().retain(|p| *p != path);
    let _guard = state.indexer.writing.lock().unwrap();
    trash::delete(&path).map_err(|e| format!("não foi possível mover para a Reciclagem: {e}"))?;
    Ok(was_open)
}

#[tauri::command]
pub fn library_reveal(path: String, app: AppHandle) -> Result<(), String> {
    let path = library_path(&app, &path)?;
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg("-R").arg(&path).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(path.parent().unwrap_or(&path)).spawn()
    };
    result.map(|_| ()).map_err(|e| format!("não foi possível mostrar o ficheiro: {e}"))
}

/// Importa imagens (PNG, JPEG, BMP, GIF, WebP) como capturas novas. Devolve os caminhos das capturas criadas.
#[tauri::command]
pub fn import_images(paths: Vec<String>, app: AppHandle) -> Result<Vec<String>, String> {
    let folder = shots::library_folder(&app)?;
    let mut created = Vec::new();
    for path in paths {
        let image = image::open(&path).map_err(|e| format!("não foi possível ler {path}: {e}"))?.to_rgba8();
        created.push(capture::save_new(&folder, &image, false)?.to_string_lossy().into_owned());
    }
    Ok(created)
}

// ---- Biblioteca de carimbos (imagens importadas)

/// Lado maior de um carimbo importado, em píxeis.
const STAMP_MAX_SIDE: u32 = 1024;

fn stamps_folder(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(shots::library_folder(app)?.join(library::STAMPS_SUBFOLDER))
}

/// O ficheiro de um carimbo importado (só nomes simples: nunca sair da pasta dos carimbos).
fn stamp_path(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.contains("..") || name.contains(['/', '\\', ':']) {
        return Err(format!("nome de carimbo inválido: {name}"));
    }
    Ok(stamps_folder(app)?.join(format!("{name}.png")))
}

/// Os carimbos importados (nomes sem a extensão), por ordem alfabética.
#[tauri::command]
pub fn stamp_list(app: AppHandle) -> Result<Vec<String>, String> {
    let Ok(entries) = std::fs::read_dir(stamps_folder(&app)?) else { return Ok(Vec::new()) };
    let mut names: Vec<String> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("png")))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
        .collect();
    names.sort();
    Ok(names)
}

#[tauri::command]
pub fn stamp_image(name: String, app: AppHandle) -> Result<Response, String> {
    std::fs::read(stamp_path(&app, &name)?).map(Response::new).map_err(|e| format!("não foi possível ler o carimbo: {e}"))
}

/// Importa imagens para a biblioteca de carimbos: cada uma fica em PNG, com 1024 px no máximo no lado maior, com
/// o nome do ficheiro original (ou `-2`, `-3`… se já existir).
#[tauri::command(async)]
pub fn stamp_import(paths: Vec<String>, app: AppHandle) -> Result<(), String> {
    let folder = stamps_folder(&app)?;
    std::fs::create_dir_all(&folder).map_err(|e| format!("não foi possível criar {}: {e}", folder.display()))?;
    for path in paths {
        let failed = |e: String| format!("Não foi possível importar: {e}");
        let mut image = image::open(&path).map_err(|e| failed(e.to_string()))?.to_rgba8();
        let side = image.width().max(image.height());
        if side > STAMP_MAX_SIDE {
            let k = STAMP_MAX_SIDE as f64 / side as f64;
            image = image::imageops::resize(&image, ((image.width() as f64 * k).round() as u32).max(1), ((image.height() as f64 * k).round() as u32).max(1), image::imageops::FilterType::Lanczos3);
        }
        let base = Path::new(&path).file_stem().map(|s| s.to_string_lossy().replace(['/', '\\', ':'], "-")).unwrap_or_else(|| "carimbo".into());
        let mut target = folder.join(format!("{base}.png"));
        let mut n = 2;
        while target.exists() {
            target = folder.join(format!("{base}-{n}.png"));
            n += 1;
        }
        std::fs::write(&target, capture::encode_png(&image)?).map_err(|e| failed(e.to_string()))?;
    }
    Ok(())
}

/// Tira o carimbo da biblioteca (vai para a Reciclagem).
#[tauri::command]
pub fn stamp_remove(name: String, app: AppHandle) -> Result<(), String> {
    trash::delete(stamp_path(&app, &name)?).map_err(|e| format!("não foi possível remover o carimbo: {e}"))
}

#[derive(Serialize)]
pub struct PlacedStamp {
    asset: String,
    width: u32,
    height: u32,
}

/// Um carimbo importado entra na captura aberta como imagem: copia o PNG para `assets/` e devolve o nome e o tamanho.
#[tauri::command]
pub fn stamp_place(name: String, app: AppHandle, state: State<AppState>) -> Result<PlacedStamp, String> {
    let bytes = std::fs::read(stamp_path(&app, &name)?).map_err(|e| format!("não foi possível ler o carimbo: {e}"))?;
    let image = image::load_from_memory(&bytes).map_err(|e| e.to_string())?;
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    let asset = format!("{}.png", toth_core::Uuid::new_v4().hyphenated().to_string().to_uppercase());
    session.container.write(&format!("assets/{asset}"), bytes).map_err(|e| e.to_string())?;
    Ok(PlacedStamp { asset, width: image.width(), height: image.height() })
}

// ---- Faixa de capturas recentes

#[derive(Serialize)]
pub struct StripState {
    visible: bool,
    /// Nomes de ficheiro das capturas ocultas da faixa.
    hidden: Vec<String>,
}

#[tauri::command]
pub fn strip_state(state: State<AppState>) -> StripState {
    let s = state.settings.lock().unwrap();
    StripState { visible: s.library_strip_visible, hidden: s.strip_hidden.clone() }
}

#[tauri::command]
pub fn set_strip_visible(visible: bool, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.library_strip_visible = visible;
        s.clone()
    };
    store(&app, &snapshot)
}

/// Oculta (ou volta a mostrar) uma captura na faixa. Devolve a lista das ocultas.
#[tauri::command]
pub fn set_strip_hidden(name: String, hidden: bool, app: AppHandle, state: State<AppState>) -> Result<Vec<String>, String> {
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.strip_hidden.retain(|n| *n != name);
        if hidden {
            s.strip_hidden.push(name);
            s.strip_hidden.sort();
        }
        s.clone()
    };
    store(&app, &snapshot)?;
    Ok(snapshot.strip_hidden)
}

// ---- Preferências

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsView {
    shortcut: KeyCombo,
    shortcut_shown: String,
    default_shortcut_shown: String,
    shortcut_is_default: bool,
    window_shadow: bool,
    capture_pointer: bool,
    folder: String,
    folder_shown: String,
    folder_is_default: bool,
    /// A escolha de idioma (`system`, `pt`, `en`) e o idioma em vigor (`pt` ou `en`).
    language: String,
    language_effective: &'static str,
    update_auto_check: bool,
    version: String,
}

/// O idioma em vigor (`pt` ou `en`): cada janela pergunta-o ao abrir.
#[tauri::command]
pub fn get_language(app: AppHandle) -> &'static str {
    crate::lang::effective(&app)
}

/// Muda o idioma da app. O menu do ícone muda já; as janelas voltam a carregar-se para o mostrar.
#[tauri::command]
pub fn set_language(choice: String, app: AppHandle, state: State<AppState>) -> Result<&'static str, String> {
    if !matches!(choice.as_str(), "system" | "pt" | "en") {
        return Err(format!("idioma desconhecido: {choice}"));
    }
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.language = choice;
        s.clone()
    };
    store(&app, &snapshot)?;
    shots::refresh_tray(&app);
    Ok(crate::lang::effective(&app))
}

fn settings_view(app: &AppHandle) -> Result<SettingsView, String> {
    let s = app.state::<AppState>().settings.lock().unwrap().clone();
    let folder = shots::library_folder(app)?;
    Ok(SettingsView {
        shortcut_shown: s.capture_shortcut.shown(),
        default_shortcut_shown: KeyCombo::default().shown(),
        shortcut_is_default: s.capture_shortcut == KeyCombo::default(),
        shortcut: s.capture_shortcut,
        window_shadow: s.capture_window_shadow,
        capture_pointer: s.capture_pointer,
        folder_shown: short_path(app, &folder),
        folder: folder.to_string_lossy().into_owned(),
        folder_is_default: s.capture_folder.is_none(),
        language: s.language,
        language_effective: crate::lang::effective(app),
        update_auto_check: s.update_auto_check,
        version: app.package_info().version.to_string(),
    })
}

#[tauri::command]
pub fn get_settings(app: AppHandle) -> Result<SettingsView, String> {
    settings_view(&app)
}

#[tauri::command]
pub fn set_window_shadow(on: bool, app: AppHandle, state: State<AppState>) -> Result<SettingsView, String> {
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.capture_window_shadow = on;
        s.clone()
    };
    store(&app, &snapshot)?;
    settings_view(&app)
}

#[tauri::command]
pub fn set_capture_pointer(on: bool, app: AppHandle, state: State<AppState>) -> Result<SettingsView, String> {
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.capture_pointer = on;
        s.clone()
    };
    store(&app, &snapshot)?;
    settings_view(&app)
}

/// Valida a combinação, regista-a no sistema e só então a guarda. Em caso de erro, o atalho anterior continua.
#[tauri::command]
pub fn set_shortcut(combo: KeyCombo, app: AppHandle, state: State<AppState>) -> Result<SettingsView, String> {
    if let Some(message) = combo.problem_message() {
        return Err(message);
    }
    let previous = state.settings.lock().unwrap().capture_shortcut.clone();
    shots::replace_capture_shortcut(&app, &previous, &combo)?;
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.capture_shortcut = combo;
        s.clone()
    };
    store(&app, &snapshot)?;
    shots::refresh_tray(&app);
    settings_view(&app)
}

/// Desliga (ou volta a ligar) o atalho enquanto se grava uma combinação nova, para que carregar na atual não
/// dispare uma captura.
#[tauri::command]
pub fn suspend_shortcut(on: bool, app: AppHandle) {
    shots::suspend_capture_shortcut(&app, on);
}

/// Quantos itens do Toth há na pasta das capturas (para a pergunta antes de mudar de pasta).
#[tauri::command]
pub fn folder_item_count(app: AppHandle) -> Result<usize, String> {
    Ok(library::owned_items(&shots::library_folder(&app)?).len())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FolderChange {
    result: MoveResult,
    old_folder: String,
    settings: SettingsView,
}

/// Muda a pasta das capturas para `path` (`None` = a de omissão), movendo para lá tudo o que é do Toth.
/// A preferência só muda depois de mover.
#[tauri::command]
pub fn change_folder(path: Option<String>, app: AppHandle, state: State<AppState>) -> Result<FolderChange, String> {
    let old = shots::library_folder(&app)?;
    let default = default_folder(&app)?;
    let dest = path.map(PathBuf::from).unwrap_or_else(|| default.clone());
    std::fs::create_dir_all(&dest).map_err(|e| format!("não foi possível criar {}: {e}", dest.display()))?;
    let same = |a: &Path, b: &Path| a.canonicalize().ok() == b.canonicalize().ok() && a.canonicalize().is_ok();
    let result = if same(&old, &dest) { MoveResult::default() } else { library::move_contents(&old, &dest) };
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.capture_folder = if same(&dest, &default) || dest == default { None } else { Some(dest.to_string_lossy().into_owned()) };
        s.clone()
    };
    store(&app, &snapshot)?;
    // a captura aberta mudou de sítio: o editor volta a abri-la no caminho novo
    *state.session.lock().unwrap() = None;
    Ok(FolderChange { result, old_folder: old.to_string_lossy().into_owned(), settings: settings_view(&app)? })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_cleaned_for_both_systems() {
        assert_eq!(clean_name("  Relatório de vendas  ").unwrap(), "Relatório de vendas");
        assert_eq!(clean_name("versão 2.").unwrap(), "versão 2", "sem ponto no fim (o Windows não o aceita)");
        assert!(clean_name("   ").is_err());
        assert!(clean_name("a/b").is_err() && clean_name("a\\b").is_err() && clean_name("a:b").is_err() && clean_name("que?").is_err());
        assert!(clean_name(".escondido").is_err());
        assert!(clean_name(&"x".repeat(121)).is_err() && clean_name(&"x".repeat(120)).is_ok());
    }
}
