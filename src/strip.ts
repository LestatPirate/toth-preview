// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// A faixa de capturas recentes, por baixo do editor: as 20 mais recentes (menos as ocultas), com a aberta marcada.
// Um clique abre; ao passar o rato aparecem «ocultar da faixa» e «mover para a Reciclagem». Segue `MainView.swift`.

import { invoke } from "@tauri-apps/api/core";
import { L } from "./i18n";
import { iconSvg, setIcon } from "./icons";
import { videoBadge, type LibraryItem, type MenuEntry } from "./library";

export interface StripHost {
  openPath(path: string): Promise<void>;
  currentPath(): string | null;
  closeCapture(): void;
  openLibrary(): void;
  showMenu(x: number, y: number, entries: (MenuEntry | null)[]): void;
  showError(message: string): void;
  /// Pergunta o nome novo e muda-o.
  rename(path: string): void;
}

/// Quantas capturas a faixa mostra.
export const STRIP_LIMIT = 20;

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let host: StripHost;
let items: LibraryItem[] = [];
let hidden = new Set<string>();
let visible = true;
const thumbs = new Map<string, string>();

const fileName = (path: string) => path.slice(Math.max(path.lastIndexOf("\\"), path.lastIndexOf("/")) + 1);

export function isHiddenFromStrip(path: string): boolean {
  return hidden.has(fileName(path));
}

/// Oculta a captura da faixa, ou volta a mostrá-la. Continua na biblioteca.
export async function setHiddenFromStrip(path: string, hide: boolean): Promise<void> {
  try {
    hidden = new Set(await invoke<string[]>("set_strip_hidden", { name: fileName(path), hidden: hide }));
  } catch (err) {
    host.showError(String(err));
  }
  render();
}

/// O que a faixa mostra: as mais recentes que não estão ocultas; a captura aberta entra à esquerda se for mais
/// antiga do que essas (a não ser que esteja oculta).
export function stripItems(all: LibraryItem[], hiddenNames: ReadonlySet<string>, current: string | null, limit = STRIP_LIMIT): LibraryItem[] {
  const shown = all.filter((i) => !hiddenNames.has(fileName(i.path)));
  const first = shown.slice(0, limit);
  const open = current ? shown.find((i) => i.path === current) : undefined;
  if (open && !first.includes(open)) first.unshift(open);
  return first;
}

async function loadThumb(img: HTMLImageElement, item: LibraryItem): Promise<void> {
  const key = `${item.path}|${item.modifiedMs}`;
  let url = thumbs.get(key);
  if (!url) {
    try {
      const raw = await invoke<ArrayBuffer | number[]>("library_preview", { path: item.path });
      const bytes = raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw);
      url = URL.createObjectURL(new Blob([bytes.buffer as ArrayBuffer], { type: "image/png" }));
      thumbs.set(key, url);
    } catch {
      return;
    }
  }
  img.src = url;
}

async function trash(item: LibraryItem): Promise<void> {
  try {
    if (await invoke<boolean>("library_trash", { path: item.path })) host.closeCapture();
  } catch (err) {
    host.showError(String(err));
  }
  await refreshStrip();
}

function chip(icon: "eyeOff" | "trash", title: string, run: () => void): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = `strip-chip ${icon === "trash" ? "right" : "left"}`;
  b.title = title;
  b.innerHTML = iconSvg(icon);
  b.addEventListener("click", (e) => {
    e.stopPropagation();
    run();
  });
  return b;
}

function cell(item: LibraryItem): HTMLElement {
  const el = document.createElement("div");
  el.className = "strip-cell";
  el.dataset.path = item.path;
  el.title = item.stem;
  if (host.currentPath() === item.path) el.classList.add("current");
  const img = document.createElement("img");
  img.alt = "";
  img.draggable = false;
  el.append(img);
  if (item.video) el.append(videoBadge(item));
  void loadThumb(img, item);
  el.append(
    chip("eyeOff", L("Ocultar da faixa (fica na biblioteca)"), () => void setHiddenFromStrip(item.path, true)),
    chip("trash", L("Mover para a Reciclagem"), () => void trash(item)),
  );
  el.addEventListener("click", () => void host.openPath(item.path));
  el.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    host.showMenu(e.clientX, e.clientY, [
      { label: L("Renomear…"), enabled: true, run: () => host.rename(item.path) },
      { label: L("Ocultar da faixa"), enabled: true, run: () => void setHiddenFromStrip(item.path, true) },
      { label: L("Mostrar no Explorador"), enabled: true, run: () => void invoke("library_reveal", { path: item.path }).catch((err) => host.showError(String(err))) },
      null,
      { label: L("Mover para a Reciclagem"), enabled: true, run: () => void trash(item) },
    ]);
  });
  return el;
}

function render(): void {
  const strip = $("strip");
  strip.hidden = !visible;
  const toggle = $("strip-toggle");
  toggle.dataset.label = L("Biblioteca");
  toggle.title = visible ? L("Ocultar a biblioteca") : L("Mostrar a biblioteca");
  setIcon(toggle, visible ? "chevronDown" : "chevronUp", true);
  if (!visible) return;
  const row = $("strip-items");
  row.replaceChildren(...stripItems(items, hidden, host.currentPath()).map(cell));
}

/// As capturas à vista na faixa (para o autoteste).
export function stripPaths(): string[] {
  return [...$("strip-items").querySelectorAll<HTMLElement>(".strip-cell")].map((c) => c.dataset.path ?? "");
}

/// Volta a ler a pasta das capturas e refaz a faixa (uma captura nova, uma apagada, uma miniatura atualizada).
export async function refreshStrip(): Promise<void> {
  try {
    items = (await invoke<{ items: LibraryItem[] }>("library_list")).items;
  } catch {
    items = [];
  }
  render();
}

/// Só a marca da captura aberta mudou (abriu-se outra).
export function markStripCurrent(): void {
  render();
}

export async function toggleStrip(): Promise<void> {
  visible = !visible;
  render();
  await invoke("set_strip_visible", { visible }).catch((err) => host.showError(String(err)));
  if (visible) await refreshStrip();
}

export async function initStrip(h: StripHost): Promise<void> {
  host = h;
  $("strip-toggle").addEventListener("click", () => void toggleStrip());
  $("strip-library").addEventListener("click", () => host.openLibrary());
  try {
    const state = await invoke<{ visible: boolean; hidden: string[] }>("strip_state");
    visible = state.visible;
    hidden = new Set(state.hidden);
  } catch {
    // (sem o núcleo, fica o que está por omissão)
  }
  await refreshStrip();
}
