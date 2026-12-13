#!/bin/sh
# @raycast.schemaVersion 1
# @raycast.title Show OpenArc Tab URL
# @raycast.mode fullOutput
# @raycast.packageName OpenArc

exec /usr/bin/osascript -l JavaScript "$(dirname "$0")/lib/tabs.js" show "$@"
