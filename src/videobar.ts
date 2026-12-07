// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// O vídeo aberto no Toth: a imagem em cima e, por baixo, uma só linha com tudo. Reproduzir, andar imagem a imagem,
// a barra do tempo com o cursor e as duas alças (verde: início; vermelha: fim) que marcam um trecho, cortar esse
// trecho (fica uma marca amarela no sítio), desfazer, velocidade e volume para rever, e guardar: a imagem atual
// como captura, um GIF, ou um vídeo novo.
//
// Os cortes são os da linha de tempo do editor (`video_edit`): ficam guardados no pacote e nunca alteram o vídeo
// original. Aqui o vídeo toca-se saltando por cima do que foi cortado.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { save } from "@tauri-apps/plugin-dialog";
import { L } from "./i18n";
import { setIcon } from "./icons";

interface Clip {
  media: number;
  sourceStart: number;
  sourceEnd: number;
  at: number;
  length: number;
  rate: number;
}

interface Lane {
  track: string;
  clips: Clip[];
}

/// O que `video_edit_open` e `video_edit` devolvem (só o que esta barra usa).
interface VideoState {
  path: string;
  media: string;
  stem: string;
  fps: number;
  sourceSeconds: number;
  duration: number;
  lanes: Lane[];
  canUndo: boolean;
  canRedo: boolean;
}

