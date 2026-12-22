package com.levochkaa.openarc.data.system

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import java.time.Duration
import java.time.Instant
import java.time.ZoneId
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner

@RunWith(RobolectricTestRunner::class)
class ReviewRulesTest {
    private val preferences = ApplicationProvider.getApplicationContext<Context>().getSharedPreferences("review", Context.MODE_PRIVATE)
    private val start = Instant.parse("2026-03-01T10:00:00Z")

    private fun rules(version: String = "1.0") = ReviewRules(preferences, version, ZoneId.of("UTC"))

    private fun day(number: Long) = start + Duration.ofDays(number)

    @Test
    fun `it takes three different days`() {
        repeat(5) { rules().recordActiveDay(start + Duration.ofHours(it.toLong())) }
        rules().recordActiveDay(day(1))
        assertFalse(rules().claimRequest(day(1)))
        rules().recordActiveDay(day(9))
        assertTrue(rules().claimRequest(day(9)))
    }

    @Test
    fun `once per version and not within 125 days`() {
        for (number in 0L..2) rules().recordActiveDay(day(number))
        assertFalse(rules("").claimRequest(day(2)))
        assertTrue(rules().claimRequest(day(2)))
        assertFalse(rules().claimRequest(day(400)))
        assertFalse(rules("1.1").claimRequest(day(126)))
        assertTrue(rules("1.1").claimRequest(day(127)))
    }

    @Test
    fun `a visit to the store counts as a request`() {
        for (number in 0L..2) rules().recordActiveDay(day(number))
        rules().recordRequest(day(3))
        assertFalse(rules("1.1").claimRequest(day(4)))
    }
}
