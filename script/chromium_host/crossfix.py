#!/usr/bin/env python3
"""Local edits so a mac (arm64 and x86_64) or win (x64 and arm64) Chrome engine tree
generates and builds on a Linux x64 host.

Usage: crossfix.py CHROMIUM_SRC [TARGET]

TARGET is mac, linux, win or win-arm64 (default mac); some edits are for one target.

Idempotent; engine_build.sh runs it before gn gen. These edits only make the
cross build possible; they are not OpenArc changes, so they stay out of
Chromium/chromium_src and Chromium/engine.
"""

import pathlib
import sys

src = pathlib.Path(sys.argv[1])
target = sys.argv[2] if len(sys.argv) > 2 else "mac"


def edit(relative, old, new, marker, count=1, needed_while=None):
    path = src / relative
    if not path.exists():
        print(f"{relative}: not in this tree")
        return
    text = path.read_text()
    if marker in text:
        print(f"{relative}: already fixed")
        return
    if needed_while is not None and needed_while not in text:
        print(f"{relative}: fixed upstream")
        return
    found = text.count(old)
    if found < count:
        raise SystemExit(f"error: {relative}: expected text not found")
    path.write_text(text.replace(old, new))
    print(f"{relative}: fixed {found}")


# A cross build ships snapshot_blob.bin instead of the V8 context snapshot,
# which needs a target binary to run on the host. Bundle data listing it needs a
# public dep on the action that makes it.
snapshot = 'sources += [ "$root_out_dir/snapshot_blob.bin" ]'
for relative in ["chrome/BUILD.gn", "content/shell/BUILD.gn"]:
    edit(
        relative,
        snapshot,
        snapshot + '\n        public_deps += [ "//v8:run_mksnapshot_default" ]',
        "//v8:run_mksnapshot_default",
    )

if target == "win-arm64":
    # Windows on a Windows host can use its host snapshot toolchain. The Linux x64
    # host toolchain emits x64 builtins even with --target_arch=arm64. Use V8's
    # Linux arm64 simulator toolchain and match the Windows target's return PCs.
    edit(
        "v8/gni/snapshot_toolchain.gni",
        'if (is_win && v8_current_cpu == "arm64")',
        'if (is_win && host_os == "win" && v8_current_cpu == "arm64")',
        'is_win && host_os == "win" && v8_current_cpu == "arm64"',
    )
    edit(
        "build/config/arm.gni",
        'if ((is_android || is_linux) && target_cpu == "arm64")',
        'if ((is_android || (is_linux && target_os != "win")) && target_cpu == "arm64")',
        'is_linux && target_os != "win"',
    )

# A native Mac build names its context snapshot per architecture
# (v8_context_snapshot.arm64.bin, v8_context_snapshot.x86_64.bin), so the arm64
# and x86_64 frameworks merge into one universal framework. The cross build's
# snapshot_blob.bin gets the same treatment: the framework bundles it as
# snapshot_blob.<arch>.bin, and gin loads the one of its own architecture.
if target == "mac":
    # mksnapshot runs on Linux but emits arm64 builtins for macOS. Using Linux's PAC
    # convention here leaves signed return PCs in frames that the Mac V8 stack walker
    # reads as ordinary addresses. Match the Mac toolchain without changing the target.
    edit(
        "build/config/arm.gni",
        'if ((is_android || is_linux) && target_cpu == "arm64")',
        'if ((is_android || (is_linux && target_os != "mac")) && target_cpu == "arm64")',
        'is_linux && target_os != "mac"',
    )
    edit(
        "gin/v8_initializer.cc",
        'const char kSnapshotFileName[] = "snapshot_blob.bin";',
        """#if BUILDFLAG(IS_MAC) && defined(ARCH_CPU_ARM64)
const char kSnapshotFileName[] = "snapshot_blob.arm64.bin";
#elif BUILDFLAG(IS_MAC) && defined(ARCH_CPU_X86_64)
const char kSnapshotFileName[] = "snapshot_blob.x86_64.bin";
#else
const char kSnapshotFileName[] = "snapshot_blob.bin";
#endif""",
        "snapshot_blob.x86_64.bin",
    )
    edit(
        "chrome/BUILD.gn",
        """      if (!use_v8_context_snapshot || include_both_v8_snapshots) {
        sources += [ "$root_out_dir/snapshot_blob.bin" ]""",
        """      if (!use_v8_context_snapshot || include_both_v8_snapshots) {
        public_deps += [ ":chrome_framework_snapshot_blob" ]""",
        ":chrome_framework_snapshot_blob",
    )
    edit(
        "chrome/BUILD.gn",
        """  bundle_data("chrome_framework_resources") {""",
        """  bundle_data("chrome_framework_snapshot_blob") {
    sources = [ "$root_out_dir/snapshot_blob.bin" ]
    if (current_cpu == "x64") {
      outputs = [ "{{bundle_resources_dir}}/snapshot_blob.x86_64.bin" ]
    } else {
      outputs = [ "{{bundle_resources_dir}}/snapshot_blob.${current_cpu}.bin" ]
    }
    public_deps = [ "//v8:run_mksnapshot_default" ]
  }

  bundle_data("chrome_framework_resources") {""",
        'bundle_data("chrome_framework_snapshot_blob")',
    )
