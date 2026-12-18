# Chat

Chat is OpenArc's assistant: a conversation beside the page that reads pages, works in the person's tabs with their sign-ins, and, when they allow it, runs commands and changes files on the Mac. It runs on the person's own ChatGPT plan: they sign in with ChatGPT, and every answer counts against that plan's limits. OpenArc holds no model key of its own and pays for nothing.

## Using it

Chat is a panel on the window edge across from the sidebar (`BrowserWindowChromeLayout.chatFrame`): on the right with the sidebar on the left, on the left with it on the right. It spans the window's height, the page and its bars narrow beside it, and it stays whichever tab is shown, so the assistant works in the pages while the person watches. A line appears after half a second over the inner edge or as soon as a drag starts. Drag to resize the panel from 320 to 720 pt. It snaps to its default width of 400 pt within 14 pt on either side. Double-click the edge to reset it. Show Chat (`⌘B`, View menu, command bar) shows and hides it, and so does the Chat button after the site controls, in the toolbar or the sidebar's address row, once Settings › Chat › Show Chat Button is on (off by default, `chatButtonShown`); New Chat (`⌘⇧O`, File menu, the sidebar's + menu, the panel's pencil button) starts another conversation, unless the panel's chat has no message yet. The header lines up with the page toolbar and uses the same 28 pt buttons. With Show Chat Button on, resting the pointer at the opposite edge previews chat over the page. The button stays in the toolbar or address row during preview and moves to the panel header when pinned. Only the preview has a border. Moving away dismisses the preview. Pressing ⌘B or clicking inside the preview, including its Show Chat button, pins the conversation and slides the page and toolbar aside together. Press ⌘B again or click Hide Chat to close the pinned panel. The panel's clock button lists the earlier chats, newest first, with Delete Chat. Once the person is signed in, the command bar's Ask row reads "Ask in Chat" and starts a chat with the typed text in the panel (`BrowserChatURL.askURLString`), whether or not Settings › Max shows the Ask AI row.

Before the first chat the panel asks the person to install the assistant (below), then to sign in with ChatGPT; Settings › Chat has both, with Remove, Show Files and Sign Out. Return sends, Shift-Return or Option-Return starts a new line, and while the assistant works the send button stops it; a message sent meanwhile goes in after its current step. Under the field, the model button lists a few of the models the plan offers, and the reasoning button the levels the model takes (No Reasoning to Max; hidden for a model without reasoning); the last ones picked are the next chats' too: pi in RPC mode keeps a choice only for its own chat, so `BrowserChatSession.onChooseDefaults` has `BrowserChatAgentFiles.saveDefaults` write them to the agent's `settings.json`. A new installation starts on GPT-6.2 Sol at Medium with Fast off: before each launch, `BrowserChatAgentFiles.writeDefaultModel` writes `defaultProvider`, `defaultModel` and `defaultThinkingLevel` into the agent's `settings.json` unless it already holds a model. The menu lists Chat Latest, GPT-6.3 Astra, GPT-6.2 Sol and GPT-6.1 Terra (`BrowserChatModelList.defaultShown`), plus the model in use, newest first (`BrowserChatModelList.sorted`: by the version in the ID, the o-series between GPT-4.1 and GPT-5, IDs without a version last); the panel's Models button (sliders) shows every model the plan offers with a checkbox each, and Reset goes back to those four. The choice is one list for every chat, kept in `models.json` as `provider/id` keys. A plan that offers none of the listed models shows all of its own. Fast asks OpenAI for its priority tier, which answers sooner and draws more of the plan's limits: one switch for every chat, kept as the file `Agent/openarc-fast`, which the extension reads before each request and turns into `service_tier: "priority"` on Responses requests. The API reports `default` in its answer either way; the tier shows in the speed (a 600-delta answer took 5.4–6.4 s against 7.3–7.6 s).

Each step shows as a row ("Opened sbb.ch", "Looked at your tab"), its result in the row's tooltip. Before a command, a file change, or a file read outside the chat's folders, the chat shows a card with Allow, Allow in This Chat and Don't Allow; the assistant waits for the answer.

