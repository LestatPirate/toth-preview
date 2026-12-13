// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Biblioteca: grelha com a miniatura atual de cada captura (com as anotações). Clicar abre no editor.
// Pesquisa por nome, texto das anotações e texto reconhecido na imagem; filtro por data.

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open } from "@tauri-apps/plugin-dialog";
import { L, locale } from "./i18n";
import { iconSvg } from "./icons";
import { durationText } from "./player";
import { isHiddenFromStrip, setHiddenFromStrip } from "./strip";

export interface LibraryItem {
  path: string;
  stem: string;
  title: string | null;
  annotationText: string;
  recognizedText: string | null;
  nameDateMs: number | null;
  modifiedMs: number;
  folderCapture: boolean;
  /// É um vídeo (um pacote `.tothvideo`).
  video: boolean;
  seconds: number | null;
}

/// A marca que distingue um vídeo nas miniaturas: um triângulo e, se for conhecida, a duração.
export function videoBadge(item: LibraryItem): HTMLElement {
  const badge = document.createElement("span");
  badge.className = "video-badge";
  badge.dataset.noL = "";
  badge.innerHTML = iconSvg("play");
  if (item.seconds !== null) badge.append(durationText(item.seconds));
  return badge;
}

interface LibraryView {
  folder: string;
  items: LibraryItem[];
  shortcut: string;
  pending: number;
}

interface Indexed {
  path: string;
  text: string | null;
  pending: number;
  problem: string | null;
}

export type DateFilter = "all" | "today" | "week" | "month" | "year";
export type KindFilter = "all" | "grouped" | "images" | "videos";
export type SortOrder = "newest" | "oldest" | "name" | "name-desc";

/// O que se escolheu nos filtros fica guardado para a próxima vez que a biblioteca abrir.
const PREFS_KEY = "toth.library-view";

/// A data de um item: a do nome (a da captura), ou a do ficheiro.
function dateOf(item: LibraryItem): number {
  return item.nameDateMs ?? item.modifiedMs;
}

/// Os itens pela ordem escolhida. Por nome, a comparação ignora maiúsculas e acentos e trata os números como
/// números («Captura 2» antes de «Captura 10»); com nomes iguais, a mais recente primeiro.
export function sortItems(items: LibraryItem[], order: SortOrder): LibraryItem[] {
  const names = new Intl.Collator("pt", { sensitivity: "base", numeric: true });
  const out = [...items];
  if (order === "newest") out.sort((a, b) => dateOf(b) - dateOf(a));
  else if (order === "oldest") out.sort((a, b) => dateOf(a) - dateOf(b));
  else {
    const sign = order === "name" ? 1 : -1;
    out.sort((a, b) => sign * names.compare(titleOf(a), titleOf(b)) || dateOf(b) - dateOf(a));
  }
  return out;
}

/// Só as imagens, só os vídeos, ou tudo.
export function kindMatches(item: LibraryItem, kind: KindFilter): boolean {
  return kind === "images" ? !item.video : kind === "videos" ? item.video : true;
}

export interface MenuEntry {
  label: string;
  hint?: string;
  enabled: boolean;
  run: () => void;
}

