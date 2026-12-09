// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// O vídeo aberto no Toth: aparece dentro da janela do editor, no lugar da imagem, e por baixo tem um painel com a
// barra do tempo e os comandos. Reproduzir, andar imagem a imagem, o cursor e as duas alças (verde: início;
// âmbar: fim) que marcam um trecho, cortar esse trecho (fica uma marca vermelha no sítio), desfazer, velocidade e
// volume para rever, e guardar: a imagem atual como captura, um GIF, ou um vídeo novo.
//
// As alças andam coladas ao cursor até se arrastar uma delas: é aí que passa a haver um trecho marcado.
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
  /// O endereço por onde tocar o vídeo, quando não é pelo protocolo de ficheiros.
  mediaUrl?: string | null;
  stem: string;
  width: number;
  height: number;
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
  /// O vídeo abriu ou fechou: a janela acerta o que mostra à volta (nome, tamanho, faixa da biblioteca).
  changed(video: { name: string; width: number; height: number } | null): void;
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
/// O trecho marcado pelas alças (só vale com `marked`; sem trecho, as alças andam coladas ao cursor).
let start = 0;
let end = 0;
let marked = false;
let playing = false;
let reviewRate = 1;
let busy = false;
/// O clipe que está a tocar (índice na linha do vídeo).
let playingClip = 0;
/// O que os botões de reproduzir e do som estão a mostrar (para só os redesenhar quando muda).
let shownPlaying: boolean | null = null;
let shownMuted: boolean | null = null;
/// A largura da barra do tempo, em píxeis (guardada para não a medir a cada movimento do rato).
let railWidth = 0;
/// (diagnóstico) O último erro que o leitor deu ao pedir-lhe para tocar.
let lastPlayError = "";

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
  return !!view && marked && end - start >= MIN_SPAN - 1e-6;
}

/// O trecho marcado, ou `null` se não há nenhum (vale o vídeo todo).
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
  // as três peças põem-se com um deslocamento em píxeis (sem trecho marcado, as alças acompanham o cursor)
  const rail = railWidth || $("vb-rail").clientWidth;
  const at = (t: number) => (view && view.duration > 0 ? Math.round((t / view.duration) * rail * 10) / 10 : 0);
  const [headX, startX, endX] = [at(time), at(marked ? start : time), at(marked ? end : time)];
  $("vb-head").style.transform = `translateX(${headX}px)`;
  $("vb-start").style.transform = `translateX(${startX}px)`;
  $("vb-end").style.transform = `translateX(${endX}px)`;
  const selected = $("vb-range");
  selected.hidden = !hasSelection();
  // (vai de uma alça à outra: 9 px para cada lado dos instantes, que é onde as alças estão)
  selected.style.transform = `translateX(${startX - 9}px)`;
  selected.style.width = `${Math.max(0, endX - startX) + 18}px`;
  placeMenu();
  const whole = !hasSelection() || end - start >= view.duration - 0.005;
  $<HTMLButtonElement>("vb-cut").disabled = busy || whole;
  $<HTMLButtonElement>("vb-undo").disabled = busy || !view.canUndo;
  $<HTMLButtonElement>("vb-redo").disabled = busy || !view.canRedo;
  // (os ícones só se trocam quando o estado muda: redesenhá-los a cada imagem do vídeo tirava o botão debaixo do
  // rato a meio de um clique, e o clique em «Pausar» perdia-se)
  const muted = video().muted || video().volume === 0;
  if (shownPlaying !== playing) {
    shownPlaying = playing;
    setIcon($("vb-play"), playing ? "pause" : "play");
    $("vb-play").title = playing ? L("Pausar (Espaço)") : L("Reproduzir (Espaço)");
  }
  if (shownMuted !== muted) {
    shownMuted = muted;
    setIcon($("vb-mute"), muted ? "speakerOff" : "speaker");
    $("vb-mute").title = muted ? L("Som desligado: clique para ligar") : L("Som ligado: clique para desligar");
  }
}

