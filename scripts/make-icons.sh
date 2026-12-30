#!/bin/bash
# Copyright © 2026 Alex Felizardo.
# Licença MIT: ver LICENSE. MIT License: see LICENSE.
#
# Gera o ícone oficial em todos os tamanhos (só macOS): a pedra gravada, sem textura (scripts/make-icon.swift), com
# contorno médio a partir de 256 px e forte de 48 a 150 px (para não ficar borrada), e, até 32 px, a versão
# simplificada (src-tauri/icons/src/pequeno.svg), que é a que se lê nesses tamanhos. Todas com a faixa «BETA» em baixo
# (nos pequenos, só a faixa), que distingue o Toth Preview do Toth para Mac.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
TMP="$(mktemp -d)"
[ -n "$TMP" ] && [ -d "$TMP" ] || exit 1
trap 'rm -rf "$TMP"' EXIT

swiftc -O scripts/make-icon.swift -o "$TMP/make-icon"
"$TMP/make-icon" "$TMP/grande.png" 5 liso beta
"$TMP/make-icon" "$TMP/medio.png" 9 liso beta
# (a versão com textura, para o README, o site e a divulgação: não entra na app)
mkdir -p docs/brand
"$TMP/make-icon" "$TMP/textura.png" 5 beta
cp "$TMP/textura.png" docs/brand/TothPreview.png
sips -z 256 256 "$TMP/textura.png" --out docs/brand/TothPreview-256.png >/dev/null
npx tauri icon "$TMP/grande.png" -o "$TMP/grande" >/dev/null 2>&1
npx tauri icon "$TMP/medio.png" -o "$TMP/medio" >/dev/null 2>&1
npx tauri icon src-tauri/icons/src/pequeno.svg -o "$TMP/pequeno" >/dev/null 2>&1

for f in src-tauri/icons/*.png; do cp "$TMP/grande/$(basename "$f")" "$f"; done
for f in 64x64.png 128x128.png StoreLogo.png Square{44x44,71x71,89x89,107x107,142x142,150x150}Logo.png; do cp "$TMP/medio/$f" "src-tauri/icons/$f"; done
for f in 32x32.png Square30x30Logo.png; do cp "$TMP/pequeno/$f" "src-tauri/icons/$f"; done

# macOS: .icns só a partir de 64 px. Um desenho próprio de 16 ou 32 px sai dentro de uma moldura cinzenta (o macOS
# não lhe reconhece a forma, seja qual for a margem); sem eles, o sistema reduz o de 64 e não há moldura.
SET="$TMP/icon.iconset"; mkdir "$SET"
for s in 32 128 256 512; do for k in 1 2; do
  px=$((s * k)); [ "$px" -ge 64 ] || continue; from="$TMP/grande.png"; name="icon_${s}x${s}"
  [ "$px" -le 128 ] && from="$TMP/medio.png"
  [ "$k" = 2 ] && name="${name}@2x"
  sips -z "$px" "$px" "$from" --out "$SET/$name.png" >/dev/null
done; done
iconutil -c icns "$SET" -o src-tauri/icons/icon.icns

# Windows: .ico com os três desenhos
python3 - "$TMP/grande/icon.ico" "$TMP/medio/icon.ico" "$TMP/pequeno/icon.ico" src-tauri/icons/icon.ico <<'PY'
import struct, sys
def read(path):
    data = open(path, "rb").read()
    out = {}
    for i in range(struct.unpack_from("<H", data, 4)[0]):
        head = data[6 + 16 * i:22 + 16 * i]
        size, offset = struct.unpack_from("<II", head, 8)
        out[head[0] or 256] = (head[:8], data[offset:offset + size])
    return out
big, medium, small = (read(p) for p in sys.argv[1:4])
images = {s: (small if s <= 32 else medium if s <= 150 else big)[s] for s in big}
head, body, at = b"", b"", 6 + 16 * len(images)
for s in images:
    entry, data = images[s]
    head += entry + struct.pack("<II", len(data), at + len(body))
    body += data
open(sys.argv[4], "wb").write(struct.pack("<HHH", 0, 1, len(images)) + head + body)
print("ico:", sorted(images))
PY

# as imagens que a app usa a correr (barra de tarefas do Windows e Preferências: vêem-se pequenas, contorno forte)
sips -z 512 512 "$TMP/medio.png" --out src-tauri/appicons/original.png >/dev/null
sips -z 64 64 "$TMP/medio.png" --out src-tauri/appicons/original-menu.png >/dev/null
sips -z 64 64 "$TMP/pequeno/icon.png" --out src-tauri/appicons/original-small.png >/dev/null
echo "ícones gerados"
