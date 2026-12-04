// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

//! As ferramentas que trabalham sobre os píxeis do documento desenhado: Selecionar área (retângulo, elipse,
//! varinha), Pintar e Cortar faixa. A interface envia os píxeis do documento como está; as máscaras, as imagens
//! levantadas e as operações fazem-se aqui e ficam logo gravadas na captura. Segue `EditorModel.swift`.

use crate::{AppState, EditorView, Session, capture, editor_view, save};
use image::{GrayImage, RgbaImage};
use serde::{Deserialize, Serialize};
use tauri::ipc::{InvokeBody, Request, Response};
use tauri::State;
use toth_core::area_mask::{AreaMask, Combine};
use toth_core::edit::{AreaRect, NewItem};
use toth_core::{EditOp, Point, Rect, Shape, Style, Uuid};

/// Os píxeis do documento desenhado (RGBA) e o ponto do documento onde fica o seu canto superior esquerdo.
pub struct Pixels {
    data: Vec<u8>,
    width: usize,
    height: usize,
    origin: (i64, i64),
}

/// O estado da ferramenta Selecionar área (não fica no ficheiro; é um estado da edição).
#[derive(Default)]
pub struct AreaState {
    pixels: Option<Pixels>,
    selection: Option<AreaMask>,
}

fn header<T: std::str::FromStr>(request: &Request, name: &str) -> Result<T, String> {
    request.headers().get(name).and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok()).ok_or_else(|| format!("falta o valor «{name}»"))
}

/// Um valor JSON que vem num cabeçalho, codificado como URL.
fn json_header<T: serde::de::DeserializeOwned>(request: &Request, name: &str) -> Result<T, String> {
    let raw = request.headers().get(name).and_then(|v| v.to_str().ok()).ok_or_else(|| format!("falta o valor «{name}»"))?;
    serde_json::from_str(&crate::percent_decode(raw)).map_err(|e| format!("valor «{name}» inválido: {e}"))
}

fn raw<'a>(request: &'a Request) -> Result<&'a [u8], String> {
    match request.body() {
        InvokeBody::Raw(bytes) => Ok(bytes),
        _ => Err("esperavam-se os píxeis da imagem".into()),
    }
}

/// Os píxeis que vêm no pedido, com o tamanho e a origem nos cabeçalhos.
fn pixels_of(request: &Request) -> Result<Pixels, String> {
    let (width, height): (usize, usize) = (header(request, "w")?, header(request, "h")?);
    let data = raw(request)?;
    if width == 0 || height == 0 || data.len() != width * height * 4 {
        return Err("os píxeis recebidos não batem com o tamanho indicado".into());
    }
    Ok(Pixels { data: data.to_vec(), width, height, origin: (header::<f64>(request, "ox")?.floor() as i64, header::<f64>(request, "oy")?.floor() as i64) })
}

fn new_asset_name(prefix: &str) -> String {
    format!("{prefix}{}.png", Uuid::new_v4().hyphenated().to_string().to_uppercase())
}

/// Grava a máscara em `assets/` (PNG em tons de cinzento: branco = dentro); `None` se for um retângulo cheio.
fn mask_asset(session: &mut Session, m: &AreaMask) -> Result<Option<String>, String> {
    if m.is_full_rect() || m.width == 0 || m.height == 0 {
        return Ok(None);
    }
    let image = GrayImage::from_raw(m.width as u32, m.height as u32, m.alpha.clone()).ok_or("máscara inválida")?;
    let mut png = Vec::new();
    image::DynamicImage::ImageLuma8(image).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let name = new_asset_name("mask-");
    session.container.write(&format!("assets/{name}"), png).map_err(|e| e.to_string())?;
    Ok(Some(name))
}

