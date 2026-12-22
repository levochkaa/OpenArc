# Headless mode

On a Linux machine without a display OpenArc runs with the `openarc` command line as its only interface: a server, a
container, WSL. It is the whole browser, with the person's profile and, once they sign in, their account; agents drive
it as they drive a window's ([agent-access.md](agent-access.md)).

    openarc serve --allow-agents              # until stopped
    openarc service install --allow-agents    # or kept running by systemd
    openarc open https://example.com
    openarc read
    openarc screenshot page.png

Linux only. `openarc serve` elsewhere says so.

## What runs

`openarc serve` is a supervisor (`Desktop/openarc-shell/src/headless.rs`). It starts an X server that draws into
memory (Xvfb), then the browser on that display, and ends both when it gets SIGTERM, SIGINT or SIGHUP: the browser
has 20 seconds to close its pages, then it is killed. Both children get SIGTERM if the supervisor dies any other
way; the next `serve` removes the folder such a run left.

The browser is the windowed app, not a second implementation. The shell's windows hold the tabs every agent command
works on, and GPUI and the engine draw only to a window system, so a mode without one would be another program to
keep alive beside this one. The private display costs one small process and keeps one code path: what the
[Linux check](gpui-shell.md#building-and-checking-on-linux) proves about the window holds here.

- **The display** is `:120` or the next free number, 1600×1000 (`--screen=<width>x<height>`), with no window
  manager. It listens on local sockets only (`-nolisten tcp`) and takes only clients that hold the run's cookie,
  which is in a folder of the run's own in `$XDG_RUNTIME_DIR` (mode 700) and goes with it.
- **No desktop**: the browser gets no session bus, no Wayland socket and no sound server, so no portal, keyring
  prompt, notification, tray or sound comes from it, and none is waited for. The engine runs with
  `--password-store=basic`.
- **Nothing to answer**: the welcome does not open, the default-browser question is not asked, and no window comes
  to the front.
- **Xvfb is required.** Without it `serve` stops with the package to install (`xvfb`, `xorg-x11-server-Xvfb`,
  `xorg-server-xvfb`). The .deb, the .rpm and the Arch package do not depend on it: a desktop install needs none. The
  Nix package brings it. The Flatpak cannot run `serve`: its runtime has no Xvfb.
- `--display=:0` draws on an X display that already runs instead of a private one, with everything else the same.
  A person signs in to a site by hand that way, then starts the service again on the same profile.

A second `serve` on a profile, or one beside a window on it, is refused.

## Agents

`--allow-agents` is the mode's one grant, and it is never on by itself. With it, a program that connects is let in
without the question a window asks, and `openarc signin` fills a saved sign-in without the person's approval: nobody
is there to ask. Without it, requests are refused at once with the flag's name, except from programs approved before
on this profile. The desktop's setting and its default are untouched (`standing_admission` in
`agent/service.rs`); the switch reaches the browser only from `serve`.

The socket is the windowed app's: `agent.sock` in the data folder, a Unix socket with mode 600. Nothing listens on a
network interface, and the engine gets no debugging port.

An agent's commands carry its session, so its tabs open in the background, muted, and close only by its own
`close`; a shell without a session acts on the shown tab. That is the same as with a window.

`openarc` commands find the browser by the data folder: `$XDG_DATA_HOME/openarc`, or `OPENARC_DATA_DIR`. Downloads go
to `~/Downloads` (made if missing) until the profile's settings name another folder; `openarc downloads` lists them.

## The service

    openarc service install [--allow-agents]
    openarc service status | start | stop | restart | logs [-f] | uninstall

