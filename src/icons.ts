// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Os ícones da interface: desenhados para o Toth, em traço, numa grelha de 24×24. Herdam a cor do texto.

const ICONS = {
  // barra principal
  capture: '<path d="M4 8V6a2 2 0 0 1 2-2h2M16 4h2a2 2 0 0 1 2 2v2M20 16v2a2 2 0 0 1-2 2h-2M8 20H6a2 2 0 0 1-2-2v-2"/><circle cx="12" cy="12" r="3.2"/>',
  open: '<path d="M3 7a2 2 0 0 1 2-2h4l2 2.5h8a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>',
  export: '<path d="M12 15V4M8 8l4-4 4 4M5 13v5a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2v-5"/>',
  undo: '<path d="M9 14 4 9l5-5M4 9h10a6 6 0 0 1 0 12h-3"/>',
  redo: '<path d="m15 14 5-5-5-5M20 9H10a6 6 0 0 0 0 12h3"/>',
  library: '<rect x="3" y="3" width="7.5" height="7.5" rx="1.5"/><rect x="13.5" y="3" width="7.5" height="7.5" rx="1.5"/><rect x="3" y="13.5" width="7.5" height="7.5" rx="1.5"/><rect x="13.5" y="13.5" width="7.5" height="7.5" rx="1.5"/>',
  prefs: '<path d="M4 7h9M17 7h3M4 17h3M11 17h9"/><circle cx="15" cy="7" r="2"/><circle cx="9" cy="17" r="2"/>',
  // ferramentas
  select: '<path d="m5 3 14 7.5-6 1.9L10.5 19z"/>',
  arrow: '<path d="M5 19 19 5M10 5h9v9"/>',
  line: '<path d="M5 19 19 5"/>',
  text: '<path d="M5 6.5V4h14v2.5M12 4v16M9 20h6"/>',
  callout: '<path d="M5 4h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2h-7l-5 4v-4H5a2 2 0 0 1-2-2V6a2 2 0 0 1 2-2z"/>',
  rect: '<rect x="3.5" y="5.5" width="17" height="13" rx="1.5"/>',
  ellipse: '<ellipse cx="12" cy="12" rx="8.5" ry="6.5"/>',
  step: '<circle cx="12" cy="12" r="8.5"/><path d="M10.5 9.5 12.5 8v8"/>',
  highlight: '<path d="M4 20h6M14.5 4.5l5 5L11 18H6v-5z"/>',
  blur: '<rect x="4" y="4" width="16" height="16" rx="1.5"/><path d="M4 9.33h16M4 14.67h16M9.33 4v16M14.67 4v16"/>',
  gaussian: '<path d="M12 3.5c3.5 4 6 6.8 6 10a6 6 0 0 1-12 0c0-3.2 2.5-6 6-10z"/>',
  stamp: '<path d="M9.5 4.8a2.5 2.5 0 0 1 5 0c0 1.9-1.3 2.9-1.3 5V12h4.3a2 2 0 0 1 2 2v3h-15v-3a2 2 0 0 1 2-2h4.3V9.8c0-2.1-1.3-3.1-1.3-5z"/><path d="M5 20.5h14"/>',
  repair: '<rect x="2.500" y="8" width="19" height="8" rx="4" transform="rotate(-45 12 12)"/><path d="M9.200 9.200l5.600 5.600M12 10.600v.1M10.600 12h.1M13.400 12h.1M12 13.400v.1"/>',
  alignLeft: '<path d="M4 3v18"/><rect x="8" y="6" width="12" height="4.5" rx="1" fill="currentColor" stroke-width="1"/><rect x="8" y="13.5" width="7" height="4.5" rx="1" fill="currentColor" stroke-width="1"/>',
  alignCenter: '<path d="M12 3v18"/><rect x="5" y="6" width="14" height="4.5" rx="1" fill="currentColor" stroke-width="1"/><rect x="8" y="13.5" width="8" height="4.5" rx="1" fill="currentColor" stroke-width="1"/>',
  alignRight: '<path d="M20 3v18"/><rect x="4" y="6" width="12" height="4.5" rx="1" fill="currentColor" stroke-width="1"/><rect x="9" y="13.5" width="7" height="4.5" rx="1" fill="currentColor" stroke-width="1"/>',
  alignTop: '<path d="M3 4h18"/><rect x="6" y="8" width="4.5" height="12" rx="1" fill="currentColor" stroke-width="1"/><rect x="13.5" y="8" width="4.5" height="7" rx="1" fill="currentColor" stroke-width="1"/>',
  alignMiddle: '<path d="M3 12h18"/><rect x="6" y="5" width="4.5" height="14" rx="1" fill="currentColor" stroke-width="1"/><rect x="13.5" y="8" width="4.5" height="8" rx="1" fill="currentColor" stroke-width="1"/>',
  alignBottom: '<path d="M3 20h18"/><rect x="6" y="4" width="4.5" height="12" rx="1" fill="currentColor" stroke-width="1"/><rect x="13.5" y="9" width="4.5" height="7" rx="1" fill="currentColor" stroke-width="1"/>',
  distributeH: '<path d="M4 3v18M20 3v18"/><rect x="9.5" y="7" width="5" height="10" rx="1" fill="currentColor" stroke-width="1"/>',
  distributeV: '<path d="M3 4h18M3 20h18"/><rect x="7" y="9.5" width="10" height="5" rx="1" fill="currentColor" stroke-width="1"/>',
  chevronDown: '<path d="m6 9 6 6 6-6"/>',
  chevronUp: '<path d="m6 15 6-6 6 6"/>',
  area: '<path d="M4 9V6a2 2 0 0 1 2-2h3M15 4h3a2 2 0 0 1 2 2v3M20 15v3a2 2 0 0 1-2 2h-3M9 20H6a2 2 0 0 1-2-2v-3M12 4v.1M12 20v.1M4 12h.1M20 12h.1"/>',
  fill: '<path d="M10.500 3.500 19 12l-6.500 6.500a2.100 2.100 0 0 1-3 0L4.500 13.500a2.100 2.100 0 0 1 0-3zM8 6 5.500 3.500M5 13h13"/><path d="M20.500 15.500c1 1.400 1.500 2.300 1.500 3a1.500 1.500 0 0 1-3 0c0-.700.500-1.600 1.500-3z"/>',
  cutout: '<circle cx="6" cy="6" r="2.500"/><circle cx="6" cy="18" r="2.500"/><path d="M8 7.500 20 18M8 16.500 20 6"/>',
  areaRect: '<rect x="4" y="5" width="16" height="14" rx="1.500" stroke-dasharray="3 2.500"/>',
  areaEllipse: '<ellipse cx="12" cy="12" rx="8.500" ry="7" stroke-dasharray="3 2.500"/>',
  wand: '<path d="m4 20 11-11M14 4v2M14 12v2M9 9h2M17 9h2M10.500 5.500l1.200 1.200M17.500 5.500l-1.200 1.200M17.500 12.500l-1.200-1.200"/>',
  canvas: '<rect x="3" y="5" width="18" height="14" rx="2"/><path d="M7 12V9h3M17 12v3h-3"/>',
  // camadas e painéis
  eye: '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.8"/>',
  eyeOff: '<path d="M2.5 12S6 5.5 12 5.5 21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12z"/><circle cx="12" cy="12" r="2.8"/><path d="m4 4 16 16"/>',
  trash: '<path d="M4 7h16M9 7V4.5h6V7M6.5 7l1 12.5h9l1-12.5M10 11v5M14 11v5"/>',
  rotateLeft: '<path d="M5 9a8 8 0 1 1-1 5M4 4v5h5"/>',
  straighten: '<path d="M3 19h18"/><rect x="6" y="7" width="12" height="8" rx="1.5"/>',
  rotateRight: '<path d="M19 9a8 8 0 1 0 1 5M20 4v5h-5"/>',
  search: '<circle cx="10.5" cy="10.5" r="6.5"/><path d="M15.5 15.5 21 21"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  minus: '<path d="M5 12h14"/>',
  // seleção da captura e rolagem
  scroll: '<path d="M12 3v18M8.5 6.5 12 3l3.5 3.5M8.5 17.5 12 21l3.5-3.5M3 9h4M3 15h4M17 9h4M17 15h4"/>',
  ocr: '<path d="M4 8V6a2 2 0 0 1 2-2h2M16 4h2a2 2 0 0 1 2 2v2M20 16v2a2 2 0 0 1-2 2h-2M8 20H6a2 2 0 0 1-2-2v-2M8.5 10V8.5h7V10M12 8.5v7M10.5 15.5h3"/>',
  close: '<path d="m6 6 12 12M18 6 6 18"/>',
  check: '<path d="m5 12.5 4.5 4.5L19 7.5"/>',
  pause: '<path d="M9 5v14M15 5v14"/>',
  play: '<path d="m8 5 11 7-11 7z"/>',
  lock: '<rect x="5" y="10.500" width="14" height="10" rx="2"/><path d="M8 10.500V7.500a4 4 0 0 1 8 0v3"/>',
  unlock: '<rect x="5" y="10.500" width="14" height="10" rx="2"/><path d="M8 10.500V7.500a4 4 0 0 1 7.600-1.700"/>',
  split: '<path d="M12 3v18M4 7h5v10H4zM15 7h5v10h-5z"/>',
  cutJoin: '<path d="M3 7h6v10H3zM15 7h6v10h-6zM10.500 12h3M11.500 10l-1.500 2 1.500 2M12.500 10l1.500 2-1.500 2"/>',
  cutGap: '<path d="M3 7h5v10H3zM16 7h5v10h-5z"/><path d="M10.500 7v10M13.500 7v10" stroke-dasharray="2 2.500"/>',
  copy: '<rect x="8" y="8" width="12" height="12" rx="2"/><path d="M16 8V6a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v8a2 2 0 0 0 2 2h2"/>',
  paste: '<rect x="5" y="5" width="14" height="16" rx="2"/><path d="M9 5V4a1 1 0 0 1 1-1h4a1 1 0 0 1 1 1v1M9 12h6M9 16h4"/>',
  speed: '<path d="M4.500 17a8.500 8.500 0 1 1 15 0M12 13l4-5"/><circle cx="12" cy="13.500" r="1.200" fill="currentColor"/>',
  reverse: '<path d="M20 12H5M10 6l-6 6 6 6M20 6v12"/>',
  music: '<path d="M9 18V6l10-2v12"/><circle cx="6.500" cy="18" r="2.500"/><circle cx="16.500" cy="16" r="2.500"/>',
  video: '<rect x="3" y="6" width="12.5" height="12" rx="2"/><path d="m15.5 10.5 5.5-3v9l-5.5-3z"/>',
  record: '<circle cx="12" cy="12" r="8.5"/><circle cx="12" cy="12" r="4" fill="currentColor"/>',
  stop: '<rect x="6" y="6" width="12" height="12" rx="1.5" fill="currentColor"/>',
  speaker: '<path d="M4 9.5v5h3.5L12 18.500V5.500L7.500 9.500zM15.500 9a4.200 4.200 0 0 1 0 6M18 6.500a7.800 7.800 0 0 1 0 11"/>',
  speakerOff: '<path d="M4 9.5v5h3.5L12 18.500V5.500L7.500 9.500zM16 9.500l5 5M21 9.500l-5 5"/>',
  mic: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.500 11.500a6.500 6.500 0 0 0 13 0M12 18v3M9 21h6"/>',
  // a barra do vídeo
  frameBack: '<path d="M6 5v14M19 6 9.500 12 19 18z"/>',
  frameForward: '<path d="M18 5v14M5 6l9.500 6L5 18z"/>',
  frameImage: '<rect x="3" y="5" width="18" height="14" rx="2"/><circle cx="8.500" cy="10" r="1.500"/><path d="m4 17 5-4.500 3.500 3 3-2.500L21 17"/>',
  gif: '<rect x="2.500" y="6" width="19" height="12" rx="2"/><path d="M9.500 10.300A2 2 0 1 0 9.700 13.500V12.200H8.300M12.500 9.500v5M15.500 14.500v-5h2.700M15.500 12.200h2"/>',
  clip: '<rect x="3" y="6" width="12.500" height="12" rx="2"/><path d="m15.500 10.500 5.500-3v9l-5.500-3zM9.250 9.500v5M6.750 12h5"/>',
  micOff: '<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.500 11.500a6.500 6.500 0 0 0 13 0M12 18v3M9 21h6M4 4l16 16"/>',
} as const;

