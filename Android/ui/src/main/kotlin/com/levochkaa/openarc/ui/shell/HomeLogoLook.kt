package com.levochkaa.openarc.ui.shell

/**
 * The home mark's colors for a launcher icon, from the icon's own (script/app_icon/make_icons.py), for the dark backdrop.
 * Each list runs from the top left to the bottom right. iOS has the same ones in `BrowserMobileHomeLogoLook`.
 */
internal class HomeLogoLook(
    val outline: List<Int>,
    val leg: List<Int>,
    val arch: List<Int>,
    /** Glowing lines along the shapes' edges. */
    val legLine: Int? = null,
    val archLine: Int? = null,
) {
    companion object {
        private val WHITE = colors(0xFFFFFF)
        private val INK = colors(0x111111)
        private val HOLOGRAM = colors(0xC9F5EC, 0xE4D9FF, 0xFFD9EC, 0xD3E9FF)

        val ORIGINAL = HomeLogoLook(
            outline = colors(0x1C1A1A),
            leg = colors(0x5E9EFF, 0x4757F0, 0x5C33C4),
            arch = colors(0xFF9E6B, 0xF54D63, 0xCC3080),
        )

        /** By the icon's key in `AppIcons`. */
        val ALL = mapOf(
            "Original" to ORIGINAL,
            "Candy" to HomeLogoLook(WHITE, leg = colors(0x8EA0FF, 0x5B5FEF), arch = colors(0xFFB0BE, 0xF2648C)),
            "Neon" to HomeLogoLook(
                outline = colors(0x1B0B3D),
                leg = colors(0x1B0B3D, 0x3A0D58),
                arch = colors(0x1B0B3D, 0x3A0D58),
                legLine = 0xFFB6A8FF.toInt(),
                archLine = 0xFFFF8BE6.toInt(),
            ),
            "Hologram" to HomeLogoLook(colors(0x1E2230), leg = HOLOGRAM, arch = HOLOGRAM),
            "Sunset" to HomeLogoLook(colors(0x1D1236), leg = colors(0xFFC15E, 0xFF5E7E), arch = colors(0x8B6CFF, 0xE64FC8)),
            "Sticker" to HomeLogoLook(WHITE, leg = colors(0x3F6BF0), arch = colors(0xF2633F)),
            "Monochrome" to HomeLogoLook(WHITE, leg = INK, arch = INK),
            "HologramMonochrome" to HomeLogoLook(HOLOGRAM, leg = INK, arch = INK),
        )

        fun of(key: String?) = ALL[key] ?: ORIGINAL

        private fun colors(vararg values: Int) = values.map { it or (0xFF shl 24) }
    }
}
