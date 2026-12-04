// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// A barra da captura com rolagem: o tamanho já juntado, avisos, e pausa, «Concluir» e «Cancelar».
// Os textos são os do Mac (ScrollCapture.swift).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { L, initLanguage } from "./i18n";
import { applyIcons, setIcon } from "./icons";

interface ScrollStatus {
  width: number;
  height: number;
  frames: number;
  health: "ok" | "tooFast" | "limit";
  paused: boolean;
  /// Concluiu-se sem nada juntado; `true` se houve capturas que não alinharam.
  single: boolean | null;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let status: ScrollStatus | null = null;

/// O título e o detalhe para cada estado, e a cor do detalhe.
export function texts(s: ScrollStatus): { headline: string; detail: string; tone: "" | "info" | "warning" } {
  const size = L("%d × %d px · %d capturas", s.width, s.height, s.frames);
  if (s.single !== null) return { headline: "Não foi possível juntar as capturas", detail: "", tone: "" };
  if (s.paused) {
    return {
      headline: s.frames < 2 ? L("Em pausa") : L("Em pausa · %d × %d px · %d capturas", s.width, s.height, s.frames),
      detail: "Clique em ▶ e continue a rolar a partir de uma zona já capturada.",
      tone: "info",
    };
  }
  if (s.frames < 2) {
    return s.health === "tooFast"
      ? { headline: "Role a janela como quiser", detail: "Não consegui alinhar as imagens: role mais devagar ou volte atrás.", tone: "warning" }
      : { headline: "Role a janela como quiser", detail: "Para qualquer lado; pode voltar atrás. Depois clique em ✓.", tone: "" };
  }
  if (s.health === "tooFast") return { headline: size, detail: "Rolou depressa demais: volte um pouco atrás para retomar.", tone: "warning" };
  if (s.health === "limit") return { headline: size, detail: "Tamanho máximo atingido.", tone: "warning" };
  return { headline: size, detail: "Continue a rolar; clique em ✓ para criar a imagem.", tone: "" };
}

function show(s: ScrollStatus): void {
  status = s;
  const t = texts(s);
  $("headline").textContent = t.headline;
  const detail = $("detail");
  detail.textContent = t.detail;
  detail.className = t.tone;
  const asking = s.single !== null;
  for (const id of ["pause", "finish", "cancel"]) $(id).hidden = asking;
  $("question").hidden = !asking;
  if (asking) {
    $("question-text").textContent = s.single
      ? "A janela rolou, mas as imagens não alinharam (rolou depressa demais, ou o conteúdo mudou enquanto rolava). Pode tentar de novo, rolando mais devagar, ou guardar só a captura simples."
      : "Não detetei nenhuma rolagem na área escolhida. Confirme que rola dentro da área marcada a azul. Pode tentar de novo ou guardar só a captura simples.";
  }
  const pause = $<HTMLButtonElement>("pause");
  pause.title = s.paused ? L("Retomar") : L("Pausar");
  pause.dataset.label = pause.title;
  setIcon(pause, s.paused ? "play" : "pause");
}

async function start(): Promise<void> {
  await initLanguage();
  applyIcons();
  await listen<ScrollStatus>("scroll-status", (e) => show(e.payload));
  show(await invoke<ScrollStatus>("scroll_status"));
  $("pause").addEventListener("click", () => void invoke("scroll_pause", { paused: !(status?.paused ?? false) }));
  $("finish").addEventListener("click", () => void invoke("scroll_finish"));
  $("cancel").addEventListener("click", () => void invoke("scroll_cancel"));
  $("cancel2").addEventListener("click", () => void invoke("scroll_cancel"));
  $("retry").addEventListener("click", () => void invoke("scroll_retry"));
  $("single").addEventListener("click", () => void invoke("scroll_save_single"));
  window.addEventListener("contextmenu", (e) => e.preventDefault());
}

start().catch((err) => {
  $("headline").textContent = String(err);
});
