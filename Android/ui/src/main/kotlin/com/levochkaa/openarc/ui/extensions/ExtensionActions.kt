package com.levochkaa.openarc.ui.extensions

import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Color
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.ImageView
import androidx.core.view.isVisible
import com.levochkaa.openarc.engine.EngineExtensionAction
import com.levochkaa.openarc.engine.EngineExtensionPopup
import com.levochkaa.openarc.engine.EngineExtensions
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.WRAP
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.font
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.padding
import com.levochkaa.openarc.ui.kit.roundCorners
import com.levochkaa.openarc.ui.kit.rounded
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.settings.SettingsList
import kotlin.math.min
import kotlin.math.max

/** The extensions' buttons for the open page. */
internal class ExtensionActionsScreen(
    context: Context,
    private val extensions: EngineExtensions,
    private val pageId: String?,
    private val onPick: (EngineExtensionAction) -> Unit,
    private val onManage: () -> Unit,
) : SettingsList(context) {
    override val title get() = context.getString(R.string.oa_extensions)
    override val changes get() = listOf(extensions.installed, extensions.actionsRevision)

    override fun ListBuilder.build() {
        val actions = pageId?.let(extensions::actions).orEmpty()
        val isEmpty = extensions.installed.value.isEmpty()
        section(
            "actions",
            footer = context.getString(R.string.oa_open_an_extensions_page_in_the_chrome_web_store_and_tap_add_to_openarc).takeIf { isEmpty },
        ) {
            if (isEmpty) add(ListRow.Item("none", context.getString(R.string.oa_no_extensions), isEnabled = false))
            // A row is made once for its id, and an icon is there only after a moment.
            for (action in actions) {
                add(ListRow.Custom("action.${action.extensionId}.${action.icon.contentHashCode()}") { button(it, action) })
            }
        }
        section("manage") {
            add(
                ListRow.Item(
                    "manage", context.getString(R.string.oa_manage_extensions), symbol = "gearshape", accessory = ListRow.Accessory.CHEVRON,
                ) { onManage() },
            )
        }
    }

    private fun button(context: Context, action: EngineExtensionAction): View = context.row {
        minimumHeight = dp(48)
        padding(dp(16), dp(8))
        addView(ImageView(context).apply {
            scaleType = ImageView.ScaleType.FIT_CENTER
            setImageDrawable(context.extensionIcon(action.icon, 22f))
        }, linear(dp(28), dp(28)).apply { marginEnd = dp(14) })
        addView(context.text(TextStyle.BODY, action.title) { if (action.isEnabled) it.label else it.secondaryLabel }, linear(0, WRAP, 1f))
        addView(context.text(TextStyle.FOOTNOTE, action.badge.orEmpty()) { Color.WHITE }.apply {
            themed {
                font(13f, 600)
                background = rounded(action.badgeColor ?: it.red, dp(100f))
            }
            gravity = Gravity.CENTER
            minHeight = dp(20)
            // No narrower than high.
            themed { minWidth = max(dp(20), lineHeight) }
            padding(dp(6))
            isVisible = !action.badge.isNullOrEmpty()
        }, linear(WRAP, WRAP).apply { marginStart = dp(12) })
        isEnabled = action.isEnabled
        alpha = if (action.isEnabled) 1f else 0.5f
        if (!action.isEnabled) return@row
        asButton()
        setOnClickListener { onPick(action) }
    }
}

/** An extension's popup in a sheet, in the middle under the sheet's bar. */
internal class ExtensionPopupScreen(context: Context, private val popup: EngineExtensionPopup, override val title: String) : Screen(context) {
    override fun createView(): View = ExtensionPopupFrame(context, popup.view.apply { roundCorners(dp(12f)) }, popup::setRoom)
}

/**
 * Holds an extension's popup, which asks for its size through its layout parameters whenever its page changes. One that
 * wants more than there is gets what there is and hears of it through [onRoom].
 */
@SuppressLint("ViewConstructor")
internal class ExtensionPopupFrame(
    context: Context,
    private val popup: View,
    private val onRoom: (width: Int, height: Int) -> Unit,
) : FrameLayout(context) {
    init {
        addView(popup, frame(WRAP, WRAP, Gravity.TOP or Gravity.CENTER_HORIZONTAL))
    }

    override fun onMeasure(widthSpec: Int, heightSpec: Int) {
        val across = paddingLeft + paddingRight
        val down = paddingTop + paddingBottom
        val params = popup.layoutParams
        onRoom((MeasureSpec.getSize(widthSpec) - across).coerceAtLeast(0), (MeasureSpec.getSize(heightSpec) - down).coerceAtLeast(0))
        popup.measure(spec(params.width, MeasureSpec.getSize(widthSpec) - across), spec(params.height, MeasureSpec.getSize(heightSpec) - down))
        setMeasuredDimension(
            size(popup.measuredWidth + across, widthSpec),
            size(popup.measuredHeight + down, heightSpec),
        )
    }

    private fun spec(wanted: Int, room: Int): Int {
        val most = room.coerceAtLeast(0)
        return if (wanted > 0) MeasureSpec.makeMeasureSpec(min(wanted, most), MeasureSpec.EXACTLY)
        else MeasureSpec.makeMeasureSpec(most, MeasureSpec.AT_MOST)
    }

    private fun size(wanted: Int, spec: Int): Int =
        if (MeasureSpec.getMode(spec) == MeasureSpec.EXACTLY) MeasureSpec.getSize(spec) else min(wanted, MeasureSpec.getSize(spec))
}
