# Building the Chrome engine

OpenArc's only Chromium engine is Chrome's own code with OpenArc's layer ([chrome-engine.md](chrome-engine.md)):
`OpenArc Framework.framework` for the Mac app, and Chrome's executable with the embedding layer for the GPUI shell on
Windows and Linux ([gpui-shell.md](gpui-shell.md)). All three build from a plain Chromium checkout at a Chrome stable
tag, with no CEF release to wait for, so a new stable builds the day it ships ([chromium-updates.md](chromium-updates.md)).

`Chromium/VERSION` holds the tag every target builds (160.0.8195.45 now). The app needs no Chromium checkout on the
Mac: it stages the pulled framework from `ThirdParty/chrome-engine/export`.

## The Linux build host

The engines build on a Linux x64 machine (`OPENARC_BUILD_HOST`, default `wsl`): Linux natively, macOS arm64 and
x86_64 and Windows x64 cross-compiled. A build there does not load the Mac. `script/chrome_engine.sh` drives it over
ssh; `OPENARC_CHROME_ENGINE_TARGET` picks `mac` (the default, arm64), `mac-x64` (Intel Macs), `linux` or `win`. The
host side is `script/chromium_host/engine_build.sh`.

| Step | Command | Notes |
| --- | --- | --- |
| SDK | `./script/chrome_engine.sh xcode` | Copies the macOS 26.5 SDK of Xcode 26.6 to the host's hermetic Xcode. Once per Xcode; mac only. |
| Sources | `./script/chrome_engine.sh fetch` | Syncs the target's checkout to `Chromium/VERSION` with gclient: about an hour the first time, minutes for a new tag. A checkout already at the tag is left alone (`FORCE_FETCH=1` syncs it again). |
| Toolchain | `OPENARC_CHROME_ENGINE_TARGET=win ./script/chrome_engine.sh win-toolchain` | Downloads Visual Studio's C++ tools and the Windows SDK and packs them for depot_tools. `fetch` runs it when Chromium asks for a toolchain the host has not packed. |
| Configure | `./script/chrome_engine.sh prepare` | Cross-build fixes, OpenArc's layer (`Chromium/engine/apply.sh`), `gn gen`. |
| Build | `./script/chrome_engine.sh build` | Applies the layer again and builds `chrome_framework` (mac) or `chrome` (linux, win; linux also `chrome_sandbox`). Incremental. |
| Package | `./script/chrome_engine.sh package` | The engine in the host's `artifacts/dist`, with `.chromium-version` and Chrome's credits page `about_credits.html`. |
| Copy | `./script/chrome_engine.sh pull` | mac: rsyncs the framework, `.chromium-version` and `about_credits.html` to this checkout's `ThirdParty/chrome-engine/export` (`OPENARC_CHROME_ENGINE_EXPORT` elsewhere) and strips local symbols with Xcode 26.6's `strip -x`. Refuses an engine of another Chromium than `Chromium/VERSION`. When the host's `mac-x64` package is of the same Chromium and layer, merges it in: the export is then universal ([Universal framework](#universal-framework)). |

`gen`, `prepare`, and `build` read the host's optional [Safe Browsing key](chrome-engine.md#safe-browsing). An
incremental build picks up key changes or removal without resetting other GN options.
Run `python3 script/chromium_host/test_engine_build.py` to check the setup with dummy tools and test data.

`all` runs prepare, build and package. Remote steps run in a tmux session on the host (`openarc-chrome-engine`,
`-mac-x64`, `-linux`, `-win`), so a dropped connection does not stop them: `status` shows the end of the log, `wait` waits for the
step, `WAIT=1` makes the step itself wait. They refuse to start while the update pipeline runs
(`openarc-chromium-update`). Builds run at idle CPU and disk priority; `NINJA_JOBS` caps the jobs so the host stays
usable.
Linux and Windows share one checkout. Both macOS targets share another. Hold the checkout lock for each step, including compilation, because a concurrent update can replace the source files.

After a change to the layer, a patch or an override:

```sh
WAIT=1 ./script/chrome_engine.sh build
WAIT=1 ./script/chrome_engine.sh package
./script/chrome_engine.sh pull
./build.sh build                      # stages the framework from ThirdParty/chrome-engine/export and signs it
OPENARC_CHROME_ENGINE_TARGET=linux WAIT=1 ./script/chrome_engine.sh all   # then script/gpui_shell.sh linux-build
OPENARC_CHROME_ENGINE_TARGET=win WAIT=1 ./script/chrome_engine.sh all     # then script/gpui_shell.sh windows-build
OPENARC_CHROME_ENGINE_TARGET=win-arm64 WAIT=1 ./script/chrome_engine.sh all   # Windows on ARM
```

