// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// A janela de seleção: uma por ecrã, por cima da imagem congelada desse ecrã. Arrasta-se uma área, ou aceita-se
// a janela sugerida debaixo do rato; a área ajusta-se pelas alças e confirma-se com Enter. Esc cancela.
// As medidas seguem o seletor do Mac (RegionSelector.swift).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { initLanguage } from "./i18n";
import { applyIcons } from "./icons";
import { initTooltips } from "./tooltip";

interface Box {
  x: number;
  y: number;
  width: number;
  height: number;
}

interface WindowBox extends Box {
  id: number;
  title: string;
}

/// O que se propõe capturar debaixo do rato: uma janela inteira ou um elemento dentro dela.
interface Suggestion extends Box {
  kind: "window" | "element";
  id: number | null;
  title: string;
}

interface OverlayInfo {
  index: number;
  width: number;
  height: number;
  scale: number;
  /// A zona útil do ecrã (sem a Dock nem a barra de menus), em píxeis físicos.
  area: { x: number; y: number; width: number; height: number };
  focus: boolean;
  windows: WindowBox[];
  script: string | null;
}

type Mode =
  | { kind: "idle" }
  | { kind: "draw"; anchor: { x: number; y: number }; moved: boolean }
  | { kind: "move"; dx: number; dy: number }
  | { kind: "resize"; handle: number };

const ACCENT = "#2563eb";
/// Menos do que isto (em pontos) entre carregar e largar conta como clique.
const CLICK_SIZE = 4;
const MIN_SIZE = 2;
const HANDLE = 8;
const HANDLE_REACH = 10;
const EDGE_REACH = 6;
const LOUPE = 132;
const LOUPE_PIXELS = 11;

const shot = document.getElementById("shot") as HTMLCanvasElement;
const ui = document.getElementById("ui") as HTMLCanvasElement;
const bar = document.getElementById("bar") as HTMLElement;

let info: OverlayInfo;
/// Píxeis da imagem por ponto da janela.
let k = 1;
/// Janelas em pontos desta janela, da frente para trás.
let windows: WindowBox[] = [];
let selection: Box | null = null;
let suggestion: Suggestion | null = null;
/// A seleção é esta janela inteira: ao confirmar, captura-se sozinha (qualquer ajuste à seleção desfaz isto).
let picked: number | null = null;
/// Pedido de elemento mais recente (as respostas antigas são ignoradas).
let elementQuery = 0;
let mode: Mode = { kind: "idle" };
let mouse = { x: 0, y: 0 };
let done = false;

const viewW = () => window.innerWidth;
const viewH = () => window.innerHeight;
const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

function normalized(a: { x: number; y: number }, b: { x: number; y: number }): Box {
  const x0 = clamp(Math.min(a.x, b.x), 0, viewW());
  const y0 = clamp(Math.min(a.y, b.y), 0, viewH());
  const x1 = clamp(Math.max(a.x, b.x), 0, viewW());
  const y1 = clamp(Math.max(a.y, b.y), 0, viewH());
  return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
}

/// As 8 alças: cantos e meios dos lados, a começar em cima à esquerda, no sentido dos ponteiros do relógio.
function handles(b: Box): { x: number; y: number }[] {
  const mx = b.x + b.width / 2;
  const my = b.y + b.height / 2;
  const r = b.x + b.width;
  const btm = b.y + b.height;
  return [
    { x: b.x, y: b.y },
    { x: mx, y: b.y },
    { x: r, y: b.y },
    { x: r, y: my },
    { x: r, y: btm },
    { x: mx, y: btm },
    { x: b.x, y: btm },
    { x: b.x, y: my },
  ];
}

