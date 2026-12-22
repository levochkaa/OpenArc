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
    @get:InputFiles abstract val libraries: ListProperty<File>
    /** The modules whose Chromium version the APK takes. */
    @get:Input abstract val chromium: ListProperty<String>
    @get:OutputDirectory abstract val folder: DirectoryProperty

    @TaskAction
    fun export() {
        val folder = folder.get().asFile
        folder.deleteRecursively()
        folder.mkdirs()
        names.get().zip(libraries.get()).forEach { (name, file) -> file.copyTo(folder.resolve("$name.${file.extension}")) }
        val modules = chromium.get().sorted().joinToString { "\"$it\"" }
        folder.resolve("app.json").writeText(
            """{"versionName": "${versionName.get()}", "versionCode": "${versionCode.get()}", "chromium": [$modules]}""" + "\n",
        )
    }
}

androidComponents.onVariants(androidComponents.selector().withBuildType("release")) { variant ->
    val brought = engineFolder.resolve("libraries.txt").readLines().toSet()
    val artifacts = variant.runtimeConfiguration.incoming.artifactView {
        attributes.attribute(ArtifactTypeDefinition.ARTIFACT_TYPE_ATTRIBUTE, "aar-or-jar")
    }.artifacts.resolvedArtifacts
    val modules = artifacts.map { all ->
        all.mapNotNull { (it.id.componentIdentifier as? ModuleComponentIdentifier)?.run { "$group:$module" } }
            .filter { it in brought }
    }
    val ours = artifacts.map { all ->
        all.mapNotNull { artifact ->
            val name = when (val id = artifact.id.componentIdentifier) {
                is ProjectComponentIdentifier -> id.projectPath.removePrefix(":")
                is ModuleComponentIdentifier -> "${id.group}:${id.module}".takeIf { it !in brought }
                else -> null
            }
            name?.let { it.replace(Regex("[^A-Za-z0-9]"), "_") to artifact.file }
        }
    }
    tasks.register<ExportApp>("exportApp") {
        versionName = providers.gradleProperty("openarc.versionName")
        versionCode = providers.gradleProperty("openarc.versionCode")
        folder = layout.buildDirectory.dir("export")
        chromium = modules
        names = ours.map { list -> listOf("app_chromium") + list.map { it.first } }
        libraries = variant.artifacts.get(com.android.build.api.artifact.SingleArtifact.AAR).zip(ours) { app, list ->
            listOf(app.asFile) + list.map { it.second }
        }
    }
}