/// Os píxeis da seleção (com a máscara como transparência).
fn selection_image(pixels: &Pixels, m: &AreaMask) -> RgbaImage {
    let mut out = RgbaImage::new(m.width as u32, m.height as u32);
    for j in 0..m.height {
        for i in 0..m.width {
            let (x, y) = (m.x + i as i64 - pixels.origin.0, m.y + j as i64 - pixels.origin.1);
            if x < 0 || y < 0 || x >= pixels.width as i64 || y >= pixels.height as i64 {
                continue;
            }
            let s = (y as usize * pixels.width + x as usize) * 4;
            let cover = m.alpha[j * m.width + i] as u32;
            let alpha = (pixels.data[s + 3] as u32 * cover / 255) as u8;
            out.put_pixel(i as u32, j as u32, image::Rgba([pixels.data[s], pixels.data[s + 1], pixels.data[s + 2], alpha]));
        }
    }
    out
}

fn store_image(session: &mut Session, image: &RgbaImage) -> Result<String, String> {
    let name = new_asset_name("");
    session.container.write(&format!("assets/{name}"), capture::encode_png(image)?).map_err(|e| e.to_string())?;
    Ok(name)
}

/// Aplica a operação à captura aberta (um passo de desfazer), grava e devolve o editor em dia.
fn perform(session: &mut Session, op: &EditOp) -> Result<EditorView, String> {
    let created = session.edit.perform_all(op);
    save(session)?;
    Ok(editor_view(session, session.edit.document(), &created))
}

// ---- Selecionar área

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AreaView {
    x: i64,
    y: i64,
    width: usize,
    height: usize,
    /// Um retângulo cheio (desenha-se só a caixa).
    full_rect: bool,
}

fn view(selection: &Option<AreaMask>) -> Option<AreaView> {
    selection.as_ref().map(|m| AreaView { x: m.x, y: m.y, width: m.width, height: m.height, full_rect: m.is_full_rect() })
}