/// A alça (ou o lado) debaixo do ponto: 0–7 como em `handles`, ou −1.
function handleAt(b: Box, p: { x: number; y: number }): number {
  const hs = handles(b);
  for (let i = 0; i < hs.length; i++) {
    if (Math.abs(p.x - hs[i].x) <= HANDLE_REACH && Math.abs(p.y - hs[i].y) <= HANDLE_REACH) return i;
  }
  const inX = p.x >= b.x - EDGE_REACH && p.x <= b.x + b.width + EDGE_REACH;
  const inY = p.y >= b.y - EDGE_REACH && p.y <= b.y + b.height + EDGE_REACH;
  if (inX && Math.abs(p.y - b.y) <= EDGE_REACH) return 1;
  if (inX && Math.abs(p.y - (b.y + b.height)) <= EDGE_REACH) return 5;
  if (inY && Math.abs(p.x - b.x) <= EDGE_REACH) return 7;
  if (inY && Math.abs(p.x - (b.x + b.width)) <= EDGE_REACH) return 3;
  return -1;
}

function inside(b: Box, p: { x: number; y: number }): boolean {
  return p.x >= b.x && p.y >= b.y && p.x <= b.x + b.width && p.y <= b.y + b.height;
}

/// A janela mais à frente debaixo do ponto (pelo menos 40×40, como no Mac).
function windowAt(p: { x: number; y: number }): WindowBox | null {
  return windows.find((w) => w.width >= 40 && w.height >= 40 && inside(w, p)) ?? null;
}

function resized(b: Box, handle: number, p: { x: number; y: number }): Box {
  let x0 = b.x;
  let y0 = b.y;
  let x1 = b.x + b.width;
  let y1 = b.y + b.height;
  if ([0, 6, 7].includes(handle)) x0 = p.x;
  if ([2, 3, 4].includes(handle)) x1 = p.x;
  if ([0, 1, 2].includes(handle)) y0 = p.y;
  if ([4, 5, 6].includes(handle)) y1 = p.y;
  return normalized({ x: x0, y: y0 }, { x: x1, y: y1 });
}

function cursorFor(p: { x: number; y: number }): string {
  if (!selection || mode.kind !== "idle") return "crosshair";
  const h = handleAt(selection, p);
  if (h === 1 || h === 5) return "ns-resize";
  if (h === 3 || h === 7) return "ew-resize";
  if (h >= 0) return "crosshair";
  return inside(selection, p) ? "grab" : "crosshair";
}

// ---- Desenho

function pill(ctx: CanvasRenderingContext2D, text: string, x: number, y: number, fill: string, font: string, padX: number, padY: number): void {
  ctx.font = font;
  const w = ctx.measureText(text).width + padX * 2;
  const size = parseFloat(font.match(/(\d+(\.\d+)?)px/)?.[1] ?? "11");
  const h = size * 1.25 + padY * 2;
  const px = clamp(x, 2, Math.max(2, viewW() - w - 2));
  ctx.fillStyle = fill;
  ctx.beginPath();
  ctx.roundRect(px, y, w, h, 4);
  ctx.fill();
  ctx.fillStyle = "#fff";
  ctx.textBaseline = "middle";
  ctx.fillText(text, px + padX, y + h / 2 + 0.5);
}

const pixels = (points: number) => Math.round(points * k);

