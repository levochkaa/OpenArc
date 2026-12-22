#!/usr/bin/env bash
# package.sh <build root>: lays OpenArc's Ladybird engine for Linux out in <build root>/dist, inside the build
# container (script/ladybird_linux.sh package): bin/openarc-ladybird, libexec/ with Ladybird's helpers, lib/ with the
# libraries they load (Ladybird's, vcpkg's and gcc 14's C++ runtime, newer than the host's), share/Lagom with
# Ladybird's resources and share/licenses. Every binary finds lib/ through its run path.
set -euo pipefail

ROOT="${1:?usage: package.sh <build root>}"
RELEASE="$ROOT/ladybird/Build/release"
OUT="$ROOT/dist.new"
if ! grep -qx 'LADYBIRD_BASELINE_CPU_TARGET:BOOL=ON' "$RELEASE/CMakeCache.txt"; then
  echo "error: rebuild Ladybird for other CPUs with ./script/ladybird_linux.sh build before packaging" >&2
  exit 1
fi
COMMIT="$(git -C "$ROOT/ladybird" rev-parse HEAD)"

rm -rf "$OUT"
mkdir -p "$OUT/bin" "$OUT/libexec" "$OUT/lib" "$OUT/share/licenses"
cp "$RELEASE/bin/openarc-ladybird" "$OUT/bin/"
while read -r helper; do
  [[ -n "$helper" ]] && cp "$RELEASE/libexec/$helper" "$OUT/libexec/"
done < "$RELEASE/openarc-ladybird-helpers.txt"
cp -r "$RELEASE/share/Lagom" "$OUT/share/"

search=("$RELEASE/lib" "$RELEASE/vcpkg_installed/x64-linux-dynamic/lib")
# Ladybird's own FFmpeg (and libva) is opened by name at run time rather than linked, under its soname.
for library in "$RELEASE"/vcpkg_installed/x64-linux-dynamic/lib/lib*-ladybird.so*; do
  name="$(patchelf --print-soname "$library" 2>/dev/null || true)"
  [[ -n "$name" && ! -e "$OUT/lib/$name" ]] && cp -L "$library" "$OUT/lib/$name"
done
queue=("$OUT/bin/"* "$OUT/libexec/"* "$OUT/lib/"*)
seen=" "
while ((${#queue[@]})); do
  binary="${queue[0]}"
  queue=("${queue[@]:1}")
  while read -r name; do
    [[ -z "$name" || "$seen" == *" $name "* ]] && continue
    seen+="$name "
    found=""
    for dir in "${search[@]}"; do
      if [[ -e "$dir/$name" ]]; then found="$dir/$name"; break; fi
    done
    if [[ -z "$found" ]]; then
      case "$name" in
        libstdc++.so.6 | libgcc_s.so.1) found="$(g++-14 -print-file-name="$name")" ;;
        # The system's own (glibc, X11, …).
        *) continue ;;
      esac
    fi
    cp -L "$found" "$OUT/lib/$name"
    chmod 755 "$OUT/lib/$name"
    queue+=("$OUT/lib/$name")
  done < <(patchelf --print-needed "$binary")
done

for file in "$OUT/bin/"* "$OUT/libexec/"*; do
  patchelf --set-rpath '$ORIGIN/../lib' "$file"
done
for file in "$OUT/lib/"*; do
  patchelf --set-rpath '$ORIGIN' "$file" 2>/dev/null || true
done

cp "$ROOT/ladybird/LICENSE" "$OUT/share/licenses/Ladybird.txt"
for copyright in "$RELEASE"/vcpkg_installed/x64-linux-dynamic/share/*/copyright; do
  [[ -f "$copyright" ]] && cp "$copyright" "$OUT/share/licenses/$(basename "$(dirname "$copyright")").txt"
done
printf '%s\n' "$COMMIT" > "$OUT/.ladybird-commit"

rm -rf "$ROOT/dist"
mv "$OUT" "$ROOT/dist"
du -sh "$ROOT/dist"
