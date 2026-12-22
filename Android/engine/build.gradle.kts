plugins { alias(libs.plugins.android.library) }

android {
    namespace = "com.levochkaa.openarc.engine"
    // The page scripts of the iOS app (`engine.page`).
    sourceSets["main"].assets.directories += rootDir.resolve("../Sources/BrowseriOS/Resources/Reader").path
}

dependencies {
    api(libs.coroutines.android)
    implementation(project(":core"))
    implementation(libs.core.ktx)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
}