function draw(): void {
  const ctx = ui.getContext("2d")!;
  ctx.setTransform(k, 0, 0, k, 0, 0);
  ctx.clearRect(0, 0, viewW(), viewH());

  // escurece tudo menos a seleção (ou, sem ela, a janela sugerida)
  const hole: Box | null = selection ?? suggestion;
  ctx.fillStyle = "rgba(0, 0, 0, 0.35)";
  ctx.beginPath();
  ctx.rect(0, 0, viewW(), viewH());
  if (hole) ctx.rect(hole.x, hole.y, hole.width, hole.height);
  ctx.fill("evenodd");

  if (selection) {
    ctx.strokeStyle = "#fff";
    ctx.lineWidth = 1;
    ctx.strokeRect(selection.x + 0.5, selection.y + 0.5, Math.max(0, selection.width - 1), Math.max(0, selection.height - 1));
    if (mode.kind === "idle") {
      for (const h of handles(selection)) {
        ctx.fillStyle = "#fff";
        ctx.fillRect(h.x - HANDLE / 2, h.y - HANDLE / 2, HANDLE, HANDLE);
        ctx.strokeStyle = "rgba(0, 0, 0, 0.5)";
        ctx.strokeRect(h.x - HANDLE / 2, h.y - HANDLE / 2, HANDLE, HANDLE);
      }
    }
    const label = `${pixels(selection.width)} × ${pixels(selection.height)}`;
    pill(ctx, label, selection.x, Math.max(2, selection.y - 11 * 1.25 - 4 - 8), "rgba(0, 0, 0, 0.7)", '500 11px "Segoe UI Variable", "Segoe UI", system-ui, sans-serif', 6, 2);
  } else if (suggestion) {
    ctx.strokeStyle = ACCENT;
    ctx.beginPath();
    if (suggestion.kind === "element") {
      // um elemento: linha tracejada fina
      ctx.lineWidth = 2;
      ctx.setLineDash([6, 4]);
      ctx.rect(suggestion.x + 1, suggestion.y + 1, Math.max(0, suggestion.width - 2), Math.max(0, suggestion.height - 2));
    } else {
      ctx.lineWidth = 3;
      ctx.roundRect(suggestion.x + 1.5, suggestion.y + 1.5, Math.max(0, suggestion.width - 3), Math.max(0, suggestion.height - 3), 8);
    }
    ctx.stroke();
    ctx.setLineDash([]);
    const size = `${pixels(suggestion.width)} × ${pixels(suggestion.height)}  ·  Enter`;
    const title = suggestion.title.length > 60 ? `${suggestion.title.slice(0, 59)}…` : suggestion.title;
    const label = title ? `${title}  ${size}` : size;
    const above = suggestion.y - 22 - 4;
    pill(ctx, label, suggestion.x, above >= 2 ? above : suggestion.y + 4, "rgba(37, 99, 235, 0.9)", '500 12px "Segoe UI Variable", "Segoe UI", system-ui, sans-serif', 8, 3);
  }

  if (mode.kind === "draw" || mode.kind === "resize") drawLoupe(ctx);
}

/// A lupa: 11×11 píxeis reais à volta do rato, sem suavizar, com o do centro marcado e as coordenadas por baixo.
function drawLoupe(ctx: CanvasRenderingContext2D): void {
  let x = mouse.x + 24;
  let y = mouse.y + 24;
  if (x + LOUPE + 8 > viewW()) x = mouse.x - 24 - LOUPE;
  if (y + LOUPE + 8 + 22 > viewH()) y = mouse.y - 24 - LOUPE;
  const px = clamp(Math.floor(mouse.x * k), 0, info.width - 1);
  const py = clamp(Math.floor(mouse.y * k), 0, info.height - 1);
  const half = (LOUPE_PIXELS - 1) / 2;
  const cell = LOUPE / LOUPE_PIXELS;

  ctx.save();
  ctx.beginPath();
  ctx.roundRect(x, y, LOUPE, LOUPE, 10);
  ctx.clip();
  ctx.fillStyle = "#000";
  ctx.fillRect(x, y, LOUPE, LOUPE);
  ctx.imageSmoothingEnabled = false;
  ctx.drawImage(shot, px - half, py - half, LOUPE_PIXELS, LOUPE_PIXELS, x, y, LOUPE, LOUPE);
  ctx.strokeStyle = "rgba(255, 255, 255, 0.18)";
  ctx.lineWidth = 0.5;
  ctx.beginPath();
  for (let i = 1; i < LOUPE_PIXELS; i++) {
    ctx.moveTo(x + i * cell, y);
    ctx.lineTo(x + i * cell, y + LOUPE);
    ctx.moveTo(x, y + i * cell);
    ctx.lineTo(x + LOUPE, y + i * cell);
  }
  ctx.stroke();
  ctx.strokeStyle = "#ff3b30";
  ctx.lineWidth = 1.5;
  ctx.strokeRect(x + half * cell, y + half * cell, cell, cell);
  ctx.restore();

  ctx.strokeStyle = "#fff";
  ctx.lineWidth = 1.5;
  ctx.beginPath();
  ctx.roundRect(x, y, LOUPE, LOUPE, 10);
  ctx.stroke();
  pill(ctx, `${px}, ${py}`, x, y + LOUPE + 4, "rgba(0, 0, 0, 0.7)", '10px "Cascadia Mono", Consolas, monospace', 6, 2);
}

