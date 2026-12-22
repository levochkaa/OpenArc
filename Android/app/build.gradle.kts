plugins { alias(libs.plugins.android.application) }

android {
    namespace = "com.levochkaa.openarc"
    defaultConfig {
        applicationId = "com.levochkaa.openarc"
        targetSdk = 37
        versionCode = 1
        versionName = "0.6.0"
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
    implementation(project(":ui"))
    implementation(project(":device-ai"))
    debugImplementation(project(":engine-webview"))
    implementation(libs.core.ktx)
    testImplementation(libs.junit)
}
