// BrowserChromeModel+CommandActions.swift

import Foundation

/// The command bar's actions on things by name: Spaces, folders, extensions, the Undo step and Settings' panes.
/// The Rust core (`command_actions`) decides which the window can do and finds and ranks them by the typed text.
extension BrowserChromeModel {
    /// Settings opens on the pane in the notification's `pane` (a `BrowserSettingsPane` raw value).
    static let openSettingsPaneNotification = Notification.Name("BrowserChromeModelOpenSettingsPane")

    /// What the core needs to know of this window.
    var namedActionContext: CoreNamedActionContext {
        let movable = currentTab.flatMap { tab in
            supportsSpaces && tab.placement != .app ? tab : nil
        }
        let canUseExtensions = isContextReady && !isIncognito && (currentTab.map {
            $0.placement == .app || profileDirectory(forSpaceID: $0.spaceID) == profileDirectories?.windowProfile
        } ?? true)
        let undoName = undoManager.canUndo ? undoManager.undoActionName : ""
        let redoName = undoManager.canRedo ? undoManager.redoActionName : ""
        return CoreNamedActionContext(
            spaces: supportsSpaces
                ? spaces.map { CoreNamedSpace(id: $0.id, name: $0.title, icon: $0.systemImageName) }
                : [],
            selectedSpaceId: selectedSpaceID,
            tab: movable.map {
                CoreNamedTab(spaceId: $0.spaceID, pinned: $0.placement == .spacePinned, folderId: $0.pinnedFolderID)
            },
            folders: supportsSpaces
                ? pinnedTabFolders.map { CoreNamedFolder(id: $0.id, name: $0.title, spaceId: $0.spaceID) }
                : [],
            extensions: canUseExtensions
                ? browserExtensions.filter(\.isEnabled).map { browserExtension in
                    CoreNamedExtension(
                        id: browserExtension.id,
                        name: browserExtension.name,
                        commands: browserExtension.commands.map {
                            CoreNamedExtensionCommand(name: $0.name, title: $0.description)
                        },
                    )
                }
                : [],
            undoName: undoName.isEmpty ? nil : undoName,
            redoName: redoName.isEmpty ? nil : redoName,
            panes: isWebApp ? [] : BrowserSettingsPane.available.map { CoreNamedPane(id: $0.rawValue, name: $0.title) },
            titles: BrowserStrings.commandBarNamedActionTitles,
        )
    }

    /// The rows the typed text finds, at most `maximumCount`; those that name their thing first.
    func namedActionSuggestions(for query: String, maximumCount: Int) -> [BrowserCommandSuggestion] {
        guard maximumCount > 0 else { return [] }
        return coreCommandBarNamedActions(query: query, context: namedActionContext, maximum: UInt32(maximumCount))
            .enumerated()
            .compactMap { index, action -> BrowserCommandSuggestion? in
                var shortcut: BrowserKeyboardShortcut?
                if action.kind == .pinTab {
                    guard canPinTab(in: action.target) else { return nil }
                    let assigned = shortcutStore.descriptor(for: .togglePinTab).shortcut
                    shortcut = assigned.isAssigned ? assigned : nil
                }
                var suggestion = BrowserCommandSuggestion(
                    kind: .command,
                    displayText: action.title,
                    detailText: action.detail,
                    resolvedURLString: coreCommandBarNamedActionRow(index: UInt32(index)),
                    shortcut: shortcut,
                )
                suggestion.isAction = true
                suggestion.namedAction = action
                suggestion.pluginSymbol = Self.symbolName(for: action.kind)
                return suggestion
            }
    }

    /// Pin Tab is a toggle. A stale row must never unpin a tab or pin it in a different Space.
    private func canPinTab(in spaceID: String) -> Bool {
        supportsSpaces && selectedSpaceID == spaceID && currentTab?.placement == .temporary
            && isCommandBarActionAvailable(.togglePinTab)
    }

