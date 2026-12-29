---
name: gpui-update
description: Move OpenArc's vendored GPUI (ThirdParty/gpui, Zed's UI framework, the GPUI desktop shell's) to a newer GPUI commit - vendor it, port OpenArc's patches, port the shell to API changes, build and check macOS, Windows and Linux, and report to the owner. Use when a thread says a GPUI update started, or when asked to update GPUI, Zed's UI framework or the vendored gpui crates.
---

# GPUI update

The automation (`docs/gpui-updates.md`) saw that Zed's newest stable release builds with a GPUI newer than `main`'s `ThirdParty/gpui/GPUI_COMMIT`, and gave it to the week's thread (`docs/weekly-updates.md`). Its first message has the patch report and a prepared commit to cherry-pick: the new GPUI, vendored without OpenArc's patches, so `ThirdParty/gpui` does not build until you have ported them. Do it after the week's other updates, on the same branch. It ships in the same Beta: after step 6 here, go on with the `engine-update` skill from its step 2.

By hand (no watcher): branch from `main`, pick the commit (step 1), run `GPUI_REV=<commit> script/gpui_vendor.sh --pristine` (the new GPUI without the patches, as the watcher's commit holds it), and go on from step 1.

Rules:

- Read first: `docs/gpui-updates.md`, `ThirdParty/gpui/README.md`, `docs/gpui-shell.md` (builds, live checks), `AGENTS.md`, and `LOCAL.md` in the main checkout when it exists (`$(git rev-parse --git-common-dir)/../LOCAL.md`); its rules apply to every file, patch header and commit message.
- Keep every OpenArc behavior. Port each patch to the new code, not to the old lines. Drop one only when the new GPUI does the same; name the upstream change (PR number) in the commit message.
- Never edit `ThirdParty/gpui` crates as the only record of a change: the tree must come out of `script/gpui_vendor.sh` from the patches. One patch a concern; its header says what it is for.
- Compile on the Linux build host under `nice` (the scripts do); one build at a time. Wait for builds inside the turn.
- The Windows layout (`C:\Users\lev\OpenArcGPUI`, the laptop's desktop session) and the Linux layout (`~/openarc-desktop` on the build host, Xvfb `:91`) are shared by every thread. Before `windows-build`, `linux-build` or a check script, see that nobody uses them (`script/gpui_shell.sh` refuses a running copy; `ssh wsl 'ls ~/openarc-desktop/.linux-check'`); if another thread does, compile-check only (step 5) and say so in the report.
- Never launch or touch the owner's running OpenArc. Mac checks use the isolated copy, in the background.
- Telegram: the `engine-update` skill's messages (the request for the SimplySign code, then the Beta), otherwise only when blocked on something only the owner can do.

## 1. Read what changed

```bash
script/gpui_watch.py status                    # old -> new commit, Zed's tag, the patch report
git clone --filter=blob:none https://github.com/zed-industries/gpui /tmp/gpui && cd /tmp/gpui
git log --oneline <old>..<new> -- crates       # what moved; PR numbers are in the subjects
git diff --stat -M <old>..<new> -- crates      # renamed and split files and crates
```

Read `RELEASE_NOTES.md`, `release_notes/` and `docs/src/reference/migrations.md` there for the range: breaking changes come with migration steps. A commit to pick by hand: the `rev` of `gpui` in Zed's `Cargo.toml` at its newest stable tag, or at `main` when asked for the newest GPUI Zed builds with. GPUI's own `main` is ahead of what Zed has run; take it only when asked.

A crate added, renamed or dropped upstream: update `CRATES` in `script/gpui_vendor.sh` (it names the missing ones), and the paths in `Desktop/Cargo.toml`.

## 2. Port the patches

```bash
work=$(mktemp -d)
script/gpui_port.py start $work                # old GPUI + one commit a patch; branch work = new GPUI
script/gpui_port.py next $work                 # cherry-picks until one conflicts
```

For each conflict, in `$work/port`:

- Read the patch's header (`git log -1 <name>` on branch `old`) for its intent, and what upstream did to the file (`git log -p old-pristine..new-pristine -- <file>`, renames with `--follow`).
- A file "deleted or moved upstream": find where its code went (`git grep` a function name on `new-pristine`) and make the patch's change there.
- Resolve, `git add -A && git -c core.editor=true cherry-pick --continue`, then `next` again.
- Upstream now does what the patch did: `git cherry-pick --skip`, note the PR.

`next` cannot see everything. After the last patch, check by hand:

- A patch that applied cleanly but calls something upstream removed, renamed or moved (crate names such as `gpui_platform_macos::`, private fields, glob imports): the build finds these.
- New upstream code beside a patch's that needs the same change: a new sprite or quad field, a new `PlatformWindow` implementation, a second place that matches on an enum the patch extended. `git grep` the names the patch touches.
- Shader patches (`0026`, `0027`, `0029`): varyings need free `@location` / `TEXCOORD` slots, WebGL records whole texels, and all four shader languages the same change.
- Patch `0052` draws erasers in Direct3D and wgpu with the shadow's shaders and a blend of its own: no build fails when upstream changes what a sharp or an inset shadow draws, a shadow's record, or how a batch takes its depth among the opaque quads. `checks.py`'s `floating-*` steps on Windows (a window over Mica) show it; on Linux only a compositor that blurs does (KWin on Xvfb).
- Patch `0052` draws erasers in Direct3D and wgpu with the shadow's shaders and a blend of its own: no build fails when upstream changes what a sharp or an inset shadow draws, a shadow's record, or how a batch takes its depth among the opaque quads. `checks.py`'s `floating-*` steps on Windows (a window over Mica) show it; on Linux only a compositor that blurs does (KWin on Xvfb).
- A value upstream gave another meaning while its type stayed: the build finds none of these. On Windows a window's bounds became its visible frame's, title bar and border included, so every pop-up the shell places from its window's origin stood a title bar higher (patch `0051` keeps them the content's). The `person-*` steps and a `screen-shot` of a pop-up beside the build before find them (step 6).

Changes OpenArc needs that no patch holds yet (found in step 3): commit them in `$work/port` as a new patch, `NNNN-short-name` with the next number, the body its header.

## 3. Build, port the shell, repeat

```bash
script/gpui_port.py sync $work                 # ThirdParty/gpui = the port's tree
(cd Desktop && cargo metadata --format-version 1 >/dev/null)   # updates Cargo.lock for GPUI's new crates
nice -n 15 script/gpui_shell.sh build          # Mac target, on the build host, warnings are errors
```

- An error in `ThirdParty/gpui`: fix it in `$work/port`, `script/gpui_port.py fixup $work <patch name>`, `sync`, build again.
- An error in `Desktop/`: port the shell to the new API. Read the upstream PR that changed it; prefer GPUI's new way. When the shell needs the old behavior (a window opened inside an update: patch `0049`), keep it with a patch.
- Deprecations fail the build: move to the replacement.

Then:

```bash
nice -n 15 script/gpui_shell.sh test
script/gpui_port.py squash $work               # folds fixups, name order; the tree must not change
script/gpui_port.py export $work               # writes ThirdParty/gpui/patches
script/gpui_vendor.sh --check                  # 0 of N fail
script/gpui_vendor.sh                          # rebuilds ThirdParty/gpui from the patches
diff -rq -x .git -x patches -x README.md -x GPUI_COMMIT $work/port ThirdParty/gpui   # nothing
```

Update a patch's header (`git commit --amend` in `$work/port` before `export`) when what it does changed.

## 4. What else follows GPUI

- `script/gpui_shell.sh credits`, and the GPUI commit and license text in `Sources/Browser/Resources/Credits.html` (`ThirdParty/gpui/gpui/LICENSE-APACHE`).
- Shaders: `script/release_windows.sh` and `script/windows/gpui_shaders.ps1` build the `.cso` files GPUI's `gpui_renderer_d3d11/build.rs` embeds; a change to its module list, file names or digest goes there too. The Mac's cross build compiles Metal shaders at startup (patch `0016`).
- Names the checks look for (`script/gpui_shell/windows_check.ps1`, `windows_check.py`): GPUI's window class names (`Zed::Window`).
- `git grep` the old crate paths (`ThirdParty/gpui/<crate>`) in `script/` and `docs/`.

## 5. Windows and Linux compile checks

When the shared layouts are free: `script/gpui_shell.sh windows-build` and `linux-build` (they compile and lay out). Otherwise compile in this checkout's own tree on the build host (the one `script/gpui_shell.sh build` syncs to, at this checkout's path) with a target directory of its own:

