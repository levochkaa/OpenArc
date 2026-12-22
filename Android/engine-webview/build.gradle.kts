plugins { alias(libs.plugins.android.library) }

android { namespace = "com.levochkaa.openarc.engine.webview" }

dependencies {
    api(project(":engine"))
    implementation(project(":core"))
    implementation(libs.webkit)
    implementation(libs.core.ktx)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
}
