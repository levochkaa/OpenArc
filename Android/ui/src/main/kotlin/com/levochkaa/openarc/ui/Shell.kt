package com.levochkaa.openarc.ui

import android.graphics.Rect
import android.view.View
import com.levochkaa.openarc.data.Workspace

/** Where a short message shows. */
interface Messages {
    /** Above the bar; [action] is its button, such as Undo. */
    fun toast(text: String, symbol: String? = null, action: ToastAction? = null)
}

/** What a screen asks of the window it is in. `ui.shell` implements it, the gallery fakes it. */
interface Shell : Messages {
    val services: Services

    val workspace: Workspace

    /** Closes every sheet and panel and shows [url] in a new tab, or in the selected one when it is blank. */
    fun open(url: String, isPrivate: Boolean = false)

    fun openInBackground(url: String)

    /** Closes every sheet and panel, so the page shows. */
    fun showPage()

    fun show(screen: ShellScreen)

    /** The system's share sheet; [anchor] is where a large window points it. */
    fun share(url: String, title: String?, anchor: View? = null)

    /** The page's area in the window, in pixels, for what flies out of it or into it. */
    val pageFrame: Rect
}

/**
 * [isUndo]: its toast belongs to the tab switcher and leaves with it. [onLeave] runs once the toast is gone without a tap
 * on the button.
 */
class ToastAction(val title: String, val isUndo: Boolean = false, val onLeave: () -> Unit = {}, val run: () -> Unit)

/** The places a screen, a shortcut, a widget or a link can lead to. */
sealed interface ShellScreen {
    data class Search(val text: String = "", val isNewTab: Boolean = false, val isPrivate: Boolean = false) : ShellScreen

    data object PageMenu : ShellScreen

    data object Find : ShellScreen

    data object Tabs : ShellScreen

    data object Spaces : ShellScreen

    data object Archive : ShellScreen

    /** In a sheet of its own, which Back closes; Settings push theirs. */
    data object Downloads : ShellScreen

    data object Account : ShellScreen

    data object Settings : ShellScreen

    /** The page menu with its Site Settings open. */
    data object Blocking : ShellScreen
    data object Permissions : ShellScreen

    /** The welcome of the first launch, again. */
    data object Onboarding : ShellScreen

    /** The installed extensions, in Settings, or the page of the one with [id]. */
    data class Extensions(val id: String? = null) : ShellScreen

    /** The page menu with the extensions' buttons for the page. */
    data object ExtensionActions : ShellScreen

    data object Summary : ShellScreen

    data class Answer(val question: String) : ShellScreen

    data class Chat(val id: String? = null, val question: String? = null) : ShellScreen

    data object Voice : ShellScreen
}
