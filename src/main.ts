// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { open, save } from "@tauri-apps/plugin-dialog";
import { closeLibrary, filterItems, fold, initLibrary, kindMatches, libraryIsOpen, openLibrary, pendingText, recognizedTextOf, shownPaths, sortItems, type LibraryItem } from "./library";
import { applyShortcut, closePrefs, currentSettings, initPrefs, openPrefs, prefsAreOpen, selectedIcon, showCaptureShortcut } from "./prefs";
import { checkCrashAtLaunch, checkUpdates } from "./extras";
import { initPlayer, isVideoPath, openVideo } from "./player";
import { initVideoEditor } from "./videoeditor";
import { closeVideoBar, initVideoBar, openVideoBar, videoBarPath, videoBarSelfTest } from "./videobar";
import { initPermissions, reviewPermissions } from "./permissions";
import { annotationsPath, finishAnnotating, initAnnotate, isAnnotating, refreshOverlayDrawings, startAnnotating } from "./videoannotate";
import { L, applyLanguage, initLanguage, locale } from "./i18n";
import { applyIcons, setIcon, type IconName } from "./icons";
import { alertIsOpen, cancelAlert } from "./sheet";
import {
  areaAction,
  areaPointerDown,
  areaPointerMove,
  areaPointerUp,
  areaSelection,
  clearAreaSelection,
  copyAreaPixels,
  cutPointerDown,
  cutPointerMove,
  cutMarkedBand,
  cutPointerUp,
  refreshCutPanel,
  drawAreaOverlay,
  initAreaTools,
  paintAt,
  refreshAreaPanel,
} from "./areatool";
import {
  cancelCanvas,
  canvasDragging,
  canvasEntryDepth,
  canvasPointerDown,
  canvasPointerMove,
  canvasPointerUp,
  canvasShownRect,
  canvasSubtitle,
  canvasTarget,
  confirmCanvas,
  drawCanvasOverlay,
  enterCanvas,
  initCanvasTool,
  refreshCanvasPanel,
  setCanvasTarget,
} from "./canvastool";
import { effectsSettled, setEffectListener } from "./inpaint";
import { initQuickStyles, purgeQuickStyles, quickStyles, refreshQuickStyles, saveQuickStyle } from "./quickstyles";
import { showMessage, showSheet } from "./sheet";
import { initTooltips } from "./tooltip";
import { isMac } from "./platform";
import { blockAt, clickBlock, copyRecognized, editAllBlocks, editBlock, initOcr, leaveOcr, ocrBlocks, ocrBusy, ocrMarked, recognize } from "./ocrtool";
import { boxCorners, boxRotationHandle, canvasSize, drawGroupBox, drawGuides, drawLasso, drawSelection, drawTextBlocks, render, rotationHandle, selectionBox, type RenderSource } from "./render";
import { STAMP_EMOJI, STAMP_SYMBOLS, stampCell } from "./stamps";
import { initStrip, markStripCurrent, refreshStrip, setHiddenFromStrip, stripPaths, toggleStrip } from "./strip";
import { FONT_CHOICES, PAD_Y, cssColor, cssFamily, cssFont, textColor } from "./text";
import {
  TOOLS,
  calloutPlaced,
  curvedDefault,
  currentStamp,
  defaultStepRadius,
  setCurvedDefault,
  setDefaultStepRadius,
  stepLabel,
  defaultStampSize,
  defaultTextBox,
  repairClones,
  setCurrentStamp,
  setDefaultStampSize,
  setRepairClones,
  setToolFontSize,
  setToolStyle,
  shapeFromDrag,
  toolFontSize,
  toolForShape,
  toolStyle,
  type Tool,
} from "./tools";
import type { AlignEdge, Annotation, DocumentView, EditOp, EditorView, ItemView, Point, Rect, Shape, ShapeKind, Style } from "./types";
import { defaultStyle, unpack } from "./types";

interface AppInfo {
  name: string;
  version: string;
  os: string;
  arch: string;
  capture_format: number;
}

interface StartupArgs {
  open: string | null;
  render_out: string | null;
  selftest: boolean;
  ocr_edit: boolean;
  videobar_selftest: boolean;
  ops_selftest: boolean;
  capture_selftest: boolean;
  library_selftest: boolean;
  panel: string | null;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

const stage = $<HTMLElement>("stage");
const canvas = $<HTMLCanvasElement>("canvas");
const empty = $<HTMLElement>("empty");
const layers = $<HTMLUListElement>("layers");
const noLayers = $<HTMLElement>("no-layers");
const errorBox = $<HTMLElement>("error");
const propColor = $<HTMLInputElement>("prop-color");
const propWidth = $<HTMLInputElement>("prop-width");
const propOpacity = $<HTMLInputElement>("prop-opacity");
const propShadow = $<HTMLInputElement>("prop-shadow");
const propLineVisible = $<HTMLInputElement>("prop-line-visible");
const propFillOn = $<HTMLInputElement>("prop-fill-on");
const propFill = $<HTMLInputElement>("prop-fill");
const propFont = $<HTMLSelectElement>("prop-font");
const propSize = $<HTMLInputElement>("prop-size");
const propBold = $<HTMLInputElement>("prop-bold");
const propItalic = $<HTMLInputElement>("prop-italic");
const propUnderline = $<HTMLInputElement>("prop-underline");
const propTextColor = $<HTMLInputElement>("prop-text-color");
const propAlign = $<HTMLSelectElement>("prop-align");
const propVAlign = $<HTMLSelectElement>("prop-valign");
const propList = $<HTMLSelectElement>("prop-list");
const propRotation = $<HTMLInputElement>("prop-rotation");
const canvasWrap = $<HTMLElement>("canvas-wrap");
const textEditor = $<HTMLTextAreaElement>("text-editor");

/// Formas com caixa (contorno e fundo) e formas onde se escreve.
const BOX_KINDS: ShapeKind[] = ["rect", "ellipse", "textBox", "callout"];
const TEXT_KINDS: ShapeKind[] = ["rect", "ellipse", "textBox", "callout", "text"];
const BOX_TOOLS: Tool[] = ["rect", "ellipse", "text", "callout"];

const MIN_SCALE = 0.05;
const MAX_SCALE = 8;
/// Lado máximo de um canvas (acima disto os navegadores recusam-no).
const MAX_CANVAS_SIDE = 16384;
/// Lado maior da miniatura guardada na captura (`preview.png`).
const PREVIEW_SIDE = 360;
/// Um gesto mais curto do que isto (em píxeis do ecrã) conta como clique.
const DRAG_THRESHOLD = 3;

let source: RenderSource | null = null;
/// Píxeis do ecrã por píxel do documento (1 = «1:1»).
let scale = 1;
let tool: Tool = "select";
const selected = new Set<string>();
/// O selecionado principal: é o que mostra as alças e as propriedades.
let primary: string | null = null;
let errorTimer: number | undefined;
let previewTimer: number | undefined;

function showError(message: string): void {
  errorBox.textContent = message;
  errorBox.hidden = false;
  window.clearTimeout(errorTimer);
  errorTimer = window.setTimeout(() => (errorBox.hidden = true), 8000);
}

// ---- Abrir e desenhar

async function loadBitmap(name: string): Promise<ImageBitmap> {
  // (os bytes chegam como ArrayBuffer; se o canal direto não estiver disponível, como lista de números)
  const raw = await invoke<ArrayBuffer | number[]>("capture_asset", { name });
  const bytes = raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw);
  return createImageBitmap(new Blob([bytes], { type: "image/png" }));
}

/// Carrega as imagens de que o desenho precisa e que ainda não estão em memória.
async function loadAssets(view: DocumentView, assets: Map<string, ImageBitmap>): Promise<void> {
  const names = new Set<string>();
  for (const item of view.items) {
    const shape = unpack(item.annotation.shape);
    if (shape.kind === "image") names.add(shape.data.asset);
    if ((shape.kind === "patch" || shape.kind === "erase" || shape.kind === "fill") && shape.data.mask) names.add(shape.data.mask);
  }
  await Promise.all(
    [...names]
      .filter((name) => !assets.has(name))
      .map(async (name) => {
        try {
          assets.set(name, await loadBitmap(name));
        } catch {
          // ficheiro em falta: o desenho mostra uma caixa vazia no lugar
        }
      }),
  );
}

async function loadCapture(path: string): Promise<RenderSource> {
  const view = await invoke<DocumentView>("open_capture", { path });
  const base = await loadBitmap("original.png");
  const assets = new Map<string, ImageBitmap>();
  await loadAssets(view, assets);
  return { view, base, assets };
}

function clampScale(value: number): number {
  if (!source) return value;
  const { width, height } = source.view.area;
  return Math.min(Math.max(value, MIN_SCALE), MAX_SCALE, MAX_CANVAS_SIDE / Math.max(width, height));
}

/// Escala em que o documento cabe todo na janela, sem nunca ampliar além de 1:1.
function fitScale(): number {
  if (!source) return 1;
  const dpr = window.devicePixelRatio || 1;
  const { width, height } = shownView().area;
  return clampScale(Math.min(1, ((stage.clientWidth - 32) * dpr) / width, ((stage.clientHeight - 32) * dpr) / height));
}

/// Com a Tela ativa mostra-se mais do que a área de trabalho (a imagem, os objetos e uma margem), para se poder
/// arrastar para fora dela. Senão, a vista é a própria área.
let shownRect: Rect | null = null;
/// Quantos passos há para desfazer (a Tela guarda este número ao entrar, para poder cancelar).
let undoDepth = 0;

/// O documento como é mostrado: com a Tela ativa, a «área» da vista é a zona alargada.
function shownView(): DocumentView {
  return shownRect && source ? { ...source.view, area: shownRect } : source!.view;
}

function redraw(): void {
  if (!source) return;
  const dpr = window.devicePixelRatio || 1;
  const shown = shownView();
  const size = canvasSize(shown, scale);
  if (canvas.width !== size.width || canvas.height !== size.height) {
    canvas.width = size.width;
    canvas.height = size.height;
    canvas.style.width = `${size.width / dpr}px`;
    canvas.style.height = `${size.height / dpr}px`;
  }
  const ctx = canvas.getContext("2d", { willReadFrequently: true })!;
  render(ctx, { ...source, view: shown }, scale, editing?.id ?? null);
  if (tool === "ocr" && selected.size === 0) drawTextBlocks(ctx, shown, scale, ocrBlocks(), ocrMarked());
  if (!editing) drawSelection(ctx, shown, scale, selected, primary);
  if (!editing && selected.size > 1) {
    const box = selectionBox(shown, selected);
    if (box) drawGroupBox(ctx, shown, scale, box);
  }
  drawGuides(ctx, shown, scale, guides);
  if (tool === "area" || tool === "cutout") drawAreaOverlay(ctx, shown.area, scale);
  if (tool === "canvas" && shownRect) drawCanvasOverlay(ctx, source.view, shownRect, scale);
  if (lasso) drawLasso(ctx, shown, scale, lasso);
  layoutTextEditor();
  $("zoom-value").textContent = `${Math.round(scale * 100)}%`;
  $("size").textContent = `${Math.round(source.view.area.width)} × ${Math.round(source.view.area.height)}`;
}

function setScale(value: number): void {
  if (!source) return;
  scale = clampScale(value);
  redraw();
}

/// Desenha o documento no canvas e espera pelos Reparos que ainda estejam a ser calculados (um Reparo por cima de
/// outro só se pode calcular depois do de baixo, por isso repete até não faltar nenhum).
async function renderComplete(out: HTMLCanvasElement, src: RenderSource, at: number): Promise<CanvasRenderingContext2D> {
  const ctx = out.getContext("2d", { willReadFrequently: true })!;
  for (let pass = 0; pass < 8; pass++) {
    render(ctx, src, at);
    if (!(await effectsSettled())) break;
  }
  return ctx;
}

/// O documento desenhado à escala 1, em píxeis (para o reconhecimento de texto e para adivinhar estilos).
async function renderedPixels(): Promise<{ image: ImageData; origin: Point } | null> {
  if (!source) return null;
  const out = document.createElement("canvas");
  const size = canvasSize(source.view, 1);
  out.width = size.width;
  out.height = size.height;
  const ctx = await renderComplete(out, source, 1);
  return { image: ctx.getImageData(0, 0, out.width, out.height), origin: { x: source.view.area.x, y: source.view.area.y } };
}

/// O documento desenhado num PNG, à escala dada (sem as marcas de seleção).
async function renderPng(src: RenderSource, at: number): Promise<Uint8Array> {
  const out = document.createElement("canvas");
  const size = canvasSize(src.view, at);
  out.width = size.width;
  out.height = size.height;
  await renderComplete(out, src, at);
  const blob = await new Promise<Blob | null>((resolve) => out.toBlob(resolve, "image/png"));
  if (!blob) throw new Error("o canvas não produziu um PNG");
  return new Uint8Array(await blob.arrayBuffer());
}

// ---- Seleção

function itemById(id: string | null): ItemView | undefined {
  return source?.view.items.find((i) => i.annotation.id === id);
}

/// Seleciona o objeto (e o grupo a que pertence). Com `extend`, junta ou tira da seleção.
function select(id: string | null, extend = false): void {
  if (!extend) selected.clear();
  const item = itemById(id);
  if (item) {
    const group = item.annotation.group;
    const members = group ? source!.view.items.filter((i) => i.annotation.group === group).map((i) => i.annotation.id) : [item.annotation.id];
    if (extend && selected.has(item.annotation.id)) {
      members.forEach((m) => selected.delete(m));
      primary = [...selected].pop() ?? null;
    } else {
      members.forEach((m) => selected.add(m));
      primary = item.annotation.id;
    }
  } else if (!extend) {
    primary = null;
  }
  refreshPanels();
  redraw();
}

/// Seleciona vários objetos (com os grupos a que pertencem); o último fica como principal.
function selectMany(ids: string[]): void {
  selected.clear();
  primary = null;
  for (const id of ids) {
    const item = itemById(id);
    if (!item) continue;
    const group = item.annotation.group;
    const members = group ? source!.view.items.filter((i) => i.annotation.group === group).map((i) => i.annotation.id) : [id];
    members.forEach((m) => selected.add(m));
    primary = id;
  }
  refreshPanels();
  redraw();
}

/// Tira da seleção o que já não existe (depois de apagar ou desfazer).
function pruneSelection(): void {
  for (const id of [...selected]) if (!itemById(id)) selected.delete(id);
  if (primary && !selected.has(primary)) primary = [...selected].pop() ?? null;
}

// ---- Edição

function applyEditorView(result: EditorView, committed: boolean): void {
  if (!source) return;
  // quando a área muda (cresce a acompanhar um gesto, ou ajusta-se no fim), o que já estava desenhado fica no
  // mesmo sítio do ecrã: anota-se onde está um ponto do documento e, depois de redesenhar, a vista desloca-se
  // para ele voltar lá. Sem isto a imagem fugia debaixo do rato a meio de arrastar.
  const before = source.view.area;
  const moved = before.x !== result.view.area.x || before.y !== result.view.area.y || before.width !== result.view.area.width || before.height !== result.view.area.height;
  const anchor = moved && !shownRect ? canvas.getBoundingClientRect() : null;
  source.view = result.view;
  if (anchor) {
    redraw();
    const dpr = window.devicePixelRatio || 1;
    const now = canvas.getBoundingClientRect();
    stage.scrollLeft += now.left + ((before.x - result.view.area.x) * scale) / dpr - anchor.left;
    stage.scrollTop += now.top + ((before.y - result.view.area.y) * scale) / dpr - anchor.top;
  }
  if (committed) {
    undoDepth = result.undoDepth;
    // a Tela volta a enquadrar tudo depois de cada alteração (nunca a meio de um gesto)
    if (tool === "canvas" && !canvasDragging()) {
      shownRect = canvasShownRect(result.view);
      scale = fitScale();
    }
    $<HTMLButtonElement>("undo").disabled = !result.canUndo;
    $<HTMLButtonElement>("redo").disabled = !result.canRedo;
    pruneSelection();
    refreshPanels();
    schedulePreview();
  }
  redraw();
}

/// Aplica uma edição (um passo de desfazer); o núcleo grava logo a captura.
async function commit(op: EditOp): Promise<EditorView | null> {
  if (!source) return null;
  try {
    const result = await invoke<EditorView>("edit", { op });
    await loadAssets(result.view, source.assets);
    applyEditorView(result, true);
    return result;
  } catch (err) {
    showError(String(err));
    return null;
  }
}

async function undoRedo(command: "undo" | "redo"): Promise<void> {
  if (!source) return;
  try {
    const result = await invoke<EditorView>(command);
    await loadAssets(result.view, source.assets);
    applyEditorView(result, true);
  } catch (err) {
    showError(String(err));
  }
}

/// A miniatura da captura acompanha as alterações (com uma pequena espera, para não a refazer a cada passo).
function schedulePreview(): void {
  window.clearTimeout(previewTimer);
  previewTimer = window.setTimeout(async () => {
    if (!source) return;
    try {
      const { width, height } = source.view.area;
      await invoke("save_preview", await renderPng(source, Math.min(1, PREVIEW_SIDE / Math.max(width, height))));
      // a miniatura da faixa acompanha
      void refreshStrip();
    } catch (err) {
      showError(`Não foi possível atualizar a miniatura: ${String(err)}`);
    }
  }, 700);
}

// ---- Edição de texto no próprio objeto

/// A edição de texto em curso. O documento só muda no fim (um passo de desfazer, com o texto e a altura da
/// caixa); até lá o núcleo mostra como fica e o texto escreve-se numa caixa por cima do desenho.
interface TextEdit {
  /// O objeto a editar; num objeto novo, o da pré-visualização (muda a cada pré-visualização).
  id: string | null;
  /// Objeto novo: a operação que o cria quando a edição acabar.
  add: (EditOp & { op: "add" }) | null;
  original: string;
  /// Altura do corpo da caixa, se o texto a fez mudar.
  bodyHeight: number | null;
}

let editing: TextEdit | null = null;
let finishing = false;

function editingItem(): ItemView | undefined {
  return editing ? itemById(editing.id) : undefined;
}

/// A operação que mostra (ou grava) o estado atual da edição.
function textEditOp(e: TextEdit, text: string): EditOp {
  if (e.add) {
    const shape = structuredClone(e.add.shape) as Record<string, { string: string; height: number }>;
    const data = Object.values(shape)[0];
    data.string = text;
    if (e.bodyHeight !== null) data.height = e.bodyHeight;
    return { ...e.add, shape: shape as unknown as (typeof e.add)["shape"] };
  }
  return { op: "setText", id: e.id!, string: text, bodyHeight: e.bodyHeight };
}

async function previewTextEdit(): Promise<void> {
  if (!editing || !source) return;
  // (o texto em edição não se desenha: mostra-o a caixa de escrita; à pré-visualização basta a caixa)
  const result = await invoke<EditorView>("preview_edit", { op: textEditOp(editing, editing.add ? "" : textEditor.value) });
  if (!editing) return;
  if (editing.add) editing.id = result.created;
  source.view = result.view;
  redraw();
}

/// Abre o editor sobre um objeto existente (`id`) ou sobre um objeto novo (`add`, ainda por criar).
async function beginTextEdit(target: { id: string } | { add: EditOp & { op: "add" } }): Promise<void> {
  if (!source) return;
  await finishTextEdit(false);
  if ("id" in target) {
    const item = itemById(target.id);
    if (!item || !TEXT_KINDS.includes(unpack(item.annotation.shape).kind)) return;
    editing = { id: target.id, add: null, original: item.editableString ?? "", bodyHeight: null };
  } else {
    editing = { id: null, add: target.add, original: "", bodyHeight: null };
  }
  textEditor.value = editing.original;
  textEditor.hidden = false;
  selected.clear();
  primary = null;
  try {
    await previewTextEdit(); // (um texto antigo sem caixa passa aqui a caixa de texto)
  } catch (err) {
    editing = null;
    textEditor.hidden = true;
    showError(String(err));
    return;
  }
  refreshPanels();
  textEditor.focus();
  textEditor.select();
}

/// Põe a caixa de escrita em cima da área de texto do objeto, com a mesma letra, cor, alinhamento e rotação.
function layoutTextEditor(): void {
  const item = editingItem();
  if (!editing || !source || !item?.textArea) return;
  const style = item.annotation.style;
  const f = style.text;
  const k = scale / (window.devicePixelRatio || 1); // unidades do documento → píxeis de CSS
  const area = source.view.area;
  const size = item.fontSize ?? 20;
  const indent = f.list === "none" ? 0 : size * 1.6;
  const box = item.textArea;

  const s = textEditor.style;
  s.fontFamily = cssFamily(f.fontName);
  s.fontSize = `${size * k}px`;
  s.fontWeight = f.bold ? "bold" : "normal";
  s.fontStyle = f.italic ? "italic" : "normal";
  s.textDecoration = f.underline ? "underline" : "none";
  s.textAlign = f.align;
  s.color = textColor(style);
  s.caretColor = textColor(style);
  // a mesma altura de linha que o desenho usa (ascendente + descendente da fonte)
  const probe = canvas.getContext("2d")!;
  probe.save();
  probe.font = cssFont(f, size * k);
  const m = probe.measureText("Hg");
  probe.restore();
  s.lineHeight = `${(m.fontBoundingBoxAscent ?? size * k * 0.95) + (m.fontBoundingBoxDescent ?? size * k * 0.25)}px`;

  const left = (box.x + indent - area.x) * k;
  s.left = `${left}px`;
  s.width = `${Math.max(1, box.width - indent) * k}px`;
  s.height = "0px";
  const textHeight = textEditor.scrollHeight; // altura do texto já disposto, em píxeis de CSS
  s.height = `${textHeight}px`;
  const free = box.height * k - textHeight;
  const top = (box.y - area.y) * k + (f.vAlign === "top" ? 0 : f.vAlign === "middle" ? free / 2 : free);
  s.top = `${top}px`;
  const c = item.rotationCenter;
  s.transformOrigin = `${(c.x - area.x) * k - left}px ${(c.y - area.y) * k - top}px`;
  s.transform = item.annotation.rotation ? `rotate(${item.annotation.rotation}deg)` : "none";
}

