package com.levochkaa.openarc.gallery

import android.content.ClipData
import android.content.ClipboardManager
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.RectF
import android.os.Bundle
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import androidx.activity.ComponentActivity
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.isVisible
import com.levochkaa.openarc.ui.ShellScreen
import com.levochkaa.openarc.ui.kit.GlassStyle
import com.levochkaa.openarc.ui.kit.GlassView
import com.levochkaa.openarc.ui.kit.MATCH
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.symbolButton
import com.levochkaa.openarc.ui.search.FindBar
import com.levochkaa.openarc.ui.search.PagePanel
import com.levochkaa.openarc.ui.search.SearchPanel
import com.levochkaa.openarc.ui.search.SiteSearchScreen
import com.levochkaa.openarc.ui.shell.BarPanel
import com.levochkaa.openarc.ui.shell.SearchHost
import kotlin.math.max

/**
 * `--es show search|menu|find|sites`, `--es text QUERY`, `--ez private true`, `--ez light true` for a light bar,
 * `--es copied TEXT` puts a text on the clipboard first, `--ei share 50` stops the opening there, `--ei keyboard 300` is
 * the room a keyboard would take, in dp.
 */
class SearchActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        FakeShell.start(this) { PanelStage(this, it).start() }
    }
}

/** A stand-in for the shell: a bar with New Tab and the page menu, and the glass that rises out of it. */
private class PanelStage(private val activity: SearchActivity, private val shell: FakeShell) : SearchHost, WindowView.Overlay {
    private val window = shell.window
    private val isDark = !activity.intent.getBooleanExtra("light", false)
    private val stage = object : FrameLayout(activity) {
        override fun onConfigurationChanged(newConfig: Configuration) {
            super.onConfigurationChanged(newConfig)
            post(::place)
        }

        override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
            post(::place)
        }
    }
    private val bar = FrameLayout(activity)
    private val plus = View(activity).apply {
        background = rounded(if (isDark) 0x1FFFFFFF else 0x1A000000, dp(22f))
        setOnClickListener { search("", isPrivate = false) }
    }
    private val glass = GlassView(activity).apply {
        backdrop = window.content
        setCorners(dp(36f), 0f)
        isVisible = false
        isClickable = true
    }
    private val panel = SearchPanel(activity, shell).also { it.host = this }
    private val menu = PagePanel(activity, shell).also { it.onHeightChange = ::place }
    private val find = FindBar(activity, shell).also { it.onClosed = { bar.isVisible = true } }
    private var open: BarPanel? = null
    private val stop = activity.intent.getIntExtra("share", 100) / 100f
    private val motion = SpringValue(0f, ::show)

    override val view: View get() = stage

    fun start() {
        val barGlass = GlassView(activity).apply {
            backdrop = window.content
            style = if (isDark) GlassStyle.barDark else GlassStyle.barLight
        }
        bar.addView(barGlass, frame())
        bar.addView(plus, frame(activity.dp(96), activity.dp(44), Gravity.TOP or Gravity.CENTER_HORIZONTAL).apply { topMargin = activity.dp(8) })
        bar.addView(
            activity.symbolButton("chevron.up", 16f, "Menu", color = { if (isDark) Color.WHITE else Color.BLACK }) { menu() },
            frame(activity.dp(48), activity.dp(48), Gravity.TOP or Gravity.END).apply {
                topMargin = activity.dp(6)
                marginEnd = activity.dp(12)
            },
        )
        stage.addView(bar, frame(height = WRAP, gravity = Gravity.BOTTOM))
        stage.addView(glass, frame(MATCH, MATCH))
        stage.addView(find, frame(height = WRAP, gravity = Gravity.BOTTOM))
        window.chrome.addView(stage, frame())
        window.onEdges(stage) { place() }
        window.shellBack = this
        shell.onShowPage = { close() }
        shell.onShow = { screen ->
            when (screen) {
                is ShellScreen.Search -> search(screen.text, screen.isPrivate)
                ShellScreen.PageMenu -> menu()
                ShellScreen.Find -> find()
                else -> shell.toast("show $screen")
            }
        }
        val intent = activity.intent
        intent.getStringExtra("copied")?.let {
            activity.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText("", it))
        }
        val keyboard = activity.dp(intent.getIntExtra("keyboard", 0))
        if (keyboard > 0) {
            val insets = WindowInsetsCompat.Builder().setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, keyboard))
                .setVisible(WindowInsetsCompat.Type.ime(), true).build()
            stage.postDelayed({ ViewCompat.dispatchApplyWindowInsets(window, insets) }, 1000)
        }
        stage.postDelayed({
            when (intent.getStringExtra("show")) {
                "search" -> search(intent.getStringExtra("text").orEmpty(), intent.getBooleanExtra("private", false))
                "menu" -> menu()
                "find" -> find()
                "sites" -> Sheet.show(activity, SiteSearchScreen(activity, shell))
            }
        }, 300)
    }

    private fun search(text: String, isPrivate: Boolean) {
        panel.prepare(text, replacesPage = text.isNotEmpty(), isPrivate = isPrivate)
        rise(panel)
        panel.focus()
    }

    private fun menu() = rise(menu)

    private fun find() {
        close()
        bar.isVisible = false
        find.open(isDark = find.context.isNight)
    }

    private fun rise(new: BarPanel) {
        open?.onClosed()
        glass.removeAllViews()
        open = new
        val capsule = RectF(
            plus.left.toFloat(), plus.top.toFloat(), plus.right.toFloat(), plus.bottom.toFloat(),
        )
        new.setCapsule(capsule, isDark)
        glass.style = if (isDark) GlassStyle.panel else if (new === menu) GlassStyle.barLight else GlassStyle.panelLight
        glass.addView(new.view, frame())
        glass.isVisible = true
        place()
        motion.snapTo(0f)
        motion.animateTo(stop, Spring(0.4f, 0f), threshold = 0.002f)
    }

    private fun close() {
        if (open == null) return
        window.hideKeyboard()
        motion.animateTo(0f, Spring(0.35f), threshold = 0.002f) {
            open?.onClosed()
            open = null
            glass.removeAllViews()
            glass.isVisible = false
            bar.alpha = 1f
        }
    }

    /** The glass is as high as the open panel; opening slides it up. */
    private fun place() {
        val edges = window.edges
        bar.layoutParams = (bar.layoutParams as? FrameLayout.LayoutParams)?.apply { height = activity.dp(60) + edges.bars.bottom } ?: return
        (find.layoutParams as FrameLayout.LayoutParams).bottomMargin = edges.keyboard
        val full = stage.height
        val height = if (open === menu) menu.contentHeight(stage.width) + edges.bars.bottom else full - edges.bars.top - activity.dp(48)
        val room = if (open === panel) max(edges.keyboard, 0) else 0
        glass.layoutParams = (glass.layoutParams as FrameLayout.LayoutParams).apply {
            topMargin = max(full - height, edges.bars.top)
            bottomMargin = 0
        }
        glass.setPadding(0, 0, 0, room)
        find.requestLayout()
        glass.post { show(motion.value) }
    }

    private fun show(share: Float) {
        val closed = (bar.top - glass.top).toFloat()
        glass.translationY = lerp(closed, 0f, share)
        open?.setShare(share)
        bar.alpha = if (open == null) 1f else 0f
    }

    override fun onBack(): Boolean {
        if (find.isVisible) find.close() else if (open != null) close() else return false
        return true
    }

    override fun submit(text: String, isPrivate: Boolean) {
        shell.workspace.submitInNewTab(text, isPrivate)
        shell.toast("submit $text")
        close()
    }

    override fun openCandidate(id: String) {
        shell.workspace.openSearchCandidate(id)
        close()
    }

    override fun startChat(question: String) {
        shell.toast("chat $question")
        close()
    }
}
