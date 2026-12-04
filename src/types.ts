// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Tipos do documento, tal como o núcleo (Rust) os entrega. A geometria calcula-se no núcleo.

export interface Point {
  x: number;
  y: number;
}

export interface Rect {
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface TextFormat {
  fontName?: string;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  align: "left" | "center" | "right";
  vAlign: "top" | "middle" | "bottom";
  list: "none" | "bullet" | "numbered";
  colorHex?: string;
  size?: number;
}

export interface Style {
  colorHex: string;
  lineWidth: number;
  lineVisible: boolean;
  shadow: boolean;
  fillHex?: string;
  opacity: number;
  text: TextFormat;
  stepFormat: string;
}

interface Box {
  origin: Point;
  width: number;
  height: number;
}

interface ShapeData {
  arrow: { from: Point; to: Point };
  line: { from: Point; to: Point };
  zigzag: { from: Point; to: Point };
  curve: { from: Point; to: Point; control: Point };
  curvedArrow: { from: Point; to: Point; control: Point };
  rect: Box;
  ellipse: Box;
  highlight: Box;
  text: { origin: Point; string: string; fontSize: number };
  textBox: Box & { string: string; fontSize: number };
  callout: Box & { tail: Point; string: string; fontSize: number };
  step: { center: Point; number: number; radius?: number };
  blur: Box & { radius: number };
  gaussian: Box & { intensity: number };
  image: Box & { asset: string };
  stamp: Box & { symbol: string };
  patch: Box & { mask?: string };
  erase: Box & { mask?: string };
  fill: Box & { mask?: string };
  clone: Box & { source: Point };
}

export type ShapeKind = keyof ShapeData;

/// No JSON a forma é um objeto com uma só chave: `{ "arrow": { … } }`.
export type Shape = { [K in ShapeKind]: { [P in K]: ShapeData[K] } }[ShapeKind];

/// A forma separada em tipo e dados.
export type Unpacked = { [K in ShapeKind]: { kind: K; data: ShapeData[K] } }[ShapeKind];

export function unpack(shape: Shape): Unpacked {
  const kind = Object.keys(shape)[0] as ShapeKind;
  return { kind, data: (shape as Record<string, unknown>)[kind] } as Unpacked;
}

export interface Annotation {
  id: string;
  z: number;
  visible: boolean;
  shape: Shape;
  style: Style;
  caption: string;
  rotation: number;
  group?: string;
}

export interface CaptureDocument {
  formatVersion: number;
  canvasWidth: number;
  canvasHeight: number;
  backgroundHex: string;
  transparentBackground: boolean;
  autoExpand: boolean;
  imageCrop?: unknown;
  title?: string;
}

export interface ItemView {
  annotation: Annotation;
  kindName: string;
  bounds: Rect;
  bodyBounds: Rect;
  worldBounds: Rect;
  rotationCenter: Point;
  stepLabel?: string | null;
  cloneSource?: Rect | null;
  /// Alças no documento (já rodadas), pela ordem do núcleo.
  handles: Point[];
  /// Área onde o texto do objeto é desenhado e editado (só nos objetos com caixa de texto).
  textArea?: Rect | null;
  /// Texto editável no objeto (vazio ≠ não suportado).
  editableString?: string | null;
  /// Tamanho da letra em vigor.
  fontSize?: number | null;
}

/// O estado do editor depois de uma operação.
export interface EditorView {
  view: DocumentView;
  canUndo: boolean;
  canRedo: boolean;
  undoDepth: number;
  created: string | null;
  /// Todos os objetos criados (colar e duplicar criam vários).
  createdAll: string[];
}

/// Uma edição pedida ao núcleo (um passo de desfazer).
export type EditOp =
  | { op: "add"; shape: Shape; style: Style }
  | { op: "addStep"; center: Point; radius: number | null; style: Style }
  | { op: "move"; ids: string[]; dx: number; dy: number }
  | { op: "moveHandle"; id: string; index: number; point: Point; keepAspect: boolean }
  | { op: "remove"; ids: string[] }
  | { op: "setVisible"; id: string; visible: boolean }
  | { op: "bringToFront"; id: string }
  | { op: "sendToBack"; id: string }
  | { op: "setStyle"; ids: string[]; style: Style }
  | { op: "setText"; id: string; string: string; bodyHeight: number | null }
  | { op: "setFontSize"; ids: string[]; size: number }
  | { op: "setRotation"; ids: string[]; degrees: number }
  | { op: "rotateBy"; ids: string[]; degrees: number }
  | { op: "insertCopies"; annotations: Annotation[]; dx: number; dy: number }
  | { op: "addMany"; items: { shape: Shape; style: Style }[]; group: boolean }
  | { op: "setShape"; id: string; shape: Shape }
  | { op: "group"; ids: string[] }
  | { op: "ungroup"; ids: string[] }
  | { op: "scaleAround"; ids: string[]; k: number; center: Point }
  | { op: "rotateAround"; ids: string[]; degrees: number; center: Point }
  | { op: "align"; ids: string[]; edge: AlignEdge }
  | { op: "distribute"; ids: string[]; horizontal: boolean }
  | { op: "setCurved"; ids: string[]; on: boolean }
  | { op: "setStepNumber"; id: string; number: number }
  | { op: "setStepRadius"; ids: string[]; radius: number }
  | { op: "setNextStep"; number: number | null }
  | { op: "setArea"; rect: Rect }
  | { op: "resetArea" }
  | { op: "fitArea" }
  | { op: "setAutoExpand"; on: boolean }
  | { op: "setBackground"; hex: string }
  | { op: "setTransparentBackground"; on: boolean }
  | { op: "setImageFrame"; rect: Rect; rotation: number }
  | { op: "resetImage" }
  | { op: "confirmCanvas" };

export type AlignEdge = "left" | "center" | "right" | "top" | "middle" | "bottom";

export function defaultStyle(): Style {
  return {
    colorHex: "#FF3B30",
    lineWidth: 4,
    lineVisible: true,
    shadow: false,
    opacity: 1,
    text: { bold: false, italic: false, underline: false, align: "left", vAlign: "top", list: "none" },
    stepFormat: "arabic",
  };
}

export interface DocumentView {
  path: string;
  name: string;
  document: CaptureDocument;
  area: Rect;
  imagePlacement: Rect;
  fullImagePlacement: Rect;
  imageRect: Rect;
  imageRotation: number;
  naturalImage: Rect;
  hasWorkArea: boolean;
  hasImageFrame: boolean;
  upcomingStep: number;
  items: ItemView[];
}
