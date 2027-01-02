package com.levochkaa.openarc.ui.settings

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.view.Gravity
import android.view.MotionEvent
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import androidx.core.view.children
import androidx.core.view.isVisible
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.GlassBackdrop
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isNight
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.shell.BarStyle
import com.levochkaa.openarc.ui.shell.BarView
import com.levochkaa.openarc.ui.shell.FloatingBarLayout
import kotlin.math.roundToInt

/** Settings ▸ Bottom Bar: the bar's looks to choose from, each shown as it is, and what scrolling does with the chosen one. */
class BarSettingsScreen(context: Context, shell: Shell) : SettingsList(context) {
    private val settings = shell.services.settings
    private val cards = mutableMapOf<String, Card>()

    private val style get() = BarStyle.of(settings.barStyle.value)

    override val title get() = context.getString(R.string.oa_bottom_bar)
    override val checkName get() = "browser.barSettings"

    override fun ListBuilder.build() {
        // A card for each bar, so a picture reaches the card's edges.
        for (choice in BarStyle.entries) section("style.${choice.id}") {
            card("style.${choice.id}", title(context, choice), { it.show(choice) }, { choice == style }) { settings.barStyle.value = choice.id }
        }
        // Over the system's buttons the bar's strip stays. One card under a title of its own size parts these from the bars.
        if (BarView.hasButtons(context.window.edges.bars.bottom / context.resources.displayMetrics.density)) return
        section("scroll", header = context.getString(R.string.oa_on_scroll), isTitled = true) {
            card(
                "scroll.collapse", context.getString(R.string.oa_collapse),
                { it.show(style, BarPreview.Scrolled.COLLAPSED) }, { !settings.hidesBottomBar.value },
            ) { settings.hidesBottomBar.value = false }
            card(
                "scroll.hide", context.getString(R.string.oa_hide_completely),
                { it.show(style, BarPreview.Scrolled.HIDDEN) }, { settings.hidesBottomBar.value }, isFirst = false,
            ) { settings.hidesBottomBar.value = true }
        }
    }

    private fun MutableList<ListRow>.card(
        id: String, title: String, picture: (BarPreview) -> Unit, isChosen: () -> Boolean, isFirst: Boolean = true, choose: () -> Unit,
    ) {
        add(
            ListRow.Custom(id) {
                Card(it, title, { view -> view.bar.blursPage = settings.blursUnderBars.value; picture(view) }, isChosen, isFirst) {
                    choose()
                    cards.values.forEach(Card::update)
                }.also { card -> cards[id] = card }
            },
        )
    }

    /** A bar as it looks over a page, with its name and whether it is the chosen one under it. */
    @SuppressLint("ViewConstructor")
    private class Card(
        context: Context, title: String, private val picture: (BarPreview) -> Unit, private val isChosen: () -> Boolean, isFirst: Boolean,
        onClick: () -> Unit,
    ) : LinearLayout(context) {
        private val preview = BarPreview(context)
        private val mark = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }

        init {
            orientation = VERTICAL
            layoutParams = linear()
            preview.roundCorners(if (isFirst) dp(12f) else 0f, hasBottom = false)
            addView(preview, linear(height = dp(108)))
            addView(context.row {
                gravity = Gravity.CENTER_VERTICAL
                minimumHeight = dp(48)
                addView(context.text(TextStyle.BODY, title), linear(0, WRAP, 1f).apply { setMargins(dp(16), dp(11), dp(8), dp(11)) })
                addView(mark, linear(dp(24), dp(24)).apply { marginEnd = dp(14) })
            }, linear())
            contentDescription = title
            asButton()
            setOnClickListener { onClick() }
            themed { update() }
        }

        override fun onAttachedToWindow() {
            super.onAttachedToWindow()
            update()
        }