/// A barra de ações: por baixo da seleção, alinhada à direita; se não couber, por cima; se também não, por dentro.
/// Fica sempre na zona útil do ecrã: nunca no sítio da Dock (em baixo ou de lado) nem da barra de menus.
function placeBar(): void {
  const show = selection !== null && mode.kind === "idle";
  bar.hidden = !show;
  if (!show || !selection) return;
  const w = bar.offsetWidth;
  const h = bar.offsetHeight;
  // a zona útil, em pontos desta janela
  const k = info.scale > 0 ? info.scale : 1;
  const left = info.area.x / k, top = info.area.y / k;
  const right = Math.min(viewW(), (info.area.x + info.area.width) / k), bottom = Math.min(viewH(), (info.area.y + info.area.height) / k);
  let x = clamp(selection.x + selection.width - w, left + 8, Math.max(left + 8, right - w - 8));
  let y = selection.y + selection.height + 10;
  if (y + h > bottom - 8) y = selection.y - h - 10;
  if (y < top + 8) {
    // (por dentro da seleção, mas nunca fora da zona útil)
    y = clamp(selection.y + selection.height - h - 10, top + 8, Math.max(top + 8, bottom - h - 8));
    x = clamp(selection.x + selection.width - w - 10, left + 8, Math.max(left + 8, right - w - 8));
  }
  bar.style.left = `${x}px`;
  bar.style.top = `${y}px`;
}

function refresh(): void {
  placeBar();
  draw();
}

// ---- Gestos

function point(e: MouseEvent): { x: number; y: number } {
  return { x: e.clientX, y: e.clientY };
}

function onPointerDown(e: PointerEvent): void {
  if (e.button !== 0 || done) return;
  const p = point(e);
  mouse = p;
  try {
    ui.setPointerCapture(e.pointerId);
  } catch {
    // eventos simulados (autoteste) não têm um ponteiro real para prender
  }
  if (selection) {
    const h = handleAt(selection, p);
    if (h >= 0) mode = { kind: "resize", handle: h };
    else if (inside(selection, p)) mode = { kind: "move", dx: p.x - selection.x, dy: p.y - selection.y };
  }
  if (mode.kind === "idle") {
    // fora da seleção (ou sem ela): começa uma nova, e os outros ecrãs largam a sua
    mode = { kind: "draw", anchor: p, moved: false };
    void invoke("overlay_selecting");
  }
  document.body.style.cursor = mode.kind === "move" ? "grabbing" : "crosshair";
  refresh();
}

function onPointerMove(e: PointerEvent): void {
  if (done) return;
  const p = point(e);
  mouse = p;
  if (mode.kind === "draw") {
    const box = normalized(mode.anchor, p);
    if (box.width >= CLICK_SIZE && box.height >= CLICK_SIZE) mode.moved = true;
    if (mode.moved) {
      selection = box;
      suggestion = null;
      picked = null;
    }
  } else if (mode.kind === "resize" && selection) {
    picked = null;
    selection = resized(selection, mode.handle, p);
    // ao cruzar o lado oposto, a alça passa a ser a do outro lado
    const hs = handles(selection);
    let best = mode.handle;
    let bestD = Infinity;
    const candidates = mode.handle % 2 === 0 ? [0, 2, 4, 6] : mode.handle % 4 === 1 ? [1, 5] : [3, 7];
    for (const i of candidates) {
      const d = Math.hypot(hs[i].x - p.x, hs[i].y - p.y);
      if (d < bestD) {
        bestD = d;
        best = i;
      }
    }
    mode.handle = best;
  } else if (mode.kind === "move" && selection) {
    picked = null;
    selection = {
      ...selection,
      x: clamp(p.x - mode.dx, 0, viewW() - selection.width),
      y: clamp(p.y - mode.dy, 0, viewH() - selection.height),
    };
  } else if (!selection) {
    suggest(p);
  }
  if (mode.kind === "idle") document.body.style.cursor = cursorFor(p);
  refresh();
}

