// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Desinstalar a partir da própria app: remove as preferências, os dados e as caches, e arranca o desinstalador da
//! app; as capturas só saem (para a Reciclagem) se o utilizador o pedir. Segue `Uninstaller.swift`.
//!
//! Enquanto a app corre, as pastas de dados estão em uso: um pequeno guião espera que ela feche, apaga-as e chama
//! o desinstalador que o instalador deixou ao lado do executável.

use crate::{AppState, library, shots};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};

/// Ficheiros temporários que o Toth pode ter deixado.
const TEMP_PREFIXES: [&str; 4] = ["toth-exportado", "toth-atualizacao-", "toth-editado-", "toth-gravacao-"];

/// O que a desinstalação vai remover.
#[derive(Debug, Default)]
pub struct Plan {
    /// Capturas, vídeos e carimbos (só se o utilizador pedir).
    pub captures: Vec<PathBuf>,
    /// Pastas de preferências, dados e caches da app, e temporários.
    pub residues: Vec<PathBuf>,
    /// O desinstalador que o instalador deixou ao lado do executável.
    pub uninstaller: Option<PathBuf>,
}

/// A pasta é mesmo da app? Só se apagam pastas cujo nome é o identificador da app.
pub fn is_app_folder(path: &Path, identifier: &str) -> bool {
    !identifier.is_empty() && path.file_name().is_some_and(|n| n.to_string_lossy() == identifier) && path.parent().is_some_and(|p| p.parent().is_some())
}

fn temp_leftovers(temp: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(temp) else { return Vec::new() };
    entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| TEMP_PREFIXES.iter().any(|prefix| n.to_string_lossy().to_lowercase().starts_with(prefix))))
        .collect()
}

pub fn plan(app: &AppHandle) -> Result<Plan, String> {
    let identifier = app.config().identifier.clone();
    let paths = app.path();
    let mut residues: Vec<PathBuf> = [paths.app_config_dir(), paths.app_data_dir(), paths.app_local_data_dir(), paths.app_cache_dir()]
        .into_iter()
        .filter_map(Result::ok)
        .filter(|p| is_app_folder(p, &identifier) && p.exists())
        .collect();
    residues.sort();
    residues.dedup();
    residues.extend(temp_leftovers(&std::env::temp_dir()));
    let uninstaller = std::env::current_exe().ok().and_then(|exe| exe.parent().map(|dir| dir.join("uninstall.exe"))).filter(|p| p.exists());
    Ok(Plan { captures: library::owned_items(&shots::library_folder(app)?), residues, uninstaller })
}

