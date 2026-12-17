// BrowserChromeModel+ActionToasts.swift

import AppKit

// MARK: - BrowserActionToast

/// A note at the page's top right about what just happened, with a button
/// that follows it up: Undo after Archive, Go to Space after Move to.
struct BrowserActionToast {
    let text: String
    let actionTitle: String?
    let action: (@MainActor () -> Void)?
    var shortcut: String?
}

// MARK: - BrowserPendingPageShortcut

/// One of the app's shortcuts on its way through a page.
struct BrowserPendingPageShortcut {
    let tabID: String
    let keyCode: UInt16
    let keys: String
    let host: String
}

extension BrowserChromeModel {
    /// How long a shortcut may stay with the page before the page counts as having kept it.
    static let pageShortcutWait = Duration.milliseconds(600)

    /// A key press reached a tab's page before the menus, or came back from it. One of
    /// the app's shortcuts that does not come back is one the page kept for itself:
    /// the window says so once per site and keys, with Edit Shortcut.
    func pageKeyOffered(keyCode: UInt16, modifiers: NSEvent.ModifierFlags, unhandled: Bool, inTabWithID tabID: String) {
        if unhandled {
            if pendingPageShortcut?.tabID == tabID, pendingPageShortcut?.keyCode == keyCode {
                pendingPageShortcut = nil
            }
            return
        }
        guard let match = BrowserKeyboardShortcutBridge.command(
            keyCode: keyCode,
            modifierFlags: modifiers,
            shortcutResolver: shortcutStore,
        ),
              let tab = tabs.first(where: { $0.id == tabID }),
              let host = URL(string: tab.urlString)?.host, !host.isEmpty
        else { return }
        let pending = BrowserPendingPageShortcut(
            tabID: tabID, keyCode: keyCode, keys: match.shortcut.displayText, host: host,
        )
        pendingPageShortcut = pending
        Task { @MainActor [weak self] in
            try? await Task.sleep(for: Self.pageShortcutWait)
            guard let self, let still = pendingPageShortcut, still.tabID == pending.tabID,
                  still.keyCode == pending.keyCode
            else { return }
            pendingPageShortcut = nil
            guard notedPageShortcuts.insert("\(still.host) \(still.keys)").inserted else { return }
            noteShortcutCaptured(keys: still.keys)
        }
    }

    func noteAction(_ text: String) {
        guard !isShuttingDown else { return }
        onActionToast?(BrowserActionToast(text: text, actionTitle: nil, action: nil))
    }

    /// A delayed commit can arrive after another action has already reached Undo.
    func noteUndoableAction(_ text: String, id: UUID) {
        guard !isShuttingDown, undoManager.undoTabActionID == id else { return }
        onActionToast?(BrowserActionToast(
            text: text,
            actionTitle: BrowserStrings.toastUndo,
            action: { [weak self] in
                guard let self, !isShuttingDown, undoManager.undoTabActionID == id, undoManager.canUndo else { return }
                undoManager.undo()
            },
            shortcut: "⌘Z",
        ))
    }

    func noteAutomaticArchive(count: Int) {
        let format = BrowserAppLanguage.localized(
            "browser.toast.auto_archived", value: "Auto archived %d tabs",
            comment: "Number of tabs archived automatically.",
        )
        noteAction(String.localizedStringWithFormat(format, count))
    }

    func notePinChange(pinned: Bool, inSpaceID id: String) {
        guard id != selectedSpaceID || !sidebarShowsTabChanges,
              let space = spaces.first(where: { $0.id == id }) else { return }
        let format = pinned
            ? BrowserAppLanguage.localized(
                "browser.toast.pinned",
                value: "Pinned Tab to “%@”",
                comment: "Destination Space.",
            )
            : BrowserAppLanguage.localized(
                "browser.toast.unpinned",
                value: "Un-Pinned Tab from “%@”",
                comment: "Source Space.",
            )
        noteAction(String.localizedStringWithFormat(format, space.title))
    }

