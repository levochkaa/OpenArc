#!/bin/sh
# @raycast.schemaVersion 1
# @raycast.title Switch to OpenArc Tab
# @raycast.mode compact
# @raycast.packageName OpenArc
# @raycast.argument1 {"type":"text","placeholder":"Title or URL"}

exec /usr/bin/osascript -l JavaScript "$(dirname "$0")/lib/tabs.js" switch "$@"
