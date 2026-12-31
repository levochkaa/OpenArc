package com.levochkaa.openarc.ui.search

import android.animation.Animator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.text.TextUtils
import android.view.Gravity
import android.view.View
import android.view.ViewGroup
import android.widget.FrameLayout
import android.widget.ImageView
import android.widget.TextView
import androidx.core.view.isVisible
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.Shell
import com.levochkaa.openarc.ui.ai.DictationButton
import com.levochkaa.openarc.ui.kit.Curves
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Spring
import com.levochkaa.openarc.ui.kit.SpringValue
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.animate
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.checkId
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.lerp
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt
import uniffi.openarc_core.CoreSiteSearch

/**
 * What stands in the search capsule: the chosen site, the text, and at its end the microphone and the eyes, which turn
 * Incognito on. A clear button takes their place once there is text.
 */
@SuppressLint("ViewConstructor")
internal class SearchField(context: Context, shell: Shell) : ViewGroup(context) {
    var onSiteRemoved: () -> Unit = {}
    var onIncognito: () -> Unit = {}
    var onClear: () -> Unit = {}

    /** 0 to 1: how far the panel has gone into Incognito's look. */
    var onMood: (Float) -> Unit = {}

    val field = AddressField(context).apply {
        // No description: a screen reader would say it in place of what is typed.
        themed { hint = context.getString(R.string.oa_search) }
        checkId = "browser.searchField"
    }
    val mic = DictationButton(context, shell, field) { shell.toast(it, "mic") }.apply {
        checkId = "browser.searchDictation"
        onListening = { update(isAnimated = false) }
    }
    private val eyes = button("eyes.inverse", R.string.oa_incognito) { onIncognito() }.apply { checkId = "browser.searchIncognito" }
    private val clear = button("xmark.circle.fill", R.string.oa_clear_text) { onClear() }.apply {
        checkId = "browser.searchClear"
    }
    private val chip = TextView(context).apply {
        gravity = Gravity.CENTER
        maxLines = 1
        ellipsize = TextUtils.TruncateAt.END
        setPadding(dp(10), 0, dp(10), 0)
        themed { font(14f, 600) }
        alpha = 0f
        isVisible = false
        checkId = "browser.search.site"
        asButton()
        setOnClickListener { onSiteRemoved() }
    }

    /** Clips the word Incognito, which slides out from under the eyes. */
    private val labelClip = FrameLayout(context)
    private val label = TextView(context).apply {
        setText(R.string.oa_incognito)
        maxLines = 1
        themed { font(13f) }
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }
    private val views = listOf(field, chip, labelClip, mic, eyes, clear)

    var ink = SearchInk(1f)
        set(value) {
            field = value
            applyInk()
        }

    var site: CoreSiteSearch? = null
        private set
    var isIncognito = false
        private set
    private var hasText = false
    private var mood = 0f
    private var moodMotion: Animator? = null
    private var controls: Animator? = null

    /** 1: the word is out; 0: under the eyes. */
    private val labelShown = SpringValue(0f, ::placeLabel)
    private val chipShown = SpringValue(0f) {
        chip.alpha = it.coerceIn(0f, 1f)
        chip.translationY = dp(22f) * (1 - it)
        chip.scaleX = lerp(0.86f, 1f, it)
        chip.scaleY = chip.scaleX
    }

    init {
        labelClip.addView(label, frame(WRAP, WRAP, Gravity.CENTER_VERTICAL or Gravity.END).apply { marginEnd = dp(8) })
        for (view in views) addView(view)
        labelShown.snapTo(0f)
        applyInk()
        update(isAnimated = false)
    }

    private fun applyInk() {
        field.setTextColor(ink.text)
        field.setHintTextColor(ink.hint)
        label.setTextColor(ink.idle)
        clear.imageTintList = tintOf(ink.clear)
        if (mic.idleColor != ink.idle) mic.idleColor = ink.idle
        colorEyes()
    }

    private fun colorEyes() {
        eyes.imageTintList = tintOf(if (isIncognito) ink.active else ink.idle)
    }

    private fun button(symbol: String, label: Int, onClick: () -> Unit) = ImageView(context).apply {
        scaleType = ImageView.ScaleType.CENTER
        setImageDrawable(Symbols.drawable(context, symbol, 20f, SymbolWeight.REGULAR))
        themed { contentDescription = context.getString(label) }
        asButton()
        setOnClickListener { onClick() }
        PressFeedback(this, 0.88f)
    }

    fun setIncognito(isOn: Boolean, isAnimated: Boolean) {
        isIncognito = isOn
        field.isPrivate = isOn
        if (isOn) mic.stop()
        eyes.isSelected = isOn
        eyes.setImageDrawable(Symbols.drawable(context, if (isOn) "eyes" else "eyes.inverse", 20f, SymbolWeight.REGULAR))
        colorEyes()
        update(isAnimated)
        val target = if (isOn) 1f else 0f
        moodMotion?.cancel()
        if (!isAnimated) {
            labelShown.snapTo(target)
            mood = target
            return onMood(target)
        }
        // The word goes back under the eyes before the microphone returns.
        labelShown.animateTo(target, Spring(if (isOn) 0.35f else 0.25f), threshold = 0.005f)
        val from = mood
        moodMotion = animate(0.2f, Curves.easeOut) {
            mood = lerp(from, target, it)
            onMood(mood)
        }
    }

