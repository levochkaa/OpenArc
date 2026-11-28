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

# Removes CEF and everything that runs on it: its helpers, the Chrome engine and CEF's credits. The bundle then runs
# on WebKit, or on Ladybird when it carries that framework (docs/webkit-engine.md).
openarc_remove_chromium() {
  local app="${1:?}" variant
  rm -rf "${app:?}/$OPENARC_CEF_FRAMEWORK_PATH" "${app:?}/$OPENARC_CHROME_ENGINE_PATH" \
    "${app:?}/$OPENARC_CEF_HELPER_PATH" "${app:?}/$OPENARC_CEF_RESOURCE_HELPER_PATH"
  for variant in "${OPENARC_CEF_HELPER_VARIANT_PATHS[@]}"; do
    rm -rf "${app:?}/$variant"
  done
  rm -f "${app:?}/$OPENARC_CEF_CREDITS_PATH"
}

# Release editions (docs/releasing.md). Every edition has WebKit, the system's framework; `full` is what every
# build ships.
OPENARC_EDITIONS=(full cef chromium ladybird webkit)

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
    chromium) echo "cef chrome" ;;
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

# The edition's name in file names: OpenArc-<title>-<version>-<build>.zip. `full` keeps OpenArc-<version>-<build>.
openarc_edition_title() {
  case "$1" in
    full) echo "" ;;
    cef) echo "CEF" ;;
    chromium) echo "Chromium" ;;
    ladybird) echo "Ladybird" ;;
    webkit) echo "WebKit" ;;
    *) return 1 ;;
  esac
}

# Fails when APP lacks an engine EDITION carries. The build stages the Chrome engine only when its Chromium matches
# CEF's, and otherwise goes on without it; an edition released without it moves everyone who picked Chrome's engine
# back to CEF, so this stops unless OPENARC_RELEASE_WITHOUT_CHROME_ENGINE=1. The same holds for Ladybird with
# OPENARC_RELEASE_WITHOUT_LADYBIRD_ENGINE=1.
openarc_check_edition_parts() {
  local app="$1" edition="$2"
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