/// Enquanto se escreve, a altura da caixa acompanha o texto: a caixa de texto e o balão crescem e encolhem
/// (até um mínimo); o retângulo e a elipse só crescem. A largura não muda.
async function fitBoxToText(): Promise<void> {
  const item = editingItem();
  if (!editing || !item?.textArea) return;
  const k = scale / (window.devicePixelRatio || 1);
  textEditor.style.height = "0px";
  const needed = textEditor.scrollHeight / k + 2 * PAD_Y;
  const kind = unpack(item.annotation.shape).kind;
  const current = item.bodyBounds.height;
  const minimum = Math.max(48, (item.fontSize ?? 20) * 2.2);
  let target = current;
  if (kind === "textBox" || kind === "callout") target = Math.max(minimum, Math.ceil(needed));
  else if (kind === "rect") target = Math.max(current, Math.ceil(needed));
  else if (kind === "ellipse") target = Math.max(current, Math.ceil(needed / (1 - 2 * 0.146)));
  if (Math.abs(target - current) >= 0.5) {
    editing.bodyHeight = target;
    await previewTextEdit();
  } else {
    layoutTextEditor();
  }
}

/// Fecha o editor. Sem cancelar, grava o texto (e a altura da caixa) num só passo de desfazer.
/// Texto novo vazio não fica; um balão vazio fica (pode querer-se só a forma), a não ser que se cancele.
async function finishTextEdit(cancelled: boolean): Promise<void> {
  if (!editing || finishing || !source) return;
  finishing = true;
  const done = editing;
  const item = editingItem();
  const kind = item ? unpack(item.annotation.shape).kind : null;
  const text = textEditor.value;
  editing = null;
  textEditor.hidden = true;
  try {
    let op: EditOp | null = null;
    if (done.add) {
      if (!(text === "" && (cancelled || kind !== "callout"))) op = textEditOp(done, text);
    } else if (!cancelled) {
      // um texto esvaziado desaparece; nas outras formas fica a forma sem texto
      op = text === "" && (kind === "textBox" || kind === "text") ? { op: "remove", ids: [done.id!] } : textEditOp(done, text);
    }
    if (op) {
      const result = await commit(op);
      const id = done.add ? result?.created : done.id;
      if (id && itemById(id)) select(id);
    } else {
      applyEditorView(await invoke<EditorView>("current_view"), true);
    }
  } catch (err) {
    showError(String(err));
  } finally {
    finishing = false;
  }
}

async function removeSelected(): Promise<void> {
  if (selected.size > 0) await commit({ op: "remove", ids: [...selected] });
}

async function nudge(dx: number, dy: number): Promise<void> {
  if (selected.size > 0) await commit({ op: "move", ids: [...selected], dx, dy });
}

// ---- Gestos do rato

type Drag =
  | { kind: "move"; ids: string[]; start: Point; box: Rect | null }
  | { kind: "handle"; id: string; index: number; keepAspect: boolean }
  | { kind: "rotate"; id: string; center: Point }
  | { kind: "groupScale"; ids: string[]; fixed: Point; corner: Point }
  | { kind: "groupRotate"; ids: string[]; center: Point; from: number }
  | { kind: "lasso"; start: Point; extend: boolean }
  | { kind: "draw"; start: Point };

let drag: Drag | null = null;
/// As guias de alinhamento à vista enquanto se move (posições no documento).
let guides: { x: number | null; y: number | null } = { x: null, y: null };
/// As guias encostam o que se move (os autotestes desligam-nas onde medem deslocamentos exatos).
let snapEnabled = true;
/// Com Carimbo ou Reparo: o objeto que estava debaixo do clique (um clique sem arrastar seleciona-o).
let clickCandidate: string | null = null;

/// Ângulo (graus) do ponto visto do centro.
function angleFrom(center: Point, p: Point): number {
  return (Math.atan2(p.y - center.y, p.x - center.x) * 180) / Math.PI;
}

/// Ao mover, as bordas e o meio da caixa do que se move encostam às da imagem, da área de trabalho e dos outros
/// objetos (até 6 píxeis do ecrã). Devolve o deslocamento ajustado e deixa as guias para desenhar.
function snapMove(d: Extract<Drag, { kind: "move" }>, dx: number, dy: number, disabled: boolean): { dx: number; dy: number } {
  guides = { x: null, y: null };
  if (disabled || !snapEnabled || !d.box || !source) return { dx, dy };
  const tolerance = screenToDoc(6);
  const xs: number[] = [];
  const ys: number[] = [];
  const add = (r: Rect) => {
    xs.push(r.x, r.x + r.width / 2, r.x + r.width);
    ys.push(r.y, r.y + r.height / 2, r.y + r.height);
  };
  add(source.view.imageRect);
  add(source.view.area);
  for (const i of source.view.items) if (i.annotation.visible && !d.ids.includes(i.annotation.id)) add(i.worldBounds);
  const nearest = (values: number[], targets: number[]) => {
    let best = tolerance, delta = 0, at: number | null = null;
    for (const v of values) {
      for (const t of targets) {
        if (Math.abs(t - v) < best) {
          best = Math.abs(t - v);
          delta = t - v;
          at = t;
        }
      }
    }
    return { delta, at };
  };
  const b = d.box;
  const x = nearest([b.x + dx, b.x + b.width / 2 + dx, b.x + b.width + dx], xs);
  const y = nearest([b.y + dy, b.y + b.height / 2 + dy, b.y + b.height + dy], ys);
  guides = { x: x.at, y: y.at };
  return { dx: dx + x.delta, dy: dy + y.delta };
}
/// O botão do rato está premido sobre o desenho (pode ser largado antes de o núcleo responder a um clique).
let pointerIsDown = false;
/// O retângulo do laço de seleção, enquanto se arrasta no vazio com Mover.
let lasso: Rect | null = null;
let dragMoved = false;
let dragOrigin = { x: 0, y: 0 };
/// Pré-visualização do gesto: só um pedido de cada vez; o mais recente fica à espera.
let previewBusy = false;
let previewQueued: EditOp | null = null;
let gesture = 0;

function docPoint(e: MouseEvent): Point {
  const rect = canvas.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const area = shownView().area;
  return { x: ((e.clientX - rect.left) * dpr) / scale + area.x, y: ((e.clientY - rect.top) * dpr) / scale + area.y };
}

/// Píxeis do ecrã convertidos em unidades do documento.
function screenToDoc(px: number): number {
  return (px * (window.devicePixelRatio || 1)) / scale;
}

function handleAt(item: ItemView | undefined, p: Point): number | null {
  if (!item) return null;
  const t = screenToDoc(7);
  const i = item.handles.findIndex((h) => Math.abs(h.x - p.x) <= t && Math.abs(h.y - p.y) <= t);
  return i >= 0 ? i : null;
}

/// Ângulo para o rato em `p` visto de `center`: a alça fica em cima quando a rotação é 0.
/// Sem Alt, encosta aos múltiplos de 15° (até 3° de distância).
function rotationFor(center: Point, p: Point, free: boolean): number {
  let d = (Math.atan2(p.y - center.y, p.x - center.x) * 180) / Math.PI + 90;
  if (d > 180) d -= 360;
  const snapped = Math.round(d / 15) * 15;
  return !free && Math.abs(d - snapped) <= 3 ? snapped : d;
}

function rectBetween(a: Point, b: Point): Rect {
  return { x: Math.min(a.x, b.x), y: Math.min(a.y, b.y), width: Math.abs(a.x - b.x), height: Math.abs(a.y - b.y) };
}

/// A operação do gesto com o rato em `p`. `free` (Alt): roda sem encostar aos 15°; `noSnap` (Ctrl): move sem guias.
function dragOp(d: Drag, p: Point, free = false, noSnap = false): EditOp | null {
  if (d.kind === "move") return { op: "move", ids: d.ids, ...snapMove(d, p.x - d.start.x, p.y - d.start.y, noSnap) };
  if (d.kind === "handle") return { op: "moveHandle", id: d.id, index: d.index, point: p, keepAspect: d.keepAspect };
  if (d.kind === "rotate") return { op: "setRotation", ids: [d.id], degrees: rotationFor(d.center, p, free) };
  if (d.kind === "groupScale") {
    // o canto oposto fica fixo; o fator é a projeção do rato na diagonal
    const vx = d.corner.x - d.fixed.x, vy = d.corner.y - d.fixed.y;
    const k = ((p.x - d.fixed.x) * vx + (p.y - d.fixed.y) * vy) / (vx * vx + vy * vy || 1);
    return { op: "scaleAround", ids: d.ids, k, center: d.fixed };
  }
  if (d.kind === "groupRotate") {
    let degrees = angleFrom(d.center, p) - d.from;
    if (degrees > 180) degrees -= 360;
    if (degrees < -180) degrees += 360;
    const snapped = Math.round(degrees / 15) * 15;
    if (!free && Math.abs(degrees - snapped) <= 3) degrees = snapped;
    return { op: "rotateAround", ids: d.ids, degrees, center: d.center };
  }
  if (d.kind === "lasso") return null;
  const shape = shapeFromDrag(tool, d.start, p);
  return shape ? { op: "add", shape, style: toolStyle(tool) } : null;
}

function sendPreview(op: EditOp): void {
  if (previewBusy) {
    previewQueued = op;
    return;
  }
  previewBusy = true;
  const mine = gesture;
  invoke<EditorView>("preview_edit", { op })
    .then((result) => {
      // (uma resposta que chega depois de o gesto acabar já não interessa)
      if (mine === gesture && drag) applyEditorView(result, false);
    })
    .catch((err) => showError(String(err)))
    .finally(() => {
      previewBusy = false;
      const next = previewQueued;
      previewQueued = null;
      if (next && mine === gesture && drag) sendPreview(next);
    });
}

/// Duplo clique num objeto onde se escreve: edita o texto no próprio objeto.
async function onDoubleClick(e: MouseEvent): Promise<void> {
  if (!source || editing) return;
  if (tool === "ocr") {
    // duplo clique numa linha reconhecida: passa a ser uma caixa de Texto editável
    const block = blockAt(docPoint(e), screenToDoc(3));
    if (block) await editBlock(block);
    return;
  }
  const id = await invoke<string | null>("hit_test", { point: docPoint(e), tolerance: screenToDoc(4) });
  if (id) await beginTextEdit({ id });
}

async function onPointerDown(e: PointerEvent): Promise<void> {
  if (!source || e.button !== 0) return;
  if (editing) {
    // clicar fora termina a edição do texto
    await finishTextEdit(false);
    return;
  }
  const p = docPoint(e);
  pointerIsDown = true;
  dragOrigin = { x: e.clientX, y: e.clientY };
  dragMoved = false;
  try {
    canvas.setPointerCapture(e.pointerId);
  } catch {
    // (um ponteiro simulado nos autotestes não se pode capturar)
  }

  if (tool === "canvas") {
    canvasPointerDown(p, e.shiftKey);
    return;
  }
  // Selecionar área e Cortar faixa trabalham sobre os píxeis: não apanham objetos nem alças
  if (tool === "area") {
    select(null);
    await areaPointerDown(p, { shift: e.shiftKey, alt: e.altKey });
    return;
  }
  if (tool === "cutout") {
    select(null);
    cutPointerDown(p);
    return;
  }

  // vários selecionados: a caixa do conjunto tem alças nos cantos (redimensionar) e a alça redonda (rodar)
  const groupBox = selected.size > 1 ? selectionBox(source.view, selected) : null;
  if (groupBox) {
    const reach = screenToDoc(8);
    const center = { x: groupBox.x + groupBox.width / 2, y: groupBox.y + groupBox.height / 2 };
    const knob = boxRotationHandle(groupBox, scale);
    if (Math.hypot(knob.x - p.x, knob.y - p.y) <= reach) {
      drag = { kind: "groupRotate", ids: [...selected], center, from: angleFrom(center, p) };
      return;
    }
    const corners = boxCorners(groupBox);
    const corner = corners.findIndex((c) => Math.abs(c.x - p.x) <= reach && Math.abs(c.y - p.y) <= reach);
    if (corner >= 0) {
      drag = { kind: "groupScale", ids: [...selected], fixed: corners[(corner + 2) % 4], corner: corners[corner] };
      return;
    }
  }

  // as alças do objeto selecionado apanham-se com qualquer ferramenta
  const primaryItem = itemById(primary);
  if (primaryItem && selected.size === 1) {
    const knob = rotationHandle(primaryItem, scale);
    if (Math.hypot(knob.x - p.x, knob.y - p.y) <= screenToDoc(8)) {
      drag = { kind: "rotate", id: primaryItem.annotation.id, center: primaryItem.rotationCenter };
      return;
    }
  }
  const index = selected.size === 1 ? handleAt(primaryItem, p) : null;
  if (primaryItem && index !== null) {
    const isImage = unpack(primaryItem.annotation.shape).kind === "image";
    drag = { kind: "handle", id: primaryItem.annotation.id, index, keepAspect: isImage && !e.shiftKey };
    return;
  }

  if (tool === "select") {
    const id = await invoke<string | null>("hit_test", { point: p, tolerance: screenToDoc(4) });
    if (!id) {
      // no vazio: começa um laço (apanha quem tocar no retângulo); um simples clique limpa a seleção
      if (pointerIsDown) drag = { kind: "lasso", start: p, extend: e.shiftKey };
      else if (!e.shiftKey) select(null); // (o botão já foi largado enquanto se perguntava ao núcleo)
      return;
    }
    if (e.shiftKey) {
      select(id, true);
      return;
    }
    if (!selected.has(id)) select(id);
    else if (primary !== id) {
      primary = id;
      refreshPanels();
      redraw();
    }
    if (pointerIsDown && e.altKey) {
      // Alt + arrastar: fica uma cópia no sítio e arrasta-se a cópia
      const copies = await commit({ op: "insertCopies", annotations: selectedAnnotations(), dx: 0, dy: 0 });
      if (copies) selectMany(copies.createdAll);
    }
    if (pointerIsDown) drag = { kind: "move", ids: [...selected], start: p, box: selectionBox(source.view, selected) };
    return;
  }

  if (tool === "fill") {
    // Pintar: um clique pinta a zona de cor parecida (ou seleciona o «Pintado» que lá esteja)
    const painted = await paintAt(p, e.altKey);
    if (painted) select(painted);
    return;
  }

  if (tool === "ocr") {
    // Texto da imagem: um clique marca a linha (Shift junta); no vazio limpa as marcas
    clickBlock(blockAt(p, screenToDoc(3)), e.shiftKey);
    return;
  }

  if (tool === "stamp" || tool === "repair") {
    // um clique sobre um objeto que já existe seleciona-o (Alt desenha por cima); arrastar desenha um novo
    clickCandidate = e.altKey ? null : await invoke<string | null>("hit_test", { point: p, tolerance: screenToDoc(4) });
    select(null);
    if (pointerIsDown) drag = { kind: "draw", start: p };
    else await toolClick(p); // (o botão já foi largado enquanto se perguntava ao núcleo)
    return;
  }

  // Com uma ferramenta de desenho, clicar no objeto que está selecionado (o que se acabou de criar) ou noutro do
  // mesmo tipo da ferramenta não cria outro por cima: seleciona-o (as propriedades aparecem à direita) e pode-se
  // arrastá-lo. Só se cria um objeto novo ao clicar fora. Alt desenha por cima.
  if (!e.altKey) {
    const hit = await invoke<string | null>("hit_test", { point: p, tolerance: screenToDoc(4) });
    const kind = hit ? unpack(itemById(hit)!.annotation.shape).kind : null;
    const sameKind = kind !== null && (kind === tool || (tool === "text" && (kind === "textBox" || kind === "text")));
    if (hit && (selected.has(hit) || sameKind)) {
      if (!(selected.size === 1 && selected.has(hit))) select(hit);
      if (pointerIsDown) drag = { kind: "move", ids: [hit], start: p, box: selectionBox(source.view, selected) };
      return;
    }
  }

  if (tool === "step") {
    const result = await commit({ op: "addStep", center: p, radius: defaultStepRadius(), style: toolStyle("step") });
    if (result?.created) select(result.created);
    return;
  }
  select(null);
  if (pointerIsDown) drag = { kind: "draw", start: p };
  else if (tool === "text" || tool === "callout") {
    // (o botão já foi largado enquanto se perguntava ao núcleo: foi um clique, que cria a caixa de tamanho padrão)
    await beginTextEdit({ add: { op: "add", shape: tool === "callout" ? calloutPlaced(p, null) : defaultTextBox(p), style: toolStyle(tool) } });
  }
}

function onPointerMove(e: PointerEvent): void {
  if (source && tool === "area") return areaPointerMove(docPoint(e), { shift: e.shiftKey, alt: e.altKey });
  if (source && tool === "cutout") return cutPointerMove(docPoint(e));
  if (source && tool === "canvas") return canvasPointerMove(docPoint(e), e.altKey);
  if (!source || !drag) return;
  if (!dragMoved && Math.hypot(e.clientX - dragOrigin.x, e.clientY - dragOrigin.y) < DRAG_THRESHOLD) return;
  dragMoved = true;
  if (drag.kind === "lasso") {
    lasso = rectBetween(drag.start, docPoint(e));
    redraw();
    return;
  }
  const op = dragOp(drag, docPoint(e), e.altKey, e.ctrlKey || e.metaKey);
  if (op) sendPreview(op);
}

/// Carimbo e Reparo, um clique sem arrastar: seleciona o objeto que lá estava; sem nenhum, o Carimbo põe um do
/// tamanho habitual, centrado no clique.
async function toolClick(p: Point): Promise<void> {
  if (clickCandidate) {
    select(clickCandidate);
    return;
  }
  if (tool !== "stamp") return;
  const size = defaultStampSize();
  const shape: Shape = { stamp: { origin: { x: p.x - size / 2, y: p.y - size / 2 }, width: size, height: size, symbol: currentStamp() } };
  const result = await commit({ op: "add", shape, style: toolStyle("stamp") });
  if (result?.created) select(result.created);
}

function intersects(a: Rect, b: Rect): boolean {
  return a.x < b.x + b.width && b.x < a.x + a.width && a.y < b.y + b.height && b.y < a.y + a.height;
}

async function onPointerUp(e: PointerEvent): Promise<void> {
  if (source && tool === "area") {
    pointerIsDown = false;
    await areaPointerUp();
    return;
  }
  if (source && tool === "cutout") {
    pointerIsDown = false;
    await cutPointerUp();
    return;
  }
  if (source && tool === "canvas") {
    pointerIsDown = false;
    await canvasPointerUp();
    return;
  }
  pointerIsDown = false;
  const finished = drag;
  drag = null;
  gesture++;
  previewQueued = null;
  if (!source || !finished) return;
  if (finished.kind === "lasso") {
    const box = lasso;
    lasso = null;
    if (!dragMoved || !box) {
      if (!finished.extend) select(null);
      else redraw();
      return;
    }
    const touched = source.view.items.filter((i) => i.annotation.visible && intersects(i.worldBounds, box)).map((i) => i.annotation.id);
    selectMany(finished.extend ? [...selected, ...touched] : touched);
    return;
  }
  if (finished.kind === "draw" && (tool === "text" || tool === "callout")) {
    // Texto e Balão: o gesto dá o sítio (um clique sem arrastar cria uma caixa de tamanho padrão);
    // o objeto só passa a existir quando se acaba de escrever
    const p = docPoint(e);
    const tiny = Math.abs(p.x - finished.start.x) < 8 || Math.abs(p.y - finished.start.y) < 8;
    const shape =
      tool === "callout"
        ? calloutPlaced(finished.start, dragMoved ? p : null)
        : !dragMoved || tiny
          ? defaultTextBox(finished.start)
          : shapeFromDrag("text", finished.start, p)!;
    await beginTextEdit({ add: { op: "add", shape, style: toolStyle(tool) } });
    return;
  }
  const hadGuides = guides.x !== null || guides.y !== null;
  guides = { x: null, y: null };
  if (finished.kind === "draw" && (tool === "stamp" || tool === "repair")) {
    const p = docPoint(e);
    if (!dragMoved || (Math.abs(p.x - finished.start.x) < 8 && Math.abs(p.y - finished.start.y) < 8)) {
      // um clique (ou um arrasto minúsculo): não fica nada desenhado
      if (dragMoved) applyEditorView(await invoke<EditorView>("current_view"), true);
      await toolClick(finished.start);
      return;
    }
  }
  if (!dragMoved) {
    if (hadGuides) redraw();
    return; // foi só um clique: nada mudou
  }
  const op = dragOp(finished, docPoint(e), e.altKey, e.ctrlKey || e.metaKey);
  guides = { x: null, y: null };
  if (!op) return;
  const result = await commit(op);
  if (finished.kind === "draw" && result?.created) {
    select(result.created);
    // o tamanho arrastado passa a ser o dos próximos carimbos
    const made = itemById(result.created);
    if (tool === "stamp" && made) setDefaultStampSize(Math.max(made.bounds.width, made.bounds.height));
  }
}

// ---- Área de transferência, duplicar e ordem

/// Deslocamento de uma cópia colada no mesmo documento, para não ficar escondida por baixo do original.
const PASTE_OFFSET = 24;

interface ClipPayload {
  annotations: Annotation[];
  /// O número da área de transferência com que ficou a cópia: se mudou, entretanto copiou-se outra coisa.
  serial: number;
}

/// Os objetos do último «Copiar» feito no Toth.
let lastCopied: ClipPayload | null = null;

function selectedAnnotations(): Annotation[] {
  return source ? source.view.items.filter((i) => selected.has(i.annotation.id)).map((i) => i.annotation) : [];
}

/// Centro da parte do documento que se vê na janela (é onde entra o que se cola de fora).
function visibleCenter(): Point {
  const s = stage.getBoundingClientRect();
  const c = canvas.getBoundingClientRect();
  const x = (Math.max(s.left, c.left) + Math.min(s.right, c.right)) / 2;
  const y = (Math.max(s.top, c.top) + Math.min(s.bottom, c.bottom)) / 2;
  return docPoint(new MouseEvent("mousemove", { clientX: x, clientY: y }));
}

