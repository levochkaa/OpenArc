plugins { alias(libs.plugins.android.application) }

android {
    namespace = "com.levochkaa.openarc"
    defaultConfig {
        applicationId = "com.levochkaa.openarc"
        targetSdk = 37
        versionCode = providers.gradleProperty("openarc.versionCode").get().toInt()
        versionName = providers.gradleProperty("openarc.versionName").get()
        ndk.abiFilters += "arm64-v8a"
    }
    buildTypes {
        // The Gradle app is the UI's test bed on WebView. The app people install is built with Chromium
        // (docs/android-app.md), so there is no release here to ship by mistake.
        debug { applicationIdSuffix = ".webview" }
    }
}

androidComponents {
    beforeVariants(selector().withBuildType("release")) { it.enable = false }
}

dependencies {
    implementation(project(":browser"))
    debugImplementation(project(":engine-webview"))
    debugImplementation(project(":check"))
}
