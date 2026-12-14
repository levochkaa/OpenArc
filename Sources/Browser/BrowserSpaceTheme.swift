// BrowserSpaceTheme.swift

import AppKit
import simd

// MARK: - BrowserSpaceTheme

/// A Space's look: up to three colors, how strongly they cover the window and a
/// paper texture. Local to this device, stored as JSON beside the Space. The Rust
/// core keeps the color math, the wheel, the palette, the page script and the stored
/// form (`Core/openarc-core/src/space_theme.rs`); this file draws.
struct BrowserSpaceTheme: Equatable {
    /// Extended sRGB, so saturated Display P3 colors survive.
    struct Color: Equatable {
        var red: Double
        var green: Double
        var blue: Double

        /// Display P3 HSL: hue in degrees, saturation and lightness in 0...1.
        var hsl: (hue: Double, saturation: Double, lightness: Double) {
            let hsl = coreThemeColorHsl(color: core)
            return (hsl.hue, hsl.saturation, hsl.lightness)
        }

        var nsColor: NSColor { nsColor(alpha: 1) }

        /// Relative luminance, which decides between dark and light content.
        var luminance: Double { coreThemeColorLuminance(color: core) }

        var oklab: SIMD3<Float> {
            let values = coreThemeColorOklab(color: core)
            return SIMD3(values[0], values[1], values[2])
        }

        var core: CoreThemeColor { CoreThemeColor(red: red, green: green, blue: blue) }

        init(_ red: Double, _ green: Double, _ blue: Double) {
            self.red = red
            self.green = green
            self.blue = blue
        }

        /// Hue in degrees, with saturation and lightness of Display P3 HSL.
        init(hue: Double, saturation: Double, lightness: Double) {
            self.init(coreThemeColorFromHsl(hue: hue, saturation: saturation, lightness: lightness))
        }

        func nsColor(alpha: Double) -> NSColor {
            let components = [red, green, blue, alpha].map { CGFloat($0) }
            return NSColor(colorSpace: .extendedSRGB, components: components, count: 4)
        }

        func cssValue(alpha: Double = 1) -> String {
            coreThemeColorCss(color: core, alpha: alpha)
        }

        func mixedWithWhite(_ amount: Double) -> Color {
            Color(red + (1 - red) * amount, green + (1 - green) * amount, blue + (1 - blue) * amount)
        }

        func scaled(_ amount: Double) -> Color { Color(red * amount, green * amount, blue * amount) }

        func withLightness(_ lightness: Double) -> Color {
            let (hue, saturation, _) = hsl
            return Color(hue: hue, saturation: saturation, lightness: lightness)
        }
    }

    /// The paper laid over the colors; each is drawn at its own strength.
    enum Texture: String, CaseIterable {
        case grain
        case sand
        case denim
        case tweed

        // MARK: Internal

        var strength: Double {
            switch self {
            case .grain: 0.8
            case .sand: 0.15
            case .denim: 0.6
            case .tweed: 0.4
            }
        }

        var next: Texture {
            let all = Self.allCases
            return all[(all.firstIndex(of: self)! + 1) % all.count]
        }
    }

    /// Which backing lies under the colors: black, white or the system's choice.
    enum Mode: String, CaseIterable {
        case automatic
        case light
        case dark
    }

    /// How the second and third colors follow the key color around the wheel.
    enum Wheel: String {
        case complementary
        case analogous
    }

    /// Colors of the theme's text and fills on its background.
    struct Palette: Equatable {
        let key: Color
        let isLightContent: Bool
        let tintedLight: Color
        let shadedDark: Color
        let title: Color
        /// The editor's card.
        let card: Color

        /// The fill of whatever carries the theme's color behind white content.
        var accentFill: NSColor {
            let color = key.nsColor
            return color.blended(withFraction: 0.45, of: .black) ?? color
        }

        /// The theme as CSS variables, for pages that adapt to the Space's colors.
        var cssVariables: [(name: String, value: String)] {
            coreSpaceThemeCssVariables(key: key.core).map { ($0.name, $0.value) }
        }

