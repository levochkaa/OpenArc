plugins { alias(libs.plugins.android.library) }

android { namespace = "com.levochkaa.openarc.browser" }

dependencies {
    api(project(":ui"))
    implementation(project(":device-ai"))
    implementation(libs.core.ktx)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
}
