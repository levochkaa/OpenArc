#!/bin/bash
# Verify Settings > Profiles > Clear Browsing Data through X11. Run on a Linux build:
# OPENARC_LADYBIRD_ROOT=~/ladybird-linux/dist ./linux_ladybird_clear_check.sh /path/to/openarc new-report
set -euo pipefail
umask 077
browser=$(realpath "${1:?path to openarc}")
package=$(realpath "${OPENARC_LADYBIRD_ROOT:-$(dirname "$browser")/ladybird}")
mkdir "${2:?new report directory}"
cd "$2"
app=$(mktemp -d "${OPENARC_TEST_TMP:-/tmp}/ladybird-check.XXXXXXXX")
trap 'rm -rf -- "$app"' EXIT
export CHECK_KEYRING
CHECK_KEYRING=$(command -v oo7-daemon || echo "$HOME/.cargo/bin/oo7-daemon")
test -x "$CHECK_KEYRING"
cp "$browser" "$app/openarc"
cp -a "$package" "$app/ladybird"
export BROWSER_BIN=$app/openarc OPENARC_LADYBIRD_HOST=$app/ladybird/bin/openarc-ladybird
sha256sum "$BROWSER_BIN" "$OPENARC_LADYBIRD_HOST" > before.sha256
export HOME=$PWD/home OPENARC_DATA_DIR=$PWD/home/data
export XDG_RUNTIME_DIR=$HOME/run XDG_CONFIG_HOME=$HOME/config XDG_DATA_HOME=$HOME/share
export XDG_CACHE_HOME=$HOME/cache OPENARC_CHAT_ROOT=$HOME/chat TMPDIR=$HOME/tmp
export XDG_SESSION_TYPE=x11 PULSE_SERVER=unix:/nonexistent
unset WAYLAND_DISPLAY
mkdir -p "$HOME"/{run,tmp,config,share,data,chat,cache}
printf 'browser.settings.onboardingCompleted\tflag\t1\nbrowser.settings.appLanguage\ttext\ten\n' > "$OPENARC_DATA_DIR/Preferences"
xvfb-run -a -n 433 -s "-screen 0 1600x1000x24 -nolisten tcp -noreset" dbus-run-session -- bash -seu <<'CHECK'
printf 'parity\n' | "$CHECK_KEYRING" --login > keyring.log 2>&1 &
keyring=$!
python3 -u - >server.log 2>&1 <<'PY' &
import http.server
from pathlib import Path


class Pages(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        if self.path == "/cleared":
            Path("restored-clean").touch()
            self.send_response(204)
            self.end_headers()
            return
        data = b"""<!doctype html><title>Waiting</title><body><script>
            if (SEED) {
                localStorage.fixture = "test";
                document.cookie = "fixture=test;max-age=3600;path=/";
            }
            document.body.textContent = document.title = "Site data " + localStorage.fixture + " " + document.cookie;
            if (!localStorage.fixture && !document.cookie) fetch("/cleared");
        </script>"""
        data = data.replace(b"SEED", b"false" if Path("skip").exists() else b"true")
        self.send_response(200)
        self.send_header("Cache-Control", "no-store")
        self.send_header("Content-Type", "text/html")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


with http.server.HTTPServer(("127.0.0.1", 0), Pages) as server:
    Path("url").write_text("http://127.0.0.1:%d/" % server.server_port)
    server.serve_forever()
PY
server=$!
cleanup() {
    # Only our private copy, including the process started by Relaunch Now.
    for process in "${pid:-}" $(xdotool search --onlyvisible --maxdepth 1 --name '^OpenArc$' getwindowpid %@); do
        if [[ -n "$process" && $(readlink "/proc/$process/exe") == "$BROWSER_BIN" ]]; then
            kill "$process" 2>/dev/null || true
        fi
    done
    kill "$keyring" "$server" 2>/dev/null || true
}
trap cleanup EXIT
sleep 1
printf 'Xcursor.size: 24\nXft.dpi: 96\n' | xrdb -merge
xdotool mousemove 10 12
"$BROWSER_BIN" --no-activate "$(cat url)" --openarc-engine=ladybird --runtime-suffix=clear-test \
    --openarc-shell-log=debug --openarc-shell-log-file="$PWD/shell.log" > app.log 2>&1 &
pid=$!
window() { xdotool search --onlyvisible --maxdepth 1 --name "$1"; }
wait_window() {
    for _ in {1..80}; do
        window "$1" && return
        sleep .2
    done
    import -window root timeout.png
    exit 1
}
shot() { sleep .8; import -window root "$1.png"; }
counts() {
    python3 - <<'PY'
import sqlite3
with sqlite3.connect("file:home/data/Ladybird/data/Ladybird.db?mode=ro", uri=True) as db:
    print(*db.execute("SELECT (SELECT COUNT(*) FROM Cookies), (SELECT COUNT(*) FROM WebStorage)").fetchone())
PY
}
browser=$(wait_window '^OpenArc$')
sleep 3
shot start
touch skip
xdotool mousemove 169 507 click 1 windowfocus "$browser" key --delay 70 ctrl+comma
settings=$(wait_window '^(Accounts|General)$')
sleep 1
xdotool windowraise "$settings" windowfocus "$settings" mousemove --window "$settings" 194 27 click 1 sleep .6
xdotool mousemove --window "$settings" 387 479 click --repeat 28 --delay 50 5
shot profiles
# Ladybird persists its cookie jar every thirty seconds.
for _ in {1..40}; do
    [[ $(counts) == "1 1" ]] && break
    sleep 1
done
[[ $(counts) == "1 1" ]]
test ! -f restored-clean
for p in "home/data/Chrome/Profile 1/fixture" home/data/Ladybird-second/data/Ladybird.db \
         home/data/Ladybird/data/ContentBlocking/Lists/fixture; do
    mkdir -p "$(dirname "$p")"
    printf 'untouched' > "$p"
    sha256sum "$p" >> sentinels
done
prompt() {
    # Bare Xvfb has no window manager to restore focus after Cancel.
    # Re-enter the row even when Return left the pointer over the button.
    xdotool windowraise "$settings" windowfocus "$settings" \
        mousemove --window "$settings" 183 549 sleep .25 \
        mousemove --window "$settings" 118 578 sleep .25 click 1
    wait_window '^Clear Browsing Data$'
}
dialog=$(prompt)
shot confirm
xdotool windowfocus "$dialog" key Return
shot cancelled
if window '^Clear Browsing Data$'; then exit 1; fi
kill -0 "$pid"
[[ $(counts) == "1 1" ]]
# The engine can recreate its cache on restart. Check an individual file.
mkdir -p home/data/Ladybird/cache/RequestServer/Sites
touch home/data/Ladybird/cache/RequestServer/Sites/test-cache
echo "Cancel kept the process and both storage values"
dialog=$(prompt)
sleep .5
xdotool mousemove --window "$dialog" 220 198 click 1
for _ in {1..80}; do
    [[ -f restored-clean ]] && break
    sleep .25
done
shot restored
test -f restored-clean
if kill -0 "$pid" 2>/dev/null; then exit 1; fi
[[ $(counts) == "0 0" ]]
[[ $(grep -c 'Ladybird .* is ready' shell.log) == 2 ]]
test ! -e home/data/Ladybird/cache/RequestServer/Sites/test-cache
sha256sum -c sentinels
echo "Restart restored the same site with no cookie or localStorage"
CHECK
sha256sum "$BROWSER_BIN" "$OPENARC_LADYBIRD_HOST" > after.sha256
cmp before.sha256 after.sha256
echo PASS
