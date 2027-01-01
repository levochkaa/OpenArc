#!/usr/bin/env python3
"""prepare.py <chromium src>: what the APK's GN files need to know about the app's libraries in app/prebuilt.

script/chrome_engine.sh puts the libraries there (Gradle's :app-chromium:exportApp). This writes beside them:
  app.info             the libraries, the version and the targets of the libraries Chromium itself brings
  <library>.info       what is in each .aar, as GN wants it
  AndroidManifest.xml  Chrome's own manifest without what the app replaces or has no use for
"""
import json
import pathlib
import re
import subprocess
import sys
import xml.etree.ElementTree as ElementTree
import zipfile

ANDROID = "http://schemas.android.com/apk/res/android"
TOOLS = "http://schemas.android.com/tools"
PACKAGE = "com.levochkaa.openarc"
CHROME = "org.chromium.chrome.browser."

# Chrome opens its windows by these names: a clicked notification, a link from a dialog. They lead to the app's.
ALIASES = [CHROME + "ChromeTabbedActivity", CHROME + "document.ChromeLauncherActivity"]

# Ways into Chrome other apps and the launcher see, and Chrome's own screens the app has instead.
REMOVED = ALIASES + [
    "com.google.android.apps.chrome.IntentDispatcher",
    "com.google.android.apps.chrome.Main",
    "com.google.android.apps.chrome.appwidget.bookmarks.BookmarkThumbnailWidgetProvider",
    "com.google.android.apps.chrome.webapps.WebappActivity",
    "com.google.android.apps.chrome.webapps.WebappManager",
] + [
    CHROME + name
    for name in (
        "AutofillOptionsLauncher",
        # Of Chrome's own agent, which the app does not have.
        "actor.ActorForegroundService",
        "ChromeTabbedActivity2",
        "LauncherShortcutActivity",
        "autofill.AutofillThirdPartyModeContentProvider",
        "bookmarkswidget.BookmarkWidgetProxy",
        "bookmarkswidget.BookmarkWidgetService",
        "browserservices.InstalledWebappBroadcastReceiver",
        "browserservices.ManageTrustedWebActivityDataActivity",
        "customtabs.CustomTabsConnectionService",
        "dragdrop.DragAndDropLauncherActivity",
        "firstrun.FirstRunActivity",
        "firstrun.LightweightFirstRunActivity",
        "provider.ChromeBrowserProvider",
        "safe_browsing.PasswordProtectionBroadcastReceiver",
        "searchwidget.SearchActivity",
        "searchwidget.SearchWidgetProvider",
        "webapps.ActivateWebApkActivity",
        "webapps.SameTaskWebApkActivity",
        "webapps.SecureWebAppLauncher",
        "webapps.WebappActivity",
        "webapps.WebappLauncherActivity",
    )
]

# Chrome turns these on and off while it runs and stops when one is missing: they stay, but nothing leads to them.
EMPTIED = [
    CHROME + name
    for name in (
        "document.PdfLauncherActivityAlias",
        "incognito.IncognitoTabLauncher",
        "media.AudioLauncherActivity",
        "media.MediaLauncherActivity",
        "quickactionsearchwidget.QuickActionSearchWidgetProvider$QuickActionSearchWidgetProviderDino",
        "quickactionsearchwidget.QuickActionSearchWidgetProvider$QuickActionSearchWidgetProviderSearch",
    )
]

# Accounts, contacts, ad measurement, Google's own services, and what only Chrome's desktop windows and
# its agent ask for: nothing in the app uses them.
REMOVED_PERMISSIONS = [
    "android.permission.ACCESS_ADSERVICES_ATTRIBUTION",
    "android.permission.ACCESS_HID",
    "android.permission.CAPTURE_KEYBOARD",
    "android.permission.GET_ACCOUNTS",
    "android.permission.MANAGE_ACCOUNTS",
    "android.permission.POST_PROMOTED_NOTIFICATIONS",
    "android.permission.QUERY_ALL_PACKAGES",
    "android.permission.READ_CONTACTS",
    "android.permission.REPOSITION_SELF_WINDOWS",
    "android.permission.USE_CREDENTIALS",
    "android.permission.USE_PINNED_WINDOWING_LAYER",
    "com.android.launcher.permission.INSTALL_SHORTCUT",
    "com.chrome.permission.DEVICE_EXTRAS",
    "com.google.android.apps.now.CURRENT_ACCOUNT_ACCESS",
    PACKAGE + ".TOS_ACKED",
    PACKAGE + ".permission.READ_WRITE_BOOKMARK_FOLDERS",
]

