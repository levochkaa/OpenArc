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

        init(key: Color) {
            let palette = coreSpaceThemePalette(key: key.core)
            self.key = key
            self.isLightContent = palette.isLightContent
            self.tintedLight = Color(palette.tintedLight)
            self.shadedDark = Color(palette.shadedDark)
            self.title = Color(palette.title)
            self.card = Color(palette.card)
        }

        static func == (left: Palette, right: Palette) -> Bool {
            left.key == right.key && left.isLightContent == right.isLightContent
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

    var key: Color? { colors.first }
    var palette: Palette? { key.map { Palette(key: $0) } }
    var coverage: Float { 0.2 + 0.55 * Float(intensity) }
    var canAddColor: Bool { !colors.isEmpty && colors.count < Self.maximumColors }

    var stored: String? { coreSpaceThemeStored(theme: core) }

    /// Where each color's knob sits, in the pad's top-left coordinates.
    var knobPositions: [CGPoint] {
        colors.map { color in
            let (hue, _, lightness) = color.hsl
            let radius = max(lightness - lightnessAtCenter, 0) / Self.lightnessPerPoint
            let angle = hue * .pi / 180
            let center = Self.padSize / 2
            return CGPoint(x: center + radius * cos(angle), y: center + radius * sin(angle))
        }
    }

    /// Sets the theme's variables on each new page; nil without a theme.
    var pageScript: String? { coreSpaceThemePageScript(theme: core) }

    var core: CoreSpaceTheme {
        CoreSpaceTheme(
            colors: colors.map(\.core), wheel: wheel.core, lightnessAtCenter: lightnessAtCenter,
            saturation: saturation, intensity: intensity, noise: noise, texture: texture.core, mode: mode.core,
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
    ) {
        self.colors = colors
        self.wheel = wheel
        self.lightnessAtCenter = lightnessAtCenter
        self.saturation = saturation
        self.intensity = intensity
        self.noise = noise
        self.texture = texture
        self.mode = mode
    }

    init(_ core: CoreSpaceTheme) {
        self.init(
            colors: core.colors.map(Color.init), wheel: Wheel(core.wheel), lightnessAtCenter: core.lightnessAtCenter,
            saturation: core.saturation, intensity: core.intensity, noise: core.noise, texture: Texture(core.texture),
            mode: Mode(core.mode),
        )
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

    /// Moves all knobs together so the key color sits at this point of the pad.
    mutating func moveKey(to point: CGPoint) {
        let center = Self.padSize / 2
        self = Self(coreSpaceThemeMovingKey(theme: core, dx: Double(point.x - center), dy: Double(point.y - center)))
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
    /// Premultiplied pixels of the theme for a window of this shape.
    static func pixels(
        for theme: BrowserSpaceTheme,
        aspect: CGFloat,
        isDark: Bool,
        width: Int = 128,
    ) -> (values: [Float], width: Int, height: Int)? {
        guard let first = theme.colors.first?.oklab else { return nil }
        let height = max(Int((CGFloat(width) / max(aspect, 0.1)).rounded()), 8)
        var values = [Float](repeating: 0, count: width * height * 4)
        let second = theme.colors.count > 1 ? theme.colors[1].oklab : first
        let overlay = theme.colors.count > 2 ? theme.colors[2].oklab : nil
        let coverage = theme.coverage
        let backingColor: Float = isDark ? 0 : 1
        let backingAlpha: Float = isDark ? min(0.175, coverage * 0.35) : 0.5
        // The base axis runs corner to corner in a square of the window's width.
        let shape = Float(1 / max(aspect, 0.1))
        let originY = 0.5 - 0.5 * shape
        let axisLengthSquared = 1 + shape * shape
        for row in 0..<height {
            let v = (Float(row) + 0.5) / Float(height)
            for column in 0..<width {
                let u = (Float(column) + 0.5) / Float(width)
                let along = (u + (v - originY) * shape) / axisLengthSquared
                let t = min(max(along, 0), 1) * 1.3333333
                var oklab = first + (second - first) * min(t, 1)
                var alpha = coverage
                if let overlay {
                    let overlayAlpha = v * coverage
                    let combined = overlayAlpha + (1 - overlayAlpha) * alpha
                    let baseShare = alpha * (1 - overlayAlpha)
                    oklab = (overlay * overlayAlpha + oklab * baseShare) / combined
                    alpha = combined
                }
                let rgb = encodedSRGB(oklab)
                let outAlpha = alpha + backingAlpha * (1 - alpha)
                let backing = backingColor * backingAlpha * (1 - alpha)
                let index = (row * width + column) * 4
                values[index] = rgb.x * alpha + backing
                values[index + 1] = rgb.y * alpha + backing
                values[index + 2] = rgb.z * alpha + backing
                values[index + 3] = outAlpha
            }
        }
        return (values, width, height)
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

    private static func encodedSRGB(_ oklab: SIMD3<Float>) -> SIMD3<Float> {
        let l = oklab.x + 0.3963377774 * oklab.y + 0.2158037573 * oklab.z
        let m = oklab.x - 0.1055613458 * oklab.y - 0.0638541728 * oklab.z
        let s = oklab.x - 0.0894841775 * oklab.y - 1.2914855480 * oklab.z
        let l3 = l * l * l
        let m3 = m * m * m
        let s3 = s * s * s
        return SIMD3(
            encode(4.0767416621 * l3 - 3.3077115913 * m3 + 0.2309699292 * s3),
            encode(-1.2684380046 * l3 + 2.6097574011 * m3 - 0.3413193965 * s3),
            encode(-0.0041960863 * l3 - 0.7034186147 * m3 + 1.7076147010 * s3),
        )
    }

    private static func encode(_ value: Float) -> Float {
        let magnitude = abs(value)
        let result = magnitude <= 0.0031308 ? magnitude * 12.92 : 1.055 * pow(magnitude, 1 / 2.4) - 0.055
        return value < 0 ? -result : result
    }
}

// MARK: - BrowserSpaceThemeTexture

/// Tiles of each texture, 100 pt wide and drawn in code. Each darkens what lies
/// below it, so a tile is black with varying alpha, plus a little color for grain.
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
        let size = tileSize * 2
        var random = SplitMix(state: 0x4F_7065_6E41_7263 &+ UInt64(texture.rawValue.count))
        switch texture {
        case .grain:
            return (0..<size * size).map { _ in random.unit() * 0.26 }
        case .sand:
            return sand(size: size, random: &random)
        case .denim:
            return (0..<size * size).map { index in
                let x = Float(index % size)
                let y = Float(index / size)
                // Fine diagonal lines that repeat exactly across the tile's edge.
                let phase = (x + y) / Float(size) * 2 * .pi * 25
                return 0.16 + 0.1 * sin(phase) + random.unit() * 0.03
            }
        case .tweed:
            return tweed(size: size, random: &random)
        }
    }

    private static func makeTile(_ texture: BrowserSpaceTheme.Texture) -> NSImage {
        let size = tileSize * 2
        let values = darkness(texture)
        var random = SplitMix(state: 0x67_7261_696E)
        var bytes = [UInt8](repeating: 0, count: size * size * 4)
        for index in 0..<size * size {
            let alpha = min(max(values[index], 0), 1)
            let offset = index * 4
            if texture == .grain {
                bytes[offset] = UInt8(random.unit() * alpha * 180)
                bytes[offset + 1] = UInt8(random.unit() * alpha * 180)
                bytes[offset + 2] = UInt8(random.unit() * alpha * 180)
            }
            bytes[offset + 3] = UInt8(alpha * 255)
        }
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: size,
            pixelsHigh: size,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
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

    /// Pebbles: bright stones with dark gaps, by distance to the nearest two points.
    private nonisolated static func sand(size: Int, random: inout SplitMix) -> [Float] {
        let cells = 26
        let cell = Float(size) / Float(cells)
        let points = (0..<cells * cells).map { _ in SIMD2(random.unit(), random.unit()) }
        var values = [Float](repeating: 0, count: size * size)
        for y in 0..<size {
            for x in 0..<size {
                let px = Float(x) / cell
                let py = Float(y) / cell
                var nearest = Float.greatestFiniteMagnitude
                var second = Float.greatestFiniteMagnitude
                for dy in -1...1 {
                    for dx in -1...1 {
                        let cx = Int(px) + dx
                        let cy = Int(py) + dy
                        let wrapped = ((cy + cells) % cells) * cells + ((cx + cells) % cells)
                        let point = points[wrapped] + SIMD2(Float(cx), Float(cy))
                        let distance = simd_distance(point, SIMD2(px, py))
                        if distance < nearest {
                            second = nearest
                            nearest = distance
                        } else if distance < second {
                            second = distance
                        }
                    }
                }
                let edge = min(max((second - nearest) * 5, 0), 1)
                values[y * size + x] = 0.95 - 0.8 * edge
            }
        }
        return values
    }

    /// Soft gray cloud with fine fiber, wrapped so the tile repeats without a seam.
    private nonisolated static func tweed(size: Int, random: inout SplitMix) -> [Float] {
        let lattice = 12
        let heights = (0..<lattice * lattice).map { _ in random.unit() }
        func height(
            _ x: Int,
            _ y: Int,
        ) -> Float { heights[((y + lattice) % lattice) * lattice + (x + lattice) % lattice] }
        func smooth(_ t: Float) -> Float { t * t * (3 - 2 * t) }
        var values = [Float](repeating: 0, count: size * size)
        for y in 0..<size {
            for x in 0..<size {
                let fx = Float(x) / Float(size) * Float(lattice)
                let fy = Float(y) / Float(size) * Float(lattice)
                let ix = Int(fx)
                let iy = Int(fy)
                let tx = smooth(fx - Float(ix))
                let ty = smooth(fy - Float(iy))
                let top = height(ix, iy) + (height(ix + 1, iy) - height(ix, iy)) * tx
                let bottom = height(ix, iy + 1) + (height(ix + 1, iy + 1) - height(ix, iy + 1)) * tx
                let cloud = top + (bottom - top) * ty
                values[y * size + x] = 0.2 + cloud * 0.14 + random.unit() * 0.08
            }
        }
        return values
    }
}

// MARK: - SplitMix

/// A small seeded generator, so textures look the same on every launch.
private struct SplitMix {
    var state: UInt64

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var z = state
        z = (z ^ (z >> 30)) &* 0xBF58_476D_1CE4_E5B9
        z = (z ^ (z >> 27)) &* 0x94D0_49BB_1331_11EB
        return z ^ (z >> 31)
    }

    mutating func unit() -> Float { Float(next() >> 40) / Float(1 << 24) }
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