        fun update() {
            picture(preview)
            isSelected = isChosen()
            val palette = Palette.of(context)
            mark.setImageDrawable(Symbols.drawable(context, if (isSelected) "checkmark.circle.fill" else "circle", 20f, SymbolWeight.REGULAR))
            mark.imageTintList = tintOf(if (isSelected) palette.blue else palette.tertiaryLabel)
        }
    }

    companion object {
        fun title(context: Context, style: BarStyle): String = context.getString(
            when (style) {
                BarStyle.FLOATING -> R.string.oa_floating
                BarStyle.ADDRESS -> R.string.oa_floating_with_address
                BarStyle.DOCKED -> R.string.oa_docked
            },
        )
    }
}

/** The browser's own bar over a made-up page, so the picture is the bar as it is. It takes no touches, and TalkBack does not see it. */
@SuppressLint("ViewConstructor")
internal class BarPreview(context: Context) : FrameLayout(context) {
    private val page = GlassBackdrop(context)
    val bar = BarView(context, page)

    /** What a page scrolled down leaves of the bar. */
    enum class Scrolled { COLLAPSED, HIDDEN }

    /** The system's line of the way home, which tells the bar's strip from the page under it. */
    private val line = View(context)

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        val lines = Lines(context)
        page.addView(lines, frame())
        addView(page, frame())
        addView(bar)
        addView(line, frame(dp(108), dp(4), Gravity.BOTTOM or Gravity.CENTER_HORIZONTAL).apply { bottomMargin = dp(10) })
        bar.setAddress("example.com", isInsecure = false, isLoading = false)
        forgetNames(bar)
        themed {
            page.setBackgroundColor(if (context.isNight) 0xFF121212.toInt() else 0xFFEDEDED.toInt())
            lines.color = if (context.isNight) 0xFF525252.toInt() else 0xFFBDBDBD.toInt()
            line.background = rounded(it.label, dp(2f))
            bar.setDark(context.isNight, isAnimated = false)
        }
    }

    /** The bar as it is over the page, or what is left of it once the page is [scrolled] down. */
    fun show(style: BarStyle, scrolled: Scrolled? = null) {
        val bottom = if (scrolled == null) 0f else 24f
        val height = when (style) {
            BarStyle.DOCKED -> BarView.height(bottom, 0f, isCollapsed = false)
            else -> FloatingBarLayout.height(bottom, 0f)
        }
        val strip = if (style == BarStyle.ADDRESS) FloatingBarLayout.collapsedHeight(bottom) else BarView.height(bottom, 0f, isCollapsed = true)
        val drop = if (scrolled == null) 0f else height - strip
        bar.style = style
        bar.setRoom(bottom, drop, vanishes = false)
        bar.collapse = if (scrolled == null) 0f else 1f
        bar.isClickable = false
        bar.translationY = dp(drop)
        bar.isVisible = scrolled != Scrolled.HIDDEN
        bar.layoutParams = frame(height = dp(height).roundToInt(), gravity = Gravity.BOTTOM)
        line.isVisible = scrolled != null
    }

    /** A picture's buttons are none, and the names a check finds the browser's bar by are that one's alone. */
    private fun forgetNames(view: View) {
        view.checkId = null
        view.isClickable = false
        view.isLongClickable = false
        if (view is ViewGroup) view.children.forEach(::forgetNames)
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        super.onLayout(changed, left, top, right, bottom)
        // The system's Back is for the real bar to hold off.
        bar.systemGestureExclusionRects = emptyList()
    }

    override fun onInterceptTouchEvent(event: MotionEvent) = true

    /** The page's text. */
    private class Lines(context: Context) : View(context) {
        private val paint = Paint(Paint.ANTI_ALIAS_FLAG)
        var color = 0
            set(value) {
                field = value
                paint.color = value
                invalidate()
            }

        override fun onDraw(canvas: Canvas) {
            val room = width - dp(40f)
            WIDTHS.forEachIndexed { index, share ->
                val y = dp(14f + index * 15)
                canvas.drawRoundRect(dp(20f), y, dp(20f) + room * share, y + dp(7f), dp(3.5f), dp(3.5f), paint)
            }
        }
    }

    companion object {
        /** Of the page's lines of text, as shares of the room for them. */
        private val WIDTHS = floatArrayOf(0.62f, 1f, 0.94f, 0.98f, 0.7f, 1f, 0.9f)
    }
}
