// BrowserBoostStyle.swift

import Foundation

// MARK: - BrowserBoostColors

/// How a Boost changes a page's colors: a tint picked on the color wheel,
/// lightness turned around, and the contrast, brightness and original
/// saturation sliders.
struct BrowserBoostColors: Codable, Equatable {
    /// Two colors on the wheel: the light one the page's light parts take, and
    /// the dark one, at a hue offset from it, its dark parts take.
    struct Tint: Codable, Equatable {
        static let defaultSecondaryHueOffset: Double = 30

        /// Degrees around the wheel, 0 at its right edge, growing clockwise.
        var hue: Double
        /// From 0 at the wheel's middle to 1 at its edge.
        var saturation: Double
        var secondaryHueOffset: Double

        var secondaryHue: Double {
            BrowserBoostColors.normalizedHue(hue + secondaryHueOffset)
        }

        init(hue: Double, saturation: Double, secondaryHueOffset: Double = Self.defaultSecondaryHueOffset) {
            let tint = coreBoostTint(hue: hue, saturation: saturation, secondaryHueOffset: secondaryHueOffset)
            self.hue = tint.hue
            self.saturation = tint.saturation
            self.secondaryHueOffset = tint.secondaryHueOffset
        }

        /// The tint's color for a lightness of the page, from 0 (black) to 1 (white).
        func rgb(atLightness lightness: Double) -> (red: Double, green: Double, blue: Double) {
            let color = coreBoostTintRgb(
                tint: .init(hue: hue, saturation: saturation, secondaryHueOffset: secondaryHueOffset),
                lightness: lightness,
            )
            return (color[0], color[1], color[2])
        }
    }

    static let contrastRange: ClosedRange<Double> = 0.5...1.5
    static let brightnessRange: ClosedRange<Double> = 0.5...1.5

    var tint: Tint?
    var invertsLightness: Bool
    var contrast: Double
    var brightness: Double
    /// How much of the page's own color stays under the tint, 0 to 1.
    var originalSaturation: Double

    /// Changes nothing on the page.
    var isOriginal: Bool {
        coreBoostColorsAreOriginal(colors: core)
    }

    init(
        tint: Tint? = nil,
        invertsLightness: Bool = false,
        contrast: Double = 1,
        brightness: Double = 1,
        originalSaturation: Double = 0,
    ) {
        self.tint = tint
        self.invertsLightness = invertsLightness
        self.contrast = contrast
        self.brightness = brightness
        self.originalSaturation = originalSaturation
    }

    init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        self.tint = try? container.decodeIfPresent(Tint.self, forKey: .tint)
        self.invertsLightness = (try? container.decodeIfPresent(Bool.self, forKey: .invertsLightness)) ?? false
        self.contrast = (try? container.decodeIfPresent(Double.self, forKey: .contrast)) ?? 1
        self.brightness = (try? container.decodeIfPresent(Double.self, forKey: .brightness)) ?? 1
        self.originalSaturation = (try? container.decodeIfPresent(Double.self, forKey: .originalSaturation)) ?? 0
    }

    static func normalizedHue(_ hue: Double) -> Double {
        coreBoostNormalizedHue(hue: hue)
    }

    /// A number as CSS takes it: at most three decimals, no trailing zeros.
    static func number(_ value: Double) -> String {
        coreBoostCssNumber(value: value)
    }

    static func rgb(hue: Double, saturation: Double, lightness: Double) -> (red: Double, green: Double, blue: Double) {
        let color = coreBoostRgb(hue: hue, saturation: saturation, lightness: lightness)
        return (color[0], color[1], color[2])
    }

    /// The root's filter, and media turned back so pictures keep their own
    /// lightness. The tint's map is the SVG filter with `filterID`.
    func rules(filterID: String) -> [String] {
        coreBoostColorRules(colors: core, filterId: filterID)
    }
}

// MARK: - BrowserBoostTintFilter

/// The SVG filter of a tint: the page's lightness mapped onto the tint's
/// colors, one table per channel, mixed with its own colors by `original`.
struct BrowserBoostTintFilter: Encodable, Equatable {
    /// The stops each channel's table has.
    static let stopCount = 7

    var red: [Double]
    var green: [Double]
    var blue: [Double]
    var original: Double

    var core: CoreBoostTintFilter {
        CoreBoostTintFilter(red: red, green: green, blue: blue, original: original)
    }

    init(tint: BrowserBoostColors.Tint, originalSaturation: Double) {
        self.init(coreBoostTintFilter(
            tint: .init(hue: tint.hue, saturation: tint.saturation, secondaryHueOffset: tint.secondaryHueOffset),
            originalSaturation: originalSaturation,
        ))
    }

    init(_ core: CoreBoostTintFilter) {
        self.red = core.red
        self.green = core.green
        self.blue = core.blue
        self.original = core.original
    }
}

// MARK: - BrowserBoostTextCase

enum BrowserBoostTextCase: String, Codable, CaseIterable {
    case capitalize
    case uppercase
    case lowercase
}

// MARK: - BrowserBoostTextZoom

enum BrowserBoostTextZoom {
    static let minimum = 0.9
    static let maximum = 1.5
    /// The sizes the editor offers, 1 being the site's own.
    static let levels: [Double] = [0.9, 1, 1.1, 1.25, 1.5]
}

// MARK: - BrowserBoostFont

/// The fonts the editor's grid offers, five to a row: sans, rounded and
/// monospaced, serif, then display faces.
enum BrowserBoostFont {
    struct Option: Equatable {
        let family: String
        let generic: String
    }

    static let options = coreBoostFonts().map { Option(family: $0.family, generic: $0.generic) }

    static let columns = 5

    /// The family quoted, then its generic family as the fallback.
    static func cssValue(_ family: String) -> String {
        coreBoostFontCssValue(family: family)
    }
}
