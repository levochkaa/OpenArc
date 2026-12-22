plugins { alias(libs.plugins.android.library) }

android { namespace = "com.levochkaa.openarc.engine.webview" }

dependencies {
    api(project(":engine"))
    implementation(project(":core"))
    implementation(libs.webkit)
    implementation(libs.core.ktx)
    // The file picker's answer comes through the activity's result registry.
    implementation(libs.activity)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
}
