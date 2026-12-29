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
  style(tool: "fill"): Style;
  redraw(): void;
  showError(message: string): void;
  copyPng(png: Uint8Array): Promise<void>;
  /// Um corte acabou: nada selecionado, de volta a Mover.
  cutDone(): void;
  /// A distância (em píxeis do documento) a que se agarra um lado da faixa.
  reach(): number;
  setCursor(cursor: string): void;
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

/// `auto`: a direção vem do arrasto e a faixa corta-se ao largar. Com a direção escolhida no painel a faixa fica à
/// vista, acerta-se (a arrastar ou com os números) e só se corta com o botão ou Enter.
export type CutDirection = "auto" | "horizontal" | "vertical";

export const cutDirection = (): CutDirection => (["horizontal", "vertical"].includes(stored("cutDirection", "auto")) ? (stored("cutDirection", "auto") as CutDirection) : "auto");

/// O que se está a arrastar da faixa já marcada: um dos lados, ou ela toda (`offset`: do início dela ao rato).
let grab: { part: "start" | "end" | "move"; offset: number } | null = null;
/// A faixa que havia antes de se começar a desenhar outra (um clique solto não a perde).
let previousBand: { rect: Rect; horizontal: boolean } | null = null;
let cutting = false;

/// O início e o fim da faixa, a contar do princípio da área (do topo, ou da esquerda), e o comprimento da área.
function bandSpan(area: Rect): { from: number; to: number; length: number } | null {
  if (!band) return null;
  return band.horizontal
    ? { from: band.rect.y - area.y, to: band.rect.y + band.rect.height - area.y, length: area.height }
    : { from: band.rect.x - area.x, to: band.rect.x + band.rect.width - area.x, length: area.width };
}

/// Marca a faixa `from…to` (a contar do princípio da área), em píxeis inteiros e sem tocar nas bordas.
function setBand(horizontal: boolean, from: number, to: number): void {
  const area = host.area();
  if (!area) return;
  const length = horizontal ? area.height : area.width;
  if (length < 4) {
    band = null;
    return;
  }
  const a = Math.min(Math.max(Math.round(Math.min(from, to)), 1), length - 2);
  const b = Math.min(Math.max(Math.round(Math.max(from, to)), a + 1), length - 1);
  band = horizontal
    ? { horizontal, rect: { x: area.x, y: area.y + a, width: area.width, height: b - a } }
    : { horizontal, rect: { x: area.x + a, y: area.y, width: b - a, height: area.height } };
}

/// Que parte da faixa marcada está debaixo do ponto.
function bandPartAt(p: Point): typeof grab {
  const area = host.area();
  const span = area && bandSpan(area);
  if (!area || !span || !band) return null;
  const at = band.horizontal ? p.y - area.y : p.x - area.x;
  const reach = host.reach();
  // os lados agarram-se de fora até `reach`; por dentro, no máximo um quarto da faixa, para sobrar sempre meio por onde
  // a mover (mesmo fina, ou vista em ponto pequeno)
  const inner = Math.min(reach, (span.to - span.from) / 4);
  if (at >= span.from - reach && at <= span.from + inner) return { part: "start", offset: 0 };
  if (at >= span.to - inner && at <= span.to + reach) return { part: "end", offset: 0 };
  return at > span.from && at < span.to ? { part: "move", offset: at - span.from } : null;
}

export function cutPointerDown(p: Point): void {
  start = p;
  grab = cutDirection() === "auto" ? null : bandPartAt(p);
  previousBand = band;
  if (!grab) band = null;
}

/// Arrastar na vertical marca uma faixa de lado a lado; na horizontal, de cima a baixo (ou só na direção escolhida).
export function cutPointerMove(p: Point): void {
  const area = host.area();
  if (!area) return;
  const direction = cutDirection();
  if (!start) {
    const part = direction === "auto" ? null : bandPartAt(p);
    host.setCursor(!part ? "crosshair" : part.part === "move" ? "move" : direction === "horizontal" ? "ns-resize" : "ew-resize");
    return;
  }
  if (direction === "auto") {
    const horizontal = Math.abs(p.y - start.y) >= Math.abs(p.x - start.x);
    band = horizontal
      ? { horizontal, rect: { x: area.x, y: Math.min(start.y, p.y), width: area.width, height: Math.abs(p.y - start.y) } }
      : { horizontal, rect: { x: Math.min(start.x, p.x), y: area.y, width: Math.abs(p.x - start.x), height: area.height } };
  } else {
    const horizontal = direction === "horizontal";
    const at = horizontal ? p.y - area.y : p.x - area.x;
    const span = bandSpan(area);
    if (grab && span) {
      if (grab.part === "move") {
        const size = span.to - span.from;
        const from = Math.round(Math.min(Math.max(at - grab.offset, 1), span.length - 1 - size));
        setBand(horizontal, from, from + size);
      } else if (grab.part === "start") setBand(horizontal, Math.min(at, span.to - 1), span.to);
      else setBand(horizontal, span.from, Math.max(at, span.from + 1));
    } else {
      setBand(horizontal, horizontal ? start.y - area.y : start.x - area.x, at);
    }
    showBandNumbers();
  }
  host.redraw();
}