export interface VideoBarHost {
  showError(message: string): void;
  /// A biblioteca mudou (há um vídeo ou uma captura nova): a faixa de baixo deve atualizar-se.
  libraryChanged(): void;
  /// Abre outra coisa da biblioteca (a captura feita de uma imagem do vídeo, ou o vídeo novo).
  openPath(path: string): Promise<void>;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

/// As velocidades para rever o vídeo (não mudam o que se guarda).
const REVIEW_RATES = [0.5, 1, 1.5, 2];
/// O trecho mais curto que se pode marcar, em segundos.
const MIN_SPAN = 0.1;

let host: VideoBarHost;
let view: VideoState | null = null;
/// A posição de reprodução, na linha de tempo (já sem o que foi cortado).
let time = 0;
/// O trecho marcado pelas alças.
let start = 0;
let end = 0;
let playing = false;
let reviewRate = 1;
let busy = false;
/// O clipe que está a tocar (índice na linha do vídeo).
let playingClip = 0;

function video(): HTMLVideoElement {
  return $<HTMLVideoElement>("vb-video");
}

/// Os blocos do vídeo, por ordem: cada corte parte o vídeo em mais um.
function clips(): Clip[] {
  const lane = view?.lanes.find((l) => l.track === "video");
  return lane ? [...lane.clips].sort((a, b) => a.at - b.at) : [];
}

/// O índice do bloco que está no instante `t` da linha de tempo (o último, no fim do vídeo).
export function clipIndexAt(list: Clip[], t: number): number {
  for (let i = 0; i < list.length; i++) {
    if (t < list[i].at + list[i].length - 1e-6) return t >= list[i].at - 1e-6 ? i : Math.max(0, i - 1);
  }
  return list.length - 1;
}

/// O instante do ficheiro que corresponde ao instante `t` da linha de tempo, dentro de um bloco.
function sourceTime(clip: Clip, t: number): number {
  return Math.min(clip.sourceEnd, Math.max(clip.sourceStart, clip.sourceStart + (t - clip.at) * clip.rate));
}

/// Onde ficaram os cortes, na linha de tempo: as junções entre blocos que não se seguem no ficheiro, e as pontas
/// do vídeo se lhes falta o princípio ou o fim.
export function cutMarks(list: Clip[], sourceSeconds: number): number[] {
  const marks: number[] = [];
  if (list.length === 0) return marks;
  if (list[0].media === 0 && list[0].sourceStart > 0.02) marks.push(list[0].at);
  for (let i = 1; i < list.length; i++) {
    const [before, after] = [list[i - 1], list[i]];
    if (before.media !== after.media || Math.abs(after.sourceStart - before.sourceEnd) > 0.02) marks.push(after.at);
  }
  const last = list[list.length - 1];
  if (last.media === 0 && last.sourceEnd < sourceSeconds - 0.05) marks.push(last.at + last.length);
  return marks;
}

/// O tempo por extenso curto, com décimas: `0:07,4`, `12:34,0`.
export function clock(seconds: number): string {
  const tenths = Math.max(0, Math.round(seconds * 10));
  const s = Math.floor(tenths / 10);
  return `${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")},${tenths % 10}`;
}

function hasSelection(): boolean {
  return !!view && (start > 0.005 || end < view.duration - 0.005);
}

/// O trecho marcado, ou `null` se as alças estão nas pontas (vale o vídeo todo).
function range(): { start: number; end: number } | null {
  return hasSelection() ? { start, end } : null;
}

// ---- Desenhar a linha

function percent(t: number): string {
  return `${view && view.duration > 0 ? (100 * t) / view.duration : 0}%`;
}

function refresh(): void {
  if (!view) return;
  $("vb-time").textContent = clock(time);
  $("vb-duration").textContent = clock(view.duration);
  $("vb-head").style.left = percent(time);
  $("vb-played").style.width = percent(time);
  $("vb-start").style.left = percent(start);
  $("vb-end").style.left = percent(end);
  const selected = $("vb-range");
  selected.hidden = !hasSelection();
  selected.style.left = percent(start);
  selected.style.width = percent(end - start);
  const whole = !hasSelection() || end - start >= view.duration - 0.005;
  $<HTMLButtonElement>("vb-cut").disabled = busy || whole;
  $<HTMLButtonElement>("vb-undo").disabled = busy || !view.canUndo;
  $<HTMLButtonElement>("vb-redo").disabled = busy || !view.canRedo;
  setIcon($("vb-play"), playing ? "pause" : "play");
  $("vb-play").title = playing ? L("Pausar (Espaço)") : L("Reproduzir (Espaço)");
  const muted = video().muted || video().volume === 0;
  setIcon($("vb-mute"), muted ? "speakerOff" : "speaker");
  $("vb-mute").title = muted ? L("Som desligado: clique para ligar") : L("Som ligado: clique para desligar");
}

function drawMarks(): void {
  const box = $("vb-marks");
  box.replaceChildren();
  if (!view) return;
  for (const at of cutMarks(clips(), view.sourceSeconds)) {
    const mark = document.createElement("div");
    mark.className = "vb-mark";
    mark.style.left = percent(at);
    box.append(mark);
  }
}

// ---- Tempo e reprodução

/// Põe a posição de reprodução em `t` e mostra essa imagem.
function setTime(t: number): void {
  if (!view) return;
  time = Math.min(view.duration, Math.max(0, t));
  const list = clips();
  if (list.length > 0) {
    playingClip = clipIndexAt(list, time);
    const clip = list[playingClip];
    const target = sourceTime(clip, time);
    if (clip.media === 0 && Math.abs(video().currentTime - target) > 0.001) video().currentTime = target;
  }
  refresh();
}

function play(on: boolean): void {
  if (!view || on === playing) return;
  if (on) {
    // (no fim: recomeça do princípio)
    if (time >= view.duration - 0.05) setTime(0);
    const clip = clips()[playingClip];
    video().playbackRate = reviewRate * (clip?.rate ?? 1);
    playing = true;
    void video().play().catch(() => undefined);
    requestAnimationFrame(tick);
  } else {
    playing = false;
    video().pause();
  }
  refresh();
}

/// A cada imagem do ecrã: acompanha o vídeo e, ao chegar ao fim de um bloco, salta para o seguinte (é assim que o
/// que foi cortado não se vê).
function tick(): void {
  if (!playing || !view) return;
  const list = clips();
  const clip = list[playingClip];
  if (!clip) {
    play(false);
    return;
  }
  const at = video().currentTime;
  if (clip.media !== 0 || at >= clip.sourceEnd - 0.015 || video().ended) {
    const next = list[playingClip + 1];
    if (!next) {
      time = view.duration;
      play(false);
      return;
    }
    playingClip += 1;
    time = next.at;
    if (next.media === 0) {
      video().currentTime = next.sourceStart;
      video().playbackRate = reviewRate * next.rate;
      if (video().paused) void video().play().catch(() => undefined);
    }
  } else {
    time = Math.min(view.duration, clip.at + Math.max(0, at - clip.sourceStart) / clip.rate);
  }
  refresh();
  requestAnimationFrame(tick);
}

function step(frames: number): void {
  if (!view) return;
  play(false);
  setTime(time + frames / Math.max(1, view.fps));
}

// ---- Marcar e cortar

function resetSelection(): void {
  start = 0;
  end = view?.duration ?? 0;
}

function apply(next: VideoState, at: number): void {
  view = next;
  resetSelection();
  drawMarks();
  setTime(at);
}

async function send(op: Record<string, unknown>, at: number): Promise<void> {
  if (!view || busy) return;
  play(false);
  try {
    apply(await invoke<VideoState>("video_edit", { op }), at);
  } catch (err) {
    host.showError(String(err));
  }
}

async function cut(): Promise<void> {
  if (!view || !hasSelection() || end - start >= view.duration - 0.005) return;
  await send({ op: "remove", start, end, tracks: view.lanes.map((l) => l.track), ripple: true }, start);
}

/// O balão com o tempo, por cima da barra, no instante `t` (`null`: esconde-o).
function showBubble(t: number | null): void {
  const bubble = $("vb-bubble");
  bubble.hidden = t === null;
  if (t === null) return;
  bubble.textContent = clock(t);
  bubble.style.left = percent(t);
}

/// Ao passar o rato pela barra: um traço e o tempo desse sítio, para se saber onde se vai clicar.
function trackHover(e: PointerEvent): void {
  if (!view || busy || $("vb-track").classList.contains("dragging")) return;
  const t = timeAt(e.clientX);
  $("vb-ghost").hidden = false;
  $("vb-ghost").style.left = percent(t);
  showBubble(t);
}

function trackLeave(): void {
  if ($("vb-track").classList.contains("dragging")) return;
  $("vb-ghost").hidden = true;
  showBubble(null);
}

/// A posição na linha de tempo que corresponde a um ponto do ecrã sobre a barra.
function timeAt(clientX: number): number {
  const box = $("vb-rail").getBoundingClientRect();
  return view ? (Math.min(1, Math.max(0, (clientX - box.left) / Math.max(1, box.width))) * view.duration) : 0;
}

function trackPointerDown(e: PointerEvent): void {
  if (!view || busy || e.button !== 0) return;
  const target = e.target as HTMLElement;
  const handle = target.id === "vb-start" ? "start" : target.id === "vb-end" ? "end" : "head";
  const track = $("vb-track");
  track.setPointerCapture(e.pointerId);
  track.classList.add("dragging");
  $("vb-ghost").hidden = true;
  play(false);
  const move = (ev: PointerEvent) => {
    if (!view) return;
    const t = timeAt(ev.clientX);
    if (handle === "start") start = Math.min(t, end - MIN_SPAN);
    else if (handle === "end") end = Math.max(t, start + MIN_SPAN);
    start = Math.max(0, start);
    end = Math.min(view.duration, end);
    // (ao arrastar uma alça vê-se a imagem onde ela está)
    const shown = handle === "start" ? start : handle === "end" ? end : t;
    setTime(shown);
    showBubble(shown);
  };
  const up = () => {
    track.classList.remove("dragging");
    showBubble(null);
    track.removeEventListener("pointermove", move);
    track.removeEventListener("pointerup", up);
    track.removeEventListener("pointercancel", up);
  };
  track.addEventListener("pointermove", move);
  track.addEventListener("pointerup", up);
  track.addEventListener("pointercancel", up);
  move(e);
}

// ---- Guardar

function setBusy(on: boolean, label = ""): void {
  busy = on;
  $("vb-progress").hidden = !on;
  $("vb-progress-label").textContent = label;
  $<HTMLProgressElement>("vb-progress-bar").value = 0;
  refresh();
}

/// A imagem que está à vista passa a ser uma captura (abre-se no editor de imagem, para anotar e partilhar).
async function saveFrame(): Promise<void> {
  if (!view || busy) return;
  play(false);
  try {
    const path = await invoke<string>("video_edit_frame", { at: time });
    host.libraryChanged();
    closeVideoBar();
    await host.openPath(path);
  } catch (err) {
    host.showError(String(err));
  }
}

/// Guarda o trecho marcado (ou o vídeo todo, com os cortes): `mp4` cria um vídeo novo na biblioteca e abre-o; `gif`
/// e `file` (um MP4) vão para o ficheiro que se escolher.
async function saveAs(format: "mp4" | "gif" | "file"): Promise<void> {
  if (!view || busy) return;
  play(false);
  const part = range();
  let destination: string | null = null;
  if (format !== "mp4") {
    const extension = format === "gif" ? "gif" : "mp4";
    destination = await save({ defaultPath: `${view.stem}.${extension}`, filters: [{ name: format === "gif" ? L("GIF animado") : L("Vídeo"), extensions: [extension] }] });
    if (!destination) return;
  }
  setBusy(true, format === "gif" ? L("A guardar o GIF…") : L("A guardar o vídeo…"));
  try {
    const result = await invoke<{ path: string | null }>("video_edit_export", { format, destination, start: part?.start ?? null, end: part?.end ?? null });
    setBusy(false);
    if (result.path !== null && format === "mp4") {
      host.libraryChanged();
      await openVideoBar(result.path);
    }
  } catch (err) {
    setBusy(false);
    host.showError(String(err));
  }
}

// ---- Teclado

function keyDown(e: KeyboardEvent): void {
  if (!videoBarIsOpen() || !view) return;
  const target = e.target as HTMLElement | null;
  if (target && (target.tagName === "INPUT" || target.tagName === "TEXTAREA") && (target as HTMLInputElement).type !== "range") return;
  e.stopPropagation();
  if (busy) {
    e.preventDefault();
    return;
  }
  const key = e.key.toLowerCase();
  const ctrl = e.ctrlKey || e.metaKey;
  let handled = true;
  if (key === " ") play(!playing);
  else if (key === "escape") {
    if (hasSelection()) {
      resetSelection();
      refresh();
    } else closeVideoBar();
  } else if (ctrl && key === "z") void send({ op: e.shiftKey ? "redo" : "undo" }, time);
  else if (ctrl && key === "y") void send({ op: "redo" }, time);
  else if (key === "delete" || key === "backspace") void cut();
  else if (key === "i") {
    start = Math.min(time, end - MIN_SPAN);
    refresh();
  } else if (key === "o") {
    end = Math.max(time, start + MIN_SPAN);
    refresh();
  } else if (key === "arrowleft") step(e.shiftKey ? -view.fps : -1);
  else if (key === "arrowright") step(e.shiftKey ? view.fps : 1);
  else if (key === "home") setTime(0);
  else if (key === "end") setTime(view.duration);
  else handled = false;
  if (handled) e.preventDefault();
}

// ---- Abrir e fechar

export function videoBarIsOpen(): boolean {
  return !$("vbar").hidden;
}

/// O vídeo aberto (o caminho do pacote).
export function videoBarPath(): string | null {
  return videoBarIsOpen() ? (view?.path ?? null) : null;
}

export function closeVideoBar(): void {
  if (busy || !videoBarIsOpen()) return;
  play(false);
  video().removeAttribute("src");
  video().load();
  view = null;
  $("vbar").hidden = true;
  $("vb-speed-menu").hidden = true;
  void invoke("video_edit_close");
}

/// Abre um vídeo da biblioteca. Devolve `false` se este sistema não lê vídeo (quem chamou abre o leitor simples).
export async function openVideoBar(path: string): Promise<boolean> {
  let next: VideoState;
  try {
    next = await invoke<VideoState>("video_edit_open", { path });
  } catch (err) {
    if (String(err) === "sem-editor") return false;
    host.showError(`${L("Não foi possível abrir o vídeo")}: ${String(err)}`);
    return true;
  }
  play(false);
  setBusy(false);
  $("vbar").hidden = false;
  video().src = convertFileSrc(next.media);
  apply(next, 0);
  return true;
}

function setReviewRate(rate: number): void {
  reviewRate = rate;
  const clip = clips()[playingClip];
  video().playbackRate = rate * (clip?.rate ?? 1);
  for (const item of $("vb-speed-menu").querySelectorAll<HTMLButtonElement>("button")) item.setAttribute("aria-pressed", String(Number(item.dataset.rate) === rate));
  $("vb-speed-menu").hidden = true;
  $("vb-speed").textContent = `${String(rate).replace(".", ",")}×`;
}

export function initVideoBar(h: VideoBarHost): void {
  host = h;
  const on = (id: string, run: () => void) => $(id).addEventListener("click", run);
  on("vb-play", () => play(!playing));
  on("vb-prev", () => step(-1));
  on("vb-next", () => step(1));
  on("vb-cut", () => void cut());
  on("vb-undo", () => void send({ op: "undo" }, time));
  on("vb-redo", () => void send({ op: "redo" }, time));
  on("vb-frame", () => void saveFrame());
  on("vb-gif", () => void saveAs("gif"));
  on("vb-clip", () => void saveAs("mp4"));
  on("vb-file", () => void saveAs("file"));
  on("vb-close", closeVideoBar);
  on("vb-reveal", () => {
    if (view) void invoke("library_reveal", { path: view.path }).catch((err) => host.showError(String(err)));
  });
  on("vb-progress-cancel", () => void invoke("video_edit_export_cancel"));
  on("vb-mute", () => {
    const v = video();
    if (v.muted || v.volume === 0) {
      v.muted = false;
      if (v.volume === 0) v.volume = 1;
    } else v.muted = true;
    $<HTMLInputElement>("vb-volume").value = String(v.muted ? 0 : v.volume);
    refresh();
  });
  $<HTMLInputElement>("vb-volume").addEventListener("input", (e) => {
    const value = Number((e.target as HTMLInputElement).value);
    video().volume = value;
    video().muted = value === 0;
    refresh();
  });
  on("vb-speed", () => {
    $("vb-speed-menu").hidden = !$("vb-speed-menu").hidden;
  });
  for (const rate of [...REVIEW_RATES].reverse()) {
    const item = document.createElement("button");
    item.type = "button";
    item.dataset.noL = "";
    item.dataset.rate = String(rate);
    item.textContent = `${String(rate).replace(".", ",")}×`;
    item.setAttribute("aria-pressed", String(rate === 1));
    item.addEventListener("click", () => setReviewRate(rate));
    $("vb-speed-menu").append(item);
  }
  $("vb-track").addEventListener("pointerdown", trackPointerDown);
  $("vb-track").addEventListener("pointermove", trackHover);
  $("vb-track").addEventListener("pointerleave", trackLeave);
  $("vb-stage").addEventListener("click", () => play(!playing));
  window.addEventListener("keydown", keyDown, true);
  document.addEventListener("pointerdown", (e) => {
    if (!(e.target as HTMLElement).closest("#vb-speed, #vb-speed-menu")) $("vb-speed-menu").hidden = true;
  });
  video().addEventListener("error", () => {
    if (view) host.showError(L("Este vídeo não pôde ser reproduzido."));
  });
  void listen<number>("video-export-progress", (e) => {
    $<HTMLProgressElement>("vb-progress-bar").value = e.payload;
  });
}
