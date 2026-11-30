#!/usr/bin/env bash
# macOS OCR yardımcısını (Apple Vision) derler: apps/desktop/src-tauri/binaries/dizin-ocr-<hedef üçlüsü>.
# Tauri externalBin bu adı bekler; uygulama yanında `dizin-ocr` olarak paketlenir. Diğer platformlarda çalışmaz (OCR atlanır).
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
[ "$(uname -s)" = "Darwin" ] || { echo "dizin-ocr yalnızca macOS'ta derlenir; atlandı"; exit 0; }
ARCH="$(uname -m)"; case "$ARCH" in arm64) TRIPLE="aarch64-apple-darwin";; x86_64) TRIPLE="x86_64-apple-darwin";; *) echo "bilinmeyen mimari $ARCH"; exit 1;; esac
OUT="$ROOT/apps/desktop/src-tauri/binaries/dizin-ocr-$TRIPLE"
mkdir -p "$(dirname "$OUT")"
swiftc -O -framework Vision -framework ImageIO -o "$OUT" "$ROOT/tools/dizin-ocr/main.swift"
echo "derlendi: $OUT"
