// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Carimbos: símbolos, emoji ou texto curto. No documento um símbolo guarda-se como `sf:<nome>` (os nomes do Mac,
// para as capturas serem as mesmas nos dois sistemas); aqui cada um tem um desenho próprio em vetor, numa grelha
// de 24×24, porque os símbolos do macOS não existem (nem se podem usar) fora dele.

import { cssFont } from "./text";
import type { Rect } from "./types";

type Ctx = CanvasRenderingContext2D;

/// Os símbolos que vêm com a app, pela ordem do seletor (sem o prefixo `sf:`).
export const STAMP_SYMBOLS = [
  "checkmark.circle.fill", "xmark.circle.fill", "exclamationmark.triangle.fill", "questionmark.circle.fill", "info.circle.fill",
  "star.fill", "heart.fill", "hand.thumbsup.fill", "hand.thumbsdown.fill", "flag.fill", "bolt.fill", "lightbulb.fill", "lock.fill",
  "eye.fill", "bell.fill", "pin.fill", "hand.point.up.left.fill", "cursorarrow.click.2", "checkmark", "xmark", "plus.circle.fill",
  "minus.circle.fill", "arrow.right.circle.fill", "clock.fill", "trash.fill", "gearshape.fill",
] as const;

export const STAMP_EMOJI = ["✅", "❌", "⚠️", "❓", "💡", "⭐️", "❤️", "👍", "👎", "🔥", "🎯", "📌", "🚀", "👀", "🙂", "😮", "🤔", "🎉", "1️⃣", "2️⃣", "3️⃣", "➡️", "⬅️", "🔒"] as const;

export const DEFAULT_STAMP = "sf:checkmark.circle.fill";

interface Glyph {
  /// Formas cheias com a cor do carimbo (regra par-ímpar: um contorno dentro de outro faz um buraco).
  fill?: string;
  /// Traços com a cor do carimbo.
  stroke?: string;
  /// Traços a branco por cima (o desenho de dentro de um distintivo).
  inner?: string;
  /// Largura dos traços, na grelha de 24.
  width?: number;
  flipY?: boolean;
}

const CIRCLE = "M12 1.5a10.5 10.5 0 1 0 0 21 10.5 10.5 0 0 0 0-21z";
const TRIANGLE = "M12 2.6 22.6 21H1.4z";
const THUMB = "M2 10.5h4V21H2zM8 21V10.5L12.2 2c1.7 0 3 1.3 3 3l-1 4.5h5.6a2.2 2.2 0 0 1 2.200 2.600l-1.500 7.200A2.200 2.200 0 0 1 18.300 21z";

/// Uma roda dentada de 8 dentes com o furo ao centro.
function gear(): string {
  const parts: string[] = [];
  for (let i = 0; i < 16; i++) {
    const tooth = i % 2 === 0;
    for (const offset of tooth ? [-0.11, 0.11] : [-0.085, 0.085]) {
      const a = (i / 16) * Math.PI * 2 + offset;
      const r = tooth ? 10.5 : 7.8;
      parts.push(`${parts.length === 0 ? "M" : "L"}${(12 + Math.cos(a) * r).toFixed(2)} ${(12 + Math.sin(a) * r).toFixed(2)}`);
    }
  }
  return `${parts.join("")}zM12 8.4a3.6 3.6 0 1 0 0 7.2 3.6 3.6 0 0 0 0-7.2z`;
}

