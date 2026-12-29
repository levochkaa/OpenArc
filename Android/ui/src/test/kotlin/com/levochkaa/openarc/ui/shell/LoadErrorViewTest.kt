package com.levochkaa.openarc.ui.shell

import com.levochkaa.openarc.engine.PageError
import com.levochkaa.openarc.engine.ServerCertificate
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class LoadErrorViewTest {
    @Test
    fun `a certificate error names the site and the reason`() {
        val error = PageError(PageError.Kind.CERTIFICATE, "net::ERR_CERT_COMMON_NAME_INVALID", -200)
        assertEquals(
            "www.example.com\nERR_CERT_COMMON_NAME_INVALID",
            LoadErrorView.details(error, "https://www.example.com:8443/path?token=1"),
        )
    }

    @Test
    fun `a certificate that came is named with its issuer and the server`() {
        val names = listOf("badssl.com", "*.badssl.com", "a.example", "b.example", "c.example")
        val certificate = ServerCertificate(names, "R12, Let's Encrypt", listOf("192.0.2.1", "2001:db8::1"))
        assertEquals(
            "wrong.host.badssl.com\nERR_CERT_COMMON_NAME_INVALID\nSAN: badssl.com, *.badssl.com, a.example +2\n" +
                "CA: R12, Let's Encrypt\nIP: 192.0.2.1, 2001:db8::1",
            LoadErrorView.details(
                PageError(PageError.Kind.CERTIFICATE, "net::ERR_CERT_COMMON_NAME_INVALID", -200, certificate),
                "https://wrong.host.badssl.com/",
            ),
        )
        assertEquals(
            "example.com\nCA: Test",
            LoadErrorView.details(
                PageError(PageError.Kind.CERTIFICATE, certificate = ServerCertificate(emptyList(), "Test", emptyList())),
                "https://example.com/",
            ),
        )
    }

    @Test
    fun `what is not known leaves no empty line`() {
        assertEquals("example.com", LoadErrorView.details(PageError(PageError.Kind.CERTIFICATE), "https://example.com/"))
        assertEquals("ERR_CERT_REVOKED", LoadErrorView.details(PageError(PageError.Kind.CERTIFICATE, "net::ERR_CERT_REVOKED"), null))
    }

    @Test
    fun `other errors keep their words alone`() {
        assertEquals("", LoadErrorView.details(PageError(PageError.Kind.TIMED_OUT, "net::ERR_TIMED_OUT", -7), "https://example.com/"))
    }
}