async function insertCopies(annotations: Annotation[], offset: number): Promise<void> {
  if (annotations.length === 0) return;
  const result = await commit({ op: "insertCopies", annotations, dx: offset, dy: offset });
  if (result) {
    setTool("select");
    selectMany(result.createdAll);
  }
}

async function pasteAnnotations(clip: ClipPayload): Promise<void> {
  if (!source) return;
  const sameDocument = clip.annotations.some((a) => itemById(a.id));
  await insertCopies(clip.annotations, sameDocument ? PASTE_OFFSET : 0);
}

/// Uma imagem de fora (de qualquer app, ou um ficheiro de imagem): fica dentro da captura, em `assets/`.
/// Entra sempre ao tamanho original, mesmo que seja maior do que a imagem em que se trabalha (decisão do autor): com o
/// ajuste automático ligado, a área de trabalho cresce para a mostrar.
async function pasteImage(blob: Blob): Promise<void> {
  if (!source) return;
  const bitmap = await createImageBitmap(blob);
  // (grava-se sempre em PNG, venha no formato que vier)
  const tmp = document.createElement("canvas");
  tmp.width = bitmap.width;
  tmp.height = bitmap.height;
  tmp.getContext("2d")!.drawImage(bitmap, 0, 0);
  const png = await new Promise<Blob | null>((resolve) => tmp.toBlob(resolve, "image/png"));
  if (!png) throw new Error("não foi possível converter a imagem");
  const asset = await invoke<string>("add_asset", new Uint8Array(await png.arrayBuffer()));
  source.assets.set(asset, bitmap);
  const width = bitmap.width, height = bitmap.height;
  const c = visibleCenter();
  const style = toolStyle("select");
  style.lineVisible = false;
  const result = await commit({ op: "add", shape: { image: { origin: { x: c.x - width / 2, y: c.y - height / 2 }, width, height, asset } }, style });
  if (result?.created) {
    setTool("select");
    select(result.created);
  }
}

/// Texto de fora: vira uma caixa de texto.
async function pasteText(text: string): Promise<void> {
  if (!source || !text) return;
  const size = toolFontSize("text");
  const lines = text.split("\n");
  const longest = Math.max(1, ...lines.map((l) => [...l].length));
  const width = Math.min(480, Math.max(140, longest * size * 0.6 + 20));
  const height = lines.length * size * 1.3 + 2 * PAD_Y;
  const c = visibleCenter();
  const style = toolStyle("select");
  style.lineVisible = false;
  const result = await commit({
    op: "add",
    shape: { textBox: { origin: { x: c.x - width / 2, y: c.y - height / 2 }, width, height, string: text, fontSize: size } },
    style,
  });
  if (result?.created) {
    setTool("select");
    select(result.created);
  }
}

/// O que se copiou por último, segundo o núcleo: o tamanho da imagem e o número da área de transferência.
interface CopiedImage {
  width: number;
  height: number;
  serial: number;
}
let lastImageCopied: CopiedImage | null = null;

/// Põe um PNG na área de transferência. Faz-se no lado Rust: o WebView só deixa escrever lá logo a seguir a um gesto
/// do utilizador, e desenhar a imagem demora mais do que isso.
async function copyPng(png: Uint8Array): Promise<CopiedImage> {
  const copied = await invoke<CopiedImage>("copy_image", png);
  lastImageCopied = copied;
  lastCopied = null;
  const note = $("copied");
  note.hidden = false;
  window.clearTimeout(copiedTimer);
  copiedTimer = window.setTimeout(() => (note.hidden = true), 2500);
  return copied;
}
let copiedTimer: number | undefined;

/// Uma cópia de cada vez (premir Ctrl+C várias vezes seguidas não as acumula).
let copying = false;

/// «Copiar»: a imagem final, com as anotações, para colar em qualquer app (decisão do autor), haja ou não objetos
/// selecionados. Os objetos selecionados ficam também guardados: ao colar no Toth, são eles que se colam.
/// Exceções: com a ferramenta Selecionar, os píxeis da seleção; com o Texto da imagem, as linhas reconhecidas.
/// «Cortar» copia do mesmo modo e tira os objetos selecionados.
async function copyCurrent(cut = false): Promise<void> {
  if (!source || copying) return;
  const annotations = structuredClone(selectedAnnotations());
  if (cut && annotations.length === 0) return;
  copying = true;
  try {
    if (!cut && tool === "ocr" && ocrBlocks().length > 0) return await copyRecognized();
    if (!cut && tool === "area" && areaSelection()) return await copyAreaPixels();
    const copied = await copyPng(await renderPng(source, 1));
    if (annotations.length > 0) lastCopied = { annotations, serial: copied.serial };
    if (cut) await removeSelected();
  } catch (err) {
    showError(`${L("Não foi possível copiar a imagem")}: ${String(err)}`);
  } finally {
    copying = false;
  }
}

/// O Ctrl+C e o Ctrl+X são do editor? (Não num campo de texto, nem com a Biblioteca, as Preferências, um aviso ou um
/// vídeo abertos.)
function copyIsOurs(target: EventTarget | null): boolean {
  if (!source || alertIsOpen() || libraryIsOpen() || prefsAreOpen() || videoBarPath()) return false;
  // (uma lista que ficou com o foco, como a da letra, não tem texto para copiar)
  return ![target, document.activeElement].some((t) => isTyping(t) && !(t instanceof HTMLSelectElement));
}

/// Copiar e cortar pelo menu Editar do sistema (o teclado passa por `onKeyDown`).
function onCopy(e: ClipboardEvent, cut: boolean): void {
  if (!copyIsOurs(e.target)) return;
  e.preventDefault();
  void copyCurrent(cut);
}

/// Os objetos copiados no Toth, se a área de transferência ainda for a dessa cópia (senão copiou-se outra coisa depois).
async function ownCopy(): Promise<ClipPayload | null> {
  if (!lastCopied) return null;
  return (await invoke<number>("clipboard_serial")) === lastCopied.serial ? lastCopied : null;
}

/// «Colar» (Ctrl+V): prefere os elementos do Toth; senão uma imagem; senão texto.
function onPaste(e: ClipboardEvent): void {
  if (!source || isTyping(e.target) || isTyping(document.activeElement)) return;
  const data = e.clipboardData;
  if (!data) return;
  e.preventDefault();
  // (o conteúdo só se pode ler durante o evento)
  const image = [...data.files].find((f) => f.type.startsWith("image/"));
  const text = data.getData("text/plain");
  const run = async () => {
    await leaveCanvasFirst();
    const own = await ownCopy();
    if (own) return pasteAnnotations(own);
    if (image) return pasteImage(image);
    return pasteText(text);
  };
  run().catch((err) => showError(`Não foi possível colar: ${String(err)}`));
}

/// «Colar» pelo menu: o que foi copiado no Toth; sem isso, tenta ler a área de transferência do sistema.
async function pasteFromMenu(): Promise<void> {
  await leaveCanvasFirst();
  try {
    const own = await ownCopy();
    if (own) return await pasteAnnotations(own);
    for (const item of await navigator.clipboard.read()) {
      const type = item.types.find((t) => t.startsWith("image/"));
      if (type) return await pasteImage(await item.getType(type));
      if (item.types.includes("text/plain")) return await pasteText(await (await item.getType("text/plain")).text());
    }
  } catch {
    showError("Não foi possível ler a área de transferência. Use Ctrl+V.");
  }
}

async function duplicateSelected(): Promise<void> {
  await insertCopies(selectedAnnotations(), PASTE_OFFSET);
}

function selectAll(): void {
  if (source) selectMany(source.view.items.filter((i) => i.annotation.visible).map((i) => i.annotation.id));
}

// ---- Menu do botão direito

interface MenuEntry {
  label: string;
  hint?: string;
  enabled: boolean;
  run: () => void;
}

function closeMenu(): void {
  $("context-menu").hidden = true;
}

function showMenu(x: number, y: number, entries: (MenuEntry | null)[]): void {
  const menu = $("context-menu");
  menu.replaceChildren();
  for (const entry of entries) {
    if (!entry) {
      menu.append(document.createElement("hr"));
      continue;
    }
    const button = document.createElement("button");
    button.type = "button";
    button.disabled = !entry.enabled;
    button.dataset.label = entry.label;
    const label = document.createElement("span");
    label.textContent = entry.label;
    const hint = document.createElement("span");
    hint.className = "hint";
    hint.textContent = entry.hint ?? "";
    button.append(label, hint);
    button.addEventListener("click", () => {
      closeMenu();
      entry.run();
    });
    menu.append(button);
  }
  menu.hidden = false;
  // não sair da janela
  const r = menu.getBoundingClientRect();
  menu.style.left = `${Math.max(4, Math.min(x, window.innerWidth - r.width - 4))}px`;
  menu.style.top = `${Math.max(4, Math.min(y, window.innerHeight - r.height - 4))}px`;
}

/// Botão direito: seleciona o objeto sob o rato e abre o menu.
async function onContextMenu(e: MouseEvent): Promise<void> {
  e.preventDefault();
  if (!source) return;
  await finishTextEdit(false);
  const id = await invoke<string | null>("hit_test", { point: docPoint(e), tolerance: screenToDoc(4) });
  if (id && !selected.has(id)) select(id);
  else if (!id) select(null);
  const any = selected.size > 0;
  const single = selected.size === 1 ? itemById(primary) : undefined;
  const canEdit = !!single && TEXT_KINDS.includes(unpack(single.annotation.shape).kind);
  const ids = [...selected];
  showMenu(e.clientX, e.clientY, [
    { label: "Editar texto", hint: "Enter", enabled: canEdit, run: () => void beginTextEdit({ id: primary! }) },
    null,
    { label: "Cortar", hint: "Ctrl+X", enabled: any, run: () => void copyCurrent(true) },
    { label: "Copiar", hint: "Ctrl+C", enabled: true, run: () => void copyCurrent() },
    { label: "Colar", hint: "Ctrl+V", enabled: true, run: () => void pasteFromMenu() },
    { label: "Duplicar", hint: "Ctrl+D", enabled: any, run: () => void duplicateSelected() },
    { label: "Apagar", hint: "Delete", enabled: any, run: () => void removeSelected() },
    null,
    { label: "Agrupar", hint: "Ctrl+G", enabled: selected.size > 1, run: () => void groupSelected(true) },
    { label: "Desagrupar", hint: "Ctrl+Shift+G", enabled: source.view.items.some((i) => selected.has(i.annotation.id) && i.annotation.group), run: () => void groupSelected(false) },
    null,
    { label: "Trazer para a frente", enabled: !!single, run: () => void commit({ op: "bringToFront", id: primary! }) },
    { label: "Enviar para trás", enabled: !!single, run: () => void commit({ op: "sendToBack", id: primary! }) },
    null,
    { label: "Rodar 90°", enabled: any, run: () => void commit({ op: "rotateBy", ids, degrees: 90 }) },
  ]);
}

// ---- Painéis

/// O estilo que as propriedades mostram: o do objeto selecionado, ou o da ferramenta de desenho ativa.
function shownStyle(): Style | null {
  const item = itemById(primary);
  if (item) return item.annotation.style;
  return tool === "select" || tool === "ocr" || tool === "area" || tool === "canvas" ? null : toolStyle(tool);
}

// ---- Disposição, Carimbo, Reparo e Texto da imagem (painel da direita)

/// A cor com que as células do seletor de carimbos estão desenhadas (refazem-se quando muda).
let stampGridColor = "";
let stampImages: string[] = [];

/// Escolhe o carimbo: passa a ser o da ferramenta e, se há um carimbo selecionado, troca-lhe o símbolo.
async function chooseStamp(symbol: string): Promise<void> {
  setCurrentStamp(symbol);
  const item = itemById(primary);
  const shape = item ? unpack(item.annotation.shape) : null;
  if (item && shape?.kind === "stamp" && shape.data.symbol !== symbol) {
    await commit({ op: "setShape", id: item.annotation.id, shape: { stamp: { ...shape.data, symbol } } });
  }
  refreshSidePanels();
}

/// Um carimbo importado entra logo como imagem, ao centro do que se vê, com o tamanho habitual no lado maior.
async function placeStampImage(name: string): Promise<void> {
  if (!source) return;
  try {
    const placed = await invoke<{ asset: string; width: number; height: number }>("stamp_place", { name });
    const k = defaultStampSize() / Math.max(placed.width, placed.height, 1);
    const [w, h] = [placed.width * k, placed.height * k];
    const c = visibleCenter();
    const result = await commit({ op: "add", shape: { image: { origin: { x: c.x - w / 2, y: c.y - h / 2 }, width: w, height: h, asset: placed.asset } }, style: defaultStyle() });
    if (result?.created) {
      setTool("select");
      select(result.created);
    }
  } catch (err) {
    showError(String(err));
  }
}

async function refreshStampImages(): Promise<void> {
  stampImages = await invoke<string[]>("stamp_list").catch(() => []);
  const grid = $("stamp-images");
  grid.replaceChildren();
  for (const name of stampImages) {
    const cell = document.createElement("button");
    cell.type = "button";
    cell.className = "stamp-cell";
    cell.title = name;
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    cell.append(img);
    void invoke<ArrayBuffer | number[]>("stamp_image", { name }).then((raw) => {
      const bytes = raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw);
      img.src = URL.createObjectURL(new Blob([bytes.buffer as ArrayBuffer], { type: "image/png" }));
    });
    cell.addEventListener("click", () => void placeStampImage(name));
    cell.addEventListener("contextmenu", (e) => {
      e.preventDefault();
      showMenu(e.clientX, e.clientY, [
        { label: L("Remover da biblioteca de carimbos"), enabled: true, run: () => void invoke("stamp_remove", { name }).then(refreshStampImages, (err) => showError(String(err))) },
      ]);
    });
    grid.append(cell);
  }
}

async function importStampImages(): Promise<void> {
  const picked = await open({ multiple: true, title: L("Escolha imagens para usar como carimbos (PNG, JPEG, HEIC, SVG…)"), filters: [{ name: L("Imagens"), extensions: ["png", "jpg", "jpeg", "bmp", "gif", "webp"] }] });
  const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
  if (paths.length === 0) return;
  await invoke("stamp_import", { paths }).catch((err) => showError(String(err)));
  await refreshStampImages();
}

/// O Reparo selecionado (ou o próximo) passa a preencher ou a clonar.
async function chooseRepairMode(clone: boolean): Promise<void> {
  setRepairClones(clone);
  const item = itemById(primary);
  const shape = item ? unpack(item.annotation.shape) : null;
  if (item && shape && (shape.kind === "patch" || shape.kind === "clone") && (shape.kind === "clone") !== clone) {
    const { origin, width, height } = shape.data;
    const next: Shape = clone ? { clone: { origin, width, height, source: { x: origin.x - Math.abs(width) - 12, y: origin.y } } } : { patch: { origin, width, height } };
    await commit({ op: "setShape", id: item.annotation.id, shape: next });
  }
  refreshSidePanels();
}

/// Mostra as secções que fazem sentido para a seleção e para a ferramenta, e põe-nas em dia.
function refreshSidePanels(): void {
  const item = itemById(primary);
  const kind = item ? unpack(item.annotation.shape).kind : null;
  const none = selected.size === 0;

  // disposição: alinhar e distribuir os objetos selecionados uns pelos outros, e agrupar. Só com vários objetos:
  // pôr um objeto sozinho em relação à área de trabalho não faz falta nas anotações (decisão do autor)
  const many = selected.size > 1;
  const grouped = !!source?.view.items.some((i) => selected.has(i.annotation.id) && i.annotation.group);
  $("arrange").hidden = !source || !(many || grouped);
  $("arrange-hint").hidden = !many;
  for (const id of ["align-left", "align-top", "distribute-h"]) $(id).parentElement!.hidden = !many;
  for (const id of ["distribute-h", "distribute-v"]) $<HTMLButtonElement>(id).disabled = selected.size < 3;
  $<HTMLButtonElement>("group").disabled = !many;
  $<HTMLButtonElement>("ungroup").disabled = !grouped;

  // carimbo: com um carimbo selecionado, ou com a ferramenta e nada selecionado
  const stampShown = !!source && (kind === "stamp" || (none && tool === "stamp"));
  $("stamp-panel").hidden = !stampShown;
  if (stampShown) {
    const shape = item ? unpack(item.annotation.shape) : null;
    const current = shape?.kind === "stamp" ? shape.data.symbol : currentStamp();
    const color = cssColor((item?.annotation.style ?? toolStyle("stamp")).colorHex);
    if (color !== stampGridColor) {
      stampGridColor = color;
      $("stamp-symbols").replaceChildren(...STAMP_SYMBOLS.map((s) => stampCell(`sf:${s}`, color)));
      $("stamp-emoji").replaceChildren(...STAMP_EMOJI.map((s) => stampCell(s, color)));
      for (const cell of document.querySelectorAll<HTMLButtonElement>("#stamp-symbols .stamp-cell, #stamp-emoji .stamp-cell")) {
        cell.addEventListener("click", () => void chooseStamp(cell.dataset.stamp!));
      }
    }
    for (const cell of document.querySelectorAll<HTMLElement>("#stamp-symbols .stamp-cell, #stamp-emoji .stamp-cell")) {
      cell.setAttribute("aria-pressed", String(cell.dataset.stamp === current));
    }
    const text = $<HTMLInputElement>("stamp-text");
    if (document.activeElement !== text) text.value = current.startsWith("sf:") || (STAMP_EMOJI as readonly string[]).includes(current) ? "" : current;
    $("stamp-size-row").hidden = !none;
    $<HTMLInputElement>("stamp-size").value = String(Math.min(512, Math.max(16, defaultStampSize())));
    $("stamp-size-value").textContent = String(Math.round(defaultStampSize()));
  }

  // reparo: preencher ou clonar
  const repairShown = !!source && (kind === "patch" || kind === "clone" || (none && tool === "repair"));
  $("repair-panel").hidden = !repairShown;
  if (repairShown) {
    const clone = kind ? kind === "clone" : repairClones();
    for (const b of $("repair-mode").querySelectorAll<HTMLElement>("button")) b.setAttribute("aria-pressed", String((b.dataset.clone === "1") === clone));
    $("repair-hint").textContent = clone
      ? L("A região é coberta com o que está por baixo noutro sítio: arraste a alça verde (a origem) para escolher de onde copiar.")
      : L("A região é preenchida a partir do que a rodeia (apaga o que lá está). Funciona melhor em fundos lisos ou com gradientes.");
  }

  $("ocr-panel").hidden = !source || tool !== "ocr" || !none;
  // etapa: com uma etapa selecionada, ou com a ferramenta e nada selecionado
  const stepShown = !!source && (kind === "step" || (none && tool === "step"));
  $("step-panel").hidden = !stepShown;
  if (stepShown) {
    const style = item?.annotation.style ?? toolStyle("step");
    const shape = item ? unpack(item.annotation.shape) : null;
    $<HTMLInputElement>("step-text-color").value = colorValue(style.text.colorHex, "#ffffff");
    const radius = item ? item.bounds.width / 2 : defaultStepRadius();
    $<HTMLInputElement>("step-size").value = String(Math.min(100, Math.round(radius)));
    $("step-size-value").textContent = String(Math.round(radius));
    $<HTMLSelectElement>("step-format").value = style.stepFormat;
    $("step-number-row").hidden = !item;
    const number = $<HTMLInputElement>("step-number");
    if (shape?.kind === "step" && document.activeElement !== number) number.value = String(shape.data.number);
    const upcoming = source!.view.upcomingStep;
    const next = $<HTMLInputElement>("step-next");
    if (document.activeElement !== next) next.value = String(upcoming);
    $("step-next-label").textContent = L("Próxima etapa: %@", stepLabel(style.stepFormat, upcoming));
  }

  // área de trabalho e imagem: com a Tela, ou com Mover e nada selecionado
  const canvasShown = !!source && none && (tool === "canvas" || tool === "select");
  $("canvas-panel").hidden = !canvasShown;
  if (canvasShown) refreshCanvasPanel(tool === "canvas");

  $("area-panel").hidden = !source || tool !== "area" || !none;
  $("paint-panel").hidden = !source || !(none && tool === "fill");
  $("cutout-panel").hidden = !source || tool !== "cutout" || !none;
  refreshCutPanel(!$("cutout-panel").hidden);
  refreshAreaPanel();
}

/// Muda o estilo do selecionado (um passo de desfazer) ou, sem seleção, o padrão da ferramenta ativa.
async function changeStyle(change: (style: Style) => void): Promise<void> {
  const base = shownStyle();
  if (!base) return;
  const style = structuredClone(base);
  change(style);
  const item = itemById(primary);
  if (item) {
    await commit({ op: "setStyle", ids: [...selected], style });
    const owner = toolForShape(unpack(item.annotation.shape).kind);
    if (owner) setToolStyle(owner, style);
  } else if (tool !== "select") {
    setToolStyle(tool, style);
    refreshPanels();
  }
}

