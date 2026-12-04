// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Ferramenta «Tela»: a área de trabalho (alças para a aumentar ou diminuir, fundo, ajustar ao conteúdo) e a imagem
// (mover, redimensionar e rodar; os píxeis originais nunca mudam). Enter confirma: o que ficou fora da área
// desaparece de vez. Esc cancela tudo o que se fez desde que se entrou na ferramenta. Segue `CanvasView.swift`.

import { L } from "./i18n";
import { rotatePoint } from "./render";
import type { DocumentView, EditOp, Point, Rect } from "./types";

export interface CanvasHost {
  view(): DocumentView | null;
  /// Mostra como fica (enquanto se arrasta) sem gravar.
  preview(op: EditOp): void;
  commit(op: EditOp): Promise<unknown>;
  /// Quantos passos há para desfazer, e desfazer até voltar a esse número.
  depth(): number;
  undoTo(depth: number): Promise<void>;
  /// Volta à ferramenta Mover (sem confirmar outra vez).
  leave(): void;
  redraw(): void;
  /// Píxeis do ecrã em unidades do documento.
  screenToDoc(px: number): number;
}

export type CanvasTarget = "area" | "image";

type Drag =
  | { kind: "area"; handle: number; area: Rect }
  | { kind: "move"; start: Point; placement: Rect; rotation: number }
  | { kind: "resize"; handle: number; placement: Rect; rotation: number; keepAspect: boolean }
  | { kind: "rotate"; placement: Rect };

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let host: CanvasHost;
let target: CanvasTarget = "area";
let drag: Drag | null = null;
let pending: EditOp | null = null;
let moved = false;
let downAt: Point | null = null;
/// O número de passos para desfazer ao entrar na ferramenta (cancelar volta aqui).
let entryDepth = 0;
/// Corners da imagem mantêm a proporção (Shift inverte). Não fica lembrado entre sessões, como no Mac.
let keepImageAspect = true;
/// A visita está a ser cancelada (sair assim não confirma nada).
let cancelling = false;
/// A gravação do último gesto (cancelar e confirmar esperam por ela).
let committing: Promise<unknown> = Promise.resolve();

/// O número de passos para desfazer guardado ao entrar (para o autoteste).
export function canvasEntryDepth(): number {
  return entryDepth;
}

export function canvasTarget(): CanvasTarget {
  return target;
}

export function setCanvasTarget(next: CanvasTarget): void {
  target = next;
  refreshCanvasPanel();
  host.redraw();
}

// ---- Geometria

const center = (r: Rect): Point => ({ x: r.x + r.width / 2, y: r.y + r.height / 2 });

/// As 8 alças de um retângulo: cantos e meios dos lados, a começar em cima à esquerda, no sentido dos ponteiros.
export function handlesOf(r: Rect): Point[] {
  const mx = r.x + r.width / 2, my = r.y + r.height / 2, x1 = r.x + r.width, y1 = r.y + r.height;
  return [
    { x: r.x, y: r.y },
    { x: mx, y: r.y },
    { x: x1, y: r.y },
    { x: x1, y: my },
    { x: x1, y: y1 },
    { x: mx, y: y1 },
    { x: r.x, y: y1 },
    { x: r.x, y: my },
  ];
}

/// A área com a alça `handle` arrastada para `p`: o lado oposto fica fixo; 8 px no mínimo.
export function resizedArea(handle: number, p: Point, a: Rect): Rect {
  let x0 = a.x, y0 = a.y, x1 = a.x + a.width, y1 = a.y + a.height;
  if ([0, 6, 7].includes(handle)) x0 = Math.min(p.x, x1 - 8);
  if ([2, 3, 4].includes(handle)) x1 = Math.max(p.x, x0 + 8);
  if ([0, 1, 2].includes(handle)) y0 = Math.min(p.y, y1 - 8);
  if ([4, 5, 6].includes(handle)) y1 = Math.max(p.y, y0 + 8);
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
}