/// Guarda os píxeis do documento como está, para a varinha e para levantar ou copiar a seleção.
#[tauri::command]
pub fn area_pixels(request: Request, state: State<AppState>) -> Result<(), String> {
    state.area.lock().unwrap().pixels = Some(pixels_of(&request)?);
    Ok(())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AreaRequest {
    /// `rect`, `ellipse`, `wand`, `all` ou `clear`.
    kind: String,
    rect: Option<AreaRect>,
    point: Option<Point>,
    #[serde(default)]
    tolerance: i32,
    #[serde(default)]
    contiguous: bool,
    /// `replace`, `add` ou `subtract`.
    #[serde(default)]
    combine: String,
    /// Varinha a arrastar: só junta se o ponto ainda não está na seleção (ou só tira se já está).
    #[serde(default)]
    extend: bool,
}

/// Junta, tira ou substitui a seleção. O que cai fora da área de trabalho não conta.
#[tauri::command]
pub fn area_select(request: AreaRequest, state: State<AppState>) -> Result<Option<AreaView>, String> {
    let area = state.session.lock().unwrap().as_ref().ok_or("nenhuma captura aberta")?.edit.document().area();
    let mut guard = state.area.lock().unwrap();
    let combine = match request.combine.as_str() {
        "add" => Combine::Add,
        "subtract" => Combine::Subtract,
        _ => Combine::Replace,
    };
    let rect = request.rect.map(|r| Rect::new(r.x, r.y, r.width, r.height));
    let mask = match request.kind.as_str() {
        "clear" => {
            guard.selection = None;
            return Ok(None);
        }
        "all" => Some(AreaMask::rect(area)),
        "rect" => rect.map(AreaMask::rect),
        "ellipse" => rect.map(AreaMask::ellipse),
        "wand" => {
            let p = request.point.ok_or("falta o ponto")?;
            if request.extend {
                let inside = guard.selection.as_ref().is_some_and(|s| s.contains(p));
                if (combine == Combine::Subtract) != inside {
                    return Ok(view(&guard.selection));
                }
            }
            let pixels = guard.pixels.as_ref().ok_or("faltam os píxeis do documento")?;
            let local = Point::new(p.x - pixels.origin.0 as f64, p.y - pixels.origin.1 as f64);
            AreaMask::wand(&pixels.data, pixels.width, pixels.height, local, request.tolerance, request.contiguous).map(|mut m| {
                m.x += pixels.origin.0;
                m.y += pixels.origin.1;
                m
            })
        }
        other => return Err(format!("seleção desconhecida: {other}")),
    };
    let Some(mask) = mask else { return Ok(view(&guard.selection)) };
    let mask = mask.clipped(area);
    let next = match &guard.selection {
        Some(current) => Some(current.combined(&mask, combine)),
        None if combine == Combine::Subtract => None,
        None => Some(mask),
    };
    guard.selection = next.filter(|m| !m.is_empty());
    Ok(view(&guard.selection))
}

/// A cobertura da seleção (um byte por píxel, por filas), para a desenhar por cima do documento.
#[tauri::command]
pub fn area_mask(state: State<AppState>) -> Response {
    Response::new(state.area.lock().unwrap().selection.as_ref().map(|m| m.alpha.clone()).unwrap_or_default())
}

/// O que se faz à seleção: `erase` (apaga), `fill` (Reparo), `lift` (levanta como objeto, apagando o sítio) ou
/// `duplicate` (uma cópia como objeto). A seleção desaparece no fim.
#[tauri::command]
pub fn area_action(kind: String, state: State<AppState>) -> Result<EditorView, String> {
    let mut area = state.area.lock().unwrap();
    let m = area.selection.clone().filter(|m| !m.is_empty()).ok_or("não há nada selecionado")?;
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    let (origin, width, height) = (Point::new(m.x as f64, m.y as f64), m.width as f64, m.height as f64);
    let op = match kind.as_str() {
        "erase" => EditOp::EraseArea { rect: m.rect_bounds().into(), mask: mask_asset(session, &m)? },
        "fill" => EditOp::Add { shape: Shape::Patch { origin, width, height, mask: mask_asset(session, &m)? }, style: Style::default() },
        "lift" | "duplicate" => {
            let pixels = area.pixels.as_ref().ok_or("faltam os píxeis do documento")?;
            let asset = store_image(session, &selection_image(pixels, &m))?;
            let mut items = Vec::new();
            if kind == "lift" {
                items.push(NewItem { shape: Shape::Erase { origin, width, height, mask: mask_asset(session, &m)? }, style: Style::default() });
            }
            items.push(NewItem { shape: Shape::Image { origin, width, height, asset }, style: Style { line_visible: false, ..Style::default() } });
            EditOp::AddMany { items, group: false }
        }
        other => return Err(format!("ação desconhecida: {other}")),
    };
    area.selection = None;
    perform(session, &op)
}

/// «Copiar píxeis»: o PNG da seleção, com transparência.
#[tauri::command]
pub fn area_copy(state: State<AppState>) -> Result<Response, String> {
    let area = state.area.lock().unwrap();
    let m = area.selection.as_ref().filter(|m| !m.is_empty()).ok_or("não há nada selecionado")?;
    let pixels = area.pixels.as_ref().ok_or("faltam os píxeis do documento")?;
    Ok(Response::new(capture::encode_png(&selection_image(pixels, m))?))
}

// ---- Pintar

/// Pintar: a zona de cor parecida com a do ponto passa a ser a cor do estilo, como um objeto «Pintado» (não
/// destrutivo: move-se, muda de cor e tira-se). O corpo traz os píxeis do documento como está.
#[tauri::command]
pub fn paint_fill(request: Request, state: State<AppState>) -> Result<EditorView, String> {
    let pixels = pixels_of(&request)?;
    let (x, y): (f64, f64) = (header(&request, "x")?, header(&request, "y")?);
    let style: Style = json_header(&request, "style")?;
    let local = Point::new(x - pixels.origin.0 as f64, y - pixels.origin.1 as f64);
    let contiguous = header::<u8>(&request, "contiguous")? == 1;
    let mut m = AreaMask::wand(&pixels.data, pixels.width, pixels.height, local, header(&request, "tolerance")?, contiguous).ok_or("não há nada para pintar nesse ponto")?;
    m.x += pixels.origin.0;
    m.y += pixels.origin.1;
    let m = m.trimmed();
    if m.is_empty() {
        return Err("não há nada para pintar nesse ponto".into());
    }
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    let mask = mask_asset(session, &m)?;
    perform(session, &EditOp::Add { shape: Shape::Fill { origin: Point::new(m.x as f64, m.y as f64), width: m.width as f64, height: m.height as f64, mask }, style })
}

// ---- Cortar faixa

/// Cortar faixa, primeiro passo: a parte de depois da faixa levanta-se como imagem e encosta-se à de antes. O corpo
/// traz os píxeis do documento como está. Falha se a faixa não estiver dentro da área.
#[tauri::command]
pub fn cut_out(request: Request, state: State<AppState>) -> Result<EditorView, String> {
    let pixels = pixels_of(&request)?;
    let (start, end): (f64, f64) = (header(&request, "start")?, header(&request, "end")?);
    let horizontal = header::<u8>(&request, "horizontal")? == 1;
    let zigzag = header::<u8>(&request, "zigzag")? == 1;
    let style: Style = json_header(&request, "style")?;
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    let a = session.edit.document().area();
    let (lo, hi) = if horizontal { (a.min_y(), a.max_y()) } else { (a.min_x(), a.max_x()) };
    let (b0, b1) = (start.round().max(lo), end.round().min(hi));
    if b1 - b0 < 1.0 || b0 <= lo + 0.5 || b1 >= hi - 0.5 {
        return Err("a faixa tem de ficar dentro da imagem, sem tocar nas bordas".into());
    }
    let tail = if horizontal { Rect::new(a.min_x(), b1, a.width, a.max_y() - b1) } else { Rect::new(b1, a.min_y(), a.max_x() - b1, a.height) };
    let asset = store_image(session, &selection_image(&pixels, &AreaMask::rect(tail)))?;
    perform(session, &EditOp::CutOut { start, end, horizontal, asset, zigzag, style })
}

/// Cortar faixa, segundo passo: o resultado (com a linha de corte e as anotações que havia) passa a ser uma imagem
/// só. Faz parte do mesmo passo de desfazer do corte. O corpo é o PNG do documento desenhado.
#[tauri::command]
pub fn flatten(request: Request, state: State<AppState>) -> Result<EditorView, String> {
    let png = raw(&request)?.to_vec();
    let mut guard = state.session.lock().unwrap();
    let session = guard.as_mut().ok_or("nenhuma captura aberta")?;
    let asset = new_asset_name("");
    session.container.write(&format!("assets/{asset}"), png).map_err(|e| e.to_string())?;
    let created = session.edit.amend(&EditOp::Flatten { asset });
    save(session)?;
    Ok(editor_view(session, session.edit.document(), &created))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifted_pixels_take_the_shape_of_the_selection() {
        // um documento 4×2 com origem em (10, 20): vermelho à esquerda, azul à direita
        let mut data = Vec::new();
        for _y in 0..2 {
            for x in 0..4 {
                data.extend_from_slice(if x < 2 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
            }
        }
        let pixels = Pixels { data, width: 4, height: 2, origin: (10, 20) };
        // seleção de 3×2 a partir de (11, 20), com o canto de cima à direita meio coberto e uma coluna fora da imagem
        let mut m = AreaMask::rect(Rect::new(11.0, 20.0, 4.0, 2.0));
        m.alpha[2] = 128;
        let out = selection_image(&pixels, &m);
        assert_eq!((out.width(), out.height()), (4, 2));
        assert_eq!(out.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(out.get_pixel(1, 1).0, [0, 0, 255, 255]);
        assert_eq!(out.get_pixel(2, 0).0, [0, 0, 255, 128], "cobertura parcial vira transparência");
        assert_eq!(out.get_pixel(3, 0).0[3], 0, "fora do documento fica transparente");
    }
}
