# shellcheck shell=bash
# Sourced, not run: where each engine lives in OpenArc.app, and the release editions built from those parts.
# script/stage_engines.sh stages these paths, script/release_edition.sh removes them; both read them here.
# Bash 3.2 (macOS's /bin/bash): no associative arrays, no ${var,,}.

# Paths relative to OpenArc.app.
OPENARC_CHROME_ENGINE_PATH="Contents/Frameworks/OpenArc Framework.framework"
OPENARC_LADYBIRD_ENGINE_PATH="Contents/Frameworks/OpenArc Ladybird.framework"
# The GPUI shell (docs/gpui-shell.md): every edition carries it, and Settings ▸ General ▸ Interface picks it.
OPENARC_GPUI_SHELL_PATH="Contents/Frameworks/libopenarc_desktop.dylib"
# Chromium's credits, which only a bundle with the Chrome engine shows.
OPENARC_CHROMIUM_CREDITS_PATH="Contents/Resources/ChromiumCredits.html"
# Builds from before the Chrome engine replaced CEF carried CEF and its copy of the credits here; a release refuses a
# bundle that still carries CEF.
OPENARC_LEGACY_CEF_FRAMEWORK_PATH="Contents/Frameworks/Chromium Embedded Framework.framework"
OPENARC_LEGACY_CEF_CREDITS_PATH="Contents/Resources/CEFCredits.html"