/// O menu do trecho marcado (Cancelar · Guardar como novo vídeo · Eliminar): aparece logo por cima do trecho, com
/// o bico a apontar para o meio dele, e nunca sai para fora da barra. Enquanto se arrasta fica escondido.
function placeMenu(): void {
  const menu = $("vb-pop");
  const show = hasSelection() && !busy && !$("vb-track").classList.contains("dragging");
  menu.hidden = !show;
  if (!show || !view) return;
  const rail = $("vb-rail").clientWidth;
  const middle = (((start + end) / 2) / view.duration) * rail;
  const half = menu.offsetWidth / 2;
  const center = Math.min(Math.max(middle, half - 12), Math.max(half - 12, rail - half + 12));
  menu.style.left = `${center}px`;
  menu.style.setProperty("--arrow", `${Math.min(Math.max(middle - center, -half + 16), half - 16)}px`);
  $<HTMLButtonElement>("vb-pop-cut").disabled = end - start >= view.duration - 0.005;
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
    if (clip.media === 0) seek(target);
  }
  refresh();
}

/// O instante do ficheiro para onde se quer saltar quando o salto em curso acabar.
let pendingSeek: number | null = null;

/// Salta para um instante do ficheiro. Ao arrastar pedem-se dezenas de saltos por segundo: se cada um interrompesse
/// o anterior, o leitor nunca chegava a mostrar imagem nenhuma e o arrasto parecia engasgado. Assim só há um salto
/// de cada vez; enquanto ele decorre guarda-se o último sítio pedido, e é para esse que se salta a seguir.
function seek(target: number): void {
  const v = video();
  if (v.seeking) {
    pendingSeek = target;
    return;
  }
  pendingSeek = null;
  if (Math.abs(v.currentTime - target) > 0.001) v.currentTime = target;
}

