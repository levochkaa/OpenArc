#!/usr/bin/env bash
# Runs the desktop app's own sync path against the production HTTP server: the GPUI shell's session, storage, host
# and transport over the core's sync service (Desktop/openarc-shell/src/sync_http_tests.rs).
#
# By default PostgreSQL (Docker), the Rust server and the fixture run on this Mac. OPENARC_SYNC_TEST_SSH_HOST=HOST
# runs them on HOST instead (script/sync_fixture_client.sh). The shell's tests are built as script/gpui_shell.sh
# builds them and run here.
#
# OPENARC_SYNC_TEST_ONLY="name other" runs only the scenarios whose test names hold one of those words and skips
# the check that every scenario completed.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"
sync_fixture_suite=shell
# shellcheck source=script/sync_fixture_client.sh
source "$repo_root/script/sync_fixture_client.sh"

export OPENARC_SYNC_HTTP_FIXTURE="$fixture_path"
# One scenario at a time: each holds or drops answers of its own devices, and their output stays readable.
OPENARC_GPUI_TEST_ARGS="${OPENARC_SYNC_TEST_ONLY:-sync_http_tests} --test-threads=1 --nocapture" \
  "$repo_root/script/gpui_shell.sh" test
if [[ -n "${OPENARC_SYNC_TEST_ONLY:-}" ]]; then exit 0; fi

fetch_sync_report
# A filtered or skipped suite must not make this explicit integration run green.
node --input-type=module - "$report_path" <<'JS'
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const report = JSON.parse(readFileSync(process.argv[2], "utf8"));
assert.deepEqual(report.completed, [
  "boosts",
  "desktop-archive-restore", "desktop-auto-archive", "desktop-confirmed-close", "desktop-local-auto-archive",
  "desktop-persistent-close", "desktop-persistent-removal",
  "explicit-local-first", "explicit-remote-first",
  "folder-adoption-paged", "folder-device-rotation", "folder-lost-ack", "folder-pending-delete", "folder-race",
  "folder-roundtrip",
  "join-deleted-space", "pending-navigation", "pending-parent-delete", "persistence-retry"
]);
assert.ok(report.attempts > 0);
console.log("Shell production HTTP sync: all 19 scenarios completed");
JS
