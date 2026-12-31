package com.levochkaa.openarc.ui.search

import com.levochkaa.openarc.ui.shell.mix

/** Search's colors over its glass: [darkness] 0 in the system's light look, 1 in the dark one and in Incognito. */
internal class SearchInk(val darkness: Float) {
    val text = mix(0xFF1C1C1E.toInt(), -1, darkness)
    val secondary = mix(0x993C3C43.toInt(), 0x80FFFFFF.toInt(), darkness)
    val hint = mix(0x803C3C43.toInt(), 0x73FFFFFF, darkness)

    /** A symbol at the start of a row, and the pill at its end. */
    val symbol = mix(0xCC1C1C1E.toInt(), 0xCCFFFFFF.toInt(), darkness)
    val pill = mix(0x14000000, 0x1FFFFFFF, darkness)
    val pressed = mix(0x12000000, 0x1CFFFFFF, darkness)

    /** The field's buttons. */
    val idle = mix(0x993C3C43.toInt(), 0x8CFFFFFF.toInt(), darkness)
    val clear = mix(0x993C3C43.toInt(), 0xBFFFFFFF.toInt(), darkness)
    val active = mix(0xE61C1C1E.toInt(), 0xE6FFFFFF.toInt(), darkness)

    val field = mix(0x14000000, 0x1AFFFFFF, darkness)
    val border = mix(0x1F000000, 0x1FFFFFFF, darkness)

    /** The field while it is still a piece of the floating bar on its way. */
    val seat = mix(0x24000000, 0x2EFFFFFF, darkness)

    val isDark: Boolean get() = darkness > 0.5f
}
