package com.levochkaa.openarc.engine

import android.app.Activity
import android.content.Context
import android.net.Uri
import android.view.View
import kotlinx.coroutines.flow.StateFlow

/** What a tapped link to another site does when an app claims it. */
enum class AppLinks(val id: String) {
    OPEN_APP("app"),

    /** The site opens in the tab and [PageEngine.Listener.onAppLink] offers the app. */
    ASK("ask"),
    STAY("browser");

    companion object {
        fun of(id: String): AppLinks = entries.firstOrNull { it.id == id } ?: OPEN_APP
    }
}

/** The process's engine: what all windows share. */
interface BrowserEngine {
    val capabilities: Set<EngineCapability>

    /** Shown in About and Licenses, such as "Chromium 160.0.8195.45". */
    val versionName: String

    fun createPageEngine(activity: Activity): PageEngine

    val downloads: EngineDownloads

    /** Null when the engine runs no extensions. */
    val extensions: EngineExtensions?

    /** Replaces what is blocked, on pages that load from now on. */
    fun setContentBlocking(rules: ContentBlockingRules)

    fun setAdaptiveDarkMode(settings: AdaptiveDarkMode)

    /** Loads sites over HTTPS alone, this device's own servers aside; one without it shows an error. */
    fun setHttpsOnly(isOn: Boolean) {}

    /** Keeps the device's model and Android version from the sites that ask for them. */
    fun setDeviceHidden(isHidden: Boolean) {}

    /** A flick carries a page half as far, and flicks in a row do not add up. */
    fun setSmoothScrolling(isOn: Boolean) {}

    /** Refuses the windows a page opens without a tap, but not on [allowedSites] and their subdomains. */
    fun setPopupsBlocked(isOn: Boolean, allowedSites: Set<String>) {}

    /** A private page's links always stay. */
    fun setAppLinks(choice: AppLinks) {}

    /**
     * Sites that open in private tabs alone. An ordinary page's own GET of one goes to
     * [PageEngine.Listener.onOpenInNewTab] as private instead. [matches] is quick and may run on any thread.
     */
    fun setPrivateSites(matches: (url: String) -> Boolean) {}

    /**
     * Who opens an address a site asks for without a page, from its notification above all: a window takes it, and the
     * site hears of its page. [open]'s `isOwn` says that the address is the site's own, so its installed app may be the place.
     */
    fun setSiteOpener(open: (url: String, isOwn: Boolean) -> Unit) {}

    fun clearWebsiteData(completion: () -> Unit)

    /** Clears only [kinds], for all sites. */
    fun clearWebsiteData(kinds: Set<WebsiteDataKind>, completion: () -> Unit) = clearWebsiteData(completion)

    /** The sites that keep data here, by host. */
    fun websiteData(completion: (List<WebsiteData>) -> Unit) = completion(emptyList())

    /** Removes everything [host] and its subdomains keep. */
    fun removeWebsiteData(host: String, completion: () -> Unit) = completion()

    /** A site's remembered permissions; a missing one asks. */
    fun permissions(origin: String): Map<PagePermission, Boolean>

    fun setPermission(origin: String, permission: PagePermission, allowed: Boolean?)
}

enum class WebsiteDataKind {
    /** Every open page's back and forward list, and what else tells where the person was. */
    HISTORY,
    CACHE,

    /** Cookies, storage, service workers: everything a site keeps but the cache. */
    SITE_DATA,
}

data class WebsiteData(val host: String, val kinds: Set<Kind>) {
    enum class Kind { COOKIES, CACHE, LOCAL_STORAGE, SESSION_STORAGE, INDEXED_DB, SERVICE_WORKERS }
}

enum class EngineCapability {
    EXTENSIONS,
    PROTECTED_MEDIA,
    BACKGROUND_AUDIO,
    PICTURE_IN_PICTURE,

    /** The page draws its own pull past the top; otherwise the shell moves the view. */
    OVERSCROLL,
}

/** The blocker's lists as Adblock Plus text, parsed by the core, and where each is off. */
data class ContentBlockingRules(
    val lists: List<FilterList>,
    /** Hosts where nothing is blocked. */
    val allowedSites: Set<String>,
    /** Hosts that let one kind of list through. */
    val allowedSitesByKind: Map<Kind, Set<String>>,
) {
    enum class Kind {
        ADS, TRACKERS, COOKIE_BANNERS,

        /** Popups and widgets on pages. */
        ANNOYANCES,

        /** Windows a page opens without a tap. No list is of this kind. */
        POPUPS,
    }

    /** [path] is a file of filter lines; [version] changes with its contents. */
    data class FilterList(val id: String, val kind: Kind, val path: String, val version: String)
}

