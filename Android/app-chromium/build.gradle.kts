import com.android.build.api.artifact.SingleArtifact
import org.gradle.api.artifacts.component.ModuleComponentIdentifier
import org.gradle.api.artifacts.component.ProjectComponentIdentifier

// The app people install, but for Chromium: a library, which Chromium's own build puts into the APK together with the
// engine (`script/chrome_engine.sh app`, docs/android-engine.md).
plugins { alias(libs.plugins.android.library) }

android { namespace = "com.levochkaa.openarc.app" }

val engineFolder = rootDir.resolve("../ThirdParty/chrome-engine-android")

dependencies {
    implementation(project(":browser"))
    implementation(project(":engine-chromium"))
    compileOnly(files(engineFolder.resolve("api.jar")))
    compileOnly(libs.appcompat)
}

/** Everything the APK needs next to Chromium: this module, those it uses and the libraries Chromium does not have. */
abstract class ExportApp : DefaultTask() {
    @get:Input abstract val versionName: Property<String>
    @get:Input abstract val versionCode: Property<String>
    @get:Input abstract val names: ListProperty<String>
    @get:InputFiles abstract val files: ListProperty<File>
    /** The modules whose Chromium version the APK takes. */
    @get:Input abstract val chromium: ListProperty<String>
    @get:OutputDirectory abstract val folder: DirectoryProperty

    @TaskAction
    fun export() {
        val folder = folder.get().asFile
        folder.deleteRecursively()
        folder.mkdirs()
        names.get().zip(files.get()).forEach { (name, file) -> file.copyTo(folder.resolve("$name.${file.extension}")) }
        val modules = chromium.get().sorted().joinToString { "\"$it\"" }
        folder.resolve("app.json").writeText(
            """{"versionName": "${versionName.get()}", "versionCode": "${versionCode.get()}", "chromium": [$modules]}""" + "\n",
        )
    }
}

/** The modules the app is made of, and their whole .aar files. */
val appModules = listOf("browser", "core", "data", "device-ai", "engine", "engine-chromium", "play-billing", "ui")
val moduleFiles = configurations.dependencyScope("moduleFiles").get()
val moduleFilesPath = configurations.resolvable("moduleFilesPath") { extendsFrom(moduleFiles) }.get()

dependencies { appModules.forEach { moduleFiles(project(":$it", "aar")) } }

androidComponents.onVariants(androidComponents.selector().withBuildType("release")) { variant ->
    val list = layout.projectDirectory.file(engineFolder.resolve("libraries.txt").path)
    // Read this way, a new list from the engine is noticed by the configuration cache.
    val brought = providers.fileContents(list).asText.get().lines().toSet()
    fun artifacts(type: String) = variant.runtimeConfiguration.incoming.artifactView {
        attributes.attribute(ArtifactTypeDefinition.ARTIFACT_TYPE_ATTRIBUTE, type)
    }.artifacts.resolvedArtifacts
    fun ResolvedArtifactResult.module() = (id.componentIdentifier as? ModuleComponentIdentifier)?.run { "$group:$module" }

    // As a jar everything comes; as an .aar only the libraries that are one.
    val jars = artifacts("jar")
    val expected = appModules.toSet()
    val libraries = jars.zip(artifacts("aar")) { jars, aars ->
        val used = jars.mapNotNull { (it.id.componentIdentifier as? ProjectComponentIdentifier)?.projectPath?.drop(1) }
        check(used.toSet() == expected) { "app-chromium uses the modules $used, but exports $expected" }
        val whole = aars.associate { it.module() to it.file }
        jars.mapNotNull { jar -> jar.module()?.let { it to (whole[it] ?: jar.file) } }.filter { (module, _) -> module !in brought }
    }
    val own = moduleFilesPath.incoming.artifacts.resolvedArtifacts.map { all ->
        all.map { (it.id.componentIdentifier as ProjectComponentIdentifier).projectPath to it.file }
    }
    val app = variant.artifacts.get(SingleArtifact.AAR).map { listOf(":app-chromium" to it.asFile) }
    val exported = app.zip(own) { first, second -> first + second }.zip(libraries) { first, second -> first + second }
    tasks.register<ExportApp>("exportApp") {
        versionName = providers.gradleProperty("openarc.versionName")
        versionCode = providers.gradleProperty("openarc.versionCode")
        folder = layout.buildDirectory.dir("export")
        chromium = jars.map { all -> all.mapNotNull { it.module() }.filter { it in brought } }
        names = exported.map { all -> all.map { (name, _) -> name.trim(':').replace(Regex("[^A-Za-z0-9]"), "_") } }
        files = exported.map { all -> all.map { it.second } }
    }
}
