// BrowserImportCoreBridge.swift

import AppKit

// MARK: - Import records between the app and the core

extension BrowserBookmarkImportSource {
    var core: CoreImportSource {
        guard let source = coreImportSourceNamed(id: rawValue) else {
            preconditionFailure("The core lists every import source")
        }
        return source
    }

    init(_ core: CoreImportSource) {
        guard let source = Self(rawValue: coreImportSourceId(source: core)) else {
            preconditionFailure("The app lists every import source")
        }
        self = source
    }
}

extension BrowserImportEngine {
    init(_ core: CoreImportEngine) {
        self =
            switch core {
            case .chromium: .chromium
            case .firefox: .firefox
            case .safari: .safari
            case .webkitApp: .webkitApp
            }
    }
}

extension BrowserOnboardingImportItem {
    init(_ core: CoreImportItem) {
        self =
            switch core {
            case .spaces: .spaces
            case .bookmarks: .bookmarks
            case .passwords: .passwords
            case .history: .history
            case .signIns: .signIns
            case .extensions: .extensions
            case .siteSearches: .siteSearches
            }
    }
}

extension BrowserImportLocations {
    var core: CoreImportLocations {
        CoreImportLocations(home: home.path, applicationSupport: applicationSupport.path)
    }
}

extension BrowserImportProfile {
    init(_ core: CoreImportProfile) {
        self.init(
            name: core.name,
            directory: URL(fileURLWithPath: core.directory, isDirectory: true),
            lastUsed: core.lastUsed.map(Date.init(timeIntervalSince1970:)),
        )
    }
}

extension BrowserBookmarkImportItem {
    init(_ core: CoreBookmarkImportItem) {
        self.init(title: core.title, urlString: core.urlString, children: core.children.map(Self.init))
    }
}

extension BrowserSearchDocument {
    init(_ core: CoreSearchDocument) {
        self.init(
            title: core.title,
            urlString: core.urlString,
            visitCount: Int(core.visitCount),
            typedCount: Int(core.typedCount),
            lastVisit: core.lastVisit,
        )
    }
}

extension BrowserImportedCookie {
    init(_ core: CoreImportedCookie) {
        self.init(
            host: core.host,
            name: core.name,
            value: core.value,
            path: core.path,
            expires: core.expires,
            isSecure: core.isSecure,
            isHTTPOnly: core.isHttpOnly,
            sameSite: Int(core.sameSite),
        )
    }
}

func browserSavedLogins(_ logins: [CoreImportedLogin]) -> [(login: BrowserSavedLogin, password: String)] {
    logins.map { (BrowserSavedLogin(origin: $0.origin, username: $0.username), $0.password) }
}

extension BrowserSpaceTheme {
    /// A theme another browser keeps: the default for its first color, with what it sets.
    init?(_ core: CoreImportedTheme) {
        guard let key = core.colors.first.map(BrowserSpaceTheme.Color.init) else { return nil }
        self.init(key: key)
        colors = core.colors.map(BrowserSpaceTheme.Color.init)
        if core.analogous {
            wheel = .analogous
        }
        if let intensity = core.intensity {
            self.intensity = intensity
        }
        if let noise = core.noise {
            self.noise = noise
        }
        if let texture = core.texture {
            self.texture = Texture(rawValue: texture) ?? .grain
        }
    }
}

extension BrowserSpaceTheme.Color {
    init(_ core: CoreThemeColor) {
        self.init(core.red, core.green, core.blue)
    }
}

extension BrowserImportedSidebar.Node {
    init(_ core: CoreImportedSidebarNode) {
        self =
            switch core {
            case .tab(let title, let savedTitle, let urlString):
                .tab(title: title, savedTitle: savedTitle, urlString: urlString)
            case .folder(let title, let icon, let children):
                .folder(title: title, icon: icon, children: children.map(Self.init))
            }
    }
}

extension BrowserImportedSidebar {
    init(_ core: CoreImportedSidebar) {
        self.init(
            spaces: core.spaces.map { space in
                Space(
                    title: space.title,
                    icon: space.icon,
                    pinned: space.pinned.map(Node.init),
                    theme: space.theme.flatMap(BrowserSpaceTheme.init),
                    profileDirectory: space.profileDirectory,
                )
            },
            favorites: core.favorites.map(Node.init),
            profileNames: core.profileNames,
        )
    }

    /// Runs a core reader, with its errors as the app's.
    static func reading(_ read: () throws -> CoreImportedSidebar) throws -> BrowserImportedSidebar {
        do {
            return try BrowserImportedSidebar(read())
        } catch CoreSidebarImportError.Missing {
            throw ImportError.missing
        } catch {
            throw ImportError.unreadable
        }
    }
}

// MARK: - BrowserImportSymbols

/// The symbols AppKit draws, for icon names another browser gives.
final class BrowserImportSymbols: CoreImportSymbols {
    static let shared = BrowserImportSymbols()

    func symbolExists(name: String) -> Bool {
        NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil
    }
}