/// A imagem com a alça `handle` arrastada para `p` (coordenadas do documento). Os cantos mantêm a proporção com
/// `keepAspect`; os lados mudam só uma medida. Com rotação, a alça oposta fica no mesmo sítio do documento.
export function resizedImage(handle: number, p: Point, r: Rect, rotation: number, keepAspect: boolean): Rect {
  const c = center(r);
  const local = rotatePoint(p, c, -rotation);
  const sx = [2, 3, 4].includes(handle) ? 1 : [0, 6, 7].includes(handle) ? -1 : 0;
  const sy = [4, 5, 6].includes(handle) ? 1 : [0, 1, 2].includes(handle) ? -1 : 0;
  // o ponto que fica fixo: o canto (ou o meio do lado) oposto
  const fixed = { x: sx > 0 ? r.x : sx < 0 ? r.x + r.width : c.x, y: sy > 0 ? r.y : sy < 0 ? r.y + r.height : c.y };
  let w = r.width, h = r.height;
  if (sx !== 0 && sy !== 0 && keepAspect) {
    // o tamanho segue o rato projetado na diagonal
    const k = ((local.x - fixed.x) * sx * r.width + (local.y - fixed.y) * sy * r.height) / (r.width * r.width + r.height * r.height);
    w = Math.max(8, k * r.width);
    h = Math.max(8, w / (r.width / r.height));
  } else {
    if (sx !== 0) w = Math.max(8, (local.x - fixed.x) * sx);
    if (sy !== 0) h = Math.max(8, (local.y - fixed.y) * sy);
  }
  const next = { x: sx > 0 ? fixed.x : sx < 0 ? fixed.x - w : c.x - w / 2, y: sy > 0 ? fixed.y : sy < 0 ? fixed.y - h : c.y - h / 2, width: w, height: h };
  if (rotation === 0) return next;
  // o centro mudou: desloca para a alça fixa não sair do sítio no documento
  const before = rotatePoint(fixed, c, rotation);
  const after = rotatePoint(fixed, center(next), rotation);
  return { ...next, x: next.x + before.x - after.x, y: next.y + before.y - after.y };
}

/// Ângulo da imagem com o rato em `p`: a alça fica em cima a 0°. Encosta aos múltiplos de 15° (Alt liberta).
function rotationFor(c: Point, p: Point, free: boolean): number {
  let d = (Math.atan2(p.y - c.y, p.x - c.x) * 180) / Math.PI + 90;
  if (d > 180) d -= 360;
  const snapped = Math.round(d / 15) * 15;
  return !free && Math.abs(d - snapped) <= 3 ? snapped : d;
}

function insideRotated(p: Point, r: Rect, rotation: number): boolean {
  const l = rotatePoint(p, center(r), -rotation);
  return l.x >= r.x && l.y >= r.y && l.x <= r.x + r.width && l.y <= r.y + r.height;
}

function imageKnob(r: Rect, rotation: number): Point {
  return rotatePoint({ x: r.x + r.width / 2, y: r.y - host.screenToDoc(22) }, center(r), rotation);
}

function near(a: Point, b: Point, reach: number): boolean {
  return Math.abs(a.x - b.x) <= reach && Math.abs(a.y - b.y) <= reach;
}

// ---- Entrar, confirmar, cancelar

export function enterCanvas(): void {
  cancelling = false;
  entryDepth = host.depth();
  drag = null;
  refreshCanvasPanel();
}

/// Confirma a visita à Tela: se algo mudou, o que ficou fora da área desaparece de vez (um passo de desfazer próprio).
export async function confirmCanvas(): Promise<void> {
  if (cancelling) return;
  await committing;
  if (host.depth() !== entryDepth) await host.commit({ op: "confirmCanvas" });
  entryDepth = host.depth();
}

/// Cancela: desfaz tudo o que se fez desde que se entrou na ferramenta e volta a Mover.
export async function cancelCanvas(): Promise<void> {
  cancelling = true;
  // (um gesto acabado de largar pode ainda estar a ser gravado: espera-se por ele antes de desfazer)
  await committing;
  await host.undoTo(entryDepth);
  host.leave();
}

// ---- Gestos

