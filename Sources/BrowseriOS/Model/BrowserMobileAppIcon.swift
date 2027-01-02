// BrowserMobileAppIcon.swift

import UIKit

/// The Home Screen icons to choose from, the same set the Mac's Settings
/// offers. `script/app_icon/make_icons.py` draws each one's app icon set and
/// its picture for the picker.
enum BrowserMobileAppIcon: String, CaseIterable {
    case original
    case candy
    case neon
    case hologram
    case sunset
    case sticker
    case monochrome
    case hologramMonochrome

    // MARK: Internal

    /// Posted once the Home Screen shows another icon.
    static let didChange = Notification.Name("BrowserMobileAppIconDidChange")

    /// The one the Home Screen shows now.
    @MainActor static var current: BrowserMobileAppIcon {
        icon(alternateIconName: UIApplication.shared.alternateIconName)
    }

    /// The Icon Composer document's name, nil for the bundle's own icon.
    var alternateIconName: String? {
        self == .original ? nil : "AppIcon-\(assetName)"
    }

    var title: String {
        switch self {
        case .original: String(mobile: "Original")
        case .candy: String(mobile: "Candy")
        case .neon: String(mobile: "Neon")
        case .hologram: String(mobile: "Hologram")
        case .sunset: String(mobile: "Sunset")
        case .sticker: String(mobile: "Sticker")
        case .monochrome: String(mobile: "Monochrome")
        case .hologramMonochrome: String(mobile: "Hologram Monochrome")
        }
    }

    /// The icon as the Home Screen draws it, in the light or the dark look.
    var preview: UIImage? {
        UIImage(named: "AppIconPreview-\(assetName)")
    }

    /// The name in asset names, hologramMonochrome as HologramMonochrome.
    private var assetName: String {
        rawValue.prefix(1).uppercased() + rawValue.dropFirst()
    }

    /// The icon for an alternate icon name; an unknown one is the Original.
    static func icon(alternateIconName: String?) -> BrowserMobileAppIcon {
        allCases.first { $0.alternateIconName == alternateIconName } ?? .original
    }

    /// Puts the icon on the Home Screen; iOS confirms the change with its own alert.
    /// Returns whether the Home Screen shows it now.
    @MainActor @discardableResult static func choose(_ icon: BrowserMobileAppIcon) async -> Bool {
        let application = UIApplication.shared
        guard icon != current else { return true }
        guard application.supportsAlternateIcons else { return false }
        do {
            try await application.setAlternateIconName(icon.alternateIconName)
            NotificationCenter.default.post(name: didChange, object: nil)
            return true
        } catch {
            return false
        }
    }
}
