// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Desenha fundo + imagem original + anotações. É o mesmo código para o editor (com zoom) e para a
// exportação (escala 1). Tradução do Renderer da app macOS.

import { gaussianBlur, pixelate } from "./effects";
import { inpainted } from "./inpaint";
import { drawStamp } from "./stamps";
import { PAD_X, PAD_Y, cssColor, drawRichText, drawStepLabel, textColor } from "./text";
import type { DocumentView, ItemView, Point, Rect } from "./types";
import { unpack } from "./types";

type Ctx = CanvasRenderingContext2D;

export interface RenderSource {
  view: DocumentView;
  /// A imagem original (`assets/original.png`).
  base: ImageBitmap;
  /// Imagens coladas e máscaras, pelo nome do ficheiro em `assets/`.
  assets: Map<string, ImageBitmap>;
}

/// Tamanho do canvas (em píxeis) para desenhar o documento à escala `scale`.
export function canvasSize(view: DocumentView, scale: number): { width: number; height: number } {
  return { width: Math.max(1, Math.round(view.area.width * scale)), height: Math.max(1, Math.round(view.area.height * scale)) };
}

/// Desenha o documento no canvas de `ctx`, que deve ter o tamanho de `canvasSize(view, scale)`.
/// `skipTextId`: o objeto cujo texto está a ser editado (o editor mostra-o por cima; aqui não se desenha).
export function render(ctx: Ctx, src: RenderSource, scale: number, skipTextId: string | null = null): void {
  const { view } = src;
  const area = view.area;
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, ctx.canvas.width, ctx.canvas.height);
  ctx.save();
  // coordenadas do documento → píxeis do canvas
  ctx.setTransform(scale, 0, 0, scale, -area.x * scale, -area.y * scale);
  ctx.imageSmoothingEnabled = true;
  ctx.imageSmoothingQuality = "high";

  // fundo da área de trabalho (visível onde a área vai além da imagem original)
  if (!view.document.transparentBackground) {
    ctx.fillStyle = cssColor(view.document.backgroundHex);
    ctx.fillRect(area.x, area.y, area.width, area.height);
  }
  // a imagem original, no seu enquadramento (deslocada, redimensionada e/ou rodada; os píxeis nunca mudam)
  ctx.save();
  rotateAround(ctx, view.imageRotation, center(view.imagePlacement));
  if (view.document.imageCrop != null) {
    const p = view.imagePlacement;
    ctx.beginPath();
    ctx.rect(p.x, p.y, p.width, p.height);
    ctx.clip();
  }
  const full = view.fullImagePlacement;
  ctx.drawImage(src.base, full.x, full.y, full.width, full.height);
  ctx.restore();

  const masks = new MaskCache(src.assets);
  for (const item of view.items) {
    if (!item.annotation.visible) continue;
    const { kind } = unpack(item.annotation.shape);
    if (kind === "blur" || kind === "gaussian" || kind === "patch" || kind === "clone") {
      drawEffect(ctx, item, scale, masks);
    } else {
      drawItem(ctx, item, src, masks, scale, item.annotation.id === skipTextId);
    }
  }
  ctx.restore();
}

/// Marca os objetos selecionados por cima do desenho: contorno tracejado e, no principal, as alças.
/// As medidas são em píxeis do ecrã, por isso ficam iguais com qualquer zoom.
export function drawSelection(ctx: Ctx, view: DocumentView, scale: number, selected: ReadonlySet<string>, primary: string | null): void {
  if (selected.size === 0) return;
  const dpr = window.devicePixelRatio || 1;
  const px = dpr / scale;
  const area = view.area;
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, -area.x * scale, -area.y * scale);
  ctx.strokeStyle = "#0A84FF";
  ctx.lineWidth = 1.5 * px;
  for (const item of view.items) {
    const a = item.annotation;
    if (!selected.has(a.id)) continue;
    ctx.save();
    rotateAround(ctx, a.rotation, item.rotationCenter);
    ctx.setLineDash([6 * px, 4 * px]);
    const b = inset(item.bounds, -5 * px, -5 * px);
    ctx.strokeRect(b.x, b.y, b.width, b.height);
    ctx.restore();
    if (a.id === primary && selected.size === 1) {
      ctx.setLineDash([]);
      ctx.fillStyle = "#FFFFFF";
      const half = 4 * px;
      for (const h of item.handles) {
        ctx.fillRect(h.x - half, h.y - half, half * 2, half * 2);
        ctx.strokeRect(h.x - half, h.y - half, half * 2, half * 2);
      }
      // alça redonda de rotação, por cima do objeto
      const knob = rotationHandle(item, scale);
      const top = rotatePoint({ x: item.bodyBounds.x + item.bodyBounds.width / 2, y: item.bodyBounds.y }, item.rotationCenter, a.rotation);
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
  }
  ctx.restore();
}

