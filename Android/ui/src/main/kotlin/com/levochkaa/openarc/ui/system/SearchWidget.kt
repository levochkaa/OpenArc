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
        /** The provider's `minResizeWidth` and `minResizeHeight`. */
        private const val LEAST = 110

        /** From this width in dp on the logo fits beside the field, and from the next one titles fit the buttons. */
        private const val SMALL = 160
        private const val MEDIUM = 340

        private fun views(context: Context, options: Bundle): RemoteViews {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                return RemoteViews(listOf(LEAST, SMALL, MEDIUM).associate { SizeF(it.toFloat(), LEAST.toFloat()) to views(context, it) })
            }
            // The least width is the one the widget has in portrait, the greatest in landscape.
            val portrait = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH)
            val landscape = options.getInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH)
            return RemoteViews(views(context, landscape), views(context, portrait))
        }

        fun views(context: Context, width: Int): RemoteViews = RemoteViews(context.packageName, R.layout.widget_search).apply {
            val titles = if (width >= MEDIUM) View.VISIBLE else View.GONE
            setViewVisibility(R.id.widget_logo, if (width >= SMALL) View.VISIBLE else View.GONE)
            setViewVisibility(R.id.widget_field_microphone, titles)
            setViewVisibility(R.id.widget_voice_title, titles)
            setViewVisibility(R.id.widget_new_tab_title, titles)
            setOnClickPendingIntent(R.id.widget_field, open(context, AppLink.SEARCH))
            setOnClickPendingIntent(R.id.widget_voice, open(context, AppLink.VOICE_SEARCH))
            setOnClickPendingIntent(R.id.widget_new_tab, open(context, AppLink.NEW_TAB))
            launchIntent(context)?.let { setOnClickPendingIntent(android.R.id.background, pending(context, it)) }
        }

        /**
         * Opens the browser itself. The launcher's entry is the alias of the chosen icon, and a widget that names it
         * opens nothing once another icon is chosen.
         */
        internal fun launchIntent(context: Context): Intent? {
            val packages = context.packageManager
            val launch = packages.getLaunchIntentForPackage(context.packageName) ?: return null
            val entry = launch.component ?: return launch
            val target = packages.getActivityInfo(entry, 0).targetActivity ?: return launch
            return launch.setClassName(context, target)
        }

        private fun open(context: Context, link: AppLink) = pending(context, link.intent(context))

        private fun pending(context: Context, intent: Intent) =
            PendingIntent.getActivity(context, 0, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }
}

/** Opens the browser to follow this link, in the window it has. */
internal fun AppLink.intent(context: Context): Intent =
    Intent(Intent.ACTION_VIEW, uri).setPackage(context.packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
