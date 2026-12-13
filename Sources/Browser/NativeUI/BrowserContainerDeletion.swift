// BrowserContainerDeletion.swift

import AppKit

/// Delete Space and Delete Folder from their menus: a Space or folder with tabs asks first, then goes to the
/// Archive with them, and Undo brings it back.
@MainActor enum BrowserContainerDeletion {
    typealias Presenter = @MainActor (BrowserAlert, @escaping @MainActor (NSApplication.ModalResponse) -> Void) -> Void

    static func deleteSpace(
        id spaceID: String,
        model: BrowserChromeModel,
        in window: NSWindow?,
        then: (() -> Void)? = nil,
        presenter: Presenter? = nil,
    ) {
        guard let space = model.spaces.first(where: { $0.id == spaceID }) else { return }
        let tabs = model.deletionTabIDs(spaceID: spaceID)
        confirm(
            name: space.title, message: BrowserStrings.deleteSpaceMessage,
            asks: !tabs.isEmpty, in: window, presenter: presenter,
        ) {
            guard model.deletionTabIDs(spaceID: spaceID) == tabs else {
                deleteSpace(id: spaceID, model: model, in: window, then: then, presenter: presenter)
                return
            }
            then?()
            model.deleteSpaceToArchive(id: spaceID)
        }
    }

    static func deleteFolder(
        id folderID: String, model: BrowserChromeModel, in window: NSWindow?,
        perform: @escaping (() -> Void) -> Void = {
            $0()
        },
        presenter: Presenter? = nil,
    ) {
        guard let folder = model.pinnedTabFolders.first(where: { $0.id == folderID }) else { return }
        let tabs = model.deletionTabIDs(folderID: folderID)
        confirm(
            name: folder.title, message: BrowserStrings.deleteFolderMessage,
            asks: !tabs.isEmpty, in: window, presenter: presenter,
        ) {
            guard model.deletionTabIDs(folderID: folderID) == tabs else {
                deleteFolder(id: folderID, model: model, in: window, perform: perform, presenter: presenter)
                return
            }
            perform { _ = model.deleteFolderToArchive(id: folderID) }
        }
    }

    private static func confirm(
        name: String, message: String, asks: Bool, in window: NSWindow?, presenter: Presenter?,
        delete: @escaping () -> Void,
    ) {
        guard asks else {
            delete()
            return
        }
        let alert = BrowserAlert()
        alert.symbolName = "trash"
        alert.messageText = BrowserStrings.deleteContainerTitle(name)
        alert.informativeText = message
        alert.addButton(withTitle: BrowserStrings.deleteContainerConfirm, role: .destructive)
        alert.addButton(withTitle: BrowserStrings.cancelAction, role: .cancel)
        let finish: @MainActor (NSApplication.ModalResponse) -> Void = { response in
            if response == .alertFirstButtonReturn { delete() }
        }
        if let presenter {
            presenter(alert, finish)
        } else if let window = window?.sheetParent ?? window?.parent ?? window {
            alert.beginSheetModal(for: window, completionHandler: finish)
        } else {
            finish(alert.runModal())
        }
    }
}
