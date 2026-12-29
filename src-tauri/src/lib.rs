// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

mod appicon;
mod areas;
mod capture;
mod crash;
mod desk;
mod fx;
mod lang;
mod library;
mod mediaserver;
// A gravação e a edição de vídeo: cada sistema tem a sua camada (som, leitura, escrita e ecrã), com a mesma
// interface; o gravador, a exportação e o editor são os mesmos.
#[cfg(windows)]
mod audiorec;
#[cfg(windows)]
mod mediaread;
#[cfg(windows)]
mod mp4;
#[cfg(windows)]
mod screenrec;
#[cfg(target_os = "macos")]
#[path = "mac/audiorec.rs"]
mod audiorec;
#[cfg(target_os = "macos")]
#[path = "mac/ffi.rs"]
mod ffi;
#[cfg(target_os = "macos")]
#[path = "mac/mediaread.rs"]
mod mediaread;
#[cfg(target_os = "macos")]
#[path = "mac/mp4.rs"]
mod mp4;
#[cfg(target_os = "macos")]
#[path = "mac/screenrec.rs"]
mod screenrec;
#[cfg(video)]
mod recorder;
#[cfg(video)]
mod videoexport;
mod ocr;
mod permission;
mod scrollcap;
mod textcap;
mod uninstall;
mod videocap;
mod videoedit;
mod updates;
mod settings;
mod shots;
mod window_shot;

use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::{AppHandle, Emitter, Manager, State};
use toth_core::{Annotation, CaptureContainer, CaptureDocument, EditOp, EditSession, Point, Rect, package};

/// Dados da app mostrados no ecrã inicial (e, mais tarde, em «Acerca»).
#[derive(Serialize)]
struct AppInfo {
    name: String,
    version: String,
    os: &'static str,
    arch: &'static str,
    /// Versão do formato `.capture` que este núcleo lê e escreve.
    capture_format: i64,
}

/// O que a linha de comando pediu ao arrancar.
#[derive(Serialize, Default, Clone)]
struct StartupArgs {
    /// Captura a abrir (`--open <ficheiro>` ou só o caminho, como no «Abrir com»).
    open: Option<String>,
    /// Teste: `--render <captura> <saida.png>` desenha a captura, grava o PNG e sai.
    render_out: Option<String>,
    /// Teste: `--edit-selftest <captura> <saida.png>` simula gestos de edição na captura (usar uma cópia),
    /// grava o resultado em PNG e sai com 0 se tudo bateu certo.
    selftest: bool,
    /// Teste: `--capture-selftest <pasta> <saida.png>` captura o ecrã com gestos simulados e guarda em `<pasta>`.
    capture_selftest: bool,
    /// Teste: `--library-selftest <pasta> <saida.png>` usa a Biblioteca e as Preferências sobre `<pasta>`.
    library_selftest: bool,
    /// `--library <pasta>`: usa outra pasta em vez da pasta das capturas.
    library: Option<String>,
    /// `--lang <pt|en>`: força o idioma da app nesta execução.
    lang: Option<String>,
    /// Teste: `--ocr-edit-selftest <captura> <saida.png>` torna editáveis todas as linhas de texto da captura (usar
    /// uma cópia) e grava o resultado em PNG, para se ver como fica a substituição do texto.
    ocr_edit: bool,
    /// Teste: `--videobar-selftest <vídeo.tothvideo> <saida.txt>` abre o vídeo e carrega nos botões da barra
    /// (reproduzir, pausar, imagem a imagem, marcar, cortar, desfazer), dizendo o que cada um fez.
    videobar_selftest: bool,
    /// Teste: `--ops-selftest <captura> <saida.txt>` cria uma imagem em branco e muda nomes na pasta de `--library`,
    /// dizendo o que cada passo fez.
    ops_selftest: bool,
    /// `--panel <library|prefs>`: abre a app já com esse painel à vista.
    panel: Option<String>,
}

impl StartupArgs {
    /// Arranque de teste: sem ícone na área de notificação, sem atalhos globais e sem tocar na área de transferência.
    fn testing(&self) -> bool {
        self.render_out.is_some()
    }