/// A caixa que contém as caixas no documento dos objetos selecionados.
export function selectionBox(view: DocumentView, selected: ReadonlySet<string>): Rect | null {
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const item of view.items) {
    if (!selected.has(item.annotation.id)) continue;
    const b = item.worldBounds;
    x0 = Math.min(x0, b.x);
    y0 = Math.min(y0, b.y);
    x1 = Math.max(x1, b.x + b.width);
    y1 = Math.max(y1, b.y + b.height);
  }
  return x1 >= x0 ? { x: x0, y: y0, width: x1 - x0, height: y1 - y0 } : null;
}

/// Os quatro cantos da caixa do conjunto (as alças), a começar em cima à esquerda, no sentido dos ponteiros.
export function boxCorners(b: Rect): Point[] {
  return [
    { x: b.x, y: b.y },
    { x: b.x + b.width, y: b.y },
    { x: b.x + b.width, y: b.y + b.height },
    { x: b.x, y: b.y + b.height },
  ];
}

/// Onde está a alça de rotação da caixa do conjunto: 22 píxeis do ecrã acima do meio do lado de cima.
export function boxRotationHandle(b: Rect, scale: number): Point {
  return { x: b.x + b.width / 2, y: b.y - (22 * (window.devicePixelRatio || 1)) / scale };
}

/// A caixa de vários objetos selecionados: contorno tracejado, quatro alças nos cantos e a alça redonda de rotação.
export function drawGroupBox(ctx: Ctx, view: DocumentView, scale: number, b: Rect): void {
  const px = (window.devicePixelRatio || 1) / scale;
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, -view.area.x * scale, -view.area.y * scale);
  ctx.strokeStyle = "#0A84FF";
  ctx.fillStyle = "#FFFFFF";
  ctx.lineWidth = px;
  ctx.setLineDash([4 * px, 3 * px]);
  ctx.strokeRect(b.x, b.y, b.width, b.height);
  ctx.setLineDash([]);
  const knob = boxRotationHandle(b, scale);
  ctx.beginPath();
  ctx.moveTo(b.x + b.width / 2, b.y);
  ctx.lineTo(knob.x, knob.y);
  ctx.stroke();
  ctx.lineWidth = 1.5 * px;
  const half = 4.5 * px;
  for (const c of boxCorners(b)) {
    ctx.fillRect(c.x - half, c.y - half, half * 2, half * 2);
    ctx.strokeRect(c.x - half, c.y - half, half * 2, half * 2);
  }
  ctx.beginPath();
  ctx.arc(knob.x, knob.y, 5.5 * px, 0, Math.PI * 2);
  ctx.fill();
  ctx.stroke();
  ctx.restore();
}

/// As guias de alinhamento enquanto se move: uma linha vertical e/ou uma horizontal, de ponta a ponta.
export function drawGuides(ctx: Ctx, view: DocumentView, scale: number, guides: { x: number | null; y: number | null }): void {
  if (guides.x === null && guides.y === null) return;
  const area = view.area;
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, -area.x * scale, -area.y * scale);
  ctx.strokeStyle = "#FF2D55";
  ctx.lineWidth = (window.devicePixelRatio || 1) / scale;
  ctx.beginPath();
  if (guides.x !== null) {
    ctx.moveTo(guides.x, area.y);
    ctx.lineTo(guides.x, area.y + area.height);
  }
  if (guides.y !== null) {
    ctx.moveTo(area.x, guides.y);
    ctx.lineTo(area.x + area.width, guides.y);
  }
  ctx.stroke();
  ctx.restore();
}

/// As linhas de texto reconhecidas na imagem (ferramenta «Texto da imagem»): as marcadas ficam mais fortes.
export function drawTextBlocks(ctx: Ctx, view: DocumentView, scale: number, blocks: { id: number; rect: Rect }[], marked: ReadonlySet<number>): void {
  const px = (window.devicePixelRatio || 1) / scale;
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, -view.area.x * scale, -view.area.y * scale);
  for (const block of blocks) {
    const on = marked.has(block.id);
    const r = inset(block.rect, -2 * px, -2 * px);
    ctx.beginPath();
    ctx.roundRect(r.x, r.y, r.width, r.height, 3 * px);
    ctx.fillStyle = on ? "rgba(10, 132, 255, 0.28)" : "rgba(10, 132, 255, 0.10)";
    ctx.strokeStyle = on ? "rgba(10, 132, 255, 1)" : "rgba(10, 132, 255, 0.6)";
    ctx.lineWidth = (on ? 1.5 : 1) * px;
    ctx.fill();
    ctx.stroke();
  }
  ctx.restore();
}

