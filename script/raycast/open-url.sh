#!/bin/sh
# @raycast.schemaVersion 1
# @raycast.title Open URL in OpenArc
# @raycast.mode compact
# @raycast.packageName OpenArc
# @raycast.argument1 {"type":"text","placeholder":"https://example.com"}

exec /usr/bin/osascript -l JavaScript "$(dirname "$0")/lib/tabs.js" open "$@"
