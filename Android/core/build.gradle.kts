plugins { alias(libs.plugins.android.library) }

// script/rust_core_android.sh writes the library and its Kotlin bindings here.
val rustOutput = rootDir.resolve("../.build/rust-core")

android {
    namespace = "com.levochkaa.openarc.core"
    sourceSets["main"].kotlin.directories += rustOutput.resolve("kotlin").path
    sourceSets["main"].jniLibs.directories += rustOutput.resolve("android").path
}

dependencies {
    implementation(libs.coroutines.android)
    testImplementation(libs.junit)
}
