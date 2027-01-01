#!/usr/bin/env python3
"""The iOS app for the simulator, compiled on the Linux build host (docs/build-slots.md).

    script/ios_package.py compile     on the host: writes a Swift package of the app from project.yml, builds it with the
                                      open-source Swift of the same version and Xcode's SDK, and leaves the programs and
                                      the list of what belongs beside them in .build/ios-host
    script/ios_package.py assemble APP   on the Mac: puts the app together from them: asset catalogs, icons, Info.plist

`./build.sh --on wsl ios-build` runs both. project.yml stays the one description of the app: sources, packages and
settings come from it. Debug for the simulator only: tests, devices and the store are Xcode's.
"""

from __future__ import annotations

import hashlib
import json
import os
import plistlib
import re
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / ".build/ios-host"
PACKAGE = ROOT / ".build/ios-package"
SWIFT = Path.home() / ".local/share/openarc-swift"
CORE = ROOT / ".build/rust-core/apple/aarch64-apple-ios-sim/debug/libopenarc_core_static.a"
APP, WIDGETS = "OpenArciOS", "OpenArcWidgets"
# Folders a source list takes whole.
WHOLE = {".xcassets", ".icon"}


# The project.


def sources(project: dict, name: str) -> list[dict]:
    target = project["targets"][name]
    found = [source for template in target.get("templates", [])
             for source in project["targetTemplates"][template].get("sources", [])]
    return [source if isinstance(source, dict) else {"path": source} for source in found + target["sources"]]


def files_of(source: dict) -> list[Path]:
    """The files, and the catalogs and icons as one, that XcodeGen takes from a source."""
    top = ROOT / source["path"]
    if not top.is_dir():
        return [top]

    def listed(path: Path, patterns: list[str]) -> bool:
        return any(path in matched or any(parent in matched for parent in path.parents) for matched in patterns)

    included = [set(top.glob(pattern)) for pattern in source.get("includes", [])]
    excluded = [set(top.glob(pattern)) for pattern in source.get("excludes", [])]
    found = []
    for folder, folders, names in os.walk(top):
        here = Path(folder)
        for name in [name for name in folders if Path(name).suffix in WHOLE]:
            folders.remove(name)
            found.append(here / name)
        found += [here / name for name in names if not name.startswith(".")]
    return sorted(path for path in found if (not included or listed(path, included)) and not listed(path, excluded))


def settings_of(project: dict, name: str) -> dict[str, str]:
    """The build settings for a Debug build for iOS, as far as an Info.plist names them."""
    target = project["targets"][name]
    layers = [project["settings"], *(project["targetTemplates"][template].get("settings", {})
                                     for template in target.get("templates", [])), target.get("settings", {})]
    values: dict[str, str] = {}
    for layer in layers:
        for part in (layer.get("base", {}), layer.get("configs", {}).get("Debug", {})):
            for key, value in part.items():
                setting, _, condition = key.partition("[")
                if condition and condition != "sdk=iphone*]":
                    continue
                values[setting] = {True: "YES", False: "NO"}.get(value, str(value)) if not isinstance(value, list) else " ".join(value)
    values |= {"EXECUTABLE_NAME": values["PRODUCT_NAME"], "PRODUCT_MODULE_NAME": values["PRODUCT_NAME"], "CONFIGURATION": "Debug",
               "IPHONEOS_DEPLOYMENT_TARGET": str(project["options"]["deploymentTarget"]["iOS"])}
    return values


# On the build host.


