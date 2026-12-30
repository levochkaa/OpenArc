package com.levochkaa.openarc.check

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SilentNotificationsTest {
    /** A proxy that answered null for a number would end the app as apksim's own service does. */
    @Test
    fun `a call that did nothing answers with what its type allows`() {
        assertEquals(true, SilentNotifications.nothing(Boolean::class.javaPrimitiveType!!))
        assertEquals(0, SilentNotifications.nothing(Int::class.javaPrimitiveType!!))
        assertEquals(0L, SilentNotifications.nothing(Long::class.javaPrimitiveType!!))
        assertNull(SilentNotifications.nothing(Void.TYPE))
        assertNull(SilentNotifications.nothing(List::class.java))
    }
}
