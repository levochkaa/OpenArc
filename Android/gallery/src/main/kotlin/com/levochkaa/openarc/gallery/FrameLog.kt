package com.levochkaa.openarc.gallery

import android.app.Activity
import android.os.Debug
import android.os.Handler
import android.os.HandlerThread
import android.util.Log
import android.view.FrameMetrics

/** `--ez frames true` logs each run of frames once it is over, under the tag Frames: times in ms and what was allocated. */
class FrameLog(activity: Activity) {
    private val handler = Handler(HandlerThread("frames").apply { start() }.looper)
    private val ui = LongArray(2000)
    private val layout = LongArray(2000)
    private val total = LongArray(2000)
    private var count = 0
    private var allocated = 0L
    private val report = Runnable { write() }

    init {
        activity.window.addOnFrameMetricsAvailableListener({ _, metrics, _ ->
            if (count == 0) allocated = bytes()
            if (count < ui.size) {
                layout[count] = metrics.getMetric(FrameMetrics.LAYOUT_MEASURE_DURATION)
                ui[count] = layout[count] + metrics.getMetric(FrameMetrics.INPUT_HANDLING_DURATION) +
                    metrics.getMetric(FrameMetrics.ANIMATION_DURATION) + metrics.getMetric(FrameMetrics.DRAW_DURATION)
                total[count++] = metrics.getMetric(FrameMetrics.TOTAL_DURATION)
            }
            handler.removeCallbacks(report)
            handler.postDelayed(report, 250)
        }, handler)
    }

    private fun write() {
        val kilobytes = (bytes() - allocated) / 1024
        if (count > 3) Log.i("Frames", "$count frames, ui ${spread(ui)}, layout ${spread(layout)}, all ${spread(total)}, ${kilobytes / count} KB a frame")
        count = 0
    }

    private fun spread(times: LongArray): String {
        val sorted = times.copyOf(count).apply { sort() }
        return listOf(count / 2, count * 95 / 100, count - 1).joinToString("/") { "%.1f".format(sorted[it] / 1e6) }
    }

    private fun bytes() = Debug.getRuntimeStat("art.gc.bytes-allocated").toLong()
}