/// Etapas, linhas curvas, estilos rápidos e Tela.
function bindDetails(): void {
  // etapa: cor do número, tamanho, formato, este número e o próximo
  $("step-text-color").addEventListener("change", () => void changeStyle((s) => (s.text.colorHex = $<HTMLInputElement>("step-text-color").value.toUpperCase())));
  $("step-format").addEventListener("change", () => void changeStyle((s) => (s.stepFormat = $<HTMLSelectElement>("step-format").value)));
  const stepSize = async (final: boolean) => {
    const radius = Number($<HTMLInputElement>("step-size").value);
    $("step-size-value").textContent = String(radius);
    setDefaultStepRadius(radius);
    const steps = source?.view.items.filter((i) => selected.has(i.annotation.id) && unpack(i.annotation.shape).kind === "step").map((i) => i.annotation.id) ?? [];
    if (steps.length === 0) return;
    const op: EditOp = { op: "setStepRadius", ids: steps, radius };
    if (final) await commit(op);
    else applyEditorView(await invoke<EditorView>("preview_edit", { op }), false);
  };
  $("step-size").addEventListener("input", () => void stepSize(false));
  $("step-size").addEventListener("change", () => void stepSize(true));
  $("step-number").addEventListener("change", () => {
    const n = Number($<HTMLInputElement>("step-number").value);
    if (primary && Number.isFinite(n)) void commit({ op: "setStepNumber", id: primary, number: Math.max(0, Math.round(n)) });
  });
  $("step-next").addEventListener("change", () => {
    const n = Number($<HTMLInputElement>("step-next").value);
    if (Number.isFinite(n)) void commit({ op: "setNextStep", number: Math.max(0, Math.round(n)) });
  });
  $("step-restart").addEventListener("click", () => void commit({ op: "setNextStep", number: 1 }));

  // linha ou seta curva: muda as selecionadas e fica para as próximas da mesma ferramenta
  $("prop-curved").addEventListener("change", () => {
    const on = $<HTMLInputElement>("prop-curved").checked;
    const lines = source?.view.items.filter((i) => selected.has(i.annotation.id) && ["line", "arrow", "curve", "curvedArrow"].includes(unpack(i.annotation.shape).kind)) ?? [];
    const kinds = lines.length > 0 ? lines.map((i) => unpack(i.annotation.shape).kind) : [tool];
    if (kinds.some((k) => k === "line" || k === "curve")) setCurvedDefault("line", on);
    if (kinds.some((k) => k === "arrow" || k === "curvedArrow")) setCurvedDefault("arrow", on);
    if (lines.length > 0) void commit({ op: "setCurved", ids: lines.map((i) => i.annotation.id), on });
  });

  initQuickStyles({
    current: () => {
      const item = itemById(primary);
      const owner = item ? toolForShape(unpack(item.annotation.shape).kind) : ["select", "area", "canvas", "ocr"].includes(tool) ? null : tool;
      if (!owner || !source) return null;
      return { tool: owner, style: item ? item.annotation.style : toolStyle(owner), fontSize: item ? (item.fontSize ?? null) : toolFontSize(owner) };
    },
    apply: (q) => {
      const chosen = source?.view.items.filter((i) => selected.has(i.annotation.id)) ?? [];
      setToolStyle(q.tool, structuredClone(q.style));
      if (q.values.fontSize) setToolFontSize(q.tool, q.values.fontSize);
      if (chosen.length > 0 && chosen.every((i) => toolForShape(unpack(i.annotation.shape).kind) === q.tool)) {
        // ao que está selecionado, se for dessa ferramenta
        void commit({ op: "setStyle", ids: [...selected], style: structuredClone(q.style) }).then(() => {
          if (q.values.fontSize && itemById(primary)?.fontSize != null) return commit({ op: "setFontSize", ids: [...selected], size: q.values.fontSize });
        });
        return;
      }
      // senão passa para a ferramenta dele, com esse estilo como padrão
      select(null);
      setTool(q.tool);
    },
    showMenu,
    askName: async (current) => {
      const answer = await showSheet({
        title: L("Nome do estilo rápido"),
        input: current,
        buttons: [
          { id: "cancel", label: L("Cancelar"), cancel: true },
          { id: "ok", label: "OK", primary: true },
        ],
      });
      return answer.button === "ok" ? answer.text : null;
    },
  });

  initCanvasTool({
    view: () => source?.view ?? null,
    preview: sendCanvasPreview,
    commit,
    depth: () => undoDepth,
    undoTo: async (depth) => {
      for (let i = 0; i < 300 && undoDepth > depth; i++) await undoRedo("undo");
    },
    leave: () => setTool("select"),
    redraw,
    screenToDoc,
  });
}

/// A Tela mostra o gesto enquanto decorre: um pedido de cada vez ao núcleo; o mais recente fica à espera.
let canvasPreviewBusy = false;
let canvasPreviewQueued: EditOp | null = null;
function sendCanvasPreview(op: EditOp): void {
  if (canvasPreviewBusy) {
    canvasPreviewQueued = op;
    return;
  }
  canvasPreviewBusy = true;
  invoke<EditorView>("preview_edit", { op })
    .then((result) => {
      if (canvasDragging()) applyEditorView(result, false);
    })
    .catch((err) => showError(String(err)))
    .finally(() => {
      canvasPreviewBusy = false;
      const next = canvasPreviewQueued;
      canvasPreviewQueued = null;
      if (next && canvasDragging()) sendCanvasPreview(next);
    });
}

function bindSidePanels(): void {
  const edges: Record<string, AlignEdge> = { "align-left": "left", "align-center": "center", "align-right": "right", "align-top": "top", "align-middle": "middle", "align-bottom": "bottom" };
  for (const [id, edge] of Object.entries(edges)) $(id).addEventListener("click", () => void commit({ op: "align", ids: [...selected], edge }));
  $("distribute-h").addEventListener("click", () => void commit({ op: "distribute", ids: [...selected], horizontal: true }));
  $("distribute-v").addEventListener("click", () => void commit({ op: "distribute", ids: [...selected], horizontal: false }));
  $("group").addEventListener("click", () => void groupSelected(true));
  $("ungroup").addEventListener("click", () => void groupSelected(false));

  $("stamp-size").addEventListener("input", () => {
    setDefaultStampSize(Number($<HTMLInputElement>("stamp-size").value));
    $("stamp-size-value").textContent = String(Math.round(defaultStampSize()));
  });
  $("stamp-text").addEventListener("change", () => {
    // um emoji ou texto curto: ficam os primeiros 8 caracteres
    const text = [...$<HTMLInputElement>("stamp-text").value.trim()].slice(0, 8).join("");
    if (text) void chooseStamp(text);
  });
  $("stamp-import").addEventListener("click", () => void importStampImages());
  for (const b of $("repair-mode").querySelectorAll<HTMLElement>("button")) b.addEventListener("click", () => void chooseRepairMode(b.dataset.clone === "1"));
  void refreshStampImages();
}

/// Agrupa os selecionados (dois ou mais), ou separa os grupos a que pertencem.
async function groupSelected(group: boolean): Promise<void> {
  if (group ? selected.size < 2 : selected.size === 0) return;
  await commit({ op: group ? "group" : "ungroup", ids: [...selected] });
}

/// Cor num controlo de cor (`#rrggbb`, sem transparência).
function colorValue(hex: string | undefined, fallback: string): string {
  return /^#[0-9a-fA-F]{6}/.test(hex ?? "") ? hex!.slice(0, 7).toLowerCase() : fallback;
}

function refreshProperties(): void {
  refreshSidePanels();
  refreshQuickStyles();
  const style = shownStyle();
  $("properties").hidden = !style || !source;
  if (!style) return;
  const item = itemById(primary);
  const kind = item ? unpack(item.annotation.shape).kind : null;
  $("properties-target").textContent = item
    ? selected.size > 1
      ? `${selected.size} elementos selecionados`
      : item.kindName
    : tool === "canvas"
      ? canvasSubtitle()
      : "Padrão para novos elementos";
  // só aparecem as secções que fazem sentido para o objeto (ou para a ferramenta)
  const isBox = kind ? BOX_KINDS.includes(kind) : BOX_TOOLS.includes(tool);
  const hasText = kind ? TEXT_KINDS.includes(kind) : BOX_TOOLS.includes(tool);
  for (const el of document.querySelectorAll<HTMLElement>("#properties [data-for]")) {
    el.hidden = el.dataset.for === "box" ? !isBox : !hasText;
  }

  // linha ou seta: reta ou curva (a escolha fica também para as próximas)
  const lineLike = kind ? ["line", "arrow", "curve", "curvedArrow"].includes(kind) : tool === "line" || tool === "arrow";
  $("curved-row").hidden = !lineLike;
  if (lineLike) $<HTMLInputElement>("prop-curved").checked = kind ? kind === "curve" || kind === "curvedArrow" : curvedDefault(tool as "line" | "arrow");

  // a rotação é do objeto, não da ferramenta
  $("rotation-row").hidden = !item;
  if (item && document.activeElement !== propRotation) propRotation.value = String(Math.round(item.annotation.rotation * 10) / 10);

  propColor.value = colorValue(style.colorHex, "#ff3b30");
  propLineVisible.checked = style.lineVisible;
  propWidth.value = String(Math.round(style.lineWidth));
  $("prop-width-value").textContent = String(Math.round(style.lineWidth));
  propOpacity.value = String(Math.round(style.opacity * 100));
  $("prop-opacity-value").textContent = `${Math.round(style.opacity * 100)}%`;
  propShadow.checked = style.shadow;
  propFillOn.checked = !!style.fillHex;
  propFill.value = colorValue(style.fillHex, "#ffffff");

  const f = style.text;
  // (uma fonte guardada que não está na lista aparece na mesma)
  if (f.fontName && ![...propFont.options].some((o) => o.value === f.fontName)) propFont.add(new Option(f.fontName, f.fontName));
  propFont.value = f.fontName ?? "";
  const size = item ? (item.fontSize ?? 20) : toolFontSize(tool);
  if (document.activeElement !== propSize) propSize.value = String(Math.round(size));
  propBold.checked = f.bold;
  propItalic.checked = f.italic;
  propUnderline.checked = f.underline;
  propTextColor.value = colorValue(f.colorHex, "#1c1c1e");
  propAlign.value = f.align;
  propVAlign.value = f.vAlign;
  propList.value = f.list;
}

/// O estilo com o que está nos controlos.
function styleFromControls(base: Style): Style {
  const style: Style = {
    ...structuredClone(base),
    colorHex: propColor.value.toUpperCase(),
    lineVisible: propLineVisible.checked,
    lineWidth: Number(propWidth.value),
    opacity: Number(propOpacity.value) / 100,
    shadow: propShadow.checked,
  };
  if (propFillOn.checked) style.fillHex = propFill.value.toUpperCase();
  else delete style.fillHex;
  const text = style.text;
  if (propFont.value) text.fontName = propFont.value;
  else delete text.fontName;
  text.bold = propBold.checked;
  text.italic = propItalic.checked;
  text.underline = propUnderline.checked;
  text.align = propAlign.value as Style["text"]["align"];
  text.vAlign = propVAlign.value as Style["text"]["vAlign"];
  text.list = propList.value as Style["text"]["list"];
  // a cor do texto só fica guardada se foi escolhida (sem ela vale a cor padrão)
  if (base.text.colorHex || propTextColor.value !== "#1c1c1e") text.colorHex = propTextColor.value.toUpperCase();
  return style;
}

/// O tamanho da letra mudou no painel.
async function onFontSizeChange(): Promise<void> {
  const size = Math.min(400, Math.max(4, Number(propSize.value) || 0));
  if (!size) return;
  const item = itemById(primary);
  if (!item) {
    if (tool !== "select") setToolFontSize(tool, size);
    return;
  }
  await commit({ op: "setFontSize", ids: [...selected], size });
  const owner = toolForShape(unpack(item.annotation.shape).kind);
  if (owner) setToolFontSize(owner, size);
}

/// Uma propriedade mudou. `final`: o utilizador largou o controlo (fica um passo de desfazer);
/// enquanto arrasta, só se mostra como fica.
async function onPropertyChange(final: boolean): Promise<void> {
  const base = shownStyle();
  if (!base) return;
  const style = styleFromControls(base);
  $("prop-width-value").textContent = String(style.lineWidth);
  $("prop-opacity-value").textContent = `${Math.round(style.opacity * 100)}%`;
  const item = itemById(primary);
  if (!item) {
    if (tool !== "select") setToolStyle(tool, style);
    return;
  }
  const op: EditOp = { op: "setStyle", ids: [...selected], style };
  if (!final) {
    try {
      applyEditorView(await invoke<EditorView>("preview_edit", { op }), false);
    } catch (err) {
      showError(String(err));
    }
    return;
  }
  await commit(op);
  // editar um elemento atualiza o padrão da ferramenta que o cria
  const owner = toolForShape(unpack(item.annotation.shape).kind);
  if (owner) setToolStyle(owner, style);
}

/// Texto curto que distingue a camada na lista (o texto escrito, o número da etapa…).
function layerDetail(item: ItemView): string {
  const a = item.annotation;
  const shape = unpack(a.shape);
  if (shape.kind === "step") return item.stepLabel ?? String(shape.data.number);
  if (shape.kind === "text" || shape.kind === "textBox" || shape.kind === "callout") return shape.data.string;
  if (shape.kind === "stamp" && !shape.data.symbol.startsWith("sf:")) return shape.data.symbol;
  return a.caption;
}

function refreshLayers(): void {
  if (!source) return;
  layers.replaceChildren();
  // de cima para baixo, como na lista de camadas do Mac
  for (const item of [...source.view.items].reverse()) {
    const a = item.annotation;
    const li = document.createElement("li");
    if (!a.visible) li.classList.add("hidden-layer");
    if (selected.has(a.id)) li.classList.add("selected");

    const eye = document.createElement("button");
    eye.type = "button";
    eye.title = a.visible ? "Ocultar" : "Mostrar";
    setIcon(eye, a.visible ? "eye" : "eyeOff");
    eye.addEventListener("click", () => void commit({ op: "setVisible", id: a.id, visible: !a.visible }));

    const label = document.createElement("span");
    label.className = "label";
    const detail = layerDetail(item).replace(/\s+/g, " ").trim();
    label.textContent = item.stepLabel ? L("Etapa %@", item.stepLabel) : detail ? `${L(item.kindName)}: ${detail}` : L(item.kindName);
    label.addEventListener("click", (e) => select(a.id, e.shiftKey));

    const trash = document.createElement("button");
    trash.type = "button";
    trash.title = "Remover";
    setIcon(trash, "trash");
    trash.addEventListener("click", () => void commit({ op: "remove", ids: [a.id] }));

    li.append(eye, label, trash);
    layers.append(li);
  }
  noLayers.textContent = L("Sem anotações.");
  noLayers.hidden = source.view.items.length > 0;
}

function refreshPanels(): void {
  refreshProperties();
  refreshLayers();
}

/// A confirmação da Tela em curso (ao sair dela): o que se cola a seguir espera por ela.
let leavingCanvas: Promise<void> = Promise.resolve();

/// Antes de juntar objetos ao documento: com a Tela aberta, sai-se dela (o corte confirma-se e a área passa a poder
/// crescer). Se se colasse com a Tela aberta, o objeto colado fora da área seria descartado ao sair.
async function leaveCanvasFirst(): Promise<void> {
  if (tool === "canvas") setTool("select");
  await leavingCanvas;
}

function setTool(next: Tool): void {
  const before = tool;
  tool = next;
  // Texto da imagem: reconhece ao entrar; ao sair, as marcas desaparecem
  if (before === "ocr" && next !== "ocr") leaveOcr();
  if (before === "area" && next !== "area") clearAreaSelection();
  // Tela: ao entrar guarda-se onde se estava (para cancelar) e alarga-se a vista; ao sair confirma-se
  if (before === "canvas" && next !== "canvas") {
    shownRect = null;
    leavingCanvas = confirmCanvas();
    scale = fitScale();
  }
  if (next === "canvas" && before !== "canvas" && source) {
    select(null);
    setCanvasTarget("area");
    enterCanvas();
    shownRect = canvasShownRect(source.view);
    scale = fitScale();
  }
  if (next === "ocr" && before !== "ocr" && source) {
    select(null);
    void recognize();
  }
  for (const button of $("tools").querySelectorAll("button")) {
    button.setAttribute("aria-pressed", String(button.dataset.tool === tool));
  }
  canvas.style.cursor = tool === "select" || tool === "ocr" ? "default" : "crosshair";
  refreshProperties();
  redraw();
}

/// Esc em dois tempos: com uma ferramenta de desenho, volta a Mover; em Mover, limpa a seleção.
function escape(): void {
  if (!$("context-menu").hidden) return closeMenu();
  // Tela: Esc desfaz tudo o que se fez desde que se entrou e volta a Mover
  if (tool === "canvas") return void cancelCanvas();
  // com uma área selecionada, Esc limpa-a primeiro
  if (tool === "area" && areaSelection()) return clearAreaSelection();
  if (tool !== "select") setTool("select");
  else select(null);
}

// ---- Abrir, exportar e arranque

async function openPath(path: string): Promise<void> {
  // abrir outra coisa a meio de anotar um vídeo conclui primeiro a anotação
  if (isAnnotating() && path !== annotationsPath()) await finishAnnotating();
  // os vídeos abrem na barra do vídeo (ou, num sistema que não leia vídeo, no leitor simples), por cima deste editor
  if (isVideoPath(path)) {
    if (!(await openVideoBar(path))) await openVideo(path);
    return;
  }
  // (abrir uma captura com um vídeo à vista: o vídeo dá-lhe o lugar)
  closeVideoBar();
  try {
    source = await loadCapture(path);
  } catch (err) {
    showError(`${L("Não foi possível abrir a captura")}: ${String(err)}`);
    return;
  }
  selected.clear();
  primary = null;
  empty.hidden = true;
  canvasWrap.hidden = false;
  $<HTMLButtonElement>("export").disabled = false;
  $<HTMLButtonElement>("undo").disabled = true;
  $<HTMLButtonElement>("redo").disabled = true;
  $("name").textContent = source.view.name;
  if (tool === "ocr") setTool("select");
  refreshPanels();
  setScale(fitScale());
  void refreshStrip();
}

/// O editor fica sem captura (a que estava aberta foi para a Reciclagem).
function closeCapture(): void {
  source = null;
  selected.clear();
  primary = null;
  empty.hidden = false;
  canvasWrap.hidden = true;
  $<HTMLButtonElement>("export").disabled = true;
  $<HTMLButtonElement>("undo").disabled = true;
  $<HTMLButtonElement>("redo").disabled = true;
  $("name").textContent = "";
  $("size").textContent = "";
  refreshPanels();
  markStripCurrent();
}

/// O nome de uma captura ou de um vídeo, sem a pasta nem a extensão.
function stemOf(path: string): string {
  const file = path.split(/[\\/]/).pop() ?? path;
  return file.replace(/\.[^.]+$/, "");
}

/// «Renomear…»: pergunta o nome novo e muda-o. Se era o que estava aberto, volta a abrir-se com o nome novo.
async function renameItem(path: string): Promise<void> {
  const current = stemOf(path);
  let wanted = current;
  for (;;) {
    const answer = await showSheet({
      title: L("Renomear"),
      input: wanted,
      buttons: [
        { id: "cancel", label: L("Cancelar"), cancel: true },
        { id: "ok", label: L("Renomear"), primary: true },
      ],
    });
    if (answer.button !== "ok") return;
    wanted = answer.text;
    if (wanted.trim() === current) return;
    const wasOpen = (videoBarPath() ?? source?.view.path ?? null) === path;
    try {
      // (a meio de escrever num objeto, o texto fica primeiro guardado)
      if (wasOpen && editing) await finishTextEdit(false);
      const renamed = await invoke<string>("library_rename", { path, name: wanted });
      if (wasOpen) await openPath(renamed);
      await refreshStrip();
      if (libraryIsOpen()) await openLibrary();
      return;
    } catch (err) {
      // (nome já usado ou com caracteres que não servem: diz porquê e deixa corrigir)
      await showMessage(L("Não foi possível mudar o nome"), L(String(err)), L("Fechar"));
    }
  }
}

/// «Imagem em branco…»: pergunta o tamanho e o fundo, cria a captura vazia e abre-a.
async function newBlankImage(): Promise<void> {
  let size = localStorage.getItem(NEW_SIZE_KEY) ?? "1280 × 720";
  for (;;) {
    const answer = await showSheet({
      title: L("Imagem em branco"),
      text: L("Tamanho em píxeis (largura × altura):"),
      input: size,
      checkbox: { label: L("Fundo transparente"), enabled: true },
      buttons: [
        { id: "cancel", label: L("Cancelar"), cancel: true },
        { id: "ok", label: L("Criar"), primary: true },
      ],
    });
    if (answer.button !== "ok") return;
    size = answer.text;
    const numbers = size.match(/\d+/g)?.map(Number) ?? [];
    try {
      if (numbers.length !== 2) throw L("Escreva a largura e a altura, por exemplo 1280 × 720.");
      const path = await invoke<string>("new_blank_capture", { width: numbers[0], height: numbers[1], transparent: answer.checked });
      localStorage.setItem(NEW_SIZE_KEY, `${numbers[0]} × ${numbers[1]}`);
      await refreshStrip();
      await openPath(path);
      return;
    } catch (err) {
      await showMessage(L("Não foi possível criar a imagem"), L(String(err)), L("Fechar"));
    }
  }
}

/// «Nova imagem da área de transferência»: a imagem copiada passa a ser uma captura nova, aberta no editor.
async function newImageFromClipboard(): Promise<void> {
  try {
    const path = await invoke<string>("new_capture_from_clipboard");
    await refreshStrip();
    await openPath(path);
  } catch (err) {
    await showMessage(L("Não foi possível criar a imagem"), L(String(err)), L("Fechar"));
  }
}

/// O último tamanho usado numa imagem em branco.
const NEW_SIZE_KEY = "toth.new-image-size";

async function pickAndOpen(): Promise<void> {
  const path = await open({ multiple: false, filters: [{ name: "Capturas do Toth", extensions: ["capture"] }] });
  if (typeof path === "string") await openPath(path);
}

async function exportPng(): Promise<void> {
  if (!source) return;
  const path = await save({ defaultPath: `${source.view.name}.png`, filters: [{ name: "Imagem PNG", extensions: ["png"] }] });
  if (!path) return;
  try {
    await invoke("export_png", await renderPng(source, 1), { headers: { path: encodeURIComponent(path) } });
  } catch (err) {
    showError(`Não foi possível exportar: ${String(err)}`);
  }
}

/// Teste (`--render`): desenha a captura à escala 1, como numa exportação, e entrega o PNG ao núcleo.
async function renderAndExit(path: string): Promise<void> {
  try {
    await invoke("finish_render", await renderPng(await loadCapture(path), 1));
  } catch (err) {
    await invoke("fail_render", { message: String(err) });
  }
}

