// Copyright © 2026 Alex Felizardo.
// Licença MIT: ver LICENSE. MIT License: see LICENSE.

// Atualizações, relatórios de falha e desinstalação: os avisos e o que cada botão faz. Os textos são os do Mac
// (Updater.swift, CrashReports.swift, Uninstaller.swift), com «Windows» e «Reciclagem» no lugar de «macOS» e «Lixo».

import { invoke } from "@tauri-apps/api/core";
import { L, locale } from "./i18n";
import { showMessage, showSheet } from "./sheet";

interface Release {
  tag: string;
  version: string;
  notes: string;
}

interface UpdateCheck {
  state: "available" | "upToDate" | "none";
  current: string;
  release: Release | null;
}

let checking = false;

/// Propõe a versão nova: atualizar agora, mais tarde (volta a propor na próxima verificação diária) ou ignorar.
export async function offerUpdate(current: string, release: Release): Promise<void> {
  const answer = await showSheet({
    title: L("Há uma versão nova do Toth: %@", release.version),
    text: L("Está a usar a versão %@. Quer atualizar agora? O Toth fecha e o instalador da versão nova abre; as suas capturas não são tocadas.", current),
    notes: release.notes.slice(0, 1400) || undefined,
    buttons: [
      { id: "skip", label: L("Ignorar esta versão") },
      { id: "later", label: L("Mais tarde"), cancel: true },
      { id: "now", label: L("Atualizar agora"), primary: true },
    ],
  });
  if (answer.button === "skip") {
    await invoke("skip_update", { tag: release.tag });
  } else if (answer.button === "now") {
    void showSheet({ title: L("A atualizar o Toth…"), text: L("A descarregar a versão %@", release.version), buttons: [] });
    try {
      await invoke("install_update");
    } catch (err) {
      const failed = await showSheet({
        title: L("Não foi possível atualizar"),
        text: `${String(err)}\n\n${L("Pode descarregar a versão manualmente na página das versões.")}`,
        buttons: [
          { id: "close", label: L("Fechar"), cancel: true },
          { id: "page", label: L("Abrir a página das versões"), primary: true },
        ],
      });
      if (failed.button === "page") await invoke("open_release_page");
    }
  }
}

/// Procura uma versão nova. `manual`: a pedido do utilizador (diz também quando não há nada ou quando falha);
/// senão é a verificação automática, que só fala se houver versão nova.
export async function checkUpdates(manual: boolean): Promise<void> {
  if (checking) return;
  checking = true;
  try {
    const check = await invoke<UpdateCheck>("check_updates", { manual });
    if (check.state === "available" && check.release) await offerUpdate(check.current, check.release);
    else if (check.state === "upToDate") await showMessage(L("O Toth está atualizado"), L("Está a usar a versão mais recente (%@).", check.current), L("Fechar"));
  } catch (err) {
    if (manual) await showMessage(L("Não foi possível procurar atualizações"), String(err), L("Fechar"));
  } finally {
    checking = false;
  }
}

interface CrashView {
  dateMs: number;
  version: string;
  failure: string;
}

/// Mostra o relatório de falha: ver, copiar, ou abrir um pedido no GitHub já preenchido com um resumo.
async function presentCrash(crash: CrashView, title: string): Promise<void> {
  const date = new Intl.DateTimeFormat(locale(), { dateStyle: "medium", timeStyle: "short" }).format(new Date(crash.dateMs));
  const answer = await showSheet({
    title,
    text: L(
      "O Toth guardou um relatório da falha (%@, versão %@). Nada é enviado automaticamente: pode vê-lo, copiá-lo ou abrir um pedido no GitHub já preenchido com um resumo, para a falha ser corrigida.",
      date,
      crash.version,
    ),
    notes: crash.failure || undefined,
    buttons: [
      { id: "view", label: L("Ver relatório"), stays: true },
      { id: "copy", label: L("Copiar relatório"), stays: true },
      { id: "close", label: L("Fechar"), cancel: true },
      { id: "issue", label: L("Abrir pedido no GitHub"), primary: true },
    ],
    onStay: (id) => void invoke(id === "view" ? "crash_open" : "crash_copy").catch(() => undefined),
  });
  if (answer.button === "issue") await invoke("crash_issue").catch(() => undefined);
}

/// Ao abrir a app: se ficou um relatório de falha por ver, avisa.
export async function checkCrashAtLaunch(): Promise<void> {
  const crash = await invoke<CrashView | null>("crash_latest", { unseenOnly: true }).catch(() => null);
  if (crash) await presentCrash(crash, L("O Toth fechou inesperadamente"));
}

/// «Ver o último relatório de falha…» nas Preferências.
export async function showLatestCrash(): Promise<void> {
  const crash = await invoke<CrashView | null>("crash_latest", { unseenOnly: false }).catch(() => null);
  if (crash) await presentCrash(crash, L("Último relatório de falha"));
  else await showMessage(L("Sem relatórios de falha"), L("O Toth não tem nenhum relatório de falha guardado."), L("Fechar"));
}

interface UninstallInfo {
  count: number;
  folderShown: string;
}

interface UninstallResult {
  capturesTrashed: boolean;
  capturesKept: number;
  folderShown: string;
  appRemoved: boolean;
}

/// «Desinstalar o Toth…»: pergunta, remove o que é da app e fecha-a. As capturas só saem se a caixa for marcada.
/// Devolve `false` se o utilizador cancelou.
export async function confirmAndUninstall(): Promise<boolean> {
  const info = await invoke<UninstallInfo>("uninstall_info");
  const answer = await showSheet({
    title: L("Desinstalar o Toth?"),
    text: L("O Toth é desinstalado e são removidas as preferências, os dados de suporte e as caches. Não fica nada no sistema."),
    checkbox: { label: L("Mover também as capturas para a Reciclagem (%d em %@)", info.count, info.folderShown), enabled: info.count > 0 },
    buttons: [
      { id: "cancel", label: L("Cancelar"), cancel: true },
      { id: "uninstall", label: L("Desinstalar"), danger: true },
    ],
  });
  if (answer.button !== "uninstall") return false;
  const result = await invoke<UninstallResult>("uninstall", { withCaptures: answer.checked });
  const lines: string[] = [];
  if (result.capturesTrashed) lines.push(L("As capturas foram para a Reciclagem; pode recuperá-las de lá."));
  else if (result.capturesKept > 0) lines.push(L("As suas capturas continuam em %@.", result.folderShown));
  if (!result.appRemoved) lines.push(L("Esta cópia do Toth não foi instalada com o instalador: apague você mesmo a pasta onde a tem."));
  await showMessage(L("O Toth foi desinstalado"), lines.join("\n\n"), L("Fechar"));
  await invoke("uninstall_quit");
  return true;
}
