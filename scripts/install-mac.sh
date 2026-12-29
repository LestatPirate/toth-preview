#!/bin/bash
# Copyright © 2026 Alex Felizardo.
# Licença MIT: ver LICENSE. MIT License: see LICENSE.
#
# Compila o Toth Preview, assina-o e instala-o em /Applications (só macOS, para testar no Mac do autor).
#
#   scripts/install-mac.sh            compila, assina e instala
#   scripts/install-mac.sh --no-build assina e instala o que já está compilado
#
# Assinatura: a identidade local «Toth Release Signing» (a do Toth para Mac: numa keychain própria, fora do
# repositório), se existir; senão fica a assinatura ad hoc da compilação. Com a identidade local o macOS reconhece
# todas as compilações como a mesma app: as permissões (gravação de ecrã, microfone) dadas uma vez mantêm-se. Com a
# assinatura ad hoc cada compilação é «outra app» e a permissão de ecrã tem de ser reposta (este guião trata disso).
#
#   SIGN_IDENTITY="…"                 outra identidade (da keychain de sessão)
#   TOTH_SIGN_KEYCHAIN_PASSWORD="…"   a palavra-passe da keychain própria (por omissão, a mesma do Toth para Mac)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
BUNDLE="$ROOT/target/release/bundle/macos/Toth Preview.app"
APP="/Applications/Toth Preview.app"
BUNDLE_ID="io.github.lestatpirate.toth.preview"
ENTITLEMENTS="$ROOT/src-tauri/Entitlements.plist"

if [ "${1:-}" != "--no-build" ]; then
  export PATH="/opt/homebrew/opt/rustup/bin:$PATH"
  echo "==> a compilar"
  npm run tauri build -- --bundles app
fi
[ -d "$BUNDLE" ] || { echo "não há pacote compilado em $BUNDLE" >&2; exit 1; }
[ -f "$ENTITLEMENTS" ] || { echo "falta $ENTITLEMENTS" >&2; exit 1; }

# a identidade: a indicada; senão a local «Toth Release Signing»; senão fica ad hoc
SIGN_IDENTITY="${SIGN_IDENTITY:-}"
SIGN_KEYCHAIN=""
if [ -z "$SIGN_IDENTITY" ]; then
  KC="$HOME/Library/Keychains/toth-signing.keychain-db"
  if [ -f "$KC" ] && security unlock-keychain -p "${TOTH_SIGN_KEYCHAIN_PASSWORD:-tothkc}" "$KC" 2>/dev/null; then
    FOUND="$(security find-identity -p codesigning "$KC" 2>/dev/null || true)"
    case "$FOUND" in *"Toth Release Signing"*) SIGN_IDENTITY="Toth Release Signing"; SIGN_KEYCHAIN="$KC" ;; esac
  fi
fi
STABLE=0
if [ -n "$SIGN_IDENTITY" ]; then
  echo "==> a assinar com «${SIGN_IDENTITY}»"
  if [ -n "$SIGN_KEYCHAIN" ]; then
    codesign --force --deep --options runtime --entitlements "$ENTITLEMENTS" --keychain "$SIGN_KEYCHAIN" --sign "$SIGN_IDENTITY" "$BUNDLE"
  else
    codesign --force --deep --options runtime --entitlements "$ENTITLEMENTS" --sign "$SIGN_IDENTITY" "$BUNDLE"
  fi
  STABLE=1
else
  echo "==> sem identidade local: fica a assinatura ad hoc (a permissão de ecrã vai ter de ser reposta)"
fi
codesign --verify --deep --strict "$BUNDLE"

echo "==> a fechar o Toth Preview"
osascript -e "tell application id \"$BUNDLE_ID\" to quit" >/dev/null 2>&1 || true
for _ in $(seq 1 40); do
  pgrep -f "$APP/Contents/MacOS" >/dev/null || break
  sleep 0.3
done
if pgrep -f "$APP/Contents/MacOS" >/dev/null; then echo "o Toth Preview não fechou: feche-o e repita" >&2; exit 1; fi

echo "==> a instalar em $APP"
if [ -d "$APP" ]; then
  # troca-se só o conteúdo, sem mover a pasta da app: o ícone fixado na Dock continua a apontar para ela
  rsync -a --delete "$BUNDLE/Contents/" "$APP/Contents/"
else
  ditto "$BUNDLE" "$APP"
fi
# (sem `--strict`: o ícone à escolha fica guardado na pasta da app, ao lado do conteúdo assinado, e a verificação
# estrita não o aceita; a assinatura do conteúdo continua válida)
codesign --verify --deep "$APP"

# a assinatura mudou de ad hoc para a identidade local (ou continua ad hoc): as permissões antigas já não valem
MARK="$HOME/Library/Application Support/$BUNDLE_ID/.assinatura"
# (o «requisito designado» é o que o macOS usa para reconhecer a app: com a identidade local é o identificador e o
# certificado, iguais em todas as compilações; ad hoc é o resumo do executável, diferente em cada uma)
SIGNED_AS="$(codesign -d -r- "$APP" 2>&1 | grep 'designated' || true)"
if [ "$STABLE" = 0 ] || [ "$(cat "$MARK" 2>/dev/null || true)" != "$SIGNED_AS" ]; then
  echo "==> a repor as permissões (a assinatura mudou): vai ser preciso autorizar de novo"
  tccutil reset ScreenCapture "$BUNDLE_ID" >/dev/null || true
  tccutil reset Microphone "$BUNDLE_ID" >/dev/null || true
  mkdir -p "$(dirname "$MARK")"
  printf '%s' "$SIGNED_AS" > "$MARK"
else
  echo "==> a mesma assinatura de antes: as permissões mantêm-se"
fi

# (para o Finder e a Dock irem buscar o ícone, se mudou: sem isto mostram o que têm guardado)
touch "$APP"
/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister -f "$APP" || true

open "$APP"
echo "==> instalado e aberto"
