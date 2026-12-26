# Chromium update

The engine part of the `engine-update` skill ([SKILL.md](SKILL.md)) for the Chrome engine (Chromium).

The automation (`docs/chromium-updates.md`) saw a new Chrome stable, started its pipeline on the Linux build host and,
as soon as it started, opened this thread. The pipeline merges OpenArc's overrides and rebases its engine patches
onto the new tag, syncs the checkouts, then builds and packages the engine for mac, linux, win and android. Resolve conflicts
while the host syncs and builds, and fix every pipeline or build failure.

The Mac's `mac-tick` sends the pipeline's milestones to this thread as `[chromium-watch]` messages: the conflicts the
merge left, a failure, the end of the build. Between them, wait in the turn on the host status (a background `until`
loop on `script/chromium_watch.sh status`) instead of polling by hand; a message arrives even when your turn has
ended.

Also read `docs/chromium-build.md` and `docs/chrome-engine.md`. Never run `fetch` with another tag than the update's:
the pipeline already moved the checkouts. Never build Chromium on the Mac.

## 1. Read the status

```bash
script/chromium_watch.sh status          # --json for every field
script/chromium_watch.sh log             # end of the host log
```

- `result: running`: the pipeline still runs (`phase` says where). Once `phase` is past `merge`, `merge`, `patches`
  and `conflicts` are filled: do step 2 now, while the host syncs and builds.
- `result: failed`: read the log (`LINES_SHOWN=200 script/chromium_watch.sh log`; `failed_phase` and `error` in
  `--json`). Fix the cause in `script/chromium_host` (a network retry in `engine_build.sh`, a cross-build fix in
  `crossfix.py`, a changed GN argument, a new Windows toolchain); a compile error in the layer, a patch or an override
  is fixed there. Commit it on a separate branch. Rebase and fast-forward `main` as in SKILL.md step 5. Push the tools with
  `script/chromium_watch.sh sync`, then `script/chromium_watch.sh retry` and `script/chromium_watch.sh check` to start
  the run again now, and keep going in this thread. A failed run holds newer versions until `retry` or `done`.
- `result: built`: every override and patch merged cleanly and all targets built; go to step 2 and only review.
- `result: conflicts`: each override in `conflicts` was built from the upstream file, so its OpenArc change is
  missing until you rebuild; a patch in `conflicts` (`patches/<name>`) stopped the build before `prepare`.

Note `base` (the old tag), `chromium_tag`, `work_dir`, `merge` (one state per override), `patches` (one state per
patch) and `dists`.

## 2. Merge the overrides and patches

```bash
script/chromium_watch.sh merged          # merged overrides into Chromium/chromium_src, rebased patches into Chromium/engine/patches and android/patches
printf '%s\n' <chromium tag> > Chromium/VERSION
git diff --stat -- Chromium
```

Every file in `Chromium/chromium_src` is a full copy of a Chromium file at the tag of `Chromium/VERSION` with
OpenArc's changes, except OpenArc's own files that were never upstream
(`third_party/blink/renderer/platform/graphics/openarc_boost_colors.*`). The host merged each three ways:
`old-upstream` (the file at the old tag), `openarc` (the override), `new-upstream` (the file at the new tag).
`<work_dir>/base/<path>` and `<work_dir>/theirs/<path>` on the host hold the two upstream files.

| Override state | What to do |
| --- | --- |
| `openarc-own` | OpenArc's own file, carried over as is. Check that the code it calls still exists in the new tree. |
| `upstream-unchanged`, `same-as-upstream`, `merged` | Read `git diff` of the file anyway. A clean text merge can still be wrong where upstream changed the code around an OpenArc change. |
| `conflict` | Resolve the diff3 markers. |
| `removed-upstream`, `no-base` | Upstream moved or deleted the file: find where the code went (`ssh wsl 'cd ~/chrome-engine/chromium/src && git grep -n <symbol>'`), move the override there and delete the old one. |

Each patch in `Chromium/engine/patches` was replayed on the new tag in `series` order, and so was each of the Android
app's, `Chromium/engine/android/patches` (`android-patches/`, `android-patch-conflicts/` on the host):

