import com.android.build.api.artifact.SingleArtifact
import com.android.build.api.dsl.ApplicationExtension
import com.android.build.api.dsl.CommonExtension
import com.android.build.api.dsl.LibraryExtension
import com.android.build.api.variant.LibraryAndroidComponentsExtension

buildscript {
    dependencies {
        // The Android plugin's built-in Kotlin takes this version.
        classpath("org.jetbrains.kotlin:kotlin-gradle-plugin:${libs.versions.kotlin.get()}")
    }
}

plugins {
    alias(libs.plugins.android.application) apply false
    alias(libs.plugins.android.library) apply false
    alias(libs.plugins.kotlin.serialization) apply false
    alias(libs.plugins.roborazzi) apply false
}

fun CommonExtension.openArcDefaults() {
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    defaultConfig.minSdk = 29
    compileOptions.sourceCompatibility = JavaVersion.VERSION_17
    compileOptions.targetCompatibility = JavaVersion.VERSION_17
    testOptions.unitTests.isIncludeAndroidResources = true
    lint.warningsAsErrors = true
    // Versions are moved on purpose; a new one must not fail an unrelated build.
    lint.disable += setOf("GradleDependency", "NewerVersionAvailable", "AndroidGradlePluginVersion")
}

subprojects {
    plugins.withId("com.android.library") {
        extensions.configure<LibraryExtension> { openArcDefaults() }
        // The whole .aar, which Gradle itself never passes between modules: Chromium's build takes it (`:app-chromium`).
        val aar = configurations.consumable("aar").get()
        val components = extensions.getByType<LibraryAndroidComponentsExtension>()
        components.onVariants(components.selector().withBuildType("release")) { variant ->
            aar.outgoing.artifact(variant.artifacts.get(SingleArtifact.AAR))
        }
    }
    plugins.withId("com.android.application") { extensions.configure<ApplicationExtension> { openArcDefaults() } }
    tasks.withType<org.jetbrains.kotlin.gradle.tasks.KotlinCompile>().configureEach {
        // The generated bindings are the core's, not ours to clean.
        compilerOptions.allWarningsAsErrors = project.name != "core"
    }
    tasks.withType<Test>().configureEach {
        maxParallelForks = 2
        maxHeapSize = "2g"
        // JNI loads the core once per process, and Robolectric gives each class a class loader of its own.
        forkEvery = 1
        // A test that waits forever would keep the build lock from everyone else.
        timeout = java.time.Duration.ofMinutes(10)
        // The core built for this computer (`script/android.sh core`). Another build of it is another test run.
        val core = rootDir.resolve("../.build/rust-core/android/host")
        systemProperty("java.library.path", core.path)
        inputs.files(fileTree(core)).withPropertyName("core").withPathSensitivity(PathSensitivity.RELATIVE)
    }
}