function asSuggestion(w: WindowBox | null): Suggestion | null {
  return w ? { x: w.x, y: w.y, width: w.width, height: w.height, kind: "window", id: w.id, title: w.title } : null;
}

/// Atualiza a sugestão debaixo do rato: primeiro o elemento (pelos píxeis do ecrã congelado, dentro da janela que
/// lá está); se não houver, a janela inteira. O elemento vem do núcleo, por isso chega um instante depois.
function suggest(p: { x: number; y: number }): void {
  const win = windowAt(p);
  // enquanto o rato continua dentro do elemento sugerido, mantém-no até chegar a resposta (sem piscar)
  if (!(suggestion?.kind === "element" && inside(suggestion, p))) suggestion = asSuggestion(win);
  const query = ++elementQuery;
  const px = (v: number) => Math.round(v * k);
  const limit = win ? { x: px(win.x), y: px(win.y), width: px(win.width), height: px(win.height) } : null;
  invoke<Box | null>("overlay_element", { x: p.x * k, y: p.y * k, limit })
    .then((found) => {
      if (query !== elementQuery || selection || mode.kind !== "idle" || done) return;
      suggestion = found
        ? { x: found.x / k, y: found.y / k, width: found.width / k, height: found.height / k, kind: "element", id: null, title: "" }
        : asSuggestion(win);
      refresh();
    })
    .catch(() => undefined);
}

function onPointerUp(e: PointerEvent): void {
  if (done || mode.kind === "idle") return;
  const p = point(e);
  mouse = p;
  if (mode.kind === "draw" && !mode.moved) {
    // um clique: a janela sugerida passa a ser a seleção
    selection = suggestion ? { x: suggestion.x, y: suggestion.y, width: suggestion.width, height: suggestion.height } : null;
    picked = suggestion?.kind === "window" ? suggestion.id : null;
    suggestion = null;
    if (!selection) suggest(p);
  }
  mode = { kind: "idle" };
  document.body.style.cursor = cursorFor(p);
  refresh();
}

async function confirm(): Promise<void> {
  const target: Box | null = selection ?? suggestion;
  if (done || !target || target.width < MIN_SIZE || target.height < MIN_SIZE) return;
  done = true;
  const x = Math.round(target.x * k);
  const y = Math.round(target.y * k);
  const rect = { x, y, width: Math.round((target.x + target.width) * k) - x, height: Math.round((target.y + target.height) * k) - y };
  try {
    const windowId = selection ? picked : suggestion?.kind === "window" ? suggestion.id : null;
    await invoke("capture_confirm", { rect, windowId });
  } catch {
    done = false;
  }
}

/// «Copiar»: a área escolhida vai só para a área de transferência (não se guarda nem se abre no editor).
async function copyOnly(): Promise<void> {
  const rect = targetRect();
  if (done || !rect) return;
  done = true;
  try {
    const windowId = selection ? picked : suggestion?.kind === "window" ? suggestion.id : null;
    await invoke("capture_copy", { rect, windowId });
  } catch {
    done = false;
  }
}

/// A área escolhida, em píxeis físicos do ecrã.
function targetRect(): { x: number; y: number; width: number; height: number } | null {
  const target: Box | null = selection ?? suggestion;
  if (!target || target.width < MIN_SIZE || target.height < MIN_SIZE) return null;
  const x = Math.round(target.x * k);
  const y = Math.round(target.y * k);
  return { x, y, width: Math.round((target.x + target.width) * k) - x, height: Math.round((target.y + target.height) * k) - y };
}

/// «Rolagem»: a seleção fecha e a área passa a ser capturada enquanto se rola.
async function captureScroll(): Promise<void> {
  const rect = targetRect();
  if (done || !rect) return;
  done = true;
  try {
    await invoke("capture_scroll", { rect });
  } catch {
    done = false;
  }
}

