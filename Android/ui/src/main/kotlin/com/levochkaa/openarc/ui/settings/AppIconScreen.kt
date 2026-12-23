package com.levochkaa.openarc.ui.settings

import android.app.ActivityManager
import android.content.ComponentCallbacks2
import android.content.ComponentName
import android.content.Context
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.drawable.GradientDrawable
import android.view.Gravity
import android.view.View
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import com.levochkaa.openarc.ui.R
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.PressFeedback
import com.levochkaa.openarc.ui.kit.Screen
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.SymbolWeight
import com.levochkaa.openarc.ui.kit.Symbols
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.asButton
import com.levochkaa.openarc.ui.kit.centered
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.row
import com.levochkaa.openarc.ui.kit.text
import com.levochkaa.openarc.ui.kit.themed
import com.levochkaa.openarc.ui.kit.tintOf
import com.levochkaa.openarc.ui.system.Shortcuts

/**
 * The launcher icons to choose from. Each is an activity alias of the manifest named `AppIcon…` with an icon and a
 * launcher filter, and one of them is enabled at a time.
 */
class AppIcons(private val context: Context) {
    class Icon(val name: ComponentName, val key: String, val info: ActivityInfo)

    private val packages = context.packageManager

    private val found: Map<String, Icon> = run {
        val flags = PackageManager.GET_ACTIVITIES or PackageManager.MATCH_DISABLED_COMPONENTS
        packages.getPackageInfo(context.packageName, flags).activities.orEmpty()
            .filter { it.targetActivity != null && it.name.substringAfterLast('.').startsWith(PREFIX) }
            .map { Icon(ComponentName(it.packageName, it.name), it.name.substringAfterLast('.').removePrefix(PREFIX), it) }
            .associateBy { it.key }
    }

    val all: List<Icon> = TITLES.keys.mapNotNull(found::get)

    val current: Icon? get() = found[chosen] ?: all.firstOrNull { isEnabled(it) } ?: all.firstOrNull()

    private fun isEnabled(icon: Icon): Boolean = when (packages.getComponentEnabledSetting(icon.name)) {
        PackageManager.COMPONENT_ENABLED_STATE_DEFAULT -> icon.info.enabled
        else -> packages.getComponentEnabledSetting(icon.name) == PackageManager.COMPONENT_ENABLED_STATE_ENABLED
    }

    fun title(icon: Icon): String = context.getString(TITLES.getValue(icon.key))

    /**
     * The launcher gets it once the app is off the screen: the system closes a window that was opened from the icon that
     * goes, whatever is in it.
     */
    fun choose(icon: Icon) {
        val isWaiting = chosen != null
        chosen = icon.key
        if (!isWaiting) context.applicationContext.registerComponentCallbacks(Change(context.applicationContext))
    }

    /** The new one first: the launcher must never see the app without an icon. */
    private fun apply(icon: Icon) {
        set(icon, PackageManager.COMPONENT_ENABLED_STATE_ENABLED)
        for (other in all) if (other !== icon && isEnabled(other)) set(other, PackageManager.COMPONENT_ENABLED_STATE_DISABLED)
        Shortcuts.publish(context)
    }

    private class Change(private val context: Context) : ComponentCallbacks2 {
        override fun onTrimMemory(level: Int) {
            if (level != ComponentCallbacks2.TRIM_MEMORY_UI_HIDDEN) return
            // Another app's screen over a window, such as a file picker, is on its way back to it.
            val tasks = context.getSystemService(ActivityManager::class.java).appTasks
            if (tasks.any { it.taskInfo?.topActivity?.packageName.let { top -> top != null && top != context.packageName } }) return
            context.unregisterComponentCallbacks(this)
            val icons = AppIcons(context)
            val icon = icons.current
            chosen = null
            icon?.let(icons::apply)
        }

        override fun onConfigurationChanged(newConfig: Configuration) = Unit

        @Deprecated("Deprecated in Java")
        override fun onLowMemory() = Unit
    }

    private fun set(icon: Icon, state: Int) = packages.setComponentEnabledSetting(icon.name, state, PackageManager.DONT_KILL_APP)

    companion object {
        const val PREFIX = "AppIcon"

        /** Waits for the app to leave the screen. */
        private var chosen: String? = null

        val TITLES = linkedMapOf(
            "Original" to R.string.oa_original,
            "Candy" to R.string.oa_candy,
            "Neon" to R.string.oa_neon,
            "Hologram" to R.string.oa_hologram,
            "Sunset" to R.string.oa_sunset,
            "Sticker" to R.string.oa_sticker,
            "Monochrome" to R.string.oa_monochrome,
            "HologramMonochrome" to R.string.oa_hologram_monochrome,
        )
    }
}

class AppIconScreen(context: Context) : Screen(context) {
    private val icons = AppIcons(context)
    private val tiles = mutableListOf<Tile>()

    override val title get() = context.getString(R.string.oa_app_icon)

    override fun createView(): View = context.column {
        addView(tileRow(), linear())
        addView(
            context.text(TextStyle.FOOTNOTE, context.getString(R.string.oa_the_new_icon_appears_once_you_leave_openarc)) { it.secondaryLabel }.centered(),
            linear().apply { setMargins(dp(20), 0, dp(20), dp(12)) },
        )
    }

    private fun tileRow() = HorizontalScrollView(context).apply {
        isHorizontalScrollBarEnabled = false
        clipToPadding = false
        addView(context.row {
            gravity = Gravity.TOP
            setPaddingRelative(dp(14), dp(12), dp(14), dp(12))
            for (icon in icons.all) {
                val tile = Tile(context, icons.title(icon), icon.info.loadIcon(context.packageManager)) {
                    icons.choose(icon)
                    show()
                }
                tiles += tile
                addView(tile, linear(dp(76), com.levochkaa.openarc.ui.kit.WRAP).apply { marginEnd = dp(10) })
            }
        })
        show()
    }

    private fun show() {
        val current = icons.current
        icons.all.forEachIndexed { index, icon -> tiles[index].isSelected = icon === current }
    }

    /** The icon with a ring and a check when it is the launcher's. */
    private class Tile(context: Context, title: String, icon: android.graphics.drawable.Drawable, onClick: () -> Unit) :
        LinearLayout(context) {
        private val ring = ImageView(context).apply {
            setImageDrawable(icon)
            setPadding(dp(6), dp(6), dp(6), dp(6))
        }
        private val mark = ImageView(context).apply { scaleType = ImageView.ScaleType.CENTER }

        init {
            orientation = VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            addView(ring, linear(dp(76), dp(76)))
            addView(mark, linear(dp(24), dp(24)).apply { topMargin = dp(8) })
            contentDescription = title
            asButton()
            setOnClickListener { onClick() }
            PressFeedback(this, 0.94f)
            themed { draw(it) }
        }

        override fun setSelected(selected: Boolean) {
            super.setSelected(selected)
            draw(Palette.of(context))
        }

        private fun draw(palette: Palette) {
            ring.background = if (!isSelected) null else GradientDrawable().apply {
                cornerRadius = dp(19f)
                setStroke(dp(2), palette.blue)
            }
            mark.setImageDrawable(Symbols.drawable(context, if (isSelected) "checkmark.circle.fill" else "circle", 20f, SymbolWeight.REGULAR))
            mark.imageTintList = tintOf(if (isSelected) palette.blue else palette.tertiaryLabel)
        }
    }

    companion object {
        fun show(context: Context) = Sheet.show(context, AppIconScreen(context), { context.detent(268f) })
    }
}