        var selection: NSColor { tintedLight.nsColor(alpha: isLightContent ? 0.5 : 0.2) }
        /// Behind a folder that takes a dragged tab: the most contrasting color, half covered.
        var dropTargetBand: NSColor {
            isLightContent ? shadedDark.nsColor(alpha: 0.5) : tintedLight.nsColor(alpha: 0.45)
        }

        init(key: Color, palette: CoreThemePalette? = nil) {
            let palette = palette ?? coreSpaceThemePalette(key: key.core)
            self.key = key
            self.isLightContent = palette.isLightContent
            self.tintedLight = Color(palette.tintedLight)
            self.shadedDark = Color(palette.shadedDark)
            self.title = Color(palette.title)
            self.card = Color(palette.card)
        }

        static func == (left: Palette, right: Palette) -> Bool {
            left.key == right.key && left.isLightContent == right.isLightContent && left.title == right.title
        }
    }

    static let maximumColors = 3
    static let padSize: CGFloat = 340
    /// How much lightness one point of distance from the pad's center adds.
    static let lightnessPerPoint = 0.00296

    var colors: [Color]
    var wheel: Wheel
    /// Lightness at the pad's center; it moves with the chosen preset.
    var lightnessAtCenter: Double
    var saturation: Double
    var intensity: Double
    var noise: Double
    var texture: Texture
    var mode: Mode
    var lightBackdrop: Bool
    var padPosition: CoreThemePadPoint?

    var key: Color? { colors.first }
    var palette: Palette? { key.map { Palette(key: $0) } }
    @MainActor var chromePalette: Palette? {
        chromePalette(windowDark: NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua)
    }

    var coverage: Float { 0.2 + 0.55 * Float(intensity) }
    var canAddColor: Bool { !colors.isEmpty && colors.count < Self.maximumColors }

    var stored: String? { coreSpaceThemeStored(theme: core) }

    /// Where each color's knob sits, in the pad's top-left coordinates.
    var knobPositions: [CGPoint] {
        coreSpaceThemePadPositions(theme: core).map { CGPoint(x: Self.padSize / 2 + $0.x, y: Self.padSize / 2 + $0.y) }
    }

    var commandSelection: NSColor? {
        key.flatMap { coreSpaceThemeCommandTint(key: $0.core) }.map { Color($0).nsColor }
    }

    /// Sets the theme's variables on each new page; nil without a theme.
    var pageScript: String? { coreSpaceThemePageScript(theme: core) }

    var core: CoreSpaceTheme {
        CoreSpaceTheme(
            colors: colors.map(\.core), wheel: wheel.core, lightnessAtCenter: lightnessAtCenter,
            saturation: saturation, intensity: intensity, noise: noise, texture: texture.core, mode: mode.core,
            lightBackdrop: lightBackdrop, padPosition: padPosition,
        )
    }

    init(
        colors: [Color] = [],
        wheel: Wheel = .complementary,
        lightnessAtCenter: Double = 0.4,
        saturation: Double = 0.8,
        intensity: Double = 1,
        noise: Double = 0,
        texture: Texture = .grain,
        mode: Mode = .automatic,
        lightBackdrop: Bool = false,
    ) {
        self.colors = colors
        self.wheel = wheel
        self.lightnessAtCenter = lightnessAtCenter
        self.saturation = saturation
        self.intensity = intensity
        self.noise = noise
        self.texture = texture
        self.mode = mode
        self.lightBackdrop = lightBackdrop
    }

    init(_ core: CoreSpaceTheme) {
        self.init(
            colors: core.colors.map(Color.init), wheel: Wheel(core.wheel), lightnessAtCenter: core.lightnessAtCenter,
            saturation: core.saturation, intensity: core.intensity, noise: core.noise, texture: Texture(core.texture),
            mode: Mode(core.mode), lightBackdrop: core.lightBackdrop,
        )
        self.padPosition = core.padPosition
    }

    /// A chosen preset: its key color at its usual place on the pad.
    init(key: Color, colorCount: Int = 1, wheel: Wheel = .complementary) {
        self.init(coreSpaceThemePreset(key: key.core, colorCount: Int64(colorCount), wheel: wheel.core))
    }

    /// The value in storage: this theme's JSON, or a color name from older versions.
    init?(stored: String) {
        guard let core = coreSpaceThemeFromStored(stored: stored) else { return nil }
        self.init(core)
    }

