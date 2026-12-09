// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// A lista de permissões: o que o sistema exige que o utilizador autorize (no macOS, a gravação de ecrã e o
// microfone), cada uma com o seu estado à vista (dada, em falta, recusada) e o botão que a resolve. Vê-se ao abrir a
// app e só aparece se faltar alguma coisa; num sistema sem permissões a pedir (o Windows) nunca aparece.

import { invoke } from "@tauri-apps/api/core";
import { L } from "./i18n";
import { iconSvg } from "./icons";

interface Permission {
  id: "screen" | "microphone";
  /// `granted` (dada), `ask` (ainda não foi pedida) ou `denied` (recusada ou desligada: muda-se nas Definições).
  state: "granted" | "ask" | "denied";
  required: boolean;
}

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

const TEXTS: Record<Permission["id"], { title: string; why: string }> = {
  screen: { title: "Gravação de ecrã", why: "Para capturar imagens e gravar vídeos do ecrã." },
  microphone: { title: "Microfone", why: "Só para gravar a sua voz num vídeo ou numa narração." },
};

let showError: (message: string) => void = () => undefined;
let timer: number | null = null;
/// A gravação de ecrã estava em falta quando a lista abriu: mesmo depois de ligada, só vale ao reiniciar a app.
let screenWasMissing = false;
/// Já se abriram as Definições para a gravação de ecrã: o passo seguinte é reiniciar.
let screenOpened = false;

/// Falta fazer alguma coisa? A gravação de ecrã, se não está dada; o microfone, só se ainda não foi pedido (quem o
/// recusou escolheu: não se volta a perguntar ao abrir).
function pending(list: Permission[]): boolean {
  return list.some((p) => (p.id === "screen" ? p.state !== "granted" : p.state === "ask"));
}

function button(label: string, run: () => void, primary = false, title = ""): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.textContent = L(label);
  if (title) b.title = L(title);
  if (primary) b.className = "primary";
  b.addEventListener("click", run);
  return b;
}

function request(id: Permission["id"]): void {
  if (id === "screen") screenOpened = true;
  void invoke("permission_request", { id })
    .catch((err) => showError(String(err)))
    .finally(() => void refresh());
}

function row(p: Permission): HTMLLIElement {
  const li = document.createElement("li");
  const needsRestart = p.id === "screen" && screenWasMissing && (p.state === "granted" || screenOpened);
  const done = p.state === "granted" && !needsRestart;
  const status = done ? "done" : p.state === "denied" && !p.required ? "off" : "todo";
  li.className = `perms-row perms-${status}`;

  const mark = document.createElement("span");
  mark.className = "perms-mark";
  mark.innerHTML = done ? iconSvg("check") : "";
  const text = document.createElement("div");
  text.className = "perms-text";
  const title = document.createElement("strong");
  title.textContent = L(TEXTS[p.id].title);
  const tag = document.createElement("span");
  tag.className = "perms-tag";
  tag.textContent = L(p.required ? "Necessária" : "Opcional");
  const why = document.createElement("span");
  why.className = "perms-why";
  why.textContent = L(TEXTS[p.id].why);
  const state = document.createElement("span");
  state.className = "perms-state";
  state.textContent = L(done ? "Autorizada" : needsRestart ? "Falta reiniciar o Toth" : p.state === "denied" && !p.required ? "Recusada" : "Em falta");
  title.append(tag);
  text.append(title, why, state);

  const actions = document.createElement("div");
  actions.className = "perms-actions";
  if (p.id === "screen" && !done) {
    if (needsRestart) {
      const hint = document.createElement("span");
      hint.className = "perms-hint";
      hint.textContent = L("Ligue o «Toth Preview» na lista das Definições e depois reinicie.");
      text.append(hint);
      actions.append(button("Reiniciar o Toth", () => void invoke("app_relaunch").catch((err) => showError(String(err))), true));
    }
    actions.append(button("Autorizar…", () => request("screen"), !needsRestart));
    actions.append(
      button(
        "Repor",
        () => {
          screenOpened = true;
          void invoke("screen_permission_reset")
            .then(() => invoke("permission_request", { id: "screen" }))
            .catch((err) => showError(String(err)))
            .finally(() => void refresh());
        },
        false,
        "Se o Toth Preview já aparece ligado nas Definições e continua em falta (acontece depois de uma atualização): apaga essa entrada e pede a permissão de novo.",
      ),
    );
  } else if (p.id === "microphone" && p.state === "ask") actions.append(button("Autorizar…", () => request("microphone"), true));
  else if (p.id === "microphone" && p.state === "denied") actions.append(button("Abrir as Definições", () => request("microphone")));
  li.append(mark, text, actions);
  return li;
}

async function refresh(): Promise<void> {
  if ($("perms").hidden) return;
  const list = await invoke<Permission[]>("permissions").catch(() => [] as Permission[]);
  $("perms-list").replaceChildren(...list.map(row));
  // tudo tratado (e sem reinício por fazer): a lista fecha-se sozinha
  const restart = screenWasMissing && list.some((p) => p.id === "screen" && (p.state === "granted" || screenOpened));
  if (!pending(list) && !restart) closePermissions();
}

export function closePermissions(): void {
  $("perms").hidden = true;
  if (timer !== null) window.clearInterval(timer);
  timer = null;
}

/// Revê as permissões e mostra a lista se faltar alguma (com `always`, mostra-a de qualquer maneira, se houver
/// permissões neste sistema).
export async function reviewPermissions(always = false): Promise<void> {
  const list = await invoke<Permission[]>("permissions").catch(() => [] as Permission[]);
  if (list.length === 0 || (!always && !pending(list))) return;
  if (!$("perms").hidden) return;
  screenWasMissing = list.some((p) => p.id === "screen" && p.state !== "granted");
  screenOpened = false;
  $("perms").hidden = false;
  await refresh();
  // (enquanto está à vista acompanha o que o utilizador vai fazendo nas Definições)
  timer = window.setInterval(() => void refresh(), 1500);
}

export function initPermissions(onError: (message: string) => void): void {
  showError = onError;
  $("perms-later").addEventListener("click", closePermissions);
}
