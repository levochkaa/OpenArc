// BrowserChromeColors.swift

import AppKit

// MARK: - BrowserChromeColors

enum BrowserChromeColors {
    // MARK: Internal

    static let solidBackground = themed("solidBackground", light: rgb(246, 247, 249), dark: rgb(0, 0, 0))
    static let incognitoBackground = themed("incognitoBackground", light: rgb(13, 16, 19), dark: rgb(13, 16, 19))
    static let incognitoEmptyPage = themed("incognitoEmptyPage", light: rgb(39, 39, 42), dark: rgb(39, 39, 42))
    static let commandBarNeutralSelection = themed(
        "commandBarNeutralSelection",
        light: rgb(97, 97, 97),
        dark: rgb(48, 48, 48),
    )
    static let internalPageIcon = themed("internalPageIcon", light: rgb(56, 113, 224), dark: rgb(56, 113, 224))
    static let contentBackground = themed("contentBackground", light: rgb(255, 255, 255), dark: rgb(20, 20, 22))
    static let rowHover = themed("rowHover", light: rgba(0, 0, 0, 0.06), dark: rgba(255, 255, 255, 0.1))
    static let rowSelected = themed("rowSelected", light: rgba(0, 0, 0, 0.11), dark: rgba(255, 255, 255, 0.2))
    static let sidebarRowText = themed("sidebarRowText", light: rgb(0, 0, 0), dark: rgb(217, 217, 217))
    static let sidebarDimText = themed("sidebarDimText", light: rgba(0, 0, 0, 0.56), dark: rgba(255, 255, 255, 0.45))
    static let sidebarFolderStroke = themed("sidebarFolderStroke", light: rgb(40, 40, 40), dark: rgb(240, 240, 240))
    static let sidebarFolderBack = themed("sidebarFolderBack", light: rgb(150, 150, 150), dark: rgb(150, 150, 150))
    static let sidebarFolderFill = themed("sidebarFolderFill", light: rgb(255, 255, 255), dark: rgb(0, 0, 0))
    static let sidebarChromeForeground = themed(
        "sidebarChromeForeground",
        light: rgba(0, 0, 0, 0.59),
        dark: rgba(255, 255, 255, 0.59),
    )
    static let sidebarChromeDisabledForeground = themed(
        "sidebarChromeDisabledForeground",
        light: rgba(0, 0, 0, 0.25),
        dark: rgba(255, 255, 255, 0.25),
    )
    static let sidebarChromePressedForeground = themed(
        "sidebarChromePressedForeground",
        light: rgba(0, 0, 0, 0.92),
        dark: rgba(255, 255, 255, 0.92),
    )
    static let sidebarChromeHover = themed(
        "sidebarChromeHover",
        light: rgba(0, 0, 0, 0.077),
        dark: rgba(255, 255, 255, 0.077),
    )
    static let sidebarChromePressed = themed(
        "sidebarChromePressed",
        light: rgba(0, 0, 0, 0.103),
        dark: rgba(255, 255, 255, 0.103),
    )
    /// A Space's dock icon while another Space is selected.
    static let sidebarDockForeground = themed(
        "sidebarDockForeground",
        light: rgba(0, 0, 0, 0.21),
        dark: rgba(255, 255, 255, 0.21),
    )
    /// The focused Split View pane: a black border inside it and a white glow around it.
    static let splitFocusedPaneBorder = themed("splitFocusedPaneBorder", light: NSColor.black, dark: NSColor.black)
    static let splitFocusedPaneGlow = themed("splitFocusedPaneGlow", light: NSColor.white, dark: NSColor.white)
    /// The pane or half a dragged tab or pane would land on.
    static let splitDropTarget = themed(
        "splitDropTarget",
        light: NSColor.controlAccentColor,
        dark: NSColor.controlAccentColor,
    )
    /// Member chips of a Split View row; dark mode fills them with white at 7 %.
    static let splitChip = themed("splitChip", light: rgba(0, 0, 0, 0.05), dark: rgba(255, 255, 255, 0.07))
    static let splitChipFocused = themed("splitChipFocused", light: rgba(0, 0, 0, 0.1), dark: rgba(255, 255, 255, 0.16))
    static let currentURLRow = themed("currentURLRow", light: rgba(0, 0, 0, 0.06), dark: rgba(255, 255, 255, 0.1))
    static let currentURLRowHover = themed(
        "currentURLRowHover",
        light: rgba(0, 0, 0, 0.09),
        dark: rgba(255, 255, 255, 0.15),
    )
    static let currentURLButtonHover = themed(
        "currentURLButtonHover",
        light: rgba(0, 0, 0, 0.077),
        dark: rgba(255, 255, 255, 0.077),
    )
    static let rowCloseHover = themed("rowCloseHover", light: rgba(0, 0, 0, 0.077), dark: rgba(255, 255, 255, 0.077))
    static let rowCloseForeground = themed(
        "rowCloseForeground",
        light: rgba(0, 0, 0, 0.59),
        dark: rgba(255, 255, 255, 0.59),
    )
    static let sidebarDivider = themed("sidebarDivider", light: rgba(0, 0, 0, 0.15), dark: rgba(255, 255, 255, 0.15))
    static let sidebarOverlayBorder = themed(
        "sidebarOverlayBorder",
        light: rgba(0, 0, 0, 0.18),
        dark: rgba(255, 255, 255, 0.3),
    )
    static let sidebarTopChromeDivider = themed(
        "sidebarTopChromeDivider",
        light: rgba(0, 0, 0, 0.14),
        dark: rgba(255, 255, 255, 0.2),
    )
    static let sidebarClearButtonForeground = themed(
        "sidebarClearButtonForeground",
        light: rgba(0, 0, 0, 0.34),
        dark: rgba(255, 255, 255, 0.3),
    )
    /// Behind a folder that takes a dragged tab, without a Space theme.
    static let sidebarDropTargetBand = themed(
        "sidebarDropTargetBand",
        light: rgba(0, 0, 0, 0.25),
        dark: rgba(255, 255, 255, 0.45),
    )
    static let sidebarDropIndicator = themed(
        "sidebarDropIndicator",
        light: rgba(0, 0, 0, 0.84),
        dark: rgba(255, 255, 255, 0.96),
    )
    static let primaryText = themed("primaryText", light: rgba(0, 0, 0, 0.86), dark: rgba(255, 255, 255, 0.92))
    static let secondaryText = themed("secondaryText", light: rgba(0, 0, 0, 0.5), dark: rgba(255, 255, 255, 0.58))
    /// The slash between a pinned tab's favicon and the page it moved to.
    static let sidebarPinnedSlash = themed(
        "sidebarPinnedSlash",
        light: rgba(0, 0, 0, 0.34),
        dark: rgba(255, 255, 255, 0.3),
    )
    static let currentURLText = themed("currentURLText", light: rgba(0, 0, 0, 0.6), dark: rgba(255, 255, 255, 0.6))
    static let buttonBackground = themed("buttonBackground", light: rgba(0, 0, 0, 0.06), dark: rgba(255, 255, 255, 0.1))
    static let buttonHoverBackground = themed(
        "buttonHoverBackground",
        light: rgba(0, 0, 0, 0.1),
        dark: rgba(255, 255, 255, 0.16),
    )
    static let buttonBorder = themed("buttonBorder", light: rgba(0, 0, 0, 0.12), dark: rgba(255, 255, 255, 0.12))
    static let buttonHoverBorder = themed(
        "buttonHoverBorder",
        light: rgba(0, 0, 0, 0.18),
        dark: rgba(255, 255, 255, 0.2),
    )
    static let buttonDisabledForeground = themed(
        "buttonDisabledForeground",
        light: rgba(0, 0, 0, 0.26),
        dark: rgba(255, 255, 255, 0.32),
    )
    static let chromeButtonHoverBackground = themed(
        "chromeButtonHoverBackground",
        light: rgba(0, 0, 0, 0.08),
        dark: rgba(255, 255, 255, 0.14),
    )
    static let chromeButtonPressedBackground = themed(
        "chromeButtonPressedBackground",
        light: rgba(0, 0, 0, 0.12),
        dark: rgba(255, 255, 255, 0.2),
    )
    static let chromeButtonHoverForeground = themed(
        "chromeButtonHoverForeground",
        light: rgba(0, 0, 0, 0.92),
        dark: rgba(255, 255, 255, 0.98),
    )
    static let chromeButtonPressedForeground = themed(
        "chromeButtonPressedForeground",
        light: rgb(0, 0, 0),
        dark: rgb(255, 255, 255),
    )
    static let chromeButtonHighlightGlow = themed(
        "chromeButtonHighlightGlow",
        light: rgba(0, 0, 0, 0.06),
        dark: rgba(255, 255, 255, 0.1),
    )
    static let resizeHandle = themed("resizeHandle", light: rgba(0, 0, 0, 0.14), dark: rgba(255, 255, 255, 0.16))
    static let resizeHandleHover = themed(
        "resizeHandleHover",
        light: rgba(0, 0, 0, 0.24),
        dark: rgba(255, 255, 255, 0.28),
    )
    static let commandBarBackdropTint = themed(
        "commandBarBackdropTint",
        light: rgba(255, 255, 255, 0.38),
        dark: rgba(0, 0, 0, 0.34),
    )
    /// Other floating panels share the theme override but keep their own default material.
    static let commandBarSurface = themed("commandBarPanelTint", light: rgb(246, 246, 246), dark: rgb(54, 53, 52))
    static let commandBarPanelTint = themed("commandBarPanelTint", light: rgb(246, 246, 246), dark: rgb(26, 26, 26))
    static let commandBarPanelBorder = themed(
        "commandBarPanelBorder",
        light: rgba(0, 0, 0, 0.14),
        dark: rgba(255, 255, 255, 0.12),
    )
    static let commandBarFieldTint = themed(
        "commandBarFieldTint",
        light: rgba(0, 0, 0, 0.05),
        dark: rgba(255, 255, 255, 0.06),
    )
    static let commandBarFieldBorder = themed(
        "commandBarFieldBorder",
        light: rgba(0, 0, 0, 0.08),
        dark: rgba(255, 255, 255, 0.08),
    )
    static let commandBarPlaceholder = themed(
        "commandBarPlaceholder",
        light: rgba(0, 0, 0, 0.36),
        dark: rgba(255, 255, 255, 0.36),
    )
    static let commandBarCompletion = themed(
        "commandBarCompletion",
        light: rgba(0, 0, 0, 0.48),
        dark: rgba(255, 255, 255, 0.5),
    )
    /// Command bar rows: the selected row's title is full strength, the
    /// others' a step back, the address and icons further.
    static let commandBarRowSelectedText = themed(
        "commandBarRowSelectedText",
        light: rgb(0, 0, 0),
        dark: rgb(255, 255, 255),
    )
    static let commandBarRowText = themed(
        "commandBarRowText",
        light: rgba(0, 0, 0, 0.8),
        dark: rgba(255, 255, 255, 0.8),
    )
    static let commandBarRowDetail = themed(
        "commandBarRowDetail",
        light: rgba(0, 0, 0, 0.5),
        dark: rgba(255, 255, 255, 0.5),
    )
    static let commandBarRowIcon = themed(
        "commandBarRowIcon",
        light: rgba(0, 0, 0, 0.7),
        dark: rgba(255, 255, 255, 0.7),
    )
    static let commandBarSuggestionSelected = themed(
        "commandBarSuggestionSelected",
        light: rgba(0, 0, 0, 0.07),
        dark: rgba(255, 255, 255, 0.1),
    )
    static let incognitoBannerBackground = themed(
        "incognitoBannerBackground",
        light: NSColor.black,
        dark: NSColor.black,
    )
    static let incognitoBannerBorder = themed(
        "incognitoBannerBorder",
        light: NSColor.white.withAlphaComponent(0.12),
        dark: NSColor.white.withAlphaComponent(0.12),
    )
    static let incognitoBannerText = themed(
        "incognitoBannerText",
        light: NSColor.white.withAlphaComponent(0.86),
        dark: NSColor.white.withAlphaComponent(0.86),
    )
    static let findBarFill = themed("findBarFill", light: rgb(255, 255, 255), dark: rgb(21, 28, 48))
    static let findBarText = themed("findBarText", light: rgba(0, 0, 0, 0.8), dark: rgba(255, 255, 255, 0.8))
    static let findBarPlaceholder = themed(
        "findBarPlaceholder",
        light: rgba(0, 0, 0, 0.4),
        dark: rgba(255, 255, 255, 0.45),
    )
    static let findBarSymbol = themed("findBarSymbol", light: rgba(0, 0, 0, 0.45), dark: rgba(255, 255, 255, 0.55))
    static let findBarControl = themed("findBarControl", light: rgba(0, 0, 0, 0.85), dark: rgba(255, 255, 255, 0.9))
    static let findBarControlHover = themed(
        "findBarControlHover",
        light: rgba(0, 0, 0, 0.06),
        dark: rgba(255, 255, 255, 0.1),
    )
    static let findBarControlDisabled = themed(
        "findBarControlDisabled",
        light: rgba(0, 0, 0, 0.25),
        dark: rgba(255, 255, 255, 0.3),
    )
    static let findBarDivider = themed("findBarDivider", light: rgba(0, 0, 0, 0.08), dark: rgba(0, 0, 0, 0.1))
    static let findBarNotFound = themed("findBarNotFound", light: rgb(201, 51, 51), dark: rgb(201, 51, 51))
    static let tooltipBackground = themed("tooltipBackground", light: rgb(255, 255, 255), dark: rgb(0, 0, 0))
    static let tooltipBorder = themed("tooltipBorder", light: rgba(0, 0, 0, 0.1), dark: rgba(255, 255, 255, 0.1))
    static let tooltipText = themed("tooltipText", light: rgb(0, 0, 0), dark: rgb(217, 217, 217))
    static let tooltipCaption = themed("tooltipCaption", light: rgba(0, 0, 0, 0.66), dark: rgba(217, 217, 217, 0.66))
    static let tooltipKeyBackground = themed(
        "tooltipKeyBackground",
        light: rgb(235, 235, 235),
        dark: rgb(204, 204, 204),
    )
    static let tooltipKeyBase = themed("tooltipKeyBase", light: rgb(190, 190, 190), dark: rgb(128, 128, 128))
    static let tooltipKeyText = themed("tooltipKeyText", light: rgba(0, 0, 0, 0.88), dark: rgba(0, 0, 0, 0.92))
    /// The Library's column of sections: a faint lift toward the list it stands over.
    static let librarySectionSelected = themed(
        "librarySectionSelected",
        light: rgba(0, 0, 0, 0.07),
        dark: rgba(255, 255, 255, 0.08),
    )
    static let librarySectionText = themed(
        "librarySectionText",
        light: rgba(0, 0, 0, 0.55),
        dark: rgba(255, 255, 255, 0.62),
    )
    static let librarySectionSelectedText = themed(
        "librarySectionSelectedText",
        light: rgb(0, 0, 0),
        dark: rgb(222, 222, 222),
    )
    static let librarySectionSelectedIcon = themed(
        "librarySectionSelectedIcon",
        light: rgb(0, 0, 0),
        dark: rgb(255, 255, 255),
    )
    /// What fills a chosen section's icon under its outline.
    static let librarySectionSelectedIconFill = themed(
        "librarySectionSelectedIconFill",
        light: rgb(255, 255, 255),
        dark: rgb(0, 0, 0),
    )
    static let libraryRowTitle = themed("libraryRowTitle", light: rgba(0, 0, 0, 0.85), dark: rgba(255, 255, 255, 0.74))
    static let libraryRowDetail = themed("libraryRowDetail", light: rgba(0, 0, 0, 0.5), dark: rgba(255, 255, 255, 0.55))
    static let libraryCardFill = themed("libraryCardFill", light: rgba(0, 0, 0, 0.05), dark: rgba(255, 255, 255, 0.055))
    /// A hovered row lifts faintly and brightens its name; its "…" stays dimmer.
    static let libraryRowHover = themed("libraryRowHover", light: rgba(0, 0, 0, 0.05), dark: rgba(255, 255, 255, 0.085))
    static let libraryRowTitleHover = themed(
        "libraryRowTitleHover",
        light: rgba(0, 0, 0, 0.95),
        dark: rgba(255, 255, 255, 0.85),
    )
    static let libraryRowMore = themed("libraryRowMore", light: rgba(0, 0, 0, 0.5), dark: rgba(255, 255, 255, 0.6))
    /// An Easel's card: a framed panel inside the card, a pink mark over a bold name.
    static let libraryEaselPanel = themed(
        "libraryEaselPanel",
        light: rgba(0, 0, 0, 0.035),
        dark: rgba(255, 255, 255, 0.055),
    )
    static let libraryEaselPanelEdge = themed(
        "libraryEaselPanelEdge",
        light: rgba(0, 0, 0, 0.05),
        dark: rgba(255, 255, 255, 0.035),
    )
    static let libraryEaselTitle = themed(
        "libraryEaselTitle",
        light: rgba(0, 0, 0, 0.85),
        dark: rgba(255, 255, 255, 0.85),
    )
    static let libraryEaselMark = themed("libraryEaselMark", light: rgb(220, 129, 132), dark: rgb(220, 129, 132))
    /// A Space card's profile chip, sunk into the card, and its dim theme brush.
    static let librarySpaceChip = themed("librarySpaceChip", light: rgba(0, 0, 0, 0.06), dark: rgba(0, 0, 0, 0.12))
    static let librarySpaceAvatar = themed(
        "librarySpaceAvatar",
        light: rgba(0, 0, 0, 0.08),
        dark: rgba(255, 255, 255, 0.09),
    )
    static let librarySpaceAvatarFace = themed(
        "librarySpaceAvatarFace",
        light: rgba(0, 0, 0, 0.6),
        dark: rgba(255, 255, 255, 0.9),
    )
    static let librarySpaceCardControl = themed(
        "librarySpaceCardControl",
        light: rgba(0, 0, 0, 0.35),
        dark: rgba(255, 255, 255, 0.3),
    )
    /// The Library's search: a faint magnifier before a brighter prompt.
    static let librarySearchIcon = themed(
        "librarySearchIcon",
        light: rgba(0, 0, 0, 0.35),
        dark: rgba(255, 255, 255, 0.3),
    )
    static let librarySearchPrompt = themed(
        "librarySearchPrompt",
        light: rgba(0, 0, 0, 0.5),
        dark: rgba(255, 255, 255, 0.52),
    )
    static let librarySectionHover = themed(
        "librarySectionHover",
        light: rgba(0, 0, 0, 0.04),
        dark: rgba(255, 255, 255, 0.045),
    )
    static let libraryColumnLight = themed(
        "libraryColumnLight",
        light: rgba(255, 255, 255, 0.35),
        dark: rgba(255, 255, 255, 0.045),
    )
    static let libraryColumnEdge = themed(
        "libraryColumnEdge",
        light: rgba(255, 255, 255, 0.7),
        dark: rgba(255, 255, 255, 0.035),
    )