    /// Other colors for a key color: the far side of the wheel, or its neighbors.
    static func colors(key: Color, count: Int, wheel: Wheel) -> [Color] {
        coreSpaceThemeColors(key: key.core, count: Int64(count), wheel: wheel.core).map(Color.init)
    }

    func chromePalette(windowDark: Bool) -> Palette? {
        guard let key,
              let palette = coreSpaceThemeChromePalette(theme: core, windowDark: windowDark) else { return nil }
        return Palette(key: key, palette: palette)
    }

    /// Moves all knobs together so the key color sits at this point of the pad.
    mutating func moveKey(to point: CGPoint, knob: Int = 0) {
        let center = Self.padSize / 2
        self = Self(coreSpaceThemeDragKnob(
            theme: core,
            index: UInt32(knob),
            dx: Double(point.x - center),
            dy: Double(point.y - center),
        ))
    }

    mutating func addColor() {
        self = Self(coreSpaceThemeAddingColor(theme: core))
    }

    /// The last color goes too, which leaves the Space without a theme color.
    mutating func removeColor() {
        self = Self(coreSpaceThemeRemovingColor(theme: core))
    }
}

extension BrowserSpaceTheme.Color {
    init(_ core: CoreThemeColor) {
        self.init(core.red, core.green, core.blue)
    }
}

extension BrowserSpaceTheme.Wheel {
    init(_ core: CoreThemeWheel) {
        self = core == .analogous ? .analogous : .complementary
    }

    var core: CoreThemeWheel { self == .analogous ? .analogous : .complementary }
}

extension BrowserSpaceTheme.Texture {
    init(_ core: CoreThemeTexture) {
        self =
            switch core {
            case .grain: .grain
            case .sand: .sand
            case .denim: .denim
            case .tweed: .tweed
            }
    }

    var core: CoreThemeTexture {
        switch self {
        case .grain: .grain
        case .sand: .sand
        case .denim: .denim
        case .tweed: .tweed
        }
    }
}

extension BrowserSpaceTheme.Mode {
    init(_ core: CoreThemeMode) {
        self =
            switch core {
            case .automatic: .automatic
            case .light: .light
            case .dark: .dark
            }
    }

    var core: CoreThemeMode {
        switch self {
        case .automatic: .automatic
        case .light: .light
        case .dark: .dark
        }
    }
}

// MARK: - BrowserSpaceThemePresets

/// The editor's swatches, five pages of nine.
enum BrowserSpaceThemePresets {
    struct Swatch: Equatable {
        let key: BrowserSpaceTheme.Color
        let colorCount: Int
        let wheel: BrowserSpaceTheme.Wheel

        var theme: BrowserSpaceTheme { BrowserSpaceTheme(key: key, colorCount: colorCount, wheel: wheel) }
        var colors: [BrowserSpaceTheme.Color] { BrowserSpaceTheme.colors(key: key, count: colorCount, wheel: wheel) }
    }

    static let pages: [[Swatch]] = coreSpaceThemePresets().map { page in
        page.map { Swatch(key: .init($0.key), colorCount: Int($0.colorCount), wheel: .init($0.wheel)) }
    }
}

// MARK: - BrowserSpaceThemeRenderer

/// Draws a theme into a small floating point image that its layer stretches: two
/// linear gradients blended in Oklab, so hues stay clean between the colors.
enum BrowserSpaceThemeRenderer {
    /// Premultiplied pixels of the theme for a window of this shape, as the Rust core draws them for every
    /// interface (`core_space_theme_pixels`).
    static func pixels(
        for theme: BrowserSpaceTheme,
        aspect: CGFloat,
        isDark: Bool,
        width: Int = 128,
    ) -> (values: [Float], width: Int, height: Int)? {
        guard let drawn = coreSpaceThemePixels(
            theme: theme.core,
            aspect: Double(aspect),
            isDark: isDark,
            width: UInt32(width),
        ) else { return nil }
        let values = drawn.values.withUnsafeBytes { buffer in
            Array(buffer.bindMemory(to: Float.self))
        }
        return (values, Int(drawn.width), Int(drawn.height))
    }

