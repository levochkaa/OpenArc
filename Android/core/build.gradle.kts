plugins { alias(libs.plugins.android.library) }

// script/android.sh core writes the library and its Kotlin bindings here.
val rustOutput = rootDir.resolve("../.build/rust-core/android")

android {
    namespace = "com.levochkaa.openarc.core"
    sourceSets["main"].kotlin.directories += rustOutput.resolve("kotlin").path
    sourceSets["main"].jniLibs.directories += rustOutput.resolve("jni").path
}

/**
 * Fails when the bindings and a library are from different builds of the core: they name types by number, so the app
 * would free objects as other types. Each side carries the hash of the interface it was made for.
 */
@CacheableTask
abstract class CheckCore : DefaultTask() {
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val bindings: ConfigurableFileCollection
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val app: ConfigurableFileCollection
    /** The library unit tests load. */
    @get:InputFiles @get:PathSensitive(PathSensitivity.RELATIVE) abstract val host: ConfigurableFileCollection
    @get:OutputFile abstract val result: RegularFileProperty

    @TaskAction
    fun compare() {
        val advice = "run script/android.sh core"
        val hash = bindings.files.filter { it.isFile }
            .firstNotNullOfOrNull { Regex("HASH = \"([0-9a-f]{16})\"").find(it.readText())?.groupValues?.get(1) }
            ?: throw GradleException("openarc-core's Kotlin bindings are missing or old; $advice")
        for (libraries in listOf(app, host)) {
            val files = libraries.files.filter { it.isFile }
            if (files.isEmpty()) throw GradleException("openarc-core's library is missing; $advice")
            for (file in files) {
                if ("openarc-core-interface:$hash" !in file.readText(Charsets.ISO_8859_1)) {
                    throw GradleException("$file and openarc-core's Kotlin bindings are from different builds; $advice")
                }
            }
        }
        result.get().asFile.writeText(hash)
    }
}

val checkCore = tasks.register<CheckCore>("checkCore") {
    bindings.from(rustOutput.resolve("kotlin/uniffi/openarc_core/CoreInterface.kt"))
    app.from(fileTree(rustOutput.resolve("jni")) { include("*/*.so") })
    host.from(fileTree(rustOutput.resolve("host")))
    result = layout.buildDirectory.file("core-interface.txt")
}
tasks.named("preBuild") { dependsOn(checkCore) }

dependencies {
    implementation(libs.coroutines.android)
    testImplementation(libs.junit)
}
