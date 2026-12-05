// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// A barra da gravação de vídeo, só com ícones: gravar · pausar/retomar · parar · áudio do sistema · microfone ·
// cancelar. Os textos são os do Mac (VideoCapture.swift).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { L, initLanguage } from "./i18n";
import { applyIcons, setIcon } from "./icons";

interface VideoStatus {
  phase: "ready" | "recording" | "paused" | "finishing";
  seconds: number;
  system: boolean;
  microphone: boolean;
  message: string | null;
  detail: string | null;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

/// O tempo gravado: `mm:ss` ou, a partir de uma hora, `h:mm:ss`.
export function clock(seconds: number): string {
  const s = Math.max(0, Math.floor(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${two(Math.floor(s / 60))}:${two(s % 60)}`;
}

function show(s: VideoStatus): void {
  const ready = s.phase === "ready";
  $("record").hidden = !ready;
  for (const id of ["time", "pause", "stop"]) $(id).hidden = ready;
  const time = $("time");
  time.textContent = clock(s.seconds);
  time.classList.toggle("paused", s.phase === "paused");
  const pause = $<HTMLButtonElement>("pause");
  pause.title = s.phase === "paused" ? L("Retomar") : L("Pausar");
  setIcon(pause, s.phase === "paused" ? "play" : "pause");
  const system = $<HTMLButtonElement>("system");
  system.title = s.system ? L("Áudio do sistema: ligado") : L("Áudio do sistema: desligado");
  system.classList.toggle("off", !s.system);
  setIcon(system, s.system ? "speaker" : "speakerOff");
  const microphone = $<HTMLButtonElement>("microphone");
  microphone.title = s.microphone ? L("Microfone: ligado") : L("Microfone: desligado");
  microphone.classList.toggle("off", !s.microphone);
  setIcon(microphone, s.microphone ? "mic" : "micOff");
  const busy = s.phase === "finishing";
  for (const id of ["pause", "stop", "system", "microphone", "cancel"]) $<HTMLButtonElement>(id).disabled = busy;
  const message = $("message");
  message.hidden = !s.message;
  message.textContent = s.message ? L(s.message) + (s.detail ? ` (${s.detail})` : "") : "";
}

async function start(): Promise<void> {
  await initLanguage();
  applyIcons();
  await listen<VideoStatus>("video-status", (e) => show(e.payload));
  show(await invoke<VideoStatus>("video_status"));
  $("record").addEventListener("click", () => void invoke("video_record"));
  $("pause").addEventListener("click", () => void invoke("video_pause"));
  $("stop").addEventListener("click", () => void invoke("video_stop"));
  $("cancel").addEventListener("click", () => void invoke("video_cancel"));
  $("system").addEventListener("click", () => void invoke("video_toggle", { source: "system" }));
  $("microphone").addEventListener("click", () => void invoke("video_toggle", { source: "microphone" }));
  window.addEventListener("contextmenu", (e) => e.preventDefault());
}

start().catch((err) => {
  const message = $("message");
  message.hidden = false;
  message.textContent = String(err);
});