    func noteRestoredTab(syncID: String, spaceID: String) {
        guard let space = spaces.first(where: { $0.id == spaceID }) else { return }
        let format = BrowserAppLanguage.localized(
            "browser.toast.restored_in_space",
            value: "Tab restored to %@.",
            comment: "Destination Space.",
        )
        onActionToast?(BrowserActionToast(
            text: String.localizedStringWithFormat(format, space.title),
            actionTitle: BrowserAppLanguage.localized(
                "browser.toast.view_restored_tab",
                value: "Click to view.",
                comment: "Show the restored tab.",
            ),
            action: { [weak self] in
                guard let self,
                      let tab = tabs.first(where: { $0.syncID == syncID && $0.spaceID == spaceID }) else { return }
                closeLibrary()
                if selectedSpaceID != spaceID { selectSpace(id: spaceID) }
                selectTab(id: tab.id)
            },
        ))
    }

    func noteRestoredFolder(inSpaceID spaceID: String, folderID: String) {
        guard let space = spaces.first(where: { $0.id == spaceID }) else {
            noteAction(BrowserAppLanguage.localized(
                "browser.toast.restored_folder",
                value: "Restored Folder",
                comment: "Archive restore.",
            ))
            return
        }
        let format = BrowserAppLanguage.localized(
            "browser.toast.restored_folder_to",
            value: "Folder restored to %@",
            comment: "Destination Space.",
        )
        let text = String.localizedStringWithFormat(format, space.title)
        guard selectedSpaceID != space.id else {
            noteAction(text)
            return
        }
        onActionToast?(BrowserActionToast(
            text: text,
            actionTitle: BrowserStrings.toastGoToSpace,
            action: { [weak self, id = space.id] in
                guard let self,
                      pinnedTabFolders.contains(where: { $0.id == folderID && $0.spaceID == id }) else { return }
                selectSpace(id: id)
            },
        ))
    }

    func noteSplitLimit(forTabID id: String?) {
        guard let id, splitPaneTabIDs(forTabID: id).count >= Self.maximumSplitPaneCount else { return }
        noteAction(BrowserAppLanguage.localized(
            "browser.toast.cannot_add_pane", value: "Cannot Add New Pane", comment: "Split View is full.",
        ))
    }

    /// Move to sent the tab to another Space: Go to Space shows it there.
    func noteTabMoved(id: String, toSpaceID spaceID: String) {
        guard let space = spaces.first(where: { $0.id == spaceID }) else { return }
        onActionToast?(BrowserActionToast(
            text: BrowserStrings.movedToSpaceToast(space.title),
            actionTitle: BrowserStrings.toastGoToSpace,
            action: { [weak self] in
                guard let self, spaces.contains(where: { $0.id == spaceID }) else { return }
                selectSpace(id: spaceID)
                if tabs.contains(where: { $0.id == id && $0.spaceID == spaceID }) {
                    selectTab(id: id)
                }
            },
        ))
    }

    /// Changes in the current Space are already visible in the docked sidebar.
    var sidebarShowsTabChanges: Bool { isSidebarVisible && pageFullscreenTabID == nil }

    func noteTabOpenedInBackground(id: String) {
        guard selectedTabID != id, let tab = tabs.first(where: { $0.id == id }) else { return }
        if tab.spaceID == selectedSpaceID {
            if !sidebarShowsTabChanges { noteAction(BrowserStrings.openedInBackgroundToast) }
            return
        }
        guard let space = spaces.first(where: { $0.id == tab.spaceID }) else { return }
        let format = BrowserAppLanguage.localized(
            "browser.toast.new_tab_in", value: "New Tab Created in %@", comment: "Destination Space.",
        )
        onActionToast?(BrowserActionToast(
            text: String.localizedStringWithFormat(format, space.title),
            actionTitle: BrowserStrings.toastShowTab,
            action: { [weak self] in
                guard let self, tabs.contains(where: { $0.id == id }) else { return }
                selectTab(id: id)
            },
        ))
    }

