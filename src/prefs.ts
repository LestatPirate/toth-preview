// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Preferências: atalho de captura (grava-se carregando na combinação), pasta das capturas e sombra das janelas.

import { invoke } from "@tauri-apps/api/core";
import { ask, message, open } from "@tauri-apps/plugin-dialog";
import { checkUpdates, confirmAndUninstall, showLatestCrash } from "./extras";
import { L } from "./i18n";
import { isMac } from "./platform";

export interface KeyCombo {
  ctrl: boolean;
  alt: boolean;
  shift: boolean;
  meta: boolean;
  code: string;
  label: string;
}

interface SettingsView {
  shortcut: KeyCombo;
  shortcutShown: string;
  defaultShortcutShown: string;
  shortcutIsDefault: boolean;
  windowShadow: boolean;
  capturePointer: boolean;
  folder: string;
  folderShown: string;
  folderIsDefault: boolean;
  language: "system" | "pt" | "en";
  languageEffective: "pt" | "en";
  updateAutoCheck: boolean;
  version: string;
}

interface IconChoices {
  selected: string;
  choices: { id: string; label: string }[];
}

interface FolderChange {
  result: { moved: number; failed: string[] };
  oldFolder: string;
  settings: SettingsView;
}

export interface PrefsHost {
  showError(message: string): void;
  /// A pasta das capturas mudou: a captura aberta (se estava lá) passa a estar na pasta nova.
  folderChanged(oldFolder: string, newFolder: string): void;
  /// O idioma mudou: a janela volta a carregar-se para o mostrar (e reabre as Preferências).
  languageChanged(): void;
  /// O ícone da app mudou. No Mac a app reinicia (o Stage Manager só vai buscar o ícone quando a app abre).
  iconChanged(): void;
}

const DEFAULT_COMBO: KeyCombo = { ctrl: true, alt: false, shift: true, meta: false, code: "Digit4", label: "4" };
const HINT = "Use Ctrl, Alt ou a tecla Windows (ou uma tecla de função). Evite combinações que o Windows já usa, como Alt+Tab ou Win+Shift+S.";

const $ = <T extends HTMLElement>(id: string): T => document.getElementById(id) as T;

let host: PrefsHost;
let settings: SettingsView | null = null;
let recording = false;

/// Texto da tecla para mostrar, a partir do evento do teclado.
export function keyLabel(e: { code: string; key: string }): string {
  const special: Record<string, string> = {
    Space: "Espaço",
    Enter: "Enter",
    Tab: "Tab",
    Backspace: "Backspace",
    Delete: "Delete",
    Home: "Home",
    End: "End",
    PageUp: "PgUp",
    PageDown: "PgDn",
    ArrowLeft: "←",
    ArrowRight: "→",
    ArrowUp: "↑",
    ArrowDown: "↓",
    PrintScreen: "PrtSc",
    Insert: "Insert",
  };
  if (special[e.code]) return special[e.code];
  if (/^F\d{1,2}$/.test(e.code)) return e.code;
  if (e.code.startsWith("Digit")) return e.code.slice(5);
  if (e.code.startsWith("Key")) return e.code.slice(3);
  if (e.code.startsWith("Numpad")) return `Num ${e.code.slice(6)}`;
  return e.key.length === 1 ? e.key.toUpperCase() : "";
}

/// A dica do botão «Capturar» diz o atalho em vigor (o mesmo nos dois sistemas: Ctrl+Shift+4, no Mac ⌃⇧4).
export function showCaptureShortcut(shown: string): void {
  $("capture").title = L("Capturar uma região do ecrã (%@)", shown);
}

