// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Relatórios de falha. Se o Toth falhar, fica um relatório numa pasta da app; ao abrir de novo, avisa e mostra-o.
//! Nada é enviado automaticamente: pode ver-se, copiar-se, ou abrir um pedido no GitHub já preenchido com um resumo
//! (sem caminhos de ficheiros). No Mac os relatórios são os do sistema; aqui é a própria app que os escreve.

use crate::{AppState, desk, updates};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Manager, State};

const PREFIX: &str = "falha-";

/// A pasta dos relatórios (nos testes, dentro da pasta de teste).
pub fn folder(app: &AppHandle) -> Result<PathBuf, String> {
    let state = app.state::<AppState>();
    if state.startup.testing() {
        return Ok(state.startup.library.clone().map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("falhas-teste"));
    }
    app.path().app_data_dir().map(|d| d.join("falhas")).map_err(|e| e.to_string())
}

/// O texto de um relatório: cabeçalho, a falha, e a pilha de chamadas.
pub fn report_text(version: &str, message: &str, location: &str, backtrace: &str) -> String {
    format!(
        "Toth Preview {version}\nSistema: {} {}\nData: {}\nFalha: {message}\nOnde: {location}\n\nPilha de chamadas:\n{backtrace}\n",
        std::env::consts::OS,
        std::env::consts::ARCH,
        chrono::Local::now().format("%Y-%m-%d %H:%M:%S")
    )
}

pub fn write_report(dir: &Path, text: &str) -> std::io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{PREFIX}{}.txt", chrono::Local::now().format("%Y-%m-%d_%H.%M.%S%.3f")));
    std::fs::write(&path, text)?;
    Ok(path)
}

/// A partir daqui, uma falha (pânico) em qualquer linha de execução deixa um relatório na pasta.
pub fn install_hook(dir: PathBuf, version: String) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let message = info.payload().downcast_ref::<&str>().map(|s| s.to_string()).or_else(|| info.payload().downcast_ref::<String>().cloned()).unwrap_or_else(|| "falha desconhecida".into());
        let location = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let _ = write_report(&dir, &report_text(&version, &message, &location, &backtrace));
        previous(info);
    }));
}

/// Um relatório lido da pasta.
#[derive(Clone, Debug)]
pub struct Report {
    pub path: PathBuf,
    pub modified_s: f64,
    pub text: String,
}

impl Report {
    fn field(&self, name: &str) -> String {
        self.text.lines().find_map(|l| l.strip_prefix(name)).unwrap_or("").trim().to_string()
    }

    pub fn version(&self) -> String {
        self.text.lines().next().and_then(|l| l.strip_prefix("Toth Preview ")).unwrap_or("?").trim().to_string()
    }

    /// As funções da pilha (até 12), sem endereços nem caminhos de ficheiros.
    pub fn frames(&self) -> Vec<String> {
        self.text
            .lines()
            .skip_while(|l| !l.starts_with("Pilha de chamadas"))
            .skip(1)
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with("at "))
            .map(|l| l.split_once(": ").map(|(_, f)| f).unwrap_or(l).to_string())
            .filter(|f| !f.starts_with("std::") && !f.starts_with("core::") && !f.contains("backtrace"))
            .take(12)
            .collect()
    }

    /// O endereço de um pedido novo no GitHub, já preenchido com um resumo: versão, sistema, a falha e as funções da
    /// pilha. Sem caminhos de ficheiros (o relatório completo, que os tem, vai só para a área de transferência).
    pub fn issue_url(&self) -> String {
        let failure = self.field("Falha:");
        // só o nome do ficheiro de código, nunca a pasta
        let location = self.field("Onde:");
        let location = location.rsplit(['/', '\\']).next().unwrap_or("").to_string();
        let mut title: String = format!("Falha / Crash: {failure}").chars().take(160).collect();
        if title.trim_end().ends_with(':') {
            title.push_str(" (sem mensagem)");
        }
        let frames = self.frames().iter().enumerate().map(|(i, f)| format!("{}. `{f}`", i + 1)).collect::<Vec<_>>().join("\n");
        let body = format!(
            "**Versão / Version:** Toth Preview {}\n**Sistema / OS:** {}\n**Falha / Failure:** {failure}\n**Onde / Where:** {location}\n\n**Pilha / Stack:**\n{frames}\n\n<!-- O relatório completo está na área de transferência (contém caminhos de ficheiros): cole-o aqui se quiser. / The full report is on the clipboard (it contains file paths): paste it here if you wish. -->\n",
            self.version(),
            self.field("Sistema:")
        );
        format!("https://github.com/{}/issues/new?labels=bug&title={}&body={}", updates::REPOSITORY, encode(&title), encode(&body))
    }
}

fn encode(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Os relatórios da pasta, do mais recente para o mais antigo.
pub fn reports(dir: &Path) -> Vec<Report> {
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<Report> = entries
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().is_some_and(|n| n.to_string_lossy().starts_with(PREFIX)) && p.extension().is_some_and(|e| e == "txt"))
        .filter_map(|path| {
            let modified_s = std::fs::metadata(&path).and_then(|m| m.modified()).ok()?.duration_since(UNIX_EPOCH).ok()?.as_secs_f64();
            let text = std::fs::read_to_string(&path).ok()?;
            Some(Report { path, modified_s, text })
        })
        .collect();
    out.sort_by(|a, b| b.modified_s.total_cmp(&a.modified_s));
    out
}

