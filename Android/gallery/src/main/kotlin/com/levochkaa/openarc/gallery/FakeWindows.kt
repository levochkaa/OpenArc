package com.levochkaa.openarc.gallery

import android.graphics.Color
import android.graphics.Rect
import android.view.Gravity
import android.view.View
import androidx.activity.ComponentActivity
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.window.layout.FoldingFeature
import com.levochkaa.openarc.ui.kit.WindowView
import com.levochkaa.openarc.ui.kit.dp
import com.levochkaa.openarc.ui.kit.frame
import com.levochkaa.openarc.ui.kit.rounded
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.distinctUntilChangedBy
import kotlinx.coroutines.flow.flow

/** `--es fold book|table` stands the device half open, `--ei foldAfter 2000` that many milliseconds after the start. */
fun ComponentActivity.fakeFolds(): Flow<FoldingFeature?>? {
    val fold = intent.getStringExtra("fold") ?: return null
    return flow {
        val wait = intent.getIntExtra("foldAfter", 0)
        if (wait > 0) emit(null)
        delay(wait.toLong())
        // Again when the window has another size.
        while (true) {
            emit(FakeFold(isBook = fold == "book", resources.displayMetrics.widthPixels, resources.displayMetrics.heightPixels))
            delay(300)
        }
    }.distinctUntilChangedBy { it?.bounds }
}

fun ComponentActivity.fakeWindow(): WindowView {
    val folds = fakeFolds()
    return (if (folds == null) WindowView(this) else WindowView(this, folds)).also(::cutOut)
}

/** `--es cutout top|left|right`: a camera hole 48 dp from that edge, drawn as a disc. */
fun ComponentActivity.cutOut(window: WindowView) {
    val side = intent.getStringExtra("cutout") ?: return
    val gravity = when (side) {
        "left" -> Gravity.LEFT or Gravity.CENTER_VERTICAL
        "right" -> Gravity.RIGHT or Gravity.CENTER_VERTICAL
        else -> Gravity.TOP or Gravity.CENTER_HORIZONTAL
    }
    window.addView(View(this).apply { background = rounded(Color.RED, dp(12f)) }, frame(dp(24), dp(24), gravity).apply {
        setMargins(dp(12), dp(12), dp(12), dp(12))
    })
    val room = dp(48)
    ViewCompat.setOnApplyWindowInsetsListener(window.top) { _, insets ->
        val hole = when (side) {
            "left" -> Insets.of(room, 0, 0, 0)
            "right" -> Insets.of(0, 0, room, 0)
            else -> Insets.of(0, room, 0, 0)
        }
        if (insets.getInsets(WindowInsetsCompat.Type.displayCutout()) != hole) {
            window.post {
                val cut = WindowInsetsCompat.Builder(insets).setInsets(WindowInsetsCompat.Type.displayCutout(), hole).build()
                ViewCompat.dispatchApplyWindowInsets(window, cut)
            }
        }
        insets
    }
}

/** In the middle of the window, as nothing here has a hinge. */
private class FakeFold(isBook: Boolean, width: Int, height: Int) : FoldingFeature {
    override val orientation = if (isBook) FoldingFeature.Orientation.VERTICAL else FoldingFeature.Orientation.HORIZONTAL
    override val isSeparating = true
    override val occlusionType = FoldingFeature.OcclusionType.NONE
    override val state = FoldingFeature.State.HALF_OPENED
    override val bounds = if (isBook) Rect(width / 2, 0, width / 2, height) else Rect(0, height / 2, width, height / 2)
}
