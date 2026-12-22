plugins {
    alias(libs.plugins.android.library)
    alias(libs.plugins.kotlin.serialization)
}

android { namespace = "com.levochkaa.openarc.data" }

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

// The filter lists that work until the first download, and the credits page, from the Mac app's resources.
abstract class CopyResources : DefaultTask() {
    @get:InputFiles
    @get:PathSensitive(PathSensitivity.NAME_ONLY)
    abstract val sources: ConfigurableFileCollection

    @get:OutputDirectory
    abstract val output: DirectoryProperty

    @TaskAction
    fun copy() {
        val folder = output.get().asFile
        folder.listFiles()?.forEach(File::delete)
        sources.forEach { it.copyTo(folder.resolve(it.name)) }
    }
}

val copyResources = tasks.register<CopyResources>("copyResources") {
    sources.from(
        fileTree(repository.resolve("Sources/Browser/Resources")) { include("filter-list-*.txt", "Credits.html") },
    )
}

androidComponents {
    onVariants { variant ->
        variant.sources.res?.addGeneratedSourceDirectory(writeStrings, WriteStrings::output)
        variant.sources.assets?.addGeneratedSourceDirectory(copyResources, CopyResources::output)
    }
}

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
