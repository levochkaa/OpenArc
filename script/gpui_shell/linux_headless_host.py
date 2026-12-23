"""The headless check's steps, run on the Linux host itself (script/gpui_shell/linux_headless_check.py sends this file
on standard input): a shell without a display starts `openarc serve`, drives it with the `openarc` command line and
looks at what it left behind. Prints the report as JSON on its last line.

  python3 - LAYOUT WORK [SYNC_DIR]

LAYOUT is the folder with `openarc` (the build host's ~/openarc-desktop/linux, or an installed copy), WORK a folder
of the run's own for its profiles, pages and downloads, SYNC_DIR the folder of the run's sync server
(parity/sync_server.sh) for the account steps; without it they are skipped.
"""

import http.server
import json
import os
import re
import signal
import socket
import subprocess
import sys
import threading
import time
from pathlib import Path

LAYOUT = Path(sys.argv[1]).resolve()
WORK = Path(sys.argv[2]).resolve()
SYNC_DIR = Path(sys.argv[3]).resolve() if len(sys.argv) > 3 and sys.argv[3] else None
ONLY = set(sys.argv[4:])
OPENARC = str(LAYOUT / "openarc")
PAGES_PORT = 47781
SYNC_PORT = 47770
SITE = f"http://127.0.0.1:{PAGES_PORT}"
EMAIL = "headless-check@openarc.test"
UNIT = "openarc-headless-check.service"
PASSWORD = "correct horse battery staple"

PAGES = {
    "index.html": """<!doctype html><title>Headless check</title>
<h1>Headless check</h1>
<p id="static">Text in the markup.</p>
<p id="computed">not yet</p>
<a id="next" href="second.html">Second page</a>
<a id="file" href="report.txt" download="report.txt">Download the report</a>
<form onsubmit="event.preventDefault(); document.getElementById('echo').textContent = 'typed: ' + this.word.value">
  <label>Word <input name="word" id="word"></label>
  <button id="say">Say</button>
</form>
<p id="echo"></p>
<script>
  document.cookie = 'kept=' + (new URLSearchParams(location.search).get('keep') || 'yes') + '; max-age=86400; path=/';
  setTimeout(async () => {
    const data = await (await fetch('data.json')).json();
    document.getElementById('computed').textContent = 'computed: ' + (data.left * data.right);
  }, 300);
</script>
""",
    "second.html": "<!doctype html><title>Second page</title><h1>Second page</h1><p>Reached by a click.</p>",
    "cookie.html": """<!doctype html><title>Cookie</title><p id="cookie"></p>
<script>document.getElementById('cookie').textContent = 'cookie: ' + document.cookie</script>
""",
    "login.html": """<!doctype html><title>Sign in</title>
<form onsubmit="event.preventDefault();
  document.title = 'signed-in:' + this.username.value + ':' + (this.password.value === '%s')">
  <label>Username <input name="username" autocomplete="username"></label>
  <label>Password <input name="password" type="password" autocomplete="current-password"></label>
  <button id="enter">Sign in</button>
</form>
""" % PASSWORD,
    "data.json": '{"left": 6, "right": 7}',
    "report.txt": "the report's own text\n",
}

results = []


def log(text):
    print(text, file=sys.stderr, flush=True)


def record(name, problem=None, detail=""):
    results.append({"name": name, "ok": problem is None, "problem": problem, "detail": detail})
    log(f"{'ok  ' if problem is None else 'FAIL'} {name}{': ' + problem if problem else ''}")


def step(name):
    """Runs the function as a step unless the run names others; an exception is the step's failure."""

    def run(function):
        if ONLY and name not in ONLY and not name.startswith("setup"):
            return function
        try:
            problem = function()
        except subprocess.TimeoutExpired as error:
            problem = f"timed out: {' '.join(map(str, error.cmd))[:160]}"
        except Exception as error:  # noqa: BLE001 - every failure is the step's
            problem = f"{type(error).__name__}: {error}"
        record(name, problem)
        return function

    return run