# Shrinker rules of a library that keep nothing: Chromium's build takes R8's warning about one for an error.
DEAD_RULES = {
    "com_android_billingclient_billing": [
        "-keep class com.android.vending.billing.** { *; }",
        "-keep class com.google.android.apps.play.billingtestcompanion.aidl.** { *; }",
    ],
}


def attribute(name):
    return f"{{{ANDROID}}}{name}"


def rendered_manifest(src):
    sys.path.insert(0, str(src / "build/android/gyp"))
    import jinja_template  # pylint: disable=import-error,import-outside-toplevel

    processor = jinja_template.JinjaProcessor(
        str(src),
        variables={
            "manifest_package": PACKAGE,
            "library_name": "chrome",
            "channel": "stable",
            "is_desktop_android": "true",
            "enable_screen_capture": "true",
            "use_proprietary_codecs": "true",
            "enable_dav1d_decoder": "true",
            "enable_jxl_decoder": "false",
            "enable_vr": "false",
            "enable_openxr": "false",
            "enable_cardboard": "false",
            "enable_arcore": "false",
            "target_sdk_version": "37",
            "sandboxed_gpu_service_extra_attr": "",
        },
    )
    return processor.Render(str(src / "chrome/android/java/AndroidManifest.xml"))


def app_manifest(text):
    """Chrome's manifest for the app: `text` without REMOVED, EMPTIED without a use, ALIASES and the app's own class."""
    ElementTree.register_namespace("android", ANDROID)
    ElementTree.register_namespace("tools", TOOLS)
    root = ElementTree.fromstring(text)
    application = root.find("application")

    missing = set(REMOVED + EMPTIED)
    for element in list(application):
        name = element.get(attribute("name"))
        if name in missing:
            missing.discard(name)
            application.remove(element)
        if name in EMPTIED:
            empty = ElementTree.SubElement(application, element.tag)
            empty.set(attribute("name"), name)
            empty.set(attribute("enabled"), "false")
            empty.set(attribute("exported"), "false")
    if missing:
        raise SystemExit("prepare.py: Chrome's manifest no longer has " + ", ".join(sorted(missing)))

    permissions = set(REMOVED_PERMISSIONS)
    for element in list(root):
        if element.tag.startswith("uses-permission") and element.get(attribute("name")) in permissions:
            permissions.discard(element.get(attribute("name")))
            root.remove(element)
    if permissions:
        raise SystemExit("prepare.py: Chrome's manifest no longer asks for " + ", ".join(sorted(permissions)))

    # The app's libraries bring the rest of these two (Android/browser/src/main/AndroidManifest.xml); where both say
    # something, this one wins.
    application.set(attribute("name"), PACKAGE + ".OpenArcApplication")
    application.set(attribute("label"), "OpenArc")
    # What the system shows where no launcher entry is meant; those are the aliases of the app's manifest.
    application.set(attribute("icon"), "@mipmap/app_icon_original")
    application.attrib.pop(attribute("roundIcon"), None)
    application.set(attribute("theme"), "@style/Theme.OpenArc.Browser")
    application.set(attribute("usesCleartextTraffic"), "true")
    application.attrib.pop(attribute("manageSpaceActivity"), None)
    application.set(f"{{{TOOLS}}}replace", "android:name,android:label,android:icon,android:theme,android:allowBackup")
    for name, exported in (("MainActivity", "true"), ("LinkActivity", "false"), ("WebAppActivity", "false")):
        activity = ElementTree.SubElement(application, "activity")
        activity.set(attribute("name"), f"{PACKAGE}.{name}")
        activity.set(attribute("exported"), exported)
        # Chromium turns acceleration on itself, once it knows the device.
        activity.set(attribute("hardwareAccelerated"), "false")
        activity.set(attribute("supportsPictureInPicture"), "true")
    # The last one: an installed app's window opens with the app's icon, not the browser's.
    activity.set(attribute("theme"), "@style/Theme.OpenArc.Browser.WebApp")
    # Who updates the app. script/android_bundle.py turns it into `play`, the same length on purpose.
    store = ElementTree.SubElement(application, "meta-data")
    store.set(attribute("name"), PACKAGE + ".store")
    store.set(attribute("value"), "site")
    # ML Kit would send its usage to Google through this; without it the log goes nowhere.
    transport = ElementTree.SubElement(application, "service")
    transport.set(attribute("name"), "com.google.android.datatransport.runtime.backends.TransportBackendDiscovery")
    transport.set(f"{{{TOOLS}}}node", "remove")
    for alias in application.findall("activity-alias"):
        if alias.get(attribute("name")) in EMPTIED:
            alias.set(attribute("targetActivity"), PACKAGE + ".MainActivity")
    for name in ALIASES:
        alias = ElementTree.SubElement(application, "activity-alias")
        alias.set(attribute("name"), name)
        alias.set(attribute("targetActivity"), PACKAGE + ".MainActivity")
        alias.set(attribute("exported"), "false")
    return ElementTree.tostring(root, encoding="unicode")