    fn parse(args: &[String]) -> Self {
        let mut out = StartupArgs::default();
        let mut i = 0;
        while i < args.len() {
            match args[i].as_str() {
                "--open" if i + 1 < args.len() => {
                    out.open = Some(args[i + 1].clone());
                    i += 1;
                }
                "--render" | "--edit-selftest" | "--ocr-edit-selftest" | "--videobar-selftest" | "--ops-selftest" if i + 2 < args.len() => {
                    out.selftest = args[i] != "--render";
                    out.ocr_edit = args[i] == "--ocr-edit-selftest";
                    out.videobar_selftest = args[i] == "--videobar-selftest";
                    out.ops_selftest = args[i] == "--ops-selftest";
                    out.open = Some(args[i + 1].clone());
                    out.render_out = Some(args[i + 2].clone());
                    i += 2;
                }
                "--capture-selftest" | "--library-selftest" if i + 2 < args.len() => {
                    out.capture_selftest = args[i] == "--capture-selftest";
                    out.library_selftest = args[i] == "--library-selftest";
                    out.library = Some(args[i + 1].clone());
                    out.render_out = Some(args[i + 2].clone());
                    i += 2;
                }
                "--panel" if i + 1 < args.len() => {
                    out.panel = Some(args[i + 1].clone());
                    i += 1;
                }
                "--lang" if i + 1 < args.len() => {
                    out.lang = Some(args[i + 1].clone());
                    i += 1;
                }
                "--library" if i + 1 < args.len() => {
                    out.library = Some(args[i + 1].clone());
                    i += 1;
                }
                other if !other.starts_with("--") && out.open.is_none() => out.open = Some(other.to_string()),
                _ => {}
            }
            i += 1;
        }
        out
    }
}

/// A captura aberta.
struct Session {
    path: PathBuf,
    container: CaptureContainer,
    edit: EditSession,
}

struct AppState {
    session: Mutex<Option<Session>>,
    startup: StartupArgs,
    /// A captura de ecrã em curso (ecrãs congelados à espera da seleção).
    capture: Mutex<Option<shots::CaptureRun>>,
    settings: Mutex<settings::Settings>,
    /// O texto da última captura de texto (o que a janela «Texto da captura» mostra).
    text_capture: Mutex<Option<textcap::TextCapture>>,
    /// A ferramenta Selecionar área: os píxeis do documento e a seleção.
    area: Mutex<areas::AreaState>,
    /// A captura com rolagem em curso.
    scroll: Mutex<Option<scrollcap::ScrollRun>>,
    video: Mutex<Option<videocap::VideoRun>>,
    video_edit: Mutex<Option<videoedit::EditSession>>,
    /// O reconhecimento de texto das capturas da biblioteca, em segundo plano.
    indexer: desk::Indexer,
    /// A versão nova encontrada na última verificação de atualizações.
    update: Mutex<Option<updates::Release>>,
    /// O que a desinstalação apaga depois de a app fechar (pastas e desinstalador).
    uninstall: Mutex<Option<(Vec<PathBuf>, Option<PathBuf>)>>,
}

#[derive(Serialize)]
struct RectView {
    x: f64,
    y: f64,
    width: f64,
    height: f64,
}

impl From<Rect> for RectView {
    fn from(r: Rect) -> Self {
        RectView { x: r.x, y: r.y, width: r.width, height: r.height }
    }
}

/// Uma anotação com o que o núcleo calcula sobre ela (a interface não repete a geometria).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ItemView {
    annotation: Annotation,
    kind_name: &'static str,
    /// Caixa da forma, sem rotação.
    bounds: RectView,
    /// No balão, a caixa sem o ponteiro; nas outras, igual a `bounds`.
    body_bounds: RectView,
    /// Caixa no documento, com a rotação e a espessura da linha.
    world_bounds: RectView,
    rotation_center: Point,
    /// Texto da etapa já no formato escolhido (1, IV, a…).
    step_label: Option<String>,
    /// Região de origem da clonagem.
    clone_source: Option<RectView>,
    /// Alças no documento (já rodadas), pela ordem do núcleo.
    handles: Vec<Point>,
    /// Área onde o texto do objeto é desenhado e editado (só nos objetos com caixa de texto).
    text_area: Option<RectView>,
    /// Texto editável no objeto (vazio ≠ não suportado).
    editable_string: Option<String>,
    /// Tamanho da letra em vigor.
    font_size: Option<f64>,
}

