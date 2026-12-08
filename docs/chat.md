# Chat

Chat is OpenArc's assistant: a conversation in a tab that reads pages, works in the person's tabs with their sign-ins, and, when they allow it, runs commands and changes files on the Mac. It runs on the person's own ChatGPT plan: they sign in with ChatGPT, and every answer counts against that plan's limits. OpenArc holds no model key of its own and pays for nothing.

## Using it

New Chat (`⌃⇧A`, File menu, command bar, the sidebar's + menu) opens an empty chat in a new tab at the top of Today. A chat is a tab at `openarc://chat/<id>`, so the sidebar, folders, pinning and Split View treat it as any other tab; its title is its first message. Once the person is signed in, the command bar's Ask row reads "Ask in Chat" and starts a chat with the typed text (`BrowserChatURL.askURLString`), whether or not Settings › Max shows the Ask AI row.

Before sign-in the chat shows Sign in with ChatGPT; Settings › Advanced › Chat shows the account, Show Files and Sign Out. Return sends, Shift-Return or Option-Return starts a new line, and while the assistant works the send button stops it; a message sent meanwhile goes in after its current step. The picker under the field lists the models the plan offers.

Each step shows as a row ("Opened sbb.ch", "Looked at the page"), its result in the row's tooltip. Before a command, a file change, or a file read outside the chat's folders, the chat shows a card with Allow, Allow in This Chat and Don't Allow; the assistant waits for the answer.

## Sign in with ChatGPT

`BrowserChatGPTAuthorization` and `BrowserChatGPTCallbackServer` (`Chat/BrowserChatGPTSignIn.swift`) implement OpenAI's sign-in for agents, the flow pi's `openai` provider uses:

1. The browser opens `https://auth.openai.com/api/accounts/authorize` in a tab of the front window with `client_id=dynamic_agent_client`, `agent_name_hint=OpenArc`, `ext_agent_host_id=urn:uuid:<device>`, the `chatgpt.tokens.use.direct` scope, PKCE (S256), a state and a nonce. The device ID is pi's own `deviceId` setting, made by OpenArc when missing, so both name the installation alike.
2. OpenAI's page asks the person to connect "OpenArc" and to let it use their plan's limits, then sends the tab to `http://127.0.0.1:1455/auth/callback` with the code and the client it registered. OpenArc listens there only during a sign-in; another sign-in holding the port, such as the Codex app's, is reported.
3. The code, the verifier and the issued client ID go to `https://auth.openai.com/api/accounts/oauth/token`. The answer must grant `chatgpt.tokens.use.direct`. The tab closes and the chat shows again.

The tokens are written to the agent's `auth.json` under `openai`, as pi stores its own sign-in (`type: oauth`, `access`, `refresh`, `expires` three minutes early, `clientId`, `scopes`), under the lock directory pi uses (`auth.json.lock`). The agent renews the token itself. The account's email, read from the ID token's claims, goes to `account.json` for Settings. Sign Out removes only the `openai` entry.

## The agent

Each chat runs pi ([github.com/earendil-works/pi](https://github.com/earendil-works/pi)) in RPC mode as a child process (`BrowserChatAgentProcess`): one JSON command per line on its standard input, responses and session events on its standard output, split at LF only, since JSON strings may hold U+2028. `script/chat_agent.sh` fetches a pinned release (version and SHA-256 in the script) into `~/Library/Caches/OpenArcBuild/chat-agent`, and the build phase Stage Chat Agent copies it to `Contents/Resources/ChatAgent` with `Support/ChatAgent/extensions` and signs it with `Support/OpenArcChatAgent.entitlements`; pi is a Bun program, which compiles JavaScript at run time. `script/sign_release_app.sh` signs it again for a release. To move to a new pi, change the version and checksum in the script and the version in `Credits.html`.

`BrowserChatStore.launch` starts it with:

- `--agent-dir` and `--session-dir` in OpenArc's own folder, `~/Library/Application Support/OpenArc/Chat` (`Chat-<suffix>` for a copy started with `--runtime-suffix`): `Agent/` (settings, `auth.json`), `Conversations/` (one JSONL file per chat, named with its ID), `Files/` (the working folder), `chats.json` (titles for tabs), `account.json`. Nothing of a pi the person runs elsewhere is read.
- `--session-id <chat id>`, so a chat reopens with its conversation (`get_messages` rebuilds `BrowserChatTranscript`).
- `--system-prompt` (`BrowserChatPrompt.system`) and, appended, the browser tools' guide from `openarc skill`.
- `--no-extensions --extension builtin:mcp --extension extensions/openarc-chat.ts`, `--no-skills` with `--skill <config folder>/skills` when that folder exists, and no context files, prompt templates or themes.
- A clean environment: home, user, a fixed `PATH`, `PI_OFFLINE=1` (no update checks or catalog downloads), and the variables below. None of OpenArc's own environment reaches it.

`openarc-chat.ts` connects the browser and gates the Mac:

- It registers the `openarc` MCP server (`Contents/Resources/bin/openarc mcp`) with `direct` exposure, so the model sees the browser tools (`mcp__openarc__browser_*`) as its own. The server talks to the chat's own socket, `OPENARC_AGENT_SOCKET`, which `BrowserApplicationController.startChatAgentSocket` opens in the temporary folder on the first chat. It is served by the same `BrowserAgentService` as `openarc` in a shell ([agent-access.md](agent-access.md)), without the consent question, whether or not Let agents control OpenArc is on; its pill names "Chat in OpenArc". `OPENARC_SESSION=chat-<id>` keeps each chat's tabs apart: pages it opens go to its own muted background tabs.
- On `tool_call` it asks the person (`ctx.ui.select`, an `extension_ui_request` the chat shows as a card) before `bash`, `write` and `edit`, and before `read` outside `OPENARC_CHAT_READ_ROOTS` (the chat's `Files` folder and the skills folder). Allow in This Chat stops asking about that kind of call for the rest of the process. A refusal blocks the call with a reason the model reads.

## Code

| Piece | Where |
| --- | --- |
| Sign in with ChatGPT | `Chat/BrowserChatGPTSignIn.swift` |
| Folders, `auth.json`, device ID | `Chat/BrowserChatAgentFiles.swift` |
| pi's RPC | `Chat/BrowserChatAgentProcess.swift` |
| Events into messages, steps and questions | `Chat/BrowserChatTranscript.swift` |
| One chat | `Chat/BrowserChatSession.swift` |
| Chats, sign-in, launch, prompt | `Chat/BrowserChatStore.swift` |
| Tabs and commands | `Chat/BrowserChromeModel+Chat.swift` |
| The view | `NativeUI/BrowserChatView.swift`, hosted by `BrowserContentNSView.refreshChatPages` |
| The agent's extension | `Support/ChatAgent/extensions/openarc-chat.ts` |
| Addresses | `Core/openarc-core/src/chat.rs`, `CHAT_HOST` in `web/internal_urls.rs` |

## Checking

Unit tests: `Tests/OpenArcTests/BrowserChatTests.swift`, including a session against a stand-in agent that speaks the protocol. Live checks use an isolated copy (`script/cef_smoke_test.sh --keep`): open a chat with `openarc command newChat`, then sign in. The copy has no ChatGPT session, so open the authorize address from its history in a browser that has one; the callback reaches the copy's listener on the same Mac.
