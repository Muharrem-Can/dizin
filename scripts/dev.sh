#!/usr/bin/env bash
# Geliştirme ortamı: repo içi model/binary yolları ile CLI veya Tauri uygulaması.
# Kullanım: scripts/dev.sh app            → pnpm tauri dev
#           scripts/dev.sh cli <args...>  → release CLI
#           scripts/dev.sh autotest <dir> → uygulamayı UI'sız uçtan uca çalıştır
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
export RUST_LOG="${RUST_LOG:-info}"   # indeksleyici/AI günlükleri (iptal, kök kaldırma, kuyruk)
export DIZIN_MODELS_DIR="${DIZIN_MODELS_DIR:-$ROOT/models/cache}"
export DIZIN_BIN_DIR="${DIZIN_BIN_DIR:-$ROOT/apps/desktop/src-tauri/binaries}"
export DIZIN_PDFIUM_DIR="${DIZIN_PDFIUM_DIR:-$DIZIN_BIN_DIR}"
export DIZIN_PROFILE="${DIZIN_PROFILE:-lite}"
# macOS OCR yardımcısı (Apple Vision) yoksa derle (DIZIN_BIN_DIR tanımlandıktan sonra)
[ "$(uname -s)" != "Darwin" ] || [ -x "$DIZIN_BIN_DIR/dizin-ocr-$(uname -m | sed s/arm64/aarch64/)-apple-darwin" ] || "$ROOT/scripts/build-ocr.sh"
case "${1:-app}" in
  app) shift; cd "$ROOT/apps/desktop" && pnpm tauri dev "$@" ;;
  cli) shift; cargo build --release -p dizin-cli -q && "$ROOT/target/release/dizin" "$@" ;;
  autotest) shift; export DIZIN_AUTOTEST="${1:?klasör}" DIZIN_DB="${DIZIN_DB:-$ROOT/.tmp/autotest.db}"; cargo build -p dizin-desktop -q && "$ROOT/target/debug/dizin-desktop" ;;
  *) echo "kullanım: $0 app|cli|autotest"; exit 1 ;;
esac
