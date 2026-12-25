package com.levochkaa.openarc.data.privacy

import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FilterListsTest {
    private fun file(text: String) = (text + "\n" + "#".repeat(1024)).toByteArray()

    @Test
    fun `each switch has its lists`() {
        assertEquals(listOf(MainList.EASY_LIST), MainList.of(setOf(Kind.ADS), listOf("en-US", "de")))
        assertEquals(
            listOf(MainList.EASY_LIST, MainList.EASY_PRIVACY, MainList.COOKIE_LIST),
            MainList.of(Kind.entries.toSet(), listOf("fr-FR")),
        )
        assertEquals(emptyList<MainList>(), MainList.of(emptySet(), listOf("ru-RU")))
    }

    @Test
    fun `a Russian reader gets the Russian ad list with ads alone`() {
        assertTrue(MainList.RU_AD_LIST in MainList.of(setOf(Kind.ADS), listOf("en-US", "ru-RU")))
        assertFalse(MainList.RU_AD_LIST in MainList.of(setOf(Kind.TRACKERS), listOf("ru-RU")))
    }

    @Test
    fun `an error page is no list`() {
        assertTrue(MainList.isList(("[Adblock Plus 2.0]\n" + "||ads.example^\n".repeat(1000)).toByteArray()))
        assertFalse(MainList.isList("[Adblock Plus 2.0]\n".toByteArray()))
        assertFalse(MainList.isList(("<html>" + " ".repeat(20_000)).toByteArray()))
        assertNull(ExtraList.MOBILE_ADS.filters(file("<html>")))
        assertNull(ExtraList.MOBILE_ADS.filters("! short".toByteArray()))
        assertNull(ExtraList.MOBILE_ADS.filters(ByteArray(2048) { ' '.code.toByte() }))
        assertEquals(file("! Title").toList(), ExtraList.MOBILE_ADS.filters(file("! Title"))?.toList())
    }

    @Test
    fun `a hosts file becomes filters`() {
        val hosts = file("# list\n127.0.0.1 localhost\n0.0.0.0 0.0.0.0\n0.0.0.0 Bet.example # note\n0.0.0.0\twww.casino.example\n0.0.0.0 nodot")
        assertEquals("||bet.example^\n||www.casino.example^", ExtraList.GAMBLING.filters(hosts)?.let { String(it) })
        assertNull(ExtraList.GAMBLING.filters(file("# nothing")))
    }

    @Test
    fun `extra lists follow the ads switch of a site, tracking the trackers, and popups their own`() {
        assertEquals(listOf(ExtraList.TRACKING), ExtraList.entries.filter { it.kind == Kind.TRACKERS })
        assertEquals(listOf(ExtraList.ANNOYANCES), ExtraList.entries.filter { it.kind == Kind.ANNOYANCES })
        assertTrue((ExtraList.entries - ExtraList.TRACKING - ExtraList.ANNOYANCES).all { it.kind == Kind.ADS })
    }

    @Test
    fun `a host set covers subdomains and nothing else`() {
        val set = HostSet(sequenceOf("adult.example", "deep.site.example"))
        for (host in listOf("adult.example", "www.adult.example", "A.B.Adult.Example.", "deep.site.example")) assertTrue(host, set.covers(host))
        for (host in listOf("notadult.example", "example", "site.example", "adult.example.org", "", "localhost")) assertFalse(host, set.covers(host))
    }
}