export type IconName = keyof typeof ICONS;

/// O ícone como texto SVG (para `innerHTML`).
export function iconSvg(name: IconName): string {
  return `<svg class="icon" viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">${ICONS[name]}</svg>`;
}

/// Põe o ícone no botão. O texto que o botão tinha passa a ser o nome acessível (e a dica, se não tiver outra);
/// com `keepLabel`, o texto fica visível ao lado do ícone.
export function setIcon(button: HTMLElement, name: IconName, keepLabel = false): void {
  const label = button.dataset.label ?? (button.textContent?.trim() || button.title);
  button.dataset.label = label;
  button.dataset.icon = name;
  button.classList.add("icon-button");
  button.classList.toggle("with-label", keepLabel);
  if (label) {
    button.setAttribute("aria-label", label);
    if (!button.title) button.title = label;
  }
  button.innerHTML = iconSvg(name) + (keepLabel ? `<span class="icon-label"></span>` : "");
  if (keepLabel) button.querySelector(".icon-label")!.textContent = label;
}

/// Põe ícones em todos os elementos com `data-icon` (os botões escritos no HTML).
export function applyIcons(root: ParentNode = document): void {
  for (const el of root.querySelectorAll<HTMLElement>("[data-icon]")) {
    const name = el.dataset.icon as IconName;
    if (name in ICONS) setIcon(el, name, el.dataset.iconLabel !== undefined);
  }
}
