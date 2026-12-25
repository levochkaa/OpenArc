package com.levochkaa.openarc.data.privacy

import com.levochkaa.openarc.engine.ContentBlockingRules.Kind
import uniffi.openarc_core.CoreFilterListKind
import uniffi.openarc_core.coreContentBlockingUsesRegionalAds

/** A list behind one of the blocker's three switches. The app ships a copy that works until the first download. */
internal enum class MainList(val kind: Kind, val fileName: String, val asset: String, val url: String) {
    EASY_LIST(Kind.ADS, "ads", "filter-list-easylist.txt", "https://easylist.to/easylist/easylist.txt"),

    /** The ad networks of Russian-speaking countries, which EasyList leaves out. */
    RU_AD_LIST(
        Kind.ADS, "ads-ruadlist", "filter-list-ruadlist.txt", "https://easylist-downloads.adblockplus.org/advblock.txt",
    ),
    EASY_PRIVACY(
        Kind.TRACKERS, "trackers", "filter-list-easyprivacy.txt", "https://easylist.to/easylist/easyprivacy.txt",
    ),
    COOKIE_LIST(
        Kind.COOKIE_BANNERS, "cookieBanners", "filter-list-easylist-cookie.txt",
        "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt",
    );

    companion object {
        /** The lists behind the switches [kinds] for a person who reads [languages]. */
        fun of(kinds: Set<Kind>, languages: List<String>): List<MainList> {
            val usesRegionalAds = Kind.ADS in kinds && coreContentBlockingUsesRegionalAds(languages.map { it.substringBefore('-') })
            return entries.filter { it.kind in kinds && (it != RU_AD_LIST || usesRegionalAds) }
        }

        /** Adblock Plus lists open with their syntax header; an error page does not. */
        fun isList(text: ByteArray): Boolean = text.size > 10_000 && String(text, 0, 13) == "[Adblock Plus"
    }
}

/** A list the person can add. It has no copy in the app: it downloads when it is turned on. */
enum class ExtraList(val key: String, val author: String, internal val url: String) {
    ANNOYANCES("annoyances", "AdGuard", ADGUARD + "14_optimized.txt"),
    MOBILE_ADS("mobileAds", "AdGuard", ADGUARD + "11.txt"),
    TRACKING("tracking", "uAssets", UASSETS + "privacy.txt"),
    APP_BANNERS("banners", "AdGuard", ADGUARD + "20.txt"),
    DNS("dns", "AdGuard", ADGUARD + "15_optimized.txt"),
    BADWARE("badware", "uAssets", UASSETS + "badware.txt"),
    SCAMS("scams", "HaGeZi", GITHUB + "hagezi/dns-blocklists/main/adblock/fake.txt"),
    GAMBLING("gambling", "Steven Black", GITHUB + "StevenBlack/hosts/master/alternates/gambling-only/hosts"),
    UBLOCK("extra", "uAssets", UASSETS + "filters.txt"),

    /** Not blocked: its sites open in private tabs. */
    ADULT("adult", "Steven Black", GITHUB + "StevenBlack/hosts/master/alternates/porn-only/hosts");

    /** The switch whose exceptions the list follows on a site. */
    val kind: Kind
        get() = when (this) {
            ANNOYANCES -> Kind.ANNOYANCES
            TRACKING -> Kind.TRACKERS
            else -> Kind.ADS
        }

    /** Whether it is on until the person decides. */
    internal val isDefault get() = this == ANNOYANCES

    internal val settingKey get() = "BrowserMobileSettings.filter.$key"
    internal val dateKey get() = "openarc.mobile.2.$key"

    /** What the blocker reads for a [download]; null when it is no list. */
    internal fun filters(download: ByteArray): ByteArray? {
        if (download.size !in 1024..16_000_000) return null
        // Lists open with a header or a comment. A page saying what went wrong does not.
        val first = download.firstOrNull { it > ' '.code }?.toInt()?.toChar()
        if (first == null || first !in "[!#") return null
        if (this != GAMBLING) return download
        return HostsFile.hosts(download).joinToString("\n") { "||$it^" }.ifEmpty { null }?.toByteArray()
    }
}

private const val GITHUB = "https://raw.githubusercontent.com/"
private const val UASSETS = GITHUB + "uBlockOrigin/uAssets/master/filters/"
/** AdGuard's own copy on GitHub. Its list server refuses networks that ask a few times in a row. */
private const val ADGUARD = GITHUB + "AdguardTeam/FiltersRegistry/master/platforms/extension/ublock/filters/"

internal val Kind.key: String
    get() = when (this) {
        Kind.ADS -> "ads"
        Kind.TRACKERS -> "trackers"
        Kind.COOKIE_BANNERS -> "cookieBanners"
        Kind.ANNOYANCES -> "annoyances"
        Kind.POPUPS -> "popups"
    }

/** Null for what the core keeps apart from the main three lists. */
internal val Kind.core: CoreFilterListKind?
    get() = when (this) {
        Kind.ADS -> CoreFilterListKind.ADS
        Kind.TRACKERS -> CoreFilterListKind.TRACKERS
        Kind.COOKIE_BANNERS -> CoreFilterListKind.COOKIE_BANNERS
        Kind.ANNOYANCES, Kind.POPUPS -> null
    }

internal object HostsFile {
    private val space = Regex("\\s+")

    /** The names a hosts file sends to `0.0.0.0`. */
    fun hosts(file: ByteArray): Sequence<String> = file.inputStream().bufferedReader().lineSequence().mapNotNull { line ->
        val parts = line.split(space, limit = 3)
        val host = parts.getOrNull(1)?.lowercase()
        host?.takeIf { parts[0] == "0.0.0.0" && '.' in it && it != "0.0.0.0" }
    }
}

/** A hundred thousand hosts as sorted hashes: under a megabyte, where a set of strings takes over ten. */
internal class HostSet(hosts: Sequence<String>) {
    private val hashes = hosts.map { hash(it, 0) }.toMutableList().toLongArray().apply { sort() }

    val isEmpty: Boolean get() = hashes.isEmpty()

    /** Whether the host or a domain above it is in the set. */
    fun covers(host: String): Boolean {
        val name = host.trim('.').lowercase()
        var start = 0
        while (name.indexOf('.', start) > 0) {
            if (hashes.binarySearch(hash(name, start)) >= 0) return true
            start = name.indexOf('.', start) + 1
        }
        return false
    }

    /** FNV-1a, 64 bits. */
    private fun hash(name: String, start: Int): Long {
        var hash = -0x340d631b7bdddcdbL
        for (index in start until name.length) hash = (hash xor name[index].code.toLong()) * 0x100000001b3L
        return hash
    }
}
