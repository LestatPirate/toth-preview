// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// As ferramentas que trabalham sobre os píxeis do documento: Selecionar (retângulo, elipse, varinha), Pintar e
// Cortar faixa. Os gestos e os painéis ficam aqui; as máscaras e as operações fazem-se no núcleo. Segue
// `EditorModel.swift` e `CanvasView.swift`.

import { invoke } from "@tauri-apps/api/core";
import { L } from "./i18n";
import type { EditorView, Point, Rect, Style } from "./types";

export interface AreaHost {
  /// A área de trabalho do documento aberto (`null` sem captura).
  area(): Rect | null;
  /// O documento desenhado à escala 1 e o ponto do documento onde fica o seu canto superior esquerdo.
  rendered(): Promise<{ image: ImageData; origin: Point } | null>;
  /// O documento desenhado, em PNG.
  renderedPng(): Promise<Uint8Array>;
  /// O núcleo aplicou e gravou uma edição: a interface fica em dia.
  applied(result: EditorView): Promise<void>;
  /// Seleciona o objeto e volta à ferramenta Mover.
  selectObject(id: string): void;
  /// O objeto «Pintado» debaixo do ponto, se houver.
  paintedAt(p: Point): Promise<string | null>;
  /// O estilo da ferramenta (a cor do Pintar; a linha de corte do Cortar faixa).
  style(tool: "fill" | "cutout"): Style;
  redraw(): void;
  showError(message: string): void;
  copyPng(png: Uint8Array): Promise<void>;
}

export type AreaMode = "rect" | "ellipse" | "wand";
export type Combine = "replace" | "add" | "subtract";

interface AreaView {
  x: number;
  y: number;
  width: number;
  height: number;
  fullRect: boolean;
}

interface Modifiers {
  shift: boolean;
  alt: boolean;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let host: AreaHost;
/// A seleção em vigor (em píxeis do documento) e a sua forma pintada, para desenhar por cima.
let selection: (AreaView & { tint: HTMLCanvasElement | null }) | null = null;
/// O retângulo ou a elipse que se está a arrastar.
let draft: { rect: Rect; combine: Combine } | null = null;
/// Cortar faixa: a faixa que se está a arrastar e a sua direção.
let band: { rect: Rect; horizontal: boolean } | null = null;
let start: Point | null = null;
let wandBusy = false;
let wandQueued: { p: Point; subtract: boolean } | null = null;
let lastWandPixel = "";

// ---- O que fica lembrado entre utilizações

const stored = (key: string, fallback: string) => localStorage.getItem(key) ?? fallback;
const number = (key: string, fallback: number) => {
  const v = Number(localStorage.getItem(key));
  return localStorage.getItem(key) !== null && Number.isFinite(v) ? Math.min(255, Math.max(0, v)) : fallback;
};

export const areaMode = (): AreaMode => (["rect", "ellipse", "wand"].includes(stored("areaMode", "rect")) ? (stored("areaMode", "rect") as AreaMode) : "rect");
export const combineMode = (): Combine => (["add", "subtract"].includes(stored("areaCombineMode", "")) ? (stored("areaCombineMode", "") as Combine) : "replace");
const wandTolerance = () => number("wandTolerance", 32);
const wandContiguous = () => stored("wandContiguous", "1") === "1";
const fillTolerance = () => number("fillTolerance", 32);
const fillContiguous = () => stored("fillContiguous", "1") === "1";
const cutoutZigzag = () => stored("cutoutZigzag", "1") === "1";

/// Shift junta e Alt tira, em qualquer modo; senão vale o que está escolhido no painel.
function combineFor(m: Modifiers): Combine {
  return m.shift ? "add" : m.alt ? "subtract" : combineMode();
}

export function areaSelection(): AreaView | null {
  return selection;
}

// ---- Píxeis e seleção

function headersFor(shot: { image: ImageData; origin: Point }, extra: Record<string, string> = {}): Record<string, string> {
  return { w: String(shot.image.width), h: String(shot.image.height), ox: String(shot.origin.x), oy: String(shot.origin.y), ...extra };
}

/// Entrega ao núcleo os píxeis do documento como está (para a varinha e para levantar ou copiar a seleção).
async function sendPixels(): Promise<boolean> {
  const shot = await host.rendered();
  if (!shot) return false;
  await invoke("area_pixels", new Uint8Array(shot.image.data.buffer), { headers: headersFor(shot) });
  return true;
}

/// A seleção mudou no núcleo: guarda-a e prepara a forma pintada para o desenho.
async function adopt(view: AreaView | null): Promise<void> {
  if (!view) {
    selection = null;
  } else {
    let tint: HTMLCanvasElement | null = null;
    if (!view.fullRect) {
      const raw = await invoke<ArrayBuffer | number[]>("area_mask");
      const cover = raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw);
      tint = document.createElement("canvas");
      tint.width = view.width;
      tint.height = view.height;
      const image = new ImageData(view.width, view.height);
      for (let i = 0; i < cover.length; i++) {
        image.data.set([10, 132, 255, Math.round(cover[i] * 0.32)], i * 4);
      }
      tint.getContext("2d")!.putImageData(image, 0, 0);
    }
    selection = { ...view, tint };
  }
  refreshAreaPanel();
  host.redraw();
}

