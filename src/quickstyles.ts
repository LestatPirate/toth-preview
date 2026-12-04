// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Estilos rápidos: uma ferramenta com um estilo (e valores soltos, como o tamanho da letra) guardados com nome,
// para aplicar com um clique. Vivem nas preferências, fora das capturas. Segue `QuickStyles.swift`.

import { L } from "./i18n";
import { iconSvg, type IconName } from "./icons";
import type { MenuEntry } from "./library";
import { cssColor } from "./text";
import { TOOLS, type Tool } from "./tools";
import type { Style } from "./types";
import { defaultStyle } from "./types";

export interface QuickStyle {
  id: string;
  name: string;
  tool: Tool;
  style: Style;
  values: Record<string, number>;
}

export interface QuickHost {
  /// A ferramenta a que o estilo atual pertence (a do selecionado, ou a ativa), o estilo e o tamanho da letra;
  /// `null` se não há estilo para guardar (Mover, Selecionar, Tela, Texto da imagem).
  current(): { tool: Tool; style: Style; fontSize: number | null } | null;
  apply(q: QuickStyle): void;
  showMenu(x: number, y: number, entries: (MenuEntry | null)[]): void;
  /// Pede um nome ao utilizador (`null` se cancelar).
  askName(current: string): Promise<string | null>;
}

const KEY = "quickStyles.v1";
/// As ferramentas cujo estilo rápido guarda o tamanho da letra.
const WITH_FONT_SIZE: Tool[] = ["text", "callout", "rect", "ellipse"];

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let host: QuickHost;
let items: QuickStyle[] = [];

const newId = () => crypto.randomUUID().toUpperCase();

function styled(over: Partial<Style>, text: Partial<Style["text"]> = {}): Style {
  const base = defaultStyle();
  return { ...base, ...over, text: { ...base.text, ...text } };
}

/// Os que vêm de origem (a primeira vez, ou depois de «Repor»): exemplos do que se pode guardar.
export function starterStyles(): QuickStyle[] {
  return [
    { id: newId(), name: L("Seta vermelha grossa"), tool: "arrow", style: styled({ colorHex: "#FF3B30", lineWidth: 6 }), values: {} },
    { id: newId(), name: L("Seta azul fina"), tool: "arrow", style: styled({ colorHex: "#0A84FF", lineWidth: 3 }), values: {} },
    { id: newId(), name: L("Retângulo vermelho"), tool: "rect", style: styled({ colorHex: "#FF3B30", lineWidth: 4 }), values: {} },
    {
      id: newId(),
      name: L("Texto branco com fundo escuro"),
      tool: "text",
      style: styled({ colorHex: "#1C1C1E", fillHex: "#1C1C1E", lineVisible: false }, { bold: true, colorHex: "#FFFFFF" }),
      values: { fontSize: 22 },
    },
    { id: newId(), name: L("Etapa azul"), tool: "step", style: styled({ colorHex: "#0A84FF" }), values: {} },
    { id: newId(), name: L("Marcador amarelo"), tool: "highlight", style: styled({ colorHex: "#FFD60A", opacity: 0.4 }), values: {} },
  ];
}

function load(): QuickStyle[] {
  try {
    const stored = localStorage.getItem(KEY);
    if (stored) return JSON.parse(stored) as QuickStyle[];
  } catch {
    // (preferência ilegível: voltam os exemplos)
  }
  return starterStyles();
}

function save(): void {
  localStorage.setItem(KEY, JSON.stringify(items));
}

export function quickStyles(): QuickStyle[] {
  return items;
}

/// Tira os estilos rápidos que o critério apanhar (os autotestes limpam assim o que criaram).
export function purgeQuickStyles(match: (q: QuickStyle) => boolean): void {
  const kept = items.filter((q) => !match(q));
  if (kept.length === items.length) return;
  items = kept;
  save();
  refreshQuickStyles();
}

const sameStyle = (a: Style, b: Style) => JSON.stringify(a) === JSON.stringify(b);

/// Guarda o estilo atual como estilo rápido da ferramenta a que pertence. Devolve-o, ou `null` se não há o que guardar.
export function saveQuickStyle(): QuickStyle | null {
  const now = host.current();
  if (!now) return null;
  const title = TOOLS.find((t) => t.id === now.tool)?.title ?? now.tool;
  const values: Record<string, number> = {};
  if (WITH_FONT_SIZE.includes(now.tool) && now.fontSize !== null) values.fontSize = now.fontSize;
  const q: QuickStyle = { id: newId(), name: `${L(title)} ${items.filter((i) => i.tool === now.tool).length + 1}`, tool: now.tool, style: structuredClone(now.style), values };
  items.push(q);
  save();
  refreshQuickStyles();
  return q;
}

function swatch(q: QuickStyle, currentStyle: Style): HTMLButtonElement {
  const b = document.createElement("button");
  b.type = "button";
  b.className = "quick-swatch";
  b.dataset.id = q.id;
  b.title = q.name;
  b.style.background = cssColor(q.style.fillHex ?? q.style.colorHex);
  b.style.opacity = String(Math.max(0.35, q.style.opacity));
  b.style.color = cssColor(q.style.text.colorHex ?? (q.style.fillHex ? q.style.colorHex : "#FFFFFF"));
  if (sameStyle(currentStyle, q.style)) b.classList.add("current");
  b.innerHTML = iconSvg(q.tool as IconName);
  b.addEventListener("click", () => host.apply(q));
  b.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    host.showMenu(e.clientX, e.clientY, [
      {
        label: L("Atualizar com o estilo atual"),
        enabled: host.current()?.tool === q.tool,
        run: () => {
          const now = host.current();
          if (!now || now.tool !== q.tool) return;
          q.style = structuredClone(now.style);
          q.values = WITH_FONT_SIZE.includes(q.tool) && now.fontSize !== null ? { fontSize: now.fontSize } : {};
          save();
          refreshQuickStyles();
        },
      },
      {
        label: L("Mudar o nome…"),
        enabled: true,
        run: () =>
          void host.askName(q.name).then((name) => {
            const t = name?.trim();
            if (!t) return;
            q.name = t;
            save();
            refreshQuickStyles();
          }),
      },
      {
        label: L("Apagar"),
        enabled: true,
        run: () => {
          items = items.filter((i) => i.id !== q.id);
          save();
          refreshQuickStyles();
        },
      },
      null,
      {
        label: L("Repor os exemplos"),
        enabled: true,
        run: () => {
          items = starterStyles();
          save();
          refreshQuickStyles();
        },
      },
    ]);
  });
  return b;
}

/// Mostra os estilos rápidos da ferramenta do selecionado (ou da ativa); nada para as ferramentas sem estilo.
export function refreshQuickStyles(): void {
  const now = host.current();
  $("quick-styles").hidden = !now;
  if (!now) return;
  const title = TOOLS.find((t) => t.id === now.tool)?.title ?? now.tool;
  $("quick-title").textContent = L("Estilos rápidos: %@", L(title));
  const mine = items.filter((i) => i.tool === now.tool);
  $("quick-grid").replaceChildren(...mine.map((q) => swatch(q, now.style)));
  $("quick-empty").hidden = mine.length > 0;
}

export function initQuickStyles(h: QuickHost): void {
  host = h;
  items = load();
  $("quick-add").addEventListener("click", () => saveQuickStyle());
}