function play(on: boolean): void {
  if (!view || on === playing) return;
  if (on) {
    // (no fim: recomeça do princípio)
    if (time >= view.duration - 0.05) setTime(0);
    const clip = clips()[playingClip];
    video().playbackRate = reviewRate * (clip?.rate ?? 1);
    playing = true;
    video()
      .play()
      .catch((err) => {
        // o leitor recusou tocar: o botão volta a «reproduzir» em vez de ficar a fingir que toca
        lastPlayError = String(err);
        if (playing && video().paused) play(false);
      });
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
  marked = false;
  start = time;
  end = time;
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
  try {
    track.setPointerCapture(e.pointerId);
  } catch {
    // (um ponteiro simulado nos autotestes não se pode capturar)
  }
  track.classList.add("dragging");
  $("vb-ghost").hidden = true;
  play(false);
  // Ao pegar numa alça, ela não salta: guarda-se a distância entre o rato e o instante que ela marca, e é essa
  // distância que se mantém durante o arrasto. (Clicar na barra, fora das alças, leva o cursor para o rato.)
  const grabbed = handle === "start" ? (marked ? start : time) : handle === "end" ? (marked ? end : time) : null;
  const offset = grabbed === null || !view || view.duration <= 0 ? 0 : e.clientX - ($("vb-rail").getBoundingClientRect().left + (grabbed / view.duration) * $("vb-rail").clientWidth);
  // (cada movimento do rato mexe logo nas peças; o que se doseia é o salto do leitor de vídeo, em `seek`)
  const move = (ev: PointerEvent) => apply(ev.clientX);
  const apply = (clientX: number) => {
    if (!view) return;
    const t = timeAt(clientX - offset);
    if (handle !== "head" && !marked) {
      // a primeira alça que se arrasta começa o trecho no sítio do cursor
      marked = true;
      start = time;
      end = time;
    }
    if (handle === "start") start = Math.min(t, end);
    else if (handle === "end") end = Math.max(t, start);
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
    // (um trecho mais curto do que o mínimo não conta: as alças voltam para junto do cursor)
    if (marked && end - start < MIN_SPAN) resetSelection();
    refresh();
    track.removeEventListener("pointermove", move);
    track.removeEventListener("pointerup", up);
    track.removeEventListener("pointercancel", up);
  };
  track.addEventListener("pointermove", move);
  track.addEventListener("pointerup", up);
  track.addEventListener("pointercancel", up);
  apply(e.clientX);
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

/// Com um botão da barra focado, o Espaço também o «carrega» ao largar a tecla: como o Espaço já é reproduzir/pausar,
/// isso desfazia logo o que a tecla tinha feito. Aqui tira-se esse segundo efeito.
function keyUp(e: KeyboardEvent): void {
  if (!videoBarIsOpen() || !view) return;
  if (e.key === " " && (e.target as HTMLElement | null)?.tagName === "BUTTON") e.preventDefault();
}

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
    // (Esc desfaz a marcação; o vídeo não se «fecha»: troca-se de item pela faixa da biblioteca)
    if (marked) {
      resetSelection();
      refresh();
    }
  } else if (ctrl && key === "z") void send({ op: e.shiftKey ? "redo" : "undo" }, time);
  else if (ctrl && key === "y") void send({ op: "redo" }, time);
  else if (key === "delete" || key === "backspace") void cut();
  else if (key === "i") {
    // I e O marcam o início e o fim do trecho na posição do cursor
    if (!marked) end = view.duration;
    marked = true;
    start = Math.min(time, end - MIN_SPAN);
    refresh();
  } else if (key === "o") {
    if (!marked) start = 0;
    marked = true;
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
  host.changed(null);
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
  video().src = next.mediaUrl ?? convertFileSrc(next.media);
  time = 0;
  apply(next, 0);
  host.changed({ name: next.stem, width: next.width, height: next.height });
  return true;
}

function setReviewRate(rate: number): void {
  reviewRate = rate;
  const clip = clips()[playingClip];
  video().playbackRate = rate * (clip?.rate ?? 1);
  for (const item of $("vb-speed-menu").querySelectorAll<HTMLButtonElement>("button")) item.setAttribute("aria-pressed", String(Number(item.dataset.rate) === rate));
  $("vb-speed-menu").hidden = true;
  $("vb-speed").textContent = `${rate.toFixed(1).replace(".", ",")}×`;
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
  on("vb-pop-cancel", () => {
    resetSelection();
    refresh();
  });
  on("vb-pop-save", () => void saveAs("mp4"));
  on("vb-pop-cut", () => void cut());
  // (os botões do menu estão dentro da barra do tempo: carregar neles não é arrastar o cursor)
  $("vb-pop").addEventListener("pointerdown", (e) => e.stopPropagation());
  on("vb-file", () => void saveAs("file"));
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
    item.textContent = `${rate.toFixed(1).replace(".", ",")}×`;
    item.setAttribute("aria-pressed", String(rate === 1));
    item.addEventListener("click", () => setReviewRate(rate));
    $("vb-speed-menu").append(item);
  }
  $("vb-track").addEventListener("pointerdown", trackPointerDown);
  $("vb-track").addEventListener("pointermove", trackHover);
  $("vb-track").addEventListener("pointerleave", trackLeave);
  $("vb-stage").addEventListener("click", () => play(!playing));
  // (a largura da barra muda com a janela: as peças voltam a pôr-se no sítio)
  new ResizeObserver(() => {
    railWidth = $("vb-rail").clientWidth;
    if (videoBarIsOpen()) refresh();
  }).observe($("vb-rail"));
  window.addEventListener("keydown", keyDown, true);
  window.addEventListener("keyup", keyUp, true);
  document.addEventListener("pointerdown", (e) => {
    if (!(e.target as HTMLElement).closest("#vb-speed, #vb-speed-menu")) $("vb-speed-menu").hidden = true;
  });
  // (se o leitor parar por conta própria, por exemplo ao perder o ficheiro, o botão acompanha)
  video().addEventListener("pause", () => {
    if (playing && !video().seeking && video().currentTime > 0 && !video().ended) window.setTimeout(() => playing && video().paused && play(false), 150);
  });
  video().addEventListener("seeked", () => {
    if (pendingSeek !== null) seek(pendingSeek);
  });
  video().addEventListener("error", () => {
    if (view) host.showError(L("Este vídeo não pôde ser reproduzido."));
  });
  void listen<number>("video-export-progress", (e) => {
    $<HTMLProgressElement>("vb-progress-bar").value = e.payload;
  });
}

// ---- Autoteste: carrega nos botões como um utilizador e diz o que cada um fez

