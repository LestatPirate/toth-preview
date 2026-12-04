// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! Diagnóstico: lista os ecrãs e as janelas tal como a captura os vê (da frente para trás).
//! `cargo run -p toth-preview --example windows`

fn main() {
    for m in xcap::Monitor::all().unwrap() {
        println!(
            "ecrã {:?}: {},{} {}x{} escala {:?}",
            m.name().unwrap_or_default(),
            m.x().unwrap_or(0),
            m.y().unwrap_or(0),
            m.width().unwrap_or(0),
            m.height().unwrap_or(0),
            m.scale_factor().ok()
        );
    }
    for w in xcap::Window::all().unwrap() {
        println!(
            "{:>6},{:<6} {:>5}x{:<5} min={} app={:?} título={:?}",
            w.x().unwrap_or(0),
            w.y().unwrap_or(0),
            w.width().unwrap_or(0),
            w.height().unwrap_or(0),
            w.is_minimized().unwrap_or(false),
            w.app_name().unwrap_or_default(),
            w.title().unwrap_or_default()
        );
        // com uma pasta como argumento, guarda também a captura isolada de cada janela (só as da aplicação dada
        // no segundo argumento, se houver)
        let wanted = std::env::args().nth(2).is_none_or(|name| w.app_name().unwrap_or_default().to_lowercase().contains(&name.to_lowercase()));
        if !wanted {
            continue;
        }
        if let (Some(dir), Ok(image)) = (std::env::args().nth(1), w.capture_image()) {
            let c = |x: u32, y: u32| image.get_pixel(x, y).0;
            let (iw, ih) = (image.width(), image.height());
            if iw == 0 || ih == 0 {
                println!("        captura vazia {iw}x{ih}");
                continue;
            }
            println!("        captura {iw}x{ih} cantos {:?} {:?} meio-topo {:?}", c(0, 0), c(iw - 1, ih - 1), c(iw / 2, 0));
            let _ = image.save(format!("{dir}/{}.png", w.id().unwrap_or(0)));
        }
    }
}
