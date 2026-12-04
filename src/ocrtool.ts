// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Ferramenta «Texto da imagem»: reconhece as linhas de texto do documento tal como está desenhado. Clicar numa
// linha marca-a (para copiar); duplo clique torna-a editável: o original é apagado com um Reparo e fica uma caixa
// de Texto com as mesmas palavras, tamanho, cor e peso. Segue `TextRecognition.swift` e `EditorModel.swift`.

import { invoke } from "@tauri-apps/api/core";
import { L } from "./i18n";
import { PAD_X, PAD_Y, cssFont } from "./text";
import type { EditOp, Point, Rect, Style } from "./types";
import { defaultStyle } from "./types";

/// Uma linha de texto reconhecida, com a caixa das letras em coordenadas do documento.
export interface TextBlock {
  id: number;
  text: string;
  rect: Rect;
}

/// O estilo que se adivinha do texto na imagem, para a caixa de texto editável ficar parecida.
export interface GuessedStyle {
  fontSize: number;
  colorHex: string;
  bold: boolean;
  serif: boolean;
  monospaced: boolean;
}

export interface OcrHost {
  /// O documento desenhado à escala 1 e o ponto do documento onde fica o seu canto superior esquerdo.
  rendered(): Promise<{ image: ImageData; origin: Point } | null>;
  commit(op: EditOp): Promise<{ createdAll: string[] } | null>;
  /// Seleciona a caixa de texto criada, volta a Mover e abre a edição do texto.
  editText(id: string): Promise<void>;
  redraw(): void;
  copyText(text: string): Promise<void>;
  showError(message: string): void;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let host: OcrHost;
let blocks: TextBlock[] = [];
const marked = new Set<number>();
let busy = false;
let problem: string | null = null;
/// Cada reconhecimento tem um número: uma resposta antiga (de um pedido anterior) é ignorada.
let run = 0;
let nextId = 1;

export function ocrBlocks(): TextBlock[] {
  return blocks;
}

export function ocrMarked(): ReadonlySet<number> {
  return marked;
}

export function ocrBusy(): boolean {
  return busy;
}

/// A fonte guardada no documento para o estilo adivinhado (as mesmas do Mac; cada sistema tem as suas parecidas).
export function fontNameFor(g: Pick<GuessedStyle, "serif" | "monospaced">): string | undefined {
  if (g.monospaced) return "Menlo";
  if (g.serif) return "Times New Roman";
  return undefined;
}

const DESCENDERS = "gjpqyçQ,;";
const hasDescender = (text: string) => [...text].some((c) => DESCENDERS.includes(c));
const hasTallLetter = (text: string) => [...text].some((c) => "bdfhklt".includes(c) || /\p{Lu}|\p{N}/u.test(c));

let measurer: CanvasRenderingContext2D | null = null;
function metrics(font: string, text: string): TextMetrics {
  measurer ??= document.createElement("canvas").getContext("2d")!;
  measurer.font = font;
  return measurer.measureText(text);
}

/// Tamanho da letra: pela largura (o texto escrito com a fonte adivinhada deve ocupar a largura do bloco) e pela
/// altura (altura das maiúsculas, mais os descendentes se os houver), com a largura a mandar mais.
export function guessFontSize(block: TextBlock, g: Pick<GuessedStyle, "bold" | "serif" | "monospaced">): number {
  const font = cssFont({ fontName: fontNameFor(g), bold: g.bold, italic: false }, 100);
  const w100 = metrics(font, block.text).width;
  const byWidth = w100 > 0 ? (block.rect.width / w100) * 100 : 20;
  const top = metrics(font, hasTallLetter(block.text) ? "H" : "x").actualBoundingBoxAscent / 100;
  const bottom = hasDescender(block.text) ? (metrics(font, "p").actualBoundingBoxDescent / 100) * 0.8 : 0;
  const byHeight = top + bottom > 0 ? block.rect.height / (top + bottom) : byWidth;
  // as caixas do reconhecimento têm uma pequena margem à volta das letras (~10 %): descontada aqui
  const size = (byWidth * 0.65 + byHeight * 0.35) * 0.88;
  return Math.max(6, Math.min(400, Math.round(size * 2) / 2));
}

/// Adivinha cor, peso, serifa e monoespaçamento a partir dos píxeis do bloco. `image`: o documento desenhado, com o
/// canto superior esquerdo em `origin`.
export function guessStyle(block: TextBlock, image: ImageData, origin: Point): GuessedStyle {
  const { width, height, data } = image;
  const r = block.rect;
  const x0 = Math.max(0, Math.floor(r.x - origin.x)), y0 = Math.max(0, Math.floor(r.y - origin.y));
  const x1 = Math.min(width, Math.ceil(r.x + r.width - origin.x)), y1 = Math.min(height, Math.ceil(r.y + r.height - origin.y));
  const bw = x1 - x0, bh = y1 - y0;
  let colorHex = "#000000";
  let bold = false, serif = false, monospaced = false;
  if (bw > 2 && bh > 2) {
    const px = (x: number, y: number): [number, number, number] => {
      const o = (y * width + x) * 4;
      return [data[o], data[o + 1], data[o + 2]];
    };
    // fundo: a cor mais comum na moldura à volta (1 px fora do bloco, ou a borda do bloco)
    const hist = new Map<number, { n: number; c: [number, number, number] }>();
    const fx0 = Math.max(0, x0 - 1), fy0 = Math.max(0, y0 - 1), fx1 = Math.min(width - 1, x1), fy1 = Math.min(height - 1, y1);
    const count = (x: number, y: number) => {
      const c = px(x, y);
      const k = ((c[0] >> 4) << 8) | ((c[1] >> 4) << 4) | (c[2] >> 4);
      const e = hist.get(k);
      if (e) e.n++;
      else hist.set(k, { n: 1, c });
    };
    for (let x = fx0; x <= fx1; x++) for (const y of [fy0, fy1]) count(x, y);
    for (let y = fy0; y <= fy1; y++) for (const x of [fx0, fx1]) count(x, y);
    let bg: [number, number, number] = [255, 255, 255];
    let most = 0;
    for (const e of hist.values()) {
      if (e.n > most) {
        most = e.n;
        bg = e.c;
      }
    }
    const dist = (c: [number, number, number]) => Math.max(Math.abs(c[0] - bg[0]), Math.abs(c[1] - bg[1]), Math.abs(c[2] - bg[2]));
    // tinta: o que mais se afasta do fundo
    let maxD = 0;
    for (let y = y0; y < y1; y++) for (let x = x0; x < x1; x++) maxD = Math.max(maxD, dist(px(x, y)));
    const inkT = Math.max(40, Math.floor((maxD * 55) / 100)), coreT = Math.max(60, Math.floor((maxD * 80) / 100));
    const ink = new Uint8Array(bw * bh);
    let sr = 0, sg = 0, sb = 0, n = 0;
    for (let y = y0; y < y1; y++) {
      for (let x = x0; x < x1; x++) {
        const c = px(x, y);
        const d = dist(c);
        if (d >= inkT) ink[(y - y0) * bw + (x - x0)] = 1;
        if (d >= coreT) {
          sr += c[0];
          sg += c[1];
          sb += c[2];
          n++;
        }
      }
    }
    const hex = (v: number) => Math.floor(v).toString(16).padStart(2, "0").toUpperCase();
    if (n > 0) colorHex = `#${hex(sr / n)}${hex(sg / n)}${hex(sb / n)}`;
    // traço: mediana dos comprimentos das sequências horizontais de tinta
    const runs: number[] = [];
    for (let y = 0; y < bh; y++) {
      let len = 0;
      for (let x = 0; x < bw; x++) {
        if (ink[y * bw + x]) len++;
        else if (len > 0) {
          runs.push(len);
          len = 0;
        }
      }
      if (len > 0) runs.push(len);
    }
    runs.sort((a, b) => a - b);
    const stroke = runs.length === 0 ? 0 : runs[Math.floor(runs.length / 2)];
    // altura das maiúsculas ≈ altura do bloco sem os descendentes
    const desc = hasDescender(block.text);
    const capH = bh * (desc ? 0.75 : 1);
    bold = capH > 0 && stroke / capH > 0.155;
    // serifa: a fila da base tem muito mais tinta do que as filas do meio (os «pés» das letras)
    const rowInk = new Array<number>(bh).fill(0);
    for (let y = 0; y < bh; y++) for (let x = 0; x < bw; x++) if (ink[y * bw + x]) rowInk[y]++;
    const baseEnd = desc ? Math.floor(bh * 0.78) : bh;
    const baseStart = Math.max(0, baseEnd - Math.max(2, Math.floor(bh / 6)));
    if (baseEnd > baseStart && bh >= 10) {
      const base = Math.max(...rowInk.slice(baseStart, baseEnd));
      const third = Math.floor(bh / 3);
      const mid = rowInk.slice(third, Math.max(third + 1, baseStart)).sort((a, b) => a - b);
      const midMedian = mid.length === 0 ? 0 : mid[Math.floor(mid.length / 2)];
      serif = midMedian > 0 && base / midMedian > 1.9 && !bold;
    }
    // monoespaçada: os centros das letras (sequências de colunas com tinta) caem numa grelha de avanço fixo
    const centers: number[] = [];
    let start = -1;
    for (let x = 0; x <= bw; x++) {
      let any = false;
      if (x < bw) {
        for (let y = 0; y < bh; y++) {
          if (ink[y * bw + x]) {
            any = true;
            break;
          }
        }
      }
      if (any && start < 0) start = x;
      if (!any && start >= 0) {
        centers.push((start + x - 1) / 2);
        start = -1;
      }
    }
    if (centers.length >= 6) {
      const diffs = centers.slice(1).map((c, i) => c - centers[i]).sort((a, b) => a - b);
      const med = diffs[Math.floor(diffs.length / 2)];
      const single = diffs.filter((d) => d > med * 0.7 && d < med * 1.3);
      const advance = single.reduce((a, b) => a + b, 0) / Math.max(1, single.length);
      if (advance >= 4) {
        const onGrid = centers.filter((c) => {
          const k = (c - centers[0]) / advance;
          return Math.abs(k - Math.round(k)) <= 0.2;
        }).length;
        monospaced = onGrid / centers.length >= 0.9;
      }
    }
  }
  const guess: GuessedStyle = { fontSize: 20, colorHex, bold, serif, monospaced };
  guess.fontSize = guessFontSize(block, guess);
  return guess;
}

/// A operação que torna a linha editável: um Reparo sem máscara por cima do texto original e uma caixa de Texto com
/// as mesmas palavras e o estilo adivinhado, os dois num grupo e num só passo de desfazer.
export function editBlockOp(block: TextBlock, g: GuessedStyle): EditOp {
  const r = block.rect;
  const pad = Math.max(2, r.height * 0.2);
  const patch = { origin: { x: Math.floor(r.x - pad), y: Math.floor(r.y - pad) }, width: Math.ceil(r.width + 2 * pad), height: Math.ceil(r.height + 2 * pad) };
  const fontName = fontNameFor(g);
  const font = cssFont({ fontName, bold: g.bold, italic: false }, g.fontSize);
  const whole = metrics(font, "Hg");
  const ascender = whole.fontBoundingBoxAscent, descender = whole.fontBoundingBoxDescent;
  const top = metrics(font, hasTallLetter(block.text) ? "H" : "x").actualBoundingBoxAscent;
  // a primeira linha da caixa fica com as letras exatamente por cima das originais
  const topGap = ascender - top;
  const lineHeight = ascender + descender;
  const style: Style = { ...defaultStyle(), lineVisible: false };
  style.text = { ...style.text, bold: g.bold, colorHex: g.colorHex };
  if (fontName) style.text.fontName = fontName;
  const box = {
    origin: { x: r.x - PAD_X, y: r.y - topGap - PAD_Y },
    width: r.width + 2 * PAD_X + g.fontSize * 0.75,
    height: Math.max(lineHeight + 2 * PAD_Y, 48),
    string: block.text,
    fontSize: g.fontSize,
  };
  return { op: "addMany", group: true, items: [{ shape: { patch }, style: defaultStyle() }, { shape: { textBox: box }, style }] };
}

/// O texto das linhas escolhidas (todas, se nenhuma estiver marcada ou com `all`), pela ordem de leitura.
export function recognizedText(all: boolean): string {
  const chosen = all || marked.size === 0 ? blocks : blocks.filter((b) => marked.has(b.id));
  return chosen.map((b) => b.text).join("\n");
}

function refreshPanel(): void {
  const status = $("ocr-status");
  status.classList.toggle("warning", problem !== null);
  if (busy) status.textContent = L("A reconhecer o texto…");
  else if (problem) status.textContent = problem;
  else if (blocks.length === 0) status.textContent = L("Não foi encontrado texto na imagem.");
  else status.textContent = marked.size > 0 ? L("%d de %d linhas marcadas", marked.size, blocks.length) : L("%d linhas de texto", blocks.length);
  $<HTMLButtonElement>("ocr-copy-all").disabled = blocks.length === 0;
  $<HTMLButtonElement>("ocr-copy-marked").disabled = marked.size === 0;
  $<HTMLButtonElement>("ocr-edit").disabled = marked.size !== 1;
  $<HTMLButtonElement>("ocr-again").disabled = busy;
}

/// Reconhece o texto do documento como está desenhado (imagem e anotações). Corre no núcleo, em segundo plano.
export async function recognize(): Promise<void> {
  const mine = ++run;
  busy = true;
  problem = null;
  blocks = [];
  marked.clear();
  refreshPanel();
  host.redraw();
  try {
    const shot = await host.rendered();
    if (!shot) return;
    const headers = { w: String(shot.image.width), h: String(shot.image.height) };
    const lines = await invoke<{ text: string; x: number; y: number; width: number; height: number }[]>("recognize_pixels", new Uint8Array(shot.image.data.buffer), { headers });
    if (mine !== run) return;
    blocks = lines.map((l) => ({ id: nextId++, text: l.text, rect: { x: shot.origin.x + l.x, y: shot.origin.y + l.y, width: l.width, height: l.height } }));
  } catch (err) {
    if (mine === run) problem = String(err);
  } finally {
    if (mine === run) {
      busy = false;
      refreshPanel();
      host.redraw();
    }
  }
}

/// Sai da ferramenta: as marcas desaparecem (as linhas voltam a reconhecer-se ao entrar de novo).
export function leaveOcr(): void {
  run++;
  busy = false;
  blocks = [];
  marked.clear();
}

/// A linha debaixo do ponto (a de cima, se houver sobreposição), com `tolerance` de folga.
export function blockAt(p: Point, tolerance: number): TextBlock | null {
  for (let i = blocks.length - 1; i >= 0; i--) {
    const r = blocks[i].rect;
    if (p.x >= r.x - tolerance && p.y >= r.y - tolerance && p.x <= r.x + r.width + tolerance && p.y <= r.y + r.height + tolerance) return blocks[i];
  }
  return null;
}

/// Um clique: marca a linha (com Shift junta ou tira); no vazio, limpa as marcas.
export function clickBlock(block: TextBlock | null, extend: boolean): void {
  if (!block) marked.clear();
  else if (!extend) {
    marked.clear();
    marked.add(block.id);
  } else if (marked.has(block.id)) marked.delete(block.id);
  else marked.add(block.id);
  refreshPanel();
  host.redraw();
}

/// Torna a linha editável (duplo clique, ou o botão com uma linha marcada).
export async function editBlock(block: TextBlock): Promise<void> {
  const shot = await host.rendered();
  if (!shot) return;
  const result = await host.commit(editBlockOp(block, guessStyle(block, shot.image, shot.origin)));
  const textId = result?.createdAll[1];
  if (!textId) return;
  blocks = blocks.filter((b) => b.id !== block.id);
  marked.delete(block.id);
  await host.editText(textId);
}

async function copy(all: boolean): Promise<void> {
  const text = recognizedText(all);
  if (text.length === 0) return;
  try {
    await host.copyText(text);
  } catch (err) {
    host.showError(String(err));
  }
}

/// Ctrl+C com a ferramenta ativa: as linhas marcadas, ou todas se nenhuma estiver marcada.
export function copyRecognized(): Promise<void> {
  return copy(false);
}

export function initOcr(h: OcrHost): void {
  host = h;
  $("ocr-copy-all").addEventListener("click", () => void copy(true));
  $("ocr-copy-marked").addEventListener("click", () => void copy(false));
  $("ocr-again").addEventListener("click", () => void recognize());
  $("ocr-edit").addEventListener("click", () => {
    const block = blocks.find((b) => marked.has(b.id));
    if (block && marked.size === 1) void editBlock(block);
  });
  refreshPanel();
}
