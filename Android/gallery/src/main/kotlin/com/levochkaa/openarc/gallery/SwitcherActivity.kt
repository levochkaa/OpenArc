package com.levochkaa.openarc.gallery

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.graphics.Bitmap
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.core.view.doOnLayout
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.shell.BarView
import com.levochkaa.openarc.ui.shell.StackPose
import com.levochkaa.openarc.ui.shell.SwitcherStage
import com.levochkaa.openarc.ui.switcher.TabSwitcher
import com.levochkaa.openarc.ui.switcher.Thumbnails
import java.util.UUID

/**
 * The tab switcher over painted pages with the real bar. `--ei tabs 40` sets how many tabs, `--es layout grid|cards`,
 * `--ez private true` adds a private one, `--ez open true` opens the switcher at once, `--ei slow 10` slows it down.
 * `--ei pinch 70 --ei shift 200` holds the page pinched to 70 percent and moved by 200 pixels, `--ez release true` lets go of it,
 * `--ez chat true` adds a chat.
 */
class SwitcherActivity : ComponentActivity(), SwitcherStage {
    private lateinit var shell: FakeShell
    private lateinit var bar: BarView
    private lateinit var switcher: TabSwitcher
    private lateinit var thumbnails: Thumbnails
    override lateinit var flights: FrameLayout

    private val back = object : WindowView.Overlay {
        override val view: View get() = switcher

        override fun onBack(): Boolean {
            switcher.close(null)
            return true
        }

        override fun onBackProgress(progress: Float?) = switcher.setBackProgress(progress)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        if (intent.hasExtra("slow")) slow(intent.getIntExtra("slow", 1).toFloat())
        FakeShell.start(this) { shell ->
            this.shell = shell
            intent.getStringExtra("layout")?.let { shell.services.settings.tabLayout.value = it }
            val window = shell.window
            thumbnails = shell.services.thumbnails
            switcher = TabSwitcher(this, shell, thumbnails).also { it.stage = this }
            bar = BarView(this, window.content)
            flights = FrameLayout(this)
            window.chrome.addView(bar, frame(MATCH, WRAP, Gravity.BOTTOM))
            window.chrome.addView(flights, frame())
            window.onEdges(bar) {
                bar.layoutParams = bar.layoutParams.apply { height = BarView.height(it.bars.bottom / dp(1f), it.gestures.bottom / dp(1f), false).toInt().let(::dp) }
                bar.sideInsets = it.bars.left to it.bars.right
            }
            bar.tabStack.setOnClickListener { open() }
            bar.newTab.setOnClickListener {
                shell.workspace.newTab()
                if (switcher.parent != null) switcher.close(shell.workspace.state.value.selectedTabId)
            }
            shell.onShow = { screen ->
                shell.toast("show $screen")
                if (screen is ShellScreen.Search) fill(1)
            }
            window.content.doOnLayout { it.post { fill(intent.getIntExtra("tabs", 12)) } }
        }
    }

    /** The system's setting for developers, which an app cannot change for itself in a public way. */
    @SuppressLint("DiscouragedPrivateApi", "SoonBlockedPrivateApi")
    private fun slow(scale: Float) {
        ValueAnimator::class.java.getDeclaredMethod("setDurationScale", Float::class.javaPrimitiveType).invoke(null, scale)
    }

    private fun fill(count: Int) {
        val workspace = shell.workspace
        val pages = workspace.engine as FakePageEngine
        pages.isInstant = true
        workspace.closeTabs(workspace.state.value.tabs.map { it.id })
        val sites = FakePage.TITLES.keys.toList()
        repeat(count) { workspace.submitInNewTab("https://" + if (it == 1 && count > 3) "fail.example" else sites[(it * 5) % sites.size]) }
        if (intent.getBooleanExtra("private", false)) workspace.submitInNewTab("https://weather.com", isPrivate = true)
        if (intent.getBooleanExtra("chat", false)) {
            val chat = UUID.randomUUID().toString()
            shell.services.ai.chats.open(chat).ask("How many hearts does an octopus have?")
            workspace.openChat(chat)
        }
        workspace.state.value.tabs.getOrNull(count - 2)?.let { workspace.selectTab(it.id) }
        pages.isInstant = false
        // Without pictures the cards show how they look before the first one is drawn.
        if (intent.getBooleanExtra("pictures", true)) {
            for (tab in workspace.state.value.tabs) thumbnails.capture(tab, workspace, shell.window.width / 2)
        }
        flights.postDelayed({
            showStack()
            if (intent.getBooleanExtra("open", false)) open()
            if (intent.hasExtra("pinch")) pinch(intent.getIntExtra("pinch", 100) / 100f, intent.getIntExtra("shift", 0).toFloat())
        }, 600)
    }

    private fun showStack() {
        val state = shell.workspace.state.value
        val others = state.switcherTabs.reversed().filter { it.id != state.selectedTabId }
        bar.tabStack.setPictures(others.getOrNull(0)?.let { thumbnails.image(it.id) }, others.getOrNull(1)?.let { thumbnails.image(it.id) })
    }

    private fun pinch(scale: Float, shift: Float) {
        show()
        val (x, y) = switcher.rootView.let { it.width / 2f to it.height / 2f }
        switcher.beginPinch(x, y)
        // The page may not have its size yet.
        switcher.postDelayed({ switcher.pinch(scale, x + shift, y) }, 300)
        if (intent.getBooleanExtra("release", false)) switcher.postDelayed({ switcher.endPinch(cancelled = false) }, 1200)
    }

    private fun open() {
        if (switcher.parent != null) {
            if (switcher.reopen()) bar.setDark(true)
            return
        }
        show()
        switcher.open()
    }

    private fun show() {
        val state = shell.workspace.state.value
        picture = null
        state.selectedTab?.let { shell.workspace.snapshot(it.id, null, shell.window.width) { bitmap -> picture = bitmap } }
        shell.window.content.addView(switcher, frame())
        shell.window.shellBack = back
        bar.setDark(true)
    }

    private var picture: Bitmap? = null
    override val pagePicture: Bitmap? get() = picture

    override fun stackCard(slot: Int): StackPose {
        val pose = bar.tabStack.pose(slot)
        val x = bar.left + bar.tabStack.left
        val y = bar.top + bar.tabStack.top
        return StackPose(pose.x + x, pose.y + y, pose.width, pose.height, pose.angle, pose.radius)
    }

    override fun hideStackCards(front: Boolean, back: Boolean) = bar.tabStack.hide(front, back)

    override fun setBarShare(share: Float, keepsMaterial: Boolean) = bar.setSwitcherShare(share, keepsMaterial)

    override fun willLand(tabId: String?) {
        showStack()
        bar.setDark(false)
    }

    override fun didClose() {
        (switcher.parent as? ViewGroup)?.removeView(switcher)
        shell.window.shellBack = null
        bar.tabStack.hide(front = false, back = false)
        showStack()
    }
}