    /// Does what a named action's row says.
    func performNamedAction(_ action: CoreNamedAction) {
        switch action.kind {
        case .goToSpace:
            selectSpace(id: action.target)
        case .pinTab:
            guard canPinTab(in: action.target) else { return }
            togglePinSelectedTab()
        case .moveToToday:
            moveSelectedTab(to: .temporary(action.target))
        case .moveToPinned:
            moveSelectedTab(to: .pinned(action.target))
        case .pinToFolder:
            guard let folder = pinnedTabFolders.first(where: { $0.id == action.target }) else { return }
            moveSelectedTab(to: .pinned(folder.spaceID, folderID: folder.id))
        case .openFolder:
            openPinnedFolder(id: action.target)
        case .runExtension:
            requestExtensionOpen(id: action.target)
        case .extensionCommand:
            if let command = action.argument {
                _ = extensionManager.runCommand(id: action.target, command: command)
            }
        case .undo:
            if undoManager.canUndo, undoManager.undoActionName == action.name { undoManager.undo() }
        case .redo:
            if undoManager.canRedo, undoManager.redoActionName == action.name { undoManager.redo() }
        case .openSettingsPane:
            NotificationCenter.default.post(
                name: Self.openSettingsPaneNotification,
                object: self,
                userInfo: ["pane": action.target],
            )
        }
    }

    /// The shown tab, or its whole Split View, goes to the top of `container`.
    func moveSelectedTab(to container: BrowserSidebarDropContainer) {
        guard supportsSpaces, let tab = currentTab, tab.placement != .app,
              container.section != .app, let spaceID = container.spaceID,
              spaces.contains(where: { $0.id == spaceID }) else { return }
        let id = tab.id
        let tabIDs = Set(splitPaneTabIDs(forTabID: id))
        let sourceProfile = profileDirectory(forSpaceID: tab.spaceID)
        let targetProfile = profileDirectory(forSpaceID: spaceID)
        confirmingProfileMove(tabIDs: tabIDs, toSpaceID: spaceID) { [weak self] in
            guard let self, selectedTabID == id, currentTab?.spaceID == tab.spaceID,
                  profileDirectory(forSpaceID: tab.spaceID) == sourceProfile,
                  profileDirectory(forSpaceID: spaceID) == targetProfile,
                  Set(splitPaneTabIDs(forTabID: id)) == tabIDs
            else {
                return false
            }
            return withArrangementUndo(BrowserStrings.undoMoveAction) {
                let first = BrowserSidebarTabTree(snapshot: self.sidebarSnapshot)
                    .items(in: container)
                    .first { item in
                        guard case .tab(let tabID) = item else { return true }
                        return !tabIDs.contains(tabID)
                    }
                return self.commitSidebarDrop(
                    payload: .init(primary: .tab(id), tabIDs: tabIDs),
                    destination: .init(container: container, beforeItem: first),
                )
            }
        }
    }

    /// Open Folder: its Space comes up with the folder and the folders around it open, and the sidebar shows.
    func openPinnedFolder(id folderID: String) {
        guard supportsSpaces, let folder = pinnedTabFolders.first(where: { $0.id == folderID }),
              spaces.contains(where: { $0.id == folder.spaceID }) else { return }
        if selectedSpaceID != folder.spaceID {
            selectSpace(id: folder.spaceID)
        }
        if isActiveSpacePinnedSectionCollapsed {
            toggleActiveSpacePinnedSectionCollapsed()
        }
        var visited = Set<String>()
        var next: String? = folderID
        while let id = next, visited.insert(id).inserted,
              let ancestor = pinnedTabFolders.first(where: { $0.id == id && $0.spaceID == folder.spaceID })
        {
            if !ancestor.isExpanded {
                togglePinnedTabFolderExpanded(id: id)
            }
            next = ancestor.parentFolderID
        }
        onRevealSidebar?()
    }

    private static func symbolName(for kind: CoreNamedActionKind) -> String {
        switch kind {
        case .goToSpace: "arrow.right"
        case .moveToToday: "safari"
        case .moveToPinned, .pinTab, .pinToFolder: "pin"
        case .openFolder: "folder"
        case .extensionCommand, .runExtension: "puzzlepiece.extension"
        case .undo: "arrow.uturn.backward"
        case .redo: "arrow.uturn.forward"
        case .openSettingsPane: "gearshape"
        }
    }
}