    static func image(for theme: BrowserSpaceTheme, aspect: CGFloat, isDark: Bool) -> CGImage? {
        guard let (values, width, height) = pixels(for: theme, aspect: aspect, isDark: isDark),
              let space = CGColorSpace(name: CGColorSpace.extendedSRGB)
        else { return nil }
        let data = values.withUnsafeBytes { Data($0) }
        guard let provider = CGDataProvider(data: data as CFData) else { return nil }
        return CGImage(
            width: width,
            height: height,
            bitsPerComponent: 32,
            bitsPerPixel: 128,
            bytesPerRow: width * 16,
            space: space,
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.premultipliedLast.rawValue
                | CGBitmapInfo.floatComponents.rawValue
                | CGBitmapInfo.byteOrder32Little.rawValue),
            provider: provider,
            decode: nil,
            shouldInterpolate: true,
            intent: .defaultIntent,
        )
    }
}

// MARK: - BrowserSpaceThemeTexture

/// Procedural tiles with highlights and shadows, 100 pt wide.
@MainActor enum BrowserSpaceThemeTexture {
    nonisolated static let tileSize = 100

    private static var tiles = [BrowserSpaceTheme.Texture: NSImage]()

    static func tile(_ texture: BrowserSpaceTheme.Texture) -> NSImage {
        if let cached = tiles[texture] { return cached }
        let image = makeTile(texture)
        tiles[texture] = image
        return image
    }

    /// How much each pixel darkens the theme, row by row, for a tile twice `tileSize` wide.
    nonisolated static func darkness(_ texture: BrowserSpaceTheme.Texture) -> [Float] {
        coreSpaceThemeTextureDarkness(texture: texture.core)
    }

    private static func makeTile(_ texture: BrowserSpaceTheme.Texture) -> NSImage {
        let size = tileSize * 2
        let bytes = [UInt8](coreSpaceThemeTextureTile(texture: texture.core))
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: size,
            pixelsHigh: size,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bitmapFormat: .alphaNonpremultiplied,
            bytesPerRow: size * 4,
            bitsPerPixel: 32,
        )
        bytes.withUnsafeBytes { buffer in
            if let base = buffer.baseAddress, let target = rep?.bitmapData {
                target.update(from: base.assumingMemoryBound(to: UInt8.self), count: buffer.count)
            }
        }
        let image = NSImage(size: NSSize(width: tileSize, height: tileSize))
        if let rep {
            rep.size = image.size
            image.addRepresentation(rep)
        }
        return image
    }
}

// MARK: - BrowserSpaceThemedChrome

/// Chrome that lies on a Space's theme and gives its palette to the rows inside.
@MainActor protocol BrowserSpaceThemedChrome: NSView {
    var spaceThemePalette: BrowserSpaceTheme.Palette? { get }
}

extension NSView {
    var enclosingSpaceThemePalette: BrowserSpaceTheme.Palette? {
        var view: NSView? = self
        while let current = view {
            if let chrome = current as? any BrowserSpaceThemedChrome { return chrome.spaceThemePalette }
            view = current.superview
        }
        return nil
    }
}

// MARK: - BrowserSpaceTheme.Color + spoken name

extension BrowserSpaceTheme.Color {
    /// A plain name for VoiceOver, such as "Light Blue", from the color's hue,
    /// saturation and lightness.
    var spokenName: String {
        let name = coreThemeColorName(color: core)
        let base =
            switch name.hue {
            case .white: BrowserStrings.colorWhite
            case .black: BrowserStrings.colorBlack
            case .gray: BrowserStrings.colorGray
            case .orange: BrowserStrings.colorOrange
            case .yellow: BrowserStrings.colorYellow
            case .green: BrowserStrings.colorGreen
            case .teal: BrowserStrings.colorTeal
            case .blue: BrowserStrings.colorBlue
            case .purple: BrowserStrings.colorPurple
            case .pink: BrowserStrings.colorPink
            case .red: BrowserStrings.colorRed
            }
        return switch name.shade {
        case .plain: base
        case .light: BrowserStrings.colorLight(base)
        case .dark: BrowserStrings.colorDark(base)
        }
    }
}
