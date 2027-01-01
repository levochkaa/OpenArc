#!/usr/bin/env bash
# Runs a part of the repository on the Linux build host, so the Mac's cores stay free, and brings back what it made
# (docs/build-slots.md). `./build.sh --on wsl PART` and the parts' own scripts call it.
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
HOST="${OPENARC_PART_HOST:-${OPENARC_DESKTOP_HOST:-wsl}}"
SSH=(ssh -o ConnectTimeout=5 -o BatchMode=yes)
# Every checkout has a tree of its own there. One nobody built in for this many days goes: each takes gigabytes.
TREES="OpenArcBuilds"
KEEP_DAYS=4
TREE="$TREES/$(basename "$ROOT_DIR")-$(printf '%s' "$ROOT_DIR" | cksum | cut -d' ' -f1)"
# What the builds read. Android and the site take texts, filter lists and symbols from the apps.
SOURCES=(build.sh project.yml docs Android Backend Core Desktop Packages Packaging Sources Support Website script ThirdParty)
# The open-source Swift of the version Xcode has, for the iOS app; signed by swift.org's release key (checked when this
# sum was taken). It compiles against the SDK of this Mac's Xcode.
SWIFT_VERSION="6.4.2"
SWIFT_SHA256="c3081b1817117c66e4764d2a148357d997200048922c778b0f08c795833ae06d"

JDK_URL="https://github.com/adoptium/temurin21-binaries/releases/download/jdk-21.0.13.1%2B2/OpenJDK21U-jdk_x64_linux_hotspot_21.0.13.1_2.tar.gz"
JDK_SHA256="bb8a93f9ae6e7a693b2b721e85dbeff26ae1a77447985a8d7afcdd9c7cf6222e"
# 0.23.0, as script/rust_env.sh asks.
SCCACHE_URL="https://github.com/mozilla/sccache/releases/download/v0.23.0/sccache-v0.23.0-x86_64-unknown-linux-musl.tar.gz"
SCCACHE_SHA256="14a7dbbc66390341a5107c442d01e2c79b384d9730eaa5e480c7fbb75133fecb"
# Google publishes SHA-1 sums only.
SDK_TOOLS_URL="https://dl.google.com/android/repository/commandlinetools-linux-17093898_latest.zip"
SDK_TOOLS_SHA1="004febf4fc1c08a429c3a8bb9811ce5b48c69652"
SDK_PACKAGES="platform-tools platforms;android-37.2 build-tools;37.0.0 build-tools;36.0.0 ndk;27.2.12479018"