    // MARK: Alerts

    // Alerts keep their own palette under every interface theme.

    static let alertBackground = fixed(light: rgb(250, 251, 255), dark: rgb(21, 28, 48))
    static let alertTitle = fixed(light: rgb(24, 27, 31), dark: rgb(255, 255, 255))
    static let alertMessage = fixed(light: rgb(67, 72, 96), dark: rgb(184, 186, 197))
    static let alertIconTile = fixed(light: rgba(16, 19, 77, 0.1), dark: rgba(195, 194, 253, 0.2))
    static let alertIconSymbol = fixed(light: rgb(24, 27, 31), dark: rgb(255, 255, 255))
    static let alertSecondaryFill = fixed(light: rgb(255, 255, 255), dark: rgb(48, 47, 99))
    static let alertSecondaryBorder = fixed(light: rgb(219, 219, 219), dark: rgb(99, 98, 174))
    static let alertSecondaryShadow = fixed(light: rgb(226, 226, 226), dark: rgba(0, 0, 0, 0))
    static let alertSecondaryText = fixed(light: rgb(23, 23, 23), dark: rgb(235, 235, 240))
    static let alertEscapeHintFill = fixed(
        light: rgba(0, 0, 0, 0.1),
        dark: rgba(199, 192, 215, 0.2),
    )
    static let alertEscapeHintText = fixed(light: rgb(114, 114, 114), dark: rgb(183, 183, 224))
    static let alertPrimaryFill = fixed(light: rgb(49, 57, 251), dark: rgb(49, 57, 251))
    static let alertPrimaryRing = fixed(light: rgba(255, 255, 255, 0), dark: rgba(255, 255, 255, 0.2))
    static let alertPrimaryShadow = fixed(light: rgb(52, 56, 178), dark: rgba(90, 97, 252, 0.5))
    static let alertDestructiveFill = fixed(light: rgb(245, 55, 20), dark: rgb(245, 55, 20))
    static let alertDestructiveShadow = fixed(
        light: rgba(180, 37, 10, 0.3),
        dark: rgba(180, 37, 10, 0.3),
    )
    static let alertReturnHintFill = fixed(light: rgba(255, 255, 255, 0.1), dark: rgba(255, 255, 255, 0.1))
    static let alertReturnHintRing = fixed(light: rgba(255, 255, 255, 0.2), dark: rgba(255, 255, 255, 0.2))
    static let alertReturnHintGlyph = fixed(light: rgba(255, 255, 255, 0.9), dark: rgba(255, 255, 255, 0.9))
    static let alertFieldFill = fixed(light: rgb(255, 255, 255), dark: rgba(255, 255, 255, 0.15))
    static let alertFieldBorder = fixed(light: rgb(219, 219, 219), dark: rgba(255, 255, 255, 0.3))

