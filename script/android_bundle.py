#!/usr/bin/env python3
"""Makes the Android App Bundle for Google Play from the finished APK: android_bundle.py [IN.apk] [OUT.aab]

The engine build ends with an APK (docs/android-engine.md). aapt2 turns its resources and manifest into the form bundles
keep them in, and Google's bundletool packs and checks the bundle. The APKs Play makes of it hold the same code. In the
manifest the store becomes `play`: such an app never speaks of versions on GitHub. It also loses the permissions to install
apps, with which the app updates itself elsewhere: Google Play does not allow that.
OPENARC_ANDROID_UNSIGNED=1 leaves out the signature, which else is that of the release key (script/android_sign.sh).
"""

import hashlib
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tempfile
import urllib.request
import zipfile

ROOT = pathlib.Path(__file__).resolve().parent.parent
BUNDLETOOL = "1.18.3"
BUNDLETOOL_SHA256 = "a099cfa1543f55593bc2ed16a70a7c67fe54b1747bb7301f37fdfd6d91028e29"
STORE = b"com.levochkaa.openarc.store"
INSTALLS = (b"android.permission.REQUEST_INSTALL_PACKAGES", b"android.permission.UPDATE_PACKAGES_WITHOUT_USER_ACTION")

CONFIG = {
    "optimizations": {
        "splitsConfig": {
            "splitDimension": [
                # The app switches its language by itself, so every device gets all of them.
                {"value": "LANGUAGE", "negate": True},
                {"value": "ABI"},
                {"value": "SCREEN_DENSITY"},
            ]
        },
        # Android loads the libraries straight from the APK.
        "uncompressNativeLibraries": {"enabled": True, "alignment": "PAGE_ALIGNMENT_16K"},
        "uncompressDexFiles": {"enabled": True},
    },
}


def newest_build_tools() -> pathlib.Path:
    sdk = os.environ.get("ANDROID_HOME") or next(
        path for path in (pathlib.Path.home() / "Library/Android/sdk", pathlib.Path.home() / "Android/Sdk") if path.is_dir()
    )
    versions = (pathlib.Path(sdk) / "build-tools").iterdir()
    return max(versions, key=lambda path: [int(part) for part in re.findall(r"\d+", path.name)])


def java() -> str:
    if pathlib.Path("/usr/libexec/java_home").exists():
        return subprocess.check_output(["/usr/libexec/java_home", "-v", "21"], text=True).strip() + "/bin/"
    return ""


def bundletool() -> pathlib.Path:
    caches = pathlib.Path.home() / ("Library/Caches" if sys.platform == "darwin" else ".cache")
    jar = caches / "OpenArcBuild/bundletool" / f"bundletool-all-{BUNDLETOOL}.jar"
    if not jar.exists():
        jar.parent.mkdir(parents=True, exist_ok=True)
        url = f"https://github.com/google/bundletool/releases/download/{BUNDLETOOL}/{jar.name}"
        with urllib.request.urlopen(url) as response, open(jar, "wb") as file:
            shutil.copyfileobj(response, file)
    if hashlib.sha256(jar.read_bytes()).hexdigest() != BUNDLETOOL_SHA256:
        jar.unlink()
        sys.exit(f"error: {jar.name} is not the one expected; it is removed")
    return jar


def for_play(manifest: bytes) -> bytes:
    """`site` becomes `play` in the manifest's store entry; the lengths are the same, so the format stays whole."""
    start = manifest.find(STORE)
    value = manifest.find(b"site", start, start + 200)
    if start < 0 or value < 0 or manifest.count(STORE) != 1:
        sys.exit("error: the manifest names no store")
    # The raw value and the compiled one, both of this attribute.
    end = value + 60
    manifest = manifest[:value] + manifest[value:end].replace(b"site", b"play") + manifest[end:]
    return without_installs(manifest)


def varint(data: bytes, at: int) -> tuple[int, int]:
    """The number at `at`, and where it ends."""
    number = shift = 0
    while True:
        number |= (data[at] & 0x7F) << shift
        shift += 7
        at += 1
        if data[at - 1] < 0x80:
            return number, at


def fields(message: bytes):
    """(number, whole field, content) of each field of a protocol buffer; the content only of one that has a length."""
    at = 0
    while at < len(message):
        start = at
        key, at = varint(message, at)
        content = None
        if key & 7 == 0:
            _, at = varint(message, at)
        elif key & 7 == 2:
            length, at = varint(message, at)
            content = message[at:at + length]
            at += length
        else:
            sys.exit("error: the manifest is not in the expected form")
        yield key >> 3, message[start:at], content


