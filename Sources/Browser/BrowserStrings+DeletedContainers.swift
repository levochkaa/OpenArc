// BrowserStrings+DeletedContainers.swift

import Foundation

/// Deleting a Space or folder from its menu, and its entry in the Archive.
extension BrowserStrings {
    static var deleteSpaceUndoAction: String { BrowserAppLanguage.localized(
        "browser.delete_space.undo",
        comment: "Undo action name after deleting a Space.",
    ) }

    static var deleteFolderUndoAction: String { BrowserAppLanguage.localized(
        "browser.delete_folder.undo",
        comment: "Undo action name after deleting a folder.",
    ) }

    static func deleteContainerTitle(_ name: String) -> String {
        String(
            format: BrowserAppLanguage.localized(
                "browser.delete_container.title",
                comment: "Delete Space or Delete Folder confirmation title; the argument is its name.",
            ),
            name,
        )
    }

    static var deleteSpaceMessage: String { BrowserAppLanguage.localized(
        "browser.delete_space.message",
        comment: "Delete Space confirmation message.",
    ) }

    static var deleteFolderMessage: String { BrowserAppLanguage.localized(
        "browser.delete_folder.message",
        comment: "Delete Folder confirmation message.",
    ) }

    static var deleteContainerConfirm: String { BrowserAppLanguage.localized(
        "browser.delete_container.confirm",
        comment: "Destructive button of the Delete Space and Delete Folder confirmations.",
    ) }

    static var archiveFilterClosedManually: String { BrowserAppLanguage.localized(
        "browser.archive.filter.manual",
        comment: "Archive filter: tabs the person closed.",
    ) }

    static var archiveFilterClosedAutomatically: String { BrowserAppLanguage.localized(
        "browser.archive.filter.automatic",
        comment: "Archive filter: tabs archived after going unused.",
    ) }

    static var archiveFilterDeletedContainers: String { BrowserAppLanguage.localized(
        "browser.archive.filter.deleted_container",
        comment: "Archive filter: tabs of a deleted Space or folder.",
    ) }

    /// The second line of a deleted Space's or folder's Archive row.
    static func archiveGroupDetail(isSpace: Bool, tabCount: Int) -> String {
        let kind = isSpace
            ? BrowserAppLanguage.localized(
                "browser.archive.group.space",
                comment: "Archive row kind of a deleted Space.",
            )
            : BrowserAppLanguage.localized(
                "browser.archive.group.folder",
                comment: "Archive row kind of a deleted folder.",
            )
        let count = tabCount == 1
            ? BrowserAppLanguage.localized(
                "browser.archive.group.one_tab",
                comment: "Archive row: a deleted Space with one tab.",
            )
            : String(
                format: BrowserAppLanguage.localized(
                    "browser.archive.group.tabs",
                    comment: "Archive row: the number of tabs a deleted Space or folder held.",
                ),
                tabCount,
            )
        return "\(kind) · \(count)"
    }
}