/// Roda `p` à volta de `c` por `degrees` (sentido dos ponteiros do relógio, com o eixo y para baixo).
export function rotatePoint(p: Point, c: Point, degrees: number): Point {
  if (degrees === 0) return p;
  const a = (degrees * Math.PI) / 180;
  const s = Math.sin(a), co = Math.cos(a);
  const dx = p.x - c.x, dy = p.y - c.y;
  return { x: c.x + dx * co - dy * s, y: c.y + dx * s + dy * co };
}

/// Onde está a alça de rotação do objeto (coordenadas do documento): 22 píxeis do ecrã acima do corpo.
export function rotationHandle(item: ItemView, scale: number): Point {
  const gap = (22 * (window.devicePixelRatio || 1)) / scale;
  const b = item.bodyBounds;
  return rotatePoint({ x: b.x + b.width / 2, y: b.y - gap }, item.rotationCenter, item.annotation.rotation);
}

/// O retângulo do laço de seleção, enquanto se arrasta no vazio.
export function drawLasso(ctx: Ctx, view: DocumentView, scale: number, r: Rect): void {
  const px = (window.devicePixelRatio || 1) / scale;
  ctx.save();
  ctx.setTransform(scale, 0, 0, scale, -view.area.x * scale, -view.area.y * scale);
  ctx.fillStyle = "rgba(10, 132, 255, 0.12)";
  ctx.strokeStyle = "#0A84FF";
  ctx.lineWidth = px;
  ctx.fillRect(r.x, r.y, r.width, r.height);
  ctx.strokeRect(r.x, r.y, r.width, r.height);
  ctx.restore();
}

function center(r: Rect): Point {
  return { x: r.x + r.width / 2, y: r.y + r.height / 2 };
}

/// Roda o contexto por `degrees` à volta de `c` (sentido dos ponteiros do relógio, com o eixo y para baixo).
function rotateAround(ctx: Ctx, degrees: number, c: Point): void {
  if (degrees === 0) return;
  ctx.translate(c.x, c.y);
  ctx.rotate((degrees * Math.PI) / 180);
  ctx.translate(-c.x, -c.y);
}

/// As máscaras são PNG em cinzento (branco = dentro): convertem-se uma vez em transparência.
class MaskCache {
  private done = new Map<string, HTMLCanvasElement | null>();
  constructor(private assets: Map<string, ImageBitmap>) {}

  get(name: string | undefined): HTMLCanvasElement | null {
    if (!name) return null;
    if (this.done.has(name)) return this.done.get(name) ?? null;
    const bitmap = this.assets.get(name);
    let out: HTMLCanvasElement | null = null;
    if (bitmap) {
      out = document.createElement("canvas");
      out.width = bitmap.width;
      out.height = bitmap.height;
      const c = out.getContext("2d")!;
      c.drawImage(bitmap, 0, 0);
      const img = c.getImageData(0, 0, out.width, out.height);
      for (let i = 0; i < img.data.length; i += 4) {
        img.data[i + 3] = img.data[i];
        img.data[i] = img.data[i + 1] = img.data[i + 2] = 255;
      }
      c.putImageData(img, 0, 0);
    }
    this.done.set(name, out);
    return out;
  }
}

/// Um retângulo de cor, recortado pela máscara, pronto a desenhar em `box`.
function maskedColor(box: Rect, mask: HTMLCanvasElement, color: string, scale: number): HTMLCanvasElement {
  const tmp = document.createElement("canvas");
  tmp.width = Math.max(1, Math.ceil(box.width * scale));
  tmp.height = Math.max(1, Math.ceil(box.height * scale));
  const c = tmp.getContext("2d")!;
  c.fillStyle = color;
  c.fillRect(0, 0, tmp.width, tmp.height);
  c.globalCompositeOperation = "destination-in";
  c.drawImage(mask, 0, 0, tmp.width, tmp.height);
  return tmp;
}

