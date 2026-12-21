#!/bin/bash
# Run on the Linux test host. Give this script a private 1× X display with a freshly launched,
# English OpenArcParity profile showing Green, and a directory for the screenshots. No window manager.
# The pointer must stay on Chromium while the search field receives the keys.
set -euo pipefail
unset WAYLAND_DISPLAY WAYLAND_SOCKET
export DISPLAY="${1:?private display required}"
out=${2:?screenshot directory required}
mkdir -p "$out"
main=$(xdotool search --onlyvisible --name '^OpenArc$')
[[ $main =~ ^[0-9]+$ ]] || { echo "Expected one test window" >&2; exit 1; }
xdotool windowfocus "$main"
# Use the middle of the main window and of its page, never the title bar.
eval "$(xdotool getwindowgeometry --shell "$main")"
xdotool mousemove "$((X + WIDTH / 2))" "$((Y + HEIGHT / 2))" click 1 sleep .4 key ctrl+alt+n sleep 1.2
xdotool type --delay 55 'http://openarc-parity.localhost:47731/blue.html'
xdotool key Return sleep 2
blue=$(xdotool search --onlyvisible --name '^Blue$')
xdotool windowfocus "$blue"
eval "$(xdotool getwindowgeometry --shell "$blue")"
xdotool mousemove "$((X + WIDTH / 2))" "$((Y + HEIGHT / 2))" click 1 sleep .4
shot() {
    sleep .8
    import -window root "$out/$1.png"
}
# The two Space rows cover Blue under the title bar. Filtering hides exactly the second.
pixel() {
    convert "$out/$1.png" -crop "1x1+$((X + WIDTH - 48))+$((Y + $2))" -format '%[hex:p{0,0}]' info:
}
shot blue
page=$(pixel blue 120)
[[ $page == 2F6FDE* ]] || { echo "Expected the Blue fixture" >&2; exit 1; }
xdotool key ctrl+shift+o
shot picker
xdotool type --delay 90 Work
shot filtered
xdotool key Escape
shot dismissed
xdotool key ctrl+f sleep .6 type --delay 90 Blue
shot find
xdotool key Escape
shot closed
xdotool key ctrl+plus
shot zoom
xdotool key ctrl+0
[[ $(pixel picker 90) != "$page" && $(pixel picker 120) != "$page" ]] || { echo "Missing Space rows"; exit 1; }
[[ $(pixel filtered 90) != "$page" && $(pixel filtered 120) == "$page" ]] || { echo "Work did not filter"; exit 1; }
[[ $(pixel dismissed 90) == "$page" ]] || { echo "Picker did not dismiss"; exit 1; }
[[ $(pixel find 72) != "$page" && $(pixel closed 72) == "$page" ]] || { echo "Find did not open and close"; exit 1; }
[[ $(pixel zoom 48) != "$page" ]] || { echo "Page clips zoom label"; exit 1; }
echo "Space picker, keyboard focus, Find and zoom passed"