    /// The selected New Tab row and the empty address both sit on a tint. A theme keeps its own colors.
    static func sidebarPrompt(_ fallback: NSColor, hasSpaceTheme: Bool) -> NSColor {
        hasSpaceTheme || BrowserChromeTheme.current.name != nil ? fallback : sidebarChromeForeground
    }

    /// Incognito keeps a dark slate behind the sidebar and toolbar, even in a light window.
    @MainActor static func chromeAppearance(incognito: Bool, palette: BrowserSpaceTheme.Palette?) -> NSAppearance? {
        if incognito { return NSAppearance(named: .darkAqua) }
        return palette.flatMap { NSAppearance(named: $0.isLightContent ? .aqua : .darkAqua) }
    }

    // MARK: Private

    /// A colour role: the active theme's colour for the appearance when it sets one, else OpenArc's own.
    private static func themed(_ role: String, light: NSColor, dark: NSColor) -> NSColor {
        NSColor(name: nil) { appearance in
            let isDark = appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
            return BrowserChromeTheme.color(role, dark: isDark) ?? (isDark ? dark : light)
        }
    }

    private static func fixed(light: NSColor, dark: NSColor) -> NSColor {
        NSColor(name: nil) { appearance in
            appearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light
        }
    }

    private static func rgb(_ red: CGFloat, _ green: CGFloat, _ blue: CGFloat) -> NSColor {
        rgba(red, green, blue, 1)
    }

    private static func rgba(_ red: CGFloat, _ green: CGFloat, _ blue: CGFloat, _ alpha: CGFloat) -> NSColor {
        NSColor(
            srgbRed: red / 255,
            green: green / 255,
            blue: blue / 255,
            alpha: alpha,
        )
    }
}