def sized(number: int, content: bytes) -> bytes:
    length, out = len(content), bytearray([number << 3 | 2])
    while length >= 0x80:
        out.append(length & 0x7F | 0x80)
        length >>= 7
    return bytes(out) + bytes([length]) + content


def without_installs(manifest: bytes) -> bytes:
    """Drops the <uses-permission> elements of INSTALLS. In aapt2's XmlNode 1 is the element, whose 5 are its children."""
    removed = set()
    node = b""
    for number, whole, content in fields(manifest):
        if number != 1:
            node += whole
            continue
        element = b""
        for inner, child, text in fields(content):
            if inner == 5 and any(name in text for name in INSTALLS):
                removed.update(name for name in INSTALLS if name in text)
            else:
                element += child
        node += sized(1, element)
    if removed != set(INSTALLS) or any(name in node for name in INSTALLS):
        sys.exit("error: the manifest does not ask to install apps where expected")
    return node


def stored_assets(apk: pathlib.Path) -> list[str]:
    """Chromium maps these from the APK. By name, as the build ends some of them with its own number."""
    with zipfile.ZipFile(apk) as original:
        return [entry.filename for entry in original.infolist()
                if entry.filename.startswith("assets/") and entry.compress_type == zipfile.ZIP_STORED]


def base_module(apk: pathlib.Path, converted: pathlib.Path, module: pathlib.Path) -> None:
    """The bundle's folders, from an APK whose resources are in the proto form."""
    with zipfile.ZipFile(converted) as proto, zipfile.ZipFile(apk) as original:
        with zipfile.ZipFile(module, "w", zipfile.ZIP_DEFLATED, compresslevel=1) as out:
            for name in original.namelist():
                # Signatures and the build's own notes.
                if name.startswith("META-INF/") and not name.startswith("META-INF/services/"):
                    continue
                if name == "AndroidManifest.xml":
                    out.writestr("manifest/AndroidManifest.xml", for_play(proto.read(name)))
                elif name == "resources.arsc":
                    out.writestr("resources.pb", proto.read("resources.pb"))
                elif name.startswith("res/"):
                    out.writestr(name, proto.read(name))
                elif re.fullmatch(r"classes\d*\.dex", name):
                    out.writestr("dex/" + name, original.read(name))
                elif name.startswith(("assets/", "lib/")):
                    out.writestr(name, original.read(name))
                else:
                    out.writestr("root/" + name, original.read(name))


def main() -> None:
    apk = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else ROOT / "Android/app-chromium/build/OpenArc.apk")
    bundle = pathlib.Path(sys.argv[2] if len(sys.argv) > 2 else apk.with_suffix(".aab"))
    tools, bin_folder, jar = newest_build_tools(), java(), bundletool()
    with tempfile.TemporaryDirectory() as folder:
        work = pathlib.Path(folder)
        subprocess.run([tools / "aapt2", "convert", "--output-format", "proto", "-o", work / "proto.apk", apk], check=True)
        base_module(apk, work / "proto.apk", work / "base.zip")
        config = CONFIG | {"compression": {"uncompressedGlob": stored_assets(apk)}}
        (work / "config.json").write_text(json.dumps(config))
        command = [bin_folder + "java", "-jar", jar, "build-bundle", f"--modules={work / 'base.zip'}",
                   f"--config={work / 'config.json'}", f"--output={work / 'app.aab'}"]
        mapping = pathlib.Path(str(apk) + ".mapping")
        if mapping.exists():
            command.append(f"--metadata-file=com.android.tools.build.obfuscation/proguard.map:{mapping}")
        subprocess.run(command, check=True)
        if not os.environ.get("OPENARC_ANDROID_UNSIGNED"):
            keys = pathlib.Path(os.environ.get("OPENARC_ANDROID_KEYS", pathlib.Path.home() / ".config/openarc-release"))
            subprocess.run(
                [bin_folder + "jarsigner", "-keystore", keys / "openarc-android.p12", "-storetype", "PKCS12",
                 "-storepass:file", keys / "openarc-android.password", "-digestalg", "SHA-256", "-sigalg", "SHA256withRSA",
                 work / "app.aab", "openarc"],
                check=True, stdout=subprocess.DEVNULL)
        shutil.move(work / "app.aab", bundle)
    subprocess.run([bin_folder + "java", "-jar", jar, "validate", f"--bundle={bundle}"], check=True, stdout=subprocess.DEVNULL)
    print(bundle, f"{bundle.stat().st_size / 1e6:.0f} MB")


if __name__ == "__main__":
    main()