def wait(condition, seconds, interval=0.25):
    deadline = time.monotonic() + seconds
    while time.monotonic() < deadline:
        value = condition()
        if value:
            return value
        time.sleep(interval)
    return condition()


class Pages(http.server.SimpleHTTPRequestHandler):
    def log_message(self, *_arguments):
        pass


def serve_pages():
    folder = WORK / "pages"
    folder.mkdir(parents=True, exist_ok=True)
    for name, text in PAGES.items():
        (folder / name).write_text(text)
    handler = lambda *arguments: Pages(*arguments, directory=str(folder))  # noqa: E731
    http.server.ThreadingHTTPServer.allow_reuse_address = True
    server = http.server.ThreadingHTTPServer(("127.0.0.1", PAGES_PORT), handler)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server


class Browser:
    """One headless OpenArc on a data folder of its own."""

    def __init__(self, name, sync=None, unit=None):
        self.name = name
        # The service of the run's own, beside the one a person may have installed on this host.
        self.unit = unit
        self.data = WORK / name
        self.downloads = WORK / f"{name}-downloads"
        self.log = WORK / f"{name}.log"
        self.process = None
        self.before = 0
        self.sync = sync

    def environment(self, session=None, extra=None):
        # What a shell over ssh has, without a display and without an agent's own session variables.
        keep = ("HOME", "USER", "LOGNAME", "PATH", "LANG", "XDG_RUNTIME_DIR")
        environment = {name: os.environ[name] for name in keep if name in os.environ}
        environment["OPENARC_DATA_DIR"] = str(self.data)
        # A server of the run's own, or none: never the person's account server.
        environment["OPENARC_SYNC_BASE_URL"] = self.sync or ""
        if session:
            environment["OPENARC_SESSION"] = session
        if self.unit:
            environment["OPENARC_HEADLESS_UNIT"] = self.unit
        environment.update(extra or {})
        return environment

    def prepare(self):
        subprocess.run(["rm", "-rf", str(self.data), str(self.downloads)], check=True)
        self.data.mkdir(parents=True)
        self.downloads.mkdir(parents=True)
        (self.data / "Preferences").write_text(
            f"browser.settings.downloadDirectoryPath\ttext\t{self.downloads}\n"
            "browser.settings.appLanguage\ttext\ten\n")

    def start(self, *arguments):
        """Starts `openarc serve` and waits until it says agents reach it."""
        self.before = self.log.stat().st_size if self.log.exists() else 0
        with self.log.open("ab") as output:
            self.process = subprocess.Popen([OPENARC, "serve", *arguments], env=self.environment(),
                                            stdin=subprocess.DEVNULL, stdout=output, stderr=output,
                                            start_new_session=True)
        if not wait(lambda: "Agents reach it at" in self.said() or self.process.poll() is not None, 90):
            raise RuntimeError(f"{self.name} did not open its agent socket; see {self.log}")
        if self.process.poll() is not None:
            raise RuntimeError(f"{self.name} ended at once ({self.process.returncode}): {self.said()[-300:]}")

    def said(self):
        """What this start wrote to the log."""
        if not self.log.exists():
            return ""
        with self.log.open("rb") as log:
            log.seek(self.before)
            return log.read().decode(errors="replace")

    def stop(self, seconds=30):
        """SIGTERM to the supervisor, as systemd stops it; its exit code, or None if it had to be killed."""
        if self.process is None or self.process.poll() is not None:
            return self.process.returncode if self.process else 0
        self.process.send_signal(signal.SIGTERM)
        try:
            return self.process.wait(seconds)
        except subprocess.TimeoutExpired:
            os.killpg(self.process.pid, signal.SIGKILL)
            self.process.wait()
            return None

    def run(self, *arguments, session=None, stdin=None, timeout=60, extra=None):
        return subprocess.run([OPENARC, *arguments], env=self.environment(session, extra), input=stdin,
                              capture_output=True, text=True, timeout=timeout)

    def call(self, *arguments, session=None, stdin=None, timeout=60):
        """The command's output; its failure raises with what it said."""
        result = self.run(*arguments, session=session, stdin=stdin, timeout=timeout)
        if result.returncode != 0:
            raise RuntimeError(f"openarc {' '.join(arguments)}: {(result.stderr or result.stdout).strip()[:300]}")
        return result.stdout

    def json(self, *arguments, session=None):
        return json.loads(self.call("--json", *arguments, session=session))

    def children(self):
        """The supervisor's processes: every one in its session."""
        if self.process is None:
            return []
        listing = subprocess.run(["ps", "-o", "pid=,args=", "--sid", str(self.process.pid)], capture_output=True,
                                 text=True).stdout
        return [line.strip() for line in listing.splitlines() if line.strip()]

    def display(self):
        for line in self.children():
            match = re.search(r"Xvfb (:\d+) .*-auth (\S+)", line)
            if match:
                return match.group(1), match.group(2)
        return None


