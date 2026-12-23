#!/usr/bin/env bash
# Signs an OpenArc APK with the release key, for anyone outside this Mac:
#   script/android_sign.sh [--compress] [IN.apk] [OUT.apk]
# --compress is for an APK handed out as a file: a smaller download that takes more space once installed. Google Play
# compresses what it sends by itself.
# Android updates an app only from an APK with the same key, so the key can never change (docs/android-app.md).
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
COMPRESS=
if [[ "${1:-}" == --compress ]]; then COMPRESS=1; shift; fi
IN="${1:-$ROOT_DIR/Android/app-chromium/build/OpenArc.apk}"
OUT="${2:-${IN%.apk}-release.apk}"
KEYS="${OPENARC_ANDROID_KEYS:-$HOME/.config/openarc-release}"
CERTIFICATE=f2ec4f054721aa79d1af4f1040862ef9da4de01f707d07c7803111f92050d6f0

SDK="${ANDROID_HOME:-$([[ -d "$HOME/Library/Android/sdk" ]] && echo "$HOME/Library/Android/sdk" || echo "$HOME/Android/Sdk")}"
TOOLS="$(find "$SDK/build-tools" -mindepth 1 -maxdepth 1 | sort -V | tail -1)"
if [[ -x /usr/libexec/java_home ]]; then JAVA_HOME="$(/usr/libexec/java_home -v 21)"; export JAVA_HOME; fi

for file in "$IN" "$KEYS/openarc-android.p12" "$KEYS/openarc-android.password"; do
  [[ -f "$file" ]] || { echo "error: no $file" >&2; exit 1; }
done

if [[ -n "$COMPRESS" ]]; then
  WORK="$(mktemp -d)"
  trap 'rm -rf "$WORK"' EXIT
  "$ROOT_DIR/script/android_compress.py" "$IN" "$WORK/compressed.apk"
  "$TOOLS/zipalign" -P 16 4 "$WORK/compressed.apk" "$WORK/aligned.apk"
  IN="$WORK/aligned.apk"
fi

"$TOOLS/apksigner" sign --ks "$KEYS/openarc-android.p12" --ks-key-alias openarc \
  --ks-pass "file:$KEYS/openarc-android.password" --alignment-preserved --v4-signing-enabled false --out "$OUT" "$IN"
"$TOOLS/apksigner" verify --print-certs "$OUT" | grep -q "SHA-256 digest: $CERTIFICATE" ||
  { echo "error: $OUT is not signed with the release key" >&2; exit 1; }
"$TOOLS/zipalign" -c -P 16 4 "$OUT" >/dev/null || { echo "error: $OUT is not aligned to 16 KB pages" >&2; exit 1; }
echo "$OUT"
