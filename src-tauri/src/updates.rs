// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Atualizações: pergunta ao GitHub (repositório do Toth Preview) se há uma versão nova, no máximo uma vez por
//! dia e sem enviar dados pessoais. Só atualiza se o utilizador confirmar, e só instala um ficheiro que bata com a
//! soma de verificação (SHA-256) publicada. Segue `Updater.swift` e `UpdateInfo.swift`.

use crate::{AppState, desk};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::cmp::Ordering;
use std::io::Read;
use std::path::PathBuf;
use std::time::Duration;
use tauri::{AppHandle, State};

/// O repositório onde as versões do Toth Preview são publicadas (não é o da app do Mac).
pub const REPOSITORY: &str = "LestatPirate/toth-preview";

/// Uma versão (`1.2.3`): comparam-se as partes uma a uma, com zeros implícitos no fim (1.0 == 1.0.0).
#[derive(Clone, Debug)]
pub struct AppVersion(Vec<u64>);

impl AppVersion {
    /// Aceita um `v` no início e ignora o que vier depois de `-` ou `+`. Todas as partes têm de ser números.
    pub fn parse(text: &str) -> Option<AppVersion> {
        let t = text.trim();
        let t = t.strip_prefix(['v', 'V']).unwrap_or(t);
        let t = t.split(['-', '+']).next().unwrap_or("");
        let parts: Option<Vec<u64>> = t.split('.').map(|p| p.parse::<u64>().ok()).collect();
        parts.filter(|p| !p.is_empty()).map(AppVersion)
    }
}

impl std::fmt::Display for AppVersion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.iter().map(u64::to_string).collect::<Vec<_>>().join("."))
    }
}

impl PartialEq for AppVersion {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for AppVersion {}
impl PartialOrd for AppVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for AppVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        let n = self.0.len().max(other.0.len());
        (0..n).map(|i| self.0.get(i).copied().unwrap_or(0).cmp(&other.0.get(i).copied().unwrap_or(0))).find(|o| *o != Ordering::Equal).unwrap_or(Ordering::Equal)
    }
}

/// Uma versão publicada.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub tag: String,
    pub version: String,
    pub name: String,
    pub notes: String,
    pub page_url: String,
    pub asset_name: Option<String>,
    pub asset_url: Option<String>,
    pub sha256: Option<String>,
    pub prerelease: bool,
}

/// O instalador deste sistema entre os ficheiros da versão.
fn is_installer(name: &str) -> bool {
    let n = name.to_lowercase();
    if cfg!(target_os = "macos") { n.starts_with("toth") && (n.ends_with(".dmg") || n.ends_with(".zip")) } else { n.starts_with("toth") && n.ends_with("-setup.exe") }
}

/// A primeira sequência de 64 dígitos hexadecimais isolada nos 120 caracteres a seguir a «SHA-256» nas notas.
fn sha_in_notes(notes: &str) -> Option<String> {
    let lower = notes.to_lowercase();
    let mut from = 0;
    while let Some(i) = lower[from..].find("sha").map(|i| i + from) {
        let rest = &lower[i + 3..];
        let rest = rest.strip_prefix('-').unwrap_or(rest);
        if let Some(after) = rest.strip_prefix("256") {
            let window: String = after.chars().take(120).collect();
            let chars: Vec<char> = window.chars().collect();
            let mut k = 0;
            while k < chars.len() {
                if chars[k].is_ascii_hexdigit() {
                    let start = k;
                    while k < chars.len() && chars[k].is_ascii_hexdigit() {
                        k += 1;
                    }
                    let alone = (start == 0 || !chars[start - 1].is_ascii_alphanumeric()) && (k == chars.len() || !chars[k].is_ascii_alphanumeric());
                    if k - start == 64 && alone {
                        return Some(chars[start..k].iter().collect());
                    }
                } else {
                    k += 1;
                }
            }
        }
        from = i + 3;
    }
    None
}