/// O relatório mais recente ainda não visto. Na primeira vez (sem data guardada) os antigos não contam.
pub fn unseen(all: &[Report], seen_until: Option<f64>) -> Option<&Report> {
    all.first().filter(|r| seen_until.is_some_and(|seen| r.modified_s > seen))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CrashView {
    date_ms: i64,
    version: String,
    failure: String,
}

fn latest(app: &AppHandle) -> Result<Option<Report>, String> {
    Ok(reports(&folder(app)?).into_iter().next())
}

/// O último relatório. Com `unseen_only` (ao abrir a app): só se for novo, e fica marcado como visto.
#[tauri::command]
pub fn crash_latest(unseen_only: bool, app: AppHandle, state: State<AppState>) -> Result<Option<CrashView>, String> {
    let all = reports(&folder(&app)?);
    let found = if unseen_only {
        let seen = state.settings.lock().unwrap().crash_seen_until;
        let found = unseen(&all, seen).cloned();
        if seen.is_none() || found.is_some() {
            let snapshot = {
                let mut s = state.settings.lock().unwrap();
                s.crash_seen_until = Some(chrono::Utc::now().timestamp_millis() as f64 / 1000.0);
                s.clone()
            };
            snapshot.save(&desk::settings_path(&app)?)?;
        }
        found
    } else {
        all.into_iter().next()
    };
    Ok(found.map(|r| CrashView { date_ms: (r.modified_s * 1000.0) as i64, version: r.version(), failure: r.field("Falha:") }))
}

fn copy(app: &AppHandle, text: &str) -> Result<(), String> {
    if app.state::<AppState>().startup.testing() {
        return Ok(());
    }
    arboard::Clipboard::new().and_then(|mut c| c.set_text(text.to_string())).map_err(|e| format!("não foi possível copiar: {e}"))
}

/// «Copiar relatório»: o relatório completo vai para a área de transferência.
#[tauri::command]
pub fn crash_copy(app: AppHandle) -> Result<(), String> {
    let report = latest(&app)?.ok_or("não há relatórios de falha")?;
    copy(&app, &report.text)
}

/// «Ver relatório»: abre o ficheiro no editor de texto do sistema.
#[tauri::command]
pub fn crash_open(app: AppHandle) -> Result<(), String> {
    let report = latest(&app)?.ok_or("não há relatórios de falha")?;
    let program = if cfg!(target_os = "windows") { "notepad" } else { "open" };
    std::process::Command::new(program).arg(&report.path).spawn().map(|_| ()).map_err(|e| format!("não foi possível abrir o relatório: {e}"))
}

/// «Abrir pedido no GitHub»: copia o relatório completo e abre o pedido já preenchido com o resumo.
/// Devolve o endereço (os testes conferem-no sem abrir o navegador).
#[tauri::command]
pub fn crash_issue(app: AppHandle, state: State<AppState>) -> Result<String, String> {
    let report = latest(&app)?.ok_or("não há relatórios de falha")?;
    let url = report.issue_url();
    if !state.startup.testing() {
        copy(&app, &report.text)?;
        updates::open_url(&url)?;
    }
    Ok(url)
}

/// Autoteste: escreve um relatório como o de uma falha verdadeira.
#[tauri::command]
pub fn crash_write_test(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    if !state.startup.testing() {
        return Err("só nos autotestes".into());
    }
    let text = report_text(&app.package_info().version.to_string(), "falha de teste", "C:\\Users\\alguem\\projeto\\src\\teste.rs:42", "   0: std::backtrace::Backtrace::force_capture\n   1: toth_preview_lib::teste::falhar\n             at C:\\Users\\alguem\\projeto\\src\\teste.rs:42\n   2: toth_preview_lib::run\n");
    write_report(&folder(&app)?, &text).map(|_| ()).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_are_listed_newest_first_and_only_new_ones_alert() {
        let dir = std::env::temp_dir().join(format!("toth-crash-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(reports(&dir).is_empty());
        let stack = "   0: std::backtrace::Backtrace::force_capture\n   1: app::editor::abrir\n             at C:\\Users\\alguem\\src\\editor.rs:10\n   2: app::run\n";
        let first = write_report(&dir, &report_text("0.1.0", "primeira", "src\\a.rs:1", stack)).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(30));
        write_report(&dir, &report_text("0.1.0", "índice 7 fora dos limites", "C:\\Users\\alguem\\src\\editor.rs:10", stack)).unwrap();
        std::fs::write(dir.join("notas.txt"), "não é um relatório").unwrap();

        let all = reports(&dir);
        assert_eq!(all.len(), 2);
        assert_eq!(all[1].path, first);
        assert_eq!((all[0].version().as_str(), all[0].field("Falha:").as_str()), ("0.1.0", "índice 7 fora dos limites"));
        assert_eq!(all[0].frames(), ["app::editor::abrir", "app::run"]);

        // na primeira vez os relatórios antigos não avisam; depois, só os mais novos do que a última vez
        assert!(unseen(&all, None).is_none());
        assert!(unseen(&all, Some(all[0].modified_s + 1.0)).is_none());
        assert_eq!(unseen(&all, Some(all[1].modified_s)).unwrap().path, all[0].path);

        // o pedido leva o resumo mas nenhum caminho de pastas
        let url = all[0].issue_url();
        assert!(url.starts_with("https://github.com/LestatPirate/toth-preview/issues/new?labels=bug&title=Falha%20%2F%20Crash%3A%20"));
        assert!(url.contains("editor.rs%3A10") && url.contains("app%3A%3Aeditor%3A%3Aabrir"));
        assert!(!url.contains("alguem") && !url.contains("Users"));
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