| Patch state | What to do |
| --- | --- |
| `upstream-unchanged` | The patch's files did not change upstream; it is as it was. |
| `rebased` | Merged cleanly and rewritten against the new tag. Read its diff against the old patch. |
| `conflict` | The patch kept its old text. `<work_dir>/patch-conflicts/<patch>/` on the host holds each conflicting file with OpenArc's change merged in and diff3 markers, and `<file>.before`, the file the patch applies to at the new tag (the patches before it in `series` applied). Resolve the file, then write the patch again as `diff -u` from `<file>.before` to it, with `a/` and `b/` paths, keeping the patch's header text and its hunks for the files that merged. |
| `not-at-base` | The patch did not apply at the old tag either: `Chromium/VERSION` and the patch disagreed before the update. |

Before resolving a file, learn what OpenArc changed and why:

```bash
diff -u <(ssh wsl cat <work_dir>/base/<path>) <(git show main:Chromium/chromium_src/<path>)  # OpenArc's changes
git log --follow --format='%h %s' -- Chromium/chromium_src/<path>                          # their intent
git log --follow -p -- Chromium/engine/patches/<patch>                                     # a patch's history
```

Then apply each OpenArc change to the new upstream code. No conflict markers may remain: `grep -rlE
'^(<<<<<<<|=======|>>>>>>>)( |$)' Chromium` prints nothing.

## 3. Build every target on the host

Needed when step 2 changed anything the build did not use: every resolved conflict, every edited clean merge, and
always after a patch conflict, which stopped the build.

```bash
for target in mac mac-x64 linux win win-arm64 android; do
  OPENARC_CHROME_ENGINE_TARGET=$target WAIT=1 ./script/chrome_engine.sh all
done
```

`all` pushes `Chromium/` from this worktree, applies it and builds incrementally. A compile error: fix the layer, the
patch or the override here and run it again. A step refuses to start while the update's tmux session runs;
`./script/chrome_engine.sh status` shows what runs. The layer's API errors (`Chromium/engine/openarc`) show up here
too: fix them as they come.

## 4. Bring the framework to this worktree

```bash
./script/chrome_engine.sh pull           # ThirdParty/chrome-engine/export in this worktree
OPENARC_CHROME_ENGINE_TARGET=android ./script/chrome_engine.sh pull   # what the Android app compiles against
OPENARC_CHROME_ENGINE_TARGET=android ./script/chrome_engine.sh app    # the Android APK, docs/android-engine.md
```

The Linux and Windows engines stay on the host (`~/chrome-engine-linux/artifacts/dist`,
`~/chrome-engine-win/artifacts/dist`); `script/gpui_shell.sh linux-build` and `windows-build` take them. Run both and
the shell's check scripts (`docs/gpui-shell.md`).

Now go back to SKILL.md step 2.

## Smoke tests (SKILL.md step 3)

```bash
script/smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app
script/smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app --fresh-identity
script/gpui_shell/linux_check.py          # and windows_check.py, as docs/gpui-shell.md describes
```

## Version text (SKILL.md step 4)

`Chromium/VERSION` (step 2), the tag in `AGENTS.md` (the rebuild rule), `docs/chromium-build.md` and
`docs/chrome-engine.md`, and the Chromium version in `Sources/Browser/Resources/Credits.html`. Chrome's own credits
come with the engine (`about_credits.html`).

## Handover and hold (SKILL.md step 6)

After publishing the Beta, pull the engine into the main checkout (`"$MAIN/script/chrome_engine.sh" pull` from it,
or copy this worktree's `ThirdParty/chrome-engine/export` there), so every checkout builds against it.

Release the watcher's hold so a newer version can start: `script/chromium_watch.sh done --result released --note
"<tag>"`.

## Checks for the owner (SKILL.md step 7)

- passkeys sign in with Touch ID (only a Developer ID build has the keychain group);
- a site's notification prompt, then macOS's own prompt, and a delivered notification;
- screen sharing from a site with a real permission decision;
- an extension popup and extension tab APIs;
- media and video playback on a real site, printing, translation;
- the Windows and Linux builds open pages, menus and dialogs over pages;
- the Android app opens pages, plays a video, runs an extension and downloads a file.

## Roll back

- The engine: `git revert` the update's commits, rebuild at the old `Chromium/VERSION` (`fetch` moves the checkouts
  back), `pull`.
- An update you abandon: `script/chromium_watch.sh done --result abandoned --note "<why>"`.