export interface LibraryHost {
  openPath(path: string): Promise<void>;
  currentPath(): string | null;
  /// A captura aberta foi para a Reciclagem: o editor fica vazio.
  closeCapture(): void;
  showError(message: string): void;
  showMenu(x: number, y: number, entries: (MenuEntry | null)[]): void;
  /// Pergunta o nome novo e muda-o.
  rename(path: string): void;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let host: LibraryHost;
let view: LibraryView | null = null;
/// Miniaturas já pedidas: caminho + data de alteração → URL da imagem.
const thumbs = new Map<string, string>();
let observer: IntersectionObserver | null = null;

/// Texto sem acentos nem maiúsculas, para comparar.
export function fold(text: string): string {
  return text.normalize("NFD").replace(/[̀-ͯ]/g, "").toLowerCase();
}

/// Nome a mostrar: o dado pelo utilizador, ou a data da captura por extenso, ou o nome do ficheiro.
export function titleOf(item: LibraryItem): string {
  if (item.title) return item.title;
  if (item.nameDateMs === null) return item.stem;
  return new Intl.DateTimeFormat(locale(), { dateStyle: "medium", timeStyle: "medium" }).format(new Date(item.nameDateMs));
}

export function dateMatches(filter: DateFilter, date: Date, now: Date): boolean {
  const day = 24 * 3600 * 1000;
  switch (filter) {
    case "all":
      return true;
    case "today":
      return date.toDateString() === now.toDateString();
    case "week":
      return date.getTime() >= now.getTime() - 7 * day;
    case "month":
      return date.getTime() >= now.getTime() - 30 * day;
    case "year":
      return date.getFullYear() === now.getFullYear();
  }
}

/// As capturas que batem com o texto (todas as palavras, em qualquer dos campos) e com a data.
export function filterItems(items: LibraryItem[], query: string, date: DateFilter, now = new Date()): LibraryItem[] {
  const words = query.split(" ").map(fold).filter((w) => w.length > 0);
  return items.filter((item) => {
    if (date !== "all" && !dateMatches(date, new Date(item.nameDateMs ?? item.modifiedMs), now)) return false;
    if (words.length === 0) return true;
    const hay = fold([titleOf(item), item.stem, item.annotationText, item.recognizedText ?? ""].join("\n"));
    return words.every((w) => hay.includes(w));
  });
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

function cell(item: LibraryItem): HTMLElement {
  const el = document.createElement("div");
  el.className = "library-cell";
  el.dataset.path = item.path;
  el.title = `${item.stem}.${item.video ? "tothvideo" : "capture"}`;
  if (host.currentPath() === item.path) el.classList.add("current");

  const frame = document.createElement("div");
  frame.className = "thumb";
  const img = document.createElement("img");
  img.alt = "";
  img.draggable = false;
  frame.append(img);
  if (item.video) frame.append(videoBadge(item));
  observer?.observe(frame);
  (frame as HTMLElement & { load?: () => void }).load = () => void loadThumb(img, item);

  const name = document.createElement("div");
  name.className = "cell-title";
  name.textContent = titleOf(item);
  el.append(frame, name);
  if (item.folderCapture) {
    const old = document.createElement("div");
    old.className = "cell-note";
    old.textContent = L("formato antigo (pasta)");
    el.append(old);
  }

  el.addEventListener("click", () => void openItem(item));
  el.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    host.showMenu(e.clientX, e.clientY, [
      { label: L("Abrir"), enabled: true, run: () => void openItem(item) },
      { label: L("Renomear…"), enabled: true, run: () => host.rename(item.path) },
      isHiddenFromStrip(item.path)
        ? { label: L("Mostrar na faixa de baixo"), enabled: true, run: () => void setHiddenFromStrip(item.path, false) }
        : { label: L("Ocultar da faixa de baixo"), enabled: true, run: () => void setHiddenFromStrip(item.path, true) },
      { label: L("Mostrar no Explorador"), enabled: true, run: () => void invoke("library_reveal", { path: item.path }).catch((err) => host.showError(String(err))) },
      null,
      { label: L("Mover para a Reciclagem"), enabled: true, run: () => void trashItem(item) },
    ]);
  });
  return el;
}

async function openItem(item: LibraryItem): Promise<void> {
  await host.openPath(item.path);
  closeLibrary();
}

async function trashItem(item: LibraryItem): Promise<void> {
  try {
    const wasOpen = await invoke<boolean>("library_trash", { path: item.path });
    if (wasOpen) host.closeCapture();
  } catch (err) {
    host.showError(String(err));
  }
  await reload();
}

function render(): void {
  if (!view) return;
  const grid = $("library-grid");
  const emptyBox = $("library-empty");
  const query = $<HTMLInputElement>("library-search").value;
  const date = $<HTMLSelectElement>("library-date").value as DateFilter;
  $("library-count").textContent = String(view.items.length);
  $("library-clear").hidden = query.length === 0;
  showPending();
  observer?.disconnect();
  observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        if (!entry.isIntersecting) continue;
        (entry.target as HTMLElement & { load?: () => void }).load?.();
        observer?.unobserve(entry.target);
      }
    },
    { root: grid, rootMargin: "200px" },
  );
  grid.replaceChildren();
  const kind = $<HTMLSelectElement>("library-kind").value as KindFilter;
  const order = $<HTMLSelectElement>("library-sort").value as SortOrder;
  const shown = sortItems(filterItems(view.items, query, date).filter((item) => kindMatches(item, kind)), order);
  if (view.items.length === 0) {
    emptyBox.replaceChildren(heading(L("Ainda não há capturas")), note(L("Tire uma com %@ ou importe uma imagem.", view.shortcut)));
  } else if (shown.length === 0) {
    emptyBox.replaceChildren(heading(L("Nenhuma captura bate com a pesquisa")));
    if (view.pending > 0) emptyBox.append(note(L("O texto das imagens ainda está a ser reconhecido.")));
  }
  emptyBox.hidden = shown.length > 0;
  grid.hidden = shown.length === 0;
  if (kind !== "grouped") {
    for (const item of shown) grid.append(cell(item));
    return;
  }
  // separados: primeiro as imagens, depois os vídeos, cada grupo com o seu título e quantos tem
  for (const [video, title] of [[false, L("Imagens")], [true, L("Vídeos")]] as const) {
    const group = shown.filter((item) => item.video === video);
    if (group.length === 0) continue;
    const header = document.createElement("h3");
    header.className = "library-group";
    header.textContent = `${title} · ${group.length}`;
    grid.append(header);
    for (const item of group) grid.append(cell(item));
  }
}

/// O tamanho das miniaturas: a largura de cada uma, em píxeis. No máximo, uma por linha (a largura da grelha).
function applySize(): void {
  const grid = $("library-grid");
  const slider = $<HTMLInputElement>("library-size");
  const room = Math.max(160, grid.clientWidth - 32 - 12);
  slider.max = String(Math.round(room));
  const size = Math.min(Number(slider.value), room);
  grid.style.setProperty("--thumb", `${size}px`);
}

