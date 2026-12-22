plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.serialization)
}

android { namespace = "com.levochkaa.openarc.data" }

dependencies {
    api(project(":core"))
    api(project(":engine"))
    api(libs.coroutines.android)
    api(libs.serialization.json)
    implementation(libs.core.ktx)
    implementation(libs.okhttp)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.androidx.test.core)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.okhttp.mockwebserver)
}