## Pages in the chat

`show_html`, a tool `openarc-chat.ts` registers, shows a chart, a table, a diagram or a small interactive page in the conversation itself: the model passes one HTML document (and a title), and the call's row becomes a card (`BrowserChatHTMLView`) with the page as tall as its content (up to 1600 pt; a script reports the height) and Open in Tab and Save over it. The system prompt and the tool's guidelines tell the model when to use it and what the page may do. The card renders the call's arguments, live (`tool_execution_start`) and in a stored chat, so a reopened chat shows its pages again.

The page runs in its own `WKWebView` with a non-persistent data store: no cookies, storage or tabs of the browser's. `BrowserChatHTMLDocument.prepared` puts a content security policy first in its head: no network (`connect-src 'none'`), scripts, styles and fonts only from cdn.jsdelivr.net, unpkg.com, cdnjs.cloudflare.com and Google Fonts, images over https and inline. Links it follows and windows it opens go to a browser tab. Its scroll wheel scrolls the conversation. Open in Tab writes the page to the chat's `Files` folder and opens it there, with the whole browser.

## Dictation

The microphone button under the message field, or `⌘⇧D` while the field has the keyboard, starts dictation (`BrowserChatTextView.handleDictationShortcut`: the app's key monitor asks it first, so `⌘⇧D` shows the toolbar everywhere else, on any keyboard layout). The field gives way to a bar: Cancel (or Escape), a red dot, the time, the voice's levels and Done (or `⌘⇧D` again), which puts the text in the field at the cursor; Send (or Return) puts it in and sends it at once. Errors stay in the bar until Cancel.

`BrowserDictationRecorder` records the microphone with `AVAudioEngine` into an AAC file in the temporary folder, asking for the microphone the first time; the file is deleted once transcribed or cancelled. Settings › Chat picks what transcribes it (`BrowserDictationConfiguration`):

- macOS (the default): `DictationTranscriber` with the `longDictation` preset in a `SpeechAnalyzer`, on the Mac. The first dictation in a language downloads its model (`AssetInventory`).
- OpenAI Whisper: the file goes to `/v1/audio/transcriptions` with `whisper-1` and the person's API key, which Settings keeps in the login keychain (service `OpenArc Dictation`, account `openai`).

Dictation Language is Automatic (the system's language for macOS; Whisper recognizes it itself) or one of the person's preferred languages.

## Sign in with ChatGPT

`BrowserChatGPTAuthorization` and `BrowserChatGPTCallbackServer` (`Chat/BrowserChatGPTSignIn.swift`) implement OpenAI's sign-in for agents, the flow pi's `openai` provider uses:

1. The browser opens `https://auth.openai.com/api/accounts/authorize` in a tab of the front window with `client_id=dynamic_agent_client`, `agent_name_hint=OpenArc`, `ext_agent_host_id=urn:uuid:<device>`, the `chatgpt.tokens.use.direct` scope, PKCE (S256), a state and a nonce. The device ID is pi's own `deviceId` setting, made by OpenArc when missing, so both name the installation alike.
2. OpenAI's page asks the person to connect "OpenArc" and to let it use their plan's limits, then sends the tab to `http://127.0.0.1:1455/auth/callback` with the code and the client it registered. OpenArc listens there only during a sign-in; another sign-in holding the port, such as the Codex app's, is reported.
3. The code, the verifier and the issued client ID go to `https://auth.openai.com/api/accounts/oauth/token`. The answer must grant `chatgpt.tokens.use.direct`. The sign-in tab closes and the tab shown before it shows again.

Max's tasks on Windows and Linux (and on the Mac when Settings › Max picks ChatGPT) use the same sign-in: the GPUI shell reads the access token from `auth.json` and renews it there with the refresh token when it expired ([max.md](max.md)).

The tokens are written to the agent's `auth.json` under `openai`, as pi stores its own sign-in (`type: oauth`, `access`, `refresh`, `expires` three minutes early, `clientId`, `scopes`), under the lock directory pi uses (`auth.json.lock`). The agent renews the token itself. The account's email, read from the ID token's claims, goes to `account.json` for Settings. Sign Out removes only the `openai` entry.

## The agent

Each chat runs pi ([github.com/earendil-works/pi](https://github.com/earendil-works/pi)) in RPC mode as a child process (`BrowserChatAgentProcess`): one JSON command per line on its standard input, responses and session events on its standard output, split at LF only, since JSON strings may hold U+2028.

The app does not carry pi, a 99 MB Bun program. `BrowserChatAgentInstaller` downloads the release `BrowserChatAgentRelease.current` names for the slice that runs, arm64 or x64 (version, address, SHA-256, size), when the person asks, from the chat panel or Settings: the archive must match the checksum, is unpacked with `/usr/bin/tar` next to the final folder and moved in place, and older releases go. It lives in `~/Library/Application Support/OpenArc/ChatAgent/pi-<version>`, shared by every copy of the app; Remove deletes it. To move to a new pi, change `BrowserChatAgentRelease.current`, `openarc_core::chat::release` (every platform's archive) and the version in `Credits.html`, then check the chat's extension and Cua Driver's tools on the new release. The app carries only its extension, `openarc-chat.ts` in its resources.

`BrowserChatStore.launch` starts it with:

- `--agent-dir` and `--session-dir` in OpenArc's own folder, `~/Library/Application Support/OpenArc/Chat` (`Chat-<suffix>` for a copy started with `--runtime-suffix`): `Agent/` (settings, `auth.json`), `Conversations/` (one JSONL file per chat, named with its ID), `Files/` (the working folder), `chats.json` (titles), `account.json`. Nothing of a pi the person runs elsewhere is read.
- `--session-id <chat id>`, so a chat reopens with its conversation (`get_messages` rebuilds `BrowserChatTranscript`).
- `--system-prompt` (`BrowserChatPrompt.system`) and, appended, the browser tools' guide from `openarc skill`.
- `--no-extensions --extension builtin:mcp --extension builtin:tool-search --extension <app resources>/openarc-chat.ts`, `--no-skills` with `--skill <config folder>/skills` when that folder exists, and no context files, prompt templates or themes.
- A clean environment: home, user, a fixed `PATH`, `PI_SKIP_VERSION_CHECK=1` (pi can refresh its model catalog without checking for a new executable), and the variables below. None of OpenArc's own environment reaches it.

`openarc-chat.ts` connects the browser and gates the Mac:

- It registers the `openarc` MCP server (`Contents/Resources/bin/openarc mcp`) with `direct` exposure, so the model sees the browser tools (`mcp__openarc__browser_*`) as its own. The server talks to the chat's own socket, `OPENARC_AGENT_SOCKET`, which `BrowserApplicationController.startChatAgentSocket` opens in the temporary folder on the first chat. It is served by the same `BrowserAgentService` as `openarc` in a shell ([agent-access.md](agent-access.md)), without the consent question, whether or not Let agents control OpenArc is on; its pill names "Chat in OpenArc". `OPENARC_SESSION=chat-<id>` keeps each chat's tabs apart: pages it opens go to its own muted background tabs.
- On `before_provider_request` it adds `service_tier: "priority"` to a Responses request while `OPENARC_CHAT_FAST_FILE` exists (Fast, above).
- With `OPENARC_CHAT_COMPUTER` set, it registers Cua Driver as the `computer` MCP server (Other apps, below).
- On `tool_call` it asks the person (`ctx.ui.select`, an `extension_ui_request` the chat shows as a card) before `bash`, `write` and `edit`, before `read` outside `OPENARC_CHAT_READ_ROOTS` (the chat's `Files` folder and the skills folder), and before Cua Driver's calls. Allow in This Chat stops asking about that kind of call for the rest of the process. A refusal blocks the call with a reason the model reads.

## Other apps

With [Cua Driver](https://github.com/trycua/cua/tree/main/libs/cua-driver) installed, the chat also sees and controls the computer's other apps: it reads a window, clicks, types and chooses menu items. OpenArc does not carry the driver and asks for no permissions for it: the driver acts with its own Accessibility and Screen Recording permissions (`cua-driver permissions grant`). The launch looks for it where its installer puts it (`BrowserChatPrompt.computerDriver`, `openarc_agent_cli::cua_driver::find`): `CuaDriver.app` in `/Applications` or `~/Applications` on the Mac, `~/.local/bin/cua-driver` or the `PATH` on Linux, `%LOCALAPPDATA%\Programs\trycua\cua-driver-rs\bin\cua-driver.exe` or the `PATH` on Windows. It passes the executable as `OPENARC_CHAT_COMPUTER`, and the system prompt gets a paragraph on the driver's tools. Without the driver the chat has no tools for other apps, and the prompt tells the model to offer the person the driver instead: they install it from cua.ai, then start a new chat.

`openarc-chat.ts` runs `cua-driver mcp` as the MCP server `computer` with `deferred` exposure: the model sees the server in the prompt and loads its tools with `tool_search` when a task needs an app, so a chat that never does pays nothing for their schemas (216 KB for the 62 tools of Cua Driver 0.41.3). Only the window, input, menu and check tools in `COMPUTER_TOOLS` can load. The driver's own browser tools, updates, installs, recordings, cursor styles, sessions, the clipboard, `bring_to_front` and `kill_app` stay hidden. `run_steps` and `run_script` can still run any driver action, so the question is the boundary: before every driver call but `get_guide`, the chat asks "See and control apps on this Mac?" and shows the tool with its arguments. The steps read "Looked at your apps", "Opened Notes", "Clicked", "Typed", "Pressed" or "Used an app"; loading the tools reads "Got ready to use apps".

In a shell, `openarc computer` runs the same driver, or prints how to install it ([agent-access.md](agent-access.md)).

## Windows and Linux

The GPUI shell (docs/gpui-shell.md) runs the chat on Windows and Linux itself; on the Mac it shows the AppKit interface's chats (`OPENARC_GPUI_CHAT=1` picks the shell's own there too, for checking them). The logic every platform shares is the Rust core's, `openarc_core::chat`, written to read and write the same files as the Swift above:

- `files`: the chat's folder and its files (`auth.json` under the agent's lock, `account.json`, the agent's `settings.json` defaults and `deviceId`, `openarc-fast`, `models.json`, `chats.json` with Foundation's dates). The folder is `%APPDATA%\OpenArc\Chat` on Windows and `$XDG_DATA_HOME/openarc/Chat` (`~/.local/share/openarc/Chat`) on Linux, `Chat-<suffix>` beside a runtime suffix; the assistant goes to `%LOCALAPPDATA%\OpenArc\ChatAgent` and `$XDG_DATA_HOME/openarc/ChatAgent`. `OPENARC_CHAT_ROOT` puts both in one folder of a check's own.
- `sign_in`: the authorize address with PKCE, the callback's code and client, the token form and answer, the email from the ID token, and the loopback's page.
- `release`: pi's release for each platform (`pi-linux-x64.tar.gz`, `pi-windows-x64.zip`, the Mac's two), checked by SHA-256 and unpacked in Rust (tar and zip) beside the final folder, as on the Mac.
- `prompt`: the system prompt, which names the machine ("Mac" or "computer"), and the agent's arguments and clean environment. Windows keeps its system variables and the person's `PATH`; `OPENARC_CHAT_READ_ROOTS` is separated by `;` there, which the extension reads with `path.delimiter`, and `OPENARC_CHAT_MACHINE` words its questions.
- `rpc` and `transcript`: the agent's records and the rows its events build.

The shell (`Desktop/openarc-shell/src/chat`) runs them: the agent's process with threads on its pipes, the loopback listener on 127.0.0.1:1455 and the token request (`openarc_native::request`), the download (`openarc_native::download`: WinHTTP, libcurl), and the extension, which it carries and writes beside the agent's settings. The browser tools reach the chat's own socket (a Unix socket on Linux, AF_UNIX on Windows) through the shell's agent service, as on the Mac, and the agent's MCP server is the shell's own executable: `openarc mcp`, as well as the rest of the `openarc` command line, runs from `openarc` / `openarc.exe` (`agent/client.rs`). GPUI draws the panel (`ui/window/chat_view.rs`): the header with Chats, Models (a list of checkboxes) and New Chat, the steps to install and sign in, the conversation with Markdown answers, step rows with their results as tooltips and question cards, and the message field with the model, reasoning and Fast. A page `show_html` showed shows in the conversation, as on the Mac: `openarc_core::chat::html` gives it the Mac's content security policy and color scheme, the panel writes it to the chat's `Pages` folder and the engine shows it in a page of its own (private where the engine has them), 360 pt high under its title and Open in Tab. Answers and the person's messages select with the pointer and copy with Ctrl+C. Dictation: the microphone button, or Ctrl+Shift+D in the field, records the default microphone (`openarc_native::microphone`: waveIn on Windows, PulseAudio's simple API on Linux) at 16 kHz and sends it to OpenAI's Whisper (`whisper-1`) in the language Settings ▸ Chat names, with the key set there, which the system's credential store keeps (`chat/dictation.rs`); Whisper being the only engine there, nothing records without a key. `OPENARC_CHAT_WHISPER_URL` sends it to a stand-in. On Windows a page the agent opens in a background tab does not take the keyboard from the field: the Chrome engine's hidden window that takes the activation hands it back to the browser window (`platform::reclaim_activation`). `OPENARC_CHAT_TOKEN_URL` sends the token request to a stand-in for checks.

`script/gpui_shell/linux_check.py` and `windows_check.py` run the chat's steps (`checks.py`, `chat_*`): the panel, the assistant installed from its release, Sign in with ChatGPT up to OpenAI's page and back through a callback sent to the listener, answered by `chat_stub.py`, and a message its Chat Completions stand-in (a `stub` provider in the agent's `models.json`) answers by opening a page through `browser_open`, then in words, a page `show_html` shows in the conversation (`chat-html`, `chat_pages` in the control file's state), and a command whose question card shows its three answers. For a message with "apps", the stand-in loads Cua Driver's window list with `tool_search` and calls it, where the driver is installed.

## Code

| Piece | Where |
| --- | --- |
| Installing the agent | `Chat/BrowserChatAgentInstaller.swift` |
| Sign in with ChatGPT | `Chat/BrowserChatGPTSignIn.swift` |
| Folders, `auth.json`, device ID | `Chat/BrowserChatAgentFiles.swift` |
| pi's RPC | `Chat/BrowserChatAgentProcess.swift` |
| Events into messages, steps and questions | `Chat/BrowserChatTranscript.swift` |
| One chat | `Chat/BrowserChatSession.swift` |
| Chats, sign-in, launch, prompt | `Chat/BrowserChatStore.swift` |
| The window's panel: shown, its chat, its width | `Chat/BrowserChromeModel+Chat.swift` |
| The panel and the conversation | `NativeUI/BrowserChatView.swift` (`BrowserChatPanelView`, `BrowserChatView`), placed by `BrowserRootView.refreshChatPanel` |
| The panel's place | `BrowserWindowChromeLayout.chatFrame`, `chatResizeFrame` |
| The agent's extension | `Support/ChatAgent/extensions/openarc-chat.ts` |

## Checking

Unit tests: `Tests/OpenArcTests/BrowserChatTests.swift`, including a session against a stand-in agent that speaks the protocol. Live checks use an isolated copy (`script/smoke_test.sh --keep`): show the panel with `openarc command toggleChat`, install, then sign in. The copy has no ChatGPT session, so open the authorize address from its history in a browser that has one; the callback reaches the copy's listener on the same Mac.
