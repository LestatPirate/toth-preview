// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// As dicas que aparecem ao parar o rato sobre um botão ou um controlo. Desenhadas por nós, porque as dicas do sistema
// (atributo `title`) não aparecem de forma fiável na janela da app no macOS. O texto continua a escrever-se em `title`;
// enquanto o rato está por cima, passa para `data-tip` (para a dica do sistema não aparecer também) e volta ao sair.
// Um elemento com a classe `tip-note` mostra como dica o seu próprio texto (as notas dos painéis, que ficam reduzidas
// a um «i»).

const DELAY_MS = 450;
/// Depois de uma dica ter aparecido, a seguinte aparece logo (enquanto se percorre uma barra de botões).
const WARM_MS = 600;

let bubble: HTMLDivElement | null = null;
let target: HTMLElement | null = null;
let timer = 0;
let lastHidden = 0;

function ensureBubble(): HTMLDivElement {
  if (bubble) return bubble;
  bubble = document.createElement("div");
  bubble.setAttribute("role", "tooltip");
  bubble.dataset.noL = "";
  Object.assign(bubble.style, {
    position: "fixed",
    zIndex: "1000",
    maxWidth: "280px",
    padding: "5px 9px",
    borderRadius: "6px",
    background: "rgba(28, 28, 31, 0.96)",
    color: "#f4f4f5",
    border: "1px solid rgba(255, 255, 255, 0.14)",
    boxShadow: "0 4px 16px rgba(0, 0, 0, 0.3)",
    font: "12px/1.4 system-ui, -apple-system, 'Segoe UI', sans-serif",
    whiteSpace: "pre-line",
    pointerEvents: "none",
    userSelect: "none",
    display: "none",
  } satisfies Partial<CSSStyleDeclaration>);
  document.body.append(bubble);
  return bubble;
}

function tipText(el: HTMLElement): string {
  if (el.classList.contains("tip-note")) return (el.textContent ?? "").replace(/\s+/g, " ").trim();
  return el.dataset.tip ?? "";
}

function show(): void {
  if (!target || !target.isConnected) return;
  const text = tipText(target);
  if (!text) return;
  const tip = ensureBubble();
  tip.textContent = text;
  tip.style.display = "block";
  tip.style.left = "0px";
  tip.style.top = "0px";
  const box = target.getBoundingClientRect();
  const size = tip.getBoundingClientRect();
  const margin = 6;
  let left = box.left + box.width / 2 - size.width / 2;
  left = Math.max(margin, Math.min(left, window.innerWidth - size.width - margin));
  let top = box.bottom + margin;
  if (top + size.height > window.innerHeight - margin) top = box.top - size.height - margin;
  tip.style.left = `${Math.round(left)}px`;
  tip.style.top = `${Math.round(Math.max(margin, top))}px`;
}

function leave(): void {
  window.clearTimeout(timer);
  if (bubble && bubble.style.display !== "none") {
    bubble.style.display = "none";
    lastHidden = performance.now();
  }
  if (target) {
    // o texto volta ao `title` (se entretanto o código não lhe deu outro)
    const kept = target.dataset.tip;
    if (kept !== undefined) {
      if (!target.hasAttribute("title")) target.setAttribute("title", kept);
      delete target.dataset.tip;
    }
    target = null;
  }
}

function enter(el: HTMLElement): void {
  leave();
  target = el;
  const title = el.getAttribute("title");
  if (title) {
    el.dataset.tip = title;
    el.removeAttribute("title");
  }
  if (!tipText(el)) return;
  timer = window.setTimeout(show, performance.now() - lastHidden < WARM_MS ? 60 : DELAY_MS);
}

/// Liga as dicas nesta janela.
export function initTooltips(): void {
  document.addEventListener("mouseover", (e) => {
    const el = (e.target as Element | null)?.closest?.<HTMLElement>("[title], [data-tip], .tip-note") ?? null;
    if (el === target) return;
    if (el) enter(el);
    else leave();
  });
  document.addEventListener("mouseleave", leave);
  for (const name of ["mousedown", "keydown", "wheel"]) document.addEventListener(name, () => {
    // a dica sai, mas o alvo fica: só volta a aparecer depois de o rato sair e voltar
    window.clearTimeout(timer);
    if (bubble) bubble.style.display = "none";
  }, true);
  window.addEventListener("blur", leave);
}