/// «Vídeo»: a seleção fecha e aparece a barra da gravação sobre a área (ou a janela) escolhida.
async function captureVideo(): Promise<void> {
  const rect = targetRect();
  if (done || !rect) return;
  done = true;
  try {
    const windowId = selection ? picked : suggestion?.kind === "window" ? suggestion.id : null;
    await invoke("capture_video", { rect, windowId });
  } catch {
    done = false;
  }
}

/// «Texto»: o texto da área é reconhecido e copiado; não se guarda captura.
async function captureText(): Promise<void> {
  const rect = targetRect();
  if (done || !rect) return;
  done = true;
  try {
    await invoke("capture_text", { rect });
  } catch {
    done = false;
  }
}

function cancel(): void {
  if (done) return;
  done = true;
  void invoke("capture_cancel");
}

function onKeyDown(e: KeyboardEvent): void {
  if (e.key === "Enter") {
    e.preventDefault();
    void confirm();
  } else if ((e.ctrlKey || e.metaKey) && e.key.toLowerCase() === "c") {
    e.preventDefault();
    void copyOnly();
  } else if (e.key === "Escape") {
    e.preventDefault();
    cancel();
  }
}

// ---- Autoteste: a janela faz sozinha o que um utilizador faria

async function runScript(script: string): Promise<void> {
  const sel = () => selection as Box | null;
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const pointer = (type: string, x: number, y: number) =>
    ui.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: y, button: 0, buttons: type === "pointerup" ? 0 : 1, pointerId: 1, bubbles: true }));
  const key = (name: string) => window.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true }));
  const fail = (why: string) => invoke("fail_render", { message: `seleção (${script}): ${why}` });
  await sleep(150);
  if (script === "region") {
    // arrasta 300×200 pontos, depois puxa o canto de baixo à direita 40×20 e move tudo 10×10
    pointer("pointerdown", 100, 80);
    pointer("pointermove", 250, 180);
    if (mode.kind !== "draw" || !sel()) return void fail("arrastar não começou uma seleção");
    pointer("pointermove", 400, 280);
    pointer("pointerup", 400, 280);
    if (!sel() || sel()!.width !== 300 || sel()!.height !== 200) return void fail(`seleção ${JSON.stringify(sel())}`);
    if (bar.hidden) return void fail("a barra de ações não apareceu");
    pointer("pointerdown", 400, 280);
    pointer("pointermove", 440, 300);
    pointer("pointerup", 440, 300);
    if (sel()!.width !== 340 || sel()!.height !== 220) return void fail(`depois de redimensionar: ${JSON.stringify(sel())}`);
    pointer("pointerdown", 200, 150);
    pointer("pointermove", 210, 160);
    pointer("pointerup", 210, 160);
    if (sel()!.x !== 110 || sel()!.y !== 90 || sel()!.width !== 340) return void fail(`depois de mover: ${JSON.stringify(sel())}`);
    await sleep(60);
    key("Enter");
  } else if (script === "window") {
    // aceita o que for sugerido debaixo do rato (um elemento ou a janela) com um clique e o botão Capturar
    const target = windows.find((w) => w.width >= 40 && w.height >= 40);
    if (!target) return void fail("não há janelas neste ecrã");
    const x = target.x + target.width / 2;
    const y = target.y + target.height / 2;
    pointer("pointermove", x, y);
    await sleep(400);
    if (!suggestion) return void fail("nada foi sugerido");
    const expected = { ...suggestion };
    pointer("pointerdown", x, y);
    pointer("pointerup", x, y);
    if (!sel() || sel()!.width !== expected.width || sel()!.height !== expected.height) return void fail("o clique não aceitou a janela sugerida");
    await sleep(60);
    (document.getElementById("confirm") as HTMLButtonElement).click();
  } else if (script === "pick") {
    // a janela inteira, escolhida com um clique: é capturada sozinha, com sombra
    const target = windows.find((w) => w.width >= 200 && w.height >= 200);
    if (!target) return void fail("não há janelas grandes neste ecrã");
    elementQuery++;
    suggestion = asSuggestion(target);
    const x = target.x + target.width / 2;
    const y = target.y + target.height / 2;
    pointer("pointerdown", x, y);
    pointer("pointerup", x, y);
    if (picked !== target.id || !sel()) return void fail("o clique não escolheu a janela");
    await sleep(60);
    key("Enter");
  } else if (script.startsWith("scroll:")) {
    // a área vem no guião (pontos desta janela): x,y,largura,altura; depois «Rolagem»
    const [x, y, w, h] = script.slice(7).split(",").map(Number);
    pointer("pointerdown", x, y);
    pointer("pointermove", x + w / 2, y + h / 2);
    pointer("pointermove", x + w, y + h);
    pointer("pointerup", x + w, y + h);
    if (!sel() || bar.hidden) return void fail("não ficou uma seleção com a barra");
    await sleep(60);
    (document.getElementById("scroll") as HTMLButtonElement).click();
  } else if (script === "text") {
    // arrasta uma área larga no topo do ecrã e carrega em «Texto»
    pointer("pointerdown", 20, 20);
    pointer("pointermove", 400, 200);
    pointer("pointermove", viewW() - 20, Math.min(viewH() - 20, 520));
    pointer("pointerup", viewW() - 20, Math.min(viewH() - 20, 520));
    if (!sel() || bar.hidden) return void fail("não ficou uma seleção com a barra");
    await sleep(60);
    (document.getElementById("text") as HTMLButtonElement).click();
  } else if (script === "cancel") {
    pointer("pointerdown", 50, 50);
    pointer("pointermove", 200, 200);
    pointer("pointerup", 200, 200);
    await sleep(60);
    key("Escape");
  }
}