    fun setSite(site: CoreSiteSearch?, isAnimated: Boolean) {
        this.site = site
        if (site != null) {
            chip.text = "${site.name}  ×"
            chip.contentDescription = context.getString(R.string.oa_browser_command_bar_site_search_scope, site.name)
            val color = 0xFF000000.toInt() or (site.colorHex?.toIntOrNull(16) ?: 0x395EBA)
            chip.background = rounded(color, dp(15f))
            chip.setTextColor(if (Color.green(color) > 165) Color.BLACK else Color.WHITE)
        }
        chip.isVisible = true
        val target = if (site == null) 0f else 1f
        val end = { chip.isVisible = this.site != null }
        if (site != null) chipShown.snapTo(0f)
        if (isAnimated) {
            chipShown.animateTo(target, Spring(0.32f, 0.15f), threshold = 0.005f, onEnd = end)
        } else {
            chipShown.snapTo(target)
            end()
        }
        requestLayout()
    }

    /** Shows the controls the text and Incognito call for. */
    fun update(isAnimated: Boolean) {
        hasText = field.length() > 0
        val showsMic = mic.isListening || !hasText && !isIncognito
        val targets = listOf(mic to showsMic, eyes to !hasText, labelClip to !hasText, clear to hasText)
        controls?.cancel()
        for ((view, isShown) in targets) {
            view.isEnabled = isShown
            view.isClickable = isShown && view !== labelClip
            view.importantForAccessibility =
                if (isShown && view !== labelClip) IMPORTANT_FOR_ACCESSIBILITY_YES else IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
        }
        requestLayout()
        val from = targets.map { it.first.alpha }
        val change = { share: Float ->
            targets.forEachIndexed { index, (view, isShown) -> view.alpha = lerp(from[index], if (isShown) 1f else 0f, share) }
        }
        if (isAnimated && isAttachedToWindow) controls = animate(0.15f, Curves.easeOut) { change(it) } else change(1f)
    }

    private fun placeLabel(share: Float) {
        label.translationX = (label.width + dp(8f)) * (1 - share) * if (isRtl) -1 else 1
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val width = MeasureSpec.getSize(widthSpec)
        val height = MeasureSpec.getSize(heightSpec)
        setMeasuredDimension(width, height)
        val tall = MeasureSpec.makeMeasureSpec(height, MeasureSpec.EXACTLY)
        val button = MeasureSpec.makeMeasureSpec(dp(BUTTON), MeasureSpec.EXACTLY)
        for (view in listOf(mic, eyes, clear)) view.measure(button, tall)
        val clip = width - dp(EYES + 12)
        labelClip.measure(MeasureSpec.makeMeasureSpec(clip, MeasureSpec.EXACTLY), tall)
        val chipWidth = min((end(width) * 0.46f).roundToInt(), chipWidth(height))
        chip.measure(
            MeasureSpec.makeMeasureSpec(chipWidth, MeasureSpec.EXACTLY),
            MeasureSpec.makeMeasureSpec(max(dp(30), height - dp(16)), MeasureSpec.EXACTLY),
        )
        field.measure(MeasureSpec.makeMeasureSpec(max(0, end(width) - start), MeasureSpec.EXACTLY), tall)
    }

    private fun chipWidth(height: Int): Int {
        chip.measure(MeasureSpec.UNSPECIFIED, MeasureSpec.makeMeasureSpec(height, MeasureSpec.AT_MOST))
        return chip.measuredWidth
    }

    /** Where the text starts and ends, from the capsule's start. */
    private val start get() = if (site == null) dp(24) else chip.measuredWidth + dp(18)

    private fun end(width: Int): Int {
        val eyesStart = width - dp(EYES + BUTTON / 2)
        return when {
            mic.isListening -> eyesStart - dp(SPACING) + dp(4)
            hasText -> eyesStart + dp(4)
            isIncognito -> width - dp(EYES + 12 + 8 + 6) - label.measuredWidth
            else -> eyesStart - dp(SPACING) + dp(4)
        }
    }

    override fun onLayout(changed: Boolean, left: Int, top: Int, right: Int, bottom: Int) {
        val eyesStart = width - dp(EYES + BUTTON / 2)
        place(eyes, eyesStart)
        place(clear, eyesStart)
        place(mic, eyesStart - dp(SPACING))
        place(labelClip, 0)
        place(chip, dp(10))
        place(field, start)
        placeLabel(labelShown.value)
    }

    private fun place(view: View, start: Int) {
        val x = if (isRtl) width - start - view.measuredWidth else start
        val y = (height - view.measuredHeight) / 2
        view.layout(x, y, x + view.measuredWidth, y + view.measuredHeight)
    }

    private companion object {
        const val BUTTON = 44

        /** The eyes' middle from the end, and the microphone's from the eyes'. */
        const val EYES = 29
        const val SPACING = 44
    }
}
