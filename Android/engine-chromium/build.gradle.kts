plugins { alias(libs.plugins.android.library) }

android { namespace = "com.levochkaa.openarc.engine.chromium" }

dependencies {
    api(project(":engine"))
    implementation(project(":core"))
    implementation(libs.core.ktx)
    // Chromium's classes are in the engine's half of the APK, and so are the libraries it brings.
    compileOnly(files(rootDir.resolve("../ThirdParty/chrome-engine-android/api.jar")))
    compileOnly(libs.appcompat)
    compileOnly(libs.constraintlayout)
    compileOnly(libs.coordinatorlayout)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
}