# A framework can match Chromium/VERSION but predate OpenArc's TLS callback. Check each slice without loading
# the framework. The absence of the selector rules out the getter; its presence is not a runtime TLS test.
openarc_check_chrome_security() {
  local binary="$1/Versions/Current/OpenArc Framework" version archs arch found
  # BrowserEngineChoice also accepts a version directory without the Current link.
  if [[ ! -e "$1/Versions/Current" && ! -L "$1/Versions/Current" ]]; then
    for version in "$1"/Versions/*; do
      binary="$version/OpenArc Framework"
    done
  fi
  if ! archs="$(xcrun lipo -archs "$binary" 2>/dev/null)" || [[ -z "$archs" ]]; then
    echo "note: cannot inspect Chrome engine architectures at $1"
    return
  fi
  for arch in $archs; do
    if ! found="$(xcrun otool -arch "$arch" -v -s __TEXT __objc_methname "$binary" 2>/dev/null |
      LC_ALL=C awk '$1 ~ /^[[:xdigit:]]+$/ { seen = 1; if ($2 == "securityLevel") found = 1 }
                    END { if (seen) print (found ? "yes" : "no") }')" || [[ -z "$found" ]]; then
      echo "note: cannot inspect Chrome engine selectors for $arch at $1"
    elif [[ "$found" == no ]]; then
      echo "warning: the $arch Chrome engine at $1 lacks securityLevel. The address bar and Site Control Center" \
        "cannot report HTTPS security. Run ./script/chrome_engine.sh pull with a current host package or set" \
        "OPENARC_CHROME_ENGINE_EXPORT to a current export."
    fi
  done
}

# Removes the Chrome engine and Chromium's credits. The bundle then runs on Ladybird when it carries it, else on
# WebKit (docs/webkit-engine.md).
openarc_remove_chromium() {
  rm -rf "${1:?}/$OPENARC_CHROME_ENGINE_PATH" "${1:?}/$OPENARC_CHROMIUM_CREDITS_PATH" \
    "${1:?}/$OPENARC_LEGACY_CEF_CREDITS_PATH"
}

# Release editions (docs/releasing.md). Every edition has WebKit, the system's framework. `chrome` is the default: the
# website's download and the feed apps without an edition read; `full` is what every local build is.
OPENARC_DEFAULT_EDITION=chrome
OPENARC_EDITIONS=("$OPENARC_DEFAULT_EDITION" full ladybird webkit)

openarc_is_edition() {
  local edition
  for edition in "${OPENARC_EDITIONS[@]}"; do
    [[ "$edition" == "$1" ]] && return 0
  done
  return 1
}

# The engines an edition carries besides WebKit, as words: chrome, ladybird.
openarc_edition_engines() {
  case "$1" in
    chrome) echo "chrome" ;;
    full) echo "chrome ladybird" ;;
    ladybird) echo "ladybird" ;;
    webkit) echo "" ;;
    *) return 1 ;;
  esac
}

openarc_edition_has() {
  local engine
  for engine in $(openarc_edition_engines "$1"); do
    [[ "$engine" == "$2" ]] && return 0
  done
  return 1
}

# The edition's name in file names: OpenArc-<title>-<version>-<build>.zip.
openarc_edition_title() {
  case "$1" in
    chrome) echo "Chrome" ;;
    full) echo "Full" ;;
    ladybird) echo "Ladybird" ;;
    webkit) echo "WebKit" ;;
    *) return 1 ;;
  esac
}

# Fails when APP lacks an engine EDITION carries, or still carries CEF, which no release ships. The Chrome engine is
# what the chrome and full editions are for, so it is always required. A full edition without Ladybird ships only
# with OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1, which moves everyone who picked Ladybird to the Chrome engine; the
# ladybird edition carries nothing else, so it always stops: leave it out of --editions instead.
openarc_check_edition_parts() {
  local app="$1" edition="$2"
  if [[ -e "$app/$OPENARC_LEGACY_CEF_FRAMEWORK_PATH" ]]; then
    echo "error: $app still carries CEF ($OPENARC_LEGACY_CEF_FRAMEWORK_PATH), which no release ships; build it" \
      "again from a clean build folder" >&2
    return 1
  fi
  if openarc_edition_has "$edition" chrome && [[ ! -d "$app/$OPENARC_CHROME_ENGINE_PATH" ]]; then
    echo "error: $app has no Chrome engine, which the $edition edition carries; run ./script/chrome_engine.sh pull" \
      "(or build, package, pull) and build again" >&2
    return 1
  fi
  if [[ "$edition" == ladybird && ! -d "$app/$OPENARC_LADYBIRD_ENGINE_PATH" ]]; then
    echo "error: $app has no Ladybird engine, which is all the ladybird edition adds to WebKit; build with it, or" \
      "leave ladybird out of --editions" >&2
    return 1
  fi
  if openarc_edition_has "$edition" ladybird && [[ ! -d "$app/$OPENARC_LADYBIRD_ENGINE_PATH" &&
    "${OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE:-0}" != "1" ]]; then
    echo "error: $app has no Ladybird engine, which the $edition edition carries; run ./script/ladybird_engine.sh" \
      "pull and build again, or set OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1 to release without it" >&2
    return 1
  fi
}

# Fails when APP lacks the GPUI shell, which every edition carries: a release without it would start AppKit for
# everyone who picked GPUI. OPENARC_RELEASE_WITHOUT_GPUI_SHELL=1 releases without it.
openarc_check_gpui_shell() {
  if [[ ! -f "$1/$OPENARC_GPUI_SHELL_PATH" && "${OPENARC_RELEASE_WITHOUT_GPUI_SHELL:-0}" != "1" ]]; then
    echo "error: $1 has no GPUI shell ($OPENARC_GPUI_SHELL_PATH); build it with script/gpui_shell.sh build" \
      "--release and build again, or set OPENARC_RELEASE_WITHOUT_GPUI_SHELL=1 to release without it" >&2
    return 1
  fi
}

# The architectures a release bundle carries in every Mach-O file: the Mac app is universal (docs/releasing.md,
# Architectures). OPENARC_RELEASE_ARCHS overrides it, for example arm64 for a test release built without the Intel
# engines.
OPENARC_RELEASE_ARCHS="${OPENARC_RELEASE_ARCHS:-arm64 x86_64}"

# Fails when a Mach-O file in APP lacks one of OPENARC_RELEASE_ARCHS, and lists such files.
openarc_check_architectures() {
  local app="$1" file archs arch missing=0 count=0
  while IFS= read -r -d '' file; do
    file -b "$file" | grep -q '^Mach-O' || continue
    count=$((count + 1))
    archs=" $(lipo -archs "$file" 2>/dev/null) "
    for arch in $OPENARC_RELEASE_ARCHS; do
      if [[ "$archs" != *" $arch "* ]]; then
        missing=$((missing + 1))
        [[ $missing -le 20 ]] && echo "error: ${file#"$app/"} has no $arch (it has${archs% })" >&2
        break
      fi
    done
  done < <(find "$app" -type f \( -perm -u+x -o -name '*.dylib' -o -name '*.so' -o -name '*.a' \) -print0)
  if [[ $missing -gt 0 ]]; then
    echo "error: $missing of $count Mach-O files in $app lack an architecture of '$OPENARC_RELEASE_ARCHS': build" \
      "the Intel engines (docs/releasing.md, Architectures) or set OPENARC_RELEASE_ARCHS" >&2
    return 1
  fi
  echo "All $count Mach-O files in $(basename "$app") are $OPENARC_RELEASE_ARCHS"
}
