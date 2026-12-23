#!/usr/bin/env python3
"""android_api.py <chromium src> <out dir> <folder>: what the Android app's Kotlin compiles against.

  api.jar        the declarations of Chromium's own Java classes, without AndroidX and other Maven libraries
  libraries.txt  the Maven modules Chromium brings, one group:name a line; the app adds only the others
"""
import json
import pathlib
import sys
import zipfile

CHROME = "gen/chrome/android/chrome_java.javac.build_config.json"
OWN = ["obj/chrome/android/chrome_java.turbine.jar", "obj/chrome/android/base_module_java.turbine.jar"]
# OpenArc's bridges. GN makes no header jar for a library this small.
BRIDGES = "obj/openarc/bridges_java.javac.jar"
MAVEN = ("third_party/androidx", "third_party/android_deps")


def main():
    src, out, folder = (pathlib.Path(argument) for argument in sys.argv[1:4])
    config = json.loads((out / CHROME).read_text())
    chrome = [jar for jar in config["javac_full_interface_classpath"] if not any(name in jar for name in MAVEN)]
    jars = [*chrome, *OWN, BRIDGES]
    written = set()
    with zipfile.ZipFile(folder / "api.jar", "w", zipfile.ZIP_DEFLATED) as api:
        for jar in jars:
            with zipfile.ZipFile(out / jar) as archive:
                for name in archive.namelist():
                    if name.endswith(".class") and name not in written:
                        written.add(name)
                        # A fixed date keeps the file the same when nothing changed.
                        api.writestr(zipfile.ZipInfo(name), archive.read(name), zipfile.ZIP_DEFLATED)

    modules = set()
    for maven in MAVEN:
        for module in json.loads((src / maven / "bill_of_materials.json").read_text()):
            modules.add(f"{module['group']}:{module['name']}")
    (folder / "libraries.txt").write_text("".join(f"{module}\n" for module in sorted(modules)))
    print(f"api.jar: {len(written)} classes; libraries.txt: {len(modules)} modules")


if __name__ == "__main__":
    main()
