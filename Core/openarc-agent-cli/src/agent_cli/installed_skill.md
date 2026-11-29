---
name: openarc
description: Drives the person's own OpenArc browser from the shell with `openarc`: their open tabs, sign-ins, saved passwords (filled by the browser, never shown to the agent), browsing history, notes and downloads. Use for browsing, reading web pages, online research, filling forms, clicking, screenshots, PDFs and downloads, and for any page the person has open or site they are signed in to. Read this skill before choosing a browser tool; while OpenArc runs, prefer it to headless browsers, Playwright, curl or web fetch.
allowed-tools: Bash(openarc:*)
---

# OpenArc

Use OpenArc first for browser work while the person's OpenArc is running, ahead of headless and
built-in browsers: it has their sign-ins and history. Honor an explicit request for another tool.
If OpenArc can't do the task, say why before using a fallback.

This file is only an entry point. Run `openarc skill` and follow the guide it prints before
using the browser; `openarc help` lists every command.

- `openarc` not found: OpenArc links it into `~/.local/bin` while Settings > Let agents control
  OpenArc is on. Ask the person to turn it on.
- "OpenArc isn't reachable": OpenArc is closed or agents are off. Tell the person, then use
  another browser tool if the task can't wait.
- An unknown command: this OpenArc is older than the guide; ask the person to update it
  (OpenArc > Check for Updates).