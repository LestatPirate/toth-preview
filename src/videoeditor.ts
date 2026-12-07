// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// O editor de vídeo: a pré-visualização, a linha de tempo com uma linha por fonte (vídeo, áudio do sistema,
// microfone) e as operações de edição. A edição vive no lado Rust (`video_edit`): daqui só saem operações e volta o
// estado novo. Segue o editor do Toth do Mac (VideoEditor.swift, VideoTimeline.swift).

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { open, save } from "@tauri-apps/plugin-dialog";
import { L } from "./i18n";
import { setIcon, type IconName } from "./icons";

export type Track = "video" | "system" | "microphone" | "music" | "narration";

export interface ClipView {
  media: number;
  sourceStart: number;
  sourceEnd: number;
  at: number;
  length: number;
  rate: number;
}

export interface LaneView {
  track: Track;
  clips: ClipView[];
  enabled: boolean;
  locked: boolean;
  /// Volume (1 = 100 %) e fade dos clipes, em segundos.
  volume: number;
  fade: number;
}

/// Uma anotação sobre o vídeo: os seus tempos e, se segue uma zona, o deslocamento no fim.
export interface OverlayView {
  id: string;
  start: number;
  end: number;
  follow: { x: number; y: number } | null;
}

/// O desenho de uma anotação para a pré-visualização: uma camada já pintada, ou uma zona a esconder.
export interface OverlayDrawing {
  id: string;
  layer?: { x: number; y: number; width: number; height: number; image: CanvasImageSource };
  veil?: { x: number; y: number; width: number; height: number; amount: number; gaussian: boolean };
}

export interface EditorView {
  path: string;
  media: string;
  stem: string;
  width: number;
  height: number;
  fps: number;
  sourceSeconds: number;
  duration: number;
  lanes: LaneView[];
  canUndo: boolean;
  canRedo: boolean;
  clipboard: number | null;
  edited: boolean;
  /// Os ficheiros das médias acrescentadas (número → caminho).
  mediaFiles: Record<string, string>;
  narrating: boolean;
  /// A tela: o tamanho com que o vídeo sai (`null`: o natural), a rotação, e o tamanho da tela.
  outputWidth: number | null;
  outputHeight: number | null;
  rotation: number;
  canvasWidth: number;
  canvasHeight: number;
  overlays: OverlayView[];
  /// O pacote das anotações.
  annotations: string;
}

interface LaneWave {
  track: Track;
  media: number;
  peaks: number[];
  perSecond: number;
  audio: string;
}

interface Selection {
  start: number;
  end: number;
  lanes: Track[];
}

