// BrowserChromeModelTypes.swift

import AppKit
import Foundation

// MARK: - BrowserChromeModel Types

extension BrowserChromeModel {
    /// A local Split View: one sidebar item showing several tabs in one window.
    /// Members are sync IDs in pane order because runtime IDs change when a
    /// dormant tab reopens. Groups are never sent through sync.
    struct SplitGroup: Identifiable, Equatable {
        let id: String
        var tabSyncIDs: [String]
        var orientation = BrowserTabSplitOrientation.horizontal
        var fractions: [Double]?
        var focusedTabSyncID: String?
        var title: String?
        var systemImageName: String?
    }

    struct Tab: Identifiable, Equatable {
        // MARK: Internal

        let id: String
        var syncID: String
        var spaceID: String
        var title: String
        var userTitleOverride: String?
        var urlString: String {
            didSet {
                if oldValue != urlString { securityLevel = nil }
            }
        }

        var pinnedURLString: String?
        var faviconURLString: String?
        var placement = BrowserTabPlacement.temporary
        var pinnedFolderID: String?
        var pinnedSiblingRank: Double?
        var lastActivityAt = Date()
        var canGoBack = false
        var canGoForward = false
        var isLoading = false
        /// The engine's verdict for this address (security_state::SecurityLevel), nil while it is unknown.
        var securityLevel: Int?
        var creationState = BrowserTabCreationState.creating
        var hasPendingLocalNavigation = false

        var displayTitle: String {
            let trimmedUserTitleOverride = userTitleOverride?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            if !trimmedUserTitleOverride.isEmpty {
                return trimmedUserTitleOverride
            }

            return pageTitle
        }

        var pageTitle: String {
            let trimmedTitle = title.trimmingCharacters(in: .whitespacesAndNewlines)
            if !trimmedTitle.isEmpty {
                return trimmedTitle
            }

            guard let url = URL(string: urlString) else { return BrowserStrings.newTabTitle }
            if url.isFileURL, !url.lastPathComponent.isEmpty, url.lastPathComponent != "/" {
                return url.lastPathComponent
            }
            if let host = url.host, !host.isEmpty {
                return BrowserURLDisplayFormatter.hostDisplayString(forHost: host)
            }

            return BrowserStrings.newTabTitle
        }

        var faviconURL: URL? {
            if faviconFallbackStyle == .chromiumWebUI {
                return nil
            }

            if
                let faviconURLString,
                let faviconURL = URL(string: faviconURLString)
            {
                return faviconURL
            }

            // An unloaded page shows the icon it showed last, from the browser's records.
            return BrowserFaviconCache.pageIconURL(forPageURLString: urlString)
        }

        var faviconFallbackStyle: BrowserFaviconFallbackStyle {
            BrowserFaviconFallbackStyle.style(forPageURLString: urlString)
        }

        var pageURL: URL? {
            URL(string: urlString)
        }

        /// What the lock beside the address says about the page's connection.
        var security: CorePageSecurity {
            corePageSecurity(url: urlString, engineLevel: securityLevel.map(Int32.init))
        }

        var canResetToPinnedURL: Bool {
            guard placement == .spacePinned, let pinnedURLString else {
                return false
            }

            return !coreEquivalentPinnedUrls(left: urlString, right: pinnedURLString)
        }
    }

    struct Space: Identifiable, Equatable {
        let id: String
        var title: String
        var systemImageName: String
        var isPinnedSectionCollapsed: Bool
        var selectedTabID: String?
    }

    struct PinnedTabFolder: Identifiable, Equatable {
        let id: String
        var spaceID: String
        var parentFolderID: String?
        var title: String
        var systemImageName: String?
        var isExpanded: Bool
        var pinnedSiblingRank: Double?
    }

    struct TabSwitcherEntry: Identifiable {
        let tab: Tab
        let previewImage: NSImage?
        /// Every pane of a Split View, in pane order, when the tab is in one;
        /// the switcher shows them as one card.
        var splitPanes = [(tab: Tab, previewImage: NSImage?)]()

        var id: String {
            tab.id
        }
    }

    struct TabSwitcherState {
        var entries: [TabSwitcherEntry]
        var selectedTabID: String
        var isVisible: Bool
    }

    enum BrowserInternalPage: Equatable {
        case settings
        case extensions
        case history
        case passwordManager
        case bookmarks
        case chromiumWebUI
    }
}

// MARK: - BrowserTextStyle

/// Format › Font commands, named as `document.execCommand` takes them.
enum BrowserTextStyle: String {
    case bold
    case italic
    case underline
}

// MARK: - BrowserProfileMoveConfirmation

/// A move that changes the profile tabs load their pages with.
enum BrowserProfileMoveConfirmation: Equatable {
    /// Tabs going to a Space of another profile.
    case tabs(spaceTitle: String, count: Int)
    /// A Space taking another profile.
    case space(spaceTitle: String, profileName: String)
}
