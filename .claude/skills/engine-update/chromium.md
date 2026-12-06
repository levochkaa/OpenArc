# Chromium update

The engine part of the `engine-update` skill ([SKILL.md](SKILL.md)) for CEF/Chromium.

The automation (`docs/chromium-updates.md`) found a new stable CEF, started its pipeline on the Linux build host and, as soon as it started, opened this thread. Resolve conflicts while the host builds and fix every pipeline or build failure.

The Mac's `mac-tick` sends the pipeline's milestones to this thread as `[chromium-watch]` messages: the conflicts the merge left, a failure, the end of the build. Between them, wait in the turn on the host status (a background `until` loop on `script/chromium_watch.sh status`) instead of polling by hand; a message arrives even when your turn has ended.

Also read `docs/cef-build.md`. Never run `fetch` or `all` with `script/cef_remote_build.sh`: the host tree is already at the new base, and `fetch` would move it. Never build CEF on the Mac.

## 1. Read the status

```bash
script/chromium_watch.sh status          # --json for every field
script/chromium_watch.sh log             # end of the host log
```

- `result: running`: the pipeline still runs (`phase` says where). Once `phase` is past `merge`, `merge` and `conflicts` are filled: do step 2 now, while the host builds.
- `result: failed`: read the log (`LINES_SHOWN=200 script/chromium_watch.sh log`; `failed_phase` and `error` in `--json`). Fix the cause in `script/cef_cross` (a network retry in `cef_cross.sh`, a cross-build fix in `crossfix.py`, a changed CEF flag); a compile error in an override is fixed in the override. Commit it on a branch of its own, land it on `main` (SKILL.md step 6 says how), push the tools with `script/chromium_watch.sh sync`, then `script/chromium_watch.sh retry` and `script/chromium_watch.sh check` to start the run again now, and keep going in this thread. A failed run holds newer versions until `retry` or `done`.
- `result: built`: every override merged cleanly; go to step 2 and only review.
- `result: conflicts`: the build used the upstream file for each path in `conflicts`, so those OpenArc changes are missing from it until you rebuild.

Note `base` (the old version), `cef_version`, `chromium_tag`, `work_dir` and `merge` (one state per override).

## 2. Merge the overrides

```bash
script/chromium_watch.sh merged          # the host's merged set into Chromium/chromium_src
git diff --stat -- Chromium/chromium_src
```