/// Ao largar, com a direção automática, a faixa desaparece e as duas partes juntam-se; o resultado fica achatado
/// numa só imagem, tudo num só passo de desfazer. Com a direção escolhida, a faixa fica marcada à espera de «Cortar».
/// Devolve `true` se cortou.
export async function cutPointerUp(): Promise<boolean> {
  const cut = band;
  const fixed = cutDirection() !== "auto";
  start = null;
  grab = null;
  if (fixed) {
    band = cut ?? previousBand;
    showBandNumbers();
    host.redraw();
    return false;
  }
  band = null;
  host.redraw();
  if (!cut || (cut.horizontal ? cut.rect.height : cut.rect.width) < 2) return false;
  return cutOut(cut.rect, cut.horizontal);
}

/// Corta a faixa marcada no painel (botão «Cortar faixa» ou Enter).
export async function cutMarkedBand(): Promise<boolean> {
  const cut = band;
  if (!cut || cutting || start || cutDirection() === "auto") return false;
  cutting = true;
  band = null;
  let done = false;
  try {
    done = await cutOut(cut.rect, cut.horizontal);
  } finally {
    cutting = false;
    // (se não se conseguiu cortar, a faixa volta a ficar marcada)
    if (!done) {
      band = cut;
      showBandNumbers();
      host.redraw();
    }
  }
  return done;
}

/// Os números do painel, conforme a faixa marcada.
function showBandNumbers(): void {
  const area = host.area();
  const span = area && bandSpan(area);
  $<HTMLButtonElement>("cut-apply").disabled = !span;
  if (!span) return;
  const put = (id: string, value: number, max: number) => {
    const el = $<HTMLInputElement>(id);
    el.max = String(max);
    if (document.activeElement !== el || start) el.value = String(value);
  };
  put("cut-start", span.from, span.length - 2);
  put("cut-size", span.to - span.from, span.length - 2);
}

/// O painel do Cortar faixa. Com a direção escolhida há sempre uma faixa marcada (a meio da imagem, para começar).
export function refreshCutPanel(active: boolean): void {
  const direction = cutDirection();
  // (ao arrancar, o painel é acertado antes de a ferramenta estar ligada ao editor)
  const area = active ? host.area() : null;
  if (!area) {
    band = null;
    start = null;
    grab = null;
    return;
  }
  for (const b of $("cut-direction").querySelectorAll<HTMLElement>("button")) b.setAttribute("aria-pressed", String(b.dataset.direction === direction));
  $("cut-band").hidden = direction === "auto";
  if (start) return;
  if (direction === "auto" || cutting) {
    band = null;
    return;
  }
  const horizontal = direction === "horizontal";
  const span = band?.horizontal === horizontal ? bandSpan(area) : null;
  const length = horizontal ? area.height : area.width;
  // (a área pode ter mudado, por exemplo ao desfazer: a faixa volta a caber nela)
  if (span && span.from < length - 2) setBand(horizontal, span.from, span.to);
  else setBand(horizontal, length * 0.4, length * 0.6);
  $("cut-size-label").textContent = horizontal ? L("Altura") : L("Largura");
  showBandNumbers();
}

export async function cutOut(rect: Rect, horizontal: boolean): Promise<boolean> {
  try {
    const shot = await host.rendered();
    if (!shot) return false;
    const headers = headersFor(shot, {
      start: String(horizontal ? rect.y : rect.x),
      end: String(horizontal ? rect.y + rect.height : rect.x + rect.width),
      horizontal: horizontal ? "1" : "0",
    });
    await host.applied(await invoke<EditorView>("cut_out", new Uint8Array(shot.image.data.buffer), { headers }));
    // o resultado do corte passa a ser uma imagem única, sem peças soltas nem marcas (nem sequer fica selecionada:
    // o tracejado da seleção parecia uma indicação do corte)
    await host.applied(await invoke<EditorView>("flatten", await host.renderedPng()));
    host.cutDone();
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
  for (const b of $("cut-direction").querySelectorAll<HTMLElement>("button")) {
    b.addEventListener("click", () => {
      localStorage.setItem("cutDirection", b.dataset.direction!);
      refreshCutPanel(true);
      host.redraw();
    });
  }
  const typed = (from: number, size: number) => {
    if (!band || !Number.isFinite(from) || !Number.isFinite(size)) return;
    setBand(band.horizontal, from, from + Math.max(1, size));
    host.redraw();
  };
  const value = (id: string) => $<HTMLInputElement>(id).valueAsNumber;
  for (const id of ["cut-start", "cut-size"]) {
    $(id).addEventListener("input", () => typed(value("cut-start"), value("cut-size")));
    // ao acabar de escrever, os campos mostram o que ficou mesmo marcado (dentro da imagem)
    $(id).addEventListener("change", () => {
      const area = host.area();
      const span = area && bandSpan(area);
      if (!span) return;
      $<HTMLInputElement>("cut-start").value = String(span.from);
      $<HTMLInputElement>("cut-size").value = String(span.to - span.from);
    });
    $(id).addEventListener("keydown", (e) => {
      if ((e as KeyboardEvent).key !== "Enter") return;
      e.preventDefault();
      e.stopPropagation();
      ($(id) as HTMLInputElement).blur();
      void cutMarkedBand();
    });
  }
  $("cut-apply").addEventListener("click", () => void cutMarkedBand());
  $("area-lift").addEventListener("click", () => void areaAction("lift"));
  $("area-duplicate").addEventListener("click", () => void areaAction("duplicate"));
  $("area-copy").addEventListener("click", () => void copyAreaPixels());
  $("area-erase").addEventListener("click", () => void areaAction("erase"));
  $("area-fill").addEventListener("click", () => void areaAction("fill"));
  refreshAreaPanel();
}
