// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Um aviso por cima da janela, com título, texto, notas opcionais, uma caixa de seleção opcional e botões.
// Substitui os alertas do sistema onde é preciso mais do que «sim» e «não».

export interface SheetButton {
  id: string;
  label: string;
  primary?: boolean;
  danger?: boolean;
  /// O aviso continua aberto depois deste botão (por exemplo «Copiar relatório»).
  stays?: boolean;
  /// O botão que Esc aciona.
  cancel?: boolean;
}

export interface SheetOptions {
  title: string;
  text?: string;
  /// Texto longo numa zona com rolagem (as notas de uma versão).
  notes?: string;
  checkbox?: { label: string; enabled: boolean };
  /// Uma caixa para escrever (por exemplo um nome), já com este texto.
  input?: string;
  buttons: SheetButton[];
  /// Chamado a cada botão que não fecha o aviso.
  onStay?: (id: string) => void;
}

export interface SheetAnswer {
  button: string;
  checked: boolean;
  /// O que ficou escrito na caixa (vazio se o aviso não a tem).
  text: string;
}

let open: { root: HTMLElement; cancel: () => void } | null = null;

export function alertIsOpen(): boolean {
  return open !== null;
}

/// Esc: aciona o botão de cancelar do aviso aberto.
export function cancelAlert(): void {
  open?.cancel();
}

export function showSheet(options: SheetOptions): Promise<SheetAnswer> {
  open?.cancel();
  return new Promise((resolve) => {
    const root = document.createElement("div");
    root.className = "sheet alert";
    const panel = document.createElement("div");
    panel.className = "sheet-panel alert-panel";
    panel.setAttribute("role", "alertdialog");
    root.append(panel);

    const title = document.createElement("h2");
    title.textContent = options.title;
    panel.append(title);
    if (options.text) {
      const text = document.createElement("p");
      text.className = "alert-text";
      text.textContent = options.text;
      panel.append(text);
    }
    if (options.notes) {
      const notes = document.createElement("pre");
      notes.className = "alert-notes";
      notes.dataset.noL = "";
      notes.textContent = options.notes;
      panel.append(notes);
    }
    let field: HTMLInputElement | null = null;
    if (options.input !== undefined) {
      field = document.createElement("input");
      field.type = "text";
      field.className = "alert-input";
      field.value = options.input;
      field.spellcheck = false;
      panel.append(field);
    }
    let box: HTMLInputElement | null = null;
    if (options.checkbox) {
      const label = document.createElement("label");
      label.className = "alert-check";
      box = document.createElement("input");
      box.type = "checkbox";
      box.disabled = !options.checkbox.enabled;
      const span = document.createElement("span");
      span.textContent = options.checkbox.label;
      label.append(box, span);
      panel.append(label);
    }
    const row = document.createElement("div");
    row.className = "alert-buttons";
    const finish = (id: string) => {
      root.remove();
      open = null;
      resolve({ button: id, checked: box?.checked ?? false, text: field?.value ?? "" });
    };
    for (const b of options.buttons) {
      const button = document.createElement("button");
      button.type = "button";
      button.dataset.id = b.id;
      button.textContent = b.label;
      if (b.primary) button.classList.add("primary");
      if (b.danger) button.classList.add("danger");
      button.addEventListener("click", () => (b.stays ? options.onStay?.(b.id) : finish(b.id)));
      row.append(button);
    }
    panel.append(row);
    document.body.append(root);
    const cancel = options.buttons.find((b) => b.cancel) ?? options.buttons[options.buttons.length - 1];
    open = { root, cancel: () => finish(cancel.id) };
    if (field) {
      // Enter na caixa aciona o botão principal
      const main = options.buttons.find((b) => b.primary) ?? options.buttons[0];
      field.addEventListener("keydown", (e) => {
        if (e.key === "Enter") finish(main.id);
      });
      field.focus();
      field.select();
    } else {
      (row.querySelector<HTMLButtonElement>("button.primary") ?? row.querySelector("button"))?.focus();
    }
  });
}

/// Um aviso simples com um só botão.
export async function showMessage(title: string, text: string, close: string): Promise<void> {
  await showSheet({ title, text, buttons: [{ id: "close", label: close, primary: true, cancel: true }] });
}