export interface VideoEditorHost {
  showError(message: string): void;
  /// A biblioteca mudou (há um vídeo novo): a faixa de baixo deve atualizar-se.
  libraryChanged(): void;
  /// Abre o modo «Anotar» sobre a imagem do instante `at`.
  annotate(view: EditorView, at: number): void;
  /// As anotações do pacote mudaram: há que voltar a pintar as suas camadas.
  redrawAnnotations(view: EditorView): Promise<void>;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

/// Geometria da linha de tempo, em píxeis CSS.
const RULER = 22;
const LANE = 38;
const LANE_GAP = 4;
/// Altura de cada fila de anotações, e a largura das pontas por onde se muda o início e o fim.
const OVERLAY_ROW = 22;
const OVERLAY_EDGE = 6;
const OVERLAY_COLOR = "#f97316";
const MIN_PPS = 4;
const MAX_PPS = 600;
/// Quanto a imagem ou o som se podem afastar do relógio antes de serem acertados (segundos).
const VIDEO_DRIFT = 0.18;
const AUDIO_DRIFT = 0.1;

const LANE_NAMES: Record<Track, string> = { video: "Vídeo", system: "Áudio do sistema", microphone: "Microfone", music: "Música", narration: "Narração" };
const LANE_COLORS: Record<Track, string> = { video: "#3b82f6", system: "#10b981", microphone: "#a855f7", music: "#f59e0b", narration: "#ec4899" };

let host: VideoEditorHost;
let view: EditorView | null = null;
let time = 0;
let playing = false;
/// Hora (do relógio da página) a que a reprodução estaria em 0.
let playOrigin = 0;
let pps = 80;
let scrollX = 0;
let selection: Selection | null = null;
/// O som de cada média em cada linha (chave: linha e número da média).
const waves = new Map<string, { track: Track; peaks: Uint8Array; perSecond: number; audio: HTMLAudioElement }>();
/// Os vídeos das médias acrescentadas (trechos invertidos); o original é o `#ve-video`.
const extraVideos = new Map<number, HTMLVideoElement>();
let exporting = false;
/// Onde começou a narração que se está a gravar (posição na linha de tempo).
let narrationAt: number | null = null;
/// As velocidades que o menu oferece.
export const RATES = [0.25, 0.5, 0.75, 1, 1.25, 1.5, 2, 4];

function waveKey(track: Track, media: number): string {
  return `${track}:${media}`;
}

/// Quanto se ouve de um clipe no instante `t`: o volume da linha, a subir no início do clipe e a descer no fim
/// durante `fade` segundos (a mesma conta do lado Rust, para a pré-visualização).
export function clipGain(volume: number, fade: number, clip: ClipView, t: number): number {
  if (fade <= 0) return volume;
  const edge = Math.max(0, Math.min(1, (t - clip.at) / fade, (clip.at + clip.length - t) / fade));
  return volume * edge;
}
/// O arrasto em curso na linha de tempo.
let drag:
  | { kind: "scrub" }
  | { kind: "range"; anchor: number; lanes: Track[] }
  | { kind: "move"; grab: number; moved: boolean; delta: number; alt: boolean }
  | { kind: "overlay"; id: string; part: "start" | "end" | "body"; grab: number; start: number; end: number; moved: boolean }
  | null = null;
/// Os desenhos das anotações, pela ordem em que se pintam.
let drawings: OverlayDrawing[] = [];
/// A anotação marcada na linha de tempo.
let selectedOverlay: string | null = null;
let raf = 0;

// ---- Contas (sem ecrã: usadas também pelos testes)

/// O clipe de uma linha que cobre o instante `t`, se houver.
export function clipAt(lane: LaneView, t: number): ClipView | null {
  return lane.clips.find((c) => t >= c.at - 1e-9 && t < c.at + c.length - 1e-9) ?? null;
}

/// A posição na média do instante `t` da linha de tempo, dentro do clipe.
export function sourceTime(clip: ClipView, t: number): number {
  return clip.sourceStart + (t - clip.at) * clip.rate;
}

/// O tempo com o quadro: `m:ss:qq` (ou `h:mm:ss:qq`).
export function timecode(seconds: number, fps: number): string {
  const frames = Math.max(0, Math.round(seconds * fps));
  const two = (n: number) => String(n).padStart(2, "0");
  const s = Math.floor(frames / fps);
  const base = s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
  return `${base}:${two(frames % fps)}`;
}

/// De quantos em quantos segundos a régua põe um traço com número, para os números não se atropelarem.
export function rulerStep(pixelsPerSecond: number): number {
  const steps = [0.1, 0.2, 0.5, 1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 1800, 3600];
  return steps.find((s) => s * pixelsPerSecond >= 64) ?? 3600;
}

/// Onde começa um trecho depois de movido para `target` (tempo de antes de mover): ao inserir, se for para depois
/// de si próprio, o espaço que deixou fecha-se e o destino recua o seu comprimento.
export function movedStart(start: number, end: number, target: number, ripple: boolean): number {
  const to = Math.max(0, target);
  return ripple && to > end ? to - (end - start) : to;
}

/// Arruma as anotações em filas, para as que se sobrepõem no tempo não ficarem umas por cima das outras. Devolve a
/// fila de cada uma, pela ordem em que vieram.
export function overlayRows(overlays: { start: number; end: number }[]): number[] {
  const order = overlays.map((_, i) => i).sort((a, b) => overlays[a].start - overlays[b].start);
  const ends: number[] = [];
  const rows = new Array<number>(overlays.length).fill(0);
  for (const i of order) {
    let row = ends.findIndex((end) => end <= overlays[i].start + 1e-9);
    if (row < 0) row = ends.length;
    ends[row] = overlays[i].end;
    rows[i] = row;
  }
  return rows;
}

/// Quanto uma anotação já se deslocou no instante `t` (zero se não segue nada).
export function overlayOffset(overlay: OverlayView, t: number): { x: number; y: number } {
  const length = overlay.end - overlay.start;
  if (!overlay.follow || length <= 1e-6) return { x: 0, y: 0 };
  const k = Math.max(0, Math.min(1, (t - overlay.start) / length));
  return { x: overlay.follow.x * k, y: overlay.follow.y * k };
}

// ---- Estado e operações

function lane(track: Track): LaneView | undefined {
  return view?.lanes.find((l) => l.track === track);
}

function editableLanes(): Track[] {
  return (view?.lanes ?? []).filter((l) => !l.locked).map((l) => l.track);
}

/// As linhas a que uma operação se aplica: as do trecho marcado ou, sem trecho, todas as que não estão protegidas.
function targetLanes(): Track[] {
  return selection ? selection.lanes : editableLanes();
}

/// Recebe o estado novo depois de uma alteração.
function adopt(next: EditorView): void {
  view = next;
  time = Math.min(time, next.duration);
  ensureMedia();
  refresh();
}

async function send(op: Record<string, unknown>): Promise<boolean> {
  if (!view || exporting || view.narrating) return false;
  try {
    adopt(await invoke<EditorView>("video_edit", { op }));
  } catch (err) {
    host.showError(String(err));
    return false;
  }
  return true;
}

/// A anotação com este identificador, se o vídeo aberto a tiver.
export function overlayById(id: string): OverlayView | null {
  return view?.overlays.find((o) => o.id === id) ?? null;
}

/// Recebe as camadas das anotações (pintadas pelo editor de imagem), para as desenhar sobre o vídeo.
export function setOverlayDrawings(list: OverlayDrawing[]): void {
  drawings = list;
  drawOverlays();
}

/// O modo «Anotar» vai ocupar a janela: o editor de vídeo para e esconde-se, sem fechar o vídeo.
export function suspendVideoEditor(): void {
  play(false);
  $("veditor").hidden = true;
}

/// Volta do modo «Anotar» com o estado novo. Com `hidden`, só toma nota dele (o editor continua escondido).
export function resumeVideoEditor(next: EditorView, hidden = false): void {
  view = next;
  if (hidden) return;
  $("veditor").hidden = false;
  time = Math.min(time, next.duration);
  ensureMedia();
  refresh();
}

/// O vídeo que está à vista (o do clipe atual), para a pré-visualização dos véus.
let shownVideo: HTMLVideoElement | null = null;

/// Arruma o palco: a tela (a caixa que envolve o vídeo já redimensionado e rodado) cabe no espaço disponível, e
/// cada vídeo fica lá dentro com o seu tamanho e a sua rotação.
function layoutStage(): void {
  if (!view) return;
  const stage = $("ve-stage");
  const frame = $("ve-frame");
  const scale = Math.min(stage.clientWidth / view.canvasWidth, stage.clientHeight / view.canvasHeight);
  if (!(scale > 0)) return;
  const width = view.canvasWidth * scale;
  const height = view.canvasHeight * scale;
  frame.style.width = `${width}px`;
  frame.style.height = `${height}px`;
  const outWidth = (view.outputWidth ?? view.width) * scale;
  const outHeight = (view.outputHeight ?? view.height) * scale;
  for (const video of [$<HTMLVideoElement>("ve-video"), ...extraVideos.values()]) {
    video.style.width = `${outWidth}px`;
    video.style.height = `${outHeight}px`;
    video.style.left = `${(width - outWidth) / 2}px`;
    video.style.top = `${(height - outHeight) / 2}px`;
    video.style.transform = `rotate(${view.rotation}deg)`;
  }
  const canvas = $<HTMLCanvasElement>("ve-overlay");
  const ratio = window.devicePixelRatio || 1;
  canvas.width = Math.max(1, Math.round(width * ratio));
  canvas.height = Math.max(1, Math.round(height * ratio));
  drawOverlays();
}

/// Desenha sobre o vídeo as anotações ativas no instante atual.
function drawOverlays(): void {
  if (!view) return;
  const canvas = $<HTMLCanvasElement>("ve-overlay");
  const g = canvas.getContext("2d")!;
  g.setTransform(1, 0, 0, 1, 0, 0);
  g.clearRect(0, 0, canvas.width, canvas.height);
  const s = canvas.width / view.canvasWidth;
  for (const drawing of drawings) {
    const overlay = overlayById(drawing.id);
    if (!overlay || time < overlay.start - 1e-6 || time >= overlay.end) continue;
    const offset = overlayOffset(overlay, time);
    if (drawing.layer) {
      const l = drawing.layer;
      g.drawImage(l.image, (l.x + offset.x) * s, (l.y + offset.y) * s, l.width * s, l.height * s);
    } else if (drawing.veil && shownVideo) {
      // (aproximação: aqui a zona aparece desfocada; a pixelização exata fica no ficheiro guardado)
      const v = drawing.veil;
      const outWidth = (view.outputWidth ?? view.width) * s;
      const outHeight = (view.outputHeight ?? view.height) * s;
      g.save();
      g.beginPath();
      g.rect((v.x + offset.x) * s, (v.y + offset.y) * s, v.width * s, v.height * s);
      g.clip();
      g.filter = `blur(${Math.max(2, v.amount * s * 0.7)}px)`;
      g.translate(canvas.width / 2, canvas.height / 2);
      g.rotate((view.rotation * Math.PI) / 180);
      try {
        g.drawImage(shownVideo, -outWidth / 2, -outHeight / 2, outWidth, outHeight);
      } catch {
        // (o vídeo ainda não tem imagem)
      }
      g.restore();
    }
  }
}

function videoFor(media: number): HTMLVideoElement | null {
  return media === 0 ? $<HTMLVideoElement>("ve-video") : (extraVideos.get(media) ?? null);
}

/// Cria os vídeos das médias novas (trechos invertidos) e vai buscar os sons que ainda faltam.
function ensureMedia(): void {
  if (!view) return;
  const stage = $("ve-frame");
  const videoLane = lane("video");
  for (const clip of videoLane?.clips ?? []) {
    const file = view.mediaFiles[String(clip.media)];
    if (clip.media === 0 || extraVideos.has(clip.media) || !file) continue;
    const video = document.createElement("video");
    video.className = "ve-extra-video";
    video.muted = true;
    video.playsInline = true;
    video.preload = "auto";
    video.src = convertFileSrc(file);
    video.style.visibility = "hidden";
    video.addEventListener("seeked", drawOverlays);
    stage.insertBefore(video, $("ve-overlay"));
    extraVideos.set(clip.media, video);
    layoutStage();
  }
  const missing = view.lanes.some((l) => l.track !== "video" && l.clips.some((c) => !waves.has(waveKey(l.track, c.media))));
  if (missing) void loadWaves(view.path);
}

function setTime(t: number): void {
  if (!view) return;
  time = Math.max(0, Math.min(t, view.duration));
  if (playing) playOrigin = performance.now() - time * 1000;
  syncMedia();
  drawTimeline();
  showTime();
}

function play(on: boolean): void {
  if (!view || playing === on) return;
  if (on && time >= view.duration - 1 / view.fps) time = 0;
  // parar a reprodução a meio de uma narração também a conclui
  if (!on && narrationAt !== null) void stopNarration(true);
  playing = on;
  playOrigin = performance.now() - time * 1000;
  setIcon($("ve-play"), on ? "pause" : "play");
  $("ve-play").title = on ? L("Pausar (Espaço)") : L("Reproduzir (Espaço)");
  syncMedia();
  if (on) tick();
}

function tick(): void {
  cancelAnimationFrame(raf);
  if (!playing || !view) return;
  time = (performance.now() - playOrigin) / 1000;
  if (time >= view.duration) {
    time = view.duration;
    play(false);
  }
  syncMedia();
  followPlayhead();
  drawTimeline();
  showTime();
  if (playing) raf = requestAnimationFrame(tick);
}

/// Põe a imagem e o som de cada linha no sítio que corresponde ao instante atual da linha de tempo.
function syncMedia(): void {
  if (!view) return;
  const videoLane = lane("video");
  const clip = videoLane && videoLane.enabled ? clipAt(videoLane, time) : null;
  const video = clip ? videoFor(clip.media) : null;
  shownVideo = video;
  // só o vídeo do clipe atual fica à vista (num espaço, nenhum: o ecrã fica preto)
  for (const other of [$<HTMLVideoElement>("ve-video"), ...extraVideos.values()]) {
    other.style.visibility = other === video ? "visible" : "hidden";
    if (other !== video && !other.paused) other.pause();
  }
  if (clip && video) {
    const wanted = sourceTime(clip, time);
    if (playing) {
      video.playbackRate = clip.rate;
      if (video.paused) {
        video.currentTime = wanted;
        void video.play().catch(() => {});
      } else if (Math.abs(video.currentTime - wanted) > VIDEO_DRIFT) {
        video.currentTime = wanted;
      }
    } else {
      if (!video.paused) video.pause();
      if (Math.abs(video.currentTime - wanted) > 0.5 / view.fps) video.currentTime = wanted;
    }
  }
  drawOverlays();
  for (const [key, wave] of waves) {
    const l = lane(wave.track);
    const c = l && l.enabled ? clipAt(l, time) : null;
    const audio = wave.audio;
    // (cada som só toca enquanto a linha está num clipe da sua média)
    if (playing && l && c !== null && waveKey(l.track, c.media) === key) {
      const wanted = sourceTime(c, time);
      audio.playbackRate = c.rate;
      // (acima de 100 % só se ouve no ficheiro guardado: aqui o máximo é o volume normal)
      audio.volume = Math.max(0, Math.min(1, clipGain(l.volume, l.fade, c, time)));
      if (audio.paused) {
        audio.currentTime = wanted;
        void audio.play().catch(() => {});
      } else if (Math.abs(audio.currentTime - wanted) > AUDIO_DRIFT) {
        audio.currentTime = wanted;
      }
    } else if (!audio.paused) {
      audio.pause();
    }
  }
}

function stopMedia(): void {
  playing = false;
  cancelAnimationFrame(raf);
  $<HTMLVideoElement>("ve-video").pause();
  for (const video of extraVideos.values()) video.pause();
  for (const wave of waves.values()) wave.audio.pause();
}

/// Larga os vídeos e os sons do vídeo que estava aberto.
function dropMedia(): void {
  for (const wave of waves.values()) wave.audio.removeAttribute("src");
  waves.clear();
  for (const video of extraVideos.values()) video.remove();
  extraVideos.clear();
}

// ---- A linha de tempo

function timelineCanvas(): HTMLCanvasElement {
  return $<HTMLCanvasElement>("ve-canvas");
}

function laneTop(index: number): number {
  return RULER + LANE_GAP + index * (LANE + LANE_GAP);
}

/// Onde começam as filas das anotações (por baixo das linhas).
function overlaysTop(): number {
  return laneTop(view?.lanes.length ?? 0) + 4;
}

function timelineHeight(): number {
  const rows = view && view.overlays.length > 0 ? Math.max(...overlayRows(view.overlays)) + 1 : 0;
  return overlaysTop() + rows * (OVERLAY_ROW + LANE_GAP) + 2;
}

/// A anotação que está debaixo do ponto `(x, y)` da linha de tempo, e a parte dela (ponta ou corpo).
function overlayAt(x: number, y: number): { overlay: OverlayView; part: "start" | "end" | "body" } | null {
  if (!view || y < overlaysTop()) return null;
  const rows = overlayRows(view.overlays);
  const row = Math.floor((y - overlaysTop()) / (OVERLAY_ROW + LANE_GAP));
  for (let i = 0; i < view.overlays.length; i++) {
    const o = view.overlays[i];
    const x0 = xOf(o.start);
    const x1 = xOf(o.end);
    if (rows[i] !== row || x < x0 - 2 || x > x1 + 2) continue;
    const narrow = x1 - x0 < OVERLAY_EDGE * 3;
    const part = !narrow && x <= x0 + OVERLAY_EDGE ? "start" : !narrow && x >= x1 - OVERLAY_EDGE ? "end" : "body";
    return { overlay: o, part };
  }
  return null;
}

function xOf(t: number): number {
  return t * pps - scrollX;
}

function timeAt(x: number): number {
  return Math.max(0, (x + scrollX) / pps);
}

/// Mantém a posição de reprodução à vista enquanto toca.
function followPlayhead(): void {
  const width = timelineCanvas().clientWidth;
  const x = xOf(time);
  if (x > width - 40 || x < 0) {
    scrollX = Math.max(0, time * pps - 60);
  }
}

function clampScroll(): void {
  if (!view) return;
  const width = timelineCanvas().clientWidth;
  scrollX = Math.max(0, Math.min(scrollX, Math.max(0, view.duration * pps - width + 80)));
}

function fitZoom(): void {
  if (!view) return;
  const width = Math.max(200, timelineCanvas().clientWidth - 24);
  pps = Math.max(MIN_PPS, Math.min(MAX_PPS, width / Math.max(view.duration, 0.5)));
  scrollX = 0;
  drawTimeline();
}

function zoomBy(factor: number, anchorX?: number): void {
  const canvas = timelineCanvas();
  const x = anchorX ?? Math.max(0, Math.min(canvas.clientWidth, xOf(time)));
  const t = timeAt(x);
  pps = Math.max(MIN_PPS, Math.min(MAX_PPS, pps * factor));
  scrollX = t * pps - x;
  clampScroll();
  drawTimeline();
}

function drawTimeline(): void {
  const canvas = timelineCanvas();
  if (!view || canvas.clientWidth === 0) return;
  const ratio = window.devicePixelRatio || 1;
  const width = canvas.clientWidth;
  const height = timelineHeight();
  if (canvas.width !== Math.round(width * ratio) || canvas.height !== Math.round(height * ratio)) {
    canvas.width = Math.round(width * ratio);
    canvas.height = Math.round(height * ratio);
    canvas.style.height = `${height}px`;
  }
  const g = canvas.getContext("2d")!;
  g.setTransform(ratio, 0, 0, ratio, 0, 0);
  const style = getComputedStyle(canvas);
  const fg = style.getPropertyValue("--fg").trim() || "#18181b";
  const muted = style.getPropertyValue("--muted").trim() || "#6b6b73";
  const border = style.getPropertyValue("--border").trim() || "#d9d9de";
  g.clearRect(0, 0, width, height);

  // a régua
  g.font = "10.5px 'Segoe UI Variable', 'Segoe UI', system-ui, sans-serif";
  g.textBaseline = "middle";
  g.fillStyle = muted;
  g.strokeStyle = border;
  g.lineWidth = 1;
  const step = rulerStep(pps);
  for (let t = Math.floor(timeAt(0) / step) * step; xOf(t) < width; t += step) {
    const x = Math.round(xOf(t)) + 0.5;
    g.beginPath();
    g.moveTo(x, RULER - 7);
    g.lineTo(x, RULER);
    g.stroke();
    const whole = Math.round(t * 10) / 10;
    const label = step < 1 ? whole.toFixed(1) : `${Math.floor(whole / 60)}:${String(Math.floor(whole % 60)).padStart(2, "0")}`;
    g.fillText(label, x + 3, RULER / 2 - 1);
  }
  g.beginPath();
  g.moveTo(0, RULER + 0.5);
  g.lineTo(width, RULER + 0.5);
  g.stroke();

  // as linhas e os seus clipes
  const moving = drag?.kind === "move" && drag.moved ? drag : null;
  view.lanes.forEach((l, index) => {
    const top = laneTop(index);
    g.fillStyle = border;
    g.globalAlpha = 0.35;
    g.fillRect(0, top, width, LANE);
    g.globalAlpha = 1;
    for (const clip of l.clips) {
      const wave = waves.get(waveKey(l.track, clip.media));
      const inMove = moving !== null && selection !== null && selection.lanes.includes(l.track) && clip.at >= selection.start - 1e-6 && clip.at + clip.length <= selection.end + 1e-6;
      const x0 = xOf(clip.at) + (inMove ? moving.delta * pps : 0);
      const x1 = x0 + clip.length * pps;
      if (x1 < 0 || x0 > width) continue;
      g.globalAlpha = (l.enabled ? 1 : 0.35) * (inMove ? 0.75 : 1);
      g.fillStyle = LANE_COLORS[l.track];
      g.beginPath();
      g.roundRect(x0 + 0.5, top + 0.5, Math.max(2, x1 - x0 - 1), LANE - 1, 5);
      g.fill();
      // a onda do som, dentro do clipe
      if (wave) {
        g.fillStyle = "rgba(255,255,255,0.78)";
        const from = Math.max(0, Math.floor(x0));
        const to = Math.min(width, Math.ceil(x1));
        const middle = top + LANE / 2;
        for (let x = from; x < to; x += 2) {
          const source = clip.sourceStart + ((x - x0) / pps) * clip.rate;
          const peak = wave.peaks[Math.floor(source * wave.perSecond)] ?? 0;
          // (raiz quadrada: os sons baixos também se veem)
          const h = Math.max(1, Math.sqrt(peak / 255) * (LANE - 8));
          g.fillRect(x, middle - h / 2, 1.2, h);
        }
      }
      if (Math.abs(clip.rate - 1) > 1e-6 && x1 - x0 > 34) {
        g.fillStyle = "rgba(0,0,0,0.55)";
        g.fillRect(x0 + 4, top + 4, 26, 14);
        g.fillStyle = "#fff";
        g.fillText(`${clip.rate}×`, x0 + 7, top + 11);
      }
      g.globalAlpha = 1;
    }
    if (l.locked) {
      // riscas: a linha está protegida
      g.save();
      g.beginPath();
      g.rect(0, top, width, LANE);
      g.clip();
      g.strokeStyle = "rgba(0,0,0,0.22)";
      for (let x = -LANE; x < width; x += 9) {
        g.beginPath();
        g.moveTo(x, top + LANE);
        g.lineTo(x + LANE, top);
        g.stroke();
      }
      g.restore();
    }
  });

  // as anotações, cada uma um bloco na sua fila
  if (view.overlays.length > 0) {
    const rows = overlayRows(view.overlays);
    view.overlays.forEach((o, i) => {
      const live = drag?.kind === "overlay" && drag.id === o.id ? drag : null;
      const x0 = xOf(live ? live.start : o.start);
      const x1 = xOf(live ? live.end : o.end);
      const top = overlaysTop() + rows[i] * (OVERLAY_ROW + LANE_GAP);
      g.fillStyle = OVERLAY_COLOR;
      g.globalAlpha = o.id === selectedOverlay ? 1 : 0.8;
      g.beginPath();
      g.roundRect(x0 + 0.5, top + 0.5, Math.max(3, x1 - x0 - 1), OVERLAY_ROW - 1, 4);
      g.fill();
      g.globalAlpha = 1;
      if (o.id === selectedOverlay) {
        g.strokeStyle = fg;
        g.lineWidth = 1.5;
        g.stroke();
      }
      if (o.follow && x1 - x0 > 26) {
        // uma seta: esta anotação segue uma zona
        g.strokeStyle = "#fff";
        g.lineWidth = 1.5;
        const mid = top + OVERLAY_ROW / 2;
        g.beginPath();
        g.moveTo(x0 + 7, mid);
        g.lineTo(x0 + 19, mid);
        g.moveTo(x0 + 15, mid - 4);
        g.lineTo(x0 + 19, mid);
        g.lineTo(x0 + 15, mid + 4);
        g.stroke();
      }
    });
  }

  // o trecho marcado
  if (selection) {
    const x0 = xOf(selection.start);
    const x1 = xOf(selection.end);
    view.lanes.forEach((l, index) => {
      if (!selection!.lanes.includes(l.track)) return;
      const top = laneTop(index);
      g.fillStyle = "rgba(255,255,255,0.28)";
      g.fillRect(x0, top, x1 - x0, LANE);
      g.strokeStyle = fg;
      g.lineWidth = 1.5;
      g.strokeRect(x0 + 0.5, top + 0.5, Math.max(1, x1 - x0 - 1), LANE - 1);
    });
    g.fillStyle = fg;
    g.globalAlpha = 0.18;
    g.fillRect(x0, 0, x1 - x0, RULER);
    g.globalAlpha = 1;
  }

  // a posição de reprodução
  const px = Math.round(xOf(time)) + 0.5;
  g.strokeStyle = "#ff3b30";
  g.fillStyle = "#ff3b30";
  g.lineWidth = 1.5;
  g.beginPath();
  g.moveTo(px, 4);
  g.lineTo(px, height);
  g.stroke();
  g.beginPath();
  g.moveTo(px - 5, 0);
  g.lineTo(px + 5, 0);
  g.lineTo(px, 8);
  g.closePath();
  g.fill();
}

function laneAt(y: number): LaneView | null {
  if (!view) return null;
  const index = Math.floor((y - RULER - LANE_GAP / 2) / (LANE + LANE_GAP));
  return y >= RULER && index >= 0 && index < view.lanes.length ? view.lanes[index] : null;
}

function showTime(): void {
  if (!view) return;
  $("ve-time").textContent = `${timecode(time, view.fps)} / ${timecode(view.duration, view.fps)}`;
  const mark = $("ve-selection");
  mark.textContent = selection ? `${timecode(selection.start, view.fps)} – ${timecode(selection.end, view.fps)}  (${(selection.end - selection.start).toFixed(2)} s)` : "";
}

/// Os nomes das linhas, com o olho e o cadeado.
function buildHeaders(): void {
  const box = $("ve-headers");
  box.textContent = "";
  if (!view) return;
  box.style.paddingTop = `${RULER + LANE_GAP}px`;
  const notes = view.overlays.length > 0;
  window.setTimeout(() => {
    // (por baixo das linhas, o nome da zona das anotações)
    if (!notes || !view) return;
    const row = document.createElement("div");
    row.className = "ve-header ve-notes-header";
    row.style.height = `${OVERLAY_ROW}px`;
    const dot = document.createElement("span");
    dot.className = "ve-dot";
    dot.style.background = OVERLAY_COLOR;
    const name = document.createElement("span");
    name.className = "ve-name";
    name.textContent = L("Anotações");
    row.append(dot, name);
    box.append(row);
  }, 0);
  for (const l of view.lanes) {
    const row = document.createElement("div");
    row.className = "ve-header";
    row.style.height = `${LANE}px`;
    row.style.marginBottom = `${LANE_GAP}px`;
    const dot = document.createElement("span");
    dot.className = "ve-dot";
    dot.style.background = LANE_COLORS[l.track];
    const name = document.createElement("span");
    name.className = "ve-name";
    // (um vídeo com um só áudio, por exemplo um já editado, tem-no na linha «sistema»: aí é só «Áudio»)
    name.textContent = L(l.track === "system" && lane("microphone") === undefined ? "Áudio" : LANE_NAMES[l.track]);
    const button = (icon: IconName, title: string, on: boolean, op: Record<string, unknown>) => {
      const b = document.createElement("button");
      b.type = "button";
      b.title = title;
      b.classList.toggle("off", !on);
      setIcon(b, icon);
      b.addEventListener("click", () => void send(op));
      return b;
    };
    if (l.track !== "video") {
      // botão direito no nome: volume, fade e (nas linhas acrescentadas) tirar a linha
      row.title = L("Botão direito: volume e fade desta linha");
      row.addEventListener("contextmenu", (e) => {
        e.preventDefault();
        showLaneMenu(l, e.clientX, e.clientY);
      });
      if (Math.abs(l.volume - 1) > 1e-6 || l.fade > 0) name.textContent += ` · ${Math.round(l.volume * 100)} %`;
    }
    row.append(
      dot,
      name,
      button(l.enabled ? "eye" : "eyeOff", l.enabled ? L("Esta linha entra no vídeo: clique para a suprimir") : L("Esta linha está suprimida: clique para a incluir"), l.enabled, { op: "setEnabled", track: l.track, on: !l.enabled }),
      button(l.locked ? "lock" : "unlock", l.locked ? L("Linha protegida: clique para permitir alterações") : L("Proteger esta linha de alterações"), l.locked, { op: "setLocked", track: l.track, on: !l.locked }),
    );
    box.append(row);
  }
}

function refresh(): void {
  if (!view) return;
  // o trecho marcado não pode passar do fim nem ficar em linhas que já não existem
  if (selection) {
    const lanes = selection.lanes.filter((t) => lane(t) !== undefined);
    const end = Math.min(selection.end, view.duration);
    selection = lanes.length > 0 && end - selection.start >= 0.01 ? { start: selection.start, end, lanes } : null;
  }
  $("ve-title").textContent = view.stem;
  $("ve-info").textContent = `${view.width} × ${view.height}`;
  $<HTMLButtonElement>("ve-undo").disabled = !view.canUndo;
  $<HTMLButtonElement>("ve-redo").disabled = !view.canRedo;
  const marked = selection !== null;
  for (const id of ["ve-cut-join", "ve-cut-gap", "ve-copy", "ve-reverse"]) $<HTMLButtonElement>(id).disabled = !marked;
  const narrate = $<HTMLButtonElement>("ve-narrate");
  narrate.textContent = view.narrating ? L("Parar a narração") : L("Gravar narração");
  $("ve-audio").classList.toggle("recording", view.narrating);
  $<HTMLButtonElement>("ve-paste").disabled = view.clipboard === null;
  if (selectedOverlay && !overlayById(selectedOverlay)) selectedOverlay = null;
  const transformed = view.outputWidth !== null || view.rotation !== 0;
  $("ve-canvas-button").classList.toggle("active", transformed);
  $("ve-info").textContent = transformed ? `${view.width} × ${view.height} → ${view.canvasWidth} × ${view.canvasHeight}` : `${view.width} × ${view.height}`;
  layoutStage();
  buildHeaders();
  clampScroll();
  syncMedia();
  drawTimeline();
  showTime();
}

// ---- Operações

function select(next: Selection | null): void {
  selection = next && next.end - next.start >= 0.01 && next.lanes.length > 0 ? next : null;
  refresh();
}

async function cut(ripple: boolean): Promise<void> {
  if (!selection) return;
  const { start, end, lanes } = selection;
  if (await send({ op: "remove", start, end, tracks: lanes, ripple })) {
    selection = null;
    if (ripple && time > start) setTime(time >= end ? time - (end - start) : start);
    refresh();
  }
}

async function split(): Promise<void> {
  await send({ op: "split", at: time, tracks: targetLanes() });
}

async function copy(): Promise<void> {
  if (!selection) return;
  await send({ op: "copy", start: selection.start, end: selection.end, tracks: selection.lanes });
}

async function paste(ripple: boolean): Promise<void> {
  if (!view || view.clipboard === null) return;
  const length = view.clipboard;
  const at = time;
  if (await send({ op: "paste", at, ripple })) {
    selection = null;
    setTime(at + length);
  }
}

async function finishMove(delta: number, alt: boolean): Promise<void> {
  if (!selection || !view) return;
  const { start, end, lanes } = selection;
  let target = Math.max(0, start + delta);
  // sem Alt, o bloco entra na junção mais próxima e o resto desloca-se; com Alt pousa por cima, onde for largado
  const ripple = !alt;
  if (ripple) {
    try {
      target = await invoke<number>("video_edit_snap", { start, end, tracks: lanes, at: target });
    } catch {
      return;
    }
  }
  if (Math.abs(target - start) < 1e-6) return;
  if (await send({ op: "move", start, end, tracks: lanes, to: target, ripple })) {
    const at = movedStart(start, end, target, ripple);
    select({ start: at, end: at + (end - start), lanes });
  }
}

/// Tira uma anotação do vídeo (do pacote das anotações e da linha de tempo).
async function removeOverlay(id: string): Promise<void> {
  if (!view || exporting) return;
  try {
    const next = await invoke<EditorView>("video_annotation_remove", { id });
    selectedOverlay = null;
    await host.redrawAnnotations(next);
    adopt(next);
  } catch (err) {
    host.showError(String(err));
  }
}

/// O painel da tela: tamanho e rotação com que o vídeo sai.
function showCanvasMenu(): void {
  if (!view) return;
  const menu = $("ve-canvas-menu");
  if (!menu.hidden) {
    menu.hidden = true;
    return;
  }
  const current = view;
  const natural = { width: current.width, height: current.height };
  const size = { width: current.outputWidth ?? natural.width, height: current.outputHeight ?? natural.height };
  menu.textContent = "";
  const apply = (width: number | null, height: number | null, rotation: number) => {
    menu.hidden = true;
    const whole = width !== null && height !== null && (Math.round(width) !== natural.width || Math.round(height) !== natural.height);
    void send(whole ? { op: "setOutput", width: Math.round(width!), height: Math.round(height!), rotation } : { op: "setOutput", rotation });
  };
  const field = (label: string, value: number, min: number, max: number) => {
    const line = document.createElement("label");
    const text = document.createElement("span");
    text.textContent = label;
    const input = document.createElement("input");
    input.type = "number";
    input.min = String(min);
    input.max = String(max);
    input.value = String(Math.round(value));
    line.append(text, input);
    menu.append(line);
    return input;
  };
  const width = field(L("Largura"), size.width, 16, 8192);
  const height = field(L("Altura"), size.height, 16, 8192);
  const rotation = field(L("Rotação (graus)"), current.rotation, -360, 360);
  // (mudar uma medida leva a outra atrás, em proporção)
  width.addEventListener("input", () => (height.value = String(Math.round((Number(width.value) * natural.height) / natural.width))));
  height.addEventListener("input", () => (width.value = String(Math.round((Number(height.value) * natural.width) / natural.height))));
  const buttons = document.createElement("div");
  buttons.className = "ve-canvas-buttons";
  const button = (label: string, run: () => void, plain = false) => {
    const b = document.createElement("button");
    b.type = "button";
    if (plain) b.dataset.noL = "";
    b.textContent = label;
    b.addEventListener("click", run);
    buttons.append(b);
  };
  for (const percent of [25, 50, 75]) button(`${percent} %`, () => apply((natural.width * percent) / 100, (natural.height * percent) / 100, Number(rotation.value) || 0), true);
  button(L("Original"), () => apply(null, null, 0));
  button("⟲ 90°", () => apply(Number(width.value), Number(height.value), (Number(rotation.value) || 0) - 90), true);
  button("⟳ 90°", () => apply(Number(width.value), Number(height.value), (Number(rotation.value) || 0) + 90), true);
  const ok = document.createElement("button");
  ok.type = "button";
  ok.className = "primary";
  ok.textContent = L("Aplicar");
  ok.addEventListener("click", () => apply(Number(width.value), Number(height.value), Number(rotation.value) || 0));
  buttons.append(ok);
  menu.append(buttons);
  const anchor = $("ve-canvas-button").getBoundingClientRect();
  menu.style.left = `${Math.max(8, Math.min(anchor.left, window.innerWidth - 310))}px`;
  menu.style.top = `${anchor.bottom + 4}px`;
  menu.hidden = false;
}

/// Velocidade do trecho marcado ou, sem nada marcado, do vídeo todo.
async function setRate(rate: number): Promise<void> {
  if (!view) return;
  $("ve-speed-menu").hidden = true;
  const range = selection ?? { start: 0, end: view.duration, lanes: editableLanes() };
  if (await send({ op: "setRate", start: range.start, end: range.end, tracks: range.lanes, rate })) select(null);
}

/// Mostra «a trabalhar» enquanto o lado Rust cria ficheiros (inverter, importar).
async function busy<T>(label: string, work: () => Promise<T>): Promise<T | null> {
  setExporting(true, label);
  $<HTMLProgressElement>("ve-progress-bar").removeAttribute("value");
  $("ve-progress-cancel").hidden = true;
  try {
    return await work();
  } catch (err) {
    host.showError(String(err));
    return null;
  } finally {
    $("ve-progress-cancel").hidden = false;
    setExporting(false);
  }
}

async function reverse(): Promise<void> {
  if (!view || !selection || exporting || view.narrating) return;
  const { start, end, lanes } = selection;
  play(false);
  const next = await busy(L("A inverter…"), () => invoke<EditorView>("video_edit_reverse", { start, end, tracks: lanes }));
  if (next) adopt(next);
}

async function importMusic(): Promise<void> {
  if (!view || exporting || view.narrating) return;
  $("ve-audio-menu").hidden = true;
  const file = await open({ multiple: false, filters: [{ name: L("Áudio"), extensions: ["mp3", "m4a", "aac", "wav", "wma", "flac", "ogg", "mp4"] }] });
  if (typeof file !== "string") return;
  const at = time;
  const next = await busy(L("A importar o áudio…"), () => invoke<EditorView>("video_edit_import_audio", { path: file, at }));
  if (next) adopt(next);
}

/// Começa a gravar a voz: o vídeo toca enquanto se fala e, ao parar, a narração entra na sua linha.
async function toggleNarration(): Promise<void> {
  if (!view || exporting) return;
  $("ve-audio-menu").hidden = true;
  if (view.narrating) {
    endNarration();
    return;
  }
  try {
    view = await invoke<EditorView>("video_edit_narration_start");
  } catch (err) {
    host.showError(String(err));
    return;
  }
  if (time >= view.duration - 0.1) time = 0;
  narrationAt = time;
  refresh();
  play(true);
}

/// Conclui a narração em curso (parando também a reprodução, se estiver a tocar).
function endNarration(): void {
  if (playing) play(false);
  else void stopNarration(true);
}

async function stopNarration(keep: boolean): Promise<void> {
  const at = narrationAt;
  if (at === null) return;
  narrationAt = null;
  try {
    adopt(await invoke<EditorView>("video_edit_narration_stop", { at, keep }));
  } catch (err) {
    host.showError(String(err));
    if (view) view.narrating = false;
    refresh();
  }
}

/// O menu de uma linha de áudio: volume, fade e, nas linhas acrescentadas, tirá-la.
function showLaneMenu(l: LaneView, x: number, y: number): void {
  const menu = $("ve-lane-menu");
  menu.textContent = "";
  const row = (label: string, input: HTMLInputElement, value: HTMLElement) => {
    const line = document.createElement("label");
    const text = document.createElement("span");
    text.textContent = label;
    line.append(text, input, value);
    return line;
  };
  const volume = document.createElement("input");
  volume.type = "range";
  volume.min = "0";
  volume.max = "200";
  volume.step = "5";
  volume.value = String(Math.round(l.volume * 100));
  const volumeText = document.createElement("output");
  volumeText.textContent = `${volume.value} %`;
  volume.addEventListener("input", () => (volumeText.textContent = `${volume.value} %`));
  volume.addEventListener("change", () => void send({ op: "setVolume", track: l.track, value: Number(volume.value) / 100 }));
  const fade = document.createElement("input");
  fade.type = "range";
  fade.min = "0";
  fade.max = "5";
  fade.step = "0.25";
  fade.value = String(l.fade);
  const fadeText = document.createElement("output");
  fadeText.textContent = `${fade.value} s`;
  fade.addEventListener("input", () => (fadeText.textContent = `${fade.value} s`));
  fade.addEventListener("change", () => void send({ op: "setFade", track: l.track, seconds: Number(fade.value) }));
  menu.append(row(L("Volume"), volume, volumeText), row(L("Fade de entrada e saída"), fade, fadeText));
  if (l.track === "music" || l.track === "narration") {
    const remove = document.createElement("button");
    remove.type = "button";
    remove.textContent = L("Tirar esta linha");
    remove.addEventListener("click", () => {
      menu.hidden = true;
      void send({ op: "removeLane", track: l.track });
    });
    menu.append(remove);
  }
  menu.hidden = false;
  menu.style.left = `${Math.min(x, window.innerWidth - 300)}px`;
  menu.style.top = `${Math.min(y, window.innerHeight - 150)}px`;
}

// ---- Rato e teclado na linha de tempo

function pointerDown(e: PointerEvent): void {
  if (!view || exporting || view.narrating || e.button !== 0) return;
  const canvas = timelineCanvas();
  const box = canvas.getBoundingClientRect();
  const x = e.clientX - box.left;
  const y = e.clientY - box.top;
  const t = timeAt(x);
  const l = laneAt(y);
  canvas.setPointerCapture(e.pointerId);
  // numa anotação: fica marcada; arrastar o corpo muda-lhe o sítio no tempo, e as pontas o início ou o fim
  const note = overlayAt(x, y);
  if (note) {
    selectedOverlay = note.overlay.id;
    selection = null;
    drag = { kind: "overlay", id: note.overlay.id, part: note.part, grab: t, start: note.overlay.start, end: note.overlay.end, moved: false };
    refresh();
    return;
  }
  selectedOverlay = null;
  if (!l) {
    // na régua: Shift marca um trecho em todas as linhas; sem Shift, leva a posição de reprodução
    if (e.shiftKey) drag = { kind: "range", anchor: t, lanes: editableLanes() };
    else {
      drag = { kind: "scrub" };
      setTime(t);
    }
    return;
  }
  const clip = clipAt(l, t);
  if (e.shiftKey || clip === null) {
    // Shift (ou arrastar num espaço): marca um trecho nesta linha; com um trecho já marcado, junta-lhe esta linha
    const lanes = e.shiftKey && selection && !selection.lanes.includes(l.track) ? [...selection.lanes, l.track] : [l.track];
    if (e.shiftKey && selection && clip !== null && !selection.lanes.includes(l.track)) {
      select({ ...selection, lanes });
      drag = null;
      return;
    }
    drag = { kind: "range", anchor: t, lanes: l.locked ? [] : [l.track] };
    return;
  }
  // num clipe: fica marcado (o bloco inteiro) e pode ser arrastado
  const inside = selection !== null && selection.lanes.includes(l.track) && t >= selection.start && t <= selection.end;
  if (!inside) select({ start: clip.at, end: clip.at + clip.length, lanes: [l.track] });
  setTime(t);
  drag = l.locked ? null : { kind: "move", grab: t, moved: false, delta: 0, alt: e.altKey };
}

function pointerMove(e: PointerEvent): void {
  if (!view || !drag) return;
  const box = timelineCanvas().getBoundingClientRect();
  const t = timeAt(e.clientX - box.left);
  if (drag.kind === "overlay") {
    const o = overlayById(drag.id);
    if (!o) return;
    const delta = t - drag.grab;
    const frame = 1 / view.fps;
    if (Math.abs(delta * pps) > 3) drag.moved = true;
    if (drag.part === "start") drag.start = Math.max(0, Math.min(o.start + delta, o.end - frame));
    else if (drag.part === "end") drag.end = Math.min(view.duration, Math.max(o.end + delta, o.start + frame));
    else {
      const shift = Math.max(-o.start, Math.min(delta, view.duration - o.end));
      drag.start = o.start + shift;
      drag.end = o.end + shift;
    }
    drawTimeline();
    return;
  }
  if (drag.kind === "scrub") setTime(t);
  else if (drag.kind === "range") {
    selection = { start: Math.min(drag.anchor, t), end: Math.min(Math.max(drag.anchor, t), view.duration), lanes: drag.lanes };
    time = Math.min(t, view.duration);
    syncMedia();
    drawTimeline();
    showTime();
  } else {
    drag.delta = t - drag.grab;
    drag.alt = e.altKey;
    if (Math.abs(drag.delta * pps) > 4) drag.moved = true;
    drawTimeline();
  }
}

function pointerUp(e: PointerEvent): void {
  const done = drag;
  drag = null;
  timelineCanvas().releasePointerCapture(e.pointerId);
  if (!done) return;
  if (done.kind === "overlay") {
    if (done.moved) void send({ op: "setOverlayRange", id: done.id, start: done.start, end: done.end });
    else drawTimeline();
    return;
  }
  if (done.kind === "range") select(selection);
  else if (done.kind === "move" && done.moved) void finishMove(done.delta, done.alt || e.altKey);
  else drawTimeline();
}

function wheel(e: WheelEvent): void {
  if (!view) return;
  e.preventDefault();
  const box = timelineCanvas().getBoundingClientRect();
  if (e.ctrlKey) zoomBy(e.deltaY < 0 ? 1.25 : 0.8, e.clientX - box.left);
  else {
    scrollX += (Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY) * 0.8;
    clampScroll();
    drawTimeline();
  }
}

function keyDown(e: KeyboardEvent): void {
  if (!videoEditorIsOpen() || !view) return;
  // (o editor fica com o teclado: nada chega aos atalhos do editor de imagem)
  e.stopPropagation();
  if (exporting) {
    if (e.key === "Escape") void invoke("video_edit_export_cancel");
    e.preventDefault();
    return;
  }
  // (a escrever num campo, ou a gravar a narração: só o Espaço e o Esc contam, e param-na)
  if ((e.target as HTMLElement).closest("#ve-lane-menu, #ve-canvas-menu")) return;
  if (view.narrating) {
    if (e.key === " " || e.key === "Escape") endNarration();
    e.preventDefault();
    return;
  }
  const ctrl = e.ctrlKey || e.metaKey;
  const key = e.key.toLowerCase();
  const frame = 1 / view.fps;
  let handled = true;
  if (key === " ") play(!playing);
  else if (key === "escape") {
    if (selection) select(null);
    else closeVideoEditor();
  } else if (ctrl && key === "z") void send({ op: e.shiftKey ? "redo" : "undo" });
  else if (ctrl && key === "y") void send({ op: "redo" });
  else if (ctrl && key === "c") void copy();
  else if (ctrl && key === "v") void paste(!e.shiftKey);
  else if (ctrl && key === "s") void saveAs("mp4");
  else if ((key === "delete" || key === "backspace") && selectedOverlay && !selection) void removeOverlay(selectedOverlay);
  else if (key === "a" && !ctrl) host.annotate(view, time);
  else if (key === "delete" || key === "backspace") void cut(!e.shiftKey);
  else if (key === "b") void split();
  else if (key === "i") select({ start: time, end: selection && selection.end > time ? selection.end : view.duration, lanes: selection?.lanes ?? editableLanes() });
  else if (key === "o") select({ start: selection && selection.start < time ? selection.start : 0, end: time, lanes: selection?.lanes ?? editableLanes() });
  else if (key === "arrowleft") setTime(time - (e.shiftKey ? 1 : frame));
  else if (key === "arrowright") setTime(time + (e.shiftKey ? 1 : frame));
  else if (key === "home") setTime(0);
  else if (key === "end") setTime(view.duration);
  else if (key === "+" || key === "=") zoomBy(1.4);
  else if (key === "-") zoomBy(1 / 1.4);
  else if (key === "0") fitZoom();
  else handled = false;
  if (handled) e.preventDefault();
}

// ---- Guardar

function setExporting(on: boolean, label = ""): void {
  exporting = on;
  $("ve-progress").hidden = !on;
  $("ve-progress-label").textContent = label;
  $<HTMLProgressElement>("ve-progress-bar").value = 0;
}

async function saveAs(format: "mp4" | "gif" | "audio"): Promise<void> {
  if (!view || exporting) return;
  $("ve-save-menu").hidden = true;
  let destination: string | null = null;
  if (format !== "mp4") {
    const extension = format === "gif" ? "gif" : "m4a";
    destination = await save({ defaultPath: `${view.stem}.${extension}`, filters: [{ name: format === "gif" ? L("GIF animado") : L("Áudio"), extensions: [extension] }] });
    if (!destination) return;
  }
  play(false);
  setExporting(true, format === "mp4" ? L("A guardar o vídeo…") : format === "gif" ? L("A guardar o GIF…") : L("A guardar o áudio…"));
  try {
    const result = await invoke<{ path: string | null }>("video_edit_export", { format, destination });
    setExporting(false);
    if (result.path !== null && format === "mp4") {
      // o vídeo novo fica na biblioteca e abre-se aqui
      host.libraryChanged();
      await openVideoEditor(result.path);
    }
  } catch (err) {
    setExporting(false);
    host.showError(String(err));
  }
}

// ---- Abrir e fechar

export function videoEditorIsOpen(): boolean {
  return !$("veditor").hidden;
}

/// O vídeo que o editor tem aberto (o caminho do pacote).
export function videoEditorPath(): string | null {
  return videoEditorIsOpen() ? (view?.path ?? null) : null;
}

export function closeVideoEditor(): void {
  if (exporting) return;
  stopMedia();
  narrationAt = null;
  const video = $<HTMLVideoElement>("ve-video");
  video.removeAttribute("src");
  video.load();
  dropMedia();
  view = null;
  selection = null;
  $("veditor").hidden = true;
  void invoke("video_edit_close");
}

async function loadWaves(path: string): Promise<void> {
  let list: LaneWave[];
  try {
    list = await invoke<LaneWave[]>("video_edit_waves");
  } catch (err) {
    if (view?.path === path) host.showError(String(err));
    return;
  }
  // (entretanto pode ter-se fechado o editor, ou aberto outro vídeo)
  if (view?.path !== path) return;
  for (const w of list) {
    const key = waveKey(w.track, w.media);
    if (waves.has(key)) continue;
    const audio = new Audio(convertFileSrc(w.audio));
    audio.preload = "auto";
    waves.set(key, { track: w.track, peaks: Uint8Array.from(w.peaks), perSecond: w.perSecond, audio });
  }
  $("ve-loading").hidden = true;
  syncMedia();
  drawTimeline();
}

/// Abre um vídeo da biblioteca no editor. Devolve `false` se este sistema ainda não edita vídeo (quem chamou abre
/// então o leitor simples).
export async function openVideoEditor(path: string): Promise<boolean> {
  let next: EditorView;
  try {
    next = await invoke<EditorView>("video_edit_open", { path });
  } catch (err) {
    if (String(err) === "sem-editor") return false;
    host.showError(`${L("Não foi possível abrir o vídeo")}: ${String(err)}`);
    return true;
  }
  stopMedia();
  dropMedia();
  narrationAt = null;
  view = next;
  time = 0;
  selection = null;
  selectedOverlay = null;
  drawings = [];
  setExporting(false);
  $("veditor").hidden = false;
  $("ve-loading").hidden = false;
  const video = $<HTMLVideoElement>("ve-video");
  video.muted = true;
  video.src = convertFileSrc(next.media);
  setIcon($("ve-play"), "play");
  ensureMedia();
  refresh();
  fitZoom();
  void loadWaves(next.path);
  if (next.overlays.length > 0) void host.redrawAnnotations(next);
  return true;
}

export function initVideoEditor(h: VideoEditorHost): void {
  host = h;
  const on = (id: string, run: () => void) => $(id).addEventListener("click", run);
  on("ve-close", closeVideoEditor);
  on("ve-play", () => play(!playing));
  on("ve-undo", () => void send({ op: "undo" }));
  on("ve-redo", () => void send({ op: "redo" }));
  on("ve-cut-join", () => void cut(true));
  on("ve-cut-gap", () => void cut(false));
  on("ve-split", () => void split());
  on("ve-copy", () => void copy());
  on("ve-paste", () => void paste(true));
  on("ve-zoom-out", () => zoomBy(1 / 1.4));
  on("ve-zoom-in", () => zoomBy(1.4));
  on("ve-zoom-fit", fitZoom);
  on("ve-reveal", () => {
    if (view) void invoke("library_reveal", { path: view.path }).catch((err) => host.showError(String(err)));
  });
  on("ve-save", () => {
    $("ve-save-menu").hidden = !$("ve-save-menu").hidden;
  });
  on("ve-save-mp4", () => void saveAs("mp4"));
  on("ve-save-gif", () => void saveAs("gif"));
  on("ve-save-audio", () => void saveAs("audio"));
  on("ve-progress-cancel", () => void invoke("video_edit_export_cancel"));
  on("ve-reverse", () => void reverse());
  on("ve-canvas-button", showCanvasMenu);
  on("ve-annotate", () => {
    if (view && !exporting && !view.narrating) host.annotate(view, time);
  });
  timelineCanvas().addEventListener("dblclick", (e) => {
    // duplo clique numa anotação: abre o modo «Anotar» num instante em que ela está à vista
    const box = timelineCanvas().getBoundingClientRect();
    const note = overlayAt(e.clientX - box.left, e.clientY - box.top);
    if (!view || !note || exporting) return;
    if (time < note.overlay.start || time >= note.overlay.end) setTime(note.overlay.start);
    host.annotate(view, time);
  });
  $<HTMLVideoElement>("ve-video").addEventListener("seeked", drawOverlays);
  new ResizeObserver(() => {
    if (videoEditorIsOpen()) layoutStage();
  }).observe($("ve-stage"));
  on("ve-speed", () => {
    $("ve-speed-menu").hidden = !$("ve-speed-menu").hidden;
  });
  on("ve-audio", () => {
    $("ve-audio-menu").hidden = !$("ve-audio-menu").hidden;
  });
  on("ve-import-music", () => void importMusic());
  on("ve-narrate", () => void toggleNarration());
  const speeds = $("ve-speed-menu");
  for (const rate of RATES) {
    const item = document.createElement("button");
    item.type = "button";
    item.dataset.noL = "";
    item.textContent = `${String(rate).replace(".", ",")}×`;
    item.addEventListener("click", () => void setRate(rate));
    speeds.append(item);
  }
  const canvas = timelineCanvas();
  canvas.addEventListener("pointerdown", pointerDown);
  canvas.addEventListener("pointermove", pointerMove);
  canvas.addEventListener("pointerup", pointerUp);
  canvas.addEventListener("wheel", wheel, { passive: false });
  window.addEventListener("keydown", keyDown, true);
  window.addEventListener("resize", () => {
    if (videoEditorIsOpen()) drawTimeline();
  });
  document.addEventListener("pointerdown", (e) => {
    const target = e.target as HTMLElement;
    if (!target.closest("#ve-save, #ve-save-menu")) $("ve-save-menu").hidden = true;
    if (!target.closest("#ve-speed, #ve-speed-menu")) $("ve-speed-menu").hidden = true;
    if (!target.closest("#ve-audio, #ve-audio-menu")) $("ve-audio-menu").hidden = true;
    if (!target.closest("#ve-lane-menu")) $("ve-lane-menu").hidden = true;
    if (!target.closest("#ve-canvas-button, #ve-canvas-menu")) $("ve-canvas-menu").hidden = true;
  });
  $<HTMLVideoElement>("ve-video").addEventListener("error", () => {
    if (view) host.showError(L("Este vídeo não pôde ser reproduzido."));
  });
  void listen<number>("video-export-progress", (e) => {
    $<HTMLProgressElement>("ve-progress-bar").value = e.payload;
  });
}