/// Lê a resposta do GitHub (`releases/latest`). `None` se for um rascunho ou não tiver uma versão legível.
pub fn parse_release(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v["draft"].as_bool() == Some(true) {
        return None;
    }
    let tag = v["tag_name"].as_str()?.to_string();
    let version = AppVersion::parse(&tag)?;
    let notes = v["body"].as_str().unwrap_or("").to_string();
    let asset = v["assets"].as_array().and_then(|a| a.iter().find(|x| x["name"].as_str().is_some_and(is_installer)));
    let digest = asset.and_then(|a| a["digest"].as_str()).and_then(|d| d.strip_prefix("sha256:")).map(str::to_lowercase);
    Some(Release {
        version: version.to_string(),
        name: v["name"].as_str().filter(|n| !n.is_empty()).unwrap_or(&tag).to_string(),
        page_url: v["html_url"].as_str().unwrap_or("").to_string(),
        asset_name: asset.and_then(|a| a["name"].as_str()).map(str::to_string),
        asset_url: asset.and_then(|a| a["browser_download_url"].as_str()).map(str::to_string),
        sha256: digest.or_else(|| sha_in_notes(&notes)),
        prerelease: v["prerelease"].as_bool().unwrap_or(false),
        notes,
        tag,
    })
}

/// Só conta como nova uma versão final com número maior do que o instalado.
pub fn is_newer(release: &Release, current: &str) -> bool {
    match (AppVersion::parse(&release.version), AppVersion::parse(current)) {
        (Some(new), Some(cur)) => !release.prerelease && new > cur,
        _ => false,
    }
}

/// A verificação automática é devida se nunca se fez, se passou um dia, ou se o relógio andou para trás.
pub fn is_due(last: Option<i64>, now: i64) -> bool {
    match last {
        None => true,
        Some(last) => now - last >= 24 * 3600 || last > now + 60,
    }
}

fn agent(current: &str) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout(Duration::from_secs(15)).user_agent(&format!("Toth-Preview/{current}")).build()
}

/// Pergunta ao GitHub pela última versão publicada.
fn fetch(current: &str) -> Result<Release, String> {
    let url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    let unreachable = |why: String| format!("Não foi possível contactar o servidor de atualizações ({why}).");
    let none = || "Não encontrei uma versão utilizável no servidor de atualizações.".to_string();
    match agent(current).get(&url).set("Accept", "application/vnd.github+json").call() {
        Ok(response) => parse_release(&response.into_string().map_err(|e| unreachable(e.to_string()))?).ok_or_else(none),
        Err(ureq::Error::Status(404, _)) => Err(none()),
        Err(ureq::Error::Status(403 | 429, _)) => Err(unreachable("limite de pedidos; tente mais tarde".into())),
        Err(ureq::Error::Status(code, _)) => Err(unreachable(format!("HTTP {code}"))),
        Err(e) => Err(unreachable(e.to_string())),
    }
}

