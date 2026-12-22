plugins { alias(libs.plugins.android.application) }

// Screens and controls on made-up data, without an engine: `script/android.sh gallery` runs one in apksim.
android {
    namespace = "com.levochkaa.openarc.gallery"
    defaultConfig {
        applicationId = "com.levochkaa.openarc.gallery"
        targetSdk = 37
        versionCode = 1
        versionName = "1"
        ndk.abiFilters += "arm64-v8a"
    }
}

androidComponents {
    beforeVariants(selector().withBuildType("release")) { it.enable = false }
}

dependencies {
    implementation(project(":ui"))
    implementation(libs.core.ktx)
    implementation(libs.okhttp)
}
