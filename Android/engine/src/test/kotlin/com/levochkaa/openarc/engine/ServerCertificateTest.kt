package com.levochkaa.openarc.engine

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class ServerCertificateTest {
    @Test
    fun `the engine's words are read`() {
        assertEquals(
            ServerCertificate(listOf("example.com", "*.example.com"), "R12, Let's Encrypt", listOf("192.0.2.1")),
            ServerCertificate.fromJson(
                """{"names":["example.com","*.example.com"],"issuer":"R12, Let's Encrypt","addresses":["192.0.2.1"]}""",
            ),
        )
        assertEquals(ServerCertificate(emptyList(), "", emptyList()), ServerCertificate.fromJson("{}"))
        assertNull(ServerCertificate.fromJson("not json"))
    }

    @Test
    fun `a server's names cannot break the lines or turn the text`() {
        val certificate = ServerCertificate.fromJson("""{"names":["a\n\u202eb\u2028c","\u200b"],"issuer":"${"x".repeat(200)}"}""")
        assertEquals(listOf("abc"), certificate?.names)
        assertEquals("x".repeat(80) + "…", certificate?.issuer)
    }
}
