// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// As ferramentas do editor e a memória do último estilo de cada uma.

import type { Point, Shape, ShapeKind, Style } from "./types";
import { defaultStyle } from "./types";

export type Tool = "select" | "arrow" | "line" | "text" | "callout" | "rect" | "ellipse" | "step" | "highlight" | "blur" | "gaussian" | "stamp" | "repair" | "ocr" | "area" | "fill" | "cutout" | "canvas";

export interface ToolInfo {
  id: Tool;
  title: string;
  /// Tecla (sem modificadores) que escolhe a ferramenta: as mesmas do Mac.
  key: string;
}

export const TOOLS: ToolInfo[] = [
  { id: "select", title: "Mover", key: "v" },
  { id: "arrow", title: "Seta", key: "a" },
  { id: "line", title: "Linha", key: "l" },
  { id: "text", title: "Texto", key: "t" },
  { id: "callout", title: "Balão", key: "b" },
  { id: "rect", title: "Retângulo", key: "r" },
  { id: "ellipse", title: "Elipse", key: "e" },
  { id: "step", title: "Etapa", key: "n" },
  { id: "highlight", title: "Marcador", key: "h" },
  { id: "blur", title: "Pixelização", key: "p" },
  { id: "gaussian", title: "Blur", key: "g" },
  { id: "stamp", title: "Carimbo", key: "s" },
  { id: "repair", title: "Reparo", key: "j" },
  { id: "ocr", title: "Texto da imagem", key: "o" },
  { id: "area", title: "Selecionar", key: "m" },
  { id: "fill", title: "Pintar", key: "k" },
  { id: "cutout", title: "Cortar faixa", key: "x" },
  { id: "canvas", title: "Tela", key: "c" },
];

/// A ferramenta que cria este tipo de elemento (editar um elemento atualiza o padrão dessa ferramenta).
export function toolForShape(kind: ShapeKind): Tool | null {
  switch (kind) {
    case "arrow":
    case "curvedArrow":
      return "arrow";
    case "line":
    case "curve":
      return "line";
    case "text":
    case "textBox":
      return "text";
    case "callout":
      return "callout";
    case "rect":
      return "rect";
    case "ellipse":
      return "ellipse";
    case "step":
      return "step";
    case "highlight":
      return "highlight";
    case "blur":
      return "blur";
    case "gaussian":
      return "gaussian";
    case "stamp":
      return "stamp";
    case "fill":
      return "fill";
    case "patch":
    case "clone":
      return "repair";
    default:
      return null;
  }
}

const STORAGE_KEY = "toolDefaults.v1";

/// Estilo inicial de cada ferramenta (cada uma lembra o seu último estilo).
function initialStyle(tool: Tool): Style {
  const style = defaultStyle();
  if (tool === "highlight") {
    style.colorHex = "#FFD60A";
    style.opacity = 0.4;
  }
  if (tool === "text") style.lineVisible = false; // caixa de texto: sem contorno nem fundo
  if (tool === "callout") style.fillHex = "#FFFFFF"; // balão: fundo branco
  return style;
}

function loadStored(): Partial<Record<Tool, Style>> {
  try {
    return JSON.parse(localStorage.getItem(STORAGE_KEY) ?? "{}") as Partial<Record<Tool, Style>>;
  } catch {
    return {};
  }
}

const stored = loadStored();

/// Estilo da ferramenta: o último usado, ou o inicial se nunca foi alterado.
export function toolStyle(tool: Tool): Style {
  return structuredClone(stored[tool] ?? initialStyle(tool));
}

export function setToolStyle(tool: Tool, style: Style): void {
  stored[tool] = structuredClone(style);
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(stored));
  } catch {
    // sem armazenamento: o estilo vale só nesta sessão
  }
}

const FONT_SIZE_KEY = "toolFontSizes.v1";
const fontSizes: Partial<Record<Tool, number>> = (() => {
  try {
    return JSON.parse(localStorage.getItem(FONT_SIZE_KEY) ?? "{}") as Partial<Record<Tool, number>>;
  } catch {
    return {};
  }
})();

/// Tamanho da letra com que a ferramenta escreve: o último usado, ou 24.
export function toolFontSize(tool: Tool): number {
  return fontSizes[tool] ?? 24;
}

export function setToolFontSize(tool: Tool, size: number): void {
  fontSizes[tool] = size;
  try {
    localStorage.setItem(FONT_SIZE_KEY, JSON.stringify(fontSizes));
  } catch {
    // sem armazenamento: vale só nesta sessão
  }
}

/// Altura com que nasce uma caixa de texto ou um balão.
function defaultTextHeight(tool: Tool): number {
  return Math.max(48, toolFontSize(tool) * 2.2);
}

/// Clique sem arrastar com a ferramenta Texto: uma caixa de tamanho padrão.
export function defaultTextBox(at: Point): Shape {
  return { textBox: { origin: at, width: 240, height: defaultTextHeight("text"), string: "", fontSize: toolFontSize("text") } };
}

/// Balão: o ponto do clique é a ponta; o balão (tamanho padrão) acompanha o rato durante o arrasto (`near`) e,
/// num simples clique, fica por cima da ponta (ou por baixo, se não couber).
export function calloutPlaced(tail: Point, near: Point | null): Shape {
  const width = 220;
  const height = defaultTextHeight("callout");
  let origin: Point;
  if (near) {
    origin = { x: near.x - width / 2, y: near.y - height / 2 };
  } else {
    const above = tail.y - 44 - height;
    origin = { x: tail.x - width * 0.25, y: above >= 0 ? above : tail.y + 44 };
  }
  return { callout: { origin, width, height, tail, string: "", fontSize: toolFontSize("callout") } };
}

/// A forma que a ferramenta desenha ao arrastar de `from` até `to` (`null` nas que não se arrastam).
export function shapeFromDrag(tool: Tool, from: Point, to: Point): Shape | null {
  const box = {
    origin: { x: Math.min(from.x, to.x), y: Math.min(from.y, to.y) },
    width: Math.abs(to.x - from.x),
    height: Math.abs(to.y - from.y),
  };
  switch (tool) {
    case "arrow":
      return curvedDefault("arrow") ? { curvedArrow: { from, to, control: defaultControl(from, to) } } : { arrow: { from, to } };
    case "line":
      return curvedDefault("line") ? { curve: { from, to, control: defaultControl(from, to) } } : { line: { from, to } };
    case "rect":
      return { rect: box };
    case "ellipse":
      return { ellipse: box };
    case "highlight":
      return { highlight: box };
    case "blur":
      return { blur: { ...box, radius: 12 } };
    case "gaussian":
      return { gaussian: { ...box, intensity: 8 } };
    case "text":
      return { textBox: { ...box, string: "", fontSize: toolFontSize("text") } };
    case "callout":
      return calloutPlaced(from, to);
    case "stamp": {
      // um quadrado preso ao ponto de partida, a crescer para o lado do arrasto
      const side = Math.max(Math.abs(to.x - from.x), Math.abs(to.y - from.y));
      const origin = { x: to.x >= from.x ? from.x : from.x - side, y: to.y >= from.y ? from.y : from.y - side };
      return { stamp: { origin, width: side, height: side, symbol: currentStamp() } };
    }
    case "repair":
      // clonar: a origem começa ao lado, à esquerda da região
      return repairClones() ? { clone: { ...box, source: { x: box.origin.x - box.width - 12, y: box.origin.y } } } : { patch: box };
    default:
      return null;
  }
}

// ---- Linhas curvas e etapas: o que fica lembrado entre utilizações

/// O controlo com que uma curva nasce: o meio, afastado para o lado um quarto do comprimento, para já se ver curva.
export function defaultControl(a: Point, b: Point): Point {
  const dx = b.x - a.x, dy = b.y - a.y;
  if (dx === 0 && dy === 0) return { x: a.x, y: a.y - 20 };
  return { x: (a.x + b.x) / 2 - dy * 0.25, y: (a.y + b.y) / 2 + dx * 0.25 };
}

/// As linhas (ou setas) novas nascem curvas?
export function curvedDefault(tool: "line" | "arrow"): boolean {
  return localStorage.getItem(`curved.${tool}`) === "1";
}

export function setCurvedDefault(tool: "line" | "arrow", on: boolean): void {
  localStorage.setItem(`curved.${tool}`, on ? "1" : "0");
}

/// O raio das etapas novas (8…400; 16 por omissão).
export function defaultStepRadius(): number {
  const v = Number(localStorage.getItem("stepRadius.step"));
  return Number.isFinite(v) && v >= 8 ? Math.min(400, v) : 16;
}

export function setDefaultStepRadius(radius: number): void {
  localStorage.setItem("stepRadius.step", String(Math.min(400, Math.max(8, radius))));
}

/// O texto de uma etapa no formato dado: 1, I, i, A, a (fora do que o formato alcança, fica o número).
export function stepLabel(format: string, n: number): string {
  const roman = () => {
    if (n < 1 || n > 3999) return String(n);
    let rest = n, out = "";
    for (const [v, s] of [[1000, "M"], [900, "CM"], [500, "D"], [400, "CD"], [100, "C"], [90, "XC"], [50, "L"], [40, "XL"], [10, "X"], [9, "IX"], [5, "V"], [4, "IV"], [1, "I"]] as [number, string][]) {
      while (rest >= v) {
        out += s;
        rest -= v;
      }
    }
    return out;
  };
  const alpha = () => {
    if (n <= 0) return String(n);
    let rest = n, out = "";
    while (rest > 0) {
      rest -= 1;
      out = String.fromCharCode(65 + (rest % 26)) + out;
      rest = Math.floor(rest / 26);
    }
    return out;
  };
  switch (format) {
    case "romanUpper":
      return roman();
    case "romanLower":
      return roman().toLowerCase();
    case "alphaUpper":
      return alpha();
    case "alphaLower":
      return alpha().toLowerCase();
    default:
      return String(n);
  }
}

// ---- Carimbo e Reparo: o que fica lembrado entre utilizações

const STAMP_KEY = "stampSymbol";
const STAMP_SIZE_KEY = "stampSize";
const REPAIR_KEY = "repairClones";

/// O carimbo que a ferramenta põe (`sf:nome`, um emoji ou texto curto).
export function currentStamp(): string {
  return localStorage.getItem(STAMP_KEY) || "sf:checkmark.circle.fill";
}

export function setCurrentStamp(symbol: string): void {
  localStorage.setItem(STAMP_KEY, symbol);
}

/// O lado maior de um carimbo posto com um clique, em píxeis do documento.
export function defaultStampSize(): number {
  const v = Number(localStorage.getItem(STAMP_SIZE_KEY));
  return Number.isFinite(v) && v >= 8 ? v : 64;
}

export function setDefaultStampSize(size: number): void {
  localStorage.setItem(STAMP_SIZE_KEY, String(Math.max(8, Math.round(size))));
}

/// O Reparo novo clona de outro sítio (em vez de preencher a partir do que rodeia a região).
export function repairClones(): boolean {
  return localStorage.getItem(REPAIR_KEY) === "1";
}

export function setRepairClones(on: boolean): void {
  localStorage.setItem(REPAIR_KEY, on ? "1" : "0");
}
