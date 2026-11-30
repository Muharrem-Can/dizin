#!/usr/bin/env bash
# PDFium paylaşımlı kütüphanesini (bblanchon/pdfium-binaries) manifest'teki sabit etikete göre indirir ve
# apps/desktop/src-tauri/binaries/ altına koyar. dizin-extract çalışma anında bu dizini (geliştirmede,
# debug derlemede) ya da DIZIN_PDFIUM_DIR / <app data>/bin dizinini arar; kütüphane yoksa PDF'ler
# `needs_pdfium` işaretiyle atlanır, uygulama çalışmaya devam eder.
# Kullanım: scripts/fetch-pdfium.sh [target-triple]
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
MANIFEST="$ROOT/models/manifest.json"
TRIPLE="${1:-$(rustc -vV | sed -n 's/^host: //p')}"
TAG=$(python3 -c "import json;print(json.load(open('$MANIFEST'))['pdfium']['tag'])")
BASE=$(python3 -c "import json;print(json.load(open('$MANIFEST'))['pdfium']['base_url'])")
ASSET=$(python3 -c "import json;print(json.load(open('$MANIFEST'))['pdfium']['assets']['$TRIPLE'])")
LIB=$(python3 -c "import json;print(json.load(open('$MANIFEST'))['pdfium']['library']['$TRIPLE'])")
OUT="$ROOT/apps/desktop/src-tauri/binaries"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT
echo "→ $TAG / $TRIPLE / $ASSET"
curl -fL --retry 3 -o "$TMP/$ASSET" "$BASE$ASSET"
mkdir -p "$OUT"
# Arşiv düzeni: lib/libpdfium.dylib (macOS) · lib/libpdfium.so (Linux) · bin/pdfium.dll (Windows). Tümü .tgz.
tar -xzf "$TMP/$ASSET" -C "$TMP"
SRC=$(find "$TMP" -type f -name "$LIB" | head -1)
[ -n "$SRC" ] || { echo "$LIB arşivde bulunamadı"; exit 1; }
cp "$SRC" "$OUT/$LIB"
case "$TRIPLE" in
  *apple-darwin)
    # Arşivdeki install adı "./libpdfium.dylib"; paketleme (Contents/Frameworks) için @rpath'e çevrilir.
    # dizin-extract kütüphaneyi tam yolla dlopen ettiğinden çalışma anında rpath gerekmez. Ad-hoc imza;
    # Faz 5'te Developer ID ile gerçek imza + notarization yapılır (sidecar ile aynı reçete).
    install_name_tool -id "@rpath/$LIB" "$OUT/$LIB"
    codesign -s - -f "$OUT/$LIB"
    ;;
esac
echo "✓ $OUT/$LIB"
ls -la "$OUT/$LIB"
