package com.levochkaa.openarc.data.tips

import android.app.Activity
import kotlinx.coroutines.flow.StateFlow

/** A one-time tip as the store sells it, at a price in the person's currency. */
data class Tip(val size: Size, val price: String) {
    /** The App Store sells the same product IDs. */
    enum class Size(val productId: String) {
        SMALL("openarc.tip.small"),
        MEDIUM("openarc.tip.medium"),
        LARGE("openarc.tip.large"),
        HUGE("openarc.tip.huge"),
    }
}

/** [PENDING] is paid once a parent approves it or the person hands over the cash. */
enum class TipOutcome { PAID, PENDING, CANCELLED, FAILED }

/**
 * One-time tips to the developer. A tip unlocks nothing, so the app keeps no record of it. `Android/play-billing` sells
 * them in a copy from Google Play.
 */
interface TipJar {
    /** Cheapest first. Empty until the store has answered, and always where nothing is sold. */
    val tips: StateFlow<List<Tip>>

    /** Asks the store again, for a price that changed or an answer that never came. */
    fun refresh()

    suspend fun buy(activity: Activity, tip: Tip): TipOutcome
}
