// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Diagnóstico: abre capturas `.capture`, resume o conteúdo e confere que gravar de novo não muda nada.
//! Uso: `cargo run -p toth-core --example inspect -- <ficheiro.capture>...`

use std::collections::BTreeMap;
use toth_core::{CaptureContainer, package};

fn main() {
    let mut failed = false;
    for path in std::env::args().skip(1) {
        println!("== {path}");
        if let Err(e) = inspect(&path) {
            println!("   FALHOU: {e}");
            failed = true;
        }
    }
    if failed {
        std::process::exit(1);
    }
}

fn inspect(path: &str) -> Result<(), Box<dyn std::error::Error>> {
    let container = CaptureContainer::open(path)?;
    println!("   contentor: {:?}", container.kind());
    for p in container.paths() {
        println!("   {:>9} bytes  {p}", container.data(&p).map(|d| d.len()).unwrap_or(0));
    }
    let raw = container.data(package::DOCUMENT_FILE).ok_or("sem document.json")?;
    let doc = package::decode(&raw)?;
    let area = doc.area();
    println!(
        "   imagem {}x{} · área {},{} {}x{} · título {:?} · autoExpand {} · fundo {}{}",
        doc.canvas_width, doc.canvas_height, area.x, area.y, area.width, area.height, doc.title, doc.auto_expand, doc.background_hex,
        if doc.transparent_background { " (transparente)" } else { "" }
    );
    println!("   imageFrame {:?} · imageCrop {:?}", doc.image_frame, doc.image_crop);
    let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
    for a in doc.annotations() {
        *kinds.entry(a.shape.kind_name()).or_default() += 1;
    }
    println!("   {} anotações: {:?}", doc.annotations().len(), kinds);

    // gravar de novo tem de dar o mesmo JSON (campos e valores) que o Mac escreveu
    let original: serde_json::Value = serde_json::from_slice(&raw)?;
    let ours: serde_json::Value = serde_json::from_slice(&package::encode(&doc)?)?;
    if original == ours {
        println!("   regravação: igual ao original");
    } else {
        println!("   regravação: DIFERENTE do original");
        diff("", &original, &ours);
        return Err("a regravação mudou o documento".into());
    }
    Ok(())
}

fn diff(path: &str, a: &serde_json::Value, b: &serde_json::Value) {
    use serde_json::Value;
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                match (x.get(k), y.get(k)) {
                    (Some(u), Some(v)) => diff(&format!("{path}/{k}"), u, v),
                    (Some(u), None) => println!("     só no original: {path}/{k} = {u}"),
                    (None, Some(v)) => println!("     só no nosso:    {path}/{k} = {v}"),
                    _ => {}
                }
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (i, (u, v)) in x.iter().zip(y).enumerate() {
                diff(&format!("{path}[{i}]"), u, v);
            }
        }
        _ if a != b => println!("     {path}: original {a} · nosso {b}"),
        _ => {}
    }
}