/// Autoteste (`--edit-selftest`): faz no editor o que um utilizador faria, com eventos de rato e teclado
/// simulados, e confere o documento a cada passo. Usar com uma cópia da captura, porque a altera.
async function editSelfTest(path: string): Promise<void> {
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const items = () => source!.view.items;
  const until = async (what: string, ok: () => boolean) => {
    for (let i = 0; i < 100; i++) {
      if (ok()) return;
      await sleep(30);
    }
    throw new Error(`falhou: ${what}`);
  };
  const pointer = (type: string, p: Point, shiftKey = false) => {
    const rect = canvas.getBoundingClientRect();
    const dpr = window.devicePixelRatio || 1;
    const area = shownView().area;
    canvas.dispatchEvent(
      new PointerEvent(type, {
        clientX: rect.left + ((p.x - area.x) * scale) / dpr,
        clientY: rect.top + ((p.y - area.y) * scale) / dpr,
        button: 0,
        pointerId: 1,
        bubbles: true,
        shiftKey,
      }),
    );
  };
  const dragTo = async (from: Point, to: Point) => {
    pointer("pointerdown", from);
    await sleep(80);
    for (let i = 1; i <= 4; i++) {
      pointer("pointermove", { x: from.x + ((to.x - from.x) * i) / 4, y: from.y + ((to.y - from.y) * i) / 4 });
      await sleep(30);
    }
    pointer("pointerup", to);
  };
  const press = (key: string, ctrlKey = false) => window.dispatchEvent(new KeyboardEvent("keydown", { key, ctrlKey, bubbles: true }));
  const kinds = () => items().map((i) => unpack(i.annotation.shape).kind);

  await openPath(path);
  if (!source) throw new Error("a captura não abriu");
  snapEnabled = false;
  const before = items().length;
  const area = source.view.area;
  const at = (fx: number, fy: number): Point => ({ x: area.x + area.width * fx, y: area.y + area.height * fy });

  // 1) desenhar uma seta: fica por cima de tudo e selecionada; a ferramenta continua ativa
  press("a");
  await dragTo(at(0.1, 0.1), at(0.3, 0.2));
  await until("a seta foi criada", () => items().length === before + 1 && kinds().at(-1) === "arrow");
  await until("a seta ficou selecionada", () => primary === items().at(-1)!.annotation.id);
  const arrowId = primary!;
  if (tool !== "arrow") throw new Error("a ferramenta devia continuar na Seta");

  // 2) um retângulo e duas etapas em sequência
  press("r");
  await dragTo(at(0.4, 0.5), at(0.6, 0.7));
  // (espera-se pela seleção: enquanto se arrasta, o retângulo que se vê é só uma pré-visualização)
  await until("o retângulo foi criado e selecionado", () => {
    const item = itemById(primary);
    return !!item && unpack(item.annotation.shape).kind === "rect";
  });
  const rectId = primary!;
  press("n");
  const steps = () => items().filter((i) => unpack(i.annotation.shape).kind === "step").length;
  const stepsBefore = steps();
  pointer("pointerdown", at(0.8, 0.3));
  pointer("pointerup", at(0.8, 0.3));
  await until("a 1.ª etapa foi criada", () => steps() === stepsBefore + 1);
  pointer("pointerdown", at(0.85, 0.4));
  pointer("pointerup", at(0.85, 0.4));
  await until("a 2.ª etapa foi criada", () => steps() === stepsBefore + 2);
  const labels = items().slice(-2).map((i) => Number(i.stepLabel));
  if (labels[1] !== labels[0] + 1) throw new Error(`as etapas deviam ser seguidas: ${labels.join(", ")}`);

  // 3) Mover: clicar no retângulo seleciona-o; arrastá-lo desloca-o
  press("v");
  const rectBounds = () => itemById(rectId)!.bounds;
  const start = { ...rectBounds() };
  const edge: Point = { x: start.x + start.width / 2, y: start.y };
  await dragTo(edge, { x: edge.x + 40, y: edge.y + 25 });
  await until("o retângulo ficou selecionado", () => primary === rectId);
  await until("o retângulo deslocou-se 40 × 25", () => Math.abs(rectBounds().x - start.x - 40) < 0.5 && Math.abs(rectBounds().y - start.y - 25) < 0.5);

  // 4) redimensionar pela alça do canto inferior direito: o canto oposto fica no sítio
  const moved = { ...rectBounds() };
  const corner = itemById(rectId)!.handles[2];
  await dragTo(corner, { x: corner.x + 30, y: corner.y + 20 });
  await until("o retângulo cresceu 30 × 20", () => Math.abs(rectBounds().width - moved.width - 30) < 0.5 && Math.abs(rectBounds().height - moved.height - 20) < 0.5);
  if (Math.abs(rectBounds().x - moved.x) > 0.5 || Math.abs(rectBounds().y - moved.y) > 0.5) throw new Error("o canto oposto mexeu-se");

  // 5) propriedades: mudar a cor e a espessura do retângulo
  propColor.value = "#007aff";
  propWidth.value = "9";
  propWidth.dispatchEvent(new Event("change"));
  await until("o estilo mudou", () => {
    const s = itemById(rectId)!.annotation.style;
    return s.colorHex === "#007AFF" && s.lineWidth === 9;
  });

  // 6) setas do teclado, apagar, desfazer e refazer
  const x0 = rectBounds().x;
  press("ArrowRight");
  await until("a seta do teclado deslocou 1 px", () => Math.abs(rectBounds().x - x0 - 1) < 1e-6);
  press("Delete");
  await until("o retângulo foi apagado", () => !itemById(rectId) && selected.size === 0);
  press("z", true);
  await until("desfazer repôs o retângulo", () => !!itemById(rectId));
  press("y", true);
  await until("refazer voltou a apagá-lo", () => !itemById(rectId));
  press("z", true);
  await until("desfazer repôs de novo", () => !!itemById(rectId));

  // 6b) Texto: um clique cria uma caixa de tamanho padrão e abre o editor; a caixa cresce com o texto
  const click = (p: Point) => {
    pointer("pointerdown", p);
    pointer("pointerup", p);
  };
  const type = (text: string) => {
    textEditor.value = text;
    textEditor.dispatchEvent(new Event("input"));
  };
  const editorKey = (key: string, ctrlKey = false) => textEditor.dispatchEvent(new KeyboardEvent("keydown", { key, ctrlKey, bubbles: true }));
  const textOf = (id: string | null) => itemById(id)?.editableString;

  press("t");
  let countBefore = items().length;
  click(at(0.05, 0.6));
  await until("o editor de texto abriu", () => !!editing?.id && !textEditor.hidden);
  if (items().length !== countBefore + 1) throw new Error("enquanto se escreve devia ver-se a caixa nova");
  const h0 = editingItem()!.bodyBounds.height;
  type("um\ndois\ntrês\nquatro\ncinco");
  await until("a caixa cresceu enquanto se escreve", () => (editingItem()?.bodyBounds.height ?? 0) > h0 + 40);
  if (Math.abs(editingItem()!.bodyBounds.width - 240) > 0.5) throw new Error("a largura da caixa não devia mudar");
  editorKey("Enter", true);
  await until("o texto ficou gravado e selecionado", () => textOf(primary) === "um\ndois\ntrês\nquatro\ncinco" && !editing);
  const textId = primary!;
  const grown = itemById(textId)!.bodyBounds.height;
  if (grown <= h0 + 40) throw new Error("a altura da caixa devia ficar gravada com o texto");
  press("z", true);
  await until("um só desfazer tira o texto novo", () => !itemById(textId));
  press("y", true);
  await until("refazer repõe-no", () => textOf(textId) === "um\ndois\ntrês\nquatro\ncinco");

  // texto novo vazio não fica (Esc)
  countBefore = items().length;
  click(at(0.05, 0.2));
  await until("o editor abriu de novo", () => !!editing?.id);
  editorKey("Escape");
  await until("o texto vazio foi descartado", () => !editing && items().length === countBefore && textEditor.hidden === true);

  // Balão: o clique é a ponta; fica com o texto escrito
  press("b");
  click(at(0.5, 0.95));
  await until("o editor do balão abriu", () => !!editing?.id);
  type("Aqui");
  await sleep(60);
  editorKey("Enter", true);
  await until("o balão ficou com o texto", () => textOf(primary) === "Aqui" && unpack(itemById(primary)!.annotation.shape).kind === "callout");

  // duplo clique num texto existente edita-o; o tamanho da letra e o negrito mudam pelo painel
  press("v");
  const tb = itemById(textId)!.bounds;
  const rect0 = canvas.getBoundingClientRect();
  const k0 = scale / (window.devicePixelRatio || 1);
  canvas.dispatchEvent(
    new MouseEvent("dblclick", {
      clientX: rect0.left + (tb.x + tb.width / 2 - source.view.area.x) * k0,
      clientY: rect0.top + (tb.y + tb.height / 2 - source.view.area.y) * k0,
      bubbles: true,
    }),
  );
  await until("o duplo clique abriu o editor", () => editing?.id === textId);
  if (textEditor.value !== "um\ndois\ntrês\nquatro\ncinco") throw new Error("o editor devia abrir com o texto atual");
  type("novo");
  await until("a caixa encolheu com menos texto", () => (editingItem()?.bodyBounds.height ?? 1e9) < grown - 20);
  editorKey("Enter", true);
  await until("o texto mudou", () => textOf(textId) === "novo" && primary === textId);
  propSize.value = "40";
  propSize.dispatchEvent(new Event("change"));
  await until("o tamanho da letra mudou", () => itemById(textId)!.fontSize === 40);
  propBold.checked = true;
  propBold.dispatchEvent(new Event("change"));
  await until("ficou a negrito", () => itemById(textId)!.annotation.style.text.bold);

  // 6c) rodar: pelos graus do painel e pela alça redonda (encosta aos múltiplos de 15°)
  const rotationOf = (id: string) => itemById(id)!.annotation.rotation;
  propRotation.value = "30";
  propRotation.dispatchEvent(new Event("change"));
  await until("o texto rodou 30° pelo painel", () => rotationOf(textId) === 30);
  const edgeOf = (id: string): Point => {
    const h = itemById(id)!.handles;
    return { x: (h[0].x + h[1].x) / 2, y: (h[0].y + h[1].y) / 2 };
  };
  click(edgeOf(rectId));
  await until("o retângulo ficou selecionado", () => primary === rectId && selected.size === 1);
  const rc = itemById(rectId)!.rotationCenter;
  await dragTo(rotationHandle(itemById(rectId)!, scale), { x: rc.x + 120, y: rc.y + 4 });
  await until("a alça rodou o retângulo para 90°", () => rotationOf(rectId) === 90);

  // 6d) menu do botão direito: rodar e mudar a ordem
  const menuItem = async (id: string, label: string) => {
    const p = edgeOf(id);
    const r = canvas.getBoundingClientRect();
    const k = scale / (window.devicePixelRatio || 1);
    canvas.dispatchEvent(
      new MouseEvent("contextmenu", {
        clientX: r.left + (p.x - source!.view.area.x) * k,
        clientY: r.top + (p.y - source!.view.area.y) * k,
        bubbles: true,
        cancelable: true,
      }),
    );
    await until("o menu abriu", () => !$("context-menu").hidden);
    const button = [...$("context-menu").querySelectorAll("button")].find((b) => b.dataset.label === label);
    if (!button || button.disabled) throw new Error(`o menu devia ter «${label}» ativo`);
    button.click();
  };
  await menuItem(rectId, "Rodar 90°");
  await until("o menu rodou mais 90°", () => rotationOf(rectId) === 180);
  await menuItem(rectId, "Enviar para trás");
  await until("o retângulo foi para trás de tudo", () => items()[0].annotation.id === rectId);
  await menuItem(rectId, "Trazer para a frente");
  await until("o retângulo veio para a frente", () => items().at(-1)!.annotation.id === rectId);

  // 6e) duplicar, copiar e colar (elementos, uma imagem de fora e texto de fora)
  countBefore = items().length;
  press("d", true);
  await until("duplicar criou uma cópia selecionada", () => items().length === countBefore + 1 && primary !== rectId && selected.size === 1);
  const copy = itemById(primary)!;
  if (Math.abs(copy.bounds.x - rectBounds().x - 24) > 0.5 || copy.annotation.rotation !== 180) throw new Error("a cópia devia ficar deslocada 24 px e com a mesma rotação");

  // com um objeto selecionado: sai a imagem inteira; colar no Toth cola o objeto
  const whole = canvasSize(source!.view, 1);
  const copiedWhole = () => lastImageCopied?.width === whole.width && lastImageCopied.height === whole.height && !copying;
  press("c", true);
  await until("copiar com um objeto selecionado copia a imagem final", () => copiedWhole() && lastCopied?.annotations.length === 1);
  if ($("copied").hidden) throw new Error("falhou: devia aparecer «Imagem copiada»");
  document.dispatchEvent(new ClipboardEvent("paste", { clipboardData: new DataTransfer(), bubbles: true, cancelable: true }));
  await until("colar criou outra cópia", () => items().length === countBefore + 2);
  // sem nada selecionado, e com ⌘ em vez de Ctrl: a imagem final
  const pastedCopy = primary;
  select(null);
  lastImageCopied = null;
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "c", metaKey: true, bubbles: true }));
  await until("copiar sem seleção copia a imagem final", () => copiedWhole() && lastCopied === null);
  // pelo menu Editar do sistema
  lastImageCopied = null;
  document.dispatchEvent(new ClipboardEvent("copy", { clipboardData: new DataTransfer(), bubbles: true, cancelable: true }));
  await until("o menu Editar também copia", copiedWhole);
  select(pastedCopy);

  const dot = document.createElement("canvas");
  dot.width = 40;
  dot.height = 30;
  const dotCtx = dot.getContext("2d")!;
  dotCtx.fillStyle = "#00AA55";
  dotCtx.fillRect(0, 0, 40, 30);
  const dotPng = await new Promise<Blob | null>((resolve) => dot.toBlob(resolve, "image/png"));
  const withImage = new DataTransfer();
  withImage.items.add(new File([dotPng!], "colada.png", { type: "image/png" }));
  document.dispatchEvent(new ClipboardEvent("paste", { clipboardData: withImage, bubbles: true, cancelable: true }));
  await until("a imagem de fora foi colada ao tamanho real", () => {
    const item = itemById(primary);
    return !!item && unpack(item.annotation.shape).kind === "image" && item.bounds.width === 40 && item.bounds.height === 30;
  });
  const pasted = unpack(itemById(primary)!.annotation.shape);
  const pastedAsset = pasted.kind === "image" ? pasted.data.asset : "";

  const withText = new DataTransfer();
  withText.setData("text/plain", "colado de fora");
  document.dispatchEvent(new ClipboardEvent("paste", { clipboardData: withText, bubbles: true, cancelable: true }));
  await until("o texto de fora virou uma caixa de texto", () => textOf(primary) === "colado de fora");

  // 6f) laço: arrastar no vazio apanha quem toca no retângulo; um clique no vazio limpa a seleção
  const visible = items().filter((i) => i.annotation.visible).length;
  await dragTo(at(0.004, 0.004), at(0.996, 0.996));
  await until("o laço apanhou todos os objetos visíveis", () => selected.size === visible);
  // (um sítio vazio e longe das alças da caixa do conjunto, que agora também se apanham)
  const allBox = selectionBox(source.view, selected)!;
  const grips = [...boxCorners(allBox), boxRotationHandle(allBox, scale)];
  let free: Point | null = null;
  for (let i = 0; i < 400 && !free; i++) {
    const p = at(0.004 + ((i * 37) % 99) / 100, 0.004 + ((i * 53) % 99) / 100);
    const far = grips.every((g) => Math.abs(g.x - p.x) > screenToDoc(14) || Math.abs(g.y - p.y) > screenToDoc(14));
    if (far && (await invoke<string | null>("hit_test", { point: p, tolerance: screenToDoc(4) })) === null) free = p;
  }
  if (!free) throw new Error("falhou: não há um sítio vazio para clicar");
  click(free);
  await until("um clique no vazio limpou a seleção", () => selected.size === 0);
  press("a", true);
  await until("Ctrl+A selecionou tudo", () => selected.size === visible);
  press("Escape");

  // 8) disposição: três retângulos sem contorno, agrupados, alinhados e distribuídos
  const plain: Style = { ...defaultStyle(), lineVisible: false, fillHex: "#D01010" };
  const addRect = async (x: number, y: number, w: number, h: number) => (await commit({ op: "add", shape: { rect: { origin: { x: area.x + x, y: area.y + y }, width: w, height: h } }, style: plain }))!.created!;
  const world = (id: string) => itemById(id)!.worldBounds;
  const r1 = await addRect(20, 20, 30, 20);
  const r2 = await addRect(90, 34, 40, 30);
  // (grande o bastante para o meio ficar longe das alças com qualquer zoom)
  const r3 = await addRect(210, 26, 90, 90);

  // guias: ao mover, a borda encosta à de outro objeto quando passa perto (aqui a 2 px da esquerda do segundo)
  snapEnabled = true;
  select(r3);
  const c3 = { x: world(r3).x + 45, y: world(r3).y + 45 };
  await dragTo(c3, { x: c3.x + (world(r2).x + 2 - world(r3).x), y: c3.y + 70 });
  // (encosta ao alvo mais próximo, que pode ser a borda de outro objeto que lá esteja: confere-se que alguma das
  // três linhas verticais do retângulo coincide com a de outra caixa, e que não ficou onde o rato o largou)
  const verticals = (r: Rect) => [r.x, r.x + r.width / 2, r.x + r.width];
  const snapped = () => {
    const mine = verticals(world(r3));
    const others = [source!.view.area, source!.view.imageRect, ...items().filter((i) => i.annotation.id !== r3 && i.annotation.visible).map((i) => i.worldBounds)].flatMap(verticals);
    return mine.some((v) => others.some((o) => Math.abs(o - v) < 1e-6));
  };
  await until(`a borda encostou a uma guia (ficou em ${world(r3).x - area.x})`, () => world(r3).x !== area.x + 210 && Math.abs(world(r3).x - (world(r2).x + 2)) <= screenToDoc(6) + 1e-6 && snapped());
  await commit({ op: "move", ids: [r3], dx: 120, dy: -70 });
  snapEnabled = false;

  selectMany([r1, r2, r3]);
  if ($("arrange").hidden || $<HTMLButtonElement>("group").disabled) throw new Error("falhou: a secção Disposição não apareceu");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "g", ctrlKey: true, bubbles: true }));
  await until("Ctrl+G agrupou", () => [r1, r2, r3].every((id) => itemById(id)!.annotation.group && itemById(id)!.annotation.group === itemById(r1)!.annotation.group));
  select(null);
  select(r2);
  await until("clicar num membro seleciona o grupo", () => selected.size === 3);
  $("align-top").click();
  await until("alinhar ao topo", () => world(r1).y === world(r2).y && world(r2).y === world(r3).y);
  $("distribute-h").click();
  await until("distribuir na horizontal", () => Math.abs(world(r2).x - (world(r1).x + world(r1).width) - (world(r3).x - (world(r2).x + world(r2).width))) < 1e-6);

  // a caixa do conjunto: um canto redimensiona tudo em proporção; a alça redonda roda tudo
  const box0 = selectionBox(source.view, selected)!;
  await dragTo({ x: box0.x + box0.width, y: box0.y + box0.height }, { x: box0.x + box0.width * 1.5, y: box0.y + box0.height * 1.5 });
  await until("o conjunto cresceu 50 %", () => Math.abs(selectionBox(source!.view, selected)!.width / box0.width - 1.5) < 0.02 && Math.abs(world(r1).width - 45) < 1);
  const box1 = selectionBox(source.view, selected)!;
  const knob = boxRotationHandle(box1, scale);
  const mid = { x: box1.x + box1.width / 2, y: box1.y + box1.height / 2 };
  await dragTo(knob, { x: mid.x + (mid.y - knob.y), y: mid.y });
  await until("o conjunto rodou 90°", () => [r1, r2, r3].every((id) => Math.abs(itemById(id)!.annotation.rotation - 90) < 0.01));
  press("z", true);
  await until("desfazer repõe a rotação", () => itemById(r1)!.annotation.rotation === 0);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "G", ctrlKey: true, shiftKey: true, bubbles: true }));
  await until("Ctrl+Shift+G desagrupou", () => [r1, r2, r3].every((id) => !itemById(id)!.annotation.group));
  select(null);

  // 9) carimbo: um clique no vazio põe o carimbo do tamanho habitual; o seletor troca-lhe o símbolo
  const emptySpot = async (): Promise<Point> => {
    for (let i = 0; i < 400; i++) {
      const p = at(0.03 + ((i * 37) % 95) / 100, 0.03 + ((i * 53) % 95) / 100);
      if ((await invoke<string | null>("hit_test", { point: p, tolerance: screenToDoc(40) })) === null) return p;
    }
    throw new Error("falhou: não há um sítio vazio na captura");
  };
  localStorage.removeItem("stampSymbol");
  localStorage.removeItem("stampSize");
  press("s");
  if ($("stamp-panel").hidden) throw new Error("falhou: o seletor de carimbos não apareceu");
  const spot = await emptySpot();
  click(spot);
  const stampOf = (id: string | null) => {
    const s = id ? unpack(itemById(id)!.annotation.shape) : null;
    return s?.kind === "stamp" ? s.data : null;
  };
  await until("o clique pôs um carimbo de 64 px", () => stampOf(primary)?.width === 64 && stampOf(primary)?.symbol === "sf:checkmark.circle.fill");
  const firstStamp = primary!;
  if (Math.abs(world(firstStamp).x + 32 - spot.x) > 0.01) throw new Error("falhou: o carimbo não ficou centrado no clique");
  document.querySelector<HTMLButtonElement>(`#stamp-emoji .stamp-cell[data-stamp="🎯"]`)!.click();
  await until("o seletor trocou o símbolo do carimbo", () => stampOf(firstStamp)?.symbol === "🎯");
  click(spot);
  await sleep(150);
  if (kinds().filter((k) => k === "stamp").length !== 1) throw new Error("falhou: clicar num carimbo que já existe devia selecioná-lo, não pôr outro");
  press("Escape");

  // 10) reparo: a região é preenchida a partir do que a rodeia (o retângulo vermelho desaparece da imagem)
  const target = world(r2);
  const centerOf = async () => {
    const shot = (await renderedPixels())!;
    const o = (Math.round(target.y + target.height / 2 - shot.origin.y) * shot.image.width + Math.round(target.x + target.width / 2 - shot.origin.x)) * 4;
    return [shot.image.data[o], shot.image.data[o + 1], shot.image.data[o + 2]];
  };
  const red = (c: number[]) => c[0] > 180 && c[1] < 60 && c[2] < 60;
  if (!red(await centerOf())) throw new Error("falhou: o retângulo de teste não está vermelho");
  localStorage.removeItem("repairClones");
  press("j");
  await dragTo({ x: target.x - 12, y: target.y - 12 }, { x: target.x + target.width + 12, y: target.y + target.height + 12 });
  await until("o reparo foi criado", () => kinds()[kinds().length - 1] === "patch" && selected.size === 1);
  const patchId = primary!;
  if (red(await centerOf())) throw new Error("falhou: o reparo não tapou o que estava por baixo");
  if ($("repair-panel").hidden) throw new Error("falhou: a secção Reparo não apareceu");
  document.querySelector<HTMLButtonElement>(`#repair-mode button[data-clone="1"]`)!.click();
  await until("o reparo passou a clonar", () => unpack(itemById(patchId)!.annotation.shape).kind === "clone");
  document.querySelector<HTMLButtonElement>(`#repair-mode button[data-clone="0"]`)!.click();
  await until("e voltou a preencher", () => unpack(itemById(patchId)!.annotation.shape).kind === "patch");
  localStorage.removeItem("repairClones");
  press("Escape");
  press("Escape");

  // 11) texto da imagem: reconhece as linhas; duplo clique numa torna-a uma caixa de Texto editável
  press("o");
  await until("o reconhecimento começou", () => !$("ocr-panel").hidden);
  for (let i = 0; i < 400 && ocrBusy(); i++) await sleep(50);
  if (ocrBusy() || ocrBlocks().length === 0) throw new Error(`falhou: o texto da imagem não foi reconhecido (${$("ocr-status").textContent})`);
  const line = ocrBlocks().reduce((a, b) => (b.text.length > a.text.length ? b : a));
  const lineCenter = { x: line.rect.x + line.rect.width / 2, y: line.rect.y + line.rect.height / 2 };
  click(lineCenter);
  await until("o clique marcou a linha", () => ocrMarked().has(line.id) && !$<HTMLButtonElement>("ocr-edit").disabled);
  const linesBefore = items().length;
  const rect = canvas.getBoundingClientRect();
  canvas.dispatchEvent(
    new MouseEvent("dblclick", {
      clientX: rect.left + ((lineCenter.x - source.view.area.x) * scale) / (window.devicePixelRatio || 1),
      clientY: rect.top + ((lineCenter.y - source.view.area.y) * scale) / (window.devicePixelRatio || 1),
      bubbles: true,
    }),
  );
  await until("a linha passou a caixa de Texto em edição", () => items().length === linesBefore + 2 && !textEditor.hidden && textEditor.value === line.text);
  const made = items().slice(-2);
  // (o original é tapado com uma imagem da mesma zona sem as letras)
  if (unpack(made[0].annotation.shape).kind !== "image" || unpack(made[1].annotation.shape).kind !== "textBox" || !made[0].annotation.group || made[0].annotation.group !== made[1].annotation.group) {
    throw new Error("falhou: a linha editável devia ser uma imagem a tapar o original e uma caixa de Texto no mesmo grupo");
  }
  if (!(made[1].fontSize! >= 6) || (tool as Tool) !== "select") throw new Error("falhou: tamanho da letra adivinhado ou ferramenta");
  textEditor.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  await until("a edição fechou", () => textEditor.hidden === true);
  press("z", true);
  await until("desfazer tira o Reparo e o Texto de uma vez", () => items().length === linesBefore);
  select(null);

  // 12) pintar: um clique pinta a zona de cor parecida com a cor da ferramenta; clicar outra vez seleciona o pintado
  const A = () => source!.view.area;
  const pixelAt = async (p: Point) => {
    const shot = (await renderedPixels())!;
    const o = (Math.floor(p.y - shot.origin.y) * shot.image.width + Math.floor(p.x - shot.origin.x)) * 4;
    return [shot.image.data[o], shot.image.data[o + 1], shot.image.data[o + 2]];
  };
  localStorage.removeItem("fillTolerance");
  localStorage.removeItem("fillContiguous");
  press("k");
  if ($("paint-panel").hidden) throw new Error("falhou: a secção Pintar não apareceu");
  const paintSpot = await emptySpot();
  const paintedBefore = kinds().filter((k) => k === "fill").length;
  click(paintSpot);
  await until("o clique pintou a zona", () => kinds().filter((k) => k === "fill").length === paintedBefore + 1 && selected.size === 1);
  const paintedId = primary!;
  const paintedColor = await pixelAt(paintSpot);
  if (Math.abs(paintedColor[0] - 255) > 2 || Math.abs(paintedColor[1] - 59) > 2 || Math.abs(paintedColor[2] - 48) > 2) throw new Error(`falhou: a zona pintada ficou ${paintedColor.join(",")}`);
  select(null);
  click(paintSpot);
  await until("clicar num pintado seleciona-o", () => primary === paintedId);
  if (kinds().filter((k) => k === "fill").length !== paintedBefore + 1) throw new Error("falhou: clicar num pintado não devia pintar outra vez");
  select(null);

  // 13) selecionar área: retângulo → Reparo; elipse → levantar como objeto; varinha; faixa de borda → recorte
  for (const key of ["areaMode", "areaCombineMode", "wandTolerance", "wandContiguous"]) localStorage.removeItem(key);
  press("m");
  if ($("area-panel").hidden) throw new Error("falhou: a secção Selecionar área não apareceu");
  const q = (fx: number, fy: number): Point => ({ x: Math.round(A().x + A().width * fx), y: Math.round(A().y + A().height * fy) });
  await dragTo(q(0.2, 0.2), q(0.3, 0.3));
  await until("o retângulo ficou selecionado", () => areaSelection()?.fullRect === true && !$("area-actions").hidden);
  const sel = areaSelection()!;
  if (Math.abs(sel.width - (q(0.3, 0.3).x - q(0.2, 0.2).x)) > 1) throw new Error(`falhou: largura da seleção ${sel.width}`);
  $("area-fill").click();
  await until("Preencher criou um Reparo do tamanho da seleção", () => kinds()[kinds().length - 1] === "patch" && areaSelection() === null && items()[items().length - 1].bounds.width === sel.width);
  document.querySelector<HTMLButtonElement>(`#area-mode button[data-mode="ellipse"]`)!.click();
  await dragTo(q(0.6, 0.6), q(0.75, 0.72));
  await until("a elipse ficou selecionada", () => areaSelection()?.fullRect === false);
  const beforeLift = items().length;
  press("Enter");
  await until("Enter levantou a seleção como objeto", () => items().length === beforeLift + 2 && kinds().slice(-2).join() === "erase,image" && (tool as Tool) === "select" && primary === items()[items().length - 1].annotation.id);
  const lifted = items()[items().length - 1];
  if (!unpack(items()[items().length - 2].annotation.shape).kind || lifted.bounds.width < 10) throw new Error("falhou: o objeto levantado");
  const eraseShape = unpack(items()[items().length - 2].annotation.shape);
  if (eraseShape.kind !== "erase" || !eraseShape.data.mask?.startsWith("mask-")) throw new Error("falhou: o sítio da elipse devia ficar apagado com máscara");
  select(null);
  // varinha: um clique na zona pintada apanha-a toda (é uma cor só)
  press("m");
  document.querySelector<HTMLButtonElement>(`#area-mode button[data-mode="wand"]`)!.click();
  click(paintSpot);
  const paintedBox = itemById(paintedId)!.bounds;
  await until("a varinha apanhou a zona pintada", () => areaSelection()?.width === paintedBox.width && areaSelection()?.height === paintedBox.height);
  press("Escape");
  await until("Esc limpa a seleção", () => areaSelection() === null && (tool as Tool) === "area");
  // uma faixa de lado a lado junto ao topo: apagar é recortar (a área encolhe)
  document.querySelector<HTMLButtonElement>(`#area-mode button[data-mode="rect"]`)!.click();
  const fullHeight = A().height;
  const topY = A().y;
  await dragTo({ x: A().x, y: A().y }, { x: A().x + A().width, y: A().y + 30 });
  await until("a faixa do topo ficou selecionada", () => areaSelection()?.width === Math.round(A().width) && areaSelection()?.height === 30);
  const erasedBefore = kinds().filter((k) => k === "erase").length;
  const docState = () => JSON.stringify([source!.view.document, source!.view.area, items().length]);
  const stateBefore = docState();
  press("Delete");
  // (recorta em vez de deixar um «Apagado»; quanto a área encolhe depende do que a captura tem junto à borda)
  await until("apagar a faixa do topo acabou", () => areaSelection() === null);
  await sleep(200);
  if (kinds().filter((k) => k === "erase").length !== erasedBefore) throw new Error("falhou: uma faixa de borda devia ser recortada, não apagada");
  if (A().height > fullHeight || A().height < fullHeight - 30) throw new Error(`falhou: altura depois do recorte ${A().height}`);
  if (docState() !== stateBefore) press("z", true);
  await until("desfazer repõe a faixa", () => A().height === fullHeight && A().y === topY);

  const cutDirectionBefore = localStorage.getItem("cutDirection");
  localStorage.setItem("cutDirection", "auto");
  // 14) cortar faixa: a faixa desaparece, as duas partes juntam-se e fica tudo numa imagem só; um só desfazer
  // (a zona pintada apanhou o fundo todo e chega ao fim da imagem: com ela lá, a área não podia encolher)
  await commit({ op: "remove", ids: [paintedId] });
  press("x");
  if ($("cutout-panel").hidden) throw new Error("falhou: a secção Cortar faixa não apareceu");
  const beforeCut = items().length;
  const lowObjects = items()
    .filter((i) => i.annotation.visible && i.worldBounds.y + i.worldBounds.height > A().y + fullHeight - 110)
    .map((i) => `${unpack(i.annotation.shape).kind}@${Math.round(i.worldBounds.y - A().y)}+${Math.round(i.worldBounds.height)}`);
  // (uma faixa que nenhum objeto atravessa: um objeto que a atravesse fica onde está e a área não encolhe)
  const crossing = (y0: number, y1: number) => items().some((i) => i.annotation.visible && !["erase", "patch", "clone", "blur", "gaussian"].includes(unpack(i.annotation.shape).kind) && i.worldBounds.y < y1 && i.worldBounds.y + i.worldBounds.height > y0 + 1 && i.worldBounds.y + i.worldBounds.height > A().y + fullHeight - 120);
  let cutFrom = q(0.5, 0.45), cutTo = q(0.5, 0.55);
  for (let f = 0.1; f < 0.8 && crossing(cutFrom.y, cutTo.y); f += 0.05) {
    cutFrom = q(0.5, f);
    cutTo = q(0.5, f + 0.1);
  }
  await dragTo(cutFrom, cutTo);
  // (o corte desenha o documento inteiro duas vezes e grava duas imagens: dá-se-lhe mais tempo)
  for (let i = 0; i < 600 && kinds().join() !== "erase,image"; i++) await sleep(50);
  if (kinds().join() !== "erase,image" || Math.abs(A().height - (fullHeight - (cutTo.y - cutFrom.y))) > 1) {
    throw new Error(`falhou: a faixa foi cortada e o resultado achatado (ficou ${kinds().join()} com altura ${A().height}, esperada ${fullHeight - (cutTo.y - cutFrom.y)}; em baixo havia: ${lowObjects.join(" ")})`);
  }
  await until("o resultado do corte não fica marcado", () => (tool as Tool) === "select" && selected.size === 0);
  press("z", true);
  for (let i = 0; i < 200 && items().length !== beforeCut; i++) await sleep(50);
  if (items().length !== beforeCut || A().height !== fullHeight) throw new Error(`falhou: um só desfazer repõe tudo (${items().length} objetos, altura ${A().height})`);
  // com a direção escolhida no painel: a faixa aparece marcada, acerta-se com os números e corta-se com o botão ou com
  // Enter; cada corte seguinte continua a encolher a área
  const cutField = (id: string, value: number) => {
    $<HTMLInputElement>(id).value = String(value);
    $(id).dispatchEvent(new Event("input", { bubbles: true }));
  };
  const cutWith = async (direction: "horizontal" | "vertical", from: number, size: number, apply: () => void) => {
    const { width, height } = A();
    press("x");
    document.querySelector<HTMLButtonElement>(`#cut-direction button[data-direction="${direction}"]`)!.click();
    if ($("cut-band").hidden || !($<HTMLInputElement>("cut-size").valueAsNumber > 0)) throw new Error("falhou: a faixa devia aparecer já marcada");
    cutField("cut-start", from);
    cutField("cut-size", size);
    // arrastar o meio da faixa desloca-a, sem cortar
    const middle = direction === "horizontal" ? { x: A().x + width / 2, y: A().y + from + size / 2 } : { x: A().x + from + size / 2, y: A().y + height / 2 };
    await dragTo(middle, direction === "horizontal" ? { x: middle.x, y: middle.y + 10 } : { x: middle.x + 10, y: middle.y });
    if (A().width !== width || A().height !== height) throw new Error("falhou: ajustar a faixa não devia cortar");
    if (Math.abs($<HTMLInputElement>("cut-start").valueAsNumber - from - 10) > 1 || $<HTMLInputElement>("cut-size").valueAsNumber !== size) {
      throw new Error(`falhou: a faixa não se deslocou (${$<HTMLInputElement>("cut-start").value}, ${$<HTMLInputElement>("cut-size").value})`);
    }
    apply();
    for (let i = 0; i < 600 && (tool as Tool) !== "select"; i++) await sleep(50);
    const want = direction === "horizontal" ? [width, height - size] : [width - size, height];
    if (A().width !== want[0] || A().height !== want[1]) throw new Error(`falhou: corte ${direction}: área ${A().width}×${A().height}, esperada ${want.join("×")}`);
  };
  const uncut = { width: A().width, height: A().height };
  await cutWith("horizontal", 60, 40, () => $("cut-apply").click());
  await cutWith("horizontal", 40, 30, () => press("Enter"));
  await cutWith("vertical", 50, 40, () => $("cut-apply").click());
  await cutWith("vertical", 30, 20, () => press("Enter"));
  for (let n = 0; n < 4; n++) {
    const now = `${A().width}×${A().height}`;
    press("z", true);
    for (let i = 0; i < 200 && `${A().width}×${A().height}` === now; i++) await sleep(50);
  }
  if (A().width !== uncut.width || A().height !== uncut.height || items().length !== beforeCut) throw new Error("falhou: desfazer os quatro cortes devia repor a imagem");
  if (cutDirectionBefore === null) localStorage.removeItem("cutDirection");
  else localStorage.setItem("cutDirection", cutDirectionBefore);
  press("v");
  select(null);

  // 15) linha curva: a caixa «Curva» dobra a linha selecionada (com a alça do meio) e volta a endireitá-la
  const hadCurved = localStorage.getItem("curved.line");
  const lineId = (await commit({ op: "add", shape: { line: { from: q(0.1, 0.9), to: q(0.2, 0.9) } }, style: defaultStyle() }))!.created!;
  select(lineId);
  if ($("curved-row").hidden || $<HTMLInputElement>("prop-curved").checked) throw new Error("falhou: a caixa Curva devia aparecer desligada numa linha reta");
  $("prop-curved").click();
  await until("a linha ficou curva", () => unpack(itemById(lineId)!.annotation.shape).kind === "curve" && itemById(lineId)!.handles.length === 3);
  $("prop-curved").click();
  await until("e voltou a ser reta", () => unpack(itemById(lineId)!.annotation.shape).kind === "line");
  if (hadCurved === null) localStorage.removeItem("curved.line");
  else localStorage.setItem("curved.line", hadCurved);
  await commit({ op: "remove", ids: [lineId] });

  // 16) etapas: formato da numeração, número seguinte, número desta etapa, tamanho, reiniciar
  const change = (id: string, value: string) => {
    const el = $<HTMLInputElement | HTMLSelectElement>(id);
    el.value = value;
    el.dispatchEvent(new Event("change", { bubbles: true }));
  };
  const stepOf = (id: string | null) => {
    const item = itemById(id);
    const s = item ? unpack(item.annotation.shape) : null;
    return item && s?.kind === "step" ? { number: s.data.number, label: item.stepLabel, width: item.bounds.width } : null;
  };
  press("n");
  if ($("step-panel").hidden) throw new Error("falhou: a secção Etapa não apareceu");
  const formatBefore = $<HTMLSelectElement>("step-format").value;
  change("step-format", "romanUpper");
  change("step-next", "9");
  await until("o próximo número ficou 9", () => source!.view.upcomingStep === 9 && $("step-next-label").textContent!.endsWith("IX"));
  click(await emptySpot());
  await until("a etapa nova é a IX", () => stepOf(primary)?.number === 9 && stepOf(primary)?.label === "IX");
  const stepId = primary!;
  if (source.view.upcomingStep !== 10) throw new Error("falhou: a sequência devia continuar no 10");
  change("step-number", "4");
  await until("o número desta etapa mudou", () => stepOf(stepId)?.label === "IV");
  change("step-size", "40");
  await until("o tamanho da etapa mudou", () => stepOf(stepId)?.width === 80);
  $("step-restart").click();
  await until("reiniciar volta ao 1", () => source!.view.upcomingStep === 1);
  await commit({ op: "remove", ids: [stepId] });
  await commit({ op: "setNextStep", number: null });
  select(null);
  press("n");
  change("step-format", formatBefore);
  change("step-size", "16");
  if (stepLabel("alphaUpper", 27) !== "AA" || stepLabel("alphaLower", 703) !== "aaa" || stepLabel("romanLower", 1994) !== "mcmxciv" || stepLabel("romanUpper", 0) !== "0") throw new Error("falhou: formatos das etapas");

  // 17) estilos rápidos: guardar o estilo da ferramenta, aplicá-lo com um clique e apagá-lo
  press("a");
  if ($("quick-styles").hidden) throw new Error("falhou: os estilos rápidos não apareceram");
  // (o que tiver ficado de uma execução anterior deste teste)
  purgeQuickStyles((s) => s.tool === "arrow" && s.style.colorHex === "#12AB34");
  const arrowStyle = structuredClone(toolStyle("arrow"));
  setToolStyle("arrow", { ...arrowStyle, colorHex: "#12AB34", lineWidth: 9 });
  refreshPanels();
  const quickBefore = quickStyles().length;
  $("quick-add").click();
  const saved = quickStyles()[quickStyles().length - 1];
  if (quickStyles().length !== quickBefore + 1 || saved.tool !== "arrow" || saved.style.colorHex !== "#12AB34") throw new Error(`falhou: guardar um estilo rápido (${quickBefore}→${quickStyles().length}, ferramenta ${tool}, último ${saved?.tool} ${saved?.style.colorHex}, escondido ${$("quick-styles").hidden})`);
  setToolStyle("arrow", arrowStyle);
  refreshPanels();
  const savedSwatch = () => document.querySelector<HTMLButtonElement>(`#quick-grid .quick-swatch[data-id="${saved.id}"]`);
  if (!savedSwatch() || savedSwatch()!.title !== saved.name) throw new Error("falhou: a amostra do estilo rápido");
  press("r");
  await sleep(30);
  // (aplicar um estilo de outra ferramenta muda para ela, com esse estilo como padrão)
  setTool("arrow");
  savedSwatch()!.click();
  await until("o clique aplicou o estilo à ferramenta", () => toolStyle("arrow").colorHex === "#12AB34" && toolStyle("arrow").lineWidth === 9 && savedSwatch()!.classList.contains("current"));
  savedSwatch()!.dispatchEvent(new MouseEvent("contextmenu", { clientX: 200, clientY: 200, bubbles: true, cancelable: true }));
  document.querySelector<HTMLButtonElement>(`#context-menu button[data-label="Apagar"]`)!.click();
  if (quickStyles().length !== quickBefore || savedSwatch()) throw new Error("falhou: apagar um estilo rápido");
  setToolStyle("arrow", arrowStyle);
  press("v");

  // 18) tela: a alça da área encolhe-a; Esc cancela tudo; escrever o tamanho e Enter confirma; a imagem redimensiona-se
  const area0 = { ...A() };
  const auto0 = source.view.document.autoExpand;
  const objects0 = items().length;
  const depthBeforeCanvas = undoDepth;
  press("c");
  if ($("canvas-panel").hidden || canvasTarget() !== "area") throw new Error("falhou: o painel da Tela não apareceu");
  const rightHandle = { x: area0.x + area0.width, y: area0.y + area0.height / 2 };
  await dragTo(rightHandle, { x: rightHandle.x - 100, y: rightHandle.y });
  await until("a alça encolheu a área 100 px", () => A().width === area0.width - 100 && A().x === area0.x && !source!.view.document.autoExpand);
  if (items().length !== objects0) throw new Error("falhou: mudar a área não devia mexer nos objetos");
  press("Escape");
  for (let i = 0; i < 100 && ((tool as Tool) !== "select" || A().width !== area0.width); i++) await sleep(50);
  if ((tool as Tool) !== "select" || A().width !== area0.width || source.view.document.autoExpand !== auto0) throw new Error(`falhou: Esc devia cancelar tudo o que se fez na Tela (ferramenta ${tool}, largura ${A().width} de ${area0.width}, automática ${source.view.document.autoExpand} de ${auto0}, passos ${undoDepth}, à entrada ${canvasEntryDepth()}, antes ${depthBeforeCanvas})`);
  press("c");
  change("canvas-width", String(area0.width + 60));
  await until("escrever a largura aumenta a área", () => A().width === area0.width + 60);
  press("Enter");
  for (let i = 0; i < 100 && (tool as Tool) !== "select"; i++) await sleep(50);
  if ((tool as Tool) !== "select" || A().width !== area0.width + 60 || items().length !== objects0) throw new Error("falhou: Enter devia confirmar a área nova");
  press("z", true);
  await until("desfazer repõe a área", () => A().width === area0.width && source!.view.document.autoExpand === auto0);
  // a imagem: escala a 50 % e volta ao original
  press("c");
  document.querySelector<HTMLButtonElement>(`#canvas-target button[data-target="image"]`)!.click();
  if ($("canvas-image").hidden) throw new Error("falhou: a secção Imagem não apareceu");
  const natural = source.view.naturalImage;
  document.querySelector<HTMLButtonElement>(`#image-scales button[data-scale="50"]`)!.click();
  await until("a imagem ficou a 50 %", () => source!.view.imagePlacement.width === Math.round(natural.width / 2) && source!.view.hasImageFrame);
  $("image-reset").click();
  await until("restaurar original repõe a imagem", () => !source!.view.hasImageFrame && source!.view.imagePlacement.width === natural.width);
  press("Escape");
  for (let i = 0; i < 100 && (tool as Tool) !== "select"; i++) await sleep(50);
  select(null);

  // 7) o que ficou gravado no ficheiro é o que está no ecrã
  const count = items().length;
  const reopened = await invoke<DocumentView>("open_capture", { path });
  if (reopened.items.length !== count) throw new Error(`gravados ${reopened.items.length} objetos, esperados ${count}`);
  if (!reopened.items.some((i) => i.annotation.id === arrowId)) throw new Error("a seta não ficou gravada");
  await invoke("capture_asset", { name: pastedAsset }); // (a imagem colada ficou dentro da captura)

  await invoke("finish_render", await renderPng(source, 1));
}