fn sha256_hex(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Confere o ficheiro descarregado com a soma publicada.
pub fn verify(data: &[u8], expected: Option<&str>) -> Result<(), String> {
    let expected = expected.ok_or("A versão não traz a soma de verificação (SHA-256), por isso não a instalo automaticamente.")?;
    if sha256_hex(data) != expected.to_lowercase() {
        return Err("O ficheiro descarregado não corresponde à soma de verificação (SHA-256): foi descartado.".into());
    }
    Ok(())
}

/// Descarrega o instalador para uma pasta temporária e confere-o. Devolve o caminho.
fn download(release: &Release, current: &str) -> Result<PathBuf, String> {
    let (Some(url), Some(name)) = (&release.asset_url, &release.asset_name) else {
        return Err("Não encontrei uma versão utilizável no servidor de atualizações.".into());
    };
    let failed = |e: String| format!("A instalação falhou: {e}");
    let response = ureq::AgentBuilder::new().timeout(Duration::from_secs(600)).user_agent(&format!("Toth-Preview/{current}")).build().get(url).call().map_err(|e| failed(e.to_string()))?;
    let mut data = Vec::new();
    response.into_reader().take(512 * 1024 * 1024).read_to_end(&mut data).map_err(|e| failed(e.to_string()))?;
    verify(&data, release.sha256.as_deref())?;
    let dir = std::env::temp_dir().join(format!("toth-atualizacao-{}", release.tag.replace(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-', "_")));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).map_err(|e| failed(e.to_string()))?;
    // (só o nome do ficheiro: nunca um caminho vindo de fora)
    let file = dir.join(PathBuf::from(name).file_name().ok_or_else(|| failed("nome de ficheiro inválido".into()))?);
    std::fs::write(&file, data).map_err(|e| failed(e.to_string()))?;
    Ok(file)
}

fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateCheck {
    /// `available`, `upToDate` ou `none` (verificação automática que não era devida ou não deu nada de novo).
    state: &'static str,
    current: String,
    release: Option<Release>,
}

/// Procura uma versão nova. Automática (`manual = false`): só se estiver ligada e for devida, calada em caso de
/// erro, e sem voltar a propor uma versão que o utilizador mandou ignorar.
#[tauri::command(async)]
pub fn check_updates(manual: bool, app: AppHandle, state: State<AppState>) -> Result<UpdateCheck, String> {
    let current = app.package_info().version.to_string();
    let nothing = |current: String| UpdateCheck { state: "none", current, release: None };
    if state.startup.testing() {
        return Ok(nothing(current));
    }
    let settings = state.settings.lock().unwrap().clone();
    if !manual && !(settings.update_auto_check && is_due(settings.update_last_check, now())) {
        return Ok(nothing(current));
    }
    let release = match fetch(&current) {
        Ok(r) => r,
        Err(e) if manual => return Err(e),
        Err(_) => return Ok(nothing(current)),
    };
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.update_last_check = Some(now());
        s.clone()
    };
    let _ = snapshot.save(&desk::settings_path(&app)?);
    if !is_newer(&release, &current) {
        return Ok(UpdateCheck { state: if manual { "upToDate" } else { "none" }, current, release: None });
    }
    if !manual && settings.update_skipped_tag.as_deref() == Some(&release.tag) {
        return Ok(nothing(current));
    }
    *state.update.lock().unwrap() = Some(release.clone());
    Ok(UpdateCheck { state: "available", current, release: Some(release) })
}

#[tauri::command]
pub fn skip_update(tag: String, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.update_skipped_tag = Some(tag);
        s.clone()
    };
    snapshot.save(&desk::settings_path(&app)?)
}

#[tauri::command]
pub fn set_update_auto(on: bool, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let snapshot = {
        let mut s = state.settings.lock().unwrap();
        s.update_auto_check = on;
        s.clone()
    };
    snapshot.save(&desk::settings_path(&app)?)
}

/// «Atualizar agora»: descarrega o instalador, confere-o, arranca-o e fecha o Toth (o instalador substitui a app;
/// as capturas não são tocadas).
#[tauri::command(async)]
pub fn install_update(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let release = state.update.lock().unwrap().clone().ok_or("Não encontrei uma versão utilizável no servidor de atualizações.")?;
    let current = app.package_info().version.to_string();
    if !is_newer(&release, &current) {
        return Err("A versão descarregada não é mais recente do que a instalada.".into());
    }
    let installer = download(&release, &current)?;
    // no macOS o instalador é uma imagem de disco: abre-se no Finder, para arrastar a app para Aplicações
    let started = if cfg!(target_os = "macos") { std::process::Command::new("open").arg(&installer).spawn() } else { std::process::Command::new(&installer).spawn() };
    started.map_err(|e| format!("A instalação falhou: {e}"))?;
    app.exit(0);
    Ok(())
}

/// Abre uma página no navegador do sistema.
pub fn open_url(url: &str) -> Result<(), String> {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        return Err("endereço inválido".into());
    }
    let result = if cfg!(target_os = "windows") {
        std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open").arg(url).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    result.map(|_| ()).map_err(|e| format!("não foi possível abrir o navegador: {e}"))
}

/// «Abrir a página das versões»: para descarregar à mão quando a instalação automática não deu.
#[tauri::command]
pub fn open_release_page(state: State<AppState>) -> Result<(), String> {
    let page = state.update.lock().unwrap().as_ref().map(|r| r.page_url.clone()).filter(|u| !u.is_empty());
    open_url(&page.unwrap_or_else(|| format!("https://github.com/{REPOSITORY}/releases")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> AppVersion {
        AppVersion::parse(s).unwrap()
    }

    #[test]
    fn version_ordering() {
        assert!(v("0.2.0") > v("0.1.5.5"));
        assert_eq!(v("1.0"), v("1.0.0"));
        assert!(v("v1.10") > v("1.9.9"));
        assert_eq!(v(" V2.3.1-beta+7 ").to_string(), "2.3.1");
        assert!(AppVersion::parse("1.x").is_none() && AppVersion::parse("").is_none() && AppVersion::parse("1..2").is_none());
    }

    #[test]
    fn release_parsing_picks_this_systems_installer_and_its_checksum() {
        let hash = "a".repeat(64);
        let json = format!(
            r#"{{"tag_name":"v0.2.0","name":"","html_url":"https://github.com/LestatPirate/toth-preview/releases/tag/v0.2.0","body":"Novidades.","prerelease":false,
               "assets":[{{"name":"notas.txt","browser_download_url":"https://x/notas.txt"}},
                         {{"name":"Toth.Preview_0.2.0_x64-setup.exe","browser_download_url":"https://x/setup.exe","digest":"sha256:{}"}},
                         {{"name":"Toth-Preview-0.2.0.zip","browser_download_url":"https://x/app.zip","digest":"sha256:{}"}}]}}"#,
            hash.to_uppercase(),
            hash
        );
        let r = parse_release(&json).unwrap();
        assert_eq!((r.tag.as_str(), r.version.as_str(), r.name.as_str()), ("v0.2.0", "0.2.0", "v0.2.0"));
        assert_eq!(r.sha256.as_deref(), Some(hash.as_str()));
        if cfg!(windows) {
            assert_eq!(r.asset_url.as_deref(), Some("https://x/setup.exe"));
        }
        assert!(is_newer(&r, "0.1.0") && !is_newer(&r, "0.2.0") && !is_newer(&r, "0.2"));
        // rascunhos e etiquetas ilegíveis não servem; uma pré-versão nunca é «nova»
        assert!(parse_release(r#"{"tag_name":"v9","draft":true}"#).is_none());
        assert!(parse_release(r#"{"tag_name":"nightly"}"#).is_none());
        let pre = parse_release(r#"{"tag_name":"v9.0","prerelease":true}"#).unwrap();
        assert!(!is_newer(&pre, "0.1.0") && pre.asset_url.is_none());
    }

    #[test]
    fn checksum_can_come_from_the_notes_and_must_match() {
        let hash = sha256_hex(b"instalador");
        let notes = format!("Versão nova.\n\nSHA-256 do instalador: `{hash}`\n");
        assert_eq!(sha_in_notes(&notes).as_deref(), Some(hash.as_str()));
        assert_eq!(sha_in_notes("sha256: abc123"), None);
        assert_eq!(sha_in_notes(&format!("sha256 {hash}ff")), None, "uma sequência mais comprida não é a soma");
        assert!(verify(b"instalador", Some(&hash)).is_ok());
        assert!(verify(b"instalador", Some(&hash.to_uppercase())).is_ok());
        assert!(verify(b"outro", Some(&hash)).unwrap_err().contains("não corresponde"));
        assert!(verify(b"instalador", None).unwrap_err().contains("soma de verificação"));
    }

    #[test]
    fn automatic_check_is_due_once_a_day() {
        let now = 1_800_000_000;
        assert!(is_due(None, now));
        assert!(!is_due(Some(now - 3600), now));
        assert!(is_due(Some(now - 24 * 3600), now));
        assert!(is_due(Some(now + 3600), now), "o relógio andou para trás");
        assert!(!is_due(Some(now + 30), now));
    }
}
