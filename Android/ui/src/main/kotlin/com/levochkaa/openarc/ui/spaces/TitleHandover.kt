package com.levochkaa.openarc.ui.spaces

/**
 * Where the names of the Spaces stand while the pages settle, in pages from the middle. Only the name that leaves and
 * the one that comes take part, however many pages go by between them.
 * [leaving] is [lead] pages from the middle when the pages are at [start], on their way to page [target].
 */
internal class TitleHandover(
    private val leaving: String, private val coming: String, private val lead: Float,
    private val start: Float, private val target: Int,
) {
    /** How far a Space's name is with the pages at [position]; null for a name that does not show. */
    fun distance(id: String, position: Float): Float? {
        val way = target - start
        val share = if (way == 0f) 1f else (position - start) / way
        // Towards where its page comes from.
        val side = if (way < 0) -1f else 1f
        return when {
            leaving == coming -> if (id == coming) lead * (1 - share) else null
            id == coming -> side * (1 - share)
            id == leaving -> lead + (-side - lead) * share
            else -> null
        }
    }
}