data class AdaptiveDarkMode(val isOn: Boolean, val exceptions: Set<String>)

/** Transfers, which outlive the window and page that started them. */
interface EngineDownloads {
    var listener: Listener?

    interface Listener {
        /**
         * A transfer knows its file name; nothing is written until [answer] says true, and false drops it.
         */
        fun onAsk(download: EngineDownload, answer: (Boolean) -> Unit)

        fun onChanged(download: EngineDownload)
    }

    fun start(url: String, referrer: String?, suggestedName: String?, isPrivate: Boolean)

    fun pause(id: String)

    fun resume(id: String)

    fun cancel(id: String)
}

data class EngineDownload(
    val id: String,
    val url: String,
    val fileName: String,
    val mimeType: String?,
    val receivedBytes: Long,
    val totalBytes: Long?,
    val status: Status,
    /** Where the bytes are; the browser moves a finished file to its own folder. */
    val path: String?,
    val error: String? = null,
    val isPrivate: Boolean = false,
    /** It stands still because the disk is full. */
    val isOutOfSpace: Boolean = false,
    /** The page made the file itself, so [url] is the page's. */
    val isGenerated: Boolean = false,
    /** The engine warns about it: files of its type can do harm, or its address is on a list of malware. */
    val isDangerous: Boolean = false,
) {
    enum class Status { ASKING, RUNNING, PAUSED, COMPLETED, CANCELLED, FAILED }
}

interface EngineExtensions {
    val installed: StateFlow<List<EngineExtension>>

    /** Installs from the store after the person agreed to [EngineExtensionPrompt.permissions]. */
    fun install(storeId: String, confirm: (EngineExtensionPrompt, (Boolean) -> Unit) -> Unit, completion: (Result<Unit>) -> Unit)

    /** An unpacked folder or a .crx the person picked. */
    fun install(context: Context, file: Uri, completion: (Result<Unit>) -> Unit)

    fun uninstall(id: String)

    fun setEnabled(id: String, isEnabled: Boolean)

    fun setAllowedInPrivate(id: String, isAllowed: Boolean)

    /** Lets the extension run scripts that did not come with it, such as a person's own. */
    fun setUserScriptsAllowed(id: String, isAllowed: Boolean)

    /** [isLimited] keeps the extension from every site but those of [setSiteAllowed], none at first. */
    fun setSitesLimited(id: String, isLimited: Boolean)

    /** [host] and the sites under it. */
    fun setSiteAllowed(id: String, host: String, isAllowed: Boolean)

    fun checkForUpdates(completion: (updated: Int) -> Unit)

    /** The toolbar buttons for a page, with their badge and icon there. */
    fun actions(pageId: String): List<EngineExtensionAction>

    /** Counts the changes in [actions]: an icon that has loaded, a badge. */
    val actionsRevision: StateFlow<Int>

    /** Runs the action; the engine calls [showPopup] when it has a popup, with a view that sizes itself. */
    fun perform(extensionId: String, pageId: String, showPopup: (EngineExtensionPopup) -> Unit)

    /** The options page's address, or null. */
    fun optionsUrl(id: String): String?
}

data class EngineExtension(
    val id: String,
    val name: String,
    val version: String,
    val description: String,
    val isEnabled: Boolean,
    val isAllowedInPrivate: Boolean,
    val permissions: List<String>,
    val icon: ByteArray?,
    val hasOptions: Boolean,
    val error: String? = null,
    /** Null when the extension works on no sites. */
    val sites: ExtensionSites? = null,
    /** Null when the extension has no use for user scripts. */
    val areUserScriptsAllowed: Boolean? = null,
)

/** The sites an extension runs on: [hosts] and what is under them, or every one it asked for. */
data class ExtensionSites(val isLimited: Boolean, val hosts: List<String>)

data class EngineExtensionPrompt(val name: String, val icon: ByteArray?, val permissions: List<String>)

data class EngineExtensionAction(
    val extensionId: String,
    val title: String,
    val icon: ByteArray?,
    val badge: String?,
    val badgeColor: Int?,
    val isEnabled: Boolean,
)

interface EngineExtensionPopup {
    val view: View

    var onClosed: (() -> Unit)?

    /** The most pixels the view can get; a page that wants more is made to fit. Called while the view is measured. */
    fun setRoom(width: Int, height: Int) = Unit

    fun close()
}