async function selectShape(kind: "rect" | "ellipse" | "all" | "clear", rect: Rect | null, combine: Combine): Promise<void> {
  try {
    await adopt(await invoke<AreaView | null>("area_select", { request: { kind, rect, combine } }));
  } catch (err) {
    host.showError(String(err));
  }
}

async function wand(p: Point, combine: Combine, extend: boolean): Promise<void> {
  const request = { kind: "wand", point: p, tolerance: wandTolerance(), contiguous: wandContiguous(), combine, extend };
  await adopt(await invoke<AreaView | null>("area_select", { request }));
}

/// Varinha a arrastar: um pedido de cada vez; o ponto mais recente fica à espera.
function wandExtend(p: Point, subtract: boolean): void {
  if (wandBusy) {
    wandQueued = { p, subtract };
    return;
  }
  wandBusy = true;
  wand(p, subtract ? "subtract" : "add", true)
    .catch((err) => host.showError(String(err)))
    .finally(() => {
      wandBusy = false;
      const next = wandQueued;
      wandQueued = null;
      if (next && start) wandExtend(next.p, next.subtract);
    });
}

export function clearAreaSelection(): void {
  if (selection || draft) {
    draft = null;
    void selectShape("clear", null, "replace");
  }
}

function inside(p: Point): boolean {
  return !!selection && p.x >= selection.x && p.y >= selection.y && p.x < selection.x + selection.width && p.y < selection.y + selection.height;
}

// ---- O que se faz à seleção

/// `erase`: apaga; `fill`: Reparo; `lift`: levanta como objeto (o sítio fica apagado); `duplicate`: uma cópia
/// como objeto. Devolve o objeto criado, se houver.
export async function areaAction(kind: "erase" | "fill" | "lift" | "duplicate"): Promise<string | null> {
  if (!selection) return null;
  try {
    if ((kind === "lift" || kind === "duplicate") && !(await sendPixels())) return null;
    const result = await invoke<EditorView>("area_action", { kind });
    selection = null;
    await host.applied(result);
    refreshAreaPanel();
    if ((kind === "lift" || kind === "duplicate") && result.created) host.selectObject(result.created);
    return result.created;
  } catch (err) {
    host.showError(String(err));
    return null;
  }
}

/// Copia os píxeis da seleção (PNG com transparência) para a área de transferência.
export async function copyAreaPixels(): Promise<void> {
  if (!selection) return;
  try {
    if (!(await sendPixels())) return;
    const raw = await invoke<ArrayBuffer | number[]>("area_copy");
    await host.copyPng(raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw));
  } catch (err) {
    host.showError(String(err));
  }
}

// ---- Gestos da ferramenta Selecionar

export async function areaPointerDown(p: Point, m: Modifiers): Promise<void> {
  const combine = combineFor(m);
  // arrastar de dentro da seleção levanta-a como objeto (e apaga o sítio de onde saiu)
  if (selection && combine === "replace" && inside(p) && areaMode() !== "wand") {
    await areaAction("lift");
    return;
  }
  start = p;
  if (areaMode() === "wand") {
    lastWandPixel = `${Math.floor(p.x)},${Math.floor(p.y)}`;
    try {
      // os píxeis ficam guardados durante o gesto: arrastar vai apanhando mais zonas sem voltar a desenhar
      if (await sendPixels()) await wand(p, combine, false);
    } catch (err) {
      host.showError(String(err));
    }
    return;
  }
  draft = { rect: { x: p.x, y: p.y, width: 0, height: 0 }, combine };
}