function drawItem(ctx: Ctx, item: ItemView, src: RenderSource, masks: MaskCache, scale: number, skipText: boolean): void {
  const a = item.annotation;
  const style = a.style;
  const shape = unpack(a.shape);
  const color = cssColor(style.colorHex);
  const fill = style.fillHex ? cssColor(style.fillHex) : null;
  const b = item.bounds;
  const noShadow = () => {
    ctx.shadowColor = "transparent";
    ctx.shadowBlur = 0;
    ctx.shadowOffsetY = 0;
  };

  ctx.save();
  rotateAround(ctx, a.rotation, item.rotationCenter);
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineWidth = style.lineWidth;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.globalAlpha = style.opacity;
  if (style.shadow) {
    // (a sombra do canvas não segue a escala: multiplica-se à mão)
    ctx.shadowColor = "rgba(0, 0, 0, 0.4)";
    ctx.shadowBlur = 4 * scale;
    ctx.shadowOffsetY = 2 * scale;
  }

  switch (shape.kind) {
    case "line": {
      const { from, to } = shape.data;
      ctx.beginPath();
      ctx.moveTo(from.x, from.y);
      ctx.lineTo(to.x, to.y);
      ctx.stroke();
      break;
    }
    case "curve": {
      const { from, to, control } = shape.data;
      ctx.beginPath();
      ctx.moveTo(from.x, from.y);
      ctx.quadraticCurveTo(control.x, control.y, to.x, to.y);
      ctx.stroke();
      break;
    }
    case "curvedArrow": {
      // a haste é o arco até perto da ponta; a ponta é um triângulo tangente ao arco (num só caminho)
      const { from, to, control } = shape.data;
      ctx.fill(curvedArrowPath(from, to, control, style.lineWidth));
      break;
    }
    case "zigzag": {
      ctx.lineJoin = "miter";
      ctx.stroke(zigzagPath(shape.data.from, shape.data.to, style.lineWidth));
      break;
    }
    case "arrow": {
      // um só contorno preenchido (haste + ponta): sem linha de junção, e a sombra e a opacidade aplicam-se uma só vez
      ctx.fill(arrowPath(shape.data.from, shape.data.to, style.lineWidth));
      break;
    }
    case "rect": {
      if (fill) {
        ctx.fillStyle = fill;
        ctx.fillRect(b.x, b.y, b.width, b.height);
      }
      if (style.lineVisible) ctx.strokeRect(b.x, b.y, b.width, b.height);
      noShadow();
      if (!skipText) drawCaption(ctx, item, textRect(b));
      break;
    }
    case "ellipse": {
      const path = new Path2D();
      path.ellipse(b.x + b.width / 2, b.y + b.height / 2, b.width / 2, b.height / 2, 0, 0, Math.PI * 2);
      if (fill) {
        ctx.fillStyle = fill;
        ctx.fill(path);
      }
      if (style.lineVisible) ctx.stroke(path);
      noShadow();
      // na elipse o texto ocupa o retângulo inscrito
      if (!skipText) drawCaption(ctx, item, textRect(inset(b, b.width * 0.146, b.height * 0.146)));
      break;
    }
    case "textBox": {
      if (fill) {
        ctx.fillStyle = fill;
        ctx.fillRect(b.x, b.y, b.width, b.height);
      }
      if (style.lineVisible) ctx.strokeRect(b.x, b.y, b.width, b.height);
      if (!skipText) drawRichText(ctx, shape.data.string, textRect(b), style.text, shape.data.fontSize, textColor(style));
      break;
    }
    case "highlight": {
      // a transparência vem da opacidade do estilo
      ctx.fillRect(b.x, b.y, b.width, b.height);
      break;
    }
    case "text": {
      const { origin, string, fontSize } = shape.data;
      if (!skipText) drawRichText(ctx, string, { x: origin.x, y: origin.y, width: b.width + fontSize, height: b.height }, style.text, fontSize, textColor(style, true), false);
      break;
    }
    case "callout": {
      const box = item.bodyBounds;
      const path = calloutPath(box, shape.data.tail);
      if (fill) {
        ctx.fillStyle = fill;
        ctx.fill(path);
      }
      if (style.lineVisible) ctx.stroke(path);
      noShadow();
      if (!skipText) drawRichText(ctx, shape.data.string, textRect(box), style.text, shape.data.fontSize, textColor(style));
      break;
    }
    case "step": {
      const { center: c, radius } = shape.data;
      const r = radius ?? 16;
      ctx.beginPath();
      ctx.arc(c.x, c.y, r, 0, Math.PI * 2);
      ctx.fill();
      noShadow();
      drawStepLabel(ctx, item.stepLabel ?? String(shape.data.number), c.x, c.y, r, style);
      break;
    }
    case "erase": {
      // a região (ou a parte coberta pela máscara) passa a ser a cor de fundo; com fundo transparente, fica transparente
      const transparent = src.view.document.transparentBackground;
      const background = cssColor(src.view.document.backgroundHex);
      noShadow();
      ctx.globalAlpha = 1;
      if (transparent) ctx.globalCompositeOperation = "destination-out";
      ctx.fillStyle = transparent ? "#000000" : background;
      const mask = masks.get(shape.data.mask);
      if (mask) ctx.drawImage(maskedColor(b, mask, transparent ? "#000000" : background, scale), b.x, b.y, b.width, b.height);
      else ctx.fillRect(b.x, b.y, b.width, b.height);
      break;
    }
    case "fill": {
      // a região (ou a parte coberta pela máscara) passa a ser a cor do estilo
      noShadow();
      const mask = masks.get(shape.data.mask);
      if (mask) ctx.drawImage(maskedColor(b, mask, color, scale), b.x, b.y, b.width, b.height);
      else ctx.fillRect(b.x, b.y, b.width, b.height);
      break;
    }
    case "stamp": {
      drawStamp(ctx, shape.data.symbol, b, color);
      break;
    }
    case "image": {
      const img = src.assets.get(shape.data.asset);
      if (img) {
        ctx.drawImage(img, b.x, b.y, b.width, b.height);
      } else {
        // ficheiro em falta: mostra uma caixa vazia em vez de falhar
        ctx.strokeStyle = "#FF3B30";
        ctx.setLineDash([6, 4]);
        ctx.strokeRect(b.x, b.y, b.width, b.height);
      }
      break;
    }
    default:
      break; // blur, gaussian, patch, clone: tratados em drawEffect
  }
  ctx.restore();
}

