fn main() {
    let os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    // `video`: os sistemas onde se grava e edita vídeo (cada um com a sua camada: `mp4`, `mediaread`, `screenrec`,
    // `audiorec`; o resto do código é o mesmo).
    println!("cargo::rustc-check-cfg=cfg(video)");
    if os == "windows" || os == "macos" {
        println!("cargo::rustc-cfg=video");
    }
    if os == "macos" {
        // a camada de vídeo do macOS (AVFoundation e ScreenCaptureKit), escrita em Objective-C
        // e o reconhecimento de texto (Vision)
        println!("cargo::rerun-if-changed=macos/tothmedia.m");
        println!("cargo::rerun-if-changed=macos/tothocr.m");
        cc::Build::new().file("macos/tothmedia.m").file("macos/tothocr.m").flag("-fobjc-arc").flag("-mmacosx-version-min=13.0").flag("-Wno-deprecated-declarations").compile("tothmedia");
        for framework in ["AVFoundation", "AppKit", "CoreAudio", "CoreGraphics", "CoreMedia", "CoreVideo", "Foundation", "ScreenCaptureKit", "Vision"] {
            println!("cargo::rustc-link-lib=framework={framework}");
        }
    }
    tauri_build::build()
}
