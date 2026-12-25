package com.levochkaa.openarc.ui.onboarding

import android.annotation.SuppressLint
import android.content.Context
import android.content.SharedPreferences
import android.content.res.Configuration
import android.graphics.drawable.Drawable
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.view.accessibility.AccessibilityNodeInfo
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.core.content.edit
import androidx.core.view.ViewCompat
import com.levochkaa.openarc.data.privacy.ExtraList
import com.levochkaa.openarc.data.search.AiSearch
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.kit.Haptics
import com.levochkaa.openarc.ui.kit.Motion
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.Toggle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.WindowEdges
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.blockTouches
import com.levochkaa.openarc.ui.kit.centered
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.hasDarkNavigationIcons
import com.levochkaa.openarc.ui.kit.hasDarkStatusIcons
import com.levochkaa.openarc.ui.kit.hideKeyboard
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.pressable
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.symbol
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.kit.withNight
import com.levochkaa.openarc.ui.settings.AppIcons
import com.levochkaa.openarc.ui.settings.MoreBlockListsScreen
import com.levochkaa.openarc.ui.settings.SearchChoices
import com.levochkaa.openarc.ui.settings.blockTitle
import com.levochkaa.openarc.ui.settings.blockingKinds
import com.levochkaa.openarc.ui.system.DefaultBrowser
import kotlin.math.min

/** Whether the welcome still has to show: once on the first launch, and again from Settings. */
object Onboarding {
    private const val DONE = "browser.mobile.onboardingDone"
    private const val STEP = "browser.mobile.onboardingStep"

    enum class Step { WELCOME, TOUR, SEARCH, ICON, BLOCKING, DEFAULT_BROWSER, DONE }

    fun isNeeded(preferences: SharedPreferences) = !preferences.getBoolean(DONE, false)

    internal fun markDone(preferences: SharedPreferences) = preferences.edit {
        putBoolean(DONE, true)
        remove(STEP)
    }

    /** The first welcome goes on where it was: a new launcher icon closes the app, and so may the system. */
    internal fun savedStep(preferences: SharedPreferences): Step? =
        if (isNeeded(preferences)) Step.entries.find { it.name == preferences.getString(STEP, null) } else null

    internal fun saveStep(preferences: SharedPreferences, step: Step) {
        if (isNeeded(preferences)) preferences.edit { putString(STEP, step.name) }
    }

    /** The icon's step needs more than one icon, and the default browser's a device that still can be asked. */
    fun steps(hasIcons: Boolean, canBeDefaultBrowser: Boolean): List<Step> = Step.entries.filter {
        when (it) {
            Step.ICON -> hasIcons
            Step.DEFAULT_BROWSER -> canBeDefaultBrowser
            else -> true
        }
    }

    /** [onEnd] runs once the person has gone through it or skipped the rest. */
    fun show(context: Context, shell: Shell, steps: List<Step> = steps(context), onEnd: () -> Unit = {}) {
        OnboardingView(context.withNight(false), shell, steps, onEnd).show()
    }

    private fun steps(context: Context) =
        steps(AppIcons(context).all.size > 1, DefaultBrowser.isAvailable(context) && !DefaultBrowser.isDefault(context))
}

/**
 * The welcome: the brand's blue at both ends with cream type, and working steps on paper between them, each with one
 * red action. Every step can be skipped, and what it sets is in Settings later.
 */
