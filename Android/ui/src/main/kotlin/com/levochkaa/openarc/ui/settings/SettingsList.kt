package com.levochkaa.openarc.ui.settings

import android.content.Context
import android.graphics.RectF
import android.view.View
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.ListScreen
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.activity
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.isRtl
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.window
import com.levochkaa.openarc.ui.spaces.whileAttached
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.merge

/** A list of settings that shows them as they are now: also after a change of [changes], the language or a subscreen. */
abstract class SettingsList(context: Context) : ListScreen(context) {
    /** What the rows show and something else may change. */
    protected open val changes: List<Flow<*>> get() = emptyList()

    override fun createView(): View = super.createView().apply {
        var isFirst = true
        themed {
            if (!isFirst) {
                reload(animated = false)
                updateBar()
            }
            isFirst = false
        }
        whileAttached { merge(*changes.map { it.drop(1) }.toTypedArray()).collect { reload() } }
    }

    override fun onShow() = reload(animated = false)

    /** A row that opens a menu of its values in place. */
    protected fun <T> menuRow(
        id: String,
        title: String,
        symbol: String? = null,
        tile: Int? = null,
        choices: List<Pair<T, String>>,
        chosen: T,
        isEnabled: Boolean = true,
        choose: (T) -> Unit,
    ) = ListRow.Item(
        id, title, value = choices.firstOrNull { it.first == chosen }?.second.orEmpty(), symbol = symbol, tile = tile,
        accessory = ListRow.Accessory.MENU, isEnabled = isEnabled,
    ) { row ->
        showMenu(
            row,
            choices.map { (value, text) ->
                MenuItem(text, isChecked = value == chosen) {
                    choose(value)
                    reload()
                }
            },
        )
    }

    /** The menu grows out of the value at the row's end. */
    protected fun showMenu(row: View, items: List<MenuItem>) {
        val at = IntArray(2)
        row.getLocationInWindow(at)
        val end = if (row.isRtl) at[0] + row.dp(16f) else at[0] + row.width - row.dp(16f)
        Menus.show(context, RectF(end, at[1].toFloat(), end, at[1] + row.height.toFloat()), items)
    }
}

/** One value out of a list on a page of its own. */
class ChoiceScreen(
    context: Context,
    private val name: Int,
    private val setting: com.levochkaa.openarc.data.Settings.Setting<String>,
    private val sections: ChoiceScreen.() -> List<Section>,
) : SettingsList(context) {
    class Section(val choices: List<Choice>, val header: String? = null, val footer: String? = null)

    data class Choice(val value: String, val title: String, val subtitle: String? = null, val symbol: String? = null)

    override val title get() = context.getString(name)

    /** Another app may bring or take a choice. */
    override fun createView(): View = super.createView().apply { onReturn { reload(animated = false) } }

    override fun ListBuilder.build() {
        for (section in sections()) {
            section(header = section.header, footer = section.footer) {
                for (choice in section.choices) {
                    add(
                        ListRow.Item(
                            choice.value, choice.title, choice.subtitle, symbol = choice.symbol,
                            accessory = if (choice.value == setting.value) ListRow.Accessory.CHECK else ListRow.Accessory.NONE,
                        ) {
                            setting.value = choice.value
                            reload()
                        },
                    )
                }
            }
        }
    }
}

/** Runs [work] each time the app comes back to the front while the view is shown, as after a trip to the system's settings. */
internal fun View.onReturn(work: () -> Unit) {
    val lifecycle = context.activity.lifecycle
    val observer = androidx.lifecycle.LifecycleEventObserver { _, event ->
        if (event == androidx.lifecycle.Lifecycle.Event.ON_RESUME) work()
    }
    addOnAttachStateChangeListener(object : View.OnAttachStateChangeListener {
        override fun onViewAttachedToWindow(view: View) = lifecycle.addObserver(observer)

        override fun onViewDetachedFromWindow(view: View) = lifecycle.removeObserver(observer)
    })
}

/** Site names in alphabetical order whatever the case, as the language sorts them. */
internal fun collator(): java.text.Collator = java.text.Collator.getInstance().apply { strength = java.text.Collator.SECONDARY }

internal fun Context.percent(share: Float): String =
    java.text.NumberFormat.getPercentInstance(resources.configuration.locales[0]).format(share)

internal val Context.onOff: (Boolean) -> String get() = { getString(if (it) R.string.oa_on else R.string.oa_off) }

/** The share of the window a sheet takes to be as high as its content: a fixed part and one that grows with the font. */
internal fun Context.detent(fixed: Float, scaled: Float = 0f): Float {
    val height = dp(fixed + scaled * maxOf(1f, resources.configuration.fontScale)) + window.edges.bottom
    return (height / window.height).coerceIn(0.1f, 0.95f)
}
