plugins { alias(libs.plugins.android.library) }

// Google Play's purchases, apart from `data` so everything else builds without them.
android { namespace = "com.levochkaa.openarc.playbilling" }

dependencies {
    api(project(":data"))
    implementation(libs.play.billing)
}
