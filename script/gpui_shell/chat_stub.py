#!/usr/bin/env python3
"""A stand-in for OpenAI in the chat's checks (docs/chat.md): the sign-in's token endpoint, which answers any code
with tokens and an ID token for parity@example.com, and a Chat Completions endpoint the agent's `stub` provider
streams from, and the Responses endpoint Max's tasks stream from (`OPENARC_MAX_OPENAI_URL`), which takes only the
lightest model of its list (`gpt-6-luna`) at low reasoning with the sign-in's token, as Max must send them: Tidy Tabs
sorts the tabs by what their titles end with, and other tasks answer in their shape (a summary after a lead-in Max
drops). The first answer to a conversation calls the browser's `browser_open` tool with the address after
"open " in the person's message, `show_html` with a small chart for "show ", the shell with the command after
"run ", `read` for "read ", or, for "apps", `tool_search` for Cua Driver's window list and then
`mcp__computer__list_windows` once loaded; once the tool's result is in, it answers
in words, quoting the result's first line. Nothing here reaches the network.

  chat_stub.py PORT
"""

from __future__ import annotations

import base64
import json
import re
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

# The plan's models as the API lists them: Max must take the lightest that writes text.
MODELS = ["stub-model", "gpt-6.2-sol", "gpt-6-luna-decisions", "gpt-6-luna", "gpt-6.1-terra", "gpt-5-mini"]
MAX_MODEL = "gpt-6-luna"
# Max's requests, for a look after a run (GET /max/requests).
MAX_REQUESTS: list[dict] = []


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
            self.answer(200, {"object": "list", "data": [{"id": model, "object": "model"} for model in MODELS]})
        elif self.path == "/max/requests":
            self.answer(200, {"requests": MAX_REQUESTS})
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
        if self.path.endswith("/responses"):
            self.respond(json.loads(body or b"{}"))
            return
        self.answer(404, {"error": "not found"})

    def respond(self, request: dict) -> None:
        """A Max task on the Responses API, streamed as its events."""
        effort = (request.get("reasoning") or {}).get("effort")
        instructions = request.get("instructions") or ""
        text = "".join(part.get("text", "") for item in request.get("input") or []
                       for part in item.get("content") or [] if isinstance(part, dict))
        schema = ((request.get("text") or {}).get("format") or {}).get("name")
        MAX_REQUESTS.append({"model": request.get("model"), "effort": effort, "schema": schema,
                             "instructions": instructions[:60], "temperature": request.get("temperature")})
        if self.headers.get("Authorization") != "Bearer stub-access":
            self.answer(401, {"error": {"message": "Sign in again", "code": "invalid_token"}})
            return
        if request.get("model") != MAX_MODEL:
            self.answer(404, {"error": {"message": f"The model {request.get('model')} does not exist",
                                        "code": "model_not_found", "param": "model"}})
            return
        if effort != "low" or "temperature" in request or request.get("store") is not False:
            self.answer(400, {"error": {"message": f"Max asked for {effort!r} reasoning", "param": "reasoning"}})
            return
        if schema == "tidy_tabs_plan":
            groups: dict[str, list[int]] = {}
            for line in text.splitlines():
                found = re.match(r"(\d+)\. (.*) — ", line)
                if found and "–" in found.group(2):
                    topic = found.group(2).rsplit("–", 1)[1].strip()
                    name = {"Kitchen Notes": "Cooking", "Travel Journal": "Travel"}.get(topic, topic)
                    groups.setdefault(name, []).append(int(found.group(1)))
            words = json.dumps({"groups": [{"name": name, "tabs": tabs} for name, tabs in groups.items()]})
        elif schema == "link_summary":
            words = json.dumps({"headline": "A stand-in summary", "points": ["One fact", "Another fact"]})
        elif schema == "instant_links_plan":
            query = text.split("Request: ", 1)[-1]
            words = json.dumps({"searches": [query], "resultsPerSearch": 1, "layout": "tabs", "folderName": ""})
        elif schema == "page_watch_verdict":
            words = json.dumps({"happened": True, "message": "It happened."})
        elif schema == "boost":
            words = json.dumps({"name": "Gray", "needsJavaScript": False, "css": "html { filter: grayscale(1); }",
                                "javaScript": ""})
        elif instructions.startswith("You summarize"):
            body = text.split("Text:\n", 1)[-1].split()
            words = "Here is a summary of the page:\n\nParity summary: " + " ".join(body[:6]) + "."
        else:
            words = "Stand-in"
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.end_headers()

        def event(value: dict) -> None:
            self.wfile.write(f"event: {value['type']}\ndata: {json.dumps(value)}\n\n".encode())
            self.wfile.flush()

        event({"type": "response.created", "response": {"id": "stub", "status": "in_progress"}})
        for piece in re.findall(r"\S+\s*", words):
            event({"type": "response.output_text.delta", "item_id": "stub", "delta": piece})
        event({"type": "response.output_text.done", "item_id": "stub", "text": words})
        event({"type": "response.completed", "response": {"id": "stub", "status": "completed"}})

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
        elif content.startswith("Please read ") and "read" in tools and not tool_results:
            path = content.removeprefix("Please read ")
            chunk({"role": "assistant", "content": None, "tool_calls": [{
                "index": 0, "id": "call_stub_read", "type": "function",
                "function": {"name": "read", "arguments": json.dumps({"path": path})},
            }]})
            chunk({}, "tool_calls")
        elif "run " in content and ({"bash", "powershell"} & tools) and not tool_results:
            arguments = {"command": content.split("run ", 1)[1].strip()}
            name = "powershell" if "powershell" in tools else "bash"
            chunk({"role": "assistant", "content": None, "tool_calls": [{
                "index": 0, "id": "call_stub_run", "type": "function",
                "function": {"name": name, "arguments": json.dumps(arguments)},
            }]})
            chunk({}, "tool_calls")
        elif "apps" in content and "tool_search" in tools and len(tool_results) < 2:
            # Cua Driver's tools load through tool_search; the next request declares the window list.
            loaded = "mcp__computer__list_windows" in tools
            name, arguments = (("mcp__computer__list_windows", {}) if loaded
                               else ("tool_search", {"query": "list windows"}))
            chunk({"role": "assistant", "content": None, "tool_calls": [{
                "index": 0, "id": f"call_stub_apps_{len(tool_results)}", "type": "function",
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
