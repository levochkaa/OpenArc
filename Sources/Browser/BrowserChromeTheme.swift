// BrowserChromeTheme.swift

import AppKit
import Combine
import Synchronization

// MARK: - BrowserChromeTheme

/// The active theme as the interface reads it while drawing: colours by role, type, sizes, hidden parts and icon
/// names. The core reads and checks theme files; `BrowserChromeThemes` picks one and puts it here.
enum BrowserChromeTheme {
    struct Snapshot {
        var name: String?
        var lightColors = [String: NSColor]()
        var darkColors = [String: NSColor]()
        var fontFamily: String?
        var fontScale: CGFloat = 1
        var rowFontSize: CGFloat?
        var rowHeight: CGFloat?
        var rowSpacing: CGFloat?
        var rowRadius: CGFloat?
        var hiddenParts = Set<String>()
        var icons = [String: String]()

        init() {}

        init(_ theme: CoreChromeTheme) {
            self.name = theme.name
            for color in theme.colors {
                let value = NSColor(srgbRed: color.red, green: color.green, blue: color.blue, alpha: color.alpha)
                if color.dark { darkColors[color.role] = value } else { lightColors[color.role] = value }
            }
            self.fontFamily = theme.fontFamily
            self.fontScale = theme.fontScale
            self.rowFontSize = theme.rowFontSize.map { CGFloat($0) }
            self.rowHeight = theme.rowHeight.map { CGFloat($0) }
            self.rowSpacing = theme.rowSpacing.map { CGFloat($0) }
            self.rowRadius = theme.rowRadius.map { CGFloat($0) }
            self.hiddenParts = Set(theme.hiddenParts)
            self.icons = Dictionary(
                theme.icons.map { ($0.name, $0.replacement) },
                uniquingKeysWith: { first, _ in first },
            )
        }
    }

    /// Posted on the main thread after the active theme changed; views that cache colours, sizes or fonts redo them.
    static let didChange = Notification.Name("BrowserChromeThemeDidChange")

    private static let storage = Mutex(Snapshot())

    static var current: Snapshot { storage.withLock { $0 } }

    static func set(_ snapshot: Snapshot) {
        storage.withLock { $0 = snapshot }
    }

    static func color(_ role: String, dark: Bool) -> NSColor? {
        storage.withLock { dark ? $0.darkColors[role] : $0.lightColors[role] }
    }

    /// The interface font: the theme's family when macOS has it, else the system font; sizes follow its scale
    /// only through the layout's sizes, so `size` is used as given.
    static func font(ofSize size: CGFloat, weight: NSFont.Weight = .regular) -> NSFont {
        let system = NSFont.systemFont(ofSize: size, weight: weight)
        guard let family = current.fontFamily else { return system }
        let descriptor = NSFontDescriptor(fontAttributes: [
            .family: family,
            .traits: [NSFontDescriptor.TraitKey.weight: weight.rawValue],
        ])
        guard let font = NSFont(descriptor: descriptor, size: size), font.familyName == family else { return system }
        return font
    }

    /// The SF Symbol to draw for `name`: the theme's replacement when it has one and macOS knows it.
    static func symbol(_ name: String) -> String {
        guard let replacement = current.icons[name],
              NSImage(systemSymbolName: replacement, accessibilityDescription: nil) != nil
        else { return name }
        return replacement
    }

    static func hides(_ part: String) -> Bool {
        current.hiddenParts.contains(part)
    }
}

// MARK: - BrowserChromeThemes

/// Theme files in `<config>/themes` and the one `<config>/config.json` picks. Changes to either apply at once.
@MainActor final class BrowserChromeThemes {
    static let shared = BrowserChromeThemes()

    /// The theme files' names, without `.json`.
    private(set) var available = [String]()
    private(set) var active: CoreChromeTheme?
    /// Why the chosen theme isn't drawn, or what it left out.
    private(set) var problems = [String]()

    /// Called with each newly active theme (nil for OpenArc's own look), for what applies once: the sidebar's
    /// width and where the address field sits.
    var onActivate: (CoreChromeTheme?) -> Void = { _ in }

    let changes = PassthroughSubject<Void, Never>()

    private var watcher: BrowserFolderWatcher?
    private var lastRead: [String: String]?

    var themesFolder: URL { BrowserConfigFolder.folder("themes") }
    var configFile: URL { BrowserConfigFolder.url.appendingPathComponent("config.json") }

    /// The theme `config.json` picks, or nil for OpenArc's own.
    var chosenName: String? {
        (try? String(contentsOf: configFile, encoding: .utf8)).flatMap { coreConfigThemeName(configJson: $0) }
    }

    func start() {
        guard watcher == nil else { return }
        _ = themesFolder
        reload()
        watcher = BrowserFolderWatcher(folder: BrowserConfigFolder.url) { [weak self] in self?.reload() }
    }

    func reload() {
        // The folder's themes, then those of plugins that are on, as `plugin:<plugin>/<id>.json`.
        let files = BrowserConfigFolder.textFiles(in: themesFolder, limit: 1 << 20)
            .filter { $0.name.hasSuffix(".json") }
            + BrowserPlugins.shared.themeFiles.map { (name: $0.name + ".json", contents: $0.contents) }
        let config = (try? String(contentsOf: configFile, encoding: .utf8)) ?? ""
        var read = Dictionary(uniqueKeysWithValues: files.map { ($0.name, $0.contents) })
        read["config.json"] = config
        guard read != lastRead else { return }
        lastRead = read
        available = files.map { String($0.name.dropLast(5)) }
        let previous = active
        problems = []
        active = nil
        if let name = coreConfigThemeName(configJson: config) {
            if let file = files.first(where: { $0.name == "\(name).json" }) {
                do {
                    let theme = try coreChromeThemeParse(name: name, json: file.contents)
                    active = theme
                    problems = theme.problems
                } catch {
                    problems = ["\(error)"]
                }
            } else {
                problems = ["config.json picks the theme \(name), and themes/\(name).json doesn't exist"]
            }
        }
        BrowserChromeTheme.set(active.map(BrowserChromeTheme.Snapshot.init) ?? .init())
        NotificationCenter.default.post(name: BrowserChromeTheme.didChange, object: nil)
        if previous != active {
            onActivate(active)
        }
        changes.send()
    }

    /// Plugins came or went: their themes with them.
    func pluginThemesChanged() {
        lastRead = nil
        reload()
    }

    /// Picks a theme by writing `config.json`; nil goes back to OpenArc's own look.
    func choose(_ name: String?) throws {
        if let name, !available.contains(name) {
            throw BrowserAgentError("No theme is called \(name). Themes live in \(themesFolder.path).")
        }
        let config = (try? String(contentsOf: configFile, encoding: .utf8)) ?? ""
        let written = try coreConfigWithTheme(configJson: config, name: name)
        try Data(written.utf8).write(to: configFile, options: .atomic)
        reload()
    }
}
