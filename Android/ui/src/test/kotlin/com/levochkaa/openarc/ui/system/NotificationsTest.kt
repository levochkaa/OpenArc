package com.levochkaa.openarc.ui.system

import android.Manifest
import android.app.Activity
import android.content.pm.PackageManager
import androidx.activity.ComponentActivity
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
class NotificationsTest {
    private var activity = window()
    private var steps = 0

    private fun window() = Robolectric.buildActivity(ComponentActivity::class.java).setup().get()

    private fun ask(reason: String = "update") = Notifications.ask(activity, reason) { steps++ }

    @Suppress("DEPRECATION") // What Android itself calls.
    private fun answer(result: Int) {
        val request = shadowOf(activity).lastRequestedPermission
        assertEquals(listOf(Manifest.permission.POST_NOTIFICATIONS), request.requestedPermissions.toList())
        activity.onRequestPermissionsResult(request.requestCode, request.requestedPermissions, intArrayOf(result))
    }

    @Test
    @Config(sdk = [33])
    fun theStepWaitsForTheAnswerAndGoesOnAfterANo() {
        ask()
        assertEquals(0, steps)
        answer(PackageManager.PERMISSION_DENIED)
        assertEquals(1, steps)
        // Asked once: the next step goes at once.
        ask()
        assertEquals(2, steps)
    }

    @Test
    @Config(sdk = [33])
    fun aNoToDownloadsLeavesTheUpdateItsQuestion() {
        ask("asked")
        answer(PackageManager.PERMISSION_DENIED)
        activity = window()
        ask("update")
        assertEquals(1, steps)
        answer(PackageManager.PERMISSION_GRANTED)
        assertEquals(2, steps)
    }

    @Test
    @Config(sdk = [33])
    fun anAllowedAppAsksNothing() {
        shadowOf(activity.application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        ask()
        assertEquals(1, steps)
        assertNull(shadowOf(activity as Activity).lastRequestedPermission)
    }

    @Test
    @Config(sdk = [32])
    fun anOlderAndroidHasNoQuestion() {
        ask()
        assertEquals(1, steps)
        assertNull(shadowOf(activity as Activity).lastRequestedPermission)
    }
}
