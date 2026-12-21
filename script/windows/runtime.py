"""Stage the app-local MSVC runtime, or verify the complete Windows payload before signing."""
from argparse import ArgumentParser
from pathlib import Path
import re
import shutil
import struct
from xml.etree import ElementTree


def runtime_files(layout, arch):
    # The shell loads in two different processes. DLL lookup starts beside each executable.
    runtime = ["vcruntime140.dll"]
    if arch == "x64":
        runtime.append("vcruntime140_1.dll")
    for folder in (layout, layout / "chrome-engine"):
        if folder == layout or (folder / "chrome.exe").is_file():
            for name in runtime:
                yield folder / name
    ladybird = layout / "ladybird/bin"
    if (ladybird / "openarc-ladybird.exe").is_file():
        for name in (*runtime, "msvcp140.dll"):
            yield ladybird / name


def verify(path, arch):
    if not path.is_file():
        raise SystemExit(f"error: missing {path} in the {arch} layout")
    with path.open("rb") as file:
        dos = file.read(64)
        if not dos.startswith(b"MZ") or len(dos) < 64:
            raise SystemExit(f"error: invalid DOS header in {path}")
        file.seek(struct.unpack_from("<I", dos, 60)[0])
        pe = file.read(24 + 240)  # COFF header and the PE32+ optional header
    if (len(pe) < 264 or not pe.startswith(b"PE\0\0") or pe[24:26] != b"\x0b\x02"
            or struct.unpack_from("<H", pe, 20)[0] != 240):
        raise SystemExit(f"error: invalid PE32+ header in {path}")
    actual = struct.unpack_from("<H", pe, 4)[0]
    if actual != {"x64": 0x8664, "arm64": 0xaa64}[arch]:
        raise SystemExit(f"error: {path} has machine 0x{actual:04x}, expected {arch}")


def verify_engine_resources(engine):
    def required(name):
        path = engine / name
        if not path.is_file() or not path.stat().st_size:
            raise SystemExit(f"error: missing or empty {path}")
        return path

    marker = required(".chromium-version")
    version = marker.read_text(encoding="ascii").strip()
    if not re.fullmatch(r"[0-9]+(?:[.][0-9]+){3}", version):
        raise SystemExit(f"error: invalid Chromium version in {marker}")
    manifest = required(f"{version}.manifest")
    try:
        identity = ElementTree.parse(manifest).find("{urn:schemas-microsoft-com:asm.v1}assemblyIdentity")
    except ElementTree.ParseError as error:
        raise SystemExit(f"error: malformed {manifest}: {error}") from error
    if identity is None or identity.get("name") != version or identity.get("version") != version:
        raise SystemExit(f"error: expected assembly {version} in {manifest}")
    for name in ("icudtl.dat", "resources.pak", "chrome_100_percent.pak", "chrome_200_percent.pak",
                 "locales/en-US.pak", "snapshot_blob.bin"):
        required(name)


def main():
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=["stage", "verify"])
    parser.add_argument("arch", choices=["x64", "arm64"])
    parser.add_argument("layout", type=Path)
    args = parser.parse_args()
    layout, arch = args.layout, args.arch
    files = list(runtime_files(layout, arch))
    if args.action == "stage":
        # Use the same single toolset as win_package_toolchain.py. The ARM64 directory also
        # contains x64 compatibility binaries, so never copy it wholesale.
        root = Path.home() / "chrome-engine-tools/win-toolchain/msvc/VC/Redist/MSVC"
        dirs = list(root.glob(f"14.*.*/{arch}/Microsoft.VC*.CRT"))
        if len(dirs) != 1:
            raise SystemExit(f"error: expected one {arch} MSVC runtime under {root}, found {len(dirs)}")
        for name in sorted({path.name for path in files}):
            verify(dirs[0] / name, arch)
        for path in files:
            shutil.copyfile(dirs[0] / path.name, path)
    else:
        verify_engine_resources(layout / "chrome-engine")
        files.extend(layout / name for name in (
            "openarc.exe", "openarc-plugin-host.exe", "chrome-engine/chrome.exe", "chrome-engine/chrome.dll",
            "chrome-engine/chrome_elf.dll", "chrome-engine/chrome_renderer.dll",
            "chrome-engine/openarc_chrome_shell.dll"))
        ladybird = layout / "ladybird/bin/openarc-ladybird.exe"
        if ladybird.exists():
            files.append(ladybird)
    for path in files:
        verify(path, arch)


if __name__ == "__main__":
    main()
