#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
source "$ROOT_DIR/script/xcode_env.sh"
PROJECT_SPEC="$ROOT_DIR/project.yml"
PROJECT_PATH="$ROOT_DIR/OpenArc.xcodeproj"

if [[ ! -f "$PROJECT_SPEC" ]]; then
  echo "error: missing project spec at $PROJECT_SPEC" >&2
  exit 1
fi

echo "Generating OpenArc.xcodeproj from project.yml"
cd "$ROOT_DIR"
# XcodeGen keeps a project whose spec and files did not change, so xcodebuild also keeps its plan of the build. The
# cache lives beside the build and only counts while the project it describes is there.
cache_path="$ROOT_DIR/.build/xcodegen.cache"
if [[ ! -f "$PROJECT_PATH/project.pbxproj" ]]; then
  rm -rf "$cache_path" "$PROJECT_PATH"
fi
[[ ! -d "$PROJECT_PATH" ]] || chmod -R u+w "$PROJECT_PATH"
mkdir -p "$(dirname "$cache_path")"
xcodegen generate --spec "$PROJECT_SPEC" --use-cache --cache-path "$cache_path"