Every file in `Chromium/chromium_src` is a full copy of an upstream file (Chromium with CEF's patches, or CEF itself) with OpenArc's changes, except OpenArc's own files that were never upstream (`third_party/blink/renderer/platform/graphics/openarc_boost_colors.*`); `cef/patch/patches/*.patch` are CEF's own patches with OpenArc's changes folded in. The host merged each override three ways: `old-upstream` (the file at the old base), `openarc` (the override), `new-upstream` (the file at the new base). On the host, `<work_dir>/base/<path>` and `<work_dir>/theirs/<path>` hold the two upstream files; `ssh wsl cat <work_dir>/base/<path>` or `rsync` them here to diff.

For each override, by its `merge` state:

| State | What to do |
| --- | --- |
| `openarc-own` | OpenArc's own file, carried over as is. Check that the code it calls still exists in the new tree. |
| `upstream-unchanged`, `same-as-upstream`, `merged` | Read `git diff` of the file anyway. A clean text merge can still be wrong where upstream changed the code around an OpenArc change. |
| `conflict` | Resolve the diff3 markers. |
| `removed-upstream`, `no-base` | Upstream moved or deleted the file: find where the code went in the new tree (`ssh wsl 'cd ~/cef-mac/chromium/src && git grep -n <symbol>'`), move the override there and delete the old one. |
| `patch-does-not-apply` | The merged CEF patch does not apply; see "CEF patch overrides" below. |

Before resolving a file, learn what OpenArc changed and why:

```bash
diff -u <(ssh wsl cat <work_dir>/base/<path>) <(git show main:Chromium/chromium_src/<path>)  # OpenArc's changes
git log --follow --format='%h %s' -- Chromium/chromium_src/<path>                          # their intent
git log --follow -p -- Chromium/chromium_src/<path>                                        # details
```

Then apply each OpenArc change to the new upstream code. No conflict markers may remain: `grep -rlE '^(<<<<<<<|=======|>>>>>>>)( |$)' Chromium/chromium_src` prints nothing.

### CEF patch overrides

A changed `cef/patch/patches/<name>.patch` takes effect only through `prepare`. Rebuild it from the tree instead of editing hunks: with the other overrides in place on the host, edit the files the patch covers in `~/cef-mac/chromium/src`, then `ssh wsl 'cd ~/cef-mac/chromium/src/cef && python3 tools/patch_updater.py --resave --patch <name>'` and copy `~/cef-mac/chromium/src/cef/patch/patches/<name>.patch` back into the override.

## 3. Rebuild on the host

Needed when step 2 changed any file the build did not use: every resolved conflict, every edited clean merge.

```bash
WAIT=1 ./script/cef_remote_build.sh prepare    # only when cef/patch changed
WAIT=1 ./script/cef_remote_build.sh build      # pushes Chromium/chromium_src, incremental, minutes
WAIT=1 ./script/cef_remote_build.sh package
```

A compile error in an override: fix the override here and run `build` again. `build` refuses to start while the host's tmux session runs; `./script/cef_remote_build.sh status` shows what runs.

## 4. Bring the export to this worktree

```bash
./script/cef_remote_build.sh pull              # ThirdParty/cef/export-<version> in the main checkout
./script/cef_remote_build.sh use <version>     # only this worktree builds against it
./script/cef_remote_build.sh exports
```

`<version>` is the CEF version number, such as `156.0.33`.

## 5. API changes and the Chrome engine

```bash
diff -ru "$(git rev-parse --path-format=absolute --git-common-dir)/../ThirdParty/cef/export/include" ThirdParty/cef/export/include | less
```

Fix OpenArc's code (`Sources/`, the CEF bridge) for every API change; SKILL.md step 2 builds and tests.

The Chrome engine (`docs/chrome-engine.md`) must move with CEF: the app build leaves out an engine whose Chromium differs from CEF's. Rebuild it from the new base on the build host once CEF's `fetch` is done; the first build of a base takes about 80 minutes, so start it early and fix the layer's API errors as they come:

```bash
# copies the new checkout, applies Chromium/engine, builds, packages; CHROMIUM_TAG
# until step 4's `use`, as the engine otherwise builds the export's Chromium
CHROMIUM_TAG=<chromium tag> WAIT=1 ./script/chrome_engine.sh all
./script/chrome_engine.sh pull          # after `use`: into this worktree, next to its export
```

Now go back to SKILL.md step 2.

## Smoke tests (SKILL.md step 3)

```bash
script/cef_smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app
script/cef_smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app --fresh-identity
script/cef_smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app --engine chrome
```

## Version text (SKILL.md step 4)

The CEF and Chromium versions in `docs/cef-build.md` (the base line and the "Moving the base" example), `AGENTS.md` (the baseline rule), `Chromium/README.md`, `script/chromium_source.sh` (`FALLBACK_CEF_CHECKOUT`, `FALLBACK_CHROMIUM_CHECKOUT` and its help text) and the CEF version in `Sources/Browser/Resources/Credits.html`. Refresh the CEF license text in `Credits.html` if the new export's `CREDITS.html` changed it.

## Handover and hold (SKILL.md step 6)

Point this worktree back at the shared export (`ln -sfn "$MAIN/ThirdParty/cef/export" ThirdParty/cef/export`), then make the new export the shared one: `"$MAIN/script/cef_remote_build.sh" install <version>` (the old export stays as `export-<old version>`). `chrome_engine.sh pull` put the new engine in this worktree's `ThirdParty/chrome-engine/export`, since its CEF was not the shared one; move it to `$MAIN/ThirdParty/chrome-engine/export` in place of the old engine.

Release the watcher's hold so a newer version can start: `script/chromium_watch.sh done --result released --note "<tag>"`.

## Checks for the owner (SKILL.md step 7)

- passkeys sign in with Touch ID (only a Developer ID build has the keychain group);
- a site's notification prompt, then macOS's own prompt, and a delivered notification;
- screen sharing from a site with a real permission decision;
- an extension popup and extension tab APIs (the `chrome/browser/extensions` overrides);
- media and video playback on a real site, printing, translation.

## Roll back

- Shared export: `./script/cef_remote_build.sh install <old version>` in the main checkout swaps back; `exports` lists what is kept.
- An update you abandon: `script/chromium_watch.sh done --result abandoned --note "<why>"`.
