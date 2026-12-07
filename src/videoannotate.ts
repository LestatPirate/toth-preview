// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Anotar sobre o vídeo. Em modo «Anotar» o editor de vídeo dá lugar ao editor de imagem sobre o fotograma atual, com
// todas as ferramentas; o desenho fica no pacote `anotacoes.capture` (uma captura normal, como no Mac) e cada
// anotação tem início e fim na linha de tempo. Ao voltar ao vídeo, cada anotação é pintada numa camada com
// transparência, que a pré-visualização desenha por cima do vídeo e que o lado Rust usa ao guardar o ficheiro.

import { invoke } from "@tauri-apps/api/core";
import { L } from "./i18n";
import { render, type RenderSource } from "./render";
import type { DocumentView, ItemView, Rect } from "./types";
import { unpack } from "./types";
import { type EditorView, type OverlayDrawing, overlayById, resumeVideoEditor, setOverlayDrawings, suspendVideoEditor, timecode } from "./videoeditor";

export interface AnnotateHost {
  openPath(path: string): Promise<void>;
  closeCapture(): void;
  loadCapture(path: string): Promise<RenderSource>;
  currentView(): DocumentView | null;
  /// O objeto selecionado no editor de imagem.
  primary(): string | null;
  /// Desloca objetos no editor de imagem.
  move(ids: string[], dx: number, dy: number): Promise<void>;
  showError(message: string): void;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

/// Margem à volta de cada objeto na sua camada, para a sombra e a espessura do traço caberem.
const MARGIN = 28;
/// Formas que dependem da imagem por baixo: no vídeo, a pixelização e o desfoque são refeitos a cada imagem; as
/// outras (reparos) não fazem sentido sobre vídeo e ficam de fora.
const VEILS = new Set(["blur", "gaussian"]);
const IGNORED = new Set(["patch", "clone", "erase", "fill"]);

let host: AnnotateHost;
/// A sessão de anotação em curso: o instante do vídeo e onde estava cada objeto ao entrar.
let session: { at: number; path: string; fps: number; entry: Map<string, Rect> } | null = null;

export function isAnnotating(): boolean {
  return session !== null;
}

/// O caminho do pacote das anotações que está aberto no editor de imagem.
export function annotationsPath(): string | null {
  return session?.path ?? null;
}

function boxOf(item: ItemView): Rect {
  return item.bounds;
}

/// Pinta cada anotação do pacote na sua camada e entrega-as à pré-visualização e ao lado Rust.
export async function refreshOverlayDrawings(view: EditorView): Promise<void> {
  await invoke("video_edit_layer", new Uint8Array(0)).catch(() => {});
  if (view.overlays.length === 0) {
    setOverlayDrawings([]);
    return;
  }
  let source: RenderSource;
  try {
    source = await host.loadCapture(view.annotations);
  } catch {
    setOverlayDrawings([]);
    return;
  }
  const doc = source.view;
  const width = Math.round(doc.document.canvasWidth);
  const height = Math.round(doc.document.canvasHeight);
  const empty = await createImageBitmap(new ImageData(1, 1));
  const drawings: OverlayDrawing[] = [];
  const known = new Set(view.overlays.map((o) => o.id));
  for (const item of doc.items) {
    const id = item.annotation.id.toUpperCase();
    if (!known.has(id)) continue;
    const { kind, data } = unpack(item.annotation.shape);
    if (IGNORED.has(kind)) continue;
    if (VEILS.has(kind)) {
      const box = data as { origin: { x: number; y: number }; width: number; height: number; radius?: number; intensity?: number };
      drawings.push({ id, veil: { x: box.origin.x, y: box.origin.y, width: box.width, height: box.height, amount: box.radius ?? box.intensity ?? 8, gaussian: kind === "gaussian" } });
      continue;
    }
    // o objeto sozinho, sobre fundo transparente, à escala 1
    const full = new OffscreenCanvas(width, height);
    const ctx = full.getContext("2d") as unknown as CanvasRenderingContext2D;
    const alone: DocumentView = {
      ...doc,
      area: { x: 0, y: 0, width, height },
      document: { ...doc.document, transparentBackground: true },
      items: [{ ...item, annotation: { ...item.annotation, visible: true } }],
    };
    render(ctx, { view: alone, base: empty, assets: source.assets }, 1);
    // só a parte da tela onde ele está (mais uma margem)
    const b = item.worldBounds;
    const x = Math.max(0, Math.floor(b.x - MARGIN));
    const y = Math.max(0, Math.floor(b.y - MARGIN));
    const w = Math.min(width, Math.ceil(b.x + b.width + MARGIN)) - x;
    const h = Math.min(height, Math.ceil(b.y + b.height + MARGIN)) - y;
    if (w <= 0 || h <= 0) continue;
    const pixels = ctx.getImageData(x, y, w, h);
    const part = new OffscreenCanvas(w, h);
    (part.getContext("2d") as unknown as CanvasRenderingContext2D).putImageData(pixels, 0, 0);
    drawings.push({ id, layer: { x, y, width: w, height: h, image: part } });
    try {
      await invoke("video_edit_layer", new Uint8Array(pixels.data.buffer), { headers: { id, x: String(x), y: String(y), width: String(w), height: String(h) } });
    } catch (err) {
      host.showError(String(err));
    }
  }
  setOverlayDrawings(drawings);
}

/// Entra no modo «Anotar» no instante `at` do vídeo. `select`: uma anotação a deixar marcada (não usado ainda).
export async function startAnnotating(view: EditorView, at: number): Promise<void> {
  if (session) return;
  let info: { path: string };
  try {
    info = await invoke<{ path: string }>("video_annotate_enter", { at });
  } catch (err) {
    host.showError(String(err));
    return;
  }
  suspendVideoEditor();
  await host.openPath(info.path);
  const entry = new Map<string, Rect>();
  for (const item of host.currentView()?.items ?? []) entry.set(item.annotation.id.toUpperCase(), boxOf(item));
  session = { at, path: info.path, fps: view.fps, entry };
  $("annotate-time").textContent = timecode(at, view.fps);
  $("annotate-bar").hidden = false;
}

/// Sai do modo «Anotar»: as anotações novas ganham tempos, e o vídeo volta com elas por cima.
export async function finishAnnotating(): Promise<void> {
  const current = session;
  if (!current) return;
  session = null;
  $("annotate-bar").hidden = true;
  host.closeCapture();
  let view: EditorView;
  try {
    view = await invoke<EditorView>("video_annotate_leave", { at: current.at });
  } catch (err) {
    host.showError(String(err));
    return;
  }
  await refreshOverlayDrawings(view);
  resumeVideoEditor(view);
}

/// «Seguir»: o sítio para onde o objeto marcado foi arrastado passa a ser onde ele deve estar neste instante; ele
/// volta ao sítio de partida e, no vídeo, desloca-se em linha reta do início ao fim da anotação.
async function follow(clear: boolean): Promise<void> {
  const current = session;
  const id = host.primary()?.toUpperCase();
  if (!current || !id) {
    host.showError(L("Marque primeiro a anotação que deve seguir."));
    return;
  }
  const overlay = overlayById(id);
  if (!overlay) {
    host.showError(L("Esta anotação é nova: volte ao vídeo, ponha a reprodução perto do fim dela e abra «Anotar» outra vez para a fazer seguir."));
    return;
  }
  if (clear) {
    resumeFollow(await invoke<EditorView>("video_edit", { op: { op: "setOverlayFollow", id } }).catch(() => null), L("Feito: a anotação deixa de seguir e fica parada."));
    return;
  }
  const length = overlay.end - overlay.start;
  const k = length > 1e-6 ? Math.max(0, Math.min(1, (current.at - overlay.start) / length)) : 1;
  if (k <= 0.01) {
    host.showError(L("Ponha a reprodução mais à frente (perto do fim da anotação) e arraste o elemento para onde deve estar nesse instante."));
    return;
  }
  const start = current.entry.get(id);
  const now = host.currentView()?.items.find((i) => i.annotation.id.toUpperCase() === id);
  if (!start || !now || (Math.abs(boxOf(now).x - start.x) < 0.5 && Math.abs(boxOf(now).y - start.y) < 0.5)) {
    host.showError(L("Primeiro arraste o elemento para onde deve estar no fim; depois carregue em «Seguir»."));
    return;
  }
  const moved = { x: boxOf(now).x - start.x, y: boxOf(now).y - start.y };
  // volta à posição de início: o movimento passa a ser o seguimento
  await host.move([now.annotation.id], -moved.x, -moved.y);
  resumeFollow(await invoke<EditorView>("video_edit", { op: { op: "setOverlayFollow", id, dx: moved.x / k, dy: moved.y / k } }).catch(() => null), L("Feito: no vídeo, a anotação desloca-se do início até aqui."));
}

function resumeFollow(view: EditorView | null, message: string): void {
  if (!view) return;
  // (o editor de vídeo continua escondido: só fica a saber dos tempos novos)
  resumeVideoEditor(view, true);
  const note = $("annotate-note");
  note.textContent = message;
  window.setTimeout(() => (note.textContent = ""), 4000);
}

export function initAnnotate(h: AnnotateHost): void {
  host = h;
  $("annotate-done").addEventListener("click", () => void finishAnnotating());
  $("annotate-follow").addEventListener("click", () => void follow(false));
  $("annotate-unfollow").addEventListener("click", () => void follow(true));
}