function isTyping(target: EventTarget | null): boolean {
  if (target instanceof HTMLTextAreaElement || target instanceof HTMLSelectElement) return true;
  return target instanceof HTMLInputElement && target.type !== "range" && target.type !== "checkbox" && target.type !== "color";
}

function onKeyDown(e: KeyboardEvent): void {
  // um aviso aberto fica com o teclado: Esc cancela-o
  if (alertIsOpen()) {
    if (e.key === "Escape") {
      e.preventDefault();
      cancelAlert();
    }
    return;
  }
  // com a Biblioteca ou as Preferências abertas, o teclado é delas: só Esc (fechar) chega aqui
  if (libraryIsOpen() || prefsAreOpen()) {
    if (e.key === "Escape") {
      e.preventDefault();
      closeLibrary();
      closePrefs();
    }
    return;
  }
  const key = e.key.toLowerCase();
  // copiar e cortar (no Mac servem ⌘ e ⌃)
  if ((e.ctrlKey || e.metaKey) && !e.altKey && !e.shiftKey && (key === "c" || key === "x") && copyIsOurs(e.target)) {
    e.preventDefault();
    if (!e.repeat) void copyCurrent(key === "x");
    return;
  }
  if (isTyping(e.target)) return;
  if ((e.ctrlKey || e.metaKey) && e.altKey && key === "l") {
    e.preventDefault();
    void toggleStrip();
    return;
  }
  if (e.ctrlKey || e.metaKey) {
    const actions: Record<string, () => void> = {
      g: () => void groupSelected(!e.shiftKey),
      k: () => void (e.shiftKey ? saveQuickStyle() : undefined),
      f: () => void (e.shiftKey ? commit({ op: "fitArea" }) : undefined),
      o: () => void pickAndOpen(),
      e: () => void exportPng(),
      z: () => void undoRedo(e.shiftKey ? "redo" : "undo"),
      y: () => void undoRedo("redo"),
      d: () => void (tool === "area" && areaSelection() ? areaAction("duplicate") : duplicateSelected()),
      a: selectAll,
      l: () => void openLibrary(),
      ",": () => void openPrefs(),
      "0": () => setScale(fitScale()),
      "1": () => setScale(1),
      "+": () => setScale(scale * 1.25),
      "=": () => setScale(scale * 1.25),
      "-": () => setScale(scale / 1.25),
    };
    const action = actions[key];
    if (action) {
      e.preventDefault();
      action();
    }
    return;
  }
  if (!source || e.altKey) return;
  const step = e.shiftKey ? 10 : 1;
  const plain: Record<string, () => void> = {
    delete: () => void (tool === "area" && areaSelection() ? areaAction("erase") : removeSelected()),
    backspace: () => void (tool === "area" && areaSelection() ? areaAction("erase") : removeSelected()),
    // Enter edita o texto do objeto selecionado
    enter: () => void (tool === "canvas" ? setTool("select") : tool === "cutout" ? cutMarkedBand() : tool === "area" && areaSelection() ? areaAction("lift") : primary && selected.size === 1 ? beginTextEdit({ id: primary }) : undefined),
    escape,
    arrowleft: () => void nudge(-step, 0),
    arrowright: () => void nudge(step, 0),
    arrowup: () => void nudge(0, -step),
    arrowdown: () => void nudge(0, step),
  };
  const found = plain[key] ?? (TOOLS.some((t) => t.key === key) ? () => setTool(TOOLS.find((t) => t.key === key)!.id) : undefined);
  if (found) {
    e.preventDefault();
    found();
  }
}

