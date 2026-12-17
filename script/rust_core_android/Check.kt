// Check.kt: calls openarc-core from the JVM through its Kotlin bindings, as the Android app will.

import java.security.MessageDigest
import uniffi.openarc_core.*

private fun check(condition: Boolean, message: String) {
    if (!condition) {
        System.err.println("FAIL: $message")
        kotlin.system.exitProcess(1)
    }
}

private fun varint(value: Long): ByteArray {
    var rest = value
    val bytes = mutableListOf<Byte>()
    do {
        var byte = (rest and 0x7F).toInt()
        rest = rest ushr 7
        if (rest != 0L) byte = byte or 0x80
        bytes.add(byte.toByte())
    } while (rest != 0L)
    return bytes.toByteArray()
}

private fun field(number: Long, value: ByteArray) = varint(number shl 3 or 2) + varint(value.size.toLong()) + value

/** Accepts every signature and keeps the digests it was asked about. */
private class AcceptingVerifier : CoreSignatureVerifier {
    val digests = mutableListOf<ByteArray>()

    override fun verifyRsa(key: ByteArray, signature: ByteArray, digest: ByteArray): Boolean {
        digests.add(digest)
        return true
    }

    override fun verifyEcdsa(key: ByteArray, signature: ByteArray, digest: ByteArray): Boolean {
        digests.add(digest)
        return true
    }
}

fun main() {
    // Strings and lists.
    check(coreAgentDiff("a\nb", "a\nc") == "  a\n- b\n+ c", "agent diff")
    check(coreToolbarItems(listOf("back", "nope", "back", "flexibleSpace", "flexibleSpace"), listOf()) ==
        listOf("back", "flexibleSpace", "flexibleSpace"), "toolbar items")
    check(coreSearchNormalized("Café") == "cafe", "search normalization")

    // Records and bytes.
    val manifest = coreExtensionManifest("""{"name": "Kotlin", // a comment
        "manifest_version": 3, "permissions": ["tabs", "proxy"]}""".toByteArray())
    check(manifest?.name == "Kotlin" && manifest.unsupportedFeatures == listOf("Proxy settings"), "manifest")

    // A callback interface the platform implements: a CRX whose signature this verifier accepts.
    val key = "publisher key".toByteArray()
    val id = MessageDigest.getInstance("SHA-256").digest(key).copyOf(16)
    val header = field(2, field(1, key) + field(2, "signature".toByteArray())) + field(10000, field(1, id))
    val archive = byteArrayOf(0x50, 0x4B, 0x03, 0x04) + "files".toByteArray()
    val size = header.size
    val crx = "Cr24".toByteArray() + byteArrayOf(3, 0, 0, 0) +
        byteArrayOf(size.toByte(), (size shr 8).toByte(), (size shr 16).toByte(), (size shr 24).toByte()) +
        header + archive
    val verifier = AcceptingVerifier()
    val crxPackage = coreCrxVerify(crx, null, null, verifier)
    check(crxPackage.extensionId == coreCrxExtensionId(key), "crx id")
    check(crx.copyOfRange(crxPackage.archiveOffset.toInt(), crx.size).contentEquals(archive), "crx archive")
    check(verifier.digests.size == 1 && verifier.digests[0].size == 32, "crx digest")

    // Errors.
    val refused = try {
        coreCrxVerify("PK".toByteArray(), null, null, verifier)
        false
    } catch (error: CoreExtensionPackageException.NotCrx) {
        true
    }
    check(refused, "crx error")

    // Objects.
    val tree = coreAgentTree("""{"nodes": [{"nodeId": "1", "role": {"value": "button"}, "name": {"value": "Go"},
        "backendDOMNodeId": 7}]}""")
    val outline = coreAgentOutline(tree!!, listOf(), false, listOf(), null, listOf())
    check(outline?.text == "- button \"Go\" [ref=e1]", "agent outline")

    println("Kotlin bindings call openarc-core: OK")
}
