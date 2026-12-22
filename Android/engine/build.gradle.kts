plugins { alias(libs.plugins.android.library) }

android { namespace = "com.levochkaa.openarc.engine" }

dependencies {
    api(libs.coroutines.android)
    testImplementation(libs.junit)
}