function bindControls(): void {
  for (const info of TOOLS) {
    const button = document.createElement("button");
    button.type = "button";
    button.dataset.tool = info.id;
    button.textContent = info.title;
    button.title = `${L(info.title)} (${info.key.toUpperCase()})`;
    setIcon(button, info.id as IconName);
    button.addEventListener("click", () => setTool(info.id));
    $("tools").append(button);
  }
  bindDetails();
  setTool("select");
  bindSidePanels();
  initOcr({
    rendered: renderedPixels,
    commit,
    addImage: async (pixels) => {
      // (a imagem que tapa o texto original fica dentro da captura, como uma imagem colada)
      const tmp = document.createElement("canvas");
      tmp.width = pixels.width;
      tmp.height = pixels.height;
      tmp.getContext("2d")!.putImageData(pixels, 0, 0);
      const png = await new Promise<Blob | null>((resolve) => tmp.toBlob(resolve, "image/png"));
      if (!png || !source) throw new Error("não foi possível preparar a imagem");
      const asset = await invoke<string>("add_asset", new Uint8Array(await png.arrayBuffer()));
      source.assets.set(asset, await createImageBitmap(png));
      return asset;
    },
    editText: async (id) => {
      setTool("select");
      select(id);
      await beginTextEdit({ id });
    },
    redraw,
    copyText: (text) => navigator.clipboard.writeText(text),
    showError,
  });
  initAreaTools({
    area: () => source?.view.area ?? null,
    rendered: renderedPixels,
    renderedPng: () => renderPng(source!, 1),
    applied: async (result) => {
      if (!source) return;
      await loadAssets(result.view, source.assets);
      applyEditorView(result, true);
    },
    selectObject: (id) => {
      setTool("select");
      select(id);
    },
    paintedAt: async (p) => {
      const id = await invoke<string | null>("hit_test", { point: p, tolerance: screenToDoc(4) });
      const item = itemById(id);
      return item && unpack(item.annotation.shape).kind === "fill" ? id : null;
    },
    style: (which) => toolStyle(which),
    redraw,
    showError,
    copyPng: async (png) => void (await copyPng(png)),
    cutDone: () => {
      setTool("select");
      select(null);
    },
    reach: () => screenToDoc(6),
    setCursor: (cursor) => {
      canvas.style.cursor = cursor;
    },
  });
  // um Reparo acabou de ser calculado: o desenho repete-se com ele
  setEffectListener(() => window.requestAnimationFrame(redraw));
  void initStrip({ openPath, currentPath: () => videoBarPath() ?? source?.view.path ?? null, closeCapture, openLibrary: () => void openLibrary(), showMenu, showError, rename: (path) => void renameItem(path) });
  applyIcons();
  // as notas dos painéis ficam num «i»: o texto aparece ao parar o rato por cima
  for (const note of document.querySelectorAll("aside.panel .note-small")) note.classList.add("tip-note");
  initTooltips();

  $("open").addEventListener("click", () => void pickAndOpen());
  $("new").addEventListener("click", () => {
    const box = $("new").getBoundingClientRect();
    showMenu(box.left, box.bottom + 4, [
      { label: L("Imagem em branco…"), enabled: true, run: () => void newBlankImage() },
      { label: L("Nova imagem da área de transferência"), enabled: true, run: () => void newImageFromClipboard() },
    ]);
  });
  // o nome em baixo: clicar nele muda o nome do que está aberto
  $("name").title = L("Renomear…");
  $("name").addEventListener("click", () => {
    const path = videoBarPath() ?? source?.view.path ?? null;
    if (path) void renameItem(path);
  });
  $("prefs-button").addEventListener("click", () => void openPrefs());
  initLibrary({ openPath, currentPath: () => videoBarPath() ?? source?.view.path ?? null, closeCapture, showError, showMenu, rename: (path) => void renameItem(path) });
  initPrefs({
    showError,
    languageChanged: () => {
      // a janela volta a carregar-se no idioma novo, com a mesma captura e as Preferências abertas
      sessionStorage.setItem(REOPEN_KEY, JSON.stringify({ path: source?.view.path ?? null }));
      location.reload();
    },
    iconChanged: () => {
      // no Mac a app reinicia sozinha, com a mesma captura e as Preferências abertas
      if (isMac) void invoke("app_relaunch", { open: source?.view.path ?? null, panel: "prefs" }).catch(showError);
    },
    folderChanged: (oldFolder, newFolder) => {
      // a captura aberta foi movida com as outras: volta a abrir-se no sítio novo
      if (!source) return;
      const path = source.view.path;
      void openPath(path.startsWith(oldFolder) ? newFolder + path.slice(oldFolder.length) : path);
    },
  });
  $("export").addEventListener("click", () => void exportPng());
  $("undo").addEventListener("click", () => void undoRedo("undo"));
  $("redo").addEventListener("click", () => void undoRedo("redo"));
  $("zoom-in").addEventListener("click", () => setScale(scale * 1.25));
  $("zoom-out").addEventListener("click", () => setScale(scale / 1.25));
  $("zoom-actual").addEventListener("click", () => setScale(1));
  $("zoom-fit").addEventListener("click", () => setScale(fitScale()));

  propFont.add(new Option("Sistema", ""));
  for (const name of FONT_CHOICES) propFont.add(new Option(name, name));

  // cores e deslizadores: enquanto se arrasta só se mostra como fica; ao largar fica um passo de desfazer
  for (const control of [propColor, propWidth, propOpacity, propFill, propTextColor]) {
    control.addEventListener("input", () => void onPropertyChange(false));
    control.addEventListener("change", () => void onPropertyChange(true));
  }
  for (const control of [propShadow, propLineVisible, propFillOn, propBold, propItalic, propUnderline, propFont, propAlign, propVAlign, propList]) {
    control.addEventListener("change", () => void onPropertyChange(true));
  }
  propSize.addEventListener("change", () => void onFontSizeChange());

  textEditor.addEventListener("input", () => void fitBoxToText());
  textEditor.addEventListener("blur", () => void finishTextEdit(false));
  textEditor.addEventListener("keydown", (e) => {
    e.stopPropagation();
    if (e.key === "Escape") {
      e.preventDefault();
      void finishTextEdit(true);
    } else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) {
      e.preventDefault();
      void finishTextEdit(false);
    }
  });
  canvas.addEventListener("dblclick", (e) => void onDoubleClick(e));
  canvas.addEventListener("contextmenu", (e) => void onContextMenu(e));
  // (sem texto selecionado, o WebKit só ativa Copiar e Cortar no menu Editar se a página disser que os trata)
  for (const name of ["beforecopy", "beforecut"]) {
    document.addEventListener(name, (e) => {
      if (copyIsOurs(e.target) && (name === "beforecopy" || selected.size > 0)) e.preventDefault();
    });
  }
  document.addEventListener("copy", (e) => onCopy(e, false));
  document.addEventListener("cut", (e) => onCopy(e, true));
  document.addEventListener("paste", onPaste);
  // o menu fecha ao clicar fora, com Esc ou ao perder a janela
  document.addEventListener("pointerdown", (e) => {
    if (!(e.target instanceof Node && $("context-menu").contains(e.target))) closeMenu();
  });
  window.addEventListener("blur", closeMenu);

  propRotation.addEventListener("change", () => {
    const degrees = Number(propRotation.value);
    if (selected.size > 0 && Number.isFinite(degrees)) void commit({ op: "setRotation", ids: [...selected], degrees });
  });
  $("rotate-left").addEventListener("click", () => void commit({ op: "rotateBy", ids: [...selected], degrees: -90 }));
  $("rotate-right").addEventListener("click", () => void commit({ op: "rotateBy", ids: [...selected], degrees: 90 }));
  $("rotate-reset").addEventListener("click", () => void commit({ op: "setRotation", ids: [...selected], degrees: 0 }));

  canvas.addEventListener("pointerdown", (e) => void onPointerDown(e));
  canvas.addEventListener("pointermove", onPointerMove);
  canvas.addEventListener("pointerup", (e) => void onPointerUp(e));
  canvas.addEventListener("pointercancel", () => {
    drag = null;
    gesture++;
    redraw();
  });
  window.addEventListener("keydown", onKeyDown);

  // Ctrl + roda (ou pinça no painel tátil): zoom
  stage.addEventListener(
    "wheel",
    (e) => {
      if (!e.ctrlKey && !e.metaKey) return;
      e.preventDefault();
      setScale(scale * Math.exp(-e.deltaY / 300));
    },
    { passive: false },
  );

  // o ecrã mudou de escala (outro monitor): os píxeis do canvas deixam de coincidir com os do ecrã
  window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`).addEventListener("change", redraw);

  void getCurrentWebview().onDragDropEvent((event) => {
    const p = event.payload;
    if (p.type === "enter" || p.type === "over") stage.classList.add("drop");
    else stage.classList.remove("drop");
    if (p.type === "drop" && p.paths.length > 0) void openPath(p.paths[0]);
  });
}

// ---- Captura de ecrã

function startCapture(mode: "region" | "window" | "screen"): void {
  invoke("start_capture", { mode }).catch((err) => showError(`Não foi possível capturar: ${String(err)}`));
}

function bindCapture(): void {
  $("capture").addEventListener("click", () => startCapture("region"));
  void listen<string>("capture-created", (e) => void openPath(e.payload));
  void listen<string>("video-created", (e) => {
    void refreshStrip();
    void openPath(e.payload);
  });
  initPlayer({ showError });
  initPermissions(showError);
  initVideoBar({
    showError,
    libraryChanged: () => void refreshStrip(),
    openPath,
    changed: (video) => {
      // o vídeo ocupa o lugar da imagem: as ferramentas de imagem apagam-se, e o nome e o tamanho em baixo são os dele
      document.body.classList.toggle("video-open", video !== null);
      $("name").textContent = video ? video.name : (source?.view.name ?? "");
      $("size").textContent = video ? `${video.width} × ${video.height}` : source ? `${Math.round(source.view.area.width)} × ${Math.round(source.view.area.height)}` : "";
      void refreshStrip();
    },
  });
  initVideoEditor({
    showError,
    libraryChanged: () => void refreshStrip(),
    annotate: (video, at) => void startAnnotating(video, at),
    redrawAnnotations: (video) => refreshOverlayDrawings(video),
  });
  initAnnotate({
    openPath,
    closeCapture,
    loadCapture,
    currentView: () => source?.view ?? null,
    primary: () => primary,
    move: async (ids, dx, dy) => {
      await commit({ op: "move", ids, dx, dy });
    },
    showError,
  });
  void listen<string>("open-path", (e) => void openPath(e.payload));
  void listen<string>("capture-error", (e) => showError(e.payload));
  // (tentou-se capturar sem a permissão: mostra-se a lista, falte o que faltar)
  void listen("screen-permission", () => void reviewPermissions(true));
  void listen("show-library", () => {
    closePrefs();
    void openLibrary();
  });
  void listen("check-updates", () => void checkUpdates(true));
  void listen("show-prefs", () => {
    closeLibrary();
    void openPrefs();
  });
}

/// Autoteste (`--library-selftest`): usa a Biblioteca e as Preferências como um utilizador, numa pasta de teste com
/// três capturas e um `import.png`. As preferências do teste ficam nessa pasta, não nas do utilizador.
async function librarySelfTest(): Promise<void> {
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const until = async (what: string, ok: () => boolean) => {
    for (let i = 0; i < 150; i++) {
      if (ok()) return;
      await sleep(30);
    }
    throw new Error(`falhou: ${what}`);
  };
  const check = (what: string, ok: boolean) => {
    if (!ok) throw new Error(`falhou: ${what}`);
  };
  const search = $<HTMLInputElement>("library-search");
  const type = (text: string) => {
    search.value = text;
    search.dispatchEvent(new Event("input", { bubbles: true }));
  };
  const cells = () => [...document.querySelectorAll<HTMLElement>(".library-cell")];

  // a pesquisa: sem acentos nem maiúsculas, todas as palavras, em qualquer campo; e o filtro por data
  const sample = (stem: string, extra: Partial<LibraryItem> = {}): LibraryItem => ({
    path: stem, stem, title: null, annotationText: "", recognizedText: null, nameDateMs: null, modifiedMs: 0, folderCapture: false, video: false, seconds: null, ...extra,
  });
  check("fold", fold("Ação À Mão") === "acao a mao");
  const now = new Date(2026, 11, 4, 12, 0, 0);
  const pool = [
    sample("a", { title: "Relatório de Vendas", nameDateMs: new Date(2026, 11, 4, 9, 0, 0).getTime() }),
    sample("b", { annotationText: "Botão errado aqui", nameDateMs: new Date(2026, 10, 20).getTime() }),
    sample("c", { recognizedText: "Fatura n.º 42", nameDateMs: new Date(2025, 5, 1).getTime() }),
  ];
  const stems = (query: string, date: Parameters<typeof filterItems>[2]) => filterItems(pool, query, date, now).map((i) => i.stem).join("");
  check("pesquisa por nome", stems("relatorio VENDAS", "all") === "a");
  check("pesquisa por anotação", stems("botao", "all") === "b");
  check("pesquisa por texto da imagem", stems("fatura 42", "all") === "c");
  check("pesquisa sem resultados", stems("fatura vendas", "all") === "");
  check("hoje", stems("", "today") === "a");
  check("últimos 30 dias", stems("", "month") === "ab");
  check("este ano", stems("", "year") === "ab" && stems("", "all") === "abc");
  // ordenar e filtrar por tipo
  const named = [sample("Captura 10"), sample("captura 2"), sample("Ávila", { video: true }), sample("Bolo")];
  const order = (o: Parameters<typeof sortItems>[1]) => sortItems(named, o).map((i) => i.stem).join("|");
  check("ordenar por nome: sem ligar a maiúsculas e acentos, números como números", order("name") === "Ávila|Bolo|captura 2|Captura 10");
  check("ordenar por nome ao contrário", order("name-desc") === "Captura 10|captura 2|Bolo|Ávila");
  check("só imagens e só vídeos", named.filter((i) => kindMatches(i, "images")).length === 3 && named.filter((i) => kindMatches(i, "videos")).map((i) => i.stem).join() === "Ávila");
  check("ordenar por data", sortItems(pool, "newest").map((i) => i.stem).join("") === "abc" && sortItems(pool, "oldest").map((i) => i.stem).join("") === "cba");
  // (a grelha a seguir é verificada com a ordem e os filtros de omissão, seja o que for que o utilizador escolheu)
  $<HTMLSelectElement>("library-sort").value = "newest";
  $<HTMLSelectElement>("library-kind").value = "all";

  // a grelha: as três capturas, da mais recente para a mais antiga, com miniatura
  $("strip-library").click();
  await until("a biblioteca mostra as três capturas", () => shownPaths().length === 3);
  const all = shownPaths();
  check("ordem da biblioteca", [...all].sort().reverse().join("|") === all.join("|"));
  check("contador", $("library-count").textContent === "3");
  await until("as miniaturas aparecem", () => cells().every((c) => (c.querySelector("img")?.naturalWidth ?? 0) > 0));
  type("09.43");
  check("pesquisa na grelha", shownPaths().length === 1 && shownPaths()[0].includes("09.43.33"));
  type("zzzz");
  check("pesquisa sem resultados na grelha", shownPaths().length === 0 && !$("library-empty").hidden && $("library-empty").textContent!.includes("Nenhuma captura"));
  $("library-clear").click();
  check("limpar a pesquisa", shownPaths().length === 3 && search.value === "");

  // a faixa por baixo do editor mostra as mesmas capturas; ocultar uma tira-a da faixa mas não da biblioteca
  await until("a faixa mostra as três capturas", () => stripPaths().length === 3 && stripPaths().join("|") === all.join("|"));
  await setHiddenFromStrip(all[2], true);
  check("a captura oculta sai da faixa", stripPaths().length === 2 && !stripPaths().includes(all[2]) && shownPaths().length === 3);
  await setHiddenFromStrip(all[2], false);
  check("e volta a aparecer", stripPaths().length === 3);
  $("strip-toggle").click();
  await until("o botão esconde a faixa", () => $("strip").hidden === true);
  $("strip-toggle").click();
  await until("e volta a mostrá-la", () => !$("strip").hidden && stripPaths().length === 3);

  // clicar abre no editor e fecha a biblioteca; ao reabrir, a captura aberta vem marcada
  cells()[0].click();
  await until("a captura abre no editor", () => source?.view.path === all[0] && !libraryIsOpen());
  await until("a faixa marca a captura aberta", () => document.querySelector<HTMLElement>(".strip-cell.current")?.dataset.path === all[0]);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "l", ctrlKey: true, bubbles: true }));
  await until("Ctrl+L reabre a biblioteca", () => libraryIsOpen() && shownPaths().length === 3);
  await until("a captura aberta vem marcada", () => cells()[0]?.classList.contains("current") === true);
  check("só a aberta vem marcada", !cells()[1].classList.contains("current"));

  // botão direito → Mover para a Reciclagem: sai da grelha e o editor fica vazio
  cells()[0].dispatchEvent(new MouseEvent("contextmenu", { clientX: 300, clientY: 200, bubbles: true, cancelable: true }));
  const trash = document.querySelector<HTMLButtonElement>(`#context-menu button[data-label="${L("Mover para a Reciclagem")}"]`);
  check("menu da captura", trash !== null && !$("context-menu").hidden);
  trash!.click();
  await until("a captura sai da biblioteca", () => shownPaths().length === 2 && !shownPaths().includes(all[0]));
  check("o editor fica sem captura", source === null && !empty.hidden);

  // importar uma imagem cria uma captura nova
  const folder = all[0].slice(0, Math.max(all[0].lastIndexOf("\\"), all[0].lastIndexOf("/")));
  const created = await invoke<string[]>("import_images", { paths: [`${folder}/import.png`] });
  check("importar criou uma captura", created.length === 1);
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  check("Esc fecha a biblioteca", !libraryIsOpen());
  $("strip-library").click();
  await until("a imagem importada aparece", () => shownPaths().length === 3 && shownPaths().includes(created[0]));

  // o texto das imagens é reconhecido em segundo plano e passa a contar para a pesquisa
  for (let i = 0; i < 600 && (pendingText() > 0 || recognizedTextOf(created[0]) === null); i++) await sleep(100);
  check("o reconhecimento de texto acabou", pendingText() === 0 && recognizedTextOf(created[0]) !== null);
  // (a pesquisa usa uma palavra que o próprio reconhecimento leu: o teste não depende do que a imagem mostra)
  const word = (recognizedTextOf(created[0]) ?? "").split(/\s+/).find((w) => /^[\p{L}\p{N}]{4,}$/u.test(w));
  if (word) {
    type(word);
    check("pesquisa pelo texto da imagem importada", shownPaths().includes(created[0]));
  }
  type("");
  check("o texto ficou guardado na captura", (await invoke<{ items: LibraryItem[] }>("library_list")).items.every((i) => i.recognizedText !== null));
  $("library-close").click();

  // preferências: sombra, regras do atalho, gravar uma combinação, repor
  $("prefs-button").click();
  await until("as preferências abrem", () => prefsAreOpen() && currentSettings() !== null);
  const shortcut = $<HTMLButtonElement>("prefs-shortcut");
  const shadow = $<HTMLInputElement>("prefs-shadow");
  check("valores por omissão", shortcut.textContent === "Ctrl+Shift+4" && shadow.checked && $<HTMLButtonElement>("prefs-shortcut-reset").disabled);
  shadow.click();
  await until("a sombra desliga-se e fica guardada", () => currentSettings()?.windowShadow === false);
  check("a sombra foi lida de volta", (await invoke<{ windowShadow: boolean }>("get_settings")).windowShadow === false);
  const refused = await applyShortcut({ ctrl: false, alt: false, shift: true, meta: false, code: "KeyA", label: "A" });
  check("atalho sem Ctrl/Alt é recusado", refused !== null && $("prefs-shortcut-note").classList.contains("warning") && shortcut.textContent === "Ctrl+Shift+4");
  check("Alt+F4 é recusado", (await applyShortcut({ ctrl: false, alt: true, shift: false, meta: false, code: "F4", label: "F4" }))?.includes("Alt+F4") === true);
  shortcut.click();
  check("a gravar", shortcut.textContent === "Carregue na nova combinação…");
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", code: "Escape", bubbles: true, cancelable: true }));
  check("Esc cancela a gravação sem fechar as preferências", shortcut.textContent === "Ctrl+Shift+4" && prefsAreOpen());
  shortcut.click();
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Control", code: "ControlLeft", ctrlKey: true, bubbles: true, cancelable: true }));
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "k", code: "KeyK", ctrlKey: true, altKey: true, bubbles: true, cancelable: true }));
  await until("a combinação gravada fica em vigor", () => shortcut.textContent === "Ctrl+Alt+K");
  check("guardada", (await invoke<{ shortcutShown: string }>("get_settings")).shortcutShown === "Ctrl+Alt+K");
  check("o editor não reagiu à tecla gravada", !libraryIsOpen());
  $("prefs-shortcut-reset").click();
  await until("repor o padrão", () => shortcut.textContent === "Ctrl+Shift+4");
  $("prefs-close").click();
  check("as preferências fecham", !prefsAreOpen());

  // ícone da aplicação: as cinco variantes; escolher uma; uma imagem do utilizador passa a «Personalizado»
  $("prefs-button").click();
  const tiles = () => [...document.querySelectorAll<HTMLElement>("#prefs-icons .icon-tile")];
  await until("as variantes do ícone aparecem", () => tiles().length === 6 && tiles().every((t) => (t.querySelector("img")?.naturalWidth ?? 0) > 0));
  check("o ícone original vem escolhido", selectedIcon() === "original");
  tiles()[1].click();
  await until("escolher a variante Aurora", () => selectedIcon() === "Aurora");
  await invoke("import_app_icon", { path: `${folder}/import.png` });
  check("a imagem do utilizador fica guardada como ícone", (await invoke<{ selected: string; choices: unknown[] }>("app_icons")).selected === "custom");
  await invoke("select_app_icon", { id: "original" });

  // atualizações: ligadas por omissão; a escolha fica guardada (os testes nunca contactam o servidor)
  const auto = $<HTMLInputElement>("prefs-update-auto");
  check("atualizações automáticas ligadas por omissão", auto.checked && $("prefs-version").textContent!.startsWith("Versão "));
  auto.click();
  await until("desligar as atualizações automáticas", () => currentSettings()?.updateAutoCheck === false);
  check("verificação sem rede nos testes", (await invoke<{ state: string }>("check_updates", { manual: true })).state === "none");

  // falhas: a primeira abertura não avisa; uma falha nova avisa uma só vez; o pedido não leva caminhos de pastas
  type Crash = { failure: string } | null;
  check("sem falhas por ver", (await invoke<Crash>("crash_latest", { unseenOnly: true })) === null);
  await sleep(1100);
  await invoke("crash_write_test");
  check("a falha nova avisa", (await invoke<Crash>("crash_latest", { unseenOnly: true }))?.failure === "falha de teste");
  check("e só uma vez", (await invoke<Crash>("crash_latest", { unseenOnly: true })) === null);
  $("prefs-crash").click();
  const alertTitle = () => document.querySelector(".alert-panel h2")?.textContent ?? "";
  const alertButton = (id: string) => document.querySelector<HTMLButtonElement>(`.alert-buttons button[data-id="${id}"]`)!;
  await until("o relatório de falha abre", () => alertTitle() === "Último relatório de falha");
  alertButton("copy").click();
  check("copiar não fecha o aviso", alertTitle() === "Último relatório de falha");
  const issue = await invoke<string>("crash_issue");
  check("pedido no GitHub sem caminhos", issue.startsWith("https://github.com/LestatPirate/toth-preview/issues/new?") && !issue.includes("alguem") && issue.includes("falha%20de%20teste"));
  window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
  check("Esc fecha o aviso mas não as preferências", alertTitle() === "" && prefsAreOpen());

  // desinstalar: pergunta primeiro; cancelar não faz nada (e nos testes nada é apagado)
  $("prefs-uninstall").click();
  await until("a pergunta de desinstalar", () => alertTitle() === "Desinstalar o Toth?");
  const withCaptures = document.querySelector<HTMLInputElement>(".alert-check input")!;
  check("a caixa das capturas conta-as", !withCaptures.disabled && document.querySelector(".alert-check")!.textContent!.includes("(3 em "));
  alertButton("cancel").click();
  check("cancelar fecha a pergunta", alertTitle() === "");
  const plan = await invoke<{ capturesTrashed: boolean; appRemoved: boolean; residues: string[] }>("uninstall", { withCaptures: true });
  check("o plano de desinstalação", plan.capturesTrashed && plan.residues.every((r) => /io\.github\.lestatpirate\.toth\.preview$|[\\/]toth-[^\\/]+$/i.test(r)));
  check("nos testes nada é apagado", (await invoke<{ items: unknown[] }>("library_list")).items.length === 3);

  // idioma: em inglês, o que está no ecrã e o que vier a aparecer fica traduzido
  check("idioma do sistema por omissão", document.querySelector(`#prefs-language [aria-pressed="true"]`)?.getAttribute("data-language") === "system");
  applyLanguage("en");
  await sleep(50);
  check("inglês: títulos e botões", $("prefs-button").title.startsWith("Preferences") && $("prefs-update-now").textContent === "Check now");
  check("inglês: frases com valores", L("Versão %@", "1.2") === "Version 1.2" && L("frase que não existe") === "frase que não existe");
  check("inglês: ferramentas", document.querySelector<HTMLElement>(`#tools button[data-tool="rect"]`)!.getAttribute("aria-label") === "Rectangle");
  noLayers.textContent = "Sem captura aberta.";
  await sleep(50);
  check("inglês: texto que aparece depois", noLayers.textContent !== "Sem captura aberta.");
  check("datas em inglês", locale() === "en-US");
  applyLanguage("pt");
  $("prefs-close").click();

  await openPath(created[0]);
  await invoke("finish_render", await renderPng(source!, 1));
}

