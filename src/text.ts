// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Texto das anotações: quebra por palavras, alinhamento, listas com marcadores e sublinhado
// (equivalente ao RichText da app macOS).

import type { Rect, Style, TextFormat } from "./types";

export const PAD_X = 10;
export const PAD_Y = 8;

type Ctx = CanvasRenderingContext2D | OffscreenCanvasRenderingContext2D;

export const SYSTEM_FONT = 'system-ui, -apple-system, "Segoe UI", "Helvetica Neue", sans-serif';

/// As fontes guardadas pelo nome podem não existir neste sistema: cada uma tem alternativas parecidas.
const FALLBACKS: Record<string, string> = {
  "Helvetica Neue": "Arial, sans-serif",
  Arial: "sans-serif",
  Georgia: "serif",
  "Times New Roman": "serif",
  "Courier New": "monospace",
  Menlo: "Consolas, monospace",
  Verdana: "sans-serif",
  "Trebuchet MS": "sans-serif",
  "Avenir Next": '"Segoe UI", sans-serif',
  "Segoe UI": "sans-serif",
  Consolas: "monospace",
};

/// Nomes de fontes oferecidos no painel (as do Mac e as do Windows).
export const FONT_CHOICES = Object.keys(FALLBACKS);

export function cssFamily(fontName: string | undefined): string {
  return fontName ? `"${fontName}", ${FALLBACKS[fontName] ?? "sans-serif"}` : SYSTEM_FONT;
}

export function cssFont(f: Pick<TextFormat, "fontName" | "bold" | "italic">, size: number): string {
  const family = f.fontName ? `"${f.fontName}", ${FALLBACKS[f.fontName] ?? "sans-serif"}` : SYSTEM_FONT;
  return `${f.italic ? "italic " : ""}${f.bold ? "bold " : ""}${size}px ${family}`;
}

/// `#RRGGBB` ou `#RRGGBBAA`; o que não se perceber fica vermelho, como no Mac.
export function cssColor(hex: string): string {
  const s = hex.replace(/^#/, "");
  return /^([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/.test(s) ? `#${s}` : "#FF3B30";
}

/// Cor efetiva do texto: a escolhida, ou o padrão (escuro; nos textos antigos, a cor da linha).
export function textColor(style: Style, legacyFallback = false): string {
  if (style.text.colorHex) return cssColor(style.text.colorHex);
  return legacyFallback ? cssColor(style.colorHex) : "#1C1C1E";
}

interface Line {
  text: string;
  /// É a primeira linha do parágrafo n.º `paragraph` (leva o marcador da lista).
  paragraph: number | null;
}

function wrap(ctx: Ctx, text: string, width: number): Line[] {
  const lines: Line[] = [];
  text.split("\n").forEach((para, index) => {
    let first = true;
    const push = (t: string) => {
      lines.push({ text: t, paragraph: first ? index + 1 : null });
      first = false;
    };
    let current = "";
    for (const token of para.split(/(\s+)/)) {
      if (token === "") continue;
      const candidate = current + token;
      if (current !== "" && ctx.measureText(candidate.trimEnd()).width > width) {
        push(current.trimEnd());
        current = /^\s+$/.test(token) ? "" : token;
      } else {
        current = candidate;
      }
      // uma palavra maior do que a caixa parte-se letra a letra
      while (ctx.measureText(current.trimEnd()).width > width && current.trimEnd().length > 1) {
        let cut = current.length - 1;
        while (cut > 1 && ctx.measureText(current.slice(0, cut)).width > width) cut--;
        push(current.slice(0, cut));
        current = current.slice(cut);
      }
    }
    push(current.trimEnd());
  });
  return lines;
}

/// Desenha o texto dentro de `rect` (coordenadas do documento).
export function drawRichText(ctx: Ctx, text: string, rect: Rect, f: TextFormat, size: number, color: string, vertical = true): void {
  ctx.save();
  ctx.font = cssFont(f, size);
  ctx.fillStyle = color;
  ctx.textBaseline = "alphabetic";
  ctx.textAlign = "left";

  const indent = f.list === "none" ? 0 : size * 1.6;
  const width = Math.max(1, rect.width) - indent;
  const lines = wrap(ctx, text, Math.max(1, width));
  const metrics = ctx.measureText("Hg");
  const ascent = metrics.fontBoundingBoxAscent ?? size * 0.95;
  const descent = metrics.fontBoundingBoxDescent ?? size * 0.25;
  const lineHeight = ascent + descent;
  const free = rect.height - lines.length * lineHeight;
  // um texto maior do que a caixa, centrado, sai por cima e por baixo em partes iguais
  const dy = !vertical || f.vAlign === "top" ? 0 : f.vAlign === "middle" ? free / 2 : free;

  let y = rect.y + dy + ascent;
  for (const line of lines) {
    const w = ctx.measureText(line.text).width;
    const left = rect.x + indent;
    const x = f.align === "left" ? left : f.align === "center" ? left + (width - w) / 2 : left + width - w;
    ctx.fillText(line.text, x, y);
    if (f.underline && w > 0) {
      ctx.fillRect(x, y + size * 0.08, w, Math.max(1, size / 16));
    }
    if (line.paragraph !== null && f.list !== "none") {
      // o marcador fica logo antes do início real do texto da linha: acompanha o alinhamento
      const marker = f.list === "bullet" ? "•" : `${line.paragraph}.`;
      ctx.fillText(marker, x - ctx.measureText(marker).width - size * 0.3, y);
    }
    y += lineHeight;
  }
  ctx.restore();
}

/// Número/letra da etapa: escala com o raio e fica centrado no círculo.
export function drawStepLabel(ctx: Ctx, label: string, cx: number, cy: number, r: number, style: Style): void {
  ctx.save();
  const fmt = { fontName: style.text.fontName, bold: true, italic: false };
  let size = (r * 17) / 16; // mesma proporção que o desenho original (raio 16, letra 17)
  ctx.font = cssFont(fmt, size);
  ctx.textAlign = "left";
  ctx.textBaseline = "alphabetic";
  let m = ctx.measureText(label);
  let inkWidth = m.actualBoundingBoxLeft + m.actualBoundingBoxRight;
  // numerais largos (XVIII, AA) encolhem para caber: ocupam, no máximo, 75% do diâmetro
  if (inkWidth > 0 && inkWidth > r * 1.5) {
    size *= (r * 1.5) / inkWidth;
    ctx.font = cssFont(fmt, size);
    m = ctx.measureText(label);
    inkWidth = m.actualBoundingBoxLeft + m.actualBoundingBoxRight;
  }
  const inkMidX = (m.actualBoundingBoxRight - m.actualBoundingBoxLeft) / 2;
  // maiúsculas e dígitos: centro da altura das maiúsculas (colunas de etapas alinhadas);
  // com minúsculas, centro do desenho real do texto
  const hasLower = /\p{Ll}/u.test(label);
  const capHeight = ctx.measureText("H").actualBoundingBoxAscent;
  const offset = hasLower ? (m.actualBoundingBoxAscent - m.actualBoundingBoxDescent) / 2 : capHeight / 2;
  ctx.fillStyle = style.text.colorHex ? cssColor(style.text.colorHex) : "#FFFFFF";
  ctx.fillText(label, cx - inkMidX, cy + offset);
  ctx.restore();
}