function inset(r: Rect, dx: number, dy: number): Rect {
  return { x: r.x + dx, y: r.y + dy, width: r.width - 2 * dx, height: r.height - 2 * dy };
}

/// Área do texto dentro de uma caixa.
function textRect(box: Rect): Rect {
  return inset(box, PAD_X, PAD_Y);
}

function drawCaption(ctx: Ctx, item: ItemView, area: Rect): void {
  const a = item.annotation;
  if (!a.caption) return;
  drawRichText(ctx, a.caption, area, a.style.text, a.style.text.size ?? 20, textColor(a.style));
}

// ---- Efeitos: atuam sobre tudo o que já foi desenhado por baixo

/// Aplica o efeito ao que já está no canvas (o que fica por baixo do objeto): lê a região em píxeis do canvas,
/// filtra-a e volta a pô-la no sítio. Tudo se faz nos píxeis do destino, por isso o resultado fica nítido com zoom.
function drawEffect(ctx: Ctx, item: ItemView, scale: number, masks: MaskCache): void {
  const a = item.annotation;
  const shape = unpack(a.shape);
  const canvas = ctx.canvas;
  const toDevice = (r: Rect): Rect => {
    const t = ctx.getTransform();
    return { x: r.x * t.a + t.e, y: r.y * t.d + t.f, width: r.width * t.a, height: r.height * t.d };
  };
  const snapOut = (r: Rect): Rect => {
    const x0 = Math.floor(r.x + 1e-6), y0 = Math.floor(r.y + 1e-6);
    return { x: x0, y: y0, width: Math.ceil(r.x + r.width - 1e-6) - x0, height: Math.ceil(r.y + r.height - 1e-6) - y0 };
  };
  const clip = (r: Rect): Rect => {
    const x0 = Math.max(0, r.x), y0 = Math.max(0, r.y);
    const x1 = Math.min(canvas.width, r.x + r.width), y1 = Math.min(canvas.height, r.y + r.height);
    return { x: x0, y: y0, width: x1 - x0, height: y1 - y0 };
  };

  // com rotação filtra-se a caixa envolvente e recorta-se depois pelo retângulo rodado
  const region = clip(snapOut(toDevice(item.worldBounds)));
  if (region.width < 1 || region.height < 1) return;

  let result: ImageData | null = null;
  /// A máscara do Reparo (só sem rotação: a máscara vive na caixa direita do objeto).
  let maskCanvas: HTMLCanvasElement | null = null;
  if (shape.kind === "gaussian") {
    const sigma = shape.data.intensity * scale;
    if (sigma <= 0) return;
    // o desfoque precisa de 3 raios de margem; nunca sai do que existe
    const pad = Math.ceil(sigma * 3);
    const padded = clip({ x: region.x - pad, y: region.y - pad, width: region.width + 2 * pad, height: region.height + 2 * pad });
    if (padded.width * padded.height > 40_000_000) return; // limite de memória
    const blurred = gaussianBlur(ctx.getImageData(padded.x, padded.y, padded.width, padded.height), sigma);
    result = cropImageData(blurred, region.x - padded.x, region.y - padded.y, region.width, region.height);
  } else if (shape.kind === "blur") {
    result = pixelate(ctx.getImageData(region.x, region.y, region.width, region.height), Math.max(2, shape.data.radius) * scale);
  } else if (shape.kind === "clone" && item.cloneSource) {
    // a região passa a ser o que está por baixo na origem (origem fora do visível: fica o que houver)
    const from = snapOut(toDevice(item.cloneSource));
    result = ctx.getImageData(from.x, from.y, region.width, region.height);
  } else if (shape.kind === "patch") {
    // Reparo por preenchimento: a região é preenchida a partir do que a rodeia, por isso lê-se com margem
    const pad = Math.ceil(Math.min(240 * scale, Math.max(16 * scale, Math.max(region.width, region.height) / 2)));
    const padded = clip({ x: region.x - pad, y: region.y - pad, width: region.width + 2 * pad, height: region.height + 2 * pad });
    if (padded.width * padded.height > 40_000_000) return; // limite de memória
    maskCanvas = a.rotation === 0 ? masks.get(shape.data.mask) : null;
    const below = ctx.getImageData(padded.x, padded.y, padded.width, padded.height);
    const hole = { x: region.x - padded.x, y: region.y - padded.y, width: region.width, height: region.height };
    result = inpainted(below, hole, maskCanvas ? maskCoverage(maskCanvas, region.width, region.height) : null, maskCanvas ? (shape.data.mask ?? "") : "");
    // ainda a calcular: fica à vista o que está por baixo, e o desenho repete-se quando chegar
    if (!result) return;
  } else {
    return;
  }

  // substitui a região (1:1 nos píxeis do destino, sem suavização)
  const tmp = document.createElement("canvas");
  tmp.width = region.width;
  tmp.height = region.height;
  const tmpCtx = tmp.getContext("2d")!;
  tmpCtx.putImageData(result, 0, 0);
  if (maskCanvas) {
    // só a parte coberta pela máscara substitui o que está por baixo
    tmpCtx.globalCompositeOperation = "destination-in";
    tmpCtx.drawImage(maskCanvas, 0, 0, tmp.width, tmp.height);
  }
  ctx.save();
  if (a.rotation !== 0) {
    const b = item.bounds;
    rotateAround(ctx, a.rotation, item.rotationCenter);
    ctx.beginPath();
    ctx.rect(b.x, b.y, b.width, b.height);
    ctx.clip();
  }
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.beginPath();
  ctx.rect(region.x, region.y, region.width, region.height);
  ctx.clip();
  ctx.imageSmoothingEnabled = false;
  if (a.style.opacity >= 0.999) {
    // «copy» substitui mesmo o que está por baixo (o original não transparece onde há transparência)
    if (a.rotation === 0 && !maskCanvas) ctx.globalCompositeOperation = "copy";
  } else {
    ctx.globalAlpha = a.style.opacity;
  }
  ctx.drawImage(tmp, region.x, region.y);
  ctx.restore();
}

