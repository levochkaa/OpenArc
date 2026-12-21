---
name: openarc
description: >-
  Control the person's OpenArc browser from the shell. Use for background web research,
  existing tabs, authenticated sites, forms, saved sign-ins, screenshots, PDFs, notes,
  history and downloads.
---

# OpenArc

Use OpenArc first for browser work while the person's OpenArc is running, ahead of headless and
built-in browsers: it has their sign-ins and history. Honor an explicit request for another tool.
If OpenArc can't do the task, say why before using a fallback.

Keep the person's tab and keyboard where they are. Use a stable OPENARC_SESSION for
the whole task if your agent has no built-in session ID. Start with `openarc open <url>`,
then `openarc snapshot -i`. Switch targets with `use <tab>`. Reserve `select` for requests
to show a page. Use `signin` for a saved login. Never ask for a password in chat, put
one in a command, read it back, or approve a prompt on the person's behalf.

On macOS, Windows and Linux, use `openarc repl` or MCP `browser_repl` to keep JavaScript variables and run
several page actions in your session's background tabs. Clear memory with `openarc repl --reset`.

This file is only an entry point. Run `openarc skill` and follow the guide it prints before
using the browser; `openarc help` lists every command.

- `openarc` not found: OpenArc links it into `~/.local/bin` while Settings > Let agents control
  OpenArc is on. Ask the person to turn it on.
- "OpenArc isn't reachable": OpenArc is closed or agents are off. Tell the person, then use
  another browser tool if the task can't wait.
- A Linux machine without a display (a server, WSL): OpenArc runs there headless, as a service
  a command starts when it is not running. The commands are the same and no window shows. If
  none is set up, `openarc serve --help` says how; setting it up is the person's decision.
- An unknown command: this OpenArc is older than the guide; ask the person to update it
  (OpenArc > Check for Updates).