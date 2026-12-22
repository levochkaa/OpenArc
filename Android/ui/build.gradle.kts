plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.roborazzi)
}

android {
    namespace = "com.levochkaa.openarc.ui"
    // The glyphs the desktop shell draws off the Mac, by symbol name.
    sourceSets["main"].assets.directories += rootDir.resolve("../Desktop/openarc-shell/assets/symbols").path
}

dependencies {
    api(project(":data"))
    api(libs.activity)
    api(libs.lifecycle.runtime)
    implementation(libs.core.ktx)
    implementation(libs.okhttp)
    implementation(libs.recyclerview)
    implementation(libs.window)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.roborazzi)
    testImplementation(libs.androidx.test.core)
    testImplementation(libs.androidx.test.junit)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.window.testing)
}