The Linux and Windows engines stay on the host (`~/chrome-engine-linux/artifacts/dist`,
`~/chrome-engine-win/artifacts/dist`, `~/chrome-engine-win-arm64/artifacts/dist`), where `script/gpui_shell.sh linux-build` and `windows-build` and the release
scripts take them.

On the WSL host (24 threads, 52 GB) a first build of a tag takes about 80 minutes per target; a layer rebuild with
the ThinLTO link takes minutes, packaging about a minute, and `pull` seconds over the LAN.

### Moving the version by hand

The automation moves `Chromium/VERSION` for each new stable ([chromium-updates.md](chromium-updates.md)). By hand:
three-way merge the overrides and rebase the patches with the watcher's merge, then fetch and build every target.

```sh
./script/chrome_engine.sh push    # this checkout's Chromium/ to ~/chrome-engine/openarc/repo
script/chromium_watch.sh merge --base 160.0.8195.45 --new <tag> --out /tmp/merge --repo chrome-engine/openarc/repo
# resolve, copy merged/ to Chromium/chromium_src and patches/ to Chromium/engine/patches, write <tag> to Chromium/VERSION
for target in mac linux; do OPENARC_CHROME_ENGINE_TARGET=$target WAIT=1 ./script/chrome_engine.sh fetch; done
```

Then `all` for each target and `pull`. Each file in `Chromium/chromium_src` is a full copy of the Chromium file at the
tag of `Chromium/VERSION` with OpenArc's changes, so the merge diffs the old tag's file against the override and
applies the difference to the new tag's file. The engine's credits page comes from the build; the app's
`Credits.html` names the Chromium version.

## Host layout

| Path | What |
| --- | --- |
| `~/chrome-engine-tools/` (`OPENARC_ENGINE_TOOLS_ROOT`) | `depot_tools/`; `xcode_binaries/` (the hermetic Xcode: the macOS SDK and Xcode's `version.plist`, from `xcode`); `win-toolchain/` (`msvc/`, the packed `zips/`, `env.sh` that maps Chromium's toolchain hash to ours) |
| `~/chrome-engine/` | the mac engine: `chromium/` (gclient checkout, `target_os = ['mac']`, out dir `src/out/OpenArc_arm64`), `openarc/repo/` (`Chromium/`, `script/chromium_host` and the headers `apply.sh` copies, pushed by every step), `artifacts/dist/`, `logs/`. The update automation keeps main's copy in `openarc/main/repo/` and its logs here. |
| `~/chrome-engine-linux/` | the linux engine; its `chromium/` checkout has `target_os = ['linux', 'win']` and serves Windows too (out dir `src/out/OpenArc_x64`) |
| `~/chrome-engine-win/` | the win engine: `chromium` links to the Linux checkout (out dir `src/out/OpenArc_win_x64`) |
| `~/chrome-engine-mac-x64/` | the macOS x86_64 engine: `chromium` links to the mac checkout (out dir `src/out/OpenArc_x64`) |
| `~/chrome-engine-win-arm64/` | the win-arm64 engine (Windows on ARM): `chromium` links to the Linux checkout too (out dir `src/out/OpenArc_win_arm64`), with the same layer and patches as win. |
| `~/chrome-engine-android/` | the Android app's engine ([android-engine.md](android-engine.md)): its own checkout, `target_os = ['android']`, out dir `src/out/OpenArc_android_arm64`; `app-libraries/` holds the app's libraries from the Mac, `artifacts/app/` its APK. |

`src/.openarc-engine-base` records a checkout's tag, `src/.openarc-applied/` the patches and overrides `apply.sh`
put in (a changed patch replaces its previous version; a dropped override gets its upstream file back). `fetch`
reverts OpenArc's changes in every repository of the tree before it moves the tag.

