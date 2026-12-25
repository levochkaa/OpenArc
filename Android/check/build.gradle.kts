plugins { alias(libs.plugins.android.library) }

// Lets `script/mobile_ui.sh` read and touch the interface (docs/mobile-ui-checks.md). Only the debug app takes it.
android { namespace = "com.levochkaa.openarc.check" }

dependencies {
    implementation(project(":ui"))
    implementation(libs.core.ktx)
    implementation(libs.recyclerview)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
}