def manifest(project: dict, settings: dict[str, str]) -> str:
    """Package.swift: the app and the widgets, as programs."""
    packages, products = [], []
    used = [dependency for template in project["targets"][APP]["templates"]
            for dependency in project["targetTemplates"][template].get("dependencies", [])]
    for name in dict.fromkeys(dependency["package"] for dependency in used if "package" in dependency):
        package = project["packages"][name]
        where = package.get("url") or str(ROOT / package["path"])
        identity = where.rstrip("/").rpartition("/")[2].removesuffix(".git")
        packages.append(f'.package(url: "{where}", exact: "{package["exactVersion"]}")' if "url" in package
                        else f'.package(path: "{where}")')
        products.append(f'.product(name: "{name}", package: "{identity}")')
    generator = project["packages"]["SwiftOpenAPIGenerator"]
    packages.append(f'.package(url: "{generator["url"]}", exact: "{generator["exactVersion"]}")')
    # Without the SDK named again the linker writes the oldest iOS as the SDK's version, and iOS then runs the app in the
    # look and manners of that one.
    link = f'"-Xclang-linker", "-isysroot", "-Xclang-linker", "{SWIFT / "sdk/iPhoneSimulator.sdk"}"'
    return f"""// swift-tools-version: 6.3
// Written by script/ios_package.py.
import PackageDescription

let package = Package(
    name: "OpenArc",
    platforms: [.iOS("{settings["IPHONEOS_DEPLOYMENT_TARGET"]}")],
    dependencies: [{", ".join(packages)}],
    targets: [
        .target(name: "openarc_coreFFI"),
        .executableTarget(
            name: "{settings["PRODUCT_NAME"]}",
            dependencies: ["openarc_coreFFI", {", ".join(products)}],
            linkerSettings: [.unsafeFlags([{link}, "{CORE}"])],
            plugins: [.plugin(name: "OpenAPIGenerator", package: "swift-openapi-generator")]
        ),
        .executableTarget(
            name: "{WIDGETS}",
            linkerSettings: [.unsafeFlags([{link}, "-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"]), .linkedFramework("Foundation")]
        ),
    ],
    swiftLanguageModes: [.v6]
)
"""


def write(path: Path, text: str) -> None:
    """Leaves an unchanged file alone, so nothing is built again for it."""
    if not path.exists() or path.read_text() != text:
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)


def link_all(folder: Path, files: list[Path]) -> None:
    """Makes `folder` hold links to the files and nothing else."""
    folder.mkdir(parents=True, exist_ok=True)
    wanted = {path.name: path for path in files}
    if len(wanted) != len(set(files)):
        names = [path.name for path in set(files)]
        raise SystemExit(f"error: two sources share a name: {sorted({name for name in names if names.count(name) > 1})}")
    for path in folder.iterdir():
        if path.name not in wanted or not path.is_symlink() or path.readlink() != wanted[path.name]:
            path.unlink()
    for name, path in wanted.items():
        if not (folder / name).is_symlink():
            (folder / name).symlink_to(path)


