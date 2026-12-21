#!/usr/bin/env -S python3 -I
"""Checks a pi release with the chat's extension, without the app (docs/chat.md, docs/pi-updates.md).

Runs pi in RPC mode as the chat starts it (`--no-extensions`, builtin:mcp, builtin:tool-search,
Support/ChatAgent/extensions/openarc-chat.ts), against script/gpui_shell/chat_stub.py on the loopback, and plays:

  answer    a message the stand-in answers in words
  page      show_html, the extension's own tool
  path      read a file whose name begins with @ and contains a Unicode space
  command   bash, which waits for the extension's question; the check answers Allow
  apps      Cua Driver, when installed: tool_search loads its window list, the question comes, the check answers
            Allow in This Chat, and the driver lists the windows (only their titles reach the stand-in)

  script/chat_agent_check.py                      the release main pins, installed by the app
  script/chat_agent_check.py --pi PATH            another pi executable, such as a staged release
  script/chat_agent_check.py --no-computer        leave Cua Driver out
  script/chat_agent_check.py --computer PATH      another Cua Driver executable

The browser's own tools (`openarc mcp`) need the app's socket; the GPUI checks and a live copy cover them.
Exit status: 0 when every scenario passed.
"""

from __future__ import annotations

import argparse
import json
import os
import platform
import re
import shutil
import socket
import subprocess
import sys
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
EXTENSION = ROOT / "Support/ChatAgent/extensions/openarc-chat.ts"
STUB = ROOT / "script/gpui_shell/chat_stub.py"
RELEASE = ROOT / "Core/openarc-core/src/chat/release.rs"
IS_MAC = platform.system() == "Darwin"
MACHINE = "Mac" if IS_MAC else "computer"
# What the Linux launch passes on with Cua Driver (openarc_core::chat::prompt::launch).
DESKTOP_SESSION = ("DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "XDG_RUNTIME_DIR", "XDG_SESSION_TYPE",
                   "XDG_CURRENT_DESKTOP", "DBUS_SESSION_BUS_ADDRESS", "AT_SPI_BUS_ADDRESS")


def pinned_version() -> str:
    match = re.search(r'pub const VERSION: &str = "([^"]+)";', RELEASE.read_text())
    if not match:
        raise SystemExit(f"error: no VERSION in {RELEASE}")
    return match.group(1)


def installed_pi(version: str) -> Path:
    """Where the app installs the release (BrowserChatAgentInstaller, openarc_core::chat::release)."""
    if IS_MAC:
        root = Path.home() / "Library/Application Support/OpenArc/ChatAgent"
    else:
        root = Path(os.environ.get("XDG_DATA_HOME") or Path.home() / ".local/share") / "openarc/ChatAgent"
    return root / f"pi-{version}" / "pi" / "pi"


def cua_driver() -> Path | None:
    """Cua Driver where its installer puts it (openarc_agent_cli::cua_driver::find)."""
    if IS_MAC:
        bundle = "CuaDriver.app/Contents/MacOS/cua-driver"
        candidates = [Path("/Applications") / bundle, Path.home() / "Applications" / bundle]
    else:
        candidates = [Path.home() / ".local/bin/cua-driver"]
        if found := shutil.which("cua-driver"):
            candidates.append(Path(found))
    return next((path for path in candidates if path.is_file() and os.access(path, os.X_OK)), None)


def free_port() -> int:
    with socket.socket() as probe:
        probe.bind(("127.0.0.1", 0))
        return probe.getsockname()[1]


