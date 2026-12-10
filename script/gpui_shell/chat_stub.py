#!/usr/bin/env python3
"""A stand-in for OpenAI in the chat's checks (docs/chat.md): the sign-in's token endpoint, which answers any code
with tokens and an ID token for parity@example.com, and a Chat Completions endpoint the agent's `stub` provider
streams from. The first answer to a conversation calls the browser's `browser_open` tool with the address after
"open " in the person's message, `show_html` with a small chart for "show ", or `bash` with the command after "run " (`write` where the agent has no shell, as
on Windows without one); once the tool's result is in, it answers
in words, quoting the result's first line. Nothing here reaches the network.

  chat_stub.py PORT
"""

from __future__ import annotations

import base64
import json
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer


def id_token() -> str:
    def part(value: dict) -> str:
        return base64.urlsafe_b64encode(json.dumps(value).encode()).decode().rstrip("=")
    return f"{part({'alg': 'none'})}.{part({'email': 'parity@example.com'})}.signature"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *_) -> None:
        pass

    def body(self) -> bytes:
        return self.rfile.read(int(self.headers.get("Content-Length") or 0))

    def answer(self, status: int, value: dict) -> None:
        data = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self) -> None:
        if self.path.endswith("/models"):
            self.answer(200, {"object": "list", "data": [{"id": "stub-model", "object": "model"}]})
        else:
            self.answer(404, {"error": "not found"})

    def do_POST(self) -> None:
        body = self.body()
        if self.path.endswith("/oauth/token"):
            form = dict(pair.split("=", 1) for pair in body.decode().split("&") if "=" in pair)
            if form.get("grant_type") != "authorization_code" or not form.get("code_verifier"):
                self.answer(400, {"error": "invalid_request"})
                return
            self.answer(200, {
                "access_token": "stub-access",
                "refresh_token": "stub-refresh",
                "id_token": id_token(),
                "expires_in": 3600,
                "scope": "openid profile email offline_access resource.invoke chatgpt.tokens.use.direct",
            })
            return
        if self.path.endswith("/chat/completions"):
            self.complete(json.loads(body or b"{}"))
            return
        self.answer(404, {"error": "not found"})

    def complete(self, request: dict) -> None:
        messages = request.get("messages") or []
        # This turn's: the messages after the person's last one.
        last_user = max((index for index, message in enumerate(messages) if message.get("role") == "user"), default=-1)
        tool_results = [message for message in messages[last_user + 1:] if message.get("role") == "tool"]
        user = messages[last_user] if last_user >= 0 else {}
        content = user.get("content")
        if isinstance(content, list):
            content = " ".join(part.get("text", "") for part in content if isinstance(part, dict))
        content = content or ""
        tools = {tool.get("function", {}).get("name", "") for tool in request.get("tools") or []}
        opener = next((name for name in tools if name.endswith("browser_open")), None)
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def chunk(delta: dict, finish: str | None = None) -> None:
            event = {
                "id": "stub",
                "object": "chat.completion.chunk",
                "model": "stub-model",
                "choices": [{"index": 0, "delta": delta, "finish_reason": finish}],
            }
            self.wfile.write(f"data: {json.dumps(event)}\n\n".encode())
            self.wfile.flush()

        if "show " in content and "show_html" in tools and not tool_results:
            page = ("<!doctype html><html><head><title>Bars</title></head><body><h3>Parity bars</h3>"
                    "<div style='display:flex;gap:8px;align-items:flex-end;height:140px'>"
                    + "".join(f"<div style='width:40px;height:{h}px;background:#3b82f6'></div>" for h in (40, 90, 60, 130))
                    + "</div></body></html>")
            chunk({"role": "assistant", "content": None, "tool_calls": [{
                "index": 0, "id": "call_stub_show", "type": "function",
                "function": {"name": "show_html", "arguments": json.dumps({"title": "Parity bars", "html": page})},
            }]})
            chunk({}, "tool_calls")
        elif "run " in content and ({"bash", "write"} & tools) and not tool_results:
            command = content.split("run ", 1)[1].strip()
            name, arguments = (("bash", {"command": command}) if "bash" in tools
                               else ("write", {"path": "parity.txt", "content": command}))
            chunk({"role": "assistant", "content": None, "tool_calls": [{
                "index": 0, "id": "call_stub_run", "type": "function",
                "function": {"name": name, "arguments": json.dumps(arguments)},
            }]})
            chunk({}, "tool_calls")
        elif "open " in content and opener and not tool_results:
            address = content.split("open ", 1)[1].split()[0]
            chunk({"role": "assistant", "content": None, "tool_calls": [{
                "index": 0, "id": "call_stub_open", "type": "function",
                "function": {"name": opener, "arguments": json.dumps({"url": address})},
            }]})
            chunk({}, "tool_calls")
        else:
            result = tool_results[-1].get("content") if tool_results else None
            if isinstance(result, list):
                result = " ".join(part.get("text", "") for part in result if isinstance(part, dict))
            first = (result or "").strip().splitlines()[0][:80] if result else ""
            words = f"Done. The browser said: {first}" if first else f"You wrote **{content[:40]}**."
            chunk({"role": "assistant", "content": ""})
            for word in words.split(" "):
                chunk({"content": word + " "})
            chunk({}, "stop")
        self.wfile.write(b"data: [DONE]\n\n")
        self.wfile.flush()


if __name__ == "__main__":
    port = int(sys.argv[1]) if len(sys.argv) > 1 else 47758
    ThreadingHTTPServer(("127.0.0.1", port), Handler).serve_forever()
