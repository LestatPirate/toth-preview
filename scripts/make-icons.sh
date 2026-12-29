#!/bin/bash
# Copyright © 2026 Alex Felizardo.
# Licença MIT: ver LICENSE. MIT License: see LICENSE.
#
# Gera o ícone oficial em todos os tamanhos (só macOS): a pedra gravada (scripts/make-icon.swift) e, até 32 px, a
# versão simplificada (src-tauri/icons/src/pequeno.svg), que é a que se lê nesses tamanhos.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
TMP="$(mktemp -d)"
[ -n "$TMP" ] && [ -d "$TMP" ] || exit 1
trap 'rm -rf "$TMP"' EXIT

swiftc -O scripts/make-icon.swift -o "$TMP/make-icon"
"$TMP/make-icon" "$TMP/grande.png"
npx tauri icon "$TMP/grande.png" -o "$TMP/grande" >/dev/null
npx tauri icon src-tauri/icons/src/pequeno.svg -o "$TMP/pequeno" >/dev/null

for f in src-tauri/icons/*.png; do cp "$TMP/grande/$(basename "$f")" "$f"; done
for f in 32x32.png Square30x30Logo.png; do cp "$TMP/pequeno/$f" "src-tauri/icons/$f"; done

# macOS: .icns com os dois desenhos
SET="$TMP/icon.iconset"; mkdir "$SET"
for s in 16 32 128 256 512; do for k in 1 2; do
  px=$((s * k)); from="$TMP/grande.png"; name="icon_${s}x${s}"
  [ "$px" -le 32 ] && from="$TMP/pequeno/icon.png"
  [ "$k" = 2 ] && name="${name}@2x"
  sips -z "$px" "$px" "$from" --out "$SET/$name.png" >/dev/null
done; done
iconutil -c icns "$SET" -o src-tauri/icons/icon.icns

# Windows: .ico com os dois desenhos (trocam-se as imagens até 32 px)
python3 - "$TMP/grande/icon.ico" "$TMP/pequeno/icon.ico" src-tauri/icons/icon.ico <<'PY'
import struct, sys
def read(path):
    data = open(path, "rb").read()
    out = {}
    for i in range(struct.unpack_from("<H", data, 4)[0]):
        head = data[6 + 16 * i:22 + 16 * i]
        size, offset = struct.unpack_from("<II", head, 8)
        out[head[0] or 256] = (head[:8], data[offset:offset + size])
    return out
big, small = read(sys.argv[1]), read(sys.argv[2])
images = {s: (small if s <= 32 else big)[s] for s in big}
head, body, at = b"", b"", 6 + 16 * len(images)
for s in images:
    entry, data = images[s]
    head += entry + struct.pack("<II", len(data), at + len(body))
    body += data
open(sys.argv[3], "wb").write(struct.pack("<HHH", 0, 1, len(images)) + head + body)
print("ico:", sorted(images))
PY

# as imagens que a app usa a correr
sips -z 512 512 "$TMP/grande.png" --out src-tauri/appicons/original.png >/dev/null
sips -z 64 64 "$TMP/pequeno/icon.png" --out src-tauri/appicons/original-small.png >/dev/null
echo "ícones gerados"