def main():
    for name in ("DISPLAY", "WAYLAND_DISPLAY"):
        os.environ.pop(name, None)
    WORK.mkdir(parents=True, exist_ok=True)
    pages = serve_pages()
    sync_url = f"http://127.0.0.1:{SYNC_PORT}" if SYNC_DIR else None
    first = Browser("first", sync_url)
    second = Browser("second", sync_url)
    refused = Browser("refused")
    service = Browser("service", unit=UNIT)
    try:
        scenario(first, second, refused, service)
    finally:
        for browser in (first, second, refused):
            browser.stop()
        service.run("service", "uninstall")
        pages.shutdown()
    print(json.dumps({"results": results, "work": str(WORK)}))


def scenario(first, second, refused, service):
    person_tab = {}

    @step("setup: no display in the environment")
    def _():
        shown = [name for name in ("DISPLAY", "WAYLAND_DISPLAY") if first.environment().get(name)]
        return f"the environment names {shown}" if shown else None

    @step("a graphical launch without XWayland exits before opening the profile")
    def _():
        first.prepare()
        prefs = first.data / "Preferences"
        for value in ("0", "1"):
            prefs.write_text(f"BrowserWebKitEngine\tflag\t{value}\n")
            before = prefs.read_bytes()
            result = first.run("--new-tab", "about:blank", extra={"WAYLAND_DISPLAY": "wayland-test"}, timeout=8)
            if result.returncode != 1 or "XWayland" not in result.stderr:
                return f"WebKit {value}, exit {result.returncode}: {result.stderr.strip()[:300]}"
            if prefs.read_bytes() != before or (first.data / "agent.sock").exists():
                return f"WebKit {value} changed preferences or left an agent socket"
        return None

    @step("a machine without Xvfb is told what to install")
    def _():
        first.prepare()
        result = first.run("serve", "--allow-agents", extra={"PATH": "/nonexistent"}, timeout=20)
        if result.returncode == 0 or "Xvfb" not in result.stderr or "apt install xvfb" not in result.stderr:
            return f"exit {result.returncode}: {result.stderr.strip()[:200]}"
        return None

    @step("serve refuses what it does not take")
    def _():
        result = first.run("serve", "--no-sandbox", timeout=20)
        return None if result.returncode != 0 and "does not take" in result.stderr else result.stderr.strip()[:200]

    @step("setup: serve starts without a display")
    def _():
        first.prepare()
        first.start("--allow-agents")
        status = first.json("status")
        return None if status.get("windows") == 1 else f"status: {status}"

    @step("the display is the browser's own and takes a cookie")
    def _():
        display = first.display()
        if not display:
            return f"no Xvfb with -auth among {first.children()[:3]}"
        number, authority = display
        line = next(line for line in first.children() if "Xvfb" in line)
        if "-nolisten tcp" not in line:
            return f"the X server may listen on TCP: {line}"
        if os.stat(authority).st_mode & 0o077:
            return f"{authority} is readable by others"
        probe = ["xdpyinfo", "-display", number]
        without = subprocess.run(probe, env={"PATH": os.environ["PATH"], "XAUTHORITY": "/dev/null"},
                                 capture_output=True, text=True, timeout=20)
        with_cookie = subprocess.run(probe, env={"PATH": os.environ["PATH"], "XAUTHORITY": authority},
                                     capture_output=True, text=True, timeout=20)
        if without.returncode == 0:
            return "the display answers a client without the cookie"
        if with_cookie.returncode != 0:
            return f"the display refuses its own cookie: {with_cookie.stderr.strip()[:160]}"
        return None

    @step("nothing listens on the network, and the socket is the user's alone")
    def _():
        pids = {line.split()[0] for line in first.children()}
        listening = subprocess.run(["ss", "-H", "-ltnp"], capture_output=True, text=True).stdout
        ours = [line for line in listening.splitlines() if any(f"pid={pid}," in line for pid in pids)]
        if ours:
            return f"listening TCP sockets: {ours}"
        if any("--remote-debugging" in line for line in first.children()):
            return "the engine was started with a debugging port"
        mode = os.stat(first.data / "agent.sock").st_mode & 0o777
        return None if mode == 0o600 else f"agent.sock has mode {oct(mode)}"

    @step("a second serve on the profile is refused")
    def _():
        result = first.run("serve", "--allow-agents", timeout=30)
        return None if result.returncode != 0 and "already runs" in result.stderr else (
            f"exit {result.returncode}: {result.stderr.strip()[:200]}")

    @step("no welcome, prompt or second window comes up")
    def _():
        number, authority = first.display()
        environment = {"PATH": os.environ["PATH"], "XAUTHORITY": authority, "DISPLAY": number}
        names = subprocess.run("xdotool getdisplaygeometry; "
                               "for w in $(xdotool search --onlyvisible --maxdepth 1 --name ''); do "
                               "xdotool getwindowgeometry $w | tr '\\n' ' '; echo; done", shell=True,
                               env=environment, capture_output=True, text=True, timeout=30).stdout
        screen, *windows = names.splitlines()
        sizes = [tuple(map(int, found.groups())) for found in
                 (re.search(r"Geometry: (\d+)x(\d+)", line) for line in windows) if found]
        # The browser's window; the root window and the command bar a window without tabs opens are not counted.
        whole = tuple(map(int, screen.split()))
        large = [size for size in sizes if size[0] >= 600 and size[1] >= 500 and size != whole]
        if len(large) != 1:
            return f"{len(large)} large windows on the display: {names.strip()[:300]}"
        preferences = (first.data / "Preferences").read_text()
        return "the welcome was marked done" if "onboardingCompleted" in preferences else None

    @step("open and read a page")
    def _():
        opened = first.json("open", f"{SITE}/index.html")
        person_tab["id"] = opened.get("tab")
        if opened.get("title") != "Headless check":
            return f"open answered {opened}"
        text = first.call("read")
        return None if "Text in the markup." in text else f"read: {text[:200]}"

    @step("a page's script runs")
    def _():
        found = wait(lambda: "computed: 42" in first.call("read"), 15)
        if not found:
            return f"read: {first.call('read')[:200]}"
        answer = first.json("eval", "6 * 7")
        return None if answer.get("value") == 42 else f"eval answered {answer}"

    @step("snapshot, fill and click")
    def _():
        outline = first.call("snapshot", "-i")
        refs = {name: ref for _, name, ref in re.findall(r'(textbox|button|link) "([^"]+)" \[ref=(e\d+)\]', outline)}
        for wanted in ("Word", "Say", "Second page"):
            if wanted not in refs:
                return f"no {wanted!r} among the controls: {outline[:300]}"
        first.call("fill", f"@{refs['Word']}", "headless")
        first.call("click", f"@{refs['Say']}")
        if not wait(lambda: "typed: headless" in first.call("read"), 10):
            return f"the form did not take the word: {first.call('read')[:200]}"
        first.call("click", f"@{refs['Second page']}")
        if not wait(lambda: "Reached by a click." in first.call("read"), 15):
            return f"the link did not open: {first.call('read')[:200]}"
        first.call("back")
        return None if wait(lambda: "Text in the markup." in first.call("read"), 15) else "back did not return"

    @step("screenshot")
    def _():
        path = WORK / "page.png"
        path.unlink(missing_ok=True)
        first.call("screenshot", str(path))
        described = subprocess.run(["identify", "-format", "%m %w %h %k", str(path)], capture_output=True, text=True,
                                   timeout=60).stdout.split()
        if len(described) != 4 or described[0] != "PNG":
            return f"not a PNG: {described}"
        width, height, colors = map(int, described[1:])
        return None if width >= 600 and height >= 400 and colors >= 16 else f"{width}x{height}, {colors} colors"

    @step("an agent's tabs open in the background")
    def _():
        before = first.json("status").get("selectedTab")
        if not before or before != person_tab.get("id"):
            return f"the person's tab is not the one shown: {before}"
        opened = first.json("open", f"{SITE}/second.html", session="agent-a")
        after = first.json("status").get("selectedTab")
        if after != before:
            return f"the shown tab changed from {before} to {after}"
        own = first.call("tabs", session="agent-a")
        marks = [line.split(opened["tab"])[0] for line in own.splitlines() if opened["tab"] in line]
        if not marks or ">" not in marks[0]:
            return f"the session's tab is not marked as its own: {own[:300]}"
        if "Reached by a click." not in first.call("read", session="agent-a"):
            return "the session does not read its own tab"
        if "Text in the markup." not in first.call("read"):
            return "a shell without a session no longer reads the shown tab"
        # Another session may not close it; its own closes it.
        other = first.run("close", opened["tab"], session="agent-b")
        if other.returncode == 0:
            return "another session closed the tab"
        first.call("close", opened["tab"], session="agent-a")
        return None if opened["tab"] not in first.call("tabs") else "the session's tab stayed after close"

    @step("a background tab that stands still gives its picture")
    def _():
        path = WORK / "background.png"
        opened = first.json("open", f"{SITE}/second.html", session="agent-a")
        for _ in range(3):
            path.unlink(missing_ok=True)
            first.call("screenshot", str(path), session="agent-a", timeout=15)
            if not path.exists():
                return "no picture"
        first.call("close", opened["tab"], session="agent-a")
        return None

    @step("downloads go to the profile's folder")
    def _():
        outline = first.call("snapshot", "-i")
        ref = re.search(r'link "Download the report" \[ref=(e\d+)\]', outline)
        if not ref:
            return f"no download link: {outline[:300]}"
        first.call("click", f"@{ref.group(1)}")
        clicked = first.downloads / "report.txt"
        if not wait(lambda: clicked.exists() and clicked.read_text() == PAGES["report.txt"], 20):
            return f"the clicked download is not in {first.downloads}: {os.listdir(first.downloads)}"
        fetched = WORK / "fetched.txt"
        fetched.unlink(missing_ok=True)
        first.call("download", f"{SITE}/report.txt", str(fetched))
        if not fetched.exists() or fetched.read_text() != PAGES["report.txt"]:
            return "openarc download did not write the file"
        # Without a path the answer names where the file is, under the address's own name.
        unnamed = first.json("download", f"{SITE}/report.txt")
        kept = Path(unnamed.get("path", ""))
        if not kept.name.endswith("-report.txt") or kept.read_text() != PAGES["report.txt"]:
            return f"openarc download without a path answered {unnamed}"
        kept.unlink()
        listed = first.call("downloads")
        return None if "report.txt" in listed else f"downloads does not list it: {listed[:200]}"

    @step("a saved sign-in is kept, listed without its password and filled by the browser")
    def _():
        added = first.run("logins", "add", SITE, "ada", stdin=PASSWORD + "\n")
        if added.returncode != 0:
            return f"logins add: {added.stderr.strip()[:200]}"
        listed = first.call("logins")
        if "ada" not in listed or PASSWORD in listed:
            return f"logins: {listed[:200]}"
        store = first.data / "Headless Credentials.json"
        if os.stat(store).st_mode & 0o077:
            return f"{store.name} is readable by others"
        if PASSWORD in store.read_text():
            return "the password is in the file as typed"
        page = first.json("open", f"{SITE}/login.html", session="agent-a")["tab"]
        answer = first.call("signin", session="agent-a")
        if PASSWORD in answer:
            return "signin answered with the password"
        outline = first.call("snapshot", "-i", session="agent-a")
        ref = re.search(r'button "Sign in" \[ref=(e\d+)\]', outline)
        if not ref:
            return f"no Sign in button: {outline[:300]}"
        first.call("click", f"@{ref.group(1)}", session="agent-a")
        if not wait(lambda: "signed-in:ada:true" in first.call("tabs", session="agent-a"), 10):
            return f"the page did not get the sign-in: {first.call('tabs', session='agent-a')[:300]}"
        leaked = first.run("eval", "document.querySelector('[type=password]').value", session="agent-a")
        if PASSWORD in leaked.stdout:
            return "a script read the filled password back"
        first.call("close", page, session="agent-a")
        return None

    @step("SIGTERM closes the browser and its display")
    def _():
        display = first.display()
        pids = [int(line.split()[0]) for line in first.children()]
        started = time.monotonic()
        code = first.stop()
        if code != 0:
            return f"the supervisor ended with {code}"
        alive = lambda: [pid for pid in pids if Path(f"/proc/{pid}").exists()]  # noqa: E731
        if not wait(lambda: not alive(), 5):
            return f"processes left: {alive()}"
        if Path(display[1]).exists():
            return f"the cookie {display[1]} is still there"
        log(f"     closed in {time.monotonic() - started:.1f} s")
        return None

    @step("a restart keeps the cookie, the tab and the sign-in")
    def _():
        first.start("--allow-agents")
        tabs = first.call("tabs")
        if f"{SITE}/index.html" not in tabs:
            return f"the person's tab is gone: {tabs[:300]}"
        page = first.json("open", f"{SITE}/cookie.html", session="agent-a")["tab"]
        text = first.call("read", session="agent-a")
        first.call("close", page, session="agent-a")
        if "kept=yes" not in text:
            return f"the cookie is gone: {text[:200]}"
        return None if "ada" in first.call("logins") else "the saved sign-in is gone"

    @step("without --allow-agents a program is refused at once")
    def _():
        refused.prepare()
        refused.start()
        started = time.monotonic()
        result = refused.run("status", timeout=30)
        took = time.monotonic() - started
        refused.stop()
        if result.returncode == 0 or "--allow-agents" not in result.stderr:
            return f"exit {result.returncode}: {(result.stderr or result.stdout).strip()[:200]}"
        return None if took < 5 else f"the refusal took {took:.0f} s"

    @step("the service installs, starts with a command and survives its browser's crash")
    def _():
        service.prepare()
        installed = service.run("service", "install", "--allow-agents", timeout=120)
        if installed.returncode != 0:
            return f"service install: {(installed.stderr or installed.stdout).strip()[:300]}"

        def show(name):
            return subprocess.run(["systemctl", "--user", "show", UNIT, f"--property={name}", "--value"],
                                  capture_output=True, text=True).stdout.strip()

        if not wait(lambda: service.run("status").returncode == 0, 90, 1):
            return f"the service's browser does not answer: {show('ActiveState')}"
        if show("UnitFileState") != "enabled":
            return f"the unit is {show('UnitFileState')}"
        journal = subprocess.run(["journalctl", "--user", "--unit", UNIT, "--no-pager", "--lines", "200"],
                                 capture_output=True, text=True).stdout
        if "OpenArc runs headless" not in journal:
            return f"the journal lacks the service's output: {journal[-200:]}"
        # The browser dies: systemd starts the service again.
        main = show("MainPID")
        browser = subprocess.run(["pgrep", "-P", main, "-f", "chrome-engine/chrome"], capture_output=True,
                                 text=True).stdout.split()
        if not browser:
            return f"no browser under the service's process {main}"
        os.kill(int(browser[0]), signal.SIGKILL)
        if not wait(lambda: show("MainPID") not in ("0", main) and service.run("status").returncode == 0, 90, 1):
            return f"the service did not come back: {show('ActiveState')}, restarts {show('NRestarts')}"
        # Stopped, the next command starts it.
        service.call("service", "stop")
        if show("ActiveState") == "active":
            return "service stop left it running"
        started = service.run("status", timeout=120)
        if started.returncode != 0 or "Starting OpenArc" not in started.stderr:
            return f"a command did not start the service: {(started.stderr or started.stdout).strip()[:300]}"
        removed = service.run("service", "uninstall", timeout=60)
        if removed.returncode != 0 or show("ActiveState") == "active":
            return f"service uninstall: {removed.stderr.strip()[:200]}, {show('ActiveState')}"
        unit_file = Path.home() / ".config/systemd/user" / UNIT
        return f"{unit_file} is still there" if unit_file.exists() else None

    if not SYNC_DIR:
        record("the account steps", None, "skipped: no sync server for the run")
        return

    def mailed_codes():
        return re.findall(r"\b\d{6}\b", (SYNC_DIR / "mail.log").read_text(errors="replace"))

    def mailed_code():
        codes = mailed_codes()
        return codes[-1] if codes else None

    def sign_in(browser):
        """Asks for a code, reads it from the run's mail sink and signs in; what the last command said."""
        sent = len(mailed_codes())
        asked = browser.run("account", "signin", EMAIL)
        if asked.returncode != 0:
            raise RuntimeError(f"account signin: {asked.stderr.strip()[:200]}")
        if not wait(lambda: len(mailed_codes()) > sent, 20):
            raise RuntimeError("no code reached the mail sink")
        return browser.call("account", "verify", mailed_code())

    @step("the account: signed out, a wrong code, then signed in and syncing")
    def _():
        said = first.call("account")
        if not said.startswith("Signed out."):
            return f"account: {said[:200]}"
        asked = first.run("account", "signin", EMAIL)
        if asked.returncode != 0 or EMAIL not in asked.stdout:
            return f"account signin: {(asked.stderr or asked.stdout).strip()[:200]}"
        if not wait(mailed_code, 20):
            return "no code reached the mail sink"
        code = mailed_code()
        wrong = first.run("account", "verify", "000000" if code != "000000" else "111111")
        if wrong.returncode == 0:
            return "a wrong code signed in"
        said = first.call("account", "verify", " ".join(code))
        if f"Signed in as {EMAIL}. Sync is on." not in said:
            return f"account verify: {said[:200]}"
        if not wait(lambda: first.json("account").get("lastSync"), 60, 1):
            return f"sync did not reach the server: {first.call('account')[:200]}"
        # The session token is in the profile's file, not in what the command prints.
        return "account printed a token" if "accessToken" in first.call("account", "--json") else None

    @step("a restart stays signed in")
    def _():
        first.stop()
        first.start("--allow-agents")
        said = first.call("account")
        return None if said.startswith(f"Signed in as {EMAIL}. Sync is on.") else f"account: {said[:200]}"

    @step("a second device joins the account and the two see each other's tabs")
    def _():
        second.prepare()
        second.start("--allow-agents")
        # The server sends an address one code a minute.
        log("     waiting a minute for the server to send the address another code")
        time.sleep(62)
        said = sign_in(second)
        if f"Signed in as {EMAIL}. Sync is on." not in said:
            return f"the second device: {said[:200]}"
        if not wait(lambda: f"{SITE}/index.html" in second.call("tabs"), 90, 2):
            return f"the first device's tab did not arrive: {second.call('tabs')[:300]}"
        second.call("open", f"{SITE}/second.html")
        if not wait(lambda: f"{SITE}/second.html" in first.call("tabs"), 120, 2):
            return f"the second device's tab did not arrive: {first.call('tabs')[:300]}"
        return None

    @step("sign out stays signed out and keeps the tabs")
    def _():
        said = second.call("account", "signout")
        if not said.startswith("Signed out."):
            return f"account signout: {said[:200]}"
        second.stop()
        second.start("--allow-agents")
        if not second.call("account").startswith("Signed out."):
            return f"after a restart: {second.call('account')[:200]}"
        return None if f"{SITE}/index.html" in second.call("tabs") else "the tabs went with the sign-out"


main()
