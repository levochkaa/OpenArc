#!/usr/bin/env bash
# Runs the desktop Swift sync suite (the AppKit window's model, and the transport, coordinator and store iOS ships
# too) against the production HTTP server. The GPUI shell's own path is script/test_shell_sync.sh's.
#
# By default PostgreSQL (Docker), the Rust server and the fixture run on this
# Mac. OPENARC_SYNC_TEST_SSH_HOST=HOST runs them on HOST instead (it needs
# Node.js 26 and Docker; Rust is optional there): Backend/ and the fixture
# scripts are copied to ~/.cache/openarc-sync-test/<checkout> on HOST, and the
# fixture's two ports are forwarded over ssh.
#
# OPENARC_SYNC_TEST_ONLY="name() other()" runs only those tests of the suite
# and skips the check that every scenario completed.
set -euo pipefail

repo_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$repo_root"
sync_fixture_suite=desktop
# shellcheck source=script/sync_fixture_client.sh
source "$repo_root/script/sync_fixture_client.sh"

# Xcode forwards TEST_RUNNER_ variables to the hostless test process.
export TEST_RUNNER_OPENARC_SYNC_HTTP_FIXTURE="$fixture_path"
export OPENARC_SYNC_HTTP_FIXTURE="$fixture_path"
only_testing=()
for name in ${OPENARC_SYNC_TEST_ONLY:-}; do
  only_testing+=("-only-testing:OpenArcTests/BrowserSyncHTTPIntegrationTests/$name")
done
if [[ ${#only_testing[@]} == 0 ]]; then
  only_testing=(-only-testing:OpenArcTests/BrowserSyncHTTPIntegrationTests)
fi
./build.sh test -- "${only_testing[@]}"
if [[ -n "${OPENARC_SYNC_TEST_ONLY:-}" ]]; then exit 0; fi

fetch_sync_report

# A filtered or skipped suite must not make this explicit integration run green.
node --input-type=module - "$report_path" <<'JS'
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
const report = JSON.parse(readFileSync(process.argv[2], "utf8"));
assert.deepEqual(report.completed, [
  "coordinator-delete-pending", "coordinator-lost-ack", "coordinator-move-first", "coordinator-patch-first",
  "coordinator-space-delete-move",
  "desktop-archive-restore", "desktop-auto-archive", "desktop-confirmed-close", "desktop-local-auto-archive", "desktop-persistent-close", "desktop-persistent-removal",
  "edit-during-ack", "expiry-queue", "expiry-recovery", "expiry-response-limit", "explicit-group-replay", "explicit-local-first", "explicit-remote-first",
  "folder-activity-replay", "folder-adoption-paged", "folder-device-rotation", "folder-lost-ack", "folder-pending-delete", "folder-race", "folder-roundtrip",
  "folder-state", "folder-state-rollback",
  "global-favorite", "join-deleted-space", "lost-ack", "offline-delete", "pending-navigation", "pending-parent-delete",
  "persistence-retry",
  "semantic-move-first", "semantic-patch-first"
]);
assert.ok(report.attempts > 0);
console.log("Swift production HTTP sync: all 36 scenarios completed");
JS
