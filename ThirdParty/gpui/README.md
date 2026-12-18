# GPUI

Zed's UI framework, vendored for the GPUI desktop shell (`Desktop/`, [docs/gpui-shell.md](../../docs/gpui-shell.md)).
Apache-2.0, copyright Zed Industries; each crate keeps its `LICENSE-APACHE`.

- `GPUI_COMMIT`: the commit of GPUI's repository (`github.com/zed-industries/gpui`) the crates come from.
- `patches/`: OpenArc's changes, applied in name order on top. Each starts with what it is for.
- `script/gpui_vendor.sh` vendors the commit and applies the patches; `--pristine` leaves them out, `--check` says
  which of them apply to a commit (`GPUI_REV=<commit>`) without changing anything, and `--diff` prints the tree's
  changes against the pristine crates.

The crates are the ones `gpui` and `gpui_platform` need on every platform, with their manifests as `cargo vendor`
writes them (GPUI's workspace settings filled in). Their examples, tests and benchmarks stay upstream. Their own git
dependencies stay git dependencies at GPUI's revisions.

The tree must always be what `script/gpui_vendor.sh` writes: a change to a crate goes into a patch, in the same
commit. `script/gpui_port.py` turns the patches into commits of a scratch repository and back, to change one or to
move them all to a newer GPUI.

A newer GPUI is the one Zed's newest stable release builds with. The Mac's automation watches for it, vendors it
and opens an agent thread that ports the patches and the shell with the `gpui-update` skill:
[docs/gpui-updates.md](../../docs/gpui-updates.md).
