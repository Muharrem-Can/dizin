#!/usr/bin/env bash
# llama-server'ı manifest'teki sabit etikete göre indirir ve Tauri sidecar adlandırmasıyla yerleştirir.
# Kullanım: scripts/fetch-llama-server.sh [target-triple]
# NOT: GitHub "latest" release binary içermeyen bir etiket dönebilir; her zaman manifest'teki b-etiketi kullanılır.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MANIFEST="$ROOT/models/manifest.json"
TRIPLE="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
TAG=$(python3 -c "import json;print(json.load(open('$MANIFEST'))['llama_server']['tag'])")
BASE=$(python3 -c "import json;print(json.load(open('$MANIFEST'))['llama_server']['base_url'])")
ASSET=$(python3 -c "import json;print(json.load(open('$MANIFEST'))['llama_server']['assets']['$TRIPLE'])")
OUT="$ROOT/apps/desktop/src-tauri/binaries"
TMP="$(mktemp -d)"
echo "→ $TAG / $TRIPLE / $ASSET"
curl -fL --retry 3 -o "$TMP/$ASSET" "$BASE$ASSET"
mkdir -p "$OUT"
case "$ASSET" in
  *.tar.gz) tar -xzf "$TMP/$ASSET" -C "$TMP" ;;
  *.zip) unzip -q "$TMP/$ASSET" -d "$TMP" ;;
esac
BIN=$(find "$TMP" -type f \( -name llama-server -o -name llama-server.exe \) | head -1)
[ -n "$BIN" ] || { echo "llama-server bulunamadı"; exit 1; }
EXT=""; [[ "$BIN" == *.exe ]] && EXT=".exe"
cp "$BIN" "$OUT/llama-server-$TRIPLE$EXT"
# Paylaşımlı kütüphaneler. macOS: llama-server @rpath/libX.0.dylib ister (LC_RPATH=@loader_path). Symlink'ler
# paketlemede sorun çıkardığı için her bağımlılık bağlantı adıyla gerçek dosya olarak kopyalanır (cp -L).
# Paket düzeni için (binary Contents/MacOS, dylib'ler Contents/Frameworks) ek rpath eklenir ve ad-hoc yeniden imzalanır;
# Faz 5'te Developer ID ile gerçek imza + notarization yapılır.
D="$(dirname "$BIN")"
case "$TRIPLE" in
  *apple-darwin)
    for name in $(otool -L "$BIN" | grep -o '@rpath/[^ ]*' | sed 's#@rpath/##'); do cp -L "$D/$name" "$OUT/$name"; done
    install_name_tool -add_rpath "@executable_path/../Frameworks" "$OUT/llama-server-$TRIPLE"
    codesign -s - -f "$OUT/llama-server-$TRIPLE"
    ;;
  *windows*)
    cp "$D"/*.dll "$OUT/" ;;
  *linux*)
    for f in "$D"/libllama*.so* "$D"/libggml*.so* "$D"/libmtmd*.so*; do [ -e "$f" ] && cp -L "$f" "$OUT/$(basename "$f")"; done ;;
esac
chmod +x "$OUT/llama-server-$TRIPLE$EXT"
echo "✓ $OUT/llama-server-$TRIPLE$EXT"
ls -la "$OUT"
rm -rf "$TMP"
