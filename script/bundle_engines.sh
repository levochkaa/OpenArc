# shellcheck shell=bash
# Sourced, not run: where each engine lives in OpenArc.app, and the release editions built from those parts.
# script/stage_cef_bundle.sh stages these paths, script/release_edition.sh removes them; both read them here.
# Bash 3.2 (macOS's /bin/bash): no associative arrays, no ${var,,}.

# Paths relative to OpenArc.app.
OPENARC_CEF_FRAMEWORK_PATH="Contents/Frameworks/Chromium Embedded Framework.framework"
OPENARC_CEF_HELPER_PATH="Contents/Frameworks/OpenArc Helper.app"
OPENARC_CEF_HELPER_VARIANT_PATHS=(
  "Contents/Frameworks/OpenArc Helper (Alerts).app"
  "Contents/Frameworks/OpenArc Helper (GPU).app"
  "Contents/Frameworks/OpenArc Helper (Plugin).app"
  "Contents/Frameworks/OpenArc Helper (Renderer).app"
)
# Older builds kept a copy of the helper in Resources.
OPENARC_CEF_RESOURCE_HELPER_PATH="Contents/Resources/OpenArc Helper.app"
OPENARC_CEF_CREDITS_PATH="Contents/Resources/CEFCredits.html"
OPENARC_CHROME_ENGINE_PATH="Contents/Frameworks/OpenArc Framework.framework"
OPENARC_LADYBIRD_ENGINE_PATH="Contents/Frameworks/OpenArc Ladybird.framework"
# The GPUI shell (docs/gpui-shell.md): every edition carries it, and Settings ▸ General ▸ Interface picks it.
OPENARC_GPUI_SHELL_PATH="Contents/Frameworks/libopenarc_desktop.dylib"

# Removes CEF and its helpers. The bundle then runs on the Chrome engine when it carries it, else on Ladybird or
# WebKit (docs/webkit-engine.md). CEF's credits stay while the Chrome engine does: they are Chromium's.
openarc_remove_cef() {
  local app="${1:?}" variant
  rm -rf "${app:?}/$OPENARC_CEF_FRAMEWORK_PATH" "${app:?}/$OPENARC_CEF_HELPER_PATH" \
    "${app:?}/$OPENARC_CEF_RESOURCE_HELPER_PATH"
  for variant in "${OPENARC_CEF_HELPER_VARIANT_PATHS[@]}"; do
    rm -rf "${app:?}/$variant"
  done
  [[ -d "${app:?}/$OPENARC_CHROME_ENGINE_PATH" ]] || rm -f "${app:?}/$OPENARC_CEF_CREDITS_PATH"
}

# Removes every Chromium engine: CEF with its helpers and credits, and the Chrome engine.
openarc_remove_chromium() {
  rm -rf "${1:?}/$OPENARC_CHROME_ENGINE_PATH"
  openarc_remove_cef "$1"
}

# Release editions (docs/releasing.md). Every edition has WebKit, the system's framework. Both update channels ship
# `cef`; `full` is what every build is.
OPENARC_EDITIONS=(cef full chrome ladybird webkit)

openarc_is_edition() {
  local edition
  for edition in "${OPENARC_EDITIONS[@]}"; do
    [[ "$edition" == "$1" ]] && return 0
  done
  return 1
}

# The engines an edition carries besides WebKit, as words: cef, chrome, ladybird.
openarc_edition_engines() {
  case "$1" in
    full) echo "cef chrome ladybird" ;;
    cef) echo "cef" ;;
    chrome) echo "chrome" ;;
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
    full) echo "Full" ;;
    cef) echo "CEF" ;;
    chrome) echo "Chrome" ;;
    ladybird) echo "Ladybird" ;;
    webkit) echo "WebKit" ;;
    *) return 1 ;;
  esac
}

# Fails when APP lacks an engine EDITION carries. The build stages the Chrome engine only when its Chromium matches
# CEF's, and otherwise goes on without it; an edition released without it moves everyone who picked Chrome's engine
# back to CEF, so this stops unless OPENARC_RELEASE_WITHOUT_CHROME_ENGINE=1. The same holds for Ladybird with
# OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1. The chrome and ladybird editions carry nothing else, so they always stop;
# leave them out of --editions instead.
openarc_check_edition_parts() {
  local app="$1" edition="$2"
  if [[ "$edition" == chrome && ! -d "$app/$OPENARC_CHROME_ENGINE_PATH" ]] ||
    [[ "$edition" == ladybird && ! -d "$app/$OPENARC_LADYBIRD_ENGINE_PATH" ]]; then
    echo "error: $app has no $edition engine, which is all the $edition edition adds to WebKit; build with it, or" \
      "leave $edition out of --editions" >&2
    return 1
  fi
  if openarc_edition_has "$edition" cef && [[ ! -d "$app/$OPENARC_CEF_FRAMEWORK_PATH" ]]; then
    echo "error: $app has no CEF, which the $edition edition carries" >&2
    return 1
  fi
  if openarc_edition_has "$edition" chrome && [[ ! -d "$app/$OPENARC_CHROME_ENGINE_PATH" &&
    "${OPENARC_RELEASE_WITHOUT_CHROME_ENGINE:-0}" != "1" ]]; then
    echo "error: $app has no Chrome engine, which the $edition edition carries; run ./script/chrome_engine.sh pull" \
      "(or build, package, pull) and build again, or set OPENARC_RELEASE_WITHOUT_CHROME_ENGINE=1 to release" \
      "without it" >&2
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
