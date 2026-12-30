package com.levochkaa.openarc.ui.system

import android.content.Context
import android.content.pm.PackageManager
import android.os.UserManager
import androidx.test.core.app.ApplicationProvider
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf

@RunWith(RobolectricTestRunner::class)
class PasswordManagerTest {
    private val context = ApplicationProvider.getApplicationContext<Context>()

    /** Asking the service itself can keep the main thread for seconds, so the device's own answers decide. */
    @Test
    fun `it is offered where the device has it and nothing forbids it`() {
        val packages = shadowOf(context.packageManager)
        packages.setSystemFeature(PackageManager.FEATURE_AUTOFILL, false)
        assertEquals(false, PasswordManager.isAvailable(context))
        packages.setSystemFeature(PackageManager.FEATURE_AUTOFILL, true)
        assertEquals(true, PasswordManager.isAvailable(context))
        val users = shadowOf(context.getSystemService(UserManager::class.java))
        @Suppress("DEPRECATION")
        users.setUserRestriction(android.os.Process.myUserHandle(), UserManager.DISALLOW_AUTOFILL, true)
        assertEquals(false, PasswordManager.isAvailable(context))
    }
}