usage() {
  cat <<'USAGE'
Usage: script/build_host.sh COMMAND

  answers                   Whether the build host is there and set up.
  setup                     Put Java, the Android SDK and NDK and sccache into the home folder there. The SDK's licenses
                            are the ones accepted on this Mac.
  run PART COMMAND [ARGS]   Copy the sources there, run `script/build_part.sh PART COMMAND`, and bring back what it made:
                            android (the APKs, reports, the core), core (the libraries and tools of the Apple apps),
                            ios (the app's programs for the simulator, which script/ios_package.py puts together),
                            website (dist), backend (nothing).

OPENARC_PART_HOST names the host (OPENARC_DESKTOP_HOST, then wsl); it needs Rust from rustup, Node.js, Docker, python3,
unzip and, for the Apple core, the Chrome engine's Mac tree (script/chrome_engine.sh).
USAGE
}

setup() {
  local licenses="${ANDROID_HOME:-$HOME/Library/Android/sdk}/licenses"
  [[ -f "$licenses/android-sdk-license" ]] || {
    echo "error: accept the Android SDK's licenses on this Mac first ($licenses)" >&2
    exit 1
  }
  "${SSH[@]}" "$HOST" "mkdir -p Android/Sdk"
  rsync -a "$licenses" "$HOST:Android/Sdk/"
  "${SSH[@]}" "$HOST" bash -s -- "$JDK_URL" "$JDK_SHA256" "$SCCACHE_URL" "$SCCACHE_SHA256" "$SDK_TOOLS_URL" \
    "$SDK_TOOLS_SHA1" "'$SDK_PACKAGES'" <<'REMOTE'
set -euo pipefail
new="$(mktemp -d)"
trap 'rm -rf "$new"' EXIT
tools="$HOME/.local/share/openarc-android"
mkdir -p "$tools" "$HOME/.local/bin"
fetch() { curl -fsSL --retry 3 -o "$new/$3" "$1" && echo "$2  $new/$3" | "$4" --check --quiet; }
if [[ ! -x "$tools/jdk/bin/java" ]]; then
  fetch "$1" "$2" jdk.tar.gz sha256sum
  mkdir "$new/jdk"
  tar -xzf "$new/jdk.tar.gz" -C "$new/jdk" --strip-components 1
  mv "$new/jdk" "$tools/jdk"
fi
if [[ ! -x "$HOME/.local/bin/sccache" ]]; then
  fetch "$3" "$4" sccache.tar.gz sha256sum
  mkdir "$new/sccache"
  tar -xzf "$new/sccache.tar.gz" -C "$new/sccache" --strip-components 1
  install -m 755 "$new/sccache/sccache" "$HOME/.local/bin/sccache"
fi
sdk="$HOME/Android/Sdk"
if [[ ! -x "$sdk/cmdline-tools/latest/bin/sdkmanager" ]]; then
  fetch "$5" "$6" tools.zip sha1sum
  unzip -q "$new/tools.zip" -d "$new"
  mkdir -p "$sdk/cmdline-tools"
  mv "$new/cmdline-tools" "$sdk/cmdline-tools/latest"
fi
read -r -a packages <<< "$7"
JAVA_HOME="$tools/jdk" "$sdk/cmdline-tools/latest/bin/sdkmanager" --sdk_root="$sdk" "${packages[@]}" </dev/null |
  tr '\r' '\n' | grep -vE '^\[|^$' || true
for package in "${packages[@]}"; do
  [[ -d "$sdk/${package//;//}" ]] || { echo "error: $package was not installed" >&2; exit 1; }
done
"$HOME/.cargo/bin/rustup" target add aarch64-linux-android x86_64-linux-android
"$tools/jdk/bin/java" -version 2>&1 | head -1
"$HOME/.local/bin/sccache" --version
REMOTE
}

# What the iOS app needs there: Swift in a folder of its own, this Xcode's simulator SDK, and a Swift SDK that names both.
# Linking is Chromium's, whose lld knows the simulator. Nothing happens when they are as they should be.
setup_swift() {
  source "$ROOT_DIR/script/xcode_env.sh"
  local sdk toolchain wanted folder=.local/share/openarc-swift
  sdk="$(xcrun --sdk iphonesimulator --show-sdk-path)"
  toolchain="$(dirname "$(dirname "$(xcrun --find swiftc)")")/lib"
  wanted="1 $SWIFT_VERSION $(xcrun --sdk iphonesimulator --show-sdk-build-version)"
  [[ "$("${SSH[@]}" "$HOST" "cat $folder/.openarc-setup 2>/dev/null" || true)" != "$wanted" ]] || return 0
  echo "ios: setting up Swift $SWIFT_VERSION on $HOST" >&2
  "${SSH[@]}" "$HOST" bash -s -- "$SWIFT_VERSION" "$SWIFT_SHA256" <<'REMOTE'
set -euo pipefail
cd "$HOME"
folder="$HOME/.local/share/openarc-swift"
mkdir -p "$folder/sdk" "$folder/apple/swift" "$folder/bin"
rm -f "$folder/.openarc-setup"
if [[ "$("$folder/toolchain/usr/bin/swiftc" --version 2>/dev/null)" != *"swift-$1-RELEASE"* ]]; then
  new="$(mktemp -d)"
  trap 'rm -rf "$new"' EXIT
  name="swift-$1-RELEASE"
  curl -fsSL --retry 3 -o "$new/swift.tar.gz" \
    "https://download.swift.org/swift-$1-release/ubuntu2204/$name/$name-ubuntu22.04.tar.gz"
  echo "$2  $new/swift.tar.gz" | sha256sum --check --quiet
  mkdir "$new/toolchain"
  tar -xzf "$new/swift.tar.gz" -C "$new/toolchain" --strip-components 1
  rm -rf "$folder/toolchain"
  mv "$new/toolchain" "$folder/toolchain"
fi
REMOTE
  rsync -a --delete "$sdk/" "$HOST:$folder/sdk/iPhoneSimulator.sdk/"
  # Apple's own compiler made the prebuilt modules; this one cannot read them.
  rsync -a --delete --exclude prebuilt-modules "$toolchain/swift/iphonesimulator" "$HOST:$folder/apple/swift/"
  rsync -a "$toolchain"/clang/*/lib/darwin/libclang_rt.iossim.a "$HOST:$folder/sdk/"
  "${SSH[@]}" "$HOST" bash -s -- "'$wanted'" <<'REMOTE'
set -euo pipefail
folder="$HOME/.local/share/openarc-swift"
usr="$folder/toolchain/usr"
apple="$folder/apple/swift"
# The compiler's own files but Linux's CoreFoundation and dispatch, which would stand in for Apple's.
for name in shims apinotes clang host; do ln -sfn "$usr/lib/swift/$name" "$apple/$name"; done
grep -oE '^module [A-Za-z_]+' "$apple/shims/module.modulemap" |
  awk '{ print "extern module " $2 " \"shims/module.modulemap\"" }' >"$apple/module.modulemap"
mkdir -p "$usr/lib/swift/clang/lib/darwin"
cp "$folder/sdk/libclang_rt.iossim.a" "$usr/lib/swift/clang/lib/darwin/"
ln -sfn "$HOME/chrome-engine/chromium/src/third_party/llvm-build/Release+Asserts/bin/ld64.lld" "$usr/bin/ld64.lld"
# Apple's `libtool -static -o OUT FILES`, which SwiftPM calls.
cat >"$folder/bin/libtool" <<'TOOL'
#!/usr/bin/env bash
set -euo pipefail
out="" files=()
while [[ $# -gt 0 ]]; do
  case "$1" in
    -static) ;;
    -o) out="$2"; shift ;;
    *) files+=("$1") ;;
  esac
  shift
done
rm -f "$out"
exec "$(dirname "$0")/../toolchain/usr/bin/llvm-ar" --format=darwin crs "$out" "${files[@]}"
TOOL
chmod +x "$folder/bin/libtool"
bundle="$HOME/.swiftpm/swift-sdks/openarc-apple.artifactbundle"
mkdir -p "$bundle/apple"
cat >"$bundle/info.json" <<JSON
{"schemaVersion": "1.0", "artifacts": {"openarc-apple": {"type": "swiftSDK", "version": "1", "variants": [{"path": "apple"}]}}}
JSON
cat >"$bundle/apple/swift-sdk.json" <<JSON
{"schemaVersion": "4.0", "targetTriples": {"arm64-apple-ios-simulator": {"sdkRootPath": "$folder/sdk/iPhoneSimulator.sdk",
  "swiftResourcesPath": "$apple", "toolsetPaths": ["toolset.json"]}}}
JSON
cat >"$bundle/apple/toolset.json" <<JSON
{"schemaVersion": "1.0", "rootPath": "$usr/bin", "linker": {"path": "ld64.lld"},
  "swiftCompiler": {"extraCLIOptions": ["-use-ld=lld", "-Xfrontend", "-enable-cross-import-overlays"]}}
JSON
echo "$1" >"$folder/.openarc-setup"
REMOTE
}

answers() {
  "${SSH[@]}" "$HOST" 'test -x ~/.local/share/openarc-android/jdk/bin/java' 2>/dev/null
}

run() {
  local part="$1" words work status=0
  work="$(mktemp -d)"
  # shellcheck disable=SC2064
  trap "rm -rf '$work'" EXIT
  touch "$work/started"
  [[ "$part" != ios ]] || setup_swift
  echo "$part: on $HOST (./build.sh --on mac builds here)" >&2
  # By content: a changed file gets the host's time, so Cargo and Gradle see it whatever its date here is. Of ThirdParty
  # only what the Android app compiles against, when the engine's `pull` has brought it: without it here, it goes there.
  # Secrets stay here.
  # One copy at a time: two would rename each other's half-written files.
  mkdir -p "$ROOT_DIR/.build"
  # The versions of the packages' own packages, as Xcode resolved them.
  local resolved=OpenArc.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved
  exec 7>"$ROOT_DIR/.build/build-host.lock"
  /usr/bin/lockf -s 7
  (cd "$ROOT_DIR" && rsync -rlpz --checksum --delete -R --exclude target --exclude __pycache__ --exclude .git \
    --exclude '/Android/*/build/' --exclude '/Android/build/' --exclude .gradle --exclude .kotlin \
    --exclude local.properties --exclude node_modules --exclude '/Website/dist/' --exclude '.env' --exclude '.env.local' \
    --exclude .build --exclude .DS_Store --exclude '*.tsbuildinfo' \
    --include '/ThirdParty/chrome-engine-android/' --exclude '/ThirdParty/*' \
    --rsync-path="mkdir -p '$TREE' && rsync" "${SOURCES[@]}" \
    $([[ ! -f "$resolved" ]] || echo "$resolved") "$HOST:$TREE/")
  exec 7>&-
  words="$(printf ' %q' "$@")"
  # Its other end stays open as long as this script lives, so the host ends the build when somebody kills it here.
  mkfifo "$work/alive"
  exec 8<>"$work/alive"
  # shellcheck disable=SC2029 # expanded here on purpose
  "${SSH[@]}" "$HOST" "cd '$TREE' && touch .used &&
    find .. -mindepth 2 -maxdepth 2 -name .used -mtime +$KEEP_DAYS -printf '%h\\0' | xargs -0 -r rm -rf
    export JAVA_HOME=\$HOME/.local/share/openarc-android/jdk ANDROID_HOME=\$HOME/Android/Sdk
    export PATH=\$HOME/.cargo/bin:\$HOME/.local/bin:\$JAVA_HOME/bin:\$PATH
    export OPENARC_ANDROID_BUILD_HOST=local OPENARC_CORE_BUILD_HOST=local OPENARC_BUILD_SLOT=1
    export OPENARC_SOURCE_ROOT='$ROOT_DIR' ARCHS='${ARCHS:-$(uname -m)}'
    { cat >/dev/null; kill -- -\$\$; } <&0 >/dev/null 2>&1 &
    script/build_part.sh$words </dev/null
    status=\$?
    kill \$! 2>/dev/null
    exit \$status" <&8 || status=$?
  # Tests that failed have reports too; 255 is ssh's own failure.
  if [[ "$status" == 0 || ( "$part" == android && "$2" != core && "$status" != 255 ) ]]; then
    bring_back "$@"
  fi
  # An app that was up to date is as new as this run; script/mobile_ui.sh compares it with the sources' dates.
  if [[ "$status" == 0 && "$part" == android && " $* " == *[\ :]assemble* ]]; then
    find "$ROOT_DIR/Android" -path '*/build/outputs/apk/debug/*.apk' -not -path '*chromium*' \
      -exec touch -r "$work/started" {} +
  fi
  return "$status"
}

# What the run made there.
bring_back() {
  case "$1 $2" in
    "android core")
      mkdir -p "$ROOT_DIR/.build/rust-core"
      rsync -az --delete "$HOST:$TREE/.build/rust-core/android" "$ROOT_DIR/.build/rust-core/"
      touch -r "$work/started" "$ROOT_DIR/.build/rust-core/android"
      ;;
    "android "*)
      # Chromium's app keeps its libraries for the engine in build/export (script/chrome_engine.sh app).
      rsync -az --delete --prune-empty-dirs --out-format=%n --include '/*/' --include '/*/build/' \
        --include '/*/build/outputs/***' --include '/*/build/reports/***' --include '/*/build/test-results/***' \
        --include '/app-chromium/build/export/***' --exclude '*' "$HOST:$TREE/Android/" "$ROOT_DIR/Android/" >"$work/list"
      local apk
      while IFS= read -r apk; do
        sign "$ROOT_DIR/Android/$apk"
      done < <(grep -v '^deleting ' "$work/list" | grep '/outputs/apk/debug/[^/]*\.apk$' || true)
      ;;
    "core compile")
      # script/rust_core.sh takes them from there while they fit the sources.
      mkdir -p "$ROOT_DIR/.build/rust-core/host"
      rsync -az --prune-empty-dirs --include '/*/' --include '/*/debug/' --include '/*/release/' \
        --include '/*/*/libopenarc_core_static.a' --include '/*/*/openarc' --include '/*/*/openarc-plugin-host' \
        --exclude '*' "$HOST:$TREE/.build/rust-core/apple/" "$ROOT_DIR/.build/rust-core/host/"
      ;;
    "ios compile")
      mkdir -p "$ROOT_DIR/.build/ios-host"
      rsync -az --delete "$HOST:$TREE/.build/ios-host/" "$ROOT_DIR/.build/ios-host/"
      ;;
    "website build")
      rsync -az --delete "$HOST:$TREE/Website/dist/" "$ROOT_DIR/Website/dist/"
      ;;
  esac
}

# With this Mac's debug key, which stays here: a device that has the app from this Mac takes the update.
sign() {
  local sdk="${ANDROID_HOME:-$HOME/Library/Android/sdk}" java="${JAVA_HOME:-}" key="$HOME/.android/debug.keystore" tools
  [[ -f "$key" ]] || return 0
  tools="$(find "$sdk/build-tools" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -1)"
  [[ -n "$java" ]] || java="$(/usr/libexec/java_home -v 21 2>/dev/null || true)"
  env ${java:+JAVA_HOME="$java"} "$tools/apksigner" -J-enable-native-access=ALL-UNNAMED sign --ks "$key" \
    --ks-pass pass:android --ks-key-alias androiddebugkey --key-pass pass:android "$1"
  rm -f "$1.idsig"
}

command="${1:-}"
[[ $# -gt 0 ]] && shift
case "$command" in
  answers) answers ;;
  setup) setup ;;
  run) run "$@" ;;
  -h | --help) usage ;;
  *)
    usage >&2
    exit 2
    ;;
esac
