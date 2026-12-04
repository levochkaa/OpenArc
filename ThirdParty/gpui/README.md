# GPUI

Zed's UI framework, vendored for the GPUI desktop shell (`Desktop/`, [docs/gpui-shell.md](../../docs/gpui-shell.md)).
Apache-2.0, copyright Zed Industries; each crate keeps its `LICENSE-APACHE`.

- `ZED_COMMIT`: the Zed commit the crates come from.
- `patches/`: OpenArc's changes, applied in name order on top.
- `script/gpui_vendor.sh` vendors the commit and applies the patches; `--pristine` leaves them out and `--diff`
  prints the tree's changes against the pristine crates, to write a patch after editing them here.

The crates are the ones `gpui` and `gpui_platform` need on every platform, with their manifests as `cargo vendor`
writes them (Zed's workspace settings filled in). Their examples, tests and benchmarks stay upstream. Their own git
dependencies (wgpu, font-kit, scap, oo7) stay git dependencies at Zed's revisions.

To move to a newer Zed: `ZED_REV=<commit> script/gpui_vendor.sh`, then build the shell and fix any patch that no
longer applies (`--pristine`, edit, `--diff > patches/<name>.patch`).