/// A cobertura da máscara (0…255 por píxel), esticada para `w × h`.
function maskCoverage(mask: HTMLCanvasElement, w: number, h: number): Uint8Array {
  const tmp = document.createElement("canvas");
  tmp.width = w;
  tmp.height = h;
  const c = tmp.getContext("2d", { willReadFrequently: true })!;
  c.drawImage(mask, 0, 0, w, h);
  const data = c.getImageData(0, 0, w, h).data;
  const out = new Uint8Array(w * h);
  for (let i = 0; i < out.length; i++) out[i] = data[i * 4 + 3];
  return out;
}

function cropImageData(img: ImageData, x: number, y: number, w: number, h: number): ImageData {
  const out = new ImageData(w, h);
  for (let row = 0; row < h; row++) {
    const start = ((y + row) * img.width + x) * 4;
    out.data.set(img.data.subarray(start, start + w * 4), row * w * 4);
  }
  return out;
}

// ---- Caminhos

/// Contorno da seta: haste com extremo redondo + ponta triangular, tudo num só caminho (sem sobreposições).
function arrowPath(p: Point, q: Point, lw: number): Path2D {
  const head = Math.max(14, lw * 4);
  const hw = lw / 2;
  const angle = Math.atan2(q.y - p.y, q.x - p.x);
  const dir = { x: Math.cos(angle), y: Math.sin(angle) };
  const n = { x: -dir.y, y: dir.x };
  const wing = (d: number): Point => ({ x: q.x - Math.cos(angle + d) * head, y: q.y - Math.sin(angle + d) * head });
  const wingPlus = wing(-Math.PI / 7), wingMinus = wing(Math.PI / 7);
  const path = new Path2D();
  const length = Math.hypot(q.x - p.x, q.y - p.y);
  if (length <= head * 0.5) {
    // seta muito curta: só a ponta
    path.moveTo(q.x, q.y);
    path.lineTo(wingPlus.x, wingPlus.y);
    path.lineTo(wingMinus.x, wingMinus.y);
    path.closePath();
    return path;
  }
  const neck = { x: q.x - dir.x * head * 0.5, y: q.y - dir.y * head * 0.5 }; // a haste entra na ponta
  path.moveTo(p.x + n.x * hw, p.y + n.y * hw);
  path.lineTo(neck.x + n.x * hw, neck.y + n.y * hw);
  path.lineTo(wingPlus.x, wingPlus.y);
  path.lineTo(q.x, q.y);
  path.lineTo(wingMinus.x, wingMinus.y);
  path.lineTo(neck.x - n.x * hw, neck.y - n.y * hw);
  path.lineTo(p.x - n.x * hw, p.y - n.y * hw);
  // extremo redondo, desenhado com segmentos
  for (let k = 1; k <= 10; k++) {
    const t = angle - Math.PI / 2 - (k * Math.PI) / 10;
    path.lineTo(p.x + Math.cos(t) * hw, p.y + Math.sin(t) * hw);
  }
  path.closePath();
  return path;
}