/// O guião que corre depois de a app fechar (Windows): espera pelo fim do processo, apaga o que ficou e chama o
/// desinstalador em silêncio. Apaga-se a si próprio no fim.
pub fn windows_script(pid: u32, residues: &[PathBuf], uninstaller: Option<&Path>) -> String {
    let mut s = String::from("@echo off\r\n");
    s.push_str(":espera\r\n");
    s.push_str(&format!("tasklist /FI \"PID eq {pid}\" 2>nul | find \" {pid} \" >nul && (ping -n 2 127.0.0.1 >nul & goto espera)\r\n"));
    for path in residues {
        let p = path.display();
        s.push_str(&format!("if exist \"{p}\\\" (rmdir /s /q \"{p}\") else (del /f /q \"{p}\" 2>nul)\r\n"));
    }
    if let Some(u) = uninstaller {
        s.push_str(&format!("start \"\" /wait \"{}\" /S\r\n", u.display()));
    }
    s.push_str("del \"%~f0\"\r\n");
    s
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallInfo {
    /// Quantos itens do Toth há na pasta das capturas.
    count: usize,
    folder_shown: String,
}

#[tauri::command]
pub fn uninstall_info(app: AppHandle) -> Result<UninstallInfo, String> {
    let folder = shots::library_folder(&app)?;
    Ok(UninstallInfo { count: library::owned_items(&folder).len(), folder_shown: crate::desk::short_path(&app, &folder) })
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UninstallResult {
    captures_trashed: bool,
    /// Capturas que ficaram na pasta.
    captures_kept: usize,
    folder_shown: String,
    /// Há um desinstalador para tirar a app; sem ele (versão não instalada), a app fica para apagar à mão.
    app_removed: bool,
    /// O que vai ser apagado depois de a app fechar (para o autoteste conferir).
    residues: Vec<String>,
}

/// Desinstala: as capturas para a Reciclagem (se pedido) e fica preparado o que se apaga ao fechar. Nos testes
/// nada é apagado: só se devolve o que seria feito.
#[tauri::command]
pub fn uninstall(with_captures: bool, app: AppHandle, state: State<AppState>) -> Result<UninstallResult, String> {
    let plan = plan(&app)?;
    let folder = shots::library_folder(&app)?;
    let testing = state.startup.testing();
    let mut trashed = false;
    if with_captures && !plan.captures.is_empty() {
        if !testing {
            *state.session.lock().unwrap() = None;
            trash::delete_all(&plan.captures).map_err(|e| format!("não foi possível mover as capturas para a Reciclagem: {e}"))?;
            // a pasta só sai se ficou vazia
            let _ = std::fs::remove_dir(&folder);
        }
        trashed = true;
    }
    *state.uninstall.lock().unwrap() = Some((plan.residues.clone(), plan.uninstaller.clone()));
    Ok(UninstallResult {
        captures_trashed: trashed,
        captures_kept: if trashed { 0 } else { plan.captures.len() },
        folder_shown: crate::desk::short_path(&app, &folder),
        app_removed: plan.uninstaller.is_some(),
        residues: plan.residues.iter().map(|p| p.to_string_lossy().into_owned()).collect(),
    })
}

/// O último passo: arranca o guião de limpeza e fecha a app de imediato (sem voltar a gravar preferências).
#[tauri::command]
pub fn uninstall_quit(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let Some((residues, uninstaller)) = state.uninstall.lock().unwrap().take() else { return Err("a desinstalação não foi preparada".into()) };
    if state.startup.testing() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const DETACHED_PROCESS: u32 = 0x0000_0008;
        let script = std::env::temp_dir().join(format!("toth-desinstalar-{}.cmd", std::process::id()));
        std::fs::write(&script, windows_script(std::process::id(), &residues, uninstaller.as_deref())).map_err(|e| e.to_string())?;
        std::process::Command::new("cmd").arg("/c").arg(&script).creation_flags(CREATE_NO_WINDOW | DETACHED_PROCESS).spawn().map_err(|e| format!("não foi possível concluir a desinstalação: {e}"))?;
    }
    #[cfg(not(windows))]
    {
        // fora do Windows não há desinstalador: apagam-se já os dados da app; a própria app fica para o
        // utilizador arrastar para o Lixo
        let _ = &uninstaller;
        for path in &residues {
            let _ = if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) };
        }
    }
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_folders_named_after_the_app_are_removed() {
        // caminhos do sistema onde o teste corre: no Mac, `\\` não separa pastas
        #[cfg(windows)]
        let (root, data) = (Path::new("C:\\"), Path::new("C:\\Users\\a\\AppData\\Roaming"));
        #[cfg(not(windows))]
        let (root, data) = (Path::new("/"), Path::new("/Users/a/Library/Application Support"));
        let id = "io.github.lestatpirate.toth.preview";
        assert!(is_app_folder(&data.join(id), id));
        assert!(!is_app_folder(data, id));
        assert!(!is_app_folder(&data.join("io.github.lestatpirate.toth"), id), "a app do Mac/outra app não é tocada");
        assert!(!is_app_folder(&root.join(id), id), "nunca uma pasta na raiz do disco");
        assert!(!is_app_folder(&data.join("x"), ""));
    }

    #[test]
    fn script_waits_for_the_app_then_cleans_and_runs_the_uninstaller() {
        let residues = [PathBuf::from("C:\\Users\\a\\AppData\\Roaming\\io.github.lestatpirate.toth.preview"), PathBuf::from("C:\\Temp\\toth-atualizacao-v1")];
        let s = windows_script(4321, &residues, Some(Path::new("C:\\Programas\\Toth Preview\\uninstall.exe")));
        let lines: Vec<&str> = s.lines().collect();
        assert!(lines[2].contains("PID eq 4321") && lines[2].contains("goto espera"));
        assert!(lines[3].contains("rmdir /s /q \"C:\\Users\\a\\AppData\\Roaming\\io.github.lestatpirate.toth.preview\""));
        assert!(lines[5].contains("\"C:\\Programas\\Toth Preview\\uninstall.exe\" /S"));
        assert_eq!(*lines.last().unwrap(), "del \"%~f0\"");
        assert!(!windows_script(1, &[], None).contains("uninstall.exe"));
    }

    #[test]
    fn temp_leftovers_are_only_the_toth_ones() {
        let dir = std::env::temp_dir().join(format!("toth-uninstall-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("toth-atualizacao-v0.2.0")).unwrap();
        std::fs::write(dir.join("Toth-exportado-1.png"), "x").unwrap();
        std::fs::write(dir.join("outra-coisa.txt"), "x").unwrap();
        let mut found: Vec<String> = temp_leftovers(&dir).iter().map(|p| p.file_name().unwrap().to_string_lossy().into_owned()).collect();
        found.sort();
        assert_eq!(found, ["Toth-exportado-1.png", "toth-atualizacao-v0.2.0"]);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
