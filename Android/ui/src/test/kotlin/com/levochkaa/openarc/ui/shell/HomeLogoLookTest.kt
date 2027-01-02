package com.levochkaa.openarc.ui.shell

import com.levochkaa.openarc.ui.settings.AppIcons
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Test

class HomeLogoLookTest {
    @Test
    fun `the home mark has colors of its own for every launcher icon`() {
        assertEquals(AppIcons.TITLES.keys, HomeLogoLook.ALL.keys)
        val looks = HomeLogoLook.ALL.values.map { listOf(it.outline, it.leg, it.arch, it.legLine, it.archLine) }
        assertEquals(looks.size, looks.toSet().size)
    }

    @Test
    fun `an unknown icon leaves the mark as the Original`() {
        assertSame(HomeLogoLook.ORIGINAL, HomeLogoLook.of("Original"))
        assertSame(HomeLogoLook.ORIGINAL, HomeLogoLook.of("Gone"))
        assertSame(HomeLogoLook.ORIGINAL, HomeLogoLook.of(null))
    }
}
