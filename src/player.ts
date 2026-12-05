// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// O leitor simples dos vídeos gravados: ver, mostrar na pasta e exportar o MP4. O editor de vídeo (a fase seguinte)
// vem ocupar este lugar.

import { convertFileSrc, invoke } from "@tauri-apps/api/core";
import { save } from "@tauri-apps/plugin-dialog";
import { L } from "./i18n";

interface VideoView {
  path: string;
  /// O ficheiro de vídeo dentro do pacote.
  media: string;
  stem: string;
  seconds: number | null;
  width: number | null;
  height: number | null;
}

export interface PlayerHost {
  showError(message: string): void;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let host: PlayerHost;
let current: VideoView | null = null;

export function isVideoPath(path: string): boolean {
  return path.toLowerCase().endsWith(".tothvideo");
}

/// A duração por extenso curto: `0:07`, `12:34`, `1:02:03`.
export function durationText(seconds: number): string {
  const s = Math.max(0, Math.round(seconds));
  const two = (n: number) => String(n).padStart(2, "0");
  return s >= 3600 ? `${Math.floor(s / 3600)}:${two(Math.floor(s / 60) % 60)}:${two(s % 60)}` : `${Math.floor(s / 60)}:${two(s % 60)}`;
}

export function playerIsOpen(): boolean {
  return !$("player").hidden;
}

/// O vídeo que o leitor tem aberto (o caminho do pacote).
export function playerPath(): string | null {
  return playerIsOpen() ? (current?.path ?? null) : null;
}

export function closePlayer(): void {
  const video = $<HTMLVideoElement>("player-video");
  video.pause();
  video.removeAttribute("src");
  video.load();
  $("player").hidden = true;
  current = null;
}

export async function openVideo(path: string): Promise<void> {
  let view: VideoView;
  try {
    view = await invoke<VideoView>("video_open", { path });
  } catch (err) {
    host.showError(`${L("Não foi possível abrir o vídeo")}: ${String(err)}`);
    return;
  }
  current = view;
  $("player-title").textContent = view.stem;
  const parts: string[] = [];
  if (view.seconds !== null) parts.push(durationText(view.seconds));
  if (view.width !== null && view.height !== null) parts.push(`${view.width} × ${view.height}`);
  $("player-info").textContent = parts.join(" · ");
  const video = $<HTMLVideoElement>("player-video");
  video.src = convertFileSrc(view.media);
  $("player").hidden = false;
}

async function exportVideo(): Promise<void> {
  if (!current) return;
  const extension = current.media.split(".").pop()?.toLowerCase() ?? "mp4";
  const destination = await save({ defaultPath: `${current.stem}.${extension}`, filters: [{ name: L("Vídeo"), extensions: [extension] }] });
  if (!destination) return;
  try {
    await invoke("video_export", { path: current.path, destination });
  } catch (err) {
    host.showError(String(err));
  }
}

export function initPlayer(h: PlayerHost): void {
  host = h;
  $("player-close").addEventListener("click", closePlayer);
  $("player-export").addEventListener("click", () => void exportVideo());
  $("player-reveal").addEventListener("click", () => {
    if (current) void invoke("library_reveal", { path: current.path }).catch((err) => host.showError(String(err)));
  });
  $<HTMLVideoElement>("player-video").addEventListener("error", () => {
    if (current) host.showError(L("Este vídeo não pôde ser reproduzido."));
  });
  // Esc fecha o leitor (antes de chegar aos atalhos do editor)
  window.addEventListener(
    "keydown",
    (e) => {
      if (e.key === "Escape" && playerIsOpen()) {
        e.stopPropagation();
        e.preventDefault();
        closePlayer();
      }
    },
    true,
  );
}
