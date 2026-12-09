// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Um servidor mínimo, só deste computador, que entrega à janela da app os ficheiros de vídeo que ela vai tocar.
//!
//! Porquê: no macOS a janela ia buscar o vídeo pelo protocolo de ficheiros do Tauri (`asset:`), e esse caminho
//! falhava (fechando a app) quando o leitor cancelava um pedido a meio, o que um leitor de vídeo faz sempre que se
//! salta, pausa ou fecha. Um endereço `http://127.0.0.1` é tratado pelo leitor do sistema como qualquer vídeo da
//! rede: pede bocados, cancela, volta a pedir, sem passar por esse caminho.
//!
//! Segurança: escuta só em `127.0.0.1` (nada de fora chega cá), numa porta escolhida pelo sistema, e só entrega os
//! ficheiros que a app registou, cada um atrás de uma chave aleatória que só a janela conhece.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

struct Server {
    port: u16,
    /// Chave → ficheiro.
    files: Mutex<HashMap<String, PathBuf>>,
}

static SERVER: OnceLock<Option<Server>> = OnceLock::new();

fn server() -> Option<&'static Server> {
    SERVER
        .get_or_init(|| {
            let listener = TcpListener::bind(("127.0.0.1", 0)).ok()?;
            let port = listener.local_addr().ok()?.port();
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    std::thread::spawn(move || {
                        let _ = serve(stream);
                    });
                }
            });
            Some(Server { port, files: Mutex::new(HashMap::new()) })
        })
        .as_ref()
}

/// O endereço por onde a janela pode tocar este ficheiro (`None` se o servidor não arrancou).
pub fn url_for(path: &Path) -> Option<String> {
    let server = server()?;
    let mut files = server.files.lock().unwrap();
    let key = match files.iter().find(|(_, known)| known.as_path() == path) {
        Some((key, _)) => key.clone(),
        None => {
            let key = toth_core::Uuid::new_v4().simple().to_string();
            files.insert(key.clone(), path.to_path_buf());
            key
        }
    };
    let name = path.extension().map(|x| format!("video.{}", x.to_string_lossy())).unwrap_or_else(|| "video".into());
    Some(format!("http://127.0.0.1:{}/{key}/{name}", server.port))
}

/// O tipo do ficheiro, pela extensão.
fn content_type(path: &Path) -> &'static str {
    match path.extension().map(|x| x.to_string_lossy().to_lowercase()).as_deref() {
        Some("mp4") | Some("m4v") => "video/mp4",
        Some("mov") => "video/quicktime",
        Some("m4a") => "audio/mp4",
        Some("wav") => "audio/wav",
        Some("mp3") => "audio/mpeg",
        _ => "application/octet-stream",
    }
}

/// O bocado pedido (`Range: bytes=a-b`, `a-` ou `-n`), já dentro do ficheiro: primeiro e último byte.
pub fn parse_range(header: &str, size: u64) -> Option<(u64, u64)> {
    let spec = header.trim().strip_prefix("bytes=")?;
    let (from, to) = spec.split_once('-')?;
    if size == 0 {
        return None;
    }
    let (start, end) = match (from.trim(), to.trim()) {
        ("", n) => {
            let n: u64 = n.parse().ok()?;
            (size.saturating_sub(n), size - 1)
        }
        (a, "") => (a.parse().ok()?, size - 1),
        (a, b) => (a.parse().ok()?, b.parse::<u64>().ok()?.min(size - 1)),
    };
    (start <= end && start < size).then_some((start, end))
}

