pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode = RepositoriesMode.FAIL_ON_PROJECT_REPOS
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "OpenArc"

include(":core", ":engine", ":engine-webview", ":data", ":device-ai", ":play-billing", ":ui", ":browser", ":gallery", ":check", ":app")

// OpenArc's own Chromium, once its Java API is here (`script/chrome_engine.sh pull`, docs/android-engine.md).
if (rootDir.resolve("../ThirdParty/chrome-engine-android/api.jar").exists()) {
    include(":engine-chromium", ":app-chromium")
}
