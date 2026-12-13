// BrowserStrings+DeletedContainers.swift

import Foundation

/// Deleting a Space or folder from its menu, and its entry in the Archive.
extension BrowserStrings {
    static let deleteSpaceUndoAction = NSLocalizedString(
        "browser.delete_space.undo",
        comment: "Undo action name after deleting a Space.",
    )

    static let deleteFolderUndoAction = NSLocalizedString(
        "browser.delete_folder.undo",
        comment: "Undo action name after deleting a folder.",
    )

    static func deleteContainerTitle(_ name: String) -> String {
        String(
            format: NSLocalizedString(
                "browser.delete_container.title",
                comment: "Delete Space or Delete Folder confirmation title; the argument is its name.",
            ),
            name,
        )
    }

    static let deleteSpaceMessage = NSLocalizedString(
        "browser.delete_space.message",
        comment: "Delete Space confirmation message.",
    )

    static let deleteFolderMessage = NSLocalizedString(
        "browser.delete_folder.message",
        comment: "Delete Folder confirmation message.",
    )

    static let deleteContainerConfirm = NSLocalizedString(
        "browser.delete_container.confirm",
        comment: "Destructive button of the Delete Space and Delete Folder confirmations.",
    )

    static let archiveFilterClosedManually = NSLocalizedString(
        "browser.archive.filter.manual",
        comment: "Archive filter: tabs the person closed.",
    )

    static let archiveFilterClosedAutomatically = NSLocalizedString(
        "browser.archive.filter.automatic",
        comment: "Archive filter: tabs archived after going unused.",
    )

    static let archiveFilterDeletedContainers = NSLocalizedString(
        "browser.archive.filter.deleted_container",
        comment: "Archive filter: tabs of a deleted Space or folder.",
    )

    /// The second line of a deleted Space's or folder's Archive row.
    static func archiveGroupDetail(isSpace: Bool, tabCount: Int) -> String {
        let kind = isSpace
            ? NSLocalizedString("browser.archive.group.space", comment: "Archive row kind of a deleted Space.")
            : NSLocalizedString("browser.archive.group.folder", comment: "Archive row kind of a deleted folder.")
        let count = tabCount == 1
            ? NSLocalizedString("browser.archive.group.one_tab", comment: "Archive row: a deleted Space with one tab.")
            : String(
                format: NSLocalizedString(
                    "browser.archive.group.tabs",
                    comment: "Archive row: the number of tabs a deleted Space or folder held.",
                ),
                tabCount,
            )
        return "\(kind) · \(count)"
    }
}