/// Seta curva: um só contorno fechado, como na seta reta. A haste é o arco `p → pescoço` com a espessura da linha.
function curvedArrowPath(p: Point, q: Point, c: Point, lw: number): Path2D {
  const head = Math.max(14, lw * 4);
  const hw = lw / 2;
  const endAngle = Math.atan2(q.y - c.y, q.x - c.x); // tangente no fim
  const wing = (d: number): Point => ({ x: q.x - Math.cos(endAngle + d) * head, y: q.y - Math.sin(endAngle + d) * head });
  const wingPlus = wing(-Math.PI / 7), wingMinus = wing(Math.PI / 7);
  const path = new Path2D();
  // pontos do arco e comprimento acumulado
  const n = 48;
  const pts: Point[] = [];
  const acc: number[] = [0];
  for (let i = 0; i <= n; i++) {
    const t = i / n, u = 1 - t;
    pts.push({ x: u * u * p.x + 2 * u * t * c.x + t * t * q.x, y: u * u * p.y + 2 * u * t * c.y + t * t * q.y });
    if (i > 0) acc.push(acc[i - 1] + Math.hypot(pts[i].x - pts[i - 1].x, pts[i].y - pts[i - 1].y));
  }
  const length = acc[n];
  if (length <= head * 0.5) {
    path.moveTo(q.x, q.y);
    path.lineTo(wingPlus.x, wingPlus.y);
    path.lineTo(wingMinus.x, wingMinus.y);
    path.closePath();
    return path;
  }
  // a haste vai até ao pescoço (a `head/2` do fim, medido ao longo do arco)
  const neckLen = length - head * 0.5;
  let last = n;
  while (last > 0 && acc[last] > neckLen) last--;
  const shaft = pts.slice(0, last + 1);
  if (last < n) {
    const f = (neckLen - acc[last]) / Math.max(1e-6, acc[last + 1] - acc[last]);
    shaft.push({ x: pts[last].x + (pts[last + 1].x - pts[last].x) * f, y: pts[last].y + (pts[last + 1].y - pts[last].y) * f });
  }
  const normal = (i: number): Point => {
    const a = shaft[Math.max(0, i - 1)], b = shaft[Math.min(shaft.length - 1, i + 1)];
    const dx = b.x - a.x, dy = b.y - a.y, len = Math.max(1e-6, Math.hypot(dx, dy));
    return { x: -dy / len, y: dx / len };
  };
  // lado +n de p até ao pescoço, ponta, lado −n de volta, extremo redondo
  const n0 = normal(0);
  path.moveTo(shaft[0].x + n0.x * hw, shaft[0].y + n0.y * hw);
  for (let i = 1; i < shaft.length; i++) {
    const nn = normal(i);
    path.lineTo(shaft[i].x + nn.x * hw, shaft[i].y + nn.y * hw);
  }
  path.lineTo(wingPlus.x, wingPlus.y);
  path.lineTo(q.x, q.y);
  path.lineTo(wingMinus.x, wingMinus.y);
  for (let i = shaft.length - 1; i >= 0; i--) {
    const nn = normal(i);
    path.lineTo(shaft[i].x - nn.x * hw, shaft[i].y - nn.y * hw);
  }
  const second = shaft[Math.min(1, shaft.length - 1)];
  const startAngle = Math.atan2(second.y - shaft[0].y, second.x - shaft[0].x);
  for (let k = 1; k <= 10; k++) {
    const t = startAngle - Math.PI / 2 - (k * Math.PI) / 10;
    path.lineTo(p.x + Math.cos(t) * hw, p.y + Math.sin(t) * hw);
  }
  path.closePath();
  return path;
}