export async function videoBarSelfTest(): Promise<string[]> {
  const v = video();
  const log: string[] = [];
  const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));
  // um clique como o de um rato: carregar e largar sobre o desenho do ícone, com um intervalo entre os dois (se o
  // ícone for trocado a meio, o clique perde-se, como acontecia)
  const press = async (id: string): Promise<boolean> => {
    const button = $(id);
    const down = button.querySelector("svg path") ?? button;
    down.dispatchEvent(new MouseEvent("mousedown", { bubbles: true }));
    await sleep(120);
    if (!down.isConnected) return false;
    down.dispatchEvent(new MouseEvent("mouseup", { bubbles: true }));
    down.dispatchEvent(new MouseEvent("click", { bubbles: true }));
    return true;
  };
  const key = (name: string) => {
    const target = (document.activeElement as HTMLElement | null) ?? document.body;
    target.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true, cancelable: true }));
    const up = new KeyboardEvent("keyup", { key: name, bubbles: true, cancelable: true });
    target.dispatchEvent(up);
    // (o que o navegador faz com um botão focado quando se larga o Espaço)
    if (name === " " && !up.defaultPrevented && target.tagName === "BUTTON") target.click();
  };
  const check = (what: string, ok: boolean, detail = "") => log.push(`${ok ? "certo" : "FALHOU"}: ${what}${detail ? ` (${detail})` : ""}`);
  // Um teste não é um clique verdadeiro, e sem um gesto do utilizador o sistema recusa tocar o vídeo. Para testar a
  // lógica da barra (o clique durante a reprodução, saltar o que foi cortado) o avanço do vídeo é simulado: a
  // posição anda sozinha, a pedir de cada vez essa imagem ao ficheiro.
  let ticking: number | null = null;
  Object.defineProperty(v, "paused", { configurable: true, get: () => ticking === null });
  v.play = () => {
    ticking ??= window.setInterval(() => {
      v.currentTime = Math.min(v.duration, v.currentTime + 0.05 * v.playbackRate);
    }, 50);
    return Promise.resolve();
  };
  v.pause = () => {
    if (ticking !== null) window.clearInterval(ticking);
    ticking = null;
  };
  for (let i = 0; i < 50 && v.readyState < 2; i++) await sleep(100);
  check("o vídeo carregou", v.readyState >= 2, `estado ${v.readyState}, ${v.videoWidth}×${v.videoHeight}`);
  let arrived = await press("vb-play");
  await sleep(1000);
  check("clicar em reproduzir põe o vídeo a andar", arrived && !v.paused && v.currentTime > 0.3, `tempo ${v.currentTime.toFixed(2)}${lastPlayError ? `; o leitor disse: ${lastPlayError}` : ""}; janela ${document.visibilityState}`);
  arrived = await press("vb-play");
  await sleep(300);
  const stoppedAt = v.currentTime;
  await sleep(500);
  check("clicar em pausar a meio da reprodução para o vídeo", arrived && v.paused && Math.abs(v.currentTime - stoppedAt) < 0.05, `clique chegou: ${arrived}, tempo ${stoppedAt.toFixed(2)} → ${v.currentTime.toFixed(2)}`);
  $("vb-play").focus();
  key(" ");
  await sleep(700);
  check("Espaço com o botão focado reproduz", !v.paused);
  key(" ");
  await sleep(400);
  check("Espaço outra vez pausa", v.paused);
  let before = v.currentTime;
  await press("vb-next");
  await sleep(400);
  check("imagem seguinte avança uma imagem", v.currentTime > before + 0.01 && v.currentTime < before + 0.1, `${before.toFixed(3)} → ${v.currentTime.toFixed(3)}`);
  before = v.currentTime;
  await press("vb-prev");
  await sleep(400);
  check("imagem anterior recua uma imagem", v.currentTime < before - 0.01, `${before.toFixed(3)} → ${v.currentTime.toFixed(3)}`);
  $("vb-stage").click();
  await sleep(600);
  check("clicar no vídeo reproduz", !v.paused);
  $("vb-stage").click();
  await sleep(300);
  check("clicar no vídeo outra vez pausa", v.paused);
  // marcar um trecho (I e O), cortar e desfazer
  const duration = view?.duration ?? 0;
  setTime(1);
  key("i");
  setTime(2);
  key("o");
  await sleep(200);
  check("I e O marcam um trecho", hasSelection() && Math.abs(start - 1) < 0.05 && Math.abs(end - 2) < 0.05, `${start.toFixed(2)} a ${end.toFixed(2)}`);
  check("o menu do trecho aparece logo", !$("vb-pop").hidden);
  await press("vb-pop-cancel");
  await sleep(150);
  check("«Cancelar» desfaz a marcação e esconde o menu", !hasSelection() && $("vb-pop").hidden === true);
  setTime(1);
  key("i");
  setTime(2);
  key("o");
  await sleep(150);
  await press("vb-pop-cut");
  await sleep(600);
  check("«Eliminar» tira o trecho e deixa a marca", Math.abs((view?.duration ?? 0) - (duration - 1)) < 0.05 && $("vb-marks").childElementCount === 1, `duração ${duration.toFixed(2)} → ${(view?.duration ?? 0).toFixed(2)}`);
  // tocar por cima do corte: o vídeo salta o que foi cortado
  setTime(0.7);
  await press("vb-play");
  await sleep(1200);
  check("a reprodução salta o trecho cortado", !v.paused && v.currentTime > 2.2, `ficheiro em ${v.currentTime.toFixed(2)} s`);
  await press("vb-play");
  await sleep(300);
  await press("vb-undo");
  await sleep(600);
  check("desfazer repõe o trecho", Math.abs((view?.duration ?? 0) - duration) < 0.05 && $("vb-marks").childElementCount === 0);
  // arrastar as peças com o rato: têm de seguir o rato pelo sítio por onde se pegou, e nunca se sobrepor
  const railBox = () => $("vb-rail").getBoundingClientRect();
  const box = (id: string) => $(id).getBoundingClientRect();
  const pointer = (el: HTMLElement, type: string, x: number) => el.dispatchEvent(new PointerEvent(type, { clientX: x, clientY: railBox().top + 17, button: 0, pointerId: 7, bubbles: true }));
  const apart = () => box("vb-start").right <= box("vb-head").left + 0.6 && box("vb-head").right <= box("vb-end").left + 0.6;
  const places = () => `verde ${Math.round(box("vb-start").left - railBox().left)}–${Math.round(box("vb-start").right - railBox().left)}, cursor ${Math.round(box("vb-head").left - railBox().left)}–${Math.round(box("vb-head").right - railBox().left)}, âmbar ${Math.round(box("vb-end").left - railBox().left)}–${Math.round(box("vb-end").right - railBox().left)}`;
  /// Pega na peça pelo meio e arrasta-a `by` píxeis, em passos; devolve quanto a peça andou de facto.
  const drag = async (id: string, by: number): Promise<number> => {
    const before = box(id);
    const from = before.left + before.width / 2;
    pointer($(id), "pointerdown", from);
    const jump = box(id).left - before.left;
    for (let i = 1; i <= 10; i++) {
      pointer($("vb-track"), "pointermove", from + (by * i) / 10);
      await sleep(16);
    }
    const moved = box(id).left - before.left;
    if (Math.abs(jump) > 0.6) log.push(`FALHOU: ao pegar em ${id} a peça saltou ${jump.toFixed(1)} px`);
    pointer($("vb-track"), "pointerup", from + by);
    await sleep(60);
    return moved;
  };
  key("Escape");
  await sleep(100);
  pointer($("vb-rail"), "pointerdown", railBox().left + railBox().width * 0.4);
  pointer($("vb-track"), "pointerup", railBox().left + railBox().width * 0.4);
  await sleep(100);
  check("clicar na barra leva o cursor para lá, com as alças coladas (o losango inteiro)", Math.abs(box("vb-head").left + 9 - (railBox().left + railBox().width * 0.4)) < 1.5 && apart() && Math.abs(box("vb-start").right - box("vb-head").left) < 0.6 && Math.abs(box("vb-end").left - box("vb-head").right) < 0.6, places());
  const span = Math.round(railBox().width * 0.25);
  let went = await drag("vb-end", span);
  check("arrastar a alça do fim: segue o rato e abre o trecho", Math.abs(went - span) < 1.5 && hasSelection() && apart(), `pedido ${span} px, andou ${went.toFixed(1)} px; ${places()}`);
  check("com o cursor junto à alça do fim, não se tapam", apart(), places());
  went = await drag("vb-start", -Math.round(span / 2));
  check("arrastar a alça do início: segue o rato", Math.abs(went + Math.round(span / 2)) < 1.5 && apart(), `andou ${went.toFixed(1)} px; ${places()}`);
  check("com o cursor junto à alça do início, não se tapam", apart(), places());
  // o cursor para o meio do trecho, para o início e para o fim: nunca tapa as alças
  for (const fraction of [0.5, 0, 1]) {
    setTime(start + (end - start) * fraction);
    await sleep(30);
    check(`cursor a ${fraction * 100} % do trecho: peças sem sobreposição`, apart(), places());
  }
  check("o menu do trecho está à vista depois de largar", !$("vb-pop").hidden);
  key("Escape");
  await sleep(100);
  // muitos saltos seguidos (o leitor cancela pedidos ao ficheiro: era o que fechava a app)
  for (let i = 0; i < 60; i++) {
    setTime(((i * 37) % 100) / 100 * duration);
    await sleep(25);
  }
  await sleep(500);
  check("60 saltos seguidos sem a app fechar", true);
  return log;
}
