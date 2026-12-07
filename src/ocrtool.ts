// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Ferramenta «Texto da imagem»: reconhece as linhas de texto do documento tal como está desenhado. Clicar numa
// linha marca-a (para copiar); duplo clique torna-a editável: o original é apagado e fica uma caixa de Texto com as
// mesmas palavras, tamanho, cor e peso. Segue `TextRecognition.swift` e `EditorModel.swift`.
//
// Apagar o original: estuda-se a linha ao píxel (`analyzeBlock`) para separar as letras do fundo e das linhas de
// uma tabela; só as letras são apagadas (ficam com a cor do fundo ao lado) e o resultado fica como uma pequena
// imagem por cima do original. O que não é letra fica igual, por isso não se nota onde se mexeu.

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
  /// O tipo de letra (`undefined`: a letra do sistema).
  fontName?: string;
}

export interface OcrHost {
  /// O documento desenhado à escala 1 e o ponto do documento onde fica o seu canto superior esquerdo.
  rendered(): Promise<{ image: ImageData; origin: Point } | null>;
  commit(op: EditOp): Promise<{ createdAll: string[] } | null>;
  /// Guarda uma imagem dentro da captura (para tapar o texto original) e devolve o nome com que ficou.
  addImage(pixels: ImageData): Promise<string>;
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
/// O tipo de letra do documento, visto ao tornar editável a primeira linha (`null`: ainda não se viu).
let usualFont: { name: string | undefined } | null = null;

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
let measurer: CanvasRenderingContext2D | null = null;
function metrics(font: string, text: string): TextMetrics {
  measurer ??= document.createElement("canvas").getContext("2d")!;
  measurer.font = font;
  return measurer.measureText(text);
}

// ---- As letras de uma linha, ao píxel

/// O que se tira dos píxeis de uma linha de texto: onde estão as letras, de que cor são, quanta tinta levam, e a
/// mesma zona da imagem já sem elas.
export interface BlockAnalysis {
  /// A caixa das letras, em coordenadas do documento.
  rect: Rect;
  colorHex: string;
  /// A tinta das letras, píxel a píxel (0 = fundo, 1 = tinta cheia), fila a fila, do tamanho de `rect`.
  ink: Float32Array;
  /// A zona à volta das letras tal como fica sem elas (para pôr por cima do original).
  cover: { rect: Rect; pixels: ImageData };
}

/// Estuda os píxeis de uma linha de texto reconhecida. `rect`: a caixa que o reconhecimento deu (folgada, e que
/// pode apanhar linhas de uma tabela ou cortar uma letra).
///
/// 1. O fundo: a cor mais comum, troço a troço ao longo da linha (assim um degradê não engana).
/// 2. O que se afasta do fundo é tinta, menos as **réguas**: filas ou colunas quase todas de tinta são linhas de
///    uma tabela ou um sublinhado, e ficam como estão.
/// 3. As letras são a faixa de filas com tinta que passa pelo meio da caixa (cresce um pouco para apanhar uma letra
///    cortada, para numa fila em branco ou numa régua) e, de lado, vão até onde as letras deixam de se seguir.
/// 4. Sem as letras: cada píxel de tinta passa a ter a cor do fundo que tem ao lado. O resto fica igual, píxel a
///    píxel, por isso o que se põe por cima do original não se nota.
export function analyzeBlock(image: ImageData, origin: Point, rect: Rect): BlockAnalysis | null {
  const { width: W, height: H, data } = image;
  const bx0 = Math.max(0, Math.floor(rect.x - origin.x)), by0 = Math.max(0, Math.floor(rect.y - origin.y));
  const bx1 = Math.min(W, Math.ceil(rect.x + rect.width - origin.x)), by1 = Math.min(H, Math.ceil(rect.y + rect.height - origin.y));
  const bw = bx1 - bx0, bh = by1 - by0;
  if (bw < 2 || bh < 2) return null;
  // a zona de trabalho: a caixa com alguma folga
  const ev = Math.round(bh * 0.2) + 1, eh = Math.round(bh * 0.3) + 1;
  const sx0 = Math.max(0, bx0 - eh), sx1 = Math.min(W, bx1 + eh), sy0 = Math.max(0, by0 - ev), sy1 = Math.min(H, by1 + ev);
  const sw = sx1 - sx0, sh = sy1 - sy0;
  const at = (x: number, y: number) => ((sy0 + y) * W + sx0 + x) * 4;

  // 1. o fundo, troço a troço
  const parts = Math.max(1, Math.round(sw / Math.max(24, bh * 3)));
  const tones: number[][] = [];
  for (let k = 0; k < parts; k++) {
    const seen = new Map<number, number[]>();
    for (let x = Math.floor((k * sw) / parts); x < Math.floor(((k + 1) * sw) / parts); x++) {
      for (let y = by0 - sy0; y < by1 - sy0; y++) {
        const o = at(x, y);
        const key = ((data[o] >> 3) << 10) | ((data[o + 1] >> 3) << 5) | (data[o + 2] >> 3);
        const e = seen.get(key) ?? [0, 0, 0, 0];
        e[0]++;
        e[1] += data[o];
        e[2] += data[o + 1];
        e[3] += data[o + 2];
        seen.set(key, e);
      }
    }
    let top: number[] | null = null;
    for (const e of seen.values()) if (!top || e[0] > top[0]) top = e;
    tones.push(top ? [top[1] / top[0], top[2] / top[0], top[3] / top[0]] : [255, 255, 255]);
  }
  const bg = new Float32Array(sw * 3);
  for (let x = 0; x < sw; x++) {
    const f = Math.min(parts - 1, Math.max(0, ((x + 0.5) * parts) / sw - 0.5));
    const i = Math.floor(f), j = Math.min(parts - 1, i + 1), t = f - i;
    for (let c = 0; c < 3; c++) bg[x * 3 + c] = tones[i][c] * (1 - t) + tones[j][c] * t;
  }
  const away = new Float32Array(sw * sh);
  let farthest = 0;
  for (let y = 0; y < sh; y++) {
    for (let x = 0; x < sw; x++) {
      const o = at(x, y);
      const d = Math.max(Math.abs(data[o] - bg[x * 3]), Math.abs(data[o + 1] - bg[x * 3 + 1]), Math.abs(data[o + 2] - bg[x * 3 + 2]));
      away[y * sw + x] = d;
      if (y >= by0 - sy0 && y < by1 - sy0 && x >= bx0 - sx0 && x < bx1 - sx0) farthest = Math.max(farthest, d);
    }
  }
  if (farthest < 24) return null;
  const threshold = Math.max(30, farthest * 0.4);
  const far = (x: number, y: number) => away[y * sw + x] >= threshold;

  // 2. as réguas
  const ruleRow = new Uint8Array(sh), ruleCol = new Uint8Array(sw);
  let ruleRows = 0;
  for (let y = 0; y < sh; y++) {
    let n = 0;
    for (let x = 0; x < sw; x++) if (far(x, y)) n++;
    if (n >= sw * 0.8) {
      ruleRow[y] = 1;
      ruleRows++;
    }
  }
  for (let x = 0; x < sw; x++) {
    let n = 0;
    for (let y = 0; y < sh; y++) if (!ruleRow[y] && far(x, y)) n++;
    if (sh - ruleRows >= 4 && n >= (sh - ruleRows) * 0.92) ruleCol[x] = 1;
  }
  const ink = (x: number, y: number) => x >= 0 && y >= 0 && x < sw && y < sh && !ruleRow[y] && !ruleCol[x] && far(x, y);

  // 3. a faixa das letras: de cima a baixo…
  const [cx0, cx1] = [bx0 - sx0, bx1 - sx0];
  const rowHas = (y: number) => {
    if (y < 0 || y >= sh || ruleRow[y]) return false;
    for (let x = cx0; x < cx1; x++) if (ink(x, y)) return true;
    return false;
  };
  const middle = Math.floor((by0 + by1) / 2) - sy0;
  let seed = -1;
  for (let d = 0; d <= bh && seed < 0; d++) for (const y of [middle - d, middle + d]) if (seed < 0 && rowHas(y)) seed = y;
  if (seed < 0) return null;
  const gapY = Math.max(1, Math.round(bh * 0.12));
  let top = seed, bottom = seed;
  for (let y = seed - 1, gap = 0; y >= 0 && !ruleRow[y] && gap <= gapY; y--) {
    if (rowHas(y)) {
      top = y;
      gap = 0;
    } else gap++;
  }
  for (let y = seed + 1, gap = 0; y < sh && !ruleRow[y] && gap <= gapY; y++) {
    if (rowHas(y)) {
      bottom = y;
      gap = 0;
    } else gap++;
  }
  // … e de lado a lado
  const colHas = (x: number) => {
    if (x < 0 || x >= sw || ruleCol[x]) return false;
    for (let y = top; y <= bottom; y++) if (ink(x, y)) return true;
    return false;
  };
  let left = -1, right = -1;
  for (let x = cx0; x < cx1; x++) {
    if (colHas(x)) {
      if (left < 0) left = x;
      right = x;
    }
  }
  if (left < 0) return null;
  const gapX = Math.max(2, Math.round((bottom - top + 1) * 0.3));
  for (let x = left - 1, gap = 0; x >= 0 && gap <= gapX; x--) {
    if (colHas(x)) {
      left = x;
      gap = 0;
    } else gap++;
  }
  for (let x = right + 1, gap = 0; x < sw && gap <= gapX; x++) {
    if (colHas(x)) {
      right = x;
      gap = 0;
    } else gap++;
  }

  // a cor e a quantidade de tinta
  let strongest = 0;
  for (let y = top; y <= bottom; y++) for (let x = left; x <= right; x++) if (ink(x, y)) strongest = Math.max(strongest, away[y * sw + x]);
  let n = 0;
  const sum = [0, 0, 0];
  const inkMap = new Float32Array((right - left + 1) * (bottom - top + 1));
  for (let y = top; y <= bottom; y++) {
    for (let x = left; x <= right; x++) {
      if (ruleRow[y] || ruleCol[x]) continue;
      const d = away[y * sw + x];
      if (d >= threshold * 0.4) inkMap[(y - top) * (right - left + 1) + (x - left)] = Math.min(1, d / strongest);
      if (d >= strongest * 0.8) {
        const o = at(x, y);
        sum[0] += data[o];
        sum[1] += data[o + 1];
        sum[2] += data[o + 2];
        n++;
      }
    }
  }
  const hex = (v: number) => Math.round(v).toString(16).padStart(2, "0").toUpperCase();
  const colorHex = n > 0 ? `#${hex(sum[0] / n)}${hex(sum[1] / n)}${hex(sum[2] / n)}` : "#000000";

  // 4. a zona sem as letras: a tinta (e um píxel à volta, pelas bordas suavizadas) fica com a cor do fundo ao lado
  const [zx0, zy0, zx1, zy1] = [Math.max(0, left - 2), Math.max(0, top - 2), Math.min(sw, right + 3), Math.min(sh, bottom + 3)];
  const zw = zx1 - zx0, zh = zy1 - zy0;
  const soft = threshold * 0.35;
  const erase = new Uint8Array(zw * zh);
  for (let y = zy0; y < zy1; y++) {
    for (let x = zx0; x < zx1; x++) {
      if (ruleRow[y] || ruleCol[x]) continue;
      let hit = false;
      for (let dy = -1; dy <= 1 && !hit; dy++) for (let dx = -1; dx <= 1 && !hit; dx++) hit = x + dx >= left && x + dx <= right && y + dy >= top && y + dy <= bottom && ink(x + dx, y + dy);
      // (junto às letras, também o que só se afasta um pouco do fundo: o resto da borda suavizada)
      if (hit && away[y * sw + x] >= soft) erase[(y - zy0) * zw + (x - zx0)] = 1;
      else if (ink(x, y) && x >= left && x <= right && y >= top && y <= bottom) erase[(y - zy0) * zw + (x - zx0)] = 1;
    }
  }
  const pixels = new ImageData(zw, zh);
  for (let y = zy0; y < zy1; y++) {
    for (let x = zx0; x < zx1; x++) {
      const o = at(x, y), t = ((y - zy0) * zw + (x - zx0)) * 4;
      if (!erase[(y - zy0) * zw + (x - zx0)]) {
        pixels.data.set(data.subarray(o, o + 4), t);
        continue;
      }
      // o fundo ao lado: a média dos píxeis de fundo mais próximos (alarga a procura até haver bastantes)
      const mean = [0, 0, 0];
      let found = 0;
      for (let r = 2; r <= 8 && found < 6; r += 2) {
        mean.fill(0);
        found = 0;
        for (let yy = Math.max(0, y - r); yy <= Math.min(sh - 1, y + r); yy++) {
          for (let xx = Math.max(0, x - r); xx <= Math.min(sw - 1, x + r); xx++) {
            if (away[yy * sw + xx] >= soft) continue;
            const q = at(xx, yy);
            mean[0] += data[q];
            mean[1] += data[q + 1];
            mean[2] += data[q + 2];
            found++;
          }
        }
      }
      for (let c = 0; c < 3; c++) pixels.data[t + c] = found > 0 ? Math.round(mean[c] / found) : Math.round(bg[x * 3 + c]);
      pixels.data[t + 3] = 255;
    }
  }
  return {
    rect: { x: origin.x + sx0 + left, y: origin.y + sy0 + top, width: right - left + 1, height: bottom - top + 1 },
    colorHex,
    ink: inkMap,
    cover: { rect: { x: origin.x + sx0 + zx0, y: origin.y + sy0 + zy0, width: zw, height: zh }, pixels },
  };
}

// ---- O tipo de letra

type Face = { fontName?: string; bold: boolean };

/// Os tipos de letra que se experimentam: a letra do sistema primeiro (é a mais comum num ecrã) e depois as mais
/// usadas em documentos, páginas e código.
const FACES: (string | undefined)[] = [undefined, "Arial", "Helvetica Neue", "Verdana", "Segoe UI", "Trebuchet MS", "Times New Roman", "Georgia", "Menlo", "Courier New", "Consolas"];

/// A tinta de um texto desenhado nesse tipo de letra e tamanho: a largura, e quanto sobe e desce da linha de base.
function inkOf(face: Face, size: number, text: string): { width: number; tall: number } {
  const m = metrics(cssFont({ fontName: face.fontName, bold: face.bold, italic: false }, size), text);
  return { width: m.actualBoundingBoxLeft + m.actualBoundingBoxRight, tall: m.actualBoundingBoxAscent + m.actualBoundingBoxDescent };
}

/// Os tamanhos com que o texto, nesse tipo de letra, fica com a largura e com a altura do bloco (cuja caixa é a da
/// tinta das letras, ao píxel). Mede-se no próprio tamanho, e não num tamanho de referência: há letras (as do
/// sistema, no Mac) que apertam ou alargam conforme o tamanho.
function fittingSizes(block: TextBlock, face: Face): { byWidth: number; byHeight: number } {
  const reference = inkOf(face, 100, block.text);
  if (reference.tall <= 0 || reference.width <= 0) return { byWidth: 20, byHeight: 20 };
  let byHeight = (block.rect.height / reference.tall) * 100;
  const atHeight = inkOf(face, byHeight, block.text);
  if (atHeight.tall > 0) byHeight *= block.rect.height / atHeight.tall;
  let byWidth = (block.rect.width / reference.width) * 100;
  for (let i = 0; i < 2; i++) {
    const again = inkOf(face, byWidth, block.text).width;
    if (again > 0) byWidth *= block.rect.width / again;
  }
  return { byWidth, byHeight };
}

let painter: CanvasRenderingContext2D | null = null;

/// Quão diferente fica o texto desenhado nesse tipo de letra e tamanho das letras originais (`ink`, com `w` × `h`
/// píxeis): 0 = iguais, 1 = nada a ver. Desenha-se o texto com a tinta a começar no canto da caixa e compara-se
/// píxel a píxel; experimenta-se um píxel para cada lado, porque a caixa pode estar desviada por um.
function shapeError(face: Face, size: number, text: string, ink: Float32Array, w: number, h: number): number {
  const font = cssFont({ fontName: face.fontName, bold: face.bold, italic: false }, size);
  const m = metrics(font, text);
  painter ??= document.createElement("canvas").getContext("2d", { willReadFrequently: true })!;
  const [cw, ch] = [w + 2, h + 2];
  let best = 1;
  for (const dy of [-0.5, 0, 0.5]) {
    painter.canvas.width = cw;
    painter.canvas.height = ch;
    painter.clearRect(0, 0, cw, ch);
    painter.font = font;
    painter.fillStyle = "#000";
    painter.fillText(text, 1 + m.actualBoundingBoxLeft, 1 + m.actualBoundingBoxAscent + dy);
    const drawn = painter.getImageData(0, 0, cw, ch).data;
    for (const ox of [-1, 0, 1]) {
      for (const oy of [-1, 0, 1]) {
        let difference = 0, total = 0;
        for (let y = 0; y < h; y++) {
          for (let x = 0; x < w; x++) {
            const a = ink[y * w + x];
            const sx = x + 1 + ox, sy = y + 1 + oy;
            const b = sx >= 0 && sy >= 0 && sx < cw && sy < ch ? drawn[(sy * cw + sx) * 4 + 3] / 255 : 0;
            difference += Math.abs(a - b);
            total += a + b;
          }
        }
        if (total > 0) best = Math.min(best, difference / total);
      }
    }
  }
  return best;
}

/// Um tipo de letra só ganha ao preferido se ficar claramente mais parecido.
const CLEARLY_BETTER = 0.03;

/// Quão parecido fica cada tipo de letra (normal e em negrito) com as letras do bloco, desenhado com a mesma largura.
function tryFaces(block: TextBlock, ink: Float32Array): { face: Face; size: number; error: number }[] {
  const [w, h] = [Math.round(block.rect.width), Math.round(block.rect.height)];
  if (ink.length !== w * h || w < 2 || h < 2) return [];
  return FACES.flatMap((fontName) =>
    [false, true].map((bold) => {
      const face = { fontName, bold };
      const size = fittingSizes(block, face).byWidth;
      return { face, size, error: shapeError(face, size, block.text, ink, w, h) };
    }),
  );
}

/// Adivinha o tipo de letra, o peso e o tamanho do bloco pela forma das letras: cada tipo de letra (normal e em
/// negrito) é desenhado com a largura do original e comparado com ele píxel a píxel. `preferred`: o tipo de letra
/// do resto do documento; outro só ganha se ficar claramente mais parecido (numa linha curta há pouco por onde
/// comparar, e uma captura costuma ter toda a mesma letra).
export function matchFont(block: TextBlock, ink: Float32Array, preferred: string | undefined): Face & { fontSize: number } {
  const tries = tryFaces(block, ink);
  if (tries.length === 0) return { fontName: preferred, bold: false, fontSize: fittingSizes(block, { fontName: preferred, bold: false }).byHeight };
  const lower = (a: (typeof tries)[number], b: (typeof tries)[number]) => (b.error < a.error ? b : a);
  const usual = tries.filter((t) => t.face.fontName === preferred).reduce(lower);
  const best = tries.reduce(lower);
  const enough = [...block.text].length >= 8;
  const chosen = enough && best.error < usual.error - CLEARLY_BETTER ? best : usual;
  // (uma ou duas letras: a largura depende de mais da letra que calhou; aí vale o tamanho que dá a altura)
  const short = [...block.text].length < 4;
  return { ...chosen.face, fontSize: short ? fittingSizes(block, chosen.face).byHeight : chosen.size };
}

/// O tipo de letra do documento: o que fica mais parecido no conjunto das linhas mais compridas.
export function documentFont(image: ImageData, origin: Point, all: TextBlock[]): string | undefined {
  const longest = [...all].filter((b) => [...b.text].length >= 10).sort((a, b) => b.text.length - a.text.length).slice(0, 8);
  const score = new Map<string | undefined, number>();
  for (const block of longest) {
    const analysis = analyzeBlock(image, origin, block.rect);
    if (!analysis) continue;
    for (const t of tryFaces({ ...block, rect: analysis.rect }, analysis.ink)) {
      const key = `${t.face.fontName ?? ""}`;
      // (de cada tipo de letra conta o peso que ficou mais parecido)
      const other = score.get(key + (t.face.bold ? "|r" : "|B"));
      if (other === undefined) score.set(key + (t.face.bold ? "|B" : "|r"), t.error);
      else {
        score.delete(key + (t.face.bold ? "|r" : "|B"));
        score.set(key, (score.get(key) ?? 0) + Math.min(other, t.error));
      }
    }
  }
  let best: string | undefined = undefined;
  let lowest = Infinity;
  for (const fontName of FACES) {
    const total = score.get(fontName ?? "");
    // (a letra do sistema ganha os empates)
    if (total !== undefined && total < lowest - 1e-6) {
      lowest = total;
      best = fontName;
    }
  }
  return best;
}

function roundSize(size: number): number {
  return Math.max(6, Math.min(400, Math.round(size * 2) / 2));
}

/// O estilo do texto de um bloco já estudado (`block.rect` é a caixa das letras).
export function guessStyle(block: TextBlock, analysis: Pick<BlockAnalysis, "colorHex" | "ink">, preferred: string | undefined): GuessedStyle {
  const match = matchFont(block, analysis.ink, preferred);
  return { fontSize: roundSize(match.fontSize), colorHex: analysis.colorHex, bold: match.bold, fontName: match.fontName };
}

/// A operação que torna a linha editável: o texto original é tapado e fica por cima uma caixa de Texto com as
/// mesmas palavras e o estilo adivinhado, os dois num grupo e num só passo de desfazer. `cover`: a imagem da zona
/// sem as letras (`null`: não se conseguiu fazer; fica um Reparo no seu lugar).
export function editBlockOp(block: TextBlock, g: GuessedStyle, cover: { asset: string; rect: Rect } | null): EditOp {
  const r = block.rect;
  const plain: Style = { ...defaultStyle(), lineVisible: false };
  const under = cover
    ? { shape: { image: { origin: { x: cover.rect.x, y: cover.rect.y }, width: cover.rect.width, height: cover.rect.height, asset: cover.asset } }, style: plain }
    : { shape: { patch: { origin: { x: Math.floor(r.x) - 2, y: Math.floor(r.y) - 2 }, width: Math.ceil(r.width) + 4, height: Math.ceil(r.height) + 4 } }, style: defaultStyle() };
  const font = cssFont({ fontName: g.fontName, bold: g.bold, italic: false }, g.fontSize);
  const whole = metrics(font, "Hg");
  const ascender = whole.fontBoundingBoxAscent, descender = whole.fontBoundingBoxDescent;
  // a primeira linha da caixa fica com as letras exatamente por cima das originais: a tinta deste texto começa
  // onde começava a do original, em cima e à esquerda
  const ink = metrics(font, block.text);
  const topGap = ascender - ink.actualBoundingBoxAscent;
  const lineHeight = ascender + descender;
  const style: Style = { ...defaultStyle(), lineVisible: false };
  style.text = { ...style.text, bold: g.bold, colorHex: g.colorHex };
  if (g.fontName) style.text.fontName = g.fontName;
  const box = {
    origin: { x: r.x + ink.actualBoundingBoxLeft - PAD_X, y: r.y - topGap - PAD_Y },
    // (com folga: uma caixa à justa partia a linha em duas por um píxel)
    width: Math.max(r.width, ink.width) + 2 * PAD_X + g.fontSize,
    height: Math.max(lineHeight + 2 * PAD_Y, 48),
    string: block.text,
    fontSize: g.fontSize,
  };
  return { op: "addMany", group: true, items: [under, { shape: { textBox: box }, style }] };
}

/// Tapa o texto do bloco e põe a caixa de Texto por cima. Devolve o que foi criado.
async function replaceBlock(block: TextBlock): Promise<{ createdAll: string[] } | null> {
  const shot = await host.rendered();
  if (!shot) return null;
  // (o tipo de letra do documento vê-se uma vez por reconhecimento, com as linhas todas ainda por mexer)
  if (usualFont === null) usualFont = { name: documentFont(shot.image, shot.origin, blocks) };
  const analysis = analyzeBlock(shot.image, shot.origin, block.rect);
  if (!analysis) return host.commit(editBlockOp(block, guessStyle(block, { colorHex: "#000000", ink: new Float32Array(0) }, usualFont.name), null));
  const tight = { ...block, rect: analysis.rect };
  let cover: { asset: string; rect: Rect } | null = null;
  try {
    cover = { asset: await host.addImage(analysis.cover.pixels), rect: analysis.cover.rect };
  } catch {
    cover = null;
  }
  return host.commit(editBlockOp(tight, guessStyle(tight, analysis, usualFont.name), cover));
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
  usualFont = null;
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
    // (cada caixa é ajustada às letras: é a que se vê marcada e a que serve para tornar a linha editável)
    blocks = lines.map((l) => {
      const rect = { x: shot.origin.x + l.x, y: shot.origin.y + l.y, width: l.width, height: l.height };
      return { id: nextId++, text: l.text, rect: analyzeBlock(shot.image, shot.origin, rect)?.rect ?? rect };
    });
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
  const result = await replaceBlock(block);
  const textId = result?.createdAll[1];
  if (!textId) return;
  blocks = blocks.filter((b) => b.id !== block.id);
  marked.delete(block.id);
  await host.editText(textId);
}

/// Para o autoteste: torna editáveis todas as linhas reconhecidas, sem abrir a edição de nenhuma.
export async function editAllBlocks(): Promise<number> {
  let done = 0;
  for (const block of [...blocks]) {
    if (await replaceBlock(block)) done++;
  }
  blocks = [];
  marked.clear();
  return done;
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