export function areaPointerMove(p: Point, m: Modifiers): void {
  if (!start) return;
  if (areaMode() === "wand") {
    const pixel = `${Math.floor(p.x)},${Math.floor(p.y)}`;
    if (pixel === lastWandPixel) return;
    lastWandPixel = pixel;
    wandExtend(p, combineFor(m) === "subtract");
    return;
  }
  if (!draft) return;
  const w = p.x - start.x, h = p.y - start.y;
  draft.rect = { x: Math.min(start.x, start.x + w), y: Math.min(start.y, start.y + h), width: Math.abs(w), height: Math.abs(h) };
  host.redraw();
}

export async function areaPointerUp(): Promise<void> {
  const finished = draft;
  start = null;
  draft = null;
  wandQueued = null;
  if (!finished) return;
  if (finished.rect.width >= 2 && finished.rect.height >= 2) await selectShape(areaMode() === "ellipse" ? "ellipse" : "rect", finished.rect, finished.combine);
  else if (finished.combine === "replace") await selectShape("clear", null, "replace");
  else host.redraw();
}

// ---- Pintar

/// Pintar: clicar num «Pintado» que já existe seleciona-o (Alt pinta por cima); senão a zona de cor parecida com a
/// do ponto passa a ser a cor da ferramenta. Devolve o objeto criado, ou `null`.
export async function paintAt(p: Point, alt: boolean): Promise<string | null> {
  if (!alt) {
    const existing = await host.paintedAt(p);
    if (existing) {
      host.selectObject(existing);
      return null;
    }
  }
  try {
    const shot = await host.rendered();
    if (!shot) return null;
    const headers = headersFor(shot, {
      x: String(p.x),
      y: String(p.y),
      tolerance: String(Math.round(fillTolerance())),
      contiguous: fillContiguous() ? "1" : "0",
      style: encodeURIComponent(JSON.stringify(host.style("fill"))),
    });
    const result = await invoke<EditorView>("paint_fill", new Uint8Array(shot.image.data.buffer), { headers });
    await host.applied(result);
    return result.created;
  } catch (err) {
    host.showError(String(err));
    return null;
  }
}

// ---- Cortar faixa

export function cutPointerDown(p: Point): void {
  start = p;
  band = null;
}

/// Arrastar na vertical marca uma faixa de lado a lado; na horizontal, de cima a baixo.
export function cutPointerMove(p: Point): void {
  const area = host.area();
  if (!start || !area) return;
  const horizontal = Math.abs(p.y - start.y) >= Math.abs(p.x - start.x);
  band = horizontal
    ? { horizontal, rect: { x: area.x, y: Math.min(start.y, p.y), width: area.width, height: Math.abs(p.y - start.y) } }
    : { horizontal, rect: { x: Math.min(start.x, p.x), y: area.y, width: Math.abs(p.x - start.x), height: area.height } };
  host.redraw();
}

/// Ao largar, a faixa desaparece e as duas partes juntam-se; o resultado fica achatado numa só imagem. Tudo num
/// só passo de desfazer. Devolve `true` se cortou.
export async function cutPointerUp(): Promise<boolean> {
  const cut = band;
  start = null;
  band = null;
  host.redraw();
  if (!cut || (cut.horizontal ? cut.rect.height : cut.rect.width) < 2) return false;
  return cutOut(cut.rect, cut.horizontal);
}

export async function cutOut(rect: Rect, horizontal: boolean): Promise<boolean> {
  try {
    const shot = await host.rendered();
    if (!shot) return false;
    const headers = headersFor(shot, {
      start: String(horizontal ? rect.y : rect.x),
      end: String(horizontal ? rect.y + rect.height : rect.x + rect.width),
      horizontal: horizontal ? "1" : "0",
      zigzag: cutoutZigzag() ? "1" : "0",
      style: encodeURIComponent(JSON.stringify(host.style("cutout"))),
    });
    await host.applied(await invoke<EditorView>("cut_out", new Uint8Array(shot.image.data.buffer), { headers }));
    // o resultado do corte passa a ser uma imagem única, sem peças soltas
    const flat = await invoke<EditorView>("flatten", await host.renderedPng());
    await host.applied(flat);
    if (flat.created) host.selectObject(flat.created);
    return true;
  } catch (err) {
    host.showError(String(err));
    return false;
  }
}

// ---- Desenho por cima do documento