/// Guarda o que está escolhido nos filtros.
function saveView(): void {
  const keep = {
    kind: $<HTMLSelectElement>("library-kind").value,
    sort: $<HTMLSelectElement>("library-sort").value,
    size: $<HTMLInputElement>("library-size").value,
  };
  localStorage.setItem(PREFS_KEY, JSON.stringify(keep));
}

/// Repõe o que estava escolhido da última vez.
function restoreView(): void {
  try {
    const kept = JSON.parse(localStorage.getItem(PREFS_KEY) ?? "{}") as { kind?: string; sort?: string; size?: string };
    if (kept.kind) $<HTMLSelectElement>("library-kind").value = kept.kind;
    if (kept.sort) $<HTMLSelectElement>("library-sort").value = kept.sort;
    if (kept.size) $<HTMLInputElement>("library-size").value = kept.size;
  } catch {
    // (preferências estragadas: ficam as de omissão)
  }
}

function showPending(): void {
  const el = $("library-pending");
  el.hidden = !view || view.pending === 0;
  if (view && view.pending > 0) el.textContent = L("A reconhecer o texto de %d capturas…", view.pending);
}

/// O núcleo acabou de reconhecer o texto de uma captura: passa a contar para a pesquisa.
/// O texto já reconhecido nesta sessão, por captura. Uma listagem pedida antes de o texto ficar gravado chega sem
/// ele: assim não se perde o que entretanto foi reconhecido.
const recognized = new Map<string, string>();

/// Junta à listagem o texto que já se conhece e conta as capturas que ainda esperam por reconhecimento.
function applyRecognized(): void {
  if (!view) return;
  for (const item of view.items) {
    if (item.recognizedText === null && recognized.has(item.path)) item.recognizedText = recognized.get(item.path)!;
  }
  view.pending = Math.min(view.pending, view.items.filter((i) => i.recognizedText === null).length);
}

function onIndexed(e: Indexed): void {
  if (e.text !== null) recognized.set(e.path, e.text);
  if (!view) return;
  view.pending = e.pending;
  applyRecognized();
  if (!libraryIsOpen()) return;
  // com uma pesquisa escrita, o resultado pode mudar; sem ela, só o aviso
  if ($<HTMLInputElement>("library-search").value.trim().length > 0) render();
  else showPending();
}

/// O texto reconhecido na imagem desta captura, se já o há (para o autoteste).
export function recognizedTextOf(path: string): string | null {
  return view?.items.find((i) => i.path === path)?.recognizedText ?? null;
}

/// Capturas à espera de reconhecimento de texto (para o autoteste).
export function pendingText(): number {
  return view?.pending ?? 0;
}

function heading(text: string): HTMLElement {
  const el = document.createElement("h3");
  el.textContent = text;
  return el;
}

function note(text: string): HTMLElement {
  const el = document.createElement("p");
  el.className = "muted";
  el.textContent = text;
  return el;
}

async function reload(): Promise<void> {
  try {
    view = await invoke<LibraryView>("library_list");
  } catch (err) {
    host.showError(String(err));
    return;
  }
  applyRecognized();
  render();
}

async function importImages(): Promise<void> {
  const picked = await open({ multiple: true, filters: [{ name: "Imagens", extensions: ["png", "jpg", "jpeg", "bmp", "gif", "webp"] }] });
  const paths = Array.isArray(picked) ? picked : typeof picked === "string" ? [picked] : [];
  if (paths.length === 0) return;
  try {
    const created = await invoke<string[]>("import_images", { paths });
    if (created.length === 1) {
      await host.openPath(created[0]);
      closeLibrary();
      return;
    }
  } catch (err) {
    host.showError(`Não foi possível importar: ${String(err)}`);
  }
  await reload();
}

export function libraryIsOpen(): boolean {
  return !$("library").hidden;
}

export async function openLibrary(): Promise<void> {
  $("library").hidden = false;
  applySize();
  await reload();
  $<HTMLInputElement>("library-search").focus();
}

export function closeLibrary(): void {
  $("library").hidden = true;
}

/// Os caminhos das capturas à vista na grelha (para o autoteste).
export function shownPaths(): string[] {
  return [...$("library-grid").querySelectorAll<HTMLElement>(".library-cell")].map((c) => c.dataset.path ?? "");
}

export function initLibrary(h: LibraryHost): void {
  host = h;
  void listen<Indexed>("library-indexed", (e) => onIndexed(e.payload));
  $("library-close").addEventListener("click", closeLibrary);
  $("library-import").addEventListener("click", () => void importImages());
  $("library-search").addEventListener("input", render);
  $("library-date").addEventListener("change", render);
  restoreView();
  for (const id of ["library-kind", "library-sort"]) {
    $(id).addEventListener("change", () => {
      saveView();
      render();
    });
  }
  $("library-size").addEventListener("input", () => {
    applySize();
    saveView();
  });
  // (a grelha muda de largura com a janela: o máximo do tamanho acompanha)
  new ResizeObserver(() => {
    if (libraryIsOpen()) applySize();
  }).observe($("library-grid"));
  $("library-clear").addEventListener("click", () => {
    $<HTMLInputElement>("library-search").value = "";
    render();
  });
}
