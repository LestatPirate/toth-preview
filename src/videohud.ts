// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// A barra da gravação de vídeo, só com ícones: gravar · pausar/retomar · parar · áudio do sistema · microfone ·
// cancelar. Os textos são os do Mac (VideoCapture.swift).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { L, initLanguage } from "./i18n";
import { applyIcons, setIcon } from "./icons";

interface VideoStatus {
  phase: "ready" | "starting" | "recording" | "paused" | "finishing";
  seconds: number;
  system: boolean;
  microphone: boolean;
  /// O microfone que o sistema tem escolhido (o que se grava).
  microphoneName: string | null;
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
  const starting = s.phase === "starting";
  const ready = s.phase === "ready" || starting;
  const record = $<HTMLButtonElement>("record");
  record.hidden = !ready;
  record.disabled = starting;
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
  microphone.title = (s.microphone ? L("Microfone: ligado") : L("Microfone: desligado")) + (s.microphoneName ? ` (${s.microphoneName})` : "");
  microphone.classList.toggle("off", !s.microphone);
  setIcon(microphone, s.microphone ? "mic" : "micOff");
  $("level").classList.toggle("off", !s.microphone);
  const busy = s.phase === "finishing";
  for (const id of ["pause", "stop", "cancel"]) $<HTMLButtonElement>(id).disabled = busy;
  for (const id of ["system", "microphone", "mics"]) $<HTMLButtonElement>(id).disabled = busy || starting;
  const message = $("message");
  message.hidden = !s.message;
  message.textContent = s.message ? L(s.message) + (s.detail ? ` (${s.detail})` : "") : "";
}

interface Microphone {
  id: string;
  name: string;
  selected: boolean;
}

/// O medidor: a altura segue o volume (em raiz, para os sons baixos também se verem).
function showLevel(level: number): void {
  const fill = $("level-fill");
  fill.style.height = `${Math.round(Math.min(1, Math.sqrt(Math.max(0, level))) * 100)}%`;
  // (quase no máximo: âmbar, a avisar que está perto de distorcer)
  fill.style.background = level > 0.9 ? "#f59e0b" : "#22c55e";
}

/// Abre ou fecha a lista de microfones (a barra cresce para a mostrar).
async function toggleMicrophones(open: boolean): Promise<void> {
  const list = $("mic-list");
  if (!open) {
    list.hidden = true;
    await invoke("video_microphone_menu", { rows: 0 });
    return;
  }
  const microphones = await invoke<Microphone[]>("video_microphones");
  list.replaceChildren(
    ...microphones.map((m) => {
      const item = document.createElement("button");
      item.type = "button";
      item.setAttribute("role", "menuitemradio");
      item.setAttribute("aria-checked", String(m.selected));
      item.textContent = m.name;
      item.title = m.name;
      item.addEventListener("click", () => {
        list.hidden = true;
        void invoke("video_microphone_select", { id: m.id });
      });
      return item;
    }),
  );
  await invoke("video_microphone_menu", { rows: microphones.length });
  list.hidden = false;
}

async function start(): Promise<void> {
  await initLanguage();
  applyIcons();
  await listen<VideoStatus>("video-status", (e) => show(e.payload));
  show(await invoke<VideoStatus>("video_status"));
  $("record").addEventListener("click", () => {
    // (apaga-se logo, antes de a app responder: vê-se que o clique contou)
    $<HTMLButtonElement>("record").disabled = true;
    void invoke("video_record");
  });
  $("pause").addEventListener("click", () => void invoke("video_pause"));
  $("stop").addEventListener("click", () => void invoke("video_stop"));
  $("cancel").addEventListener("click", () => void invoke("video_cancel"));
  $("system").addEventListener("click", () => void invoke("video_toggle", { source: "system" }));
  $("microphone").addEventListener("click", () => void invoke("video_toggle", { source: "microphone" }));
  await listen<number>("video-level", (e) => showLevel(e.payload));
  // (a escolha do microfone só aparece onde o sistema a permite)
  $("mics").hidden = (await invoke<Microphone[]>("video_microphones").catch(() => [])).length === 0;
  $("mics").addEventListener("click", () => void toggleMicrophones($("mic-list").hidden !== false));
  window.addEventListener("contextmenu", (e) => e.preventDefault());
}

start().catch((err) => {
  const message = $("message");
  message.hidden = false;
  message.textContent = String(err);
});
