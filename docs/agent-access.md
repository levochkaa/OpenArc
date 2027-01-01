# Agent access

`openarc` lets a shell or an AI agent drive a running OpenArc with the person's sign-ins. Settings > Chat & Agents > Let agents control OpenArc is on until the person turns it off on every desktop platform; a stored off stays off. While on, OpenArc opens a Unix socket that only this user can reach (`~/Library/Application Support/OpenArc/agent.sock`), and asks the person about each new agent as below. Nothing listens on the network. The default writes nothing outside OpenArc's own folders: the Mac app links the command into `~/.local/bin` only once the person has set the switch themselves (off and on again makes the link), and moves a link an earlier OpenArc made to itself (`installAgentCommandLineTool`, `install_command_line_tool`). Until then the command runs from the bundle, `OpenArc.app/Contents/Resources/bin/openarc`.

    export OPENARC_SESSION="$(uuidgen)"
    openarc open https://example.com
    openarc snapshot -i
    openarc click @e3
    openarc fill @e5 "text"
    openarc screenshot page.png
    openarc close <tab>

Spaces and layout: `openarc spaces`, `openarc space new Work --color '#5B5BF0' --icon briefcase.fill`, `openarc space select Work`, `openarc pin`, `openarc split <url>`, `openarc commandbar <text>`. The website's videos were recorded this way, with the window in the background and no pointer or keyboard input.

An agent's commands carry its session: `OPENARC_SESSION`, else its coding agent's own id (`CLAUDE_CODE_SESSION_ID`, `CODEX_THREAD_ID`, `T3CODE_THREAD_ID`, `CURSOR_TRACE_ID`; `core_agent_cli_session`). A session's commands go to its own tab, never to the page the person has in front: the last tab it opened, targeted with `use <id>`, borrowed with `openarc here` or showed with `select`, and a session with none is told how to get one. Its `open` always opens in the background and mutes the tab; `close` closes only tabs it opened, and those close by themselves after 15 minutes without a command from it, unless the person pinned it or has it visible, including in a split. `tabs` marks its tab `>` and its other tabs `+`. `--tab <id>` still reaches any tab. A plain shell has no session, and its commands go to the shown tab (the core's `agent/sessions.rs`, the shell's `agent/service.rs`). The pages agents drive, a session's own tabs and any tab an action runs in, are kept drawn below the shown page as the other Spaces' shown tabs are, and told to act as focused (`Emulation.setFocusEmulationEnabled`), so an agent's clicks and keys in a background tab go through the engine's input and arrive trusted, as a person's do, while the person's page stays in front. With several panes on screen a background page stays hidden, as it would show in the gaps between them; a click there is sent as the page's own pointer and mouse events from a script instead.

The first time a program connects, OpenArc asks the person: "Let “Claude Code in Terminal” use OpenArc?" with Allow, Allow Once and Don't Allow, naming the agent and the app it runs in as the pill below does. Allow is remembered by the agent and its app's bundle id and listed in Settings > Chat & Agents, each with Forget; Allow Once lasts while that process runs, and Don't Allow refuses that process until it exits. Requests wait for the answer; one left unanswered for 2 minutes is refused and asked again next time. The AppKit question sits over an existing browser window without activating the app or taking keyboard focus. If no window is available, the request fails. Let agents in without asking skips it, as `script/smoke_test.sh` presets.