export function canvasPointerDown(p: Point, shift: boolean): void {
  const view = host.view();
  if (!view) return;
  const reach = host.screenToDoc(9);
  downAt = p;
  moved = false;
  pending = null;
  const placement = view.imagePlacement, rotation = view.imageRotation;
  const inArea = p.x >= view.area.x - reach && p.y >= view.area.y - reach && p.x <= view.area.x + view.area.width + reach && p.y <= view.area.y + view.area.height + reach;
  if (target === "area") {
    const handle = handlesOf(view.area).findIndex((h) => near(h, p, reach));
    if (handle >= 0) drag = { kind: "area", handle, area: view.area };
    else if (insideRotated(p, placement, rotation)) {
      // um clique na imagem passa a tratar da imagem, e já a arrasta
      setCanvasTarget("image");
      drag = { kind: "move", start: p, placement, rotation };
    } else if (!inArea) host.leave(); // clicar fora confirma
    return;
  }
  if (near(imageKnob(placement, rotation), p, host.screenToDoc(8))) {
    drag = { kind: "rotate", placement };
    return;
  }
  const handles = handlesOf(placement).map((h) => rotatePoint(h, center(placement), rotation));
  const handle = handles.findIndex((h) => near(h, p, reach));
  if (handle >= 0) drag = { kind: "resize", handle, placement, rotation, keepAspect: keepImageAspect !== shift };
  else if (insideRotated(p, placement, rotation)) drag = { kind: "move", start: p, placement, rotation };
  else if (inArea) setCanvasTarget("area");
  else host.leave();
}

function opFor(d: Drag, p: Point, alt: boolean): EditOp {
  if (d.kind === "area") return { op: "setArea", rect: resizedArea(d.handle, p, d.area) };
  if (d.kind === "move") return { op: "setImageFrame", rect: { ...d.placement, x: d.placement.x + p.x - d.start.x, y: d.placement.y + p.y - d.start.y }, rotation: d.rotation };
  if (d.kind === "resize") return { op: "setImageFrame", rect: resizedImage(d.handle, p, d.placement, d.rotation, d.keepAspect), rotation: d.rotation };
  return { op: "setImageFrame", rect: d.placement, rotation: rotationFor(center(d.placement), p, alt) };
}

export function canvasPointerMove(p: Point, alt: boolean): void {
  if (!drag || !downAt) return;
  // menos de 3 píxeis do ecrã conta como clique
  if (!moved && Math.hypot(p.x - downAt.x, p.y - downAt.y) < host.screenToDoc(3)) return;
  moved = true;
  pending = opFor(drag, p, alt);
  host.preview(pending);
}

export async function canvasPointerUp(): Promise<void> {
  const op = moved ? pending : null;
  drag = null;
  pending = null;
  downAt = null;
  if (op) {
    committing = host.commit(op);
    await committing;
  }
  refreshCanvasPanel();
}

/// Há um gesto da Tela a decorrer (a vista fica parada debaixo do rato).
export function canvasDragging(): boolean {
  return drag !== null && moved;
}

// ---- Desenho por cima do documento

/// Escurece o que fica fora da área e desenha o contorno e as alças: as da área (azul) ou as da imagem (laranja).
export function drawCanvasOverlay(ctx: CanvasRenderingContext2D, view: DocumentView, shown: Rect, scale: number): void {
  const px = (window.devicePixelRatio || 1) / scale;
  const a = view.area;
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, -shown.x * scale, -shown.y * scale);
  ctx.fillStyle = "rgba(0, 0, 0, 0.4)";
  ctx.beginPath();
  ctx.rect(shown.x, shown.y, shown.width, shown.height);
  ctx.rect(a.x, a.y, a.width, a.height);
  ctx.fill("evenodd");
  ctx.lineWidth = 1.5 * px;
  ctx.strokeStyle = "#0A84FF";
  ctx.strokeRect(a.x, a.y, a.width, a.height);
  ctx.fillStyle = "#FFFFFF";
  const half = 5 * px;
  const square = (h: Point) => {
    ctx.fillRect(h.x - half, h.y - half, half * 2, half * 2);
    ctx.strokeRect(h.x - half, h.y - half, half * 2, half * 2);
  };
  if (target === "area") {
    handlesOf(a).forEach(square);
  } else {
    const r = view.imagePlacement, rotation = view.imageRotation, c = center(r);
    ctx.strokeStyle = "#FF9500";
    ctx.beginPath();
    const corners = [0, 2, 4, 6].map((i) => rotatePoint(handlesOf(r)[i], c, rotation));
    corners.forEach((q, i) => (i === 0 ? ctx.moveTo(q.x, q.y) : ctx.lineTo(q.x, q.y)));
    ctx.closePath();
    ctx.stroke();
    handlesOf(r).map((h) => rotatePoint(h, c, rotation)).forEach(square);
    const knob = imageKnob(r, rotation);
    const top = rotatePoint({ x: r.x + r.width / 2, y: r.y }, c, rotation);
    ctx.lineWidth = px;
    ctx.beginPath();
    ctx.moveTo(top.x, top.y);
    ctx.lineTo(knob.x, knob.y);
    ctx.stroke();
    ctx.lineWidth = 1.5 * px;
    ctx.beginPath();
    ctx.arc(knob.x, knob.y, 5.5 * px, 0, Math.PI * 2);
    ctx.fill();
    ctx.stroke();
  }
  ctx.restore();
}

