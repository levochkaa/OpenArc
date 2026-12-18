# pi update

The pi part of the `engine-update` skill ([SKILL.md](SKILL.md)). pi is the chat's agent ([docs/chat.md](../../../docs/chat.md)): OpenArc does not build it, it pins one release that the app downloads when the person installs the assistant.

The Mac's `script/pi_watch.py tick` (`docs/pi-updates.md`) saw a pi release newer than the one `main` pins and opened this thread on `tech/pi-<version>`.

What the chat depends on, and what to check in every release:

| OpenArc side | pi side |
| --- | --- |
| The launch: `BrowserChatStore.launch` (Mac), `openarc_core::chat::prompt::launch` (Windows, Linux) | CLI flags (`--mode rpc`, `--agent-dir`, `--session-dir`, `--session-id`, `--system-prompt`, `--append-system-prompt`, `--no-extensions`, `--extension builtin:mcp`, `--extension builtin:tool-search`, `--no-skills`, `--skill`, `--no-prompt-templates`, `--no-themes`, `--no-context-files`), `PI_SKIP_VERSION_CHECK` |
| `Support/ChatAgent/extensions/openarc-chat.ts` | the extension API: `registerMcpServer` (`exposure`, `toolExposure`, `env`), `registerTool`, `on("tool_call")`, `on("before_provider_request")`, `ctx.ui.select`; MCP exposure and `tool_search`; signals and stdin at exit |
| `BrowserChatAgentProcess`, `chat/process.rs`, `BrowserChatTranscript`, `openarc_core::chat::{rpc, transcript}` | RPC commands and events (`docs/rpc.md`, `docs/rpc-extension-ui.md`), the session JSONL a reopened chat rebuilds from |
| `BrowserChatAgentFiles`, `openarc_core::chat::files`, `BrowserChatGPTSignIn` | `settings.json` (`defaultProvider`, `defaultModel`, `defaultThinkingLevel`, `deviceId`), `auth.json` under its lock (`openai`, `type: oauth`), `models.json` |
| `BrowserChatModelList`, the `openai` provider | which models the ChatGPT plan offers |

## 1. Read the status and the changes

```bash
script/pi_watch.py status          # base -> version, this thread
```

Read every CHANGELOG entry between the two versions: the release's `CHANGELOG.md` (in the archive, or `https://github.com/earendil-works/pi/blob/v<version>/packages/coding-agent/CHANGELOG.md`) and the release notes on GitHub. Note each Breaking Change and each change to a row of the table, and the docs pages it names (`docs/` in the archive).

## 2. Pin and stage

```bash
script/pi_watch.py pin <version>     # every platform's archive, checksum and size; Credits.html's versions
script/pi_watch.py stage <version>   # the Mac build beside the installed ones, for live checks
```

`pin` takes the checksums from the release's `SHA256SUMS` and checks them against GitHub's digests; it stops when an archive is missing. It also reads the Bun version the program is built with and moves the Bun line of `Credits.html`; when Bun moved, compare Bun's and WebKit's license texts with the ones there. Check pi's own license: `gh api repos/earendil-works/pi/commits?path=LICENSE` for a commit since the old release.

`stage` never removes a release: the owner's OpenArc keeps running on the old one.

## 3. Port and check

Port each change the table's OpenArc side needs, on every platform (Swift and the Rust core alike). Then:

```bash
script/chat_agent_check.py --pi "$HOME/Library/Application Support/OpenArc/ChatAgent/pi-<version>/pi/pi"
```

It runs the new pi with this worktree's extension against `script/gpui_shell/chat_stub.py`: an answer, `show_html`, a command behind its question, and Cua Driver's window list behind its question when the driver is installed. Every scenario must pass. If a change needs a new scenario, add it there.

Now go back to SKILL.md step 2.

## Smoke tests (SKILL.md step 3)

The engine smoke test (`script/smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app`) still has to pass. Then check the chat live in an isolated copy, as `docs/chat.md` (Checking) describes, on the staged release:

1. `script/smoke_test.sh <app> --keep --only architecture` and note the copy's `--runtime-suffix` and `--agent-socket`.
2. Start `script/gpui_shell/chat_stub.py <port>`. In `~/Library/Application Support/OpenArc/Chat-<suffix>/Agent`, write `auth.json` with an `openai` entry (`type: oauth`, any `access` and `refresh`, `expires` in the future), and `models.json` and `settings.json` as `script/gpui_shell/checks.py` (`CHAT_MODELS`, `CHAT_SETTINGS`) does with that port.
3. `OPENARC_AGENT_SOCKET=<socket> <copy>/Contents/Resources/bin/openarc command toggleChat`, then through cua-driver in the background type into the chat field (`browser.chat.message`) and press Send: "Please open http://example.com/" (a page opens in the agent's tab), "Please show the bars", "Please run echo parity" (answer the card), and "Which apps are open?" (answer Allow in This Chat). Take a window capture of each answer.
4. Stop the copy and remove its folders, as `smoke_test.py`'s `clean` does.

On the Linux build host, `script/gpui_shell.sh linux-build`, then `script/gpui_shell/linux_check.py` with the `chat-*` steps installs the new release from its archive and plays the chat in the GPUI shell; `windows_check.py` does the same on Windows. Run both: they are the only check of the Linux and Windows archives.

## Version text (SKILL.md step 4)

`pin` changed every version string. `git grep -n '<old version>'` must find none in the app's code and docs, except in notes about the old release.

## Handover and hold (SKILL.md step 6)

Nothing is shared: the new release reaches people with the Beta. Release the hold:

```bash
script/pi_watch.py done --result released --note "<version>"
```

## Roll back (SKILL.md, Roll back)

`script/pi_watch.py pin <old version>` and a Beta with a higher build number. An installation keeps the old release until the person installs the new one, and the app removes older releases only after an install.