const GLYPHS: Record<string, Glyph> = {
  "checkmark.circle.fill": { fill: CIRCLE, inner: "m7 12.5 3.5 3.5L17 8.5", width: 2.4 },
  "xmark.circle.fill": { fill: CIRCLE, inner: "m8 8 8 8M16 8l-8 8", width: 2.4 },
  "exclamationmark.triangle.fill": { fill: TRIANGLE, inner: "M12 9v5.500M12 17.600v.1", width: 2.4 },
  "questionmark.circle.fill": { fill: CIRCLE, inner: "M9 9.200a3 3 0 1 1 4.600 2.500c-.900.600-1.600 1.200-1.600 2.300M12 17.300v.1", width: 2.2 },
  "info.circle.fill": { fill: CIRCLE, inner: "M12 7v.1M12 11v6", width: 2.4 },
  "plus.circle.fill": { fill: CIRCLE, inner: "M12 7v10M7 12h10", width: 2.4 },
  "minus.circle.fill": { fill: CIRCLE, inner: "M7 12h10", width: 2.4 },
  "arrow.right.circle.fill": { fill: CIRCLE, inner: "M7 12h10M13 8l4 4-4 4", width: 2.4 },
  "clock.fill": { fill: CIRCLE, inner: "M12 6.500V12l3.800 2.300", width: 2.2 },
  "star.fill": { fill: "m12 2 3.100 6.300 6.900 1-5 4.900 1.200 6.900L12 17.800 5.800 21.100 7 14.200 2 9.300l6.900-1z" },
  "heart.fill": { fill: "M12 21S3.500 15.600 3.500 9.600A4.700 4.700 0 0 1 12 6.800a4.700 4.700 0 0 1 8.500 2.800C20.500 15.600 12 21 12 21z" },
  "hand.thumbsup.fill": { fill: THUMB },
  "hand.thumbsdown.fill": { fill: THUMB, flipY: true },
  "flag.fill": { fill: "M5 2.500h2.200v19H5zM7.200 3.500H20l-3.200 4.700L20 13H7.200z" },
  "bolt.fill": { fill: "M13.500 2 4.500 13.800h5.700L9 22l10-12.300h-6z" },
  "lightbulb.fill": { fill: "M12 2a7 7 0 0 0-4 12.700V17h8v-2.300A7 7 0 0 0 12 2zM9 18.500h6V20a2 2 0 0 1-2 2h-2a2 2 0 0 1-2-2z" },
  "lock.fill": { fill: "M6.500 10V8a5.500 5.500 0 0 1 11 0v2h1a1.500 1.500 0 0 1 1.500 1.500v9A1.500 1.500 0 0 1 18.500 22h-13A1.500 1.500 0 0 1 4 20.500v-9A1.500 1.500 0 0 1 5.500 10zM9 10h6V8a3 3 0 0 0-6 0z" },
  "eye.fill": { fill: "M12 5C5.500 5 1.500 12 1.500 12s4 7 10.500 7 10.500-7 10.500-7-4-7-10.500-7zM12 8.300a3.700 3.700 0 1 0 0 7.400 3.700 3.700 0 0 0 0-7.400z" },
  "bell.fill": { fill: "M12 2a6.500 6.500 0 0 0-6.500 6.500v4L3.500 16v1.800h17V16l-2-3.500v-4A6.500 6.500 0 0 0 12 2zM9.300 19.300a2.700 2.700 0 0 0 5.400 0z" },
  "pin.fill": { fill: "M8 2h8l-1.200 2.200v4.600l3.200 4V15h-5v5.800L12 22l-1-1.200V15H6v-2.200l3.200-4V4.200z" },
  "hand.point.up.left.fill": { fill: "M4 3l14 8.200-5.800 1.300 3.400 6.900-2.900 1.400-3.400-6.900L5 18z" },
  "cursorarrow.click.2": { fill: "M9.500 9.500 20 15.600l-4.300 1 2.600 5.100-2.200 1.100-2.600-5.100-3.200 3z", stroke: "M5.500 1.500v3M1.500 5.500h3M2.600 9.200l2.200-1.300M9.200 2.600 7.900 4.800", width: 1.8 },
  checkmark: { stroke: "M4 12.800 9.500 18.300 20 6", width: 3.4 },
  xmark: { stroke: "M5.500 5.500l13 13M18.500 5.500l-13 13", width: 3.4 },
  "trash.fill": { fill: "M9 2h6l1 2.200h4.500v2.300h-17V4.200H8zM5.300 8.300h13.400l-.9 12.200a1.600 1.600 0 0 1-1.600 1.500H7.800a1.600 1.600 0 0 1-1.600-1.500z" },
  "gearshape.fill": { fill: gear() },
};

const paths = new Map<string, Path2D>();
function path(d: string): Path2D {
  let p = paths.get(d);
  if (!p) {
    p = new Path2D(d);
    paths.set(d, p);
  }
  return p;
}

/// Desenha o símbolo `name` (sem o `sf:`) ajustado à caixa e centrado, com a cor dada.
function drawSymbol(ctx: Ctx, name: string, box: Rect, color: string): boolean {
  const g = GLYPHS[name];
  if (!g) return false;
  const side = Math.min(box.width, box.height);
  ctx.save();
  ctx.translate(box.x + (box.width - side) / 2, box.y + (box.height - side) / 2);
  ctx.scale(side / 24, side / 24);
  if (g.flipY) {
    ctx.translate(0, 24);
    ctx.scale(1, -1);
  }
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.lineWidth = g.width ?? 2;
  ctx.fillStyle = color;
  ctx.strokeStyle = color;
  if (g.fill) {
    ctx.fill(path(g.fill), "evenodd");
    if (g.fill === TRIANGLE) {
      // cantos arredondados no triângulo de aviso
      ctx.lineWidth = 2;
      ctx.stroke(path(g.fill));
      ctx.lineWidth = g.width ?? 2;
    }
  }
  if (g.stroke) ctx.stroke(path(g.stroke));
  if (g.inner) {
    ctx.shadowColor = "transparent";
    ctx.strokeStyle = "#FFFFFF";
    ctx.stroke(path(g.inner));
  }
  ctx.restore();
  return true;
}

/// Desenha um carimbo na caixa: um símbolo (`sf:…`) com a cor do estilo, ou um emoji ou texto curto (que não levam
/// a cor) a encher a caixa.
export function drawStamp(ctx: Ctx, symbol: string, box: Rect, color: string): void {
  if (box.width < 1 || box.height < 1) return;
  if (symbol.startsWith("sf:") && drawSymbol(ctx, symbol.slice(3), box, color)) return;
  const text = symbol.startsWith("sf:") ? "•" : symbol;
  ctx.save();
  ctx.fillStyle = symbol.startsWith("sf:") ? color : "#1C1C1E";
  let size = box.height * 0.9;
  ctx.font = cssFont({ bold: false, italic: false }, size);
  const w = ctx.measureText(text).width;
  if (w > box.width && w > 0) {
    size *= box.width / w;
    ctx.font = cssFont({ bold: false, italic: false }, size);
  }
  ctx.textAlign = "center";
  ctx.textBaseline = "middle";
  ctx.fillText(text, box.x + box.width / 2, box.y + box.height / 2 + size * 0.04);
  ctx.restore();
}

/// Um botão do seletor com o carimbo desenhado.
export function stampCell(symbol: string, color: string, size = 30): HTMLButtonElement {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "stamp-cell";
  button.dataset.stamp = symbol;
  const dpr = window.devicePixelRatio || 1;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = Math.round(size * dpr);
  canvas.style.width = canvas.style.height = `${size}px`;
  const ctx = canvas.getContext("2d")!;
  ctx.scale(dpr, dpr);
  const inset = symbol.startsWith("sf:") ? 7 : 5;
  drawStamp(ctx, symbol, { x: inset, y: inset, width: size - 2 * inset, height: size - 2 * inset }, color);
  button.append(canvas);
  return button;
}