/// O documento pronto a desenhar.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct DocumentView {
    path: String,
    name: String,
    document: CaptureDocument,
    area: RectView,
    image_placement: RectView,
    full_image_placement: RectView,
    image_rect: RectView,
    image_rotation: f64,
    /// A imagem ao natural (sem enquadramento): a parte que conta, no sítio e tamanho da original.
    natural_image: RectView,
    /// A área foi escolhida à mão; a imagem está fora do enquadramento natural.
    has_work_area: bool,
    has_image_frame: bool,
    /// O número que a próxima etapa recebe.
    upcoming_step: i64,
    /// Anotações por ordem de desenho (de baixo para cima).
    items: Vec<ItemView>,
}

fn document_view(path: &Path, doc: &CaptureDocument) -> DocumentView {
    let items = doc
        .ordered()
        .into_iter()
        .map(|a| ItemView {
            kind_name: a.shape.kind_name(),
            bounds: a.shape.bounds().into(),
            body_bounds: a.shape.body_bounds().into(),
            world_bounds: a.world_bounds().into(),
            rotation_center: a.shape.rotation_center(),
            step_label: a.shape.step_number().map(|n| a.style.step_format.label(n)),
            clone_source: a.shape.clone_source_rect().map(Into::into),
            handles: a.handle_points(),
            text_area: a.text_area().map(Into::into),
            editable_string: a.editable_string().map(str::to_string),
            font_size: a.effective_font_size(),
            annotation: a,
        })
        .collect();
    DocumentView {
        path: path.to_string_lossy().into_owned(),
        name: doc.title.clone().unwrap_or_else(|| path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default()),
        area: doc.area().into(),
        image_placement: doc.image_placement().into(),
        full_image_placement: doc.full_image_placement().into(),
        image_rect: doc.image_rect().into(),
        image_rotation: doc.image_rotation(),
        natural_image: doc.natural_image_rect().into(),
        has_work_area: doc.has_work_area(),
        has_image_frame: doc.has_image_frame(),
        upcoming_step: doc.upcoming_step_number(),
        items,
        document: doc.clone(),
    }
}

#[tauri::command]
fn app_info(app: AppHandle) -> AppInfo {
    let pkg = app.package_info();
    AppInfo {
        name: pkg.name.clone(),
        version: pkg.version.to_string(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        capture_format: CaptureDocument::CURRENT_FORMAT_VERSION,
    }
}

#[tauri::command]
fn startup_args(state: State<AppState>) -> StartupArgs {
    state.startup.clone()
}

/// Abre uma captura `.capture` (arquivo ou pasta antiga) e devolve o documento pronto a desenhar.
#[tauri::command]
fn open_capture(path: String, state: State<AppState>) -> Result<DocumentView, String> {
    let path = PathBuf::from(path);
    let container = CaptureContainer::open(&path).map_err(|e| e.to_string())?;
    let doc = package::read(&container).map_err(|e| e.to_string())?;
    let view = document_view(&path, &doc);
    *state.session.lock().unwrap() = Some(Session { path, container, edit: EditSession::new(doc) });
    Ok(view)
}

/// O estado do editor depois de uma operação.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct EditorView {
    view: DocumentView,
    can_undo: bool,
    can_redo: bool,
    /// Quantos passos há para desfazer.
    undo_depth: usize,
    /// O último objeto que a operação criou, se criou algum.
    created: Option<String>,
    /// Todos os objetos criados (colar e duplicar criam vários).
    created_all: Vec<String>,
}

fn editor_view(session: &Session, doc: &CaptureDocument, created: &[toth_core::Uuid]) -> EditorView {
    let created_all: Vec<String> = created.iter().map(|id| id.hyphenated().to_string().to_uppercase()).collect();
    EditorView {
        view: document_view(&session.path, doc),
        can_undo: session.edit.can_undo(),
        undo_depth: session.edit.undo_depth(),
        can_redo: session.edit.can_redo(),
        created: created_all.last().cloned(),
        created_all,
    }
}

/// Grava o documento na captura (cada alteração fica logo gravada, como no Mac).
fn save(session: &mut Session) -> Result<(), String> {
    package::save(session.edit.document(), None, &mut session.container).map_err(|e| format!("não foi possível gravar: {e}"))
}

