# Ladybird update

The engine part of the `engine-update` skill ([SKILL.md](SKILL.md)) for Ladybird.

The Mac's weekly run (`docs/weekly-updates.md`, `docs/ladybird-updates.md`) saw a Ladybird release newer than `main`'s `Ladybird/engine/LADYBIRD_COMMIT` and opened this thread. Nothing is built yet: you build it, for the Mac, Linux and Windows.

Also read `docs/ladybird-engine.md` (the layer, the patches, Building).

- Each system's Ladybird builds on its own machine: the Mac's here, at low priority (`OPENARC_LADYBIRD_JOBS`, half the cores by default), Linux's on the build host and Windows's on the laptop (step 4). The laptop is also the build host's machine, so run those two one after the other.
- The build root `~/ladybird-engine` (`OPENARC_LADYBIRD_ROOT`) is shared by every checkout: `fetch` checks out the commit of the checkout that runs it. Another checkout's `fetch` moves it back; check `./script/ladybird_engine.sh status` before each build.
- Edit the layer in this worktree (`Ladybird/engine/...`), never in `~/ladybird-engine/ladybird/UI/OpenArc`: `apply.sh` overwrites that copy on every build.
- A build takes long (a vcpkg port change rebuilds that port; a LibWeb change rebuilds much of Ladybird). Run it in the background with a log and wait in the turn:
  `./script/ladybird_engine.sh build > ~/ladybird-engine/update-build.log 2>&1` with `run_in_background`, then `t3_background_wait`.

## 1. Read the status

```bash
script/ladybird_watch.py status          # base -> tag, commit, this thread
```

Note the old tag or commit (`base`), the new `tag` and `commit`, and read the release notes (`https://github.com/LadybirdBrowser/ladybird/releases/tag/<tag>`).

## 2. Move the pin

```bash
printf '%s\n' <commit> > Ladybird/engine/LADYBIRD_COMMIT
./script/ladybird_engine.sh fetch
```

Before building, read what changed upstream where the layer depends on it, so you know what to port:

```bash
LB=~/ladybird-engine/ladybird
git -C $LB log --oneline <old>..<new> -- Libraries/LibWebView Services/Hub UI/Qt Libraries/LibCore/EventLoop* vcpkg.json Meta/CMake
git -C $LB diff <old>..<new> -- Libraries/LibWebView/ViewImplementation.h Libraries/LibWebView/Application.h
# upstream changes to the files OpenArc's patches touch
git -C $LB diff --stat <old>..<new> -- $(sed -n 's|^+++ b/||p' Ladybird/engine/patches/*.patch | sort -u)
```

## 3. Build and port

```bash
./script/ladybird_engine.sh build        # apply.sh, then vcpkg, the layer and Ladybird's helpers; incremental
```

Fix each failure in this worktree and build again:

| Failure | What to do |
| --- | --- |
| `apply.sh: <patch> doesn't apply` | Upstream changed the code the patch touches. In `~/ladybird-engine/ladybird`, `git checkout --` the patch's files, make OpenArc's change again by hand on the new code, then `git diff -- <files> > <worktree>/Ladybird/engine/patches/<patch>`. When upstream now does what the patch did (for `window-print.patch`: `window.print()` reaches the UI), drop the patch and its line in `patches/series`. |
| A compile error in `Ladybird/engine/openarc` or `appkit` | Port to the new API. Ladybird's Hub (`Services/Hub`) shows what the application and a view must do; its Qt UI (`UI/Qt`) how the macOS parts work. Keep the event loop's rule: a notifier stays alive until its activation returns. |
| A helper added, renamed or removed | `Ladybird/engine/CMakeLists.txt` (the helpers and their entitlements in `helpers.tsv`), and the helper list in `docs/ladybird-engine.md`. |
| A vcpkg port fails | Read `Build/release/vcpkg-manifest-install.log` and the port's logs it names; a missing Homebrew tool goes in `docs/ladybird-engine.md` with the install command. |

