// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// A janela «Texto da captura»: o texto reconhecido na área escolhida, já copiado. Pode corrigir-se, juntar-se numa
// só linha e copiar-se de novo.

import { invoke } from "@tauri-apps/api/core";
import { L, initLanguage } from "./i18n";

interface TextCaptureInfo {
  lines: string[];
  singleLine: boolean;
  problem: string | null;
  hasImage: boolean;
}

const text = document.getElementById("text") as HTMLTextAreaElement;
const single = document.getElementById("single") as HTMLInputElement;
const status = document.getElementById("status") as HTMLElement;
const preview = document.getElementById("preview") as HTMLImageElement;

let lines: string[] = [];
/// O texto já foi corrigido à mão: «Só uma linha» passa a aplicar-se ao texto como está.
let edited = false;

/// Junta as linhas: uma por linha, ou tudo numa só (espaços simples).
export function join(source: string[], singleLine: boolean): string {
  const clean = source.map((l) => l.replace(/^ +| +$/g, "")).filter((l) => l.length > 0);
  return singleLine ? clean.join(" ").split(" ").filter((w) => w.length > 0).join(" ") : clean.join("\n");
}

function say(message: string, warning = false): void {
  status.textContent = message;
  status.classList.toggle("warning", warning);
}

async function copy(): Promise<void> {
  try {
    await invoke("text_capture_copy", { text: text.value });
    if (text.value.length > 0) say(L("Copiado (%d letras)", [...text.value].length));
  } catch (err) {
    say(String(err), true);
  }
}

async function start(): Promise<void> {
  await initLanguage();
  const info = await invoke<TextCaptureInfo>("text_capture_info");
  lines = info.lines;
  single.checked = info.singleLine;
  text.value = join(lines, single.checked);
  if (info.hasImage) {
    const raw = await invoke<ArrayBuffer | number[]>("text_capture_image");
    const bytes = raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw);
    preview.src = URL.createObjectURL(new Blob([bytes.buffer as ArrayBuffer], { type: "image/png" }));
    preview.hidden = false;
  }
  if (info.problem) say(info.problem, true);
  else if (lines.length === 0) say(L("Não foi encontrado texto nesta área."), true);
  else say(L("Copiado (%d letras)", [...text.value].length)); // (o núcleo já o copiou ao reconhecer)

  text.addEventListener("input", () => {
    edited = true;
    say("");
  });
  single.addEventListener("change", () => {
    void invoke("text_capture_single_line", { on: single.checked });
    // já corrigido à mão: a junção aplica-se ao texto atual, sem perder as correções
    text.value = join(edited ? text.value.split("\n") : lines, single.checked);
    void copy();
  });
  document.getElementById("copy")!.addEventListener("click", () => void copy());
  document.getElementById("close")!.addEventListener("click", () => void invoke("text_capture_close"));
  window.addEventListener("keydown", (e) => {
    if (e.key === "Escape") void invoke("text_capture_close");
    else if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) void copy();
  });
  text.focus();
}

start().catch((err) => say(String(err), true));