// ---- Arranque

async function start(): Promise<void> {
  await initLanguage();
  initTooltips();
  info = await invoke<OverlayInfo>("overlay_info");
  const raw = await invoke<ArrayBuffer | number[]>("overlay_image");
  const bytes = raw instanceof ArrayBuffer ? new Uint8ClampedArray(raw) : Uint8ClampedArray.from(raw);
  shot.width = ui.width = info.width;
  shot.height = ui.height = info.height;
  shot.getContext("2d")!.putImageData(new ImageData(bytes, info.width, info.height), 0, 0);

  const layout = () => {
    k = info.width / viewW();
    windows = info.windows.map((w) => ({ ...w, x: w.x / k, y: w.y / k, width: w.width / k, height: w.height / k }));
    refresh();
  };
  layout();
  window.addEventListener("resize", layout);

  applyIcons();
  ui.addEventListener("pointerdown", onPointerDown);
  ui.addEventListener("pointermove", onPointerMove);
  ui.addEventListener("pointerup", onPointerUp);
  window.addEventListener("keydown", onKeyDown);
  window.addEventListener("contextmenu", (e) => e.preventDefault());
  document.getElementById("confirm")!.addEventListener("click", () => void confirm());
  document.getElementById("copy")!.addEventListener("click", () => void copyOnly());
  document.getElementById("cancel")!.addEventListener("click", cancel);
  document.getElementById("text")!.addEventListener("click", () => void captureText());
  document.getElementById("scroll")!.addEventListener("click", () => void captureScroll());
  document.getElementById("video")!.addEventListener("click", () => void captureVideo());
  await listen("overlay-clear", () => {
    selection = null;
    suggestion = null;
    picked = null;
    elementQuery++;
    mode = { kind: "idle" };
    refresh();
  });

  // só aparece com o ecrã congelado já desenhado (sem clarão)
  // (no macOS uma janela ainda invisível não recebe `requestAnimationFrame`: o temporizador garante que se avança)
  await new Promise((r) => {
    requestAnimationFrame(() => r(null));
    setTimeout(() => r(null), 80);
  });
  await invoke("overlay_ready");
  // a janela pode mudar de tamanho ao aparecer (escala do ecrã): volta a medir
  setTimeout(layout, 120);
  setTimeout(() => void invoke("overlay_trace", { message: `página: ${window.innerWidth}×${window.innerHeight} (escala ${window.devicePixelRatio}); imagem ${info.width}×${info.height}` }), 200);
  if (info.script) setTimeout(() => void runScript(info.script!), 250);
}

start().catch((err) => {
  console.error(err);
  void invoke("capture_cancel");
});