class Agent:
    """One pi process in RPC mode, as the chat runs it, for one conversation."""

    def __init__(self, pi: Path, folder: Path, session: str, computer: Path | None) -> None:
        agent = folder / "Agent"
        files = folder / "Files"
        home = str(Path.home())
        environment = {
            "HOME": home,
            "USER": os.environ.get("USER", ""),
            "LOGNAME": os.environ.get("USER", ""),
            "SHELL": "/bin/zsh" if IS_MAC else os.environ.get("SHELL", "/bin/sh"),
            "PATH": f"{home}/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin",
            "LANG": "en_US.UTF-8" if IS_MAC else "C.UTF-8",
            "TMPDIR": tempfile.gettempdir(),
            "PI_SKIP_VERSION_CHECK": "1",
            "OPENARC_SESSION": f"chat-{session}",
            "OPENARC_CHAT_READ_ROOTS": str(files),
            "OPENARC_CHAT_MACHINE": MACHINE,
        }
        if computer:
            environment["OPENARC_CHAT_COMPUTER"] = str(computer)
            if not IS_MAC:
                environment.update({name: os.environ[name] for name in DESKTOP_SESSION if name in os.environ})
        self.log = (folder / f"{session}.jsonl").open("w")
        self.process = subprocess.Popen(
            [str(pi), "--mode", "rpc", "--agent-dir", str(agent), "--session-dir", str(folder / "Conversations"),
             "--session-id", session, "--no-extensions", "--extension", "builtin:mcp",
             "--extension", "builtin:tool-search", "--extension", str(EXTENSION), "--no-skills",
             "--no-prompt-templates", "--no-themes", "--no-context-files"],
            cwd=files, env=environment, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            text=True, bufsize=1,
        )

    def send(self, record: dict) -> None:
        assert self.process.stdin
        self.process.stdin.write(json.dumps(record) + "\n")
        self.process.stdin.flush()

    def converse(self, message: str, answer: str, timeout: float = 90) -> dict:
        """Sends `message`, answers every question with `answer`, and gathers what happened until the agent settles."""
        seen: dict = {"questions": [], "tools": [], "results": [], "text": "", "errors": []}
        self.send({"id": "1", "type": "prompt", "message": message})
        deadline = time.monotonic() + timeout
        assert self.process.stdout
        while time.monotonic() < deadline:
            line = self.process.stdout.readline()
            if not line:
                seen["errors"].append("pi exited")
                break
            self.log.write(line)
            event = json.loads(line) if line.startswith("{") else {}
            kind = event.get("type")
            if kind == "extension_ui_request" and event.get("method") == "select":
                seen["questions"].append(event.get("title", ""))
                self.send({"type": "extension_ui_response", "id": event["id"], "value": answer})
            elif kind == "tool_execution_start":
                seen["tools"].append(event.get("toolName", ""))
            elif kind == "tool_execution_end":
                content = (event.get("result") or {}).get("content") or []
                text = " ".join(part.get("text", "") for part in content if isinstance(part, dict))
                seen["results"].append(("error " if event.get("isError") else "") + text)
            elif kind == "message_end" and (event.get("message") or {}).get("role") == "assistant":
                content = event["message"].get("content") or []
                seen["text"] += "".join(part.get("text", "") for part in content if part.get("type") == "text")
            elif kind == "agent_settled":
                return seen
        seen["errors"].append(f"no answer in {timeout:.0f} s")
        return seen

    def stop(self) -> None:
        if self.process.stdin:
            self.process.stdin.close()
        try:
            self.process.wait(timeout=10)
        except subprocess.TimeoutExpired:
            self.process.kill()
        self.log.close()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("--pi", type=Path, help="the pi executable; the pinned release the app installed by default")
    parser.add_argument("--no-computer", action="store_true", help="leave Cua Driver out")
    parser.add_argument("--computer", type=Path, help="the Cua Driver executable; where its installer puts it by default")
    parser.add_argument("--keep", action="store_true", help="keep the run's folder with each conversation's events")
    args = parser.parse_args()

    pi = args.pi or installed_pi(pinned_version())
    if not pi.is_file():
        raise SystemExit(f"error: no pi at {pi}; install it from the chat, or pass --pi")
    version = subprocess.run([str(pi), "--version"], capture_output=True, text=True, timeout=60).stdout.strip()
    computer = None if args.no_computer else args.computer or cua_driver()
    folder = Path(tempfile.mkdtemp(prefix="openarc-chat-check-")).resolve()
    port = free_port()
    for name in ("Agent", "Conversations", "Files"):
        (folder / name).mkdir()
    literal = "@meeting\u3000notes.txt"
    (folder / "Files" / literal).write_text("literal file")
    (folder / "Files" / "@meeting notes.txt").write_text("plain space")
    (folder / "Files" / "meeting notes.txt").write_text("plain name")
    (folder / "Agent/models.json").write_text(json.dumps({"providers": {"stub": {
        "baseUrl": f"http://127.0.0.1:{port}/v1", "api": "openai-completions", "apiKey": "stub",
        "models": [{"id": "stub-model", "name": "Stub Model"}],
    }}}))
    (folder / "Agent/settings.json").write_text(json.dumps(
        {"defaultProvider": "stub", "defaultModel": "stub-model", "defaultThinkingLevel": "off"}))
    stub = subprocess.Popen([sys.executable, "-I", str(STUB), str(port)], stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL)
    print(f"pi {version} at {pi}")
    print(f"Cua Driver: {computer or 'not used'}")

    def scenario(name: str, message: str, answer: str, check) -> bool:
        agent = Agent(pi, folder, name, computer)
        try:
            seen = agent.converse(message, answer)
        finally:
            agent.stop()
        problems = seen["errors"] + check(seen)
        print(f"{'PASS' if not problems else 'FAIL'}  {name}" + "".join(f"\n      {p}" for p in problems))
        if problems:
            print(f"      events: {folder / (name + '.jsonl')}")
        return not problems

    results: list[bool] = []
    try:
        time.sleep(0.5)
        results += [
            scenario("answer", "Hello there", "Allow", lambda seen: (
                [] if "You wrote" in seen["text"] else [f"answer {seen['text']!r}"])),
            scenario("page", "Please show the bars", "Allow", lambda seen: (
                [] if "show_html" in seen["tools"] and seen["results"] and "Shown" in seen["results"][-1]
                else [f"tools {seen['tools']}, results {seen['results']}"])),
            scenario("path", f"Please read {literal}", "Don't Allow", lambda seen: (
                [] if seen["tools"] == ["read"] and not seen["questions"] and seen["results"] == ["literal file"]
                else [f"tools {seen['tools']}, questions {seen['questions']}, results {seen['results']}"])),
            scenario("command", "Please run echo parity", "Allow", lambda seen: [
                *([] if any(q.startswith(f"Run a command on this {MACHINE}?") for q in seen["questions"])
                  else [f"no command question in {seen['questions']}"]),
                *([] if "parity" in seen["text"] else [f"answer {seen['text']!r}"]),
            ]),
        ]
        if computer:
            results.append(scenario("apps", "Which apps are open?", "Allow in This Chat", lambda seen: [
                *([] if seen["tools"][:2] == ["tool_search", "mcp__computer__list_windows"]
                  else [f"tools {seen['tools']}"]),
                *([] if any(q.startswith(f"See and control apps on this {MACHINE}?") for q in seen["questions"])
                  else [f"no apps question in {seen['questions']}"]),
                *([] if re.search(r"Found [1-9]\d* window", seen["text"]) else [f"answer {seen['text']!r}"]),
            ]))
    finally:
        stub.terminate()
        if not args.keep and results and all(results):
            shutil.rmtree(folder, ignore_errors=True)
    return 0 if results and all(results) else 1


if __name__ == "__main__":
    sys.exit(main())
