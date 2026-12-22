#!/bin/bash
# Exercise both choices in the actual Restart prompt. Use a locally built AppImage with the
# test feed's public key and a newer, signed AppImage next to its desktop-linux.json. With EDITION (chrome, full,
# ladybird, webkit), Settings already names that edition: it installs from a release of the same build too.
set -euo pipefail
umask 077
if [[ $# != 3 && $# != 4 ]]; then
    echo "usage: $0 OLD.AppImage desktop-linux.json NEW_REPORT_DIRECTORY [EDITION]" >&2
    exit 2
fi
old=$(realpath "$1")
feed=$(realpath "$2")
export CHECK_EDITION=${4:-}
mkdir "$3"
cd "$3"
mkdir feed
python3 - "$feed" <<'PY' >http.log 2>&1 &
import http.server, json, os, pathlib, sys
source = pathlib.Path(sys.argv[1])
feed = json.loads(source.read_text())
edition = os.environ["CHECK_EDITION"]
images = [a for a in feed["assets"] if a["kind"] == "appimage" and a["arch"] == "x86_64"]
if edition:
    images = [a for a in images if a.get("edition") == edition]
asset, = images
name = asset["name"]
assert pathlib.Path(name).name == name and name.endswith(".AppImage")
pathlib.Path("feed", name).symlink_to(source.with_name(name).resolve(strict=True))
server = http.server.ThreadingHTTPServer(("127.0.0.1", 0),
    lambda *a, **kw: http.server.SimpleHTTPRequestHandler(*a, directory="feed", **kw))
base = f"http://127.0.0.1:{server.server_port}"
asset["url"] = f"{base}/{name}"
feed["assets"] = [asset]
pathlib.Path("feed/desktop-linux.json").write_text(json.dumps(feed))
pathlib.Path("expected.sha256").write_text(asset["sha256"] + "  OpenArc.AppImage\n")
pathlib.Path("version").write_text(f'{feed["version"]} ({feed["build"]})')
pathlib.Path("url").write_text(base + "/desktop-linux.json")
server.serve_forever()
PY
server=$!
trap 'kill "$server" 2>/dev/null || true' EXIT
for _ in {1..100}; do [[ -s url ]] && break; kill -0 "$server"; sleep .1; done
export OPENARC_UPDATE_FEED_URL
OPENARC_UPDATE_FEED_URL=$(cat url)
test -n "$OPENARC_UPDATE_FEED_URL"
export CHECK_KEYRING
CHECK_KEYRING=$(command -v oo7-daemon || echo "$HOME/.cargo/bin/oo7-daemon")
test -x "$CHECK_KEYRING"
for mode in cancel restart; do
    mkdir "$mode"
    cp "$old" "$mode/OpenArc.AppImage"
    (
        cd "$mode"
        unset WAYLAND_DISPLAY
        export HOME=$PWD/home XDG_SESSION_TYPE=x11 TMPDIR=$PWD/home/tmp
        export XDG_RUNTIME_DIR=$HOME/run XDG_CONFIG_HOME=$HOME/config XDG_DATA_HOME=$HOME/share
        export OPENARC_DATA_DIR=$HOME/data OPENARC_CHAT_ROOT=$HOME/chat XDG_CACHE_HOME=$HOME/cache
        mkdir -p "$HOME"/{run,tmp,config,share,data,chat,cache}
        printf 'browser.settings.onboardingCompleted\tflag\t1\nbrowser.settings.appLanguage\ttext\ten\n' > "$OPENARC_DATA_DIR/Preferences"
        [[ -z "$CHECK_EDITION" ]] || printf 'browser.settings.updateEdition\ttext\t%s\n' "$CHECK_EDITION" >> "$OPENARC_DATA_DIR/Preferences"
        echo '<!doctype html><title>Retained tab</title><style>body{background:#e1eae9;font:22px sans-serif;color:#173938;text-align:center;padding:18vh 5%}small{letter-spacing:3px}</style><small>OPENARC</small><h1>Retained tab</h1><p>Local update test</p>' > fixture.html
        xvfb-run -a -n 357 -s "-screen 0 1440x960x24 -nolisten tcp" dbus-run-session -- bash -seu <<'CHECK'
windows() { xdotool search --onlyvisible --class openarc || true; }
capture() { import -window root "$1.png"; }
# Both Restart and Ctrl+Q show the same confirmation. Verify each transition
# before sending the next input, or a missed Restart could pass as Cancel + Quit.
check_dialog() {
    python3 - "$1" <<'PYTHON'
import subprocess, sys

def crop(frame, bounds):
    return subprocess.check_output(["convert", frame + ".png", "-crop", bounds,
                                    "+repage", "-depth", "8", "RGB:-"])

frame = sys.argv[1]
# Inspect the primary button around the confirmation click, allowing for its
# white label, keycap and hover changes. The fixture underneath is pale green.
button = crop(frame, "80x30+834+500")
blue = sum(b > max(r, g) + 50 for r, g, b in zip(button[::3], button[1::3], button[2::3]))
if frame == "cancelled":
    # Compare only the dialog area. The update toast can change independently.
    bounds = "450x211+495+350"
    if blue or crop(frame, bounds) != crop("downloaded", bounds):
        sys.exit("Cancel did not restore the page before Ctrl+Q")
elif blue < 1200:
    sys.exit(f"{frame}: expected the confirmation dialog before clicking")
PYTHON
}
wait_log() {
    for _ in {1..180}; do
        grep -Fq "$1" shell.log && return
        sleep .5
    done
    echo "Timed out waiting for $1" >&2
    capture timeout
    exit 1
}
# Use a fresh Secret Service on this display's own bus. A system keyring dialog would intercept clicks.
printf 'parity\n' | "$CHECK_KEYRING" --login > keyring.log 2>&1 &
keyring=$!
trap 'kill "$keyring" 2>/dev/null || true' EXIT
sleep 1
kill -0 "$keyring"
sha256sum OpenArc.AppImage > before.sha256
./OpenArc.AppImage --runtime-suffix=package-test --use-mock-keychain --openarc-shell-log=debug \
    --openarc-shell-log-file="$PWD/shell.log" "file://$PWD/fixture.html" > launch.log 2>&1 &
browser=$!
trap 'kill "$keyring" "$browser" 2>/dev/null || true' EXIT
touch shell.log
version=$(cat ../version)
wait_log "update $version downloaded and checked"
sleep 2
capture downloaded
xdotool mousemove 156 815 sleep .6 mousemove 150 806 sleep .3 click 1
sleep 1
capture prompt
check_dialog prompt
if [[ ${PWD##*/} == cancel ]]; then
    xdotool mousemove 759 515 click 1
    sleep 1
    sha256sum -c before.sha256
    capture cancelled
    check_dialog cancelled
    xdotool windowfocus "$(windows | head -1)" key ctrl+q
    sleep 1
    capture quit
    check_dialog quit
fi
# Another edition of the same build logs the same version at each launch, so count the launches.
launches() { grep -Fc "updates: version $version," shell.log || true; }
launched=$(launches)
xdotool mousemove 871 512 click 1
wait_log "installed update $version"
sha256sum OpenArc.AppImage > after.sha256
sha256sum -c ../expected.sha256
if [[ ${PWD##*/} == cancel ]]; then
    sleep 6
    capture stopped
    if [[ -n $(windows) ]] || [[ $(launches) != "$launched" ]]; then
        echo "An ordinary Quit restarted the app after cancellation" >&2
        exit 1
    fi
else
    for _ in {1..180}; do [[ $(launches) == "$launched" ]] || break; sleep .5; done
    [[ $(launches) != "$launched" ]] || { echo "The new version did not start" >&2; capture timeout; exit 1; }
    sleep 5
    capture restored
    # A WebKitGTK page is a window of its own on X11.
    if [[ "$CHECK_EDITION" == webkit ]]; then [[ -n $(windows) ]]; else [[ $(windows | wc -l) == 1 ]]; fi
    # Match the local page, including the heading, independently of the update toast.
    for file in downloaded restored; do
        convert "$file.png" -crop 700x300+480+120 +repage RGB:- > "$file.rgb"
    done
    # Another engine draws the same page with its own fonts: there the background below tells it is back.
    [[ "$CHECK_EDITION" == webkit || "$CHECK_EDITION" == ladybird ]] || cmp downloaded.rgb restored.rgb
    test "$(convert restored.png -format '%[hex:p{510,160}]' info: | cut -c1-6)" = E1EAE9
    rm downloaded.rgb restored.rgb
    xdotool windowfocus "$(windows | head -1)" key ctrl+q sleep 1 key Return
    sleep 2
    [[ -z $(windows) ]]
fi
CHECK
    ) >"$mode/check.log" 2>&1
    echo "$mode passed"
done
