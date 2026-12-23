package com.levochkaa.openarc.data.system

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class PasswordHintRulesTest {
    private val preferences = ApplicationProvider.getApplicationContext<Context>().getSharedPreferences("hints", Context.MODE_PRIVATE)

    @Test
    fun `once a launch and three times in all`() {
        val launches = List(5) { PasswordHintRules(preferences).run { listOf(claim(), claim()) } }
        assertEquals(List(3) { listOf(true, false) } + List(2) { listOf(false, false) }, launches)
    }
}