function show(message: string | null = null): void {
  if (!settings) return;
  showCaptureShortcut(settings.shortcutShown);
  const button = $<HTMLButtonElement>("prefs-shortcut");
  button.textContent = recording ? L("Carregue na nova combinação…") : settings.shortcutShown;
  button.classList.toggle("recording", recording);
  const reset = $<HTMLButtonElement>("prefs-shortcut-reset");
  reset.textContent = L("Repor padrão (%@)", settings.defaultShortcutShown);
  reset.disabled = settings.shortcutIsDefault && !recording;
  const note = $("prefs-shortcut-note");
  note.textContent = message ?? L(HINT);
  note.classList.toggle("warning", message !== null);
  // (o caminho corta-se pelo início quando não cabe; a marca mantém os sinais como «~» no sítio)
  $("prefs-folder").textContent = `\u200E${settings.folderShown}`;
  $("prefs-folder").title = settings.folder;
  $<HTMLButtonElement>("prefs-folder-reset").disabled = settings.folderIsDefault;
  $<HTMLInputElement>("prefs-shadow").checked = settings.windowShadow;
  $<HTMLInputElement>("prefs-pointer").checked = settings.capturePointer;
  $("prefs-pointer-section").hidden = !isMac;
  for (const b of $("prefs-language").querySelectorAll<HTMLButtonElement>("button")) {
    b.setAttribute("aria-pressed", String(b.dataset.language === settings.language));
  }
  $<HTMLInputElement>("prefs-update-auto").checked = settings.updateAutoCheck;
  $("prefs-version").textContent = L("Versão %@", settings.version);
}

/// As miniaturas dos ícones da aplicação; a escolhida fica marcada. Clicar numa escolhe-a.
async function showIcons(): Promise<void> {
  const icons = await invoke<IconChoices>("app_icons");
  const row = $("prefs-icons");
  row.replaceChildren();
  for (const choice of icons.choices) {
    const tile = document.createElement("button");
    tile.type = "button";
    tile.className = "icon-tile";
    tile.dataset.choice = choice.id;
    tile.title = L(choice.label);
    tile.setAttribute("aria-pressed", String(choice.id === icons.selected));
    const img = document.createElement("img");
    img.alt = "";
    img.draggable = false;
    const name = document.createElement("span");
    name.textContent = L(choice.label);
    tile.append(img, name);
    tile.addEventListener("click", async () => {
      if (choice.id === icons.selected) return;
      const done = await invoke("select_app_icon", { id: choice.id }).then(() => true, (err) => (host.showError(String(err)), false));
      await showIcons();
      if (done) host.iconChanged();
    });
    row.append(tile);
    void invoke<ArrayBuffer | number[]>("app_icon_image", { id: choice.id }).then((raw) => {
      const bytes = raw instanceof ArrayBuffer ? new Uint8Array(raw) : Uint8Array.from(raw);
      img.src = URL.createObjectURL(new Blob([bytes.buffer as ArrayBuffer], { type: "image/png" }));
    });
  }
}

async function chooseIcon(): Promise<void> {
  const picked = await open({ multiple: false, title: L("Escolha a imagem a usar como ícone do Toth"), filters: [{ name: L("Imagens"), extensions: ["png", "jpg", "jpeg", "bmp", "gif", "webp"] }] });
  if (typeof picked !== "string") return;
  const done = await invoke("import_app_icon", { path: picked }).then(() => true, (err) => (host.showError(String(err)), false));
  await showIcons();
  if (done) host.iconChanged();
}

/// O ícone escolhido (para o autoteste).
export function selectedIcon(): string | null {
  return $("prefs-icons").querySelector<HTMLElement>(`[aria-pressed="true"]`)?.dataset.choice ?? null;
}

function setRecording(on: boolean): void {
  if (recording === on) return;
  recording = on;
  // enquanto se grava, o atalho atual fica desligado: carregar nele não dispara uma captura
  void invoke("suspend_shortcut", { on });
}

/// Valida, regista no sistema e só então guarda. Em caso de erro, o atalho anterior continua válido e a gravação
/// continua, para tentar outra combinação.
export async function applyShortcut(combo: KeyCombo): Promise<string | null> {
  try {
    settings = await invoke<SettingsView>("set_shortcut", { combo });
    setRecording(false);
    show();
    return null;
  } catch (err) {
    show(String(err));
    return String(err);
  }
}

function onRecordKey(e: KeyboardEvent): void {
  if (!recording) return;
  // engole a tecla: não escreve nem aciona atalhos enquanto se grava
  e.preventDefault();
  e.stopImmediatePropagation();
  if (e.key === "Escape") {
    setRecording(false);
    show();
    return;
  }
  if (["Control", "Shift", "Alt", "Meta"].includes(e.key)) return;
  const label = keyLabel(e);
  if (!label) {
    show("Esta tecla não pode ser usada.");
    return;
  }
  void applyShortcut({ ctrl: e.ctrlKey, alt: e.altKey, shift: e.shiftKey, meta: e.metaKey, code: e.code, label });
}