Each checkout with its out dirs takes 60–100 GB. The WSL host's disk is a VHDX on the laptop's C: drive, which only
grows: when C: filled, WSL's disk returned I/O errors and the host stopped. Run `fstrim` after deleting anything big
(`wsl -d Ubuntu-22.04 -u root fstrim -v /`) so new writes reuse the space, and compact the VHDX (shut WSL down, then
`diskpart`'s `compact vdisk`) to give space back to Windows.

## What differs from a native build

- `script/chromium_host/crossfix.py` edits the tree so a Linux host can build the mac and win targets: bundle data
  that lists `snapshot_blob.bin` gets a dependency on the action that makes it. It is not an OpenArc change and stays
  out of `Chromium/`.
- Chromium builds the V8 context snapshot only on a macOS host, since it runs a target binary. The cross-built
  framework ships V8's startup snapshot instead, named per architecture as a native build names its context snapshot
  (`snapshot_blob.arm64.bin`, `snapshot_blob.x86_64.bin`; `crossfix.py` edits `gin/v8_initializer.cc` and the
  framework's bundle data, mac only), so the two architectures' frameworks merge into one.
- For macOS arm64 the Linux host runs `mksnapshot` to generate code for the Mac. Its return address format
  must match the target V8 stack walker. A mismatch crashed renderer processes on macOS 13.7.4 during a local
  page load. `crossfix.py` keeps the Linux host convention out of that generator. Build and package compare
  `V8_ENABLE_CONTROL_FLOW_INTEGRITY` in the two generated Ninja files. After a cross-build change run
  `prepare`, `build` and `package` for both Mac architectures, then use `OPENARC_CHROME_ENGINE_ARCHS=universal`
  with `pull`. Verify a local page with JavaScript on Ventura as well as the current Mac.
- Windows arm64 needs an arm64 V8 startup snapshot even though the Linux build host runs an
  x86_64 generator. In `snapshot_toolchain.gni`, keep the native Windows shortcut specific to Windows
  hosts. The Linux cross-build must invoke `clang_x64_v8_arm64/mksnapshot`. Its return PC convention
  must match Windows. Both build and package check the generated Ninja rules. A snapshot identical
  to the x64 one crashed arm64 renderers in V8 read-only heap setup before the first page loaded.
- Package `chrome_renderer.dll` alongside `chrome.dll` on **both** Windows targets. Test both states of
  `SeparateRendererBinary` on separate profiles. Verify the loaded module in the renderer, reload a
  local script that draws on a canvas, close the browser and check the restored page on the next run.
  A working browser process alone does not exercise renderer startup.
- The GN arguments are a shipped Chrome's (official, PGO, ThinLTO, Chrome's codecs, Widevine, no DCHECKs, no field
  trial testing config), with `target_os="mac" use_system_xcode=false` against the hermetic SDK.
- Windows cross-builds with Visual Studio's C++ tools and the Windows SDK that `script/chromium_host/win_toolchain.sh`
  downloads from Microsoft and packs for depot_tools (the owner accepted Microsoft's licence for it; Ardia's recipe,
  Apache-2.0). Chromium's toolchain is read through its case-insensitive `ciopfs` mount, which needs `libfuse2` and
  `/dev/fuse` on the host; a reboot unmounts it and the next step mounts it again. chrome.exe carries its side-by-side
  `<version>.manifest`. The same toolchain carries the arm64 libraries (`vsdownload.py --architecture x64 x86 arm64`),
  so win-arm64 (`target_cpu="arm64"`) needs nothing more; Chromium's `win-arm64` PGO profile comes with the
  checkout's hooks.
- Only Release is built.

## Universal framework

A Mac Release build is universal, and the release cuts it into an Apple silicon and an Intel app
([releasing.md](releasing.md#architectures)), so its engine is universal too. The two architectures
build separately on the host, in the mac checkout's two out dirs:

```sh
WAIT=1 ./script/chrome_engine.sh all                                      # arm64, out/OpenArc_arm64
OPENARC_CHROME_ENGINE_TARGET=mac-x64 NINJA_JOBS=16 WAIT=1 ./script/chrome_engine.sh all   # x86_64, out/OpenArc_x64
./script/chrome_engine.sh pull
```

Each build writes a hash of what its layer was built from (`Chromium/`, the headers `apply.sh` copies and
`crossfix.py`) beside its package as `.openarc-layer`. `pull` takes the arm64 package and, when the `mac-x64` one is of
the same Chromium and the same layer, merges them with `script/universal_merge.py`: every Mach-O file present in both
is joined with `lipo` (16 KB segment alignment for both slices, as Chrome's own universal build), every other file must
be the same in both, and a file in only one (the per-architecture snapshot) is copied. Otherwise `pull` exports arm64
only and says why. `OPENARC_CHROME_ENGINE_ARCHS=universal` makes a missing or mismatched x86_64 package an error (a
release), `=arm64` skips it.

Two packages from the same Chromium version can expose different page APIs. The Mac build checks each architecture
for `securityLevel`. A warning means the address bar and Site Control Center cannot display the HTTPS verdict with
that build. Rebuild the engine layer on the Linux host and run `./script/chrome_engine.sh pull`, or set
`OPENARC_CHROME_ENGINE_EXPORT` to a current export.

The x86_64 build takes as long as the arm64 one: a full build is a few hours on the host with `NINJA_JOBS=16`, a layer
change minutes plus the ThinLTO link. Its out dir adds about 15 GB.

## A new host

```sh
OPENARC_CHROME_ENGINE_TARGET=mac ./script/chrome_engine.sh xcode
for target in mac linux; do OPENARC_CHROME_ENGINE_TARGET=$target WAIT=1 ./script/chrome_engine.sh fetch; done
for target in mac mac-x64 linux win win-arm64 android; do OPENARC_CHROME_ENGINE_TARGET=$target WAIT=1 ./script/chrome_engine.sh all; done
./script/chrome_engine.sh pull
```

`fetch` clones depot_tools into the tools root. The Windows toolchain needs `msitools` (`msiextract`) on the host.