`install` writes `~/.config/systemd/user/openarc-headless.service`, enables it and starts it. The unit runs
`openarc serve` from where the program is now (the AppImage's own path for an AppImage), restarts it whenever it
ends (five times in five minutes at most), and its output is in the journal. `install` turns lingering on when the
account may (`loginctl enable-linger`), so the service starts at boot and stays after logout; otherwise it says how
root does it.

Once the unit is installed, an `openarc` command that finds no browser starts it and waits up to a minute. That
happens only for the profile the unit serves: the default one, or the `OPENARC_DATA_DIR` it was installed with.

## The account

A window signs in in Settings ▸ Accounts. Headless, the same sign-in runs from the command line, with the method
that needs no browser on this machine, a code by email:

    openarc account signin you@example.com   # the server mails a six-digit code
    openarc account verify 123456            # read it on any device
    openarc account                          # who is signed in, whether the profile syncs
    openarc account signout

`verify` does what the panel's code step does (`complete_sign_in`): it saves the session, binds the profile and turns
sync on, by the rules of [Joining an account](sync-protocol.md#joining-an-account). The address must be one the
account already has verified: a new address makes a new, empty account. `openarc account` then shows the address, so
a wrong account is seen at once.

Google, GitHub and Apple sign-ins end in a redirect to the app on the device that opened the provider's page, so
they cannot finish on another device; they need a window (`--display`).

These commands answer only in headless mode. A program that reaches a window's socket cannot sign the person in or
out.

### What the account brings

Sync carries Spaces, pinned and Today tabs, Favorites, folders, the archive of expired tabs, Boosts and the tab lists
of phones ([sync-protocol.md](sync-protocol.md)). A headless machine signed in shows the person's Spaces and tabs,
and the tabs opened on it show on their other devices.

Sync does not carry passwords, cookies and sites' sign-ins, history, extensions, settings or downloads. Each
machine has its own:

- **Saved sign-ins**: `openarc logins add <url> <username>` keeps one. The password is asked for without echo, or
  read from standard input; it is never an argument. `openarc logins` lists sites and usernames, `openarc signin`
  fills one into the page, and `openarc logins remove <url> [username]` forgets one. No page prompt offers to save
  here, as nobody could answer it.
- **1Password**: with `op` installed and a service account's `OP_SERVICE_ACCOUNT_TOKEN` in the service's environment,
  `signin` also takes sign-ins from the vaults that token opens ([agent-access.md](agent-access.md#1password)).
- **Sites' sign-ins**: sign in on this machine, through the agent with `signin`, or by hand on a display
  (`--display`). Cookies are not copied between machines.
- **History** starts empty and is this machine's.
- **Extensions**: none can be installed without a window; a profile that has them keeps them.

## Secrets

The account's session, the saved sign-ins and the dictation key are in `Headless Credentials.json` in the data
folder, mode 600, the secrets in hexadecimal (`src/credentials.rs`). A machine nobody signs in to has no unlocked
keyring, so the Secret Service is not used in this mode. The file protects them as the profile's cookies are
protected there, by the account's file permissions alone: whoever reads this user's files reads them. Use an account
on the machine that only the person and their agents use.

A profile used both with a window and headless keeps two sets: the window's are in the keyring.

## Updates

- **.deb, .rpm, Arch and Nix**: the package manager updates the program; restart the service after it
  (`openarc service restart`).
- **AppImage**: the app downloads an update and installs it when the browser next stops; the service then starts the
  new image. Not checked with a published build yet.
- **A development layout** (`script/linux_headless.sh`) has no updater: `script/linux_headless.sh refresh` builds and
  copies again.

## Not served yet

- Permission prompts (camera, location, notifications) wait for an answer nobody gives.
- A page's `alert`, `confirm` and `prompt` outside an agent's action show in the window nobody sees; inside one they
  are answered as [agent-access.md](agent-access.md) says.
- `upload`, `bookmarks`, `split`, `commandbar`, `commands` and `command`, as in the shell with a window.

## Checking it

`script/gpui_shell/linux_headless_check.py` runs on the build host after `script/gpui_shell.sh linux-build`: from a
shell without a display it starts `serve`, then opens, reads, clicks, fills, takes a screenshot, downloads, keeps
and fills a sign-in, restarts, installs the service under a unit name of its own (`OPENARC_HEADLESS_UNIT`), kills
its browser and lets a command start it again. The account steps sign in two profiles to OpenArc's own server,
started for the run with a mail sink that keeps the codes, and wait for each one's tab on the other.
`--no-account` leaves those out; `--layout=<folder>` checks another copy, such as an installed one.
