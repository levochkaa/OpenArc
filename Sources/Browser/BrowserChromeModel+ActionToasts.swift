// BrowserChromeModel+ActionToasts.swift

import AppKit

// MARK: - BrowserActionToast

/// A note at the page's top right about what just happened, with a button
/// that follows it up: Undo after Archive, Go to Space after Move to.
struct BrowserActionToast {
    let text: String
    let actionTitle: String?
    let action: (@MainActor () -> Void)?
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

    /// A temporary tab went to the Archive by the person's hand: Undo brings it back.
    func noteTabArchived() {
        guard !isShuttingDown else { return }
        onActionToast?(BrowserActionToast(
            text: BrowserStrings.archivedToast,
            actionTitle: BrowserStrings.toastUndo,
            action: { [weak self] in _ = self?.restoreLastClosedTab() },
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

    /// A link opened a tab without showing it: Show selects it.
    func noteTabOpenedInBackground(id: String) {
        guard selectedTabID != id, tabs.contains(where: { $0.id == id }) else { return }
        onActionToast?(BrowserActionToast(
            text: BrowserStrings.openedInBackgroundToast,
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
