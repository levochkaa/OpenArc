#!/bin/bash
# A fresh English parity profile on Green, two pinned tabs Green and Blue.
# Use a private Xvfb display at 1600×1000 with no window manager.
set -euo pipefail
export DISPLAY=${1:?private display required}
control=${2:?path to the session control file}
out=${3:?new report directory}
test -f "$control"
mkdir "$out"
browser=$(xdotool search --onlyvisible --maxdepth 1 --name '^OpenArc$')
[[ $browser =~ ^[0-9]+$ ]]
xdotool getwindowgeometry "$browser" | grep -q '1360x860'
failures=0
check() {
    local step=$1 expected=$2 previous
    sleep .8
    import -window root "$out/$step.png"
    previous=$(tail -1 "$control.out" 2>/dev/null || true)
    echo state >>"$control"
    for _ in {1..40}; do
        tail -1 "$control.out" >"$out/$step.state" 2>/dev/null || true
        if [[ -s $out/$step.state && $(cat "$out/$step.state") != "$previous" ]]; then
            break
        fi
        sleep .1
    done
    if [[ $(cat "$out/$step.state") == "$previous" ]] || ! grep -Fq "$expected" "$out/$step.state"; then
        echo "$step expected $expected" >&2
        failures=$((failures + 1))
    fi
}
xdotool windowraise "$browser" windowfocus "$browser" mousemove 733 673 click 1 sleep .5 key ctrl+shift+2
check capture '"capture_overlay":true'
xdotool key Escape sleep .6 mousemove 211 641 click 1 sleep .35 key alt+shift+equal sleep 1.3
xdotool mousemove 561 593 click 1 sleep 1.1
xdotool mousemove 1170 345 click 1
check initial '"shown":"Blue"'
xdotool key alt+shift+1
check left '"shown":"Green"'
xdotool mousemove 466 355 click 1
check control '"shown":"Green"'
xdotool key alt+shift+2
check right '"shown":"Blue"'
exit "$failures"
