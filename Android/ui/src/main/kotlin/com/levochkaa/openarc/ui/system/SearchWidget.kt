package com.levochkaa.openarc.ui.system

import android.app.PendingIntent
import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.util.SizeF
import android.view.View
import android.widget.RemoteViews
import com.levochkaa.openarc.data.workspace.AppLink
import com.levochkaa.openarc.ui.R

/** Search, Voice Search and New Tab, one tap from the Home Screen. It shows the same thing all the time. */
class SearchWidget : AppWidgetProvider() {
    override fun onUpdate(context: Context, manager: AppWidgetManager, ids: IntArray) {
        for (id in ids) manager.updateAppWidget(id, views(context, manager.getAppWidgetOptions(id)))
    }

    override fun onAppWidgetOptionsChanged(context: Context, manager: AppWidgetManager, id: Int, options: Bundle) {
        // From Android 12 on the launcher picks the size itself.
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) manager.updateAppWidget(id, views(context, options))
    }

    companion object {
        /** The least width of the medium widget, in dp: two titled buttons side by side. */
        private const val MEDIUM = 250

        private fun views(context: Context, options: Bundle): RemoteViews {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                return RemoteViews(
                    mapOf(SizeF(110f, 110f) to views(context, false), SizeF(MEDIUM.toFloat(), 110f) to views(context, true)),
                )
            }
            // The least width is the one the widget has in portrait, the greatest in landscape.
            val portrait = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH)
            val landscape = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH)
            return RemoteViews(views(context, landscape >= MEDIUM), views(context, portrait >= MEDIUM))
        }

        fun views(context: Context, isMedium: Boolean): RemoteViews = RemoteViews(context.packageName, R.layout.widget_search).apply {
            val visibility = if (isMedium) View.VISIBLE else View.GONE
            setViewVisibility(R.id.widget_field_microphone, visibility)
            setViewVisibility(R.id.widget_voice_title, visibility)
            setViewVisibility(R.id.widget_new_tab_title, visibility)
            setOnClickPendingIntent(R.id.widget_field, open(context, AppLink.SEARCH))
            setOnClickPendingIntent(R.id.widget_voice, open(context, AppLink.VOICE_SEARCH))
            setOnClickPendingIntent(R.id.widget_new_tab, open(context, AppLink.NEW_TAB))
            context.packageManager.getLaunchIntentForPackage(context.packageName)?.let {
                setOnClickPendingIntent(android.R.id.background, pending(context, it))
            }
        }

        private fun open(context: Context, link: AppLink) = pending(context, link.intent(context))

        private fun pending(context: Context, intent: Intent) =
            PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }
}

/** Opens the browser to follow this link, in the window it has. */
internal fun AppLink.intent(context: Context): Intent =
    Intent(Intent.ACTION_VIEW, uri).setPackage(context.packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