@SuppressLint("ViewConstructor")
private class OnboardingView(
    context: Context,
    private val shell: Shell,
    private val steps: List<Onboarding.Step>,
    private val onEnd: () -> Unit,
) : FrameLayout(context), WindowView.Overlay {
    private val window = context.window
    private val icons by lazy(LazyThreadSafetyMode.NONE) { AppIcons(context) }
    private var index = 0
    private var stepView: View? = null
    override var isClosing = false
        private set
    private var edges = WindowEdges()

    override val view: View get() = this
    override val hasDarkIcons get() = steps[index] != Onboarding.Step.WELCOME && steps[index] != Onboarding.Step.DONE

    fun show() {
        checkId = "browser.onboarding"
        window.show(this)
        window.hideKeyboard()
        blockTouches()
        window.onEdges(this) {
            edges = it
            stepView?.let(::inset)
        }
        val saved = Onboarding.savedStep(shell.services.settings.preferences)
        go(steps.indexOfFirst { it == saved }.coerceAtLeast(0), isAnimated = false)
        animate(FADE, onEnd = { if (!isClosing) window.hidesBehind = true }) { alpha = it }
    }

    override fun onBack(): Boolean {
        if (isClosing) return true
        if (index == 0) return false
        go(index - 1)
        return true
    }

    /** A link's page comes first; the welcome is back at the next launch. */
    override fun onShowPage() = close()

    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        // Another language or font size.
        go(index, isAnimated = false)
    }

    private fun advance() {
        if (index == steps.lastIndex) finish() else go(index + 1)
    }

    private fun finish() {
        if (isClosing) return
        Onboarding.markDone(shell.services.settings.preferences)
        close(onEnd)
    }

    private fun close(onEnd: () -> Unit = {}) {
        if (isClosing) return
        isClosing = true
        window.hidesBehind = false
        animate(FADE, onEnd = {
            window.remove(this)
            onEnd()
        }) { alpha = 1 - it }
    }

    private fun go(index: Int, isAnimated: Boolean = true) {
        this.index = index
        Onboarding.saveStep(shell.services.settings.preferences, steps[index])
        val next = make(steps[index])
        val previous = stepView
        stepView = next
        inset(next)
        addView(next, frame())
        context.activity.window.let {
            it.hasDarkStatusIcons = hasDarkIcons
            it.hasDarkNavigationIcons = hasDarkIcons
        }
        if (previous == null) return
        if (!isAnimated || !Motion.isOn) return removeView(previous)
        // The one below stays whole, so nothing shows through both.
        next.alpha = 0f
        animate(FADE, onEnd = { removeView(previous) }) { next.alpha = it }
    }

    /** The keyboard never shows here, so only the bars count. */
    private fun inset(step: View) = step.setPadding(
        edges.bars.left, edges.bars.top, window.width - edges.columnEnd(window.width), edges.bars.bottom,
    )

    private fun make(step: Onboarding.Step): View = when (step) {
        Onboarding.Step.WELCOME -> blueStep(
            R.string.oa_browser_onboarding_welcome_title,
            R.string.oa_your_spaces_and_pinned_tabs_now_in_your_pocket_a_few_steps_set_it_up,
            R.string.oa_browser_onboarding_get_started, hasSkip = true,
        )
        Onboarding.Step.TOUR -> paperStep(R.string.oa_made_for_one_hand, null, tour())
        Onboarding.Step.SEARCH -> paperStep(R.string.oa_search_2, R.string.oa_you_can_change_it_later_in_settings, search())
        Onboarding.Step.ICON -> paperStep(R.string.oa_pick_an_icon_for_your_home_screen, R.string.oa_you_can_change_it_later_in_settings, icons())
        Onboarding.Step.BLOCKING -> paperStep(
            R.string.oa_pages_without_the_noise, R.string.oa_openarc_blocks_these_on_every_site_allow_one_back_for_a_site_from_its_me, blocking(),
        )
        Onboarding.Step.DEFAULT_BROWSER -> paperStep(
            R.string.oa_browser_onboarding_default_title, R.string.oa_browser_onboarding_default_subtitle, null,
            R.string.oa_browser_onboarding_set_default, hasNotNow = true,
        ) {
            DefaultBrowser.ask(context) { if (steps[index] == Onboarding.Step.DEFAULT_BROWSER) advance() }
        }
        Onboarding.Step.DONE -> blueStep(
            R.string.oa_browser_onboarding_done_title,
            R.string.oa_swipe_the_bar_at_the_bottom_to_switch_tabs_or_tap_it_to_search,
            R.string.oa_browser_onboarding_start, hasSkip = false,
        )
    }

    // Layouts

    /** Everything scrolls over the buttons, so a low window or a large font hides nothing. */
    private fun page(content: LinearLayout, buttons: List<View>, sides: Int) = context.column {
        addView(ScrollView(context).apply {
            isFillViewport = true
            isVerticalScrollBarEnabled = false
            overScrollMode = OVER_SCROLL_IF_CONTENT_SCROLLS
            addView(Limited(context, dp(560)).apply { addView(content, frame(height = WRAP)) })
        }, linear(height = 0, weight = 1f))
        addView(Limited(context, dp(560)).apply {
            addView(context.column { for (button in buttons) addView(button, linear().apply { topMargin = dp(4) }) }, frame(height = WRAP))
            setPadding(dp(sides), dp(12), dp(sides), dp(12))
        }, linear())
    }

    private fun blueStep(title: Int, subtitle: Int, action: Int, hasSkip: Boolean): View {
        // A phone on its side or a flip's outer screen.
        val isLow = resources.configuration.screenHeightDp < 440
        val content = context.column {
            gravity = Gravity.CENTER
            setPadding(dp(28), dp(6), dp(28), dp(4))
            addView(ArchMark(context), linear(dp(44), dp(40)))
            addView(title(title, if (isLow) 30f else 40f, Brand.CREAM).centered(), linear().apply { topMargin = dp(if (isLow) 12 else 28) })
            addView(text(subtitle, 17f, 400, Brand.CREAM).centered(), linear().apply { topMargin = dp(if (isLow) 8 else 18) })
        }
        val buttons = listOfNotNull(primary(action, ::advance), if (hasSkip) skip(Brand.CREAM) else null)
        return BlueField(context).apply {
            blockTouches()
            ViewCompat.setAccessibilityPaneTitle(this, context.getString(title))
            addView(page(content, buttons, sides = 24), frame())
        }
    }

    private fun paperStep(
        title: Int, subtitle: Int?, body: View?, action: Int = R.string.oa_browser_onboarding_continue, hasNotNow: Boolean = false,
        perform: () -> Unit = ::advance,
    ): View {
        val content = context.column {
            setPadding(dp(24), dp(8), dp(24), dp(8))
            addView(title(title, 30f, Brand.BLUE), linear())
            subtitle?.let { addView(text(it, 17f, 400, Brand.MUTED), linear().apply { topMargin = dp(10) }) }
            body?.let { addView(it, linear().apply { topMargin = dp(28) }) }
        }
        val buttons = listOfNotNull(primary(action, perform), if (hasNotNow) quiet(R.string.oa_browser_onboarding_not_now, Brand.BLUE, ::advance) else null)
        return context.column {
            setBackgroundColor(Brand.PAPER)
            blockTouches()
            ViewCompat.setAccessibilityPaneTitle(this, context.getString(title))
            addView(skip(Brand.BLUE), linear(WRAP, WRAP).apply {
                gravity = Gravity.END
                topMargin = dp(4)
                marginEnd = dp(8)
            })
            addView(page(content, buttons, sides = 24), linear(height = 0, weight = 1f))
        }
    }

    /** Fills a phone and keeps to the middle of a wide window. */
    private class Limited(context: Context, private val most: Int) : FrameLayout(context) {
        override fun onMeasure(widthSpec: Int, heightSpec: Int) {
            val width = MeasureSpec.getSize(widthSpec)
            super.onMeasure(MeasureSpec.makeMeasureSpec(min(width, most), MeasureSpec.EXACTLY), heightSpec)
            // A scroll view with room to spare asks for all of it.
            (getChildAt(0) as? LinearLayout)?.let { child ->
                if (measuredHeight > child.measuredHeight + paddingTop + paddingBottom && child.gravity and Gravity.VERTICAL_GRAVITY_MASK == Gravity.CENTER_VERTICAL) {
                    child.measure(
                        MeasureSpec.makeMeasureSpec(child.measuredWidth, MeasureSpec.EXACTLY),
                        MeasureSpec.makeMeasureSpec(measuredHeight, MeasureSpec.EXACTLY),
                    )
                }
            }
            setMeasuredDimension(width, measuredHeight)
        }

        override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
            val child = getChildAt(0)
            val x = (width - child.measuredWidth) / 2
            child.layout(x, paddingTop, x + child.measuredWidth, paddingTop + child.measuredHeight)
        }
    }

    // Bodies

    /** A finger shows each move on a small phone; the list says which one it is and picks another. */
    private fun tour(): View = context.column {
        val details = mapOf(
            Move.SWITCH to R.string.oa_sideways_to_step_through_your_tabs_up_from_the_tab_stack_to_go_back_to_t,
            Move.TABS to R.string.oa_swipe_a_card_away_to_close_its_tab,
            Move.BACK to R.string.oa_swipe_in_from_either_side_of_the_screen_or_press_back,
        )
        val rows = LinkedHashMap<Move, MoveRow>()
        val demo = MovesDemo(context) { shown -> for ((move, row) in rows) row.isSelected = move == shown }
        for (move in Move.entries) {
            rows[move] = MoveRow(text(move.title, 16f, 600, Brand.INK), details[move]?.let { text(it, 14f, 400, Brand.MUTED) }) { demo.pick(move) }
                .apply { checkId = "browser.onboarding.move.${move.name.lowercase()}" }
        }
        val list = context.column { for (row in rows.values) addView(row, linear()) }
        addView(context.row {
            gravity = Gravity.CENTER_VERTICAL
            val phone = min((window.width - dp(48)) * 0.4f, dp(150f))
            addView(demo, linear(phone.toInt(), (phone * MovesDemo.HEIGHT).toInt()))
            addView(list, linear(0, WRAP, 1f).apply { marginStart = dp(12) })
        }, linear())
        addView(context.column {
            background = rounded(Brand.TILE, dp(14f))
            padding(dp(16), dp(14))
            addView(text(R.string.oa_your_spaces_come_along, 17f, 600, Brand.INK))
            addView(
                text(R.string.oa_sign_in_with_your_openarc_account_and_the_spaces_and_pinned_tabs_from_yo, 15f, 400, Brand.MUTED),
                linear().apply { topMargin = dp(3) },
            )
            // Read as one.
            isFocusable = true
        }, linear().apply { topMargin = dp(20) })
    }

    /** A move by name; what else there is to it opens under the one the phone shows. */
    private class MoveRow(title: TextView, private val detail: TextView?, onClick: () -> Unit) : LinearLayout(title.context) {
        init {
            orientation = VERTICAL
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(48)
            padding(dp(12), dp(9))
            addView(title)
            detail?.let { addView(it, linear().apply { topMargin = dp(2) }) }
            asButton()
            foreground = pressable(PRESSED, rounded(-1, dp(12f)))
            setOnClickListener {
                Haptics.selection(this)
                onClick()
            }
        }

        override fun setSelected(selected: Boolean) {
            super.setSelected(selected)
            background = if (selected) rounded(Brand.TILE, dp(12f)) else null
        }
    }

    private fun search(): View = context.column {
        background = rounded(Brand.TILE, dp(14f))
        padding(0, dp(6))
        val settings = shell.services.settings
        addView(picker(R.string.oa_search_engine, { SearchChoices.engine(context, settings) }) { SearchChoices.engines(context, shell) })
        addView(
            picker(R.string.oa_browser_settings_ai_search_provider, { AiSearch.current(settings).title(context) }) {
                SearchChoices.aiProviders(context, shell)
            },
        )
    }

    private fun picker(title: Int, value: () -> String, screen: () -> Screen): View = context.row {
        minimumHeight = dp(54)
        padding(dp(16), dp(8))
        background = pressable(PRESSED, rounded(-1, dp(14f)))
        val shown = text(value(), 17f, 400, Brand.BLUE).apply { textAlignment = TEXT_ALIGNMENT_VIEW_END }
        addView(text(title, 17f, 500, Brand.INK), linear(0, WRAP, 1f).apply { marginEnd = dp(8) })
        addView(shown, linear(0, WRAP, 1f))
        addView(context.symbol("chevron.forward", 14f) { Brand.BLUE }.apply { if (layoutIsRtl) scaleX = -1f }, linear(dp(20), dp(20)).apply {
            marginStart = dp(4)
        })
        asButton()
        setOnClickListener { Sheet.show(context, screen(), onDismiss = { shown.text = value() }) }
    }

    private val layoutIsRtl get() = resources.configuration.layoutDirection == LAYOUT_DIRECTION_RTL

    private fun icons(): View = context.column {
        val tiles = mutableListOf<IconTile>()
        val hint = text(R.string.oa_the_new_icon_appears_once_you_leave_openarc, 15f, 400, Brand.MUTED).centered().apply {
            visibility = INVISIBLE
            accessibilityLiveRegion = ACCESSIBILITY_LIVE_REGION_POLITE
        }
        val select = { for ((tile, icon) in tiles.zip(icons.all)) tile.isSelected = icon === icons.current }
        for (icon in icons.all) {
            tiles += IconTile(context, icons.title(icon), icon.info.loadIcon(context.packageManager)) {
                icons.choose(icon)
                Haptics.selection(this)
                select()
                hint.visibility = VISIBLE
            }
        }
        select()
        gravity = Gravity.CENTER_HORIZONTAL
        tiles.chunked(4).forEachIndexed { index, line ->
            addView(context.row {
                for (tile in line) addView(tile, linear(0, dp(76), 1f))
                repeat(4 - line.size) { addView(View(context), linear(0, 1, 1f)) }
            }, linear(min(dp(360), window.width - dp(48))).apply { if (index > 0) topMargin = dp(10) })
        }
        addView(hint, linear().apply { topMargin = dp(18) })
    }

    /** A 62 dp icon with a ring around the launcher's. */
    private class IconTile(context: Context, title: String, icon: Drawable, onClick: () -> Unit) : FrameLayout(context) {
        private val ring = View(context).apply {
            background = GradientDrawable().apply {
                cornerRadius = dp(19f)
                setStroke(dp(2), Brand.BLUE)
            }
        }

        init {
            addView(ring, frame(dp(74), dp(74), Gravity.CENTER))
            addView(ImageView(context).apply { setImageDrawable(icon) }, frame(dp(62), dp(62), Gravity.CENTER))
            contentDescription = title
            asButton()
            setOnClickListener { onClick() }
            PressFeedback(this, 0.94f)
        }

        override fun setSelected(selected: Boolean) {
            super.setSelected(selected)
            ring.visibility = if (selected) VISIBLE else INVISIBLE
        }
    }

    private fun blocking(): View = context.column {
        background = rounded(Brand.TILE, dp(14f))
        padding(0, dp(4))
        val privacy = shell.services.privacy
        val state = privacy.state.value
        for (kind in blockingKinds) {
            addView(SwitchRow(context, text(context.blockTitle(kind), 17f, 400, Brand.INK), kind in state.blocked) { privacy.setBlocks(kind, it) }, linear())
            addView(View(context).apply { setBackgroundColor(HAIRLINE) }, linear(height = maxOf(1, dp(0.5f).toInt())).apply {
                marginStart = dp(16)
                marginEnd = dp(16)
            })
        }
        val popups = text(R.string.oa_on_page_popups_and_widgets, 17f, 400, Brand.INK)
        addView(SwitchRow(context, popups, ExtraList.ANNOYANCES in state.extras) { privacy.setExtra(ExtraList.ANNOYANCES, it) }, linear())
        addView(quiet(R.string.oa_more_block_lists, Brand.BLUE) { Sheet.show(context, MoreBlockListsScreen(context, shell)) }, linear())
    }

    private class SwitchRow(context: Context, title: TextView, isOn: Boolean, onChange: (Boolean) -> Unit) : LinearLayout(context) {
        private val toggle = Toggle(context).apply { set(isOn, animated = false) }

        init {
            gravity = Gravity.CENTER_VERTICAL
            minimumHeight = dp(52)
            padding(dp(16), dp(8))
            background = pressable(PRESSED)
            addView(title, linear(0, WRAP, 1f).apply { marginEnd = dp(12) })
            addView(toggle, linear(WRAP, WRAP))
            setOnClickListener {
                toggle.set(!toggle.isOn, animated = true)
                Haptics.light(this)
                onChange(toggle.isOn)
            }
        }

        override fun onInitializeAccessibilityNodeInfo(info: AccessibilityNodeInfo) {
            super.onInitializeAccessibilityNodeInfo(info)
            Toggle.describe(info, toggle.isOn)
        }
    }

    // Controls

    private fun text(value: Int, size: Float, weight: Int, color: Int) = text(context.getString(value), size, weight, color)

    private fun text(value: String, size: Float, weight: Int, color: Int) = TextView(context).apply {
        text = value
        font(size, weight)
        setTextColor(color)
        textAlignment = TEXT_ALIGNMENT_GRAVITY
    }

    /** Large type grows less than the rest with the font size, as whole words have to fit a line. */
    private fun title(value: Int, size: Float, color: Int) = text(value, size, 800, color).apply {
        setTextSize(android.util.TypedValue.COMPLEX_UNIT_PX, dp(size) * min(resources.configuration.fontScale, 1.35f))
        ViewCompat.setAccessibilityHeading(this, true)
    }

    private fun primary(title: Int, onClick: () -> Unit): View = text(title, 17f, 600, -1).apply {
        gravity = Gravity.CENTER
        minHeight = dp(52)
        padding(dp(16), dp(10))
        background = rounded(Brand.RED, dp(9f))
        checkId = "browser.onboarding.primary"
        asButton()
        setOnClickListener { onClick() }
        PressFeedback(this, 0.97f)
    }

    private fun skip(color: Int) = quiet(R.string.oa_browser_onboarding_skip, color, ::finish).apply { checkId = "browser.onboarding.skip" }

    private fun quiet(title: Int, color: Int, onClick: () -> Unit): View = text(title, 17f, 500, color).apply {
        gravity = Gravity.CENTER
        minHeight = dp(48)
        padding(dp(16), dp(8))
        asButton()
        setOnClickListener { onClick() }
        PressFeedback(this, 0.97f)
    }

    private companion object {
        const val FADE = 0.25f
        const val PRESSED = 0x141B1D3A
        const val HAIRLINE = 0x1A1B1D3A
    }
}