def compile_app() -> None:
    import yaml

    project = yaml.safe_load((ROOT / "project.yml").read_text())
    settings = settings_of(project, APP)
    bundles = {}
    for name in (APP, WIDGETS):
        files = [path for source in sources(project, name) for path in files_of(source)]
        code = [path for path in files if path.suffix == ".swift"]
        # The generator's plugin reads these two beside the code.
        openapi = [path for path in files if path.name in ("openapi.yaml", "openapi-generator-config.yaml")]
        link_all(PACKAGE / "Sources" / settings_of(project, name)["PRODUCT_NAME"], code + openapi)
        # The module has Xcode's name: the system finds the scene delegate by it.
        bundles[name] = {"settings": settings_of(project, name),
                         "resources": [str(path.relative_to(ROOT)) for path in files if path.suffix not in (".swift", ".h")]}
    generated = ROOT / "Sources/Core/Generated"
    link_all(PACKAGE / "Sources/openarc_coreFFI/include", [generated / "openarc_coreFFI.h", generated / "module.modulemap"])
    write(PACKAGE / "Sources/openarc_coreFFI/empty.c", "")
    write(PACKAGE / "Package.swift", manifest(project, settings))
    resolved = ROOT / "OpenArc.xcodeproj/project.xcworkspace/xcshareddata/swiftpm/Package.resolved"
    if resolved.exists() and not (PACKAGE / "Package.resolved").exists():
        shutil.copy(resolved, PACKAGE)
    environment = dict(os.environ, PATH=f"{SWIFT / 'bin'}:{os.environ['PATH']}")
    # `native`: the newer build system looks for an Xcode around the SDK.
    done = subprocess.run(["nice", str(SWIFT / "toolchain/usr/bin/swift"), "build", "--package-path", str(PACKAGE),
                           "--build-system", "native", "--swift-sdk", "arm64-apple-ios-simulator", "-c", "debug",
                           "-j", str(max(4, (os.cpu_count() or 8) * 2 // 3))],
                          env=environment, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace")
    OUT.mkdir(parents=True, exist_ok=True)
    (OUT / "build.log").write_text(done.stdout)
    for line in dict.fromkeys(line for line in done.stdout.splitlines() if re.match(r"\S+: (error|warning):|error:", line)):
        print(line.replace(f"{PACKAGE}/Sources/", ""), file=sys.stderr)
    if done.returncode:
        raise SystemExit("error: the iOS app did not compile; all of it is in .build/ios-host/build.log")
    built = PACKAGE / ".build/arm64-apple-ios-simulator/debug"
    for name in (APP, WIDGETS):
        program = bundles[name]["settings"]["PRODUCT_NAME"]
        shutil.copy2(built / program, OUT / program)
    packages = sorted(built.glob("*.bundle"))
    for folder in packages:
        # Anew: a package's files may be read-only.
        shutil.rmtree(OUT / folder.name, ignore_errors=True)
        shutil.copytree(folder, OUT / folder.name)
    bundles[APP]["packages"] = [folder.name for folder in packages]
    write(OUT / "bundles.json", json.dumps(bundles, indent=1))


# On the Mac.


def expand(value, settings: dict[str, str]):
    """An Info.plist's value with its $(SETTING)s filled in."""
    if isinstance(value, dict):
        return {key: expand(item, settings) for key, item in value.items()}
    if isinstance(value, list):
        return [expand(item, settings) for item in value]
    if not isinstance(value, str):
        return value

    def setting(found: re.Match) -> str:
        if found[1] not in settings:
            raise SystemExit(f"error: an Info.plist names $({found[1]}), which script/ios_package.py does not know")
        return expand(settings[found[1]], settings)

    return re.sub(r"\$\((\w+)\)", setting, value)


def xcrun(*words: str) -> str:
    done = subprocess.run(["xcrun", *words], capture_output=True, text=True)
    if done.returncode:
        raise SystemExit(f"error: {words[0]}: {(done.stderr or done.stdout).strip()[-2000:]}")
    return done.stdout


def compiled_assets(catalogs: list[Path], settings: dict[str, str]) -> Path:
    """The compiled catalogs and icons, and the part of Info.plist they add; made again only when one changes."""
    digest = hashlib.sha256(json.dumps([settings.get(key) for key in sorted(settings) if "ASSETCATALOG" in key]).encode())
    digest.update(xcrun("actool", "--version").encode())
    for path in sorted(file for catalog in catalogs for file in catalog.rglob("*") if file.is_file()):
        digest.update(f"{path.relative_to(ROOT)}\n".encode() + path.read_bytes())
    # Every checkout has the same icons.
    cache = Path.home() / "Library/Caches/OpenArcBuild/ios-assets"
    folder = cache / digest.hexdigest()[:24]
    if not folder.exists():
        new = cache / f".{os.getpid()}"
        (new / "files").mkdir(parents=True)
        icons = []
        if icon := settings.get("ASSETCATALOG_COMPILER_APPICON_NAME"):
            icons = ["--app-icon", icon]
            for name in settings.get("ASSETCATALOG_COMPILER_ALTERNATE_APPICON_NAMES", "").split():
                icons += ["--alternate-app-icon", name]
        xcrun("actool", "--compile", str(new / "files"), "--platform", "iphonesimulator", "--minimum-deployment-target",
              settings["IPHONEOS_DEPLOYMENT_TARGET"], "--target-device", "iphone", "--target-device", "ipad", *icons,
              "--output-partial-info-plist", str(new / "Info.plist"), "--output-format", "human-readable-text",
              *map(str, catalogs))
        try:
            new.rename(folder)
        except OSError:
            # Another checkout made the same meanwhile.
            shutil.rmtree(new)
    os.utime(folder)
    return folder


def assemble_bundle(name: str, folder: Path, bundle: dict) -> None:
    settings = bundle["settings"]
    folder.mkdir(parents=True)
    shutil.copy(OUT / settings["PRODUCT_NAME"], folder)
    catalogs = []
    for path in map(ROOT.joinpath, bundle["resources"]):
        if path.suffix in WHOLE:
            catalogs.append(path)
            continue
        place = folder / path.parent.name if path.parent.suffix == ".lproj" else folder
        place.mkdir(exist_ok=True)
        shutil.copy2(path, place)
    information = expand(plistlib.loads((ROOT / settings["INFOPLIST_FILE"]).read_bytes()), settings)
    if catalogs:
        assets = compiled_assets(catalogs, settings)
        shutil.copytree(assets / "files", folder, dirs_exist_ok=True)
        information |= plistlib.loads((assets / "Info.plist").read_bytes() or plistlib.dumps({}))
    version = xcrun("--sdk", "iphonesimulator", "--show-sdk-version").strip()
    information |= {"CFBundleSupportedPlatforms": ["iPhoneSimulator"], "DTPlatformName": "iphonesimulator",
                    "DTPlatformVersion": version, "DTSDKName": f"iphonesimulator{version}",
                    "MinimumOSVersion": settings["IPHONEOS_DEPLOYMENT_TARGET"],
                    "UIDeviceFamily": [int(family) for family in settings["TARGETED_DEVICE_FAMILY"].split(",")]}
    (folder / "Info.plist").write_bytes(plistlib.dumps(information, fmt=plistlib.FMT_BINARY))


def copy_swift_libraries(app: Path) -> None:
    """Swift's libraries for systems older than what the code uses, which the program names by @rpath."""
    named = re.findall(r"@rpath/(libswift\w+\.dylib)", xcrun("otool", "-L", str(app / "OpenArc")))
    toolchain = Path(xcrun("--find", "swiftc").strip()).parent.parent / "lib"
    for library in named:
        found = next(toolchain.glob(f"swift-*/iphonesimulator/{library}"), None)
        if not found:
            raise SystemExit(f"error: Xcode has no {library} for the simulator")
        (app / "Frameworks").mkdir(exist_ok=True)
        shutil.copy2(found, app / "Frameworks")


def assemble(app: Path) -> None:
    bundles = json.loads((OUT / "bundles.json").read_text())
    # Beside the old one until it is whole.
    new = app.with_name(f".{app.name}.{os.getpid()}")
    shutil.rmtree(new, ignore_errors=True)
    try:
        assemble_bundle(APP, new, bundles[APP])
        (new / "PkgInfo").write_text("APPL????")
        for name in bundles[APP]["packages"]:
            shutil.copytree(OUT / name, new / name)
        assemble_bundle(WIDGETS, new / "PlugIns/OpenArcWidgets.appex", bundles[WIDGETS])
        copy_swift_libraries(new)
        for path in (*(new / "Frameworks").glob("*.dylib"), new / "PlugIns/OpenArcWidgets.appex", new):
            xcrun("codesign", "--force", "--sign", "-", "--timestamp=none", str(path))
        shutil.rmtree(app, ignore_errors=True)
        new.rename(app)
    finally:
        shutil.rmtree(new, ignore_errors=True)


if __name__ == "__main__":
    if sys.argv[1:] == ["compile"]:
        compile_app()
    elif len(sys.argv) == 3 and sys.argv[1] == "assemble":
        assemble(Path(sys.argv[2]).resolve())
    else:
        sys.exit(__doc__)