/// A seleção (pintada de azul, com a caixa tracejada), a forma que se está a arrastar e a faixa a cortar.
export function drawAreaOverlay(ctx: CanvasRenderingContext2D, area: Rect, scale: number): void {
  if (!selection && !draft && !band) return;
  const px = (window.devicePixelRatio || 1) / scale;
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, -area.x * scale, -area.y * scale);
  ctx.lineWidth = px;
  ctx.strokeStyle = "#0A84FF";
  ctx.setLineDash([4 * px, 3 * px]);
  if (selection) {
    if (selection.tint) {
      ctx.imageSmoothingEnabled = false;
      ctx.drawImage(selection.tint, selection.x, selection.y, selection.width, selection.height);
    } else {
      ctx.fillStyle = "rgba(10, 132, 255, 0.16)";
      ctx.fillRect(selection.x, selection.y, selection.width, selection.height);
    }
    ctx.strokeRect(selection.x, selection.y, selection.width, selection.height);
  }
  if (draft) {
    const r = draft.rect;
    ctx.beginPath();
    if (areaMode() === "ellipse") ctx.ellipse(r.x + r.width / 2, r.y + r.height / 2, r.width / 2, r.height / 2, 0, 0, Math.PI * 2);
    else ctx.rect(r.x, r.y, r.width, r.height);
    ctx.fillStyle = "rgba(10, 132, 255, 0.12)";
    ctx.fill();
    ctx.stroke();
  }
  if (band) {
    ctx.fillStyle = "rgba(255, 59, 48, 0.28)";
    ctx.strokeStyle = "#FF3B30";
    ctx.fillRect(band.rect.x, band.rect.y, band.rect.width, band.rect.height);
    ctx.strokeRect(band.rect.x, band.rect.y, band.rect.width, band.rect.height);
  }
  ctx.restore();
}

// ---- Painéis

export function refreshAreaPanel(): void {
  for (const b of $("area-mode").querySelectorAll<HTMLElement>("button")) b.setAttribute("aria-pressed", String(b.dataset.mode === areaMode()));
  for (const b of $("area-combine").querySelectorAll<HTMLElement>("button")) b.setAttribute("aria-pressed", String(b.dataset.combine === combineMode()));
  const isWand = areaMode() === "wand";
  $("area-wand").hidden = !isWand;
  $<HTMLInputElement>("area-tolerance").value = String(Math.min(128, wandTolerance()));
  $("area-tolerance-value").textContent = String(Math.round(wandTolerance()));
  $<HTMLInputElement>("area-contiguous").checked = wandContiguous();
  $("area-hint").textContent = isWand
    ? L("Clique numa cor para selecionar os píxeis parecidos; arraste para ir apanhando mais zonas. Shift junta, Alt tira.")
    : L("Arraste para selecionar (Shift junta, Alt tira). Depois: arraste de dentro para a mover como objeto, ou use os botões. Esc limpa.");
  $("area-actions").hidden = !selection;
  if (selection) $("area-size").textContent = L("%d × %d px", selection.width, selection.height);

  $<HTMLInputElement>("paint-tolerance").value = String(Math.min(128, fillTolerance()));
  $("paint-tolerance-value").textContent = String(Math.round(fillTolerance()));
  $<HTMLInputElement>("paint-contiguous").checked = fillContiguous();
  $<HTMLInputElement>("cutout-zigzag").checked = cutoutZigzag();
}

export function initAreaTools(h: AreaHost): void {
  host = h;
  const set = (key: string, value: string) => {
    localStorage.setItem(key, value);
    refreshAreaPanel();
    host.redraw();
  };
  for (const b of $("area-mode").querySelectorAll<HTMLElement>("button")) b.addEventListener("click", () => set("areaMode", b.dataset.mode!));
  for (const b of $("area-combine").querySelectorAll<HTMLElement>("button")) b.addEventListener("click", () => set("areaCombineMode", b.dataset.combine!));
  $("area-tolerance").addEventListener("input", () => set("wandTolerance", $<HTMLInputElement>("area-tolerance").value));
  $("area-contiguous").addEventListener("change", () => set("wandContiguous", $<HTMLInputElement>("area-contiguous").checked ? "1" : "0"));
  $("paint-tolerance").addEventListener("input", () => set("fillTolerance", $<HTMLInputElement>("paint-tolerance").value));
  $("paint-contiguous").addEventListener("change", () => set("fillContiguous", $<HTMLInputElement>("paint-contiguous").checked ? "1" : "0"));
  $("cutout-zigzag").addEventListener("change", () => set("cutoutZigzag", $<HTMLInputElement>("cutout-zigzag").checked ? "1" : "0"));
  $("area-lift").addEventListener("click", () => void areaAction("lift"));
  $("area-duplicate").addEventListener("click", () => void areaAction("duplicate"));
  $("area-copy").addEventListener("click", () => void copyAreaPixels());
  $("area-erase").addEventListener("click", () => void areaAction("erase"));
  $("area-fill").addEventListener("click", () => void areaAction("fill"));
  refreshAreaPanel();
}