/// O que se mostra com a Tela ativa: a área, a imagem e os objetos, com margem para se poder arrastar para fora.
export function canvasShownRect(view: DocumentView): Rect {
  let x0 = Math.min(view.area.x, view.imageRect.x), y0 = Math.min(view.area.y, view.imageRect.y);
  let x1 = Math.max(view.area.x + view.area.width, view.imageRect.x + view.imageRect.width);
  let y1 = Math.max(view.area.y + view.area.height, view.imageRect.y + view.imageRect.height);
  for (const item of view.items) {
    if (!item.annotation.visible) continue;
    const b = item.worldBounds;
    x0 = Math.min(x0, b.x - 10);
    y0 = Math.min(y0, b.y - 10);
    x1 = Math.max(x1, b.x + b.width + 10);
    y1 = Math.max(y1, b.y + b.height + 10);
  }
  const margin = Math.round(Math.max(80, 0.2 * Math.max(x1 - x0, y1 - y0)));
  return { x: Math.floor(x0) - margin, y: Math.floor(y0) - margin, width: Math.ceil(x1 - x0) + 2 * margin, height: Math.ceil(y1 - y0) + 2 * margin };
}

// ---- Painel

const numberOf = (id: string) => Number($<HTMLInputElement>(id).value);

function setValue(id: string, value: number, decimals = 0): void {
  const input = $<HTMLInputElement>(id);
  if (document.activeElement !== input) input.value = String(Math.round(value * 10 ** decimals) / 10 ** decimals);
}

/// Põe o painel em dia com o documento. `tela`: a ferramenta Tela está ativa (senão só aparece a área de trabalho).
export function refreshCanvasPanel(tela = true): void {
  const view = host?.view();
  if (!view) return;
  $("canvas-target").hidden = !tela;
  for (const b of $("canvas-target").querySelectorAll<HTMLElement>("button")) b.setAttribute("aria-pressed", String(b.dataset.target === target));
  const showImage = tela && target === "image";
  $("canvas-area").hidden = showImage;
  $("canvas-image").hidden = !showImage;

  setValue("canvas-width", view.area.width);
  setValue("canvas-height", view.area.height);
  $<HTMLInputElement>("canvas-transparent").checked = view.document.transparentBackground;
  const color = $<HTMLInputElement>("canvas-background");
  color.value = /^#[0-9a-fA-F]{6}/.test(view.document.backgroundHex) ? view.document.backgroundHex.slice(0, 7).toLowerCase() : "#ffffff";
  color.disabled = view.document.transparentBackground;
  $<HTMLInputElement>("canvas-auto").checked = view.document.autoExpand;
  $<HTMLButtonElement>("canvas-fit").disabled = view.document.autoExpand;
  $<HTMLButtonElement>("canvas-reset").disabled = !view.hasWorkArea;

  const p = view.imagePlacement;
  setValue("image-width", p.width);
  setValue("image-height", p.height);
  $<HTMLInputElement>("image-keep").checked = keepImageAspect;
  setValue("image-scale", (p.width / Math.max(1, view.naturalImage.width)) * 100);
  setValue("image-rotation", view.imageRotation, 1);
  $<HTMLButtonElement>("image-straighten").disabled = view.imageRotation === 0;
  $<HTMLButtonElement>("image-reset").disabled = !view.hasImageFrame;
}

