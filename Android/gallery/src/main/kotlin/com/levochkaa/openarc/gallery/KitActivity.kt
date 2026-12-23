package com.levochkaa.openarc.gallery

import android.content.Context
import android.graphics.Color
import android.graphics.LinearGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.drawable.PaintDrawable
import android.os.Bundle
import android.view.Gravity
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import com.levochkaa.openarc.ui.kit.Alert
import com.levochkaa.openarc.ui.kit.AlertAction
import com.levochkaa.openarc.ui.kit.AlertField
import com.levochkaa.openarc.ui.kit.BarAction
import com.levochkaa.openarc.ui.kit.GlassLevel
import com.levochkaa.openarc.ui.kit.ListBuilder
import com.levochkaa.openarc.ui.kit.ListRow
import com.levochkaa.openarc.ui.kit.ListScreen
import com.levochkaa.openarc.ui.kit.MenuItem
import com.levochkaa.openarc.ui.kit.Menus
import com.levochkaa.openarc.ui.kit.Palette
import com.levochkaa.openarc.ui.kit.Sheet
import com.levochkaa.openarc.ui.kit.SwipeAction
import com.levochkaa.openarc.ui.kit.TextStyle
import com.levochkaa.openarc.ui.kit.column
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.linear
import com.levochkaa.openarc.ui.kit.text

/** Shows the kit's pieces over a colorful backdrop. */
class KitActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val window = fakeWindow()
        setContentView(window)
        window.content.background = PaintDrawable().apply {
            shape = android.graphics.drawable.shapes.RectShape()
            shaderFactory = object : android.graphics.drawable.ShapeDrawable.ShaderFactory() {
                override fun resize(width: Int, height: Int) = LinearGradient(
                    0f, 0f, width.toFloat(), height.toFloat(),
                    intArrayOf(0xFFFF7A59.toInt(), 0xFFFFD166.toInt(), 0xFF06D6A0.toInt(), 0xFF118AB2.toInt()), null, Shader.TileMode.CLAMP,
                )
            }
        }
        window.content.addView(
            column {
                gravity = Gravity.CENTER_HORIZONTAL
                setPadding(0, dp(80), 0, 0)
                for ((title, action) in entries()) {
                    addView(
                        text(TextStyle.TITLE2, title) { Color.BLACK }.apply {
                            setPadding(dp(16), dp(16), dp(16), dp(16))
                            setOnClickListener { action(this) }
                        },
                        linear(),
                    )
                }
            },
        )
        GlassLevel.override = intent.getStringExtra("glass")?.let(GlassLevel::valueOf)
        when (intent.getStringExtra("show")) {
            "sheet" -> window.post { Sheet.show(this, KitList(this)) }
            "half" -> window.post { Sheet.show(this, KitList(this), detent = { 0.5f }) }
            "alert" -> window.post { alert() }
            "prompt" -> window.post { prompt() }
            "menu" -> window.postDelayed({ Menus.show(this, RectF(dp(200f), dp(160f), dp(240f), dp(200f)), menu()) }, 300)
        }
    }

    private fun entries(): List<Pair<String, (android.view.View) -> Unit>> = listOf(
        "Sheet" to { _ -> Sheet.show(this, KitList(this)) },
        "Half sheet" to { _ -> Sheet.show(this, KitList(this), detent = { 0.5f }) },
        "Menu" to { view -> Menus.show(view, menu()) },
        "Alert" to { _ -> alert() },
        "Prompt" to { _ -> prompt() },
    )

    private fun menu() = listOf(
        MenuItem("Copy Link", "link"),
        MenuItem("Share…", "square.and.arrow.up"),
        MenuItem.divider(),
        MenuItem("Text Size", submenu = listOf(MenuItem("100%", isChecked = true), MenuItem("125%", isChecked = false))),
        MenuItem("Delete", "trash", isDestructive = true),
    )

    private fun alert() {
        Alert(
            this, "Delete this Space?", "Its tabs move to the Archive.",
            actions = listOf(AlertAction("Cancel", AlertAction.Role.CANCEL), AlertAction("Delete", AlertAction.Role.DESTRUCTIVE)),
        ).show()
    }

    private fun prompt() {
        Alert(
            this, "example.com says", "What is your name?", listOf(AlertField("Name")),
            listOf(AlertAction("Cancel", AlertAction.Role.CANCEL), AlertAction("OK", AlertAction.Role.PREFERRED)),
        ).show()
    }
}

private class KitList(context: Context) : ListScreen(context) {
    override val title = "Settings"
    override val actions = listOf(BarAction("Edit") {})
    private var isOn = true
    private var hasRow = true

    override fun ListBuilder.build() {
        val palette = Palette.of(context)
        section(header = "Search", footer = "Suggestions come from the search engine you choose.") {
            add(ListRow.Item("engine", "Search Engine", value = "Google", symbol = "magnifyingglass", tile = palette.blue, accessory = ListRow.Accessory.CHEVRON) { push(KitList(context)) })
            add(ListRow.Switch("dark", "Adaptive Dark Mode", isOn, subtitle = "Darkens sites without a dark theme", symbol = "moon.fill", tile = palette.indigo) {
                isOn = it
                reload()
            })
        }
        section(header = "Spaces") {
            for (name in listOf("star.fill", "globe.americas.fill", "emoji:🍏", "music.note")) add(ListRow.Item(name, name, symbol = name, accessory = if (name == "star.fill") ListRow.Accessory.CHECK else ListRow.Accessory.NONE) {})
            if (hasRow) {
                add(ListRow.Item("swipe", "Swipe to delete", "example.com", symbol = "trash", role = ListRow.Role.DESTRUCTIVE, swipe = listOf(SwipeAction("Delete", "trash", true) {
                    hasRow = false
                    reload()
                })) {})
            }
        }
        section {
            add(ListRow.Field("email", "name@example.com", "", title = "Email") {})
            add(ListRow.Item("signin", "Sign In", role = ListRow.Role.ACTION) {})
        }
    }
}
