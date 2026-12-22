plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.roborazzi)
}

android {
    namespace = "com.levochkaa.openarc.ui"
    buildFeatures.viewBinding = false
}

// The strings the code names, from the iOS and Mac tables (script/android_strings.py).
abstract class WriteStrings @Inject constructor(private val exec: ExecOperations) : DefaultTask() {
    @get:InputFile
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val script: RegularFileProperty

    @get:InputFiles
    @get:PathSensitive(PathSensitivity.RELATIVE)
    abstract val sources: ConfigurableFileCollection

    @get:OutputDirectory
    abstract val output: DirectoryProperty

    @TaskAction
    fun write() {
        exec.exec { commandLine("python3", script.get().asFile.path, "--out", output.get().asFile.path) }
    }
}

val repository = rootDir.resolve("..")
val writeStrings = tasks.register<WriteStrings>("writeStrings") {
    script = repository.resolve("script/android_strings.py")
    sources.from(
        fileTree(repository.resolve("Sources")) { include("**/*.lproj/*.strings") },
        fileTree(rootDir) {
            include("*/src/**/*.kt", "*/src/**/*.xml", "strings/*.json")
        },
    )
}

androidComponents {
    onVariants { variant ->
        variant.sources.res?.addGeneratedSourceDirectory(writeStrings, WriteStrings::output)
    }
}

dependencies {
    api(project(":data"))
    api(libs.activity)
    api(libs.lifecycle.runtime)
    implementation(libs.core.ktx)
    implementation(libs.recyclerview)
    implementation(libs.window)
    testImplementation(libs.junit)
    testImplementation(libs.robolectric)
    testImplementation(libs.roborazzi)
    testImplementation(libs.androidx.test.core)
    testImplementation(libs.androidx.test.junit)
    testImplementation(libs.coroutines.test)
    testImplementation(libs.window.testing)
}