export function initCanvasTool(h: CanvasHost): void {
  host = h;
  const run = (op: EditOp) => void host.commit(op).then(() => refreshCanvasPanel());
  for (const b of $("canvas-target").querySelectorAll<HTMLElement>("button")) b.addEventListener("click", () => setCanvasTarget(b.dataset.target as CanvasTarget));

  // área de trabalho: escrever o tamanho mantém o canto de cima à esquerda
  const areaSize = () => {
    const view = host.view();
    if (!view) return;
    const w = numberOf("canvas-width") || view.area.width, hgt = numberOf("canvas-height") || view.area.height;
    run({ op: "setArea", rect: { x: view.area.x, y: view.area.y, width: Math.max(8, w), height: Math.max(8, hgt) } });
  };
  $("canvas-width").addEventListener("change", areaSize);
  $("canvas-height").addEventListener("change", areaSize);
  $("canvas-transparent").addEventListener("change", () => run({ op: "setTransparentBackground", on: $<HTMLInputElement>("canvas-transparent").checked }));
  $("canvas-background").addEventListener("change", () => run({ op: "setBackground", hex: $<HTMLInputElement>("canvas-background").value.toUpperCase() }));
  $("canvas-auto").addEventListener("change", () => run({ op: "setAutoExpand", on: $<HTMLInputElement>("canvas-auto").checked }));
  $("canvas-fit").addEventListener("click", () => run({ op: "fitArea" }));
  $("canvas-reset").addEventListener("click", () => run({ op: "resetArea" }));

  // imagem: o canto de cima à esquerda fica no sítio
  const frame = (width: number, height: number, rotation?: number) => {
    const view = host.view();
    if (!view) return;
    const p = view.imagePlacement;
    run({ op: "setImageFrame", rect: { x: p.x, y: p.y, width: Math.max(8, Math.round(width)), height: Math.max(8, Math.round(height)) }, rotation: rotation ?? view.imageRotation });
  };
  const ratio = () => {
    const n = host.view()!.naturalImage;
    return n.width / Math.max(1, n.height);
  };
  $("image-width").addEventListener("change", () => {
    const view = host.view();
    if (view) frame(numberOf("image-width"), keepImageAspect ? numberOf("image-width") / ratio() : view.imagePlacement.height);
  });
  $("image-height").addEventListener("change", () => {
    const view = host.view();
    if (view) frame(keepImageAspect ? numberOf("image-height") * ratio() : view.imagePlacement.width, numberOf("image-height"));
  });
  $("image-keep").addEventListener("change", () => (keepImageAspect = $<HTMLInputElement>("image-keep").checked));
  const scaleTo = (percent: number) => {
    const view = host.view();
    if (!view) return;
    const k = Math.max(1, percent) / 100;
    frame(view.naturalImage.width * k, view.naturalImage.height * k);
  };
  $("image-scale").addEventListener("change", () => scaleTo(numberOf("image-scale")));
  for (const b of $("image-scales").querySelectorAll<HTMLElement>("button")) b.addEventListener("click", () => scaleTo(Number(b.dataset.scale)));
  const rotateTo = (degrees: number) => {
    const view = host.view();
    if (view) frame(view.imagePlacement.width, view.imagePlacement.height, degrees);
  };
  $("image-rotation").addEventListener("change", () => rotateTo(numberOf("image-rotation")));
  $("image-left").addEventListener("click", () => rotateTo(host.view()!.imageRotation - 90));
  $("image-right").addEventListener("click", () => rotateTo(host.view()!.imageRotation + 90));
  $("image-straighten").addEventListener("click", () => rotateTo(0));
  $("image-reset").addEventListener("click", () => run({ op: "resetImage" }));
}

/// Texto do subtítulo do painel com a Tela ativa.
export function canvasSubtitle(): string {
  return L("Área de trabalho");
}