    /// The page kept one of the app's shortcuts for itself: Edit Shortcut opens
    /// Settings ▸ Shortcuts, where the person can give the command other keys.
    func noteShortcutCaptured(keys: String) {
        onActionToast?(BrowserActionToast(
            text: BrowserStrings.shortcutCapturedToast(keys),
            actionTitle: BrowserStrings.toastEditShortcut,
            action: { [weak self] in self?.onOpenShortcutSettings?() },
        ))
    }
}

extension BrowserChromeModel {
    func noteSiteSearchIfNeeded(_ url: String) {
        guard !windowMode.isIncognito, !isShuttingDown, onActionToast != nil,
              !userPreferencesStore.hasShownTip("siteSearch"),
              let site = userPreferencesStore.siteSearches.first(where: { site in
                  guard site.isUsable, let prefix = site.resultsURLPrefix else { return false }
                  return url.hasPrefix(prefix) && url != prefix
              }), userPreferencesStore.takeTip("siteSearch")
        else { return }
        onActionToast?(BrowserActionToast(
            text: String(
                format: BrowserAppLanguage.localized(
                    "browser.toast.site_tip",
                    value: "Search %@ faster with Site Search",
                    comment: "Search a site from the command bar.",
                ),
                site.displayName,
            ),
            actionTitle: BrowserAppLanguage.localized(
                "browser.toast.site_learn",
                value: "Learn More",
                comment: "Show the shortcut.",
            ),
            action: { [weak self] in
                self?.noteAction(String(
                    format: BrowserAppLanguage.localized(
                        "browser.toast.site_how",
                        value: "Type %@ in the command bar and press Tab to search this site.",
                        comment: "Search by keyword.",
                    ),
                    site.keyword,
                ))
            },
        ))
    }

    /// A click on the address button, never the keyboard shortcut itself.
    func noteToolbarCopy() {
        guard !windowMode.isIncognito, !isShuttingDown, onActionToast != nil, let tab = currentTab,
              ["https", "http"].contains(tab.pageURL?.scheme?.lowercased() ?? "")
        else { return }
        let keys = shortcutStore.shortcut(for: .copyLink)
        if !keys.keyEquivalent.isEmpty, userPreferencesStore.takeTip("copyShortcut") {
            noteAction(String(
                format: BrowserAppLanguage.localized(
                    "browser.toast.copy_tip",
                    value: "Copy links faster by pressing %@",
                    comment: "Copy link shortcut.",
                ),
                keys.displayText,
            ))
            return
        }
        guard !userPreferencesStore.hasShownTip("quote") else { return }
        let count = pasteboard.changeCount
        let id = tab.id
        let url = tab.urlString
        Task { [weak self] in
            guard let self, let text = await tabDriver.requestActiveTabSelectedText(),
                  BrowserQuoteLink.urlString(pageURLString: url, quote: text) != nil,
                  !isShuttingDown, selectedTabID == id, currentTab?.urlString == url,
                  pasteboard.changeCount == count, userPreferencesStore.takeTip("quote")
            else { return }
            onActionToast?(BrowserActionToast(
                text: BrowserAppLanguage.localized(
                    "browser.toast.quote_tip",
                    value: "Share a link directly to this text instead?",
                    comment: "Link to the selection.",
                ),
                actionTitle: BrowserAppLanguage.localized(
                    "browser.menu.copy_link_as_quote",
                    value: "Copy URL as Quote",
                    comment: "Copy the quote link.",
                ),
                action: { [weak self] in
                    guard let self, selectedTabID == id, currentTab?.urlString == url else { return }
                    Task { [weak self] in _ = await self?.copySelectedTextAsQuoteLink() }
                },
            ))
        }
    }
}