```bash
ssh wsl "cd '$PWD/Desktop' && export PATH=\$HOME/.cargo/bin:\$PATH CARGO_BUILD_JOBS=6 CARGO_TARGET_DIR='$PWD/Desktop/target/check-linux' && nice -n 19 cargo check -p openarc-desktop"
ssh wsl "cd '$PWD/Desktop' && export PATH=\$HOME/.cargo/bin:\$HOME/chrome-engine-linux/chromium/src/third_party/llvm-build/Release+Asserts/bin:\$PATH CARGO_BUILD_JOBS=6 CARGO_TARGET_DIR='$PWD/Desktop/target/check-windows' && nice -n 19 cargo xwin check -p openarc-desktop --target x86_64-pc-windows-msvc"
```

Run `script/gpui_shell.sh build` first: it syncs the sources there. Fix every error and warning in OpenArc's code and patches. See that nobody else compiles there first (`ssh wsl 'pgrep -fa "cargo|rustc"'`), and remove both `check-*` folders when the update is done: each takes 2 to 3 GB.

## 6. The app, then live

```bash
nice -n 15 ./build.sh build
./build.sh test
```

- Mac: `script/gpui_shell.sh run .build/xcode/Build/Products/Debug/OpenArc.app`, driven and captured in the background with cua-driver (`docs/gpui-shell.md`): the window draws, a tab loads in its rounded page, the window resized with the page in step, the command bar opens over the page, the sidebar hides and shows, a second window and a pop-up menu open, a text field takes text. Then `script/gpui_shell.sh stop`.
- Windows and Linux, when the layouts are free: `script/gpui_shell/windows_check.py` and `linux_check.py`, all steps, the `person-*` ones included ([gpui-parity.md](../../../docs/gpui-parity.md)). Every FAIL is yours to fix. Then look at the command bar, a tooltip, a menu and the site control center on a `screen-shot` (`windows_check.ps1`): each under or over what opened it, whole, with no frame of the system's around it. A press that reaches the wrong window is a placement error first: log the window rectangle and client origin of the window that took it.
- Each patch you re-expressed by hand: check its behavior itself, by name, on its platform. Its header says what to look for.