def chromium_targets(src, modules):
    """The GN targets of the Maven modules Chromium brings, those it has under their usual names.

    A target only its neighbours may use is left out: it comes with one of them, or R8 stops at the missing class.
    """
    found = []
    for folder in ("third_party/androidx", "third_party/android_deps"):
        targets = re.split(r'^\s*\w+\("(\w+)"\)', (src / folder / "BUILD.gn").read_text(), flags=re.M)[1:]
        defined = {name for name, body in zip(targets[::2], targets[1::2]) if "visibility =" not in body}
        for module in modules:
            group = re.sub(r"[.:-]", "_", module)
            short = re.sub("^com_google_(android_gms_)?(?=play_services|android_datatransport|firebase)", "google_", group)
            # The file of a multiplatform library (…-jvm) is behind the library's own name.
            whole = re.sub("_(jvm|android)$", "", group)
            for name in (group + "_java", short + "_java", whole + "_java"):
                label = f"//{folder}:{name}"
                if name in defined and label not in found:
                    found.append(label)
    return sorted(found)


def drop_dead_rules(library, dead):
    """Takes the shrinker rules `dead` out of the .aar."""
    with zipfile.ZipFile(library) as archive:
        files = [(item, archive.read(item)) for item in archive.infolist()]
    changed = library.with_suffix(".tmp")
    with zipfile.ZipFile(changed, "w", zipfile.ZIP_DEFLATED) as archive:
        for item, data in files:
            if item.filename == "proguard.txt":
                rules = data.decode().splitlines()
                missing = [rule for rule in dead if rule not in rules]
                if missing:
                    raise SystemExit(f"prepare.py: {library.stem} no longer has " + ", ".join(missing))
                data = "".join(f"{rule}\n" for rule in rules if rule not in dead).encode()
            archive.writestr(item, data)
    changed.replace(library)


def main():
    src = pathlib.Path(sys.argv[1]).resolve()
    prebuilt = src / "openarc/app/prebuilt"
    app = json.loads((prebuilt / "app.json").read_text())
    libraries = sorted(path for path in prebuilt.iterdir() if path.suffix in (".aar", ".jar"))
    for library in (path for path in libraries if path.suffix == ".aar"):
        if library.stem in DEAD_RULES:
            drop_dead_rules(library, DEAD_RULES[library.stem])
        info = library.with_suffix(".info")
        subprocess.run(
            [sys.executable, src / "build/android/gyp/aar.py", "list", library, "--output", info], check=True)
        # The app's own native library goes into the APK by itself (loadable_modules).
        with zipfile.ZipFile(library) as archive:
            for name in archive.namelist():
                if re.fullmatch(r"jni/arm64-v8a/lib\w+\.so", name):
                    (prebuilt / "lib").mkdir(exist_ok=True)
                    (prebuilt / "lib" / pathlib.Path(name).name).write_bytes(archive.read(name))

    def listed(suffix):
        return json.dumps([path.stem for path in libraries if path.suffix == suffix])

    native = sorted(path.name for path in (prebuilt / "lib").glob("*.so")) if (prebuilt / "lib").exists() else []
    (prebuilt / "app.info").write_text(
        f'version_name = "{app["versionName"]}"\n'
        f'version_code = "{app["versionCode"]}"\n'
        f'aars = {listed(".aar")}\n'
        f'jars = {listed(".jar")}\n'
        f"native_libraries = {json.dumps(native)}\n"
        f'chromium_libraries = {json.dumps(chromium_targets(src, app["chromium"]))}\n')
    (prebuilt / "AndroidManifest.xml").write_text(app_manifest(rendered_manifest(src)))


if __name__ == "__main__":
    main()
