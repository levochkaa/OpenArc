package com.levochkaa.openarc.ui.search

import android.app.Activity
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.RectF
import android.view.View
import android.view.View.MeasureSpec
import android.widget.FrameLayout
import androidx.core.graphics.createBitmap
import com.levochkaa.openarc.ui.shell.AddressView
import com.levochkaa.openarc.ui.shell.SiteName
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.GraphicsMode

/** A closing panel gives way to the bar at once, so the site's name on it has to look the same by then. */
@RunWith(RobolectricTestRunner::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class BarNameTest {
    private val activity = Robolectric.buildActivity(Activity::class.java).setup().get()

    /** As it is, smaller, and cut at the start too. */
    private val sites = listOf("a.com", "developer.mozilla.org", "a-long-name.developers.cloudflare.com")

    private fun picture(view: View, width: Int): Bitmap {
        view.measure(MeasureSpec.makeMeasureSpec(width, MeasureSpec.EXACTLY), MeasureSpec.makeMeasureSpec(48, MeasureSpec.EXACTLY))
        view.layout(0, 0, width, 48)
        // The bar's capsule, in the middle of whatever is wider.
        return createBitmap(CAPSULE, 48).also {
            view.draw(Canvas(it).apply { translate((CAPSULE - width) / 2f, 0f) })
        }
    }

    private fun bar(site: String, isInsecure: Boolean = false) = picture(AddressView(activity).apply {
        title = site
        this.isInsecure = isInsecure
        color = SiteName.color(0f)
        openWidth = CAPSULE.toFloat()
    }, CAPSULE)

    private fun search(site: String, isInsecure: Boolean = false): Bitmap {
        val capsule = BarCapsule(activity).apply {
            isBare = true
            title = site
            this.isInsecure = isInsecure
        }
        FrameLayout(activity).addView(capsule)
        val start = (ROW - CAPSULE) / 2f
        capsule.setCapsule(RectF(start, 0f, start + CAPSULE, 48f), isBarDark = false)
        capsule.setShare(0f, plusAlpha = 1f)
        return picture(capsule, ROW)
    }

    private fun menu(site: String, share: Float) = picture(HostText(activity).apply {
        show("https://$site/", isScripted = false)
        setInk(Color.GRAY, SiteName.color(0f), Color.GRAY)
        setShare(share, CAPSULE.toFloat())
    }, MENU)

    @Test
    fun `search closes with the name the bar has`() {
        for (site in sites) assertTrue(site, search(site).sameAs(bar(site)))
    }

    /** Search out of New Tab draws the bar's own name, on a canvas as wide as the panel. */
    @Test
    fun `the name stands in its capsule on a wider canvas too`() {
        val name = AddressView(activity).apply {
            title = sites[0]
            color = SiteName.color(0f)
            openWidth = CAPSULE.toFloat()
        }
        val alone = picture(name, CAPSULE)
        val wide = createBitmap(CAPSULE * 2, 96).also { name.draw(Canvas(it).apply { translate(CAPSULE / 2f, 24f) }) }
        assertTrue(alone.sameAs(Bitmap.createBitmap(wide, CAPSULE / 2, 24, CAPSULE, 48)))
    }

    /** Under a finger the plus beside the name fades where it stands, and another comes in in the capsule's middle. */
    @Test
    fun `the lifted plus does not travel`() {
        val capsule = BarCapsule(activity).apply {
            isBare = true
            plusShift = 90f
        }
        FrameLayout(activity).addView(capsule)
        val start = (ROW - CAPSULE) / 2f
        capsule.setCapsule(RectF(start, 0f, start + CAPSULE, 48f), isBarDark = false)
        fun strength(bitmap: Bitmap, middle: Int) =
            (middle - 12..middle + 12).maxOf { x -> (12..36).maxOf { y -> Color.alpha(bitmap.getPixel(x, y)) } }
        for ((seat, isBeside) in listOf(0f to true, 0.2f to true, 0.35f to null, 0.6f to false, 1f to false)) {
            capsule.setLift(seat, 0f)
            capsule.setShare(0f, plusAlpha = 1f)
            val picture = picture(capsule, ROW)
            assertEquals("beside at $seat", isBeside == true, strength(picture, CAPSULE / 2 + 90) > 40)
            assertEquals("middle at $seat", isBeside == false, strength(picture, CAPSULE / 2) > 40)
        }
    }

    @Test
    fun `search closes with the lock of a site over plain http`() {
        for (site in sites) assertTrue(site, search(site, isInsecure = true).sameAs(bar(site, isInsecure = true)))
    }

    @Test
    fun `the page menu closes with the name the bar has`() {
        for (site in sites) assertTrue(site, menu(site, 0f).sameAs(bar(site)))
        // Open, it has a size and a room of its own.
        assertFalse(menu(sites[1], 1f).sameAs(bar(sites[1])))
    }

    @Test
    fun `only the bar's own name goes on into the page menu`() {
        val host = HostText(activity)
        host.show("https://example.com/", isScripted = false)
        assertTrue(host.goesOn("example.com", CAPSULE.toFloat()))
        assertFalse(host.goesOn(null, CAPSULE.toFloat()))
        assertFalse(host.goesOn("example.org", CAPSULE.toFloat()))
        // Not secure, the row says so in words and the bar with a lock.
        host.show("http://example.com/", isScripted = false)
        assertFalse(host.goesOn("example.com", CAPSULE.toFloat()))
        // Neither has a name on an empty page.
        host.show("about:blank", isScripted = false)
        assertFalse(host.goesOn("", CAPSULE.toFloat()))
    }

    private companion object {
        const val CAPSULE = 244
        const val ROW = 380
        const val MENU = 204
    }
}