The AppKit prompt has no keyboard focus. Choose Allow or Allow Once explicitly to grant access. Using a saved login is
a separate question ([Passwords](#passwords)).

While an agent clicks, types or otherwise acts in a page, that window shows a pill beside the address when there is room, or over the page, naming it, such as "Claude Code in Terminal is using OpenArc", with the app's icon and Stop. It fades 4 seconds after the last action; reading pages and listing tabs don't show it. Stop turns Settings > Let agents control OpenArc off, which closes the socket and every agent's connection until the person turns it on again. The name comes from the processes between the socket's client (`LOCAL_PEERPID`) and launchd: the first known coding agent among them (`Core/openarc-core/src/agent/caller.rs`) and the outermost app bundle, skipping the `openarc` tool itself, which lives in OpenArc's bundle.

Every action (`click`, `fill`, `type`, `press`, `choose`, `check`, `upload`, `hover`, `scroll`) waits for the page to settle, then answers with what it changed, so an agent goes on without another snapshot:

    Sign up — https://example.com/signup
    ~ textbox "Email" [ref=e4] value="ada@example.com" (was value="ada@")
    ~ button "Create account" [ref=e9] (was [disabled])
    + 48 options ("12:00 AM" … "11:30 PM"; e10…e57)
    - 11 removed: e11 e12 e13 …

`+` lines are new controls with their refs, `~` changed ones with the states and values they lost in `(was …)`, and `-` removed ones; focus moving alone is no change. They are compared by ref from the `-i` outlines before and after (`Core/openarc-core/src/agent/report.rs`). After a navigation the answer is `url: old → new` and the new page's controls instead; a tab the action opened shows as `opened tab <id>`. Settling means the navigation the action started has loaded, or else that the `fetch` and `XMLHttpRequest` requests the action sent have finished and the DOM has had no changes for 120 ms: at most 1.5 s, or 5 s while requests are out. Style changes alone, as an animation makes, don't count. The watcher wraps `fetch` and `XMLHttpRequest.prototype.send` from just before the action until the page settles, then puts them back. The service polls that from outside the page, since a background tab runs the page's timers late. `--no-changes` (MCP `changes: false`) skips the report.

Refs last as long as the document their snapshot read (`performance.timeOrigin`), so hash and history changes keep them, and they number on across a tab's documents, so a ref from an earlier page never names an element of the new one. Before anything acts on a ref, the service checks the element: one from an earlier document, one gone from the page and one that became another control (another role, or a name neither containing nor contained in the old one) are refused with what happened, and nothing is done. A read (`snapshot @e5`, `screenshot --element @e5`) finds a redrawn control again when exactly one element has its role and name (the shell's `agent/service.rs`).

A page's own `alert`, `confirm` and `prompt` never stop it while an agent acts: from just before each action, the page's functions are swapped for ones that log the dialog and answer at once (`core_agent_dialog_shim_script`). An alert is accepted; a confirm or prompt gets the answer the agent armed with `openarc dialog accept [text]` or `dialog dismiss`, else is dismissed, and the action's answer says so: `dialog: confirm "Delete this draft?" was dismissed; to accept it, run openarc dialog accept and act again`. A `print()` waits for the action to answer, as Chromium's print preview holds the page until it closes: in the person's tab the print dialog then opens (`dialog: the page opened its print dialog …`), and an agent's own tab drops it. In the person's tab the page gets its functions back once the action settles; in an agent's own tab they stay swapped for the document's life. Dialogs in frames, and ones a page opens after an action has settled in the person's tab, still show to the person, and so does the question of a page with unsaved changes when `openarc ui` closes its tab as the person would (`openarc close` asks nothing); a page held by one makes DevTools calls time out with a note saying so.

A click first waits up to 1.5 s for a disabled control to turn on, then checks that the point it aims at belongs to the element. Something on top, such as a cookie banner or a dialog, is named in the error instead of being clicked; a sticky bar gets one scroll to the middle first.

`openarc batch` reads command lines from standard input and runs them in order on one connection, stopping at the first that fails (`--keep-going` runs the rest); MCP's `browser_batch` takes the same lines as `commands`. Each step prints its own answer under its line.

On macOS, Windows and Linux, `openarc repl 'const titles = page.tabs().map(t => t.title)'` and MCP `browser_repl` share a QuickJS global environment for the same caller and session. Run `openarc repl 'display(titles)'` after navigating to retrieve the original titles. `openarc skill` lists the page methods. `openarc repl --reset` or MCP `{"reset":true}` drops the interpreter and leaves tabs alone.

The shell serves it (`Desktop/openarc-shell/src/agent/service/repl.rs`). Each interpreter runs in a separate sandboxed `openarc-plugin-host` with no plugin loaded. Unix passes `--agent-repl`. Windows selects the REPL after the [LPAC handshake](windows-plugin-sandbox.md). It only receives its own agent tabs through a restricted channel. Page evaluation follows the normal sign-in protections. The browser stops the process on session expiry, when agent access stops or on quit. Up to eight interpreters may be active, each with a 64 MiB JS heap, 128 KiB of code and 256 KiB of printed output per call. A call has three seconds of script time outside browser requests and 90 seconds overall. Calls to one interpreter cannot overlap. Actions already performed are not rolled back if a later step fails.

Reading a page: `snapshot -i` lists what can be acted on, `snapshot <@ref|selector>` one part of the page, and `snapshot -i --diff` only the lines that changed since the last snapshot with the same options; repeat snapshots of the same page and scope automatically return a compact diff when it saves substantial text (`--full` prints the whole page). A snapshot longer than 12,000 characters is cut to that: runs of three or more disabled controls and long repeating sibling lists fold into summary lines, then controls are kept first, then headings and other landmarks, then text, in page order, and a last line says what was left out. `--full` prints all of it, up to 120,000 characters. Same-site frames show under their frame; cross-site frames run in another process and are left out. `screenshot` defaults to WebP (or matches the path extension / `--format webp|png|jpeg` and `--quality 1-100`), `screenshot --annotate` draws each ref's box and name on the picture, `screenshot --element <target>` takes one element, `pdf [path]` prints the page.

`read` prints the page's main content as an agent reads it (`core_agent_read_script`): the `main` landmark or article holding most of the text, else the body; headings marked with `#`, list items with `-`, a table row per line, each menu outside the content folded into one line naming how many links it hides, hidden text left out, and a first `scope:` line when the page says what part of a longer list it shows ("1–20 of 340"). `--links` keeps links' addresses as `[text](url)`; it prints 40,000 characters, `--full` up to 120,000. `read <selector>` prints that element's plain text. `read <url> [url…]` fetches addresses concurrently with profile cookies and extracts HTML directly in Rust (`core_agent_extract_html`) without loading media, falling back to lean background tabs for JavaScript-rendered pages. `--lean` on `open`, `navigate`, and `read` blocks images, fonts, and media via DevTools.

Forms: `fill`, `choose <target> <option>` for list boxes, `check` and `uncheck`, `upload <target> <file>`, `hover`, `dblclick`. `upload` takes the file field itself or what stands for it: a field inside the target or named by its label, else the field the page opens when the target is clicked, caught (`HTMLInputElement`'s `click` and `showPicker`) before any file picker shows. Chromium pages get the files through DevTools; WebKit and Ladybird pages get their bytes, up to 50 MB at once, as a person's pick. Layout checks: `viewport 390 844 --mobile`, then `viewport --reset`.

The person's own data, read-only: `history [words]` searches the pages they visited (the latest when no words are given), `notes [words]` and `note <id>` read their notes, `downloads` lists the browser's downloads. `download <url> [path]` fetches an address with the cookies the tab's profile has for it. `open` on an address that only downloads answers at once with the `download` as `downloads --json` lists it; the empty tab closes by itself when the transfer ends, and the answer then has no `tab`. `profiles` lists the profiles with open windows; `--profile <id>` sends any command to that profile's window.

Customizing: `openarc scripts new|test|install|list|uninstall` for userscripts, `openarc themes list|use` for interface themes, and `openarc plugins list|enable|disable|run` for plugins; `enable` shows the person a consent panel and waits for it. See [plugins.md](plugins.md).

`openarc help` lists everything, and `openarc skill` prints a guide for agents. `openarc skill install` adds a short `openarc` skill to every coding agent it finds (`~/.agents`, `~/.claude`, `~/.cursor`, `~/.config/opencode`, and `~/.codex` only without `~/.agents`, which Codex also reads), or to `--path <skills folder>`. It tells the agent to pick OpenArc first for browser work while it runs and points it at `openarc skill`, so the guide stays as new as the browser.

The app's own chat drives the browser through these commands on a socket of its own, without the question below; see [chat.md](chat.md).

On a Linux machine without a display the same commands drive a headless OpenArc, which `openarc serve` starts and `openarc service install` keeps running; there the question is replaced by the `--allow-agents` flag, and `openarc account` and `openarc logins add` stand in for Settings. See [headless.md](headless.md).

## Background tabs

The sidebar lists temporary tabs owned by chat, CLI and MCP sessions last in
Today, under **Agents**. They keep their relative order. The heading has no
menu, collapse button or drop target. Dragging a tab still changes its stored
position. On handoff the tab appears there, under its Tidy Tabs heading or
folder if it has one. Clear, automatic archival and tab sleep skip owned tabs.

When a site opens a tab from an agent page, the new tab stays in that session,
muted and in the background. On macOS Chrome the tab controller uses the
DevTools target's opener ID even when the site specifies `noopener`. The engine
still handles the navigation, so form submissions keep their POST bodies and
the site's referrer and opener policies apply. This also covers deferred
`window.open` calls while the session owns the source. A popup with no
identifiable source may fall outside the session. On WebKit and Ladybird the shell
opens ordinary HTTP(S) links with `target="_blank"` by reopening the URL.

Use `openarc tabs` and `openarc use <id>` to follow it. `handoff [id]` releases an
owned tab, restores normal sound, page dialogs and focus handling, and leaves
selection alone. Use it for a result the person should keep or a manual step.
The session resumes on its previous remaining tab. The idle timer leaves displayed
panes and pinned tabs open. Sessions route work and restrict closing tabs. Explicit
tab IDs can target other pages, so sessions do not isolate untrusted agents.

`find <text>` and `form [target]` filter the outline before clipping it. For a canvas,
`--json screenshot page.png` includes viewport dimensions when available. Scale the
viewport image to CSS pixels before using `mouse move|click|double|drag|scroll`.
`press` accepts modifier chords such as Shift+Tab. Page input targets the engine.

`openarc computer` passes its arguments to
[Cua Driver](https://github.com/trycua/cua/tree/main/libs/cua-driver), a separate app that OpenArc does not carry:
`CuaDriver.app` in `/Applications` or `~/Applications` on the Mac, `~/.local/bin/cua-driver` or the `PATH` on Linux,
`%LOCALAPPDATA%\Programs\Cua\cua-driver\bin\cua-driver.exe` or the `PATH` on Windows
(`openarc_agent_cli::cua_driver`). Without it, the command prints the driver's installer command and exits with 127.
The driver has its own permissions and runs independently of the browser socket and its access setting. It is not
exposed to browser MCP clients; an agent that speaks MCP connects `cua-driver mcp` itself, as OpenArc's chat does
([chat.md](chat.md#other-apps)). Use window-scoped operations and inspect the result. Native controls may require the
person to take over.

## OpenArc's own interface

The commands above act in pages. `openarc ui` reads and presses OpenArc's own windows, sidebar, menus, settings and dialogs, on every platform alike, from inside the app: no Accessibility or Screen Recording permission, no pointer, and a covered window works too.

    openarc ui snapshot -i
    openarc ui click button "New Tab"
    openarc ui rclick @u12
    openarc ui fill browser.dialog.field "Work"
    openarc ui expect @u5 --value Work
    openarc ui screenshot --annotate

- **Reading.** A read draws one frame with GPUI's accessibility tree (`Window::draw_a11y_tree`, patch 0077 of [the vendored GPUI](../ThirdParty/gpui/README.md)). Nothing builds a tree between reads, so the command costs nothing while nobody uses it. A target is a ref (`@u3`, never the page's `@e3`), an accessibility id (`--ids` shows them; the same in every language; `browser.sidebar.close-tab.*` takes one that starts so, and with a name after it, `'browser.sidebar.tab.* "Work"'`, the one of that name) or a role and a name. `page` is the page's place in the window and `sidebar` the empty place under the sidebar's rows. Windows are `w1`, `w2` in the order they were first seen; what opens over one (a menu, a question, the command bar where it has a window of its own) is `p1`, `p2`, so the windows have the same numbers on every system. Private windows and other profiles' stay out.
- **Acting.** A click sends the window the events a mouse sends it (move, down, up), each with a frame between, after checking that a click there reaches the target: a covered or disabled control is refused and the answer names what covers it. One scrolled away is brought into view with the wheel first. An action answers with `+ ~ -` as page actions do and `input: in-app`, since it proves nothing about the system's own input. `--where` answers with the point in the window a click would land at, and the window's place among all the displays, instead of clicking, for a check that sends the system's click there (`script/ui_journeys.py --pointer`). `ui hover` shows what the pointer would, such as a row's close button, though the window is not in front. While the person types or drags in OpenArc it waits, up to 5 seconds. A key goes to the front window. Where the system does not tell its windows' order (Windows, Wayland, X11 without a window manager), that is the one with something focused that last opened, came forward or took an agent's click. `wait --settled` waits until the outline and the places of its controls stay the same.
- **Places and holds.** `wait` and `expect` also compare where controls are: `--above`, `--left-of`, `--level-with`, `--inside`, `--width`, `--height`, and `--moved` and `--grew` against an earlier `ui mark`. `ui drag … --hold` leaves the button down for `ui move` and `ui drop`; `ui press Control+Tab --hold` leaves the modifiers down until the next press without it; `ui resize` changes the window's size and `ui resize back` restores it. `openarc ui --help` has them all.
- **Menus and questions.** On the Mac a menu or question that an agent's action opens is the shell's own card, as on Windows and Linux, instead of an `NSMenu` or a sheet: the person sees it and the agent's next command presses it. A panel of the system's own (save, open, print) and an extension's popup are a line without controls in a snapshot and in what an action changed (`system window "Save" [use openarc computer]`); `openarc computer` reaches them and the menu bar.
- **Files of commands.** `openarc ui run <file>` runs one command a line on one connection and exits with 1 at the first that fails; a line that starts with `openarc` is any other command, and a line that starts with `!` passes when OpenArc refuses the command. The regression journeys written so are played by `script/ui_journeys.py` ([regression-journeys.md](regression-journeys.md)).
- **`ui coverage`** lists what takes a click and has no role or name, so nothing can reach it.

**What stays the person's.** The questions that let an agent do something are ordinary controls in the same windows, so they refuse `openarc ui`, by click and by key: the chat's question cards, whether an agent may use the browser, Settings › Advanced › Agents, a saved sign-in's confirmation, showing, copying and editing passwords, keys, site permissions, turning a plugin on, adding an extension, signing in and out, and deleting accounts and profiles. They show in a snapshot as `[person only]`. Two layers say so: the component itself (`person_only()` in GPUI, `dialogs::for_person`, `MenuAnchor::person_only`), and a list of id prefixes in the core (`openarc_core::agent::ui`). The check is made on what the click would really reach and, for a key, on what has the keyboard. Escape still closes such a menu, as it chooses nothing there; in a question it is an answer and is refused. This guards against an agent's mistake and against instructions a page slipped it. A program with Accessibility access can still press anything, as before. `--ui-press-protected` lifts it for a check's own copy, which then also lists its private windows, and only beside `--runtime-suffix` and `--agent-socket`. A new question that approves something must be asked through one of these.

`openarc settings list|get|set` reads and changes settings by key. The panes are the list (`ui/settings/registry.rs`): the switches and pop-ups Settings shows are rendered unseen and note their id, value and what pressing them does, so a new setting has a key without more code, and `set` does what its control does. The person's own ones are refused here too. Folders, shortcuts and link rules have no key; `openarc ui` reaches them.

`openarc chat list|new|send|read` starts and reads OpenArc's own chats; `--wait` prints the answer. It cannot answer a question the chat asks.

## MCP

Run `openarc mcp` as a stdio server. It assigns a session for its lifetime if the caller supplies none. For Claude Code:

    claude mcp add openarc -- ~/.local/bin/openarc mcp

`browser_act` takes a single page command such as `{"command":"snapshot -i"}`. On macOS, Windows and Linux, `browser_repl` takes JavaScript such as `{"code":"const labels = page.form(); display(labels)"}`. Give the CLI and the MCP process the same `OPENARC_SESSION` to share the interpreter within one caller. Pipe a multiline snippet to `openarc repl -`.

The browser tools include `browser_snapshot`, `browser_click`, `browser_history`, `browser_notes`, and `browser_download`. Each takes an optional `profile` from `browser_profiles`. `browser_ui`, `browser_settings` and `browser_chat` take one command line each, as `openarc ui`, `openarc settings` and `openarc chat` do.

## Passwords

On macOS, Windows and Linux, desktop agents use the Default profile's saved sign-ins in the same store as Settings → Passwords. The headless Linux service keeps a separate profile store. `openarc logins` returns only sites and usernames. On Chromium and Ladybird, `openarc signin` checks for an editable password field in the main frame. Its `fillRequestedFor` result confirms dispatch to the engine. Only the site can confirm a successful sign-in. An agent's first `openarc signin` with a password OpenArc keeps asks the person to prove it is them: Touch ID or the Mac's password, or Windows Hello; Linux shows a dialog instead, where Return and Escape decline. The question names the agent and the site. After it that agent, remembered as for its first connection, fills OpenArc's saved passwords for 24 hours without another question. Each agent is asked about on its own. The day ends early when OpenArc quits, when agent access or the pill's Stop turns agents off, and with Forget in Settings. A missing window or 2 minutes without an answer declines; the system's question stays on screen, the agent's next tries join it, and a late yes counts for them (`approve` in `agent/service/data.rs`). A saved sign-in still goes only to its exact origin, including the scheme and port.

The browser checks the window, tab, profile, owner, address and document before reading a password and again before filling the main frame. Changing the page, handing off the tab or stopping the agent server cancels the request. Chromium and Ladybird check the current origin at the point of filling. The agent receives only the account name and origin. A one-time grant to control the browser applies to the requesting process, including when another process asks at the same time. Scripts through `eval` stay refused on the filled document, including after a fragment change, and `open` and `navigate` refuse `javascript:` addresses.

### 1Password

When OpenArc keeps nothing for a site, `signin` and `logins <host>` look in the person's 1Password; `--from 1password`
goes there at once and `--from openarc` never does. `logins` without a host lists OpenArc's own alone. This needs
1Password's command line, [`op`](https://www.1password.dev/cli/get-started), and Integrate with 1Password CLI turned on
in the 1Password app under Settings > Developer. A build without either behaves as before.

1Password asks for approval itself, naming OpenArc, and OpenArc adds no question and remembers nothing. By
[its rules](https://www.1password.dev/cli/app-integration-security) an approval lasts until 10 minutes pass without use,
12 hours at most, and ends when 1Password locks. It covers OpenArc as a whole: while it lasts, every agent the person
let into OpenArc can sign in from 1Password. With several accounts each is asked about on its own, those approved
already first, and the search stops at the first with a match.

An item goes to a page on the host of one of its websites, or below it: `example.com` covers `login.example.com`, not
the other way round, and a public suffix covers nothing (`core::agent::one_password`). The port must match, and a page
without TLS needs a website saved as `http://`, or localhost. `op` does not say when an item is limited to its exact
domain, so keep that in mind for sites whose subdomains belong to others. Several matches are listed with their ids,
and `signin <id>` picks one. The checks of the page before the fill are the same as for OpenArc's own passwords. The
password passes through OpenArc's memory from `op` to the page and is kept nowhere.

On a machine without a display nobody can answer 1Password, so there it is used only with a service account's token in
the service's environment, `OP_SERVICE_ACCOUNT_TOKEN`, limited to the vaults the token was given.

The same variable works on a Mac, where it replaces the approval in the app: 1Password asks nothing. Set it with
`launchctl setenv` before OpenArc starts, since an app the system starts does not read the shell's files. OpenArc then
runs `op` with a home folder of its own in the temporary folder. In the person's home `op` reads the 1Password app's
settings, and macOS would ask whether OpenArc may access data from other apps.

The text outlines omit values of recognized sensitive fields, including passwords
and inputs marked for one-time codes and card numbers. An input already seen as
sensitive stays masked if its type changes. The Chrome lookup uses DOM IDs from
the top document. This is not a general redaction layer for nested frames, custom
controls, visible text, page screenshots or arbitrary scripts.

Limits: a program that can already read this user's files can also talk to the socket, so the setting trusts everything the user runs; that includes the history, notes and cookies above. Incognito windows are out of reach, their history and notes too. A background tab gives a screenshot without coming forward: one that stands still is made to draw until its picture comes (`capture_page` in `agent/service.rs`). Do not bring a tab forward for a screenshot without the person's request.

## The GPUI shell

The [shell](gpui-shell.md) serves the agent protocol from `Desktop/openarc-shell/src/agent`. It leaves a socket alone when another app answers on it. On macOS a copy with `--runtime-suffix=<suffix>` and no `--agent-socket` serves `agent-<suffix>.sock`, skips the command-line link and keeps saved sign-ins in its own Keychain service (`com.levochkaa.OpenArc.passwords.Default.runtime-<suffix>`).

The service routes history, notes, downloads and saved sign-ins through `service/data.rs`, and bookmarks, splits and commands through `service/browser.rs`. `service/customize.rs` handles scripts, themes and plugins, including enable, disable and run through the [plugin host](plugins.md) where available. `service/ui.rs` answers `openarc ui`, and `service/own.rs` `openarc settings` and `openarc chat`. [Headless mode](headless.md) reads sign-ins from the profile.

## Engines

The commands work alike on every engine. Chrome engine pages answer DevTools' DOM, accessibility
and input methods. WebKit and Ladybird pages answer scripts and screenshots; the shell turns DevTools' input
methods into AppKit events in their web view (`DispatchMouse` in `Desktop/openarc-webkit/shim`, the Ladybird host's
own), also in a tab behind the shown one, so clicks and drags count as the person's own and open what needs a
gesture, and `snapshot`, refs and selectors come from a script that reads the page's DOM and keeps its
elements by ref for as long as the page's document lives; `hover`, `check` and `choose` run on those elements too.
PDFs, viewport sizes, downloads with the page's cookies, labelled screenshots and element screenshots
still need Chromium's DevTools. The smoke test's `agent-actions`, `agent-changes` and `agent-sessions` run the
actions on each engine ([smoke-test.md](smoke-test.md)).

## Protocol

One JSON object per line: `{"id":1,"method":"snapshot","params":{"interactive":true}}`, answered by `{"id":1,"result":...}` or `{"id":1,"error":"..."}`. See `BrowserAgentService.handle`.

## Local evaluation on Apple silicon

Use a trusted checkout of [Ardia's browser-agent fixtures](https://github.com/ardia-browser/plugins/tree/main/plugins/cli/bench)
and a local MLX instruction model (tested with Qwen3-4B-Instruct-2507-4bit).
Install `mlx-lm` in a virtual environment, then run from this checkout.

    python script/agent_eval.py .build/local-release/OpenArc.app /path/to/plugins/cli/bench /path/to/model

Run both app versions with the same model, fixture revision, step budget and flags.
The default is 48 replies per task. Add `--guided` to test `form`, `find`, field
instructions and a history of attempted actions. This changes the prompt.
To check the browser independently of the model, replace the model path with
`--calendar-replay`. It sends the five events from the calendar task as CLI
batches. This mode uses only Python's standard library. Report it separately.
The runner starts a disposable copy, uses the local calendar, shop and news
servers and records their own JSON grades. A failed task or a foreground sample
makes the runner exit nonzero. The runner never passes model output to a shell.
It tests the text command loop, not the full browser benchmark or native apps.

For the calendar alone, add `--calendar-plan` to the model invocation. The model
chooses the opening button from `form`, then maps all requested events to the
live field refs in one JSON reply. The runner validates refs, chooses the CLI
action by control type and caps the number of actions at `--steps`. This measures
a task-specific planning strategy separately from the single-command loop.
The runner assumes this fixture keeps its refs when the form reopens.