/// Autoteste (`--capture-selftest`): captura o ecrã de verdade, com os gestos da seleção simulados, e confere o
/// que ficou guardado. Usa a pasta dada em vez da pasta das capturas e não toca na área de transferência.
async function captureSelfTest(): Promise<void> {
  type Outcome = { kind: "created"; path: string } | { kind: "cancelled" } | { kind: "text"; text: string } | { kind: "error"; message: string };
  const outcomes: Outcome[] = [];
  let wake: (() => void) | null = null;
  const push = (o: Outcome) => {
    outcomes.push(o);
    wake?.();
  };
  await listen<string>("capture-created", (e) => push({ kind: "created", path: e.payload }));
  await listen("capture-cancelled", () => push({ kind: "cancelled" }));
  await listen<string>("text-captured", (e) => push({ kind: "text", text: e.payload }));
  await listen<string>("capture-error", (e) => push({ kind: "error", message: e.payload }));
  const next = async (what: string): Promise<Outcome> => {
    if (outcomes.length === 0) {
      await Promise.race([new Promise<void>((r) => (wake = r)), new Promise((r) => setTimeout(r, 20000))]);
    }
    const o = outcomes.shift();
    if (!o) throw new Error(`falhou: ${what} (sem resposta)`);
    if (o.kind === "error") throw new Error(`falhou: ${what}: ${o.message}`);
    return o;
  };
  const capture = async (what: string, mode: string, script: string | null): Promise<DocumentView> => {
    await invoke("start_capture", { mode, script });
    const o = await next(what);
    if (o.kind !== "created") throw new Error(`falhou: ${what} (cancelada)`);
    if (!/[\\/]Toth_\d{4}-\d\d-\d\d_\d\d\.\d\d\.\d\d(_\d+)?\.capture$/.test(o.path)) throw new Error(`falhou: nome da captura (${o.path})`);
    await openPath(o.path);
    if (!source || source.view.path !== o.path) throw new Error(`falhou: ${what} não abriu no editor`);
    // (o rato, se estava na zona capturada, vem como objeto à parte, todo dentro da imagem)
    const extra = source.view.items;
    if (extra.length > 1 || extra.some((i) => i.kindName !== "Rato")) throw new Error(`falhou: ${what} trouxe anotações`);
    const a = source.view.area;
    if (a.width !== source.view.document.canvasWidth || a.height !== source.view.document.canvasHeight) throw new Error(`falhou: ${what}: o rato mudou o tamanho da imagem`);
    return source.view;
  };
  const size = (v: DocumentView) => [v.document.canvasWidth, v.document.canvasHeight];

  // região: arrastar 300×200, redimensionar para 340×220, mover, Enter
  const region = await capture("capturar uma região", "region", "region");
  const [rw, rh] = size(region);
  const k = rw / 340;
  if (k < 1 || Math.abs(rh - 220 * k) > 1.01) throw new Error(`falhou: tamanho da região (${rw}×${rh})`);
  const regionPath = region.path;

  // cancelar com Esc: nada é guardado
  await invoke("start_capture", { mode: "region", script: "cancel" });
  if ((await next("cancelar")).kind !== "cancelled") throw new Error("falhou: Esc não cancelou a captura");

  // janela: clique na janela sugerida e botão Capturar
  const win = await capture("capturar uma janela", "window", "window");
  if (size(win).some((v) => v < 40)) throw new Error(`falhou: tamanho da janela (${size(win).join("×")})`);

  // a janela inteira escolhida com um clique: capturada sozinha, com sombra numa margem transparente
  const alone = await capture("capturar uma janela sozinha", "window", "pick");
  if (!alone.document.transparentBackground) throw new Error("falhou: a janela sozinha devia ter fundo transparente");
  if (size(alone).some((v) => v < 200 + 2 * 40)) throw new Error(`falhou: tamanho da janela sozinha (${size(alone).join("×")})`);
  const alonePath = alone.path;

  // rolagem: uma janela de teste rola sozinha 1440 pontos; a região dentro dela é capturada e juntada
  await invoke("open_scroll_test");
  await new Promise((r) => setTimeout(r, 900));
  await invoke("start_capture", { mode: "region", script: "scroll:100,100,560,440" });
  type Scroll = { width: number; height: number; frames: number; health: string };
  let scroll: Scroll | null = null;
  let still = 0;
  for (let i = 0; i < 300 && still < 12; i++) {
    await new Promise((r) => setTimeout(r, 100));
    const now = await invoke<Scroll>("scroll_status").catch(() => null);
    // acabou quando já juntou capturas e o tamanho deixa de crescer
    still = now && scroll && now.frames >= 10 && now.height === scroll.height ? still + 1 : 0;
    scroll = now ?? scroll;
  }
  if (!scroll || scroll.frames < 10) throw new Error(`falhou: a rolagem juntou ${scroll?.frames ?? 0} capturas`);
  if (scroll.health !== "ok") throw new Error(`falhou: estado da rolagem ${scroll.health}`);
  await invoke("scroll_finish");
  const rolled = await next("capturar com rolagem");
  if (rolled.kind !== "created") throw new Error("falhou: a rolagem não criou uma captura");
  await openPath(rolled.path);
  const dpr = window.devicePixelRatio;
  const wantW = Math.round(660 * dpr) - Math.round(100 * dpr);
  const wantH = Math.round(540 * dpr) - Math.round(100 * dpr) + Math.round(1440 * dpr);
  const [gotW, gotH] = size(source!.view);
  if (gotW !== wantW || Math.abs(gotH - wantH) > 2) throw new Error(`falhou: tamanho da rolagem ${gotW}×${gotH}, esperado ${wantW}×${wantH}`);
  if (gotW !== scroll.width || gotH !== scroll.height) throw new Error("falhou: a barra mostrava outro tamanho");
  // a moldura azul e a barra não entram na imagem
  await renderPng(source!, 1);
  const strip = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height).data;
  for (let i = 0; i < strip.length; i += 4) {
    if (strip[i] < 40 && Math.abs(strip[i + 1] - 122) < 12 && strip[i + 2] > 235) throw new Error("falhou: a moldura azul entrou na imagem da rolagem");
  }

  // «Texto»: reconhece o texto de uma área larga do ecrã; não guarda captura nem abre o editor
  const before = source?.view.path;
  await invoke("start_capture", { mode: "region", script: "text" });
  const read = await next("capturar texto");
  if (read.kind !== "text") throw new Error("falhou: o botão Texto não devolveu texto");
  if (read.text.trim().length === 0) throw new Error("falhou: não foi reconhecido texto nenhum no ecrã");
  if (source?.view.path !== before) throw new Error("falhou: capturar texto não devia abrir nada no editor");

  // ecrã inteiro: sem seleção
  const screen = await capture("capturar o ecrã inteiro", "screen", null);
  const [sw, sh] = size(screen);
  // no Mac o rato vem como objeto, e apaga-se como qualquer outro
  if (isMac) {
    const pointer = source!.view.items[0];
    if (!pointer) throw new Error("falhou: o rato devia vir como objeto na captura do ecrã");
    select(pointer.annotation.id);
    window.dispatchEvent(new KeyboardEvent("keydown", { key: "Delete", bubbles: true }));
    for (let i = 0; i < 100 && source!.view.items.length > 0; i++) await new Promise((r) => setTimeout(r, 30));
    if (source!.view.items.length > 0) throw new Error("falhou: o rato não se apagou");
  }
  if (sw < rw || sh < rh || sw < 640) throw new Error(`falhou: tamanho do ecrã (${sw}×${sh})`);
  if (new Set([regionPath, win.path, alonePath, screen.path]).size !== 4) throw new Error("falhou: capturas com o mesmo nome");

  // a região guardada desenha-se e tem píxeis (não ficou preta nem vazia)
  await openPath(regionPath);
  const png = await renderPng(source!, 1);
  const probe = canvas.getContext("2d")!.getImageData(0, 0, canvas.width, canvas.height).data;
  let lit = 0;
  for (let i = 0; i < probe.length; i += 4 * 97) if (probe[i] + probe[i + 1] + probe[i + 2] > 24) lit++;
  if (lit === 0) throw new Error("falhou: a região capturada está toda preta");
  await invoke("finish_render", png);
}

/// Depois de mudar o idioma a janela recarrega-se: aqui fica o que reabrir.
const REOPEN_KEY = "toth.reopen";

window.addEventListener("DOMContentLoaded", async () => {
  const args = await invoke<StartupArgs>("startup_args");
  await initLanguage();
  if (args.open && args.render_out && !args.selftest) {
    await renderAndExit(args.open);
    return;
  }
  bindControls();
  if (args.capture_selftest) {
    try {
      await captureSelfTest();
    } catch (err) {
      await invoke("fail_render", { message: String(err) });
    }
    return;
  }
  if (args.library_selftest) {
    try {
      await librarySelfTest();
    } catch (err) {
      await invoke("fail_render", { message: String(err) });
    }
    return;
  }
  bindCapture();
  if (args.open && args.ops_selftest) {
    // autoteste da imagem em branco e do renomear (na pasta de `--library`; não toca na área de transferência)
    const lines: string[] = [];
    const check = (what: string, ok: boolean, detail = "") => lines.push(`${ok ? "certo" : "FALHOU"}: ${what}${detail ? ` (${detail})` : ""}`);
    const fails = async (run: () => Promise<unknown>) => run().then(() => "", (e) => String(e));
    try {
      await openPath(args.open);
      check("a captura dada abre", source?.view.path === args.open, $("name").textContent ?? "");
      const blank = await invoke<string>("new_blank_capture", { width: 300, height: 200, transparent: false });
      await openPath(blank);
      check("a imagem em branco é criada e abre com o tamanho pedido", source?.view.path === blank && source.view.area.width === 300 && source.view.area.height === 200, `${source?.view.area.width} × ${source?.view.area.height}`);
      const renamed = await invoke<string>("library_rename", { path: blank, name: "  Relatório de vendas  " });
      check("renomear muda o ficheiro e limpa os espaços", stemOf(renamed) === "Relatório de vendas" && renamed !== blank, stemOf(renamed));
      check("o nome antigo deixa de abrir", (await fails(() => loadCapture(blank))) !== "");
      await openPath(renamed);
      check("a captura abre pelo nome novo, que aparece em baixo", source?.view.path === renamed && $("name").textContent === "Relatório de vendas", $("name").textContent ?? "");
      await commit({ op: "add", shape: { rect: { origin: { x: 20, y: 20 }, width: 80, height: 40 } }, style: toolStyle("rect") });
      check("depois de renomear continua a editar-se", source?.view.items.length === 1);
      const taken = await fails(() => invoke("library_rename", { path: args.open, name: "Relatório de vendas" }));
      check("um nome já usado é recusado", taken.includes("Já existe"), taken);
      const bad = await fails(() => invoke("library_rename", { path: renamed, name: "a/b" }));
      check("um nome com / é recusado", bad !== "" , bad);
      const empty = await fails(() => invoke("new_blank_capture", { width: 0, height: 10, transparent: true }));
      check("uma imagem em branco sem tamanho é recusada", empty !== "", empty);
      const clear = await invoke<string>("new_blank_capture", { width: 64, height: 48, transparent: true });
      await openPath(clear);
      check("a imagem transparente abre", source?.view.path === clear && source.view.area.width === 64);
      await invoke("fail_render", { message: `RESULTADO\n${lines.join("\n")}` });
    } catch (err) {
      await invoke("fail_render", { message: `${lines.join("\n")}\nerro: ${String(err)}` });
    }
    return;
  }
  if (args.open && args.videobar_selftest) {
    // autoteste da barra do vídeo: o resultado sai como texto (uma linha por verificação)
    try {
      await openPath(args.open);
      const lines = await videoBarSelfTest();
      await invoke("fail_render", { message: `RESULTADO\n${lines.join("\n")}` });
    } catch (err) {
      await invoke("fail_render", { message: String(err) });
    }
    return;
  }
  if (args.open && args.ocr_edit) {
    // autoteste do «Texto da imagem»: todas as linhas passam a texto editável e o resultado é gravado
    try {
      await openPath(args.open);
      await recognize();
      await editAllBlocks();
      await invoke("finish_render", await renderPng(source!, 1));
    } catch (err) {
      await invoke("fail_render", { message: String(err) });
    }
    return;
  }
  if (args.open && args.selftest) {
    try {
      await editSelfTest(args.open);
    } catch (err) {
      await invoke("fail_render", { message: String(err) });
    }
    return;
  }
  try {
    const info = await invoke<AppInfo>("app_info");
    $("app-info").textContent = `${info.name} ${info.version} · ${info.os} ${info.arch} · formato .capture ${info.capture_format}`;
  } catch (err) {
    $("app-info").textContent = `Sem ligação ao núcleo: ${String(err)}`;
  }
  if (args.open) await openPath(args.open);
  if (args.panel === "library") await openLibrary();
  if (args.panel === "prefs") await openPrefs();
  // (`--panel <ferramenta>` abre já com essa ferramenta ativa: tela, step, stamp…)
  const startTool = TOOLS.find((t) => t.id === (args.panel === "tela" ? "canvas" : args.panel));
  if (startTool && source) setTool(startTool.id);
  const reopen = sessionStorage.getItem(REOPEN_KEY);
  if (reopen) {
    sessionStorage.removeItem(REOPEN_KEY);
    const path = (JSON.parse(reopen) as { path: string | null }).path;
    if (path) await openPath(path);
    await openPrefs();
    return;
  }
  void invoke<{ shortcutShown: string }>("get_settings").then((v) => showCaptureShortcut(v.shortcutShown)).catch(() => undefined);
  // ao abrir revêem-se as permissões: a lista só aparece se faltar alguma
  void reviewPermissions();
  // como no Mac: um relatório de falha por ver aos 3 s, e a verificação diária de atualizações aos 4 s
  window.setTimeout(() => void checkCrashAtLaunch(), 3000);
  window.setTimeout(() => void checkUpdates(false), 4000);
});