/// Linha em ziguezague entre dois pontos: dentes com amplitude e passo proporcionais à espessura.
function zigzagPath(p: Point, q: Point, lw: number): Path2D {
  const path = new Path2D();
  const dx = q.x - p.x, dy = q.y - p.y, len = Math.hypot(dx, dy);
  path.moveTo(p.x, p.y);
  if (len <= 0) {
    path.lineTo(q.x, q.y);
    return path;
  }
  const amp = Math.max(3, lw * 2), step = Math.max(4, lw * 2.5);
  const ux = dx / len, uy = dy / len, nx = -uy, ny = ux;
  const n = Math.max(2, Math.round(len / step));
  const s = len / n;
  for (let i = 1; i < n; i++) {
    const t = i * s, side = i % 2 === 1 ? 1 : -1;
    path.lineTo(p.x + ux * t + nx * amp * side, p.y + uy * t + ny * amp * side);
  }
  path.lineTo(q.x, q.y);
  return path;
}

type Side = "top" | "right" | "bottom" | "left";

/// Onde o ponteiro se liga à caixa. Segue o raio do centro da caixa até à ponta: o ponto de ligação desliza de forma
/// contínua pelo contorno. `null` se a ponta estiver dentro da caixa (sem ponteiro).
function calloutAnchor(box: Rect, tail: Point): { side: Side; at: number } | null {
  const maxX = box.x + box.width, maxY = box.y + box.height;
  if (tail.x >= box.x && tail.x <= maxX && tail.y >= box.y && tail.y <= maxY) return null;
  const r = Math.min(10, Math.min(box.width, box.height) / 4);
  const half = Math.min(14, Math.min(box.width, box.height) / 3);
  const midX = box.x + box.width / 2, midY = box.y + box.height / 2;
  const dx = tail.x - midX, dy = tail.y - midY;
  // o raio sai pelos lados verticais ou horizontais conforme a proporção da caixa
  if (Math.abs(dx) * box.height > Math.abs(dy) * box.width) {
    const y = midY + (dy * (box.width / 2)) / Math.abs(dx);
    return { side: dx > 0 ? "right" : "left", at: Math.max(box.y + r + half, Math.min(maxY - r - half, y)) };
  }
  const x = midX + (dx * (box.height / 2)) / Math.max(Math.abs(dy), 0.0001);
  return { side: dy > 0 ? "bottom" : "top", at: Math.max(box.x + r + half, Math.min(maxX - r - half, x)) };
}

/// Contorno único: caixa arredondada com o ponteiro integrado no lado mais próximo da ponta
/// (um só caminho, por isso não há linha entre a caixa e o ponteiro).
function calloutPath(box: Rect, tail: Point): Path2D {
  const minX = box.x, minY = box.y, maxX = box.x + box.width, maxY = box.y + box.height;
  const r = Math.min(10, Math.min(box.width, box.height) / 4);
  const half = Math.min(14, Math.min(box.width, box.height) / 3);
  const anchor = calloutAnchor(box, tail);
  const at = (s: Side): number | null => (anchor?.side === s ? anchor.at : null);
  const p = new Path2D();
  let a: number | null;
  p.moveTo(minX + r, minY);
  // topo (esquerda → direita)
  if ((a = at("top")) !== null) { p.lineTo(a - half, minY); p.lineTo(tail.x, tail.y); p.lineTo(a + half, minY); }
  p.lineTo(maxX - r, minY);
  p.arcTo(maxX, minY, maxX, minY + r, r);
  // direita (cima → baixo)
  if ((a = at("right")) !== null) { p.lineTo(maxX, a - half); p.lineTo(tail.x, tail.y); p.lineTo(maxX, a + half); }
  p.lineTo(maxX, maxY - r);
  p.arcTo(maxX, maxY, maxX - r, maxY, r);
  // base (direita → esquerda)
  if ((a = at("bottom")) !== null) { p.lineTo(a + half, maxY); p.lineTo(tail.x, tail.y); p.lineTo(a - half, maxY); }
  p.lineTo(minX + r, maxY);
  p.arcTo(minX, maxY, minX, maxY - r, r);
  // esquerda (baixo → cima)
  if ((a = at("left")) !== null) { p.lineTo(minX, a + half); p.lineTo(tail.x, tail.y); p.lineTo(minX, a - half); }
  p.lineTo(minX, minY + r);
  p.arcTo(minX, minY, minX + r, minY, r);
  p.closePath();
  return p;
}
