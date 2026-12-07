// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Idioma da interface: português ou inglês. Como no Mac, as chaves são as próprias frases em português; em inglês
// procura-se a tradução (primeiro as frases próprias desta versão, depois o dicionário do Mac) e, se não houver,
// fica a frase em português.

import { invoke } from "@tauri-apps/api/core";
import extra from "./i18n/extra-en.json";
import mac from "./i18n/mac-en.json";
import { isMac, platformText } from "./platform";

export type Language = "pt" | "en";

const EN: Record<string, string> = { ...(mac as Record<string, string>), ...(extra as Record<string, string>) };
/// Atributos com texto para o utilizador.
const ATTRIBUTES = ["title", "placeholder", "aria-label"];

let current: Language = "pt";
let observer: MutationObserver | null = null;

export function language(): Language {
  return current;
}

/// O código para datas e números (`pt-PT` ou `en-US`, como no Mac).
export function locale(): string {
  return current === "en" ? "en-US" : "pt-PT";
}

/// A frase no idioma em vigor. `%@` e `%d` são substituídos pelos argumentos, pela ordem.
export function L(key: string, ...args: (string | number)[]): string {
  const text = platformText(current === "en" ? (EN[key] ?? key) : key);
  if (args.length === 0) return text;
  let i = 0;
  return text.replace(/%[@d]/g, () => String(args[i++] ?? ""));
}

/// A tradução de um texto do ecrã, se for uma frase conhecida (os espaços à volta ficam como estão).
function translatedOnly(text: string): string | null {
  if (current !== "en") return null;
  const key = text.replace(/\s+/g, " ").trim();
  if (key.length === 0) return null;
  const found = EN[key];
  if (found === undefined || found === key) return null;
  return text.replace(/\S[\s\S]*\S|\S/, found);
}

/// O texto como deve aparecer: traduzido (em inglês) e com os nomes e teclas deste sistema. `null` se já está certo.
function translated(text: string): string | null {
  const out = platformText(translatedOnly(text) ?? text);
  return out === text ? null : out;
}

/// O texto dentro de `data-no-l` é do utilizador (nomes, anotações): nunca se traduz.
function isUserContent(node: Node): boolean {
  const el = node instanceof Element ? node : node.parentElement;
  return el?.closest("[data-no-l], textarea, script, style") != null;
}

function translateTree(root: Node): void {
  if (root instanceof Text) {
    if (isUserContent(root)) return;
    const t = translated(root.data);
    if (t !== null) root.data = t;
    return;
  }
  if (!(root instanceof Element) || isUserContent(root)) return;
  for (const name of ATTRIBUTES) {
    const value = root.getAttribute(name);
    const t = value ? translated(value) : null;
    if (t !== null) root.setAttribute(name, t);
  }
  for (const child of root.childNodes) translateTree(child);
}

/// Passa a interface para o idioma dado. Em inglês, tudo o que estiver no ecrã (e o que vier a aparecer) é
/// traduzido; voltar a português pede que a janela se recarregue.
export function applyLanguage(lang: Language): void {
  current = lang;
  document.documentElement.lang = lang;
  observer?.disconnect();
  observer = null;
  // (no Mac a passagem faz-se sempre: é ela que troca «Ctrl» por «⌘» e os nomes do sistema)
  if (lang !== "en" && !isMac) return;
  translateTree(document.documentElement);
  observer = new MutationObserver((records) => {
    for (const r of records) {
      if (r.type === "characterData" || r.type === "attributes") translateTree(r.target);
      else for (const node of r.addedNodes) translateTree(node);
    }
  });
  observer.observe(document.documentElement, { subtree: true, childList: true, characterData: true, attributes: true, attributeFilter: ATTRIBUTES });
}

/// Pergunta ao núcleo o idioma em vigor e aplica-o. Cada janela chama isto ao abrir.
export async function initLanguage(): Promise<Language> {
  try {
    applyLanguage(await invoke<Language>("get_language"));
  } catch {
    applyLanguage("pt");
  }
  return current;
}
