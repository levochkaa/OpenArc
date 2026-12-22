plugins { alias(libs.plugins.android.library) }

// Google's on-device models, apart from `data` so everything else builds without Play services.
android { namespace = "com.levochkaa.openarc.deviceai" }

dependencies {
    api(project(":data"))
    implementation(libs.mlkit.prompt)
    implementation(libs.mlkit.translate)
    implementation(libs.mlkit.language.id)
}