A change to the contract (`Sources/Browser/LadybirdEngine/BrowserLadybirdEngine.h`) needs the app side in the same change. Then package and bring the framework to this worktree only:

```bash
./script/ladybird_engine.sh package
OPENARC_LADYBIRD_ENGINE_EXPORT="$PWD/ThirdParty/ladybird-engine/export" ./script/ladybird_engine.sh pull
```

The app build stages this worktree's `ThirdParty/ladybird-engine/export` before the main checkout's (`script/stage_engines.sh`), so other checkouts keep the old engine until the handover.

## 4. Linux and Windows

Their `full` and `ladybird` editions carry Ladybird too, built from the same `LADYBIRD_COMMIT` with a host of their own (`Ladybird/engine/linux`, `Ladybird/engine/windows`; `docs/ladybird-engine.md`, Linux and Windows). The release scripts pack whatever these builds left on the machines, so skipping this ships the old Ladybird under the new version.

```bash
for step in fetch build package; do ./script/ladybird_linux.sh $step; done
for step in fetch build package; do ./script/ladybird_windows.sh $step; done
./script/ladybird_linux.sh status        # dist and wanted: the same commit
./script/ladybird_windows.sh status
```

Now go back to SKILL.md step 2.

## Smoke tests (SKILL.md step 3)

```bash
script/smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app --engine ladybird
script/smoke_test.sh .build/xcode/Build/Products/Debug/OpenArc.app              # the Chrome engine still runs
```

On Linux and Windows: `script/gpui_shell.sh linux-build` and `windows-build`, then the `ladybird-*` steps of `script/gpui_shell/linux_check.py` and `windows_check.py` (`docs/gpui-shell.md`).

Then check Ladybird live in an isolated copy on `--openarc-engine=ladybird` (`docs/smoke-test.md`, driven in the background through cua-driver): a few real sites (a news page, a web app with a sign-in form, a video), typing and scrolling, a download, File › Print. Take a screenshot of each with the window in front (a covered window draws nothing). Note what looks worse than on the old release.

## Version text (SKILL.md step 4)

The release and short commit in `Sources/Browser/Resources/Credits.html` (the Ladybird section), and the release in `docs/ladybird-engine.md` (the pinned release under "Ladybird's code" and the first line of "Not on Ladybird"). Ladybird's license: `git -C ~/ladybird-engine/ladybird diff <old>..<new> -- LICENSE`; the vcpkg libraries' licenses come with the framework (`Resources/Licenses`).

## Handover and hold (SKILL.md step 6)

Make this worktree's framework the shared one and keep the old one for a rollback:

```bash
OLD="$MAIN/ThirdParty/ladybird-engine/export"
mv "$OLD" "$MAIN/ThirdParty/ladybird-engine/export-<old tag>"
mv ThirdParty/ladybird-engine/export "$OLD"
```

This worktree then builds against the shared one again. Release the watcher's hold so a newer release can start: `script/ladybird_watch.py done --result released --note "<release tag>"`.

## Checks for the owner (SKILL.md step 7)

- the sites that broke or looked wrong on the old release, and the ones the release notes say it fixes;
- a sign-in form: saving the password, then filling it;
- a site's notification prompt, then macOS's own prompt, and a delivered notification; a microphone or location prompt;
- a download into the Downloads list, and File › Print;
- VoiceOver reading a page;
- Developer Tools connected from Firefox.

## Roll back

- Shared engine: in the main checkout, move `ThirdParty/ladybird-engine/export-<old tag>` back to `export`.
- Linux and Windows: with the old `LADYBIRD_COMMIT` checked out, run step 4 again; the builds are incremental.
- An update you abandon: `script/ladybird_watch.py done --result abandoned --note "<why>"`. The next release starts a new update; `script/ladybird_watch.py retry` allows this one again.
