package com.levochkaa.openarc.engine.chromium

import java.io.File
import java.io.IOException
import java.nio.charset.Charset
import java.util.zip.ZipEntry
import java.util.zip.ZipInputStream
import java.util.zip.ZipOutputStream
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ExtensionArchiveTest {
    @get:Rule
    val temporary = TemporaryFolder()

    private val folder get() = File(temporary.root.canonicalFile, "unpacked/one")

    private fun archive(vararg names: String, charset: Charset = Charsets.UTF_8) = temporary.newFile().apply {
        ZipOutputStream(outputStream(), charset).use { zip ->
            for (name in names) {
                zip.putNextEntry(ZipEntry(name))
                zip.write("{}".toByteArray())
                zip.closeEntry()
            }
        }
    }

    @Test
    fun `the folder of the topmost manifest is the extension`() {
        val archive = archive("mine/_locales/manifest.json", "mine/manifest.json", "mine/имя.js")
        assertEquals(folder.resolve("mine"), unpackExtension(archive, folder))
        assertEquals("{}", folder.resolve("mine/имя.js").readText())
    }

    @Test
    fun `names in another encoding make a damaged archive, and nothing of it stays`() {
        val archive = archive("manifest.json", "имя.js", charset = Charset.forName("windows-1251"))
        assertThrows(IOException::class.java) { unpackExtension(archive, folder) }
        assertFalse(folder.exists())

        // Java throws an IOException here by itself, Android does not.
        val asOnAndroid = { file: File ->
            object : ZipInputStream(file.inputStream()) {
                private var count = 0

                override fun getNextEntry() = if (count++ == 0) super.getNextEntry() else throw IllegalArgumentException("MALFORMED")
            }
        }
        assertThrows(IOException::class.java) { unpackExtension(archive, folder, asOnAndroid) }
        assertFalse(folder.exists())
    }

    @Test
    fun `an archive that climbs out or has no manifest leaves nothing`() {
        for (archive in listOf(archive("manifest.json", "../../out.js"), archive("page.html"))) {
            assertThrows(IOException::class.java) { unpackExtension(archive, folder) }
            assertFalse(folder.exists())
        }
        assertFalse(File(temporary.root, "out.js").exists())
    }
}