fn reply(stream: &mut TcpStream, status: &str) -> std::io::Result<()> {
    write!(stream, "HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
}

/// Atende os pedidos de uma ligação (o leitor pode fazer vários seguidos).
fn serve(stream: TcpStream) -> std::io::Result<()> {
    stream.set_read_timeout(Some(std::time::Duration::from_secs(30)))?;
    let mut reader = BufReader::new(stream.try_clone()?);
    let mut stream = stream;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let mut parts = line.split_whitespace();
        let (method, target) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
        let mut range = None;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header)? == 0 || header.trim().is_empty() {
                break;
            }
            if let Some((name, value)) = header.split_once(':') {
                if name.eq_ignore_ascii_case("range") {
                    range = Some(value.trim().to_string());
                }
            }
        }
        if method != "GET" && method != "HEAD" {
            return reply(&mut stream, "405 Method Not Allowed");
        }
        // o caminho é `/<chave>/<nome>`: só a chave conta
        let key = target.trim_start_matches('/').split('/').next().unwrap_or("");
        let path = server().and_then(|s| s.files.lock().unwrap().get(key).cloned());
        let Some(path) = path else { return reply(&mut stream, "404 Not Found") };
        let Ok(mut file) = std::fs::File::open(&path) else { return reply(&mut stream, "404 Not Found") };
        let size = file.metadata()?.len();
        let (status, start, end) = match range.as_deref() {
            Some(header) => match parse_range(header, size) {
                Some((start, end)) => ("206 Partial Content", start, end),
                None => {
                    write!(stream, "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{size}\r\nContent-Length: 0\r\n\r\n")?;
                    continue;
                }
            },
            None => ("200 OK", 0, size.saturating_sub(1)),
        };
        let length = if size == 0 { 0 } else { end - start + 1 };
        write!(stream, "HTTP/1.1 {status}\r\nContent-Type: {}\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\nCache-Control: no-store\r\n", content_type(&path))?;
        if status.starts_with("206") {
            write!(stream, "Content-Range: bytes {start}-{end}/{size}\r\n")?;
        }
        write!(stream, "\r\n")?;
        if method == "HEAD" {
            continue;
        }
        file.seek(SeekFrom::Start(start))?;
        let mut left = length;
        let mut buffer = vec![0u8; 256 * 1024];
        while left > 0 {
            let want = left.min(buffer.len() as u64) as usize;
            let got = file.read(&mut buffer[..want])?;
            if got == 0 {
                return Ok(());
            }
            // (se o leitor desistiu deste pedido, a escrita falha e a ligação acaba aqui, sem mais nada)
            stream.write_all(&buffer[..got])?;
            left -= got as u64;
        }
        stream.flush()?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_are_read_like_a_player_asks_for_them() {
        assert_eq!(parse_range("bytes=0-1", 100), Some((0, 1)));
        assert_eq!(parse_range("bytes=10-", 100), Some((10, 99)));
        assert_eq!(parse_range("bytes=-20", 100), Some((80, 99)));
        assert_eq!(parse_range("bytes=50-500", 100), Some((50, 99)), "para lá do fim: até ao fim");
        assert_eq!(parse_range("bytes=100-", 100), None, "começa depois do fim");
        assert_eq!(parse_range("linhas=1-2", 100), None);
    }

    #[test]
    fn serves_only_registered_files_whole_and_in_parts() {
        let file = std::env::temp_dir().join(format!("toth-teste-servidor-{}.mp4", std::process::id()));
        let data: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&file, &data).unwrap();
        let url = url_for(&file).expect("o servidor arranca");
        assert_eq!(url_for(&file).unwrap(), url, "o mesmo ficheiro fica com o mesmo endereço");
        let (host, path) = url.strip_prefix("http://").unwrap().split_once('/').unwrap();
        let ask = |path: &str, range: Option<&str>| -> (String, Vec<u8>) {
            let mut stream = TcpStream::connect(host).unwrap();
            let extra = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
            write!(stream, "GET /{path} HTTP/1.1\r\nHost: {host}\r\n{extra}Connection: close\r\n\r\n").unwrap();
            stream.shutdown(std::net::Shutdown::Write).unwrap();
            let mut all = Vec::new();
            stream.read_to_end(&mut all).unwrap();
            let split = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
            (String::from_utf8_lossy(&all[..split]).into_owned(), all[split + 4..].to_vec())
        };
        let (head, body) = ask(path, None);
        assert!(head.starts_with("HTTP/1.1 200") && head.contains("video/mp4") && head.contains("Accept-Ranges: bytes"), "{head}");
        assert_eq!(body, data);
        let (head, body) = ask(path, Some("bytes=100-199"));
        assert!(head.starts_with("HTTP/1.1 206") && head.contains("Content-Range: bytes 100-199/5000"), "{head}");
        assert_eq!(body, &data[100..200]);
        let (head, _) = ask("chave-que-nao-existe/video.mp4", None);
        assert!(head.starts_with("HTTP/1.1 404"), "{head}");
        let _ = std::fs::remove_file(&file);
    }
}