/// Aplica uma edição (um passo de desfazer) e grava.
#[tauri::command]
fn edit(op: EditOp, state: State<AppState>) -> Result<EditorView, String> {
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    let created = session.edit.perform_all(&op);
    save(session)?;
    Ok(editor_view(session, session.edit.document(), &created))
}

/// Mostra como ficaria o documento com a operação, sem a aplicar (enquanto um gesto decorre).
#[tauri::command]
fn preview_edit(op: EditOp, state: State<AppState>) -> Result<EditorView, String> {
    let guard = state.session.lock().unwrap();
    let session = guard.as_ref().ok_or("nenhuma captura aberta")?;
    let (doc, created) = session.edit.preview(&op);
    Ok(editor_view(session, &doc, &created))
}

/// O documento tal como está (para repor a vista depois de um gesto ou de uma edição de texto cancelados).
#[tauri::command]
fn current_view(state: State<AppState>) -> Result<EditorView, String> {
    let guard = state.session.lock().unwrap();
    let session = guard.as_ref().ok_or("nenhuma captura aberta")?;
    Ok(editor_view(session, session.edit.document(), &[]))
}

#[tauri::command]
fn undo(state: State<AppState>) -> Result<EditorView, String> {
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    if session.edit.undo() {
        save(session)?;
    }
    Ok(editor_view(session, session.edit.document(), &[]))
}

#[tauri::command]
fn redo(state: State<AppState>) -> Result<EditorView, String> {
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    if session.edit.redo() {
        save(session)?;
    }
    Ok(editor_view(session, session.edit.document(), &[]))
}

/// O objeto mais acima que toca no ponto (coordenadas do documento).
#[tauri::command]
fn hit_test(point: Point, tolerance: f64, state: State<AppState>) -> Result<Option<String>, String> {
    let guard = state.session.lock().unwrap();
    let session = guard.as_ref().ok_or("nenhuma captura aberta")?;
    Ok(session.edit.document().topmost(point, tolerance).map(|a| a.id.hyphenated().to_string().to_uppercase()))
}

fn raw_body(request: &Request) -> Result<Vec<u8>, String> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(bytes.clone()),
        _ => Err("esperavam-se os bytes do ficheiro".into()),
    }
}

/// Junta à captura uma imagem colada (PNG) e devolve o nome com que ficou em `assets/`.
/// Fica gravada no ficheiro com a edição que a usa.
#[tauri::command]
fn add_asset(request: Request, state: State<AppState>) -> Result<String, String> {
    let bytes = raw_body(&request)?;
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    let name = format!("{}.png", toth_core::Uuid::new_v4().hyphenated().to_string().to_uppercase());
    session.container.write(&format!("assets/{name}"), bytes).map_err(|e| e.to_string())?;
    Ok(name)
}

/// Guarda a miniatura (`preview.png`) da captura aberta: é o que a biblioteca mostra.
#[tauri::command]
fn save_preview(request: Request, state: State<AppState>) -> Result<(), String> {
    let bytes = raw_body(&request)?;
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    session.container.write(package::PREVIEW_FILE, bytes).map_err(|e| e.to_string())?;
    session.container.flush().map_err(|e| e.to_string())
}

/// Grava a imagem final (PNG) no caminho escolhido pelo utilizador (cabeçalho `path`, codificado como URL).
#[tauri::command]
fn export_png(request: Request) -> Result<(), String> {
    let bytes = raw_body(&request)?;
    let encoded = request.headers().get("path").and_then(|v| v.to_str().ok()).ok_or("falta o caminho de destino")?;
    let path = percent_decode(encoded);
    std::fs::write(&path, bytes).map_err(|e| format!("não foi possível gravar {path}: {e}"))
}

/// Desfaz a codificação `%XX` (o caminho vem assim para caber num cabeçalho).
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(v) = text.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Bytes de um ficheiro de `assets/` da captura aberta (a imagem original, imagens coladas, máscaras).
#[tauri::command]
fn capture_asset(name: String, state: State<AppState>) -> Result<Response, String> {
    // só nomes simples: nunca sair da pasta `assets/`
    if name.is_empty() || name.contains("..") || name.contains(['/', '\\', ':']) {
        return Err(format!("nome de ficheiro inválido: {name}"));
    }
    let guard = state.session.lock().unwrap();
    let session = guard.as_ref().ok_or("nenhuma captura aberta")?;
    let data = session.container.data(&format!("assets/{name}")).ok_or_else(|| format!("falta assets/{name}"))?;
    Ok(Response::new(data))
}

