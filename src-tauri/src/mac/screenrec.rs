// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! As imagens de uma gravação de vídeo no macOS (ScreenCaptureKit): uma área de um ecrã ou uma janela, sem o
//! cursor do rato e sem as janelas do próprio Toth (a moldura e a barra). A mesma interface de `screenrec.rs` (Windows).

use crate::ffi::{self, ErrorSlot, Handle};
use toth_core::audio::video_size;

/// O que se grava.
#[derive(Clone, Copy, Debug)]
pub enum Target {
    /// Uma área do ecrã cujo canto está no ponto `(screen_x, screen_y)` do ambiente de trabalho (em pontos); `x`,
    /// `y`, `width` e `height` em píxeis desse ecrã.
    Region { screen_x: i32, screen_y: i32, x: u32, y: u32, width: u32, height: u32 },
    /// Uma janela (o seu número no sistema).
    Window { id: u32 },
}

fn fail(detail: String) -> String {
    format!("Não foi possível gravar o ecrã: {detail}")
}

pub struct ScreenSource {
    stream: Handle,
    out: (u32, u32),
    frame: Vec<u8>,
    has_frame: bool,
}

impl ScreenSource {
    /// Começa a capturar. Devolve também o tamanho natural do que se grava, em píxeis. As imagens saem já com o
    /// tamanho do vídeo (`video_size` do natural), que é o que `set_output` recebe a seguir.
    pub fn start(target: Target) -> Result<(Self, (u32, u32)), String> {
        let (window, screen, rect) = match target {
            Target::Region { screen_x, screen_y, x, y, width, height } => (0u32, (screen_x as f64, screen_y as f64), (x as i32, y as i32, width as i32, height as i32)),
            Target::Window { id } => (id, (0.0, 0.0), (0, 0, 0, 0)),
        };
        let (mut natural_width, mut natural_height) = (0i32, 0i32);
        let mut err = ErrorSlot::new();
        // SAFETY: os destinos vivem durante a chamada.
        if unsafe { ffi::tm_screen_natural(window, rect.2, rect.3, &mut natural_width, &mut natural_height, &mut err.0) } != 1 {
            return Err(fail(err.take()));
        }
        if natural_width < 2 || natural_height < 2 {
            return Err(fail("a área é pequena demais".into()));
        }
        let out = video_size(natural_width as f64, natural_height as f64);
        // SAFETY: só valores; o objeto devolvido é parado em `drop`.
        let stream = unsafe { ffi::tm_screen_start(window, screen.0, screen.1, rect.0, rect.1, rect.2, rect.3, out.0 as i32, out.1 as i32, crate::mp4::FPS as i32, &mut err.0) };
        if stream.is_null() {
            return Err(fail(err.take()));
        }
        Ok((ScreenSource { stream: Handle(stream), out, frame: vec![0; (out.0 * out.1 * 4) as usize], has_frame: false }, (natural_width as u32, natural_height as u32)))
    }

    /// O tamanho do vídeo (par; pode ser menor do que o natural). É sempre o que `start` já combinou com o sistema.
    pub fn set_output(&mut self, width: u32, height: u32) {
        if (width, height) != self.out {
            // (não devia acontecer: se o tamanho pedido for outro, a imagem fica encostada ao canto de cima)
            self.frame = vec![0; (width * height * 4) as usize];
            self.has_frame = false;
        }
        self.out = (width, height);
    }

    /// A imagem mais recente (BGRA, do tamanho do vídeo). `None` enquanto não chegou nenhuma.
    pub fn poll(&mut self) -> Option<&[u8]> {
        // SAFETY: `frame` tem largura × altura × 4 bytes, o que a camada nativa preenche no máximo.
        if unsafe { ffi::tm_screen_poll(self.stream.0, self.frame.as_mut_ptr(), self.out.0 as i32, self.out.1 as i32) } == 1 {
            self.has_frame = true;
        }
        self.has_frame.then_some(self.frame.as_slice())
    }
}

impl Drop for ScreenSource {
    fn drop(&mut self) {
        // SAFETY: a captura não volta a ser usada.
        unsafe { ffi::tm_screen_stop(self.stream.0) };
    }
}
