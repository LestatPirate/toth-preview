// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// O que muda de um sistema para o outro nos textos: no Mac as teclas escrevem-se com os símbolos (⌘, ⇧, ⌥) e as coisas
// do sistema têm outros nomes (Finder, Lixo, barra de menus). As frases escrevem-se como no Windows e passam por aqui.

export const isMac = /Mac/i.test(navigator.userAgent);

/// Frases inteiras que no Mac são outras (a chave é a frase do Windows, em português ou já em inglês).
const MAC_PHRASES: Record<string, string> = {
  "Use Ctrl, Alt ou a tecla Windows (ou uma tecla de função). Evite combinações que o Windows já usa, como Alt+Tab ou Win+Shift+S.":
    "Use ⌃, ⌥ ou ⌘ (ou uma tecla de função). Evite combinações que o macOS já usa, como ⌘Tab ou ⇧⌘4.",
  "Use Ctrl, Alt or the Windows key (or a function key). Avoid combinations Windows already uses, such as Alt+Tab or Win+Shift+S.":
    "Use ⌃, ⌥ or ⌘ (or a function key). Avoid combinations macOS already uses, such as ⌘Tab or ⇧⌘4.",
  "Use também Ctrl, Alt ou a tecla Windows (ou uma tecla de função, como F5).": "Use também ⌃, ⌥ ou ⌘ (ou uma tecla de função, como F5).",
  "Also use Ctrl, Alt or the Windows key (or a function key, such as F5).": "Also use ⌃, ⌥ or ⌘ (or a function key, such as F5).",
  "O microfone não ligou. Confirme que há um microfone e que o Windows deixa as aplicações usá-lo (Definições › Privacidade e segurança › Microfone). O vídeo grava sem microfone.":
    "O microfone não ligou. Confirme que há um microfone e que o macOS deixa o Toth Preview usá-lo (Definições do Sistema › Privacidade e segurança › Microfone). O vídeo grava sem microfone.",
  "The microphone did not start. Check that there is a microphone and that Windows lets apps use it (Settings › Privacy & security › Microphone). The video records without microphone.":
    "The microphone did not start. Check that there is a microphone and that macOS lets Toth Preview use it (System Settings › Privacy & Security › Microphone). The video records without microphone.",
  "O ícone muda nas janelas do Toth, na barra de tarefas e na área de notificação. O ícone do atalho no menu Iniciar não muda.":
    "O ícone muda no Dock, no ⌘Tab, no Stage Manager e na barra de menus; a app no Finder fica com o mesmo ícone. O Toth reinicia para o mostrar.",
  "The icon changes on Toth's windows, on the taskbar and in the notification area. The Start menu shortcut icon does not change.":
    "The icon changes in the Dock, in ⌘Tab, in Stage Manager and in the menu bar; the app in the Finder gets the same icon. Toth restarts to show it.",
};

/// Palavras e teclas trocadas dentro de qualquer frase.
const MAC_WORDS: [RegExp, string][] = [
  [/Ctrl\+Shift\+/g, "⇧⌘"],
  [/Ctrl\+Alt\+/g, "⌥⌘"],
  [/Ctrl\+/g, "⌘"],
  [/Shift\+Delete/g, "⇧⌫"],
  [/\(Delete\)/g, "(⌫)"],
  [/Explorador/g, "Finder"],
  [/Explorer/g, "Finder"],
  [/a Reciclagem/g, "o Lixo"],
  [/Reciclagem/g, "Lixo"],
  [/Recycle Bin/g, "Trash"],
  [/idioma do Windows/g, "idioma do macOS"],
  [/the Windows language/g, "the macOS language"],
  [/instalados no Windows/g, "do macOS"],
  [/installed in Windows/g, "of macOS"],
  [/ícone da área de notificação/g, "ícone da barra de menus"],
  [/notification area icon/g, "menu bar icon"],
];

/// A frase como se escreve neste sistema (no Windows fica como está).
export function platformText(text: string): string {
  if (!isMac) return text;
  const key = text.replace(/\s+/g, " ").trim();
  const whole = MAC_PHRASES[key];
  if (whole !== undefined) return text.replace(/\S[\s\S]*\S|\S/, whole);
  let out = text;
  for (const [from, to] of MAC_WORDS) out = out.replace(from, to);
  return out;
}
