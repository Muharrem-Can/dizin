#!/usr/bin/env bash
# macOS sürüm paketi: Developer ID imzası + notarization + mühür + Gatekeeper doğrulaması.
# Kullanım: scripts/release-macos.sh            (varsayılan kimlik ve anahtarlık profili aşağıda)
# Gerekli: anahtarlıkta "Developer ID Application" sertifikası ve `xcrun notarytool store-credentials <profil>` ile kayıtlı profil.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
IDENTITY="${APPLE_SIGNING_IDENTITY:-Developer ID Application: Muharrem Can Kuloglu (N9VVX64ZZS)}"
# Updater imza anahtarı: `pnpm tauri signer generate -w ~/.tauri/dizin.key` (parolayı sen girersin).
# Anahtar yoksa .app.tar.gz/.sig üretilmez; DMG yine çıkar.
KEYFILE="${TAURI_SIGNING_KEY_FILE:-$HOME/.tauri/dizin.key}"
if [ -z "${TAURI_SIGNING_PRIVATE_KEY:-}" ] && [ -f "$KEYFILE" ]; then export TAURI_SIGNING_PRIVATE_KEY="$(cat "$KEYFILE")"; fi
if [ -n "${TAURI_SIGNING_PRIVATE_KEY:-}" ] && [ -z "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:-}" ]; then
  read -r -s -p "Updater anahtar parolası (boşsa Enter): " TAURI_SIGNING_PRIVATE_KEY_PASSWORD; echo; export TAURI_SIGNING_PRIVATE_KEY_PASSWORD
fi
PROFILE="${NOTARY_PROFILE:-dizin-notary}"

# Yardımcı ikililer (llama-server, PDFium, OCR) yoksa getir/derle
[ -f "$ROOT/apps/desktop/src-tauri/binaries/llama-server-aarch64-apple-darwin" ] || "$ROOT/scripts/fetch-llama-server.sh"
[ -f "$ROOT/apps/desktop/src-tauri/binaries/libpdfium.dylib" ] || "$ROOT/scripts/fetch-pdfium.sh"
[ -x "$ROOT/apps/desktop/src-tauri/binaries/dizin-ocr-aarch64-apple-darwin" ] || "$ROOT/scripts/build-ocr.sh"

echo "▶ derleme + imza ($IDENTITY)"
( cd "$ROOT/apps/desktop" && APPLE_SIGNING_IDENTITY="$IDENTITY" pnpm tauri build )

APP="$ROOT/target/release/bundle/macos/Dizin.app"
DMG="$(ls -t "$ROOT"/target/release/bundle/dmg/Dizin_*.dmg | head -1)"
echo "▶ notarization: $DMG"
xcrun notarytool submit "$DMG" --keychain-profile "$PROFILE" --wait
echo "▶ mühür"
xcrun stapler staple "$APP"
xcrun stapler staple "$DMG"
echo "▶ doğrulama"
spctl -a -t exec -vv "$APP" 2>&1 | tail -2
spctl -a -t open --context context:primary-signature -vv "$DMG" 2>&1 | tail -2
echo "✓ $DMG ($(du -h "$DMG" | cut -f1)) · SHA-256: $(shasum -a 256 "$DMG" | cut -c1-16)…"

# Updater: latest.json (GitHub Releases yayınına yüklenecek dosyalar: DMG, .app.tar.gz, .sig, latest.json)
TARBALL="$(ls -t "$ROOT"/target/release/bundle/macos/Dizin.app.tar.gz 2>/dev/null | head -1 || true)"
if [ -n "$TARBALL" ] && [ -f "$TARBALL.sig" ]; then
  VERSION="$(python3 -c "import json;print(json.load(open('$ROOT/apps/desktop/src-tauri/tauri.conf.json'))['version'])")"
  REPO="${DIZIN_RELEASE_REPO:-Muharrem-Can/dizin-releases}"
  OUT="$ROOT/target/release/bundle/updater"; mkdir -p "$OUT"
  cp "$TARBALL" "$OUT/Dizin_${VERSION}_aarch64.app.tar.gz"; cp "$TARBALL.sig" "$OUT/Dizin_${VERSION}_aarch64.app.tar.gz.sig"; cp "$DMG" "$OUT/"
  python3 - "$OUT" "$VERSION" "$REPO" "$TARBALL.sig" <<'PYEOF'
import json, sys, datetime, pathlib
out, version, repo, sig = sys.argv[1:5]
manifest = {
  "version": version,
  "notes": f"Dizin {version} — bkz. CHANGELOG",
  "pub_date": datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
  "platforms": {"darwin-aarch64": {"signature": pathlib.Path(sig).read_text().strip(), "url": f"https://github.com/{repo}/releases/download/v{version}/Dizin_{version}_aarch64.app.tar.gz"}},
}
pathlib.Path(out, "latest.json").write_text(json.dumps(manifest, indent=2, ensure_ascii=False) + "\n")
print("latest.json yazıldı:", pathlib.Path(out, "latest.json"))
PYEOF
  if command -v gh >/dev/null 2>&1 && gh auth status >/dev/null 2>&1; then
    echo "▶ GitHub yayını: $REPO v$VERSION"
    NOTES="$(awk '/^## /{n++} n==1' "$ROOT/CHANGELOG.md" | head -60)"
    if gh release view "v$VERSION" -R "$REPO" >/dev/null 2>&1; then
      gh release upload "v$VERSION" -R "$REPO" --clobber "$OUT"/Dizin_${VERSION}_aarch64.dmg "$OUT"/Dizin_${VERSION}_aarch64.app.tar.gz "$OUT"/Dizin_${VERSION}_aarch64.app.tar.gz.sig "$OUT"/latest.json
    else
      gh release create "v$VERSION" -R "$REPO" --title "Dizin $VERSION" --notes "$NOTES" "$OUT"/Dizin_${VERSION}_aarch64.dmg "$OUT"/Dizin_${VERSION}_aarch64.app.tar.gz "$OUT"/Dizin_${VERSION}_aarch64.app.tar.gz.sig "$OUT"/latest.json
    fi
    echo "✓ https://github.com/$REPO/releases/tag/v$VERSION"
  else
    echo "▶ gh yok/oturum yok: $OUT içindeki 4 dosyayı https://github.com/$REPO/releases (tag v$VERSION) altına elle yükle."
  fi
else
  echo "(updater anahtarı yok: .app.tar.gz/.sig üretilmedi; yalnızca DMG)"
fi