/// Teste (`--render`): recebe o PNG desenhado pela interface, grava-o e termina a app.
#[tauri::command]
fn finish_render(request: Request, app: AppHandle, state: State<AppState>) -> Result<(), String> {
    let out = state.startup.render_out.clone().ok_or("a app não foi aberta com --render")?;
    std::fs::write(&out, raw_body(&request)?).map_err(|e| e.to_string())?;
    app.exit(0);
    Ok(())
}

/// Teste (`--render`): a interface não conseguiu desenhar; regista o erro e termina com falha.
#[tauri::command]
fn fail_render(message: String, app: AppHandle) {
    eprintln!("render falhou: {message}");
    app.exit(1);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Diagnóstico: `--ocr <imagem>` escreve o texto reconhecido e sai, sem abrir a app.
    if args.len() == 2 && args[0] == "--ocr" {
        match image::open(&args[1]).map_err(|e| e.to_string()).and_then(|i| ocr::recognize(&i.to_rgba8())) {
            Ok(lines) => lines.iter().for_each(|l| println!("{:>5.0},{:<5.0} {:>4.0}x{:<3.0} {}", l.x, l.y, l.width, l.height, l.text)),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // Diagnóstico: `--make-capture <imagem> <pasta>` cria uma captura a partir de uma imagem e diz onde ficou.
    if args.len() == 3 && args[0] == "--make-capture" {
        match image::open(&args[1]).map_err(|e| e.to_string()).and_then(|i| capture::save_new(std::path::Path::new(&args[2]), &i.to_rgba8(), false)) {
            Ok(path) => println!("{}", path.display()),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // Diagnóstico: `--record-test <saída.mp4> <segundos> [mic]` grava um canto do ecrã principal (com o áudio do
    // sistema e, com `mic`, o microfone), diz o que ficou no ficheiro e sai.
    #[cfg(video)]
    if args.len() >= 3 && args[0] == "--record-test" {
        let seconds: f64 = args[2].parse().unwrap_or(3.0);
        // `janela` (macOS): abre uma janela do próprio Toth dentro da área gravada (metade branca, metade preta) e
        // diz no fim se ela ficou no vídeo. Não pode ficar: a barra e a moldura da gravação são janelas do Toth.
        #[cfg(target_os = "macos")]
        let own_window = args.get(3).is_some_and(|a| a == "janela");
        #[cfg(target_os = "macos")]
        if own_window {
            // SAFETY: na linha principal, antes de a app arrancar.
            unsafe { ffi::tm_test_window(300.0, 250.0, 300.0, 150.0) };
        }
        let target = screenrec::Target::Region { screen_x: 0, screen_y: 0, x: 100, y: 100, width: 801, height: 601 };
        let outcome = recorder::Recorder::start(target, args[1].clone().into(), true, args.get(3).is_some_and(|a| a == "mic")).and_then(|(rec, problems)| {
            problems.iter().for_each(|(source, e)| println!("sem {source:?}: {e}"));
            println!("a gravar {}x{}", rec.size().0, rec.size().1);
            std::thread::sleep(std::time::Duration::from_secs_f64(seconds));
            println!("progresso: {:.2} s; volume máximo ouvido (sistema, microfone): {:?}", rec.progress().seconds, rec.progress().peaks);
            rec.finish(false).map(|r| r.seconds)
        });
        match outcome.and_then(|end| mp4::probe(std::path::Path::new(&args[1])).map(|info| (end, info))) {
            Ok((end, info)) => {
                println!("gravado {end:.2} s; ficheiro: {info:?}");
                // o volume mais alto de cada faixa de áudio do ficheiro (0–255): mistura, sistema, microfone
                let peaks: Vec<u8> = (0..info.audio_tracks).map(|t| mediaread::audio_peaks(std::path::Path::new(&args[1]), t, 10).map(|p| p.0.into_iter().max().unwrap_or(0)).unwrap_or(0)).collect();
                println!("volume máximo em cada faixa do ficheiro: {peaks:?}");
                // (um fotograma a preto e branco ao lado, para se ver o que ficou gravado)
                #[cfg(target_os = "macos")]
                if own_window {
                    if let Ok((w, _, luma)) = mp4::luma_frame(std::path::Path::new(&args[1]), end / 2.0) {
                        // a janela está em (300, 250), com 300×150 pontos; a área gravada começa em (100, 100) píxeis
                        let scale = info.width as f64 / 800.0;
                        let mean = |x0: f64, x1: f64| {
                            let (mut sum, mut n) = (0u64, 0u64);
                            for y in ((170.0 * scale) as u32)..((280.0 * scale) as u32) {
                                for x in ((x0 * scale) as u32)..((x1 * scale) as u32) {
                                    sum += luma[(y * w + x) as usize] as u64;
                                    n += 1;
                                }
                            }
                            sum / n.max(1)
                        };
                        let (white, black) = (mean(215.0, 335.0), mean(365.0, 485.0));
                        println!("zona da janela do Toth no vídeo: lado claro {white}, lado escuro {black} (se ela entrasse seria ~235 e ~16)");
                        println!("{}", if white > 215 && black < 40 { "ERRO: a janela do Toth ficou no vídeo" } else { "a janela do Toth não entrou no vídeo" });
                    }
                }
                if let Ok((w, h, luma)) = mp4::luma_frame(std::path::Path::new(&args[1]), end / 2.0) {
                    let _ = image::GrayImage::from_raw(w, h, luma).map(|i| i.save(format!("{}.png", args[1])));
                }
            }
            Err(e) => {
                println!("ERRO: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    // Diagnóstico: `--sample-video <saída.mp4> <segundos>` cria um vídeo sintético (uma barra a andar sobre um fundo
    // de cor, um tom no sistema e outro no microfone), para testar o editor sem gravar o ecrã de ninguém.
    #[cfg(video)]
    if args.len() == 3 && args[0] == "--sample-video" {
        use toth_core::audio::{AudioSource, video_bitrate};
        let seconds: f64 = args[2].parse().unwrap_or(8.0);
        let (width, height) = (640u32, 360u32);
        let made = mp4::Mp4Writer::create(std::path::Path::new(&args[1]), width, height, video_bitrate(width, height)).and_then(|writer| {
            let mut engine = toth_core::recording::RecordingEngine::new(writer, true, true);
            let mut frame = vec![0u8; (width * height * 4) as usize];
            for i in 0..(seconds * 100.0) as usize {
                let (now, t) = (1000.0 + i as f64 / 100.0, i as f64 / 100.0);
                if i % 3 == 0 {
                    let bar = ((t / seconds) * (width - 40) as f64) as usize;
                    for y in 0..height as usize {
                        for x in 0..width as usize {
                            let px = if x >= bar && x < bar + 40 { [255, 255, 255, 255] } else { [(60 + y / 3) as u8, 90, (40 + x / 5) as u8, 255] };
                            frame[(y * width as usize + x) * 4..][..4].copy_from_slice(&px);
                        }
                    }
                    engine.ingest_video(&frame, now);
                }
                let tone = |hz: f32, amp: f32| -> Vec<f32> { (0..480).flat_map(|n| [((i * 480 + n) as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * amp; 2]).collect() };
                engine.ingest_audio(AudioSource::System, &tone(440.0, if (t as usize) % 2 == 0 { 0.5 } else { 0.0 }), now);
                engine.ingest_audio(AudioSource::Microphone, &tone(220.0, 0.15), now);
                engine.pump(now);
            }
            engine.finish(1000.0 + seconds, false)
        });
        match made {
            Ok(end) => println!("vídeo sintético de {end:.2} s"),
            Err(e) => {
                println!("ERRO: {e}");
                std::process::exit(1);
            }
        }
        return;
    }
    let startup = StartupArgs::parse(&args);
    let testing = startup.testing();
    if testing {
        // Os autotestes usam um perfil próprio do motor da interface: não tocam nas preferências que o utilizador
        // tem guardadas na app (ferramentas, estilos rápidos…).
        let profile = std::env::temp_dir().join("toth-preview-teste-perfil");
        // SAFETY: ainda só há esta linha de execução; a variável é lida pelo motor quando a janela for criada.
        unsafe { std::env::set_var("WEBVIEW2_USER_DATA_FOLDER", profile) };
    }
    let mut builder = tauri::Builder::default();
    // (o diagnóstico `TOTH_VIDEO_TESTE` corre ao lado da app aberta)
    if !testing && std::env::var_os("TOTH_VIDEO_TESTE").is_none() {
        // Uma só instância: abrir outra (ou um ficheiro pelo Explorador) traz a que já está aberta para a frente.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, argv, _cwd| {
            let args = StartupArgs::parse(&argv.into_iter().skip(1).collect::<Vec<_>>());
            shots::show_main(app);
            if let Some(path) = args.open {
                let _ = app.emit_to("main", "open-path", path);
            }
        }));
    }
    builder
        .plugin(tauri_plugin_dialog::init())
        .plugin(shots::shortcut_plugin())
        .manage(AppState { session: Mutex::new(None), startup, capture: Mutex::new(None), settings: Mutex::new(settings::Settings::default()), text_capture: Mutex::new(None), scroll: Mutex::new(None), video: Mutex::new(None), video_edit: Mutex::new(None), area: Mutex::new(areas::AreaState::default()), indexer: desk::Indexer::default(), update: Mutex::new(None), uninstall: Mutex::new(None) })
        .setup(move |app| {
            if let Ok(path) = desk::settings_path(app.handle()) {
                *app.state::<AppState>().settings.lock().unwrap() = settings::Settings::load(&path);
            }
            if let Ok(dir) = crash::folder(app.handle()) {
                crash::install_hook(dir, app.package_info().version.to_string());
            }
            if !testing {
                shots::install_tray(app.handle())?;
                shots::register_capture_shortcut(app.handle());
            }
            appicon::apply(app.handle());
            // Diagnóstico: com `TOTH_VIDEO_TESTE=<segundos>` a app faz sozinha o caminho de uma gravação de vídeo
            // (abre a barra sobre um canto do ecrã principal, «Gravar», espera, «Parar») e guarda o vídeo na
            // biblioteca (usar com `--library <pasta>`). Serve para testar a gravação tal como o utilizador a faz.
            #[cfg(video)]
            if let Some(seconds) = std::env::var("TOTH_VIDEO_TESTE").ok().and_then(|v| v.parse::<f64>().ok()) {
                let handle = app.handle().clone();
                std::thread::spawn(move || {
                    let wait = |s: f64| std::thread::sleep(std::time::Duration::from_secs_f64(s));
                    wait(2.0);
                    let rect = capture::PixelRect { x: 100, y: 100, width: 800, height: 600 };
                    if let Err(e) = videocap::start(&handle, (0, 0), (1920, 1080), rect, None, 1.0, false) {
                        eprintln!("teste de vídeo: {e}");
                        return;
                    }
                    wait(1.5);
                    videocap::video_record(handle.clone());
                    if seconds == 0.0 {
                        // (`0`: cancela com a gravação ainda a arrancar e volta a abrir a barra logo a seguir)
                        wait(0.05);
                        eprintln!("teste de vídeo: estado ao cancelar: {:?}", handle.state::<AppState>().video.lock().unwrap().as_ref().map(|r| r.status_text()));
                        videocap::video_cancel(handle.clone());
                        wait(0.3);
                        let again = videocap::start(&handle, (0, 0), (1920, 1080), rect, None, 1.0, false);
                        wait(4.0);
                        eprintln!("teste de vídeo: barra outra vez: {again:?}; estado: {:?}", handle.state::<AppState>().video.lock().unwrap().as_ref().map(|r| r.status_text()));
                        videocap::video_cancel(handle.clone());
                        wait(1.0);
                        handle.exit(0);
                        return;
                    }
                    wait(seconds + 1.0);
                    eprintln!("teste de vídeo: estado antes de parar: {:?}", handle.state::<AppState>().video.lock().unwrap().as_ref().map(|r| r.status_text()));
                    videocap::video_stop(handle.clone());
                    wait(4.0);
                    handle.exit(0);
                });
            }
            Ok(())
        })
        .on_window_event(move |window, event| {
            // Fechar a janela não termina a app (como no Mac): fica na área de notificação, com o atalho ativo.
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                if window.label() == "main" && !testing {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            shots::start_capture,
            shots::overlay_info,
            shots::overlay_image,
            shots::overlay_ready,
            shots::overlay_selecting,
            shots::overlay_trace,
            shots::capture_confirm,
            shots::capture_cancel,
            shots::capture_text,
            shots::capture_scroll,
            scrollcap::scroll_status,
            scrollcap::scroll_pause,
            scrollcap::scroll_finish,
            scrollcap::scroll_retry,
            scrollcap::scroll_save_single,
            scrollcap::scroll_cancel,
            scrollcap::open_scroll_test,
            shots::capture_video,
            videocap::video_status,
            videocap::video_record,
            videocap::video_pause,
            desk::library_rename,
            desk::new_blank_capture,
            desk::new_capture_from_clipboard,
            shots::capture_copy,
            shots::copy_image,
            shots::clipboard_serial,
            videocap::video_toggle,
            videocap::video_microphones,
            videocap::video_microphone_menu,
            videocap::video_microphone_select,
            videocap::video_stop,
            videocap::video_cancel,
            videocap::video_open,
            videocap::video_export,
            videoedit::video_edit_open,
            videoedit::video_edit,
            videoedit::video_edit_snap,
            videoedit::video_edit_waves,
            videoedit::video_edit_reverse,
            videoedit::video_edit_import_audio,
            videoedit::video_edit_narration_start,
            videoedit::video_edit_narration_stop,
            videoedit::video_annotate_enter,
            videoedit::video_annotate_leave,
            videoedit::video_edit_layer,
            videoedit::video_annotation_remove,
            videoedit::video_edit_export,
            videoedit::video_edit_frame,
            videoedit::video_edit_export_cancel,
            videoedit::video_edit_close,
            textcap::text_capture_info,
            textcap::text_capture_image,
            textcap::text_capture_copy,
            textcap::text_capture_close,
            textcap::text_capture_single_line,
            shots::open_captures_folder,
            desk::library_list,
            desk::library_preview,
            desk::library_trash,
            desk::library_reveal,
            desk::import_images,
            desk::get_settings,
            desk::set_window_shadow,
            desk::set_capture_pointer,
            desk::set_shortcut,
            desk::suspend_shortcut,
            desk::folder_item_count,
            desk::change_folder,
            desk::stamp_list,
            desk::stamp_image,
            desk::stamp_import,
            desk::stamp_remove,
            desk::stamp_place,
            desk::strip_state,
            desk::set_strip_visible,
            desk::set_strip_hidden,
            areas::area_pixels,
            areas::area_select,
            areas::area_mask,
            areas::area_action,
            areas::area_copy,
            areas::paint_fill,
            areas::cut_out,
            areas::flatten,
            fx::inpaint_region,
            fx::recognize_pixels,
            desk::get_language,
            desk::set_language,
            appicon::app_icons,
            appicon::app_icon_image,
            appicon::select_app_icon,
            appicon::import_app_icon,
            updates::check_updates,
            updates::skip_update,
            updates::set_update_auto,
            updates::install_update,
            updates::open_release_page,
            crash::crash_latest,
            crash::crash_copy,
            crash::crash_open,
            crash::crash_issue,
            crash::crash_write_test,
            uninstall::uninstall_info,
            uninstall::uninstall,
            uninstall::uninstall_quit,
            permission::screen_permission,
            permission::screen_permission_request,
            permission::screen_permission_reset,
            permission::app_relaunch,
            permission::permissions,
            permission::permission_request,
            app_info,
            startup_args,
            open_capture,
            capture_asset,
            edit,
            preview_edit,
            current_view,
            undo,
            redo,
            hit_test,
            add_asset,
            save_preview,
            export_png,
            finish_render,
            fail_render
        ])
        .build(tauri::generate_context!())
        .expect("erro ao iniciar o Toth Preview")
        .run(|app, event| {
            // macOS: fechar a janela só a esconde (a app fica na barra de menus). Clicar no ícone da Dock, ou abrir
            // a app outra vez, traz a janela de volta. (Se já há janelas à vista, como a barra de uma gravação,
            // fica tudo como está.)
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Reopen { has_visible_windows, .. } = event {
                if !has_visible_windows && !shots::is_busy() {
                    shots::show_main(app);
                }
            }
            let _ = (app, &event);
        });
}