/// Depois de confirmar, move tudo para a pasta nova (`null` = a pasta por omissão).
async function moveTo(path: string | null, shown: string): Promise<void> {
  if (!settings) return;
  const count = await invoke<number>("folder_item_count");
  const detail =
    count === 0
      ? "A pasta atual não tem capturas. A partir de agora as novas ficam na pasta escolhida."
      : `${count} itens (capturas, vídeos, edições e carimbos) vão ser movidos de ${settings.folderShown} para a nova pasta. Nada é apagado antes de estar no destino.`;
  const yes = await ask(detail, { title: `Mover as capturas para ${shown}?`, okLabel: "Mover", cancelLabel: "Cancelar" });
  if (!yes) return;
  try {
    const change = await invoke<FolderChange>("change_folder", { path });
    settings = change.settings;
    show();
    host.folderChanged(change.oldFolder, change.settings.folder);
    if (change.result.failed.length > 0) {
      await message(`Ficaram na pasta antiga (já existiam no destino ou não puderam ser movidos):\n${change.result.failed.join("\n")}`, {
        title: "Alguns itens não foram movidos",
        kind: "warning",
      });
    }
  } catch (err) {
    host.showError(`Não foi possível mudar de pasta: ${String(err)}`);
  }
}

async function chooseFolder(): Promise<void> {
  const picked = await open({ directory: true, multiple: false, title: "Escolha a pasta onde o Toth guarda as capturas, vídeos e carimbos" });
  if (typeof picked === "string" && settings && picked !== settings.folder) await moveTo(picked, picked);
}

export function prefsAreOpen(): boolean {
  return !$("prefs").hidden;
}

export async function openPrefs(): Promise<void> {
  try {
    settings = await invoke<SettingsView>("get_settings");
  } catch (err) {
    host.showError(String(err));
    return;
  }
  $("prefs").hidden = false;
  show();
  await showIcons();
}

export function closePrefs(): void {
  // fechar cancela a gravação
  setRecording(false);
  $("prefs").hidden = true;
}

export function currentSettings(): SettingsView | null {
  return settings;
}

export function initPrefs(h: PrefsHost): void {
  host = h;
  $("prefs-close").addEventListener("click", closePrefs);
  $("prefs-shortcut").addEventListener("click", () => {
    setRecording(!recording);
    show();
  });
  $("prefs-shortcut-reset").addEventListener("click", () => {
    setRecording(false);
    void applyShortcut(DEFAULT_COMBO);
  });
  // na fase de captura: apanha a combinação antes dos atalhos do editor
  window.addEventListener("keydown", onRecordKey, true);
  for (const b of $("prefs-language").querySelectorAll<HTMLButtonElement>("button")) {
    b.addEventListener("click", async () => {
      if (!settings || b.dataset.language === settings.language) return;
      const before = settings.languageEffective;
      const after = await invoke<string>("set_language", { choice: b.dataset.language });
      settings = await invoke<SettingsView>("get_settings");
      show();
      if (after !== before) host.languageChanged();
    });
  }
  $("prefs-icon-choose").addEventListener("click", () => void chooseIcon());
  $("prefs-update-auto").addEventListener("change", async () => {
    await invoke("set_update_auto", { on: $<HTMLInputElement>("prefs-update-auto").checked }).catch((err) => host.showError(String(err)));
    settings = await invoke<SettingsView>("get_settings");
    show();
  });
  $("prefs-update-now").addEventListener("click", () => void checkUpdates(true));
  $("prefs-crash").addEventListener("click", () => void showLatestCrash());
  $("prefs-uninstall").addEventListener("click", () => void confirmAndUninstall());
  $("prefs-folder-change").addEventListener("click", () => void chooseFolder());
  $("prefs-folder-reset").addEventListener("click", () => void moveTo(null, "a pasta por omissão"));
  $("prefs-shadow").addEventListener("change", async () => {
    try {
      settings = await invoke<SettingsView>("set_window_shadow", { on: $<HTMLInputElement>("prefs-shadow").checked });
    } catch (err) {
      host.showError(String(err));
    }
    show();
  });
  $("prefs-pointer").addEventListener("change", async () => {
    try {
      settings = await invoke<SettingsView>("set_capture_pointer", { on: $<HTMLInputElement>("prefs-pointer").checked });
    } catch (err) {
      host.showError(String(err));
    }
    show();
  });
}