## 7. Commit and report

Focused commits (`tech(gpui): ...`, `fix(...)` for a base bug found on the way), AGENTS.md's rules and attribution, LOCAL.md's grep on each staged diff:

1. the patches ported (`ThirdParty/gpui`, `ThirdParty/gpui/patches`);
2. the shell's port, `Desktop/Cargo.lock`, the credits;
3. tools and docs that changed (`python3 script/test_gpui_update.py` after a change to `script/gpui_vendor.sh`, `gpui_port.py` or `gpui_watch.py`).

The owner's message (`engine-update`, step 7) also has: old and new GPUI commit and Zed's tag, patches kept / re-expressed (what changed in each) / dropped (the upstream PR) / added, the shell's API ports, each target's build and check results with WARN and SKIP lines, the live checks you played and their results, and what stayed unchecked and why. After the Beta: `script/gpui_watch.py done --result landed --note "<release tag>"`.

An update by hand, outside the week's thread, ends here with that report; landing it on `main` waits for the owner's OK.

## Abandon or roll back

- An update too large to finish: take its commits out of the week's branch (they are its last), keep them on `tech/gpui-zed-<tag>`, report what remains with file and line, `script/gpui_watch.py done --result abandoned --note "<why>"`. `retry` allows it again.
- Landed and wrong: `git revert` the update's commits on `main`; `ThirdParty/gpui` and its patches go back together.
