// BrowserStrings+Easels.swift

import Foundation

// MARK: - BrowserStrings + Easels

extension BrowserStrings {
    static let menuNewEasel = NSLocalizedString(
        "browser.menu.new_easel",
        comment: "Command and menu: create an Easel, a drawing canvas pinned in the sidebar.",
    )

    static let menuViewEasels = NSLocalizedString(
        "browser.menu.view_easels",
        comment: "Command and menu: open the Library's Easels.",
    )

    static let libraryEasels = NSLocalizedString(
        "browser.library.easels",
        comment: "Library section with Easels.",
    )

    static let libraryEmptyEasels = NSLocalizedString(
        "browser.library.empty_easels",
        comment: "Detail of the empty Easels section of the Library.",
    )

    static let easelUntitled = NSLocalizedString(
        "browser.easel.untitled",
        comment: "Name of an Easel whose title is empty.",
    )

    static let easelTextPlaceholder = NSLocalizedString(
        "browser.easel.text_placeholder",
        comment: "Placeholder of an empty text box on an Easel.",
    )

    static let easelPaletteVibrant = NSLocalizedString(
        "browser.easel.palette.vibrant",
        comment: "Easel color palette.",
    )

    static let easelPaletteChill = NSLocalizedString(
        "browser.easel.palette.chill",
        comment: "Easel color palette.",
    )

    static let easelToolPointer = NSLocalizedString(
        "browser.easel.tool.pointer",
        comment: "Easel tool tooltip.",
    )

    static let easelToolImage = NSLocalizedString(
        "browser.easel.tool.image",
        comment: "Easel tool tooltip.",
    )

    static let easelToolText = NSLocalizedString(
        "browser.easel.tool.text",
        comment: "Easel tool tooltip.",
    )

    static let easelToolCircle = NSLocalizedString(
        "browser.easel.tool.circle",
        comment: "Easel tool tooltip.",
    )

    static let easelToolRectangle = NSLocalizedString(
        "browser.easel.tool.rectangle",
        comment: "Easel tool tooltip.",
    )

    static let easelToolArrow = NSLocalizedString(
        "browser.easel.tool.arrow",
        comment: "Easel tool tooltip.",
    )

    static let easelToolPen = NSLocalizedString(
        "browser.easel.tool.pen",
        comment: "Easel tool tooltip.",
    )

    static let easelToolCapture = NSLocalizedString(
        "browser.easel.tool.capture",
        comment: "Easel toolbar button that captures part of a page into the Easel.",
    )

    static let easelUndoInsert = NSLocalizedString(
        "browser.easel.undo.insert",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoDelete = NSLocalizedString(
        "browser.easel.undo.delete",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoArrange = NSLocalizedString(
        "browser.easel.undo.arrange",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoMove = NSLocalizedString(
        "browser.easel.undo.move",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoResize = NSLocalizedString(
        "browser.easel.undo.resize",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoColor = NSLocalizedString(
        "browser.easel.undo.color",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoTyping = NSLocalizedString(
        "browser.easel.undo.typing",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoTextStyle = NSLocalizedString(
        "browser.easel.undo.text_style",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoTitle = NSLocalizedString(
        "browser.easel.undo.title",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoLive = NSLocalizedString(
        "browser.easel.undo.live",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoPalette = NSLocalizedString(
        "browser.easel.undo.palette",
        comment: "Undo action name on an Easel.",
    )

    static let easelUndoGuides = NSLocalizedString(
        "browser.easel.undo.guides",
        comment: "Undo action name on an Easel.",
    )

    static let easelBringToFront = NSLocalizedString(
        "browser.easel.bring_to_front",
        comment: "Easel object menu item.",
    )

    static let easelSendToBack = NSLocalizedString(
        "browser.easel.send_to_back",
        comment: "Easel object menu item.",
    )

    static let easelDuplicate = NSLocalizedString(
        "browser.easel.duplicate",
        comment: "Easel object menu item.",
    )

    static let easelDeleteObject = NSLocalizedString(
        "browser.easel.delete_object",
        comment: "Easel object menu item.",
    )

    static let easelMakeTitle = NSLocalizedString(
        "browser.easel.make_title",
        comment: "Easel text menu item: the text names the Easel.",
    )

    static let easelAddDescription = NSLocalizedString(
        "browser.easel.add_description",
        comment: "Easel picture menu item: give the picture a text description.",
    )

    static let easelEditDescription = NSLocalizedString(
        "browser.easel.edit_description",
        comment: "Easel picture menu item: change the picture's text description.",
    )

    static let easelDescriptionTitle = NSLocalizedString(
        "browser.easel.description_title",
        comment: "Title of the sheet that asks for a picture's text description.",
    )

    static let easelDescriptionMessage = NSLocalizedString(
        "browser.easel.description_message",
        comment: "Explanation in the sheet that asks for a picture's text description.",
    )

    static let easelDescriptionPlaceholder = NSLocalizedString(
        "browser.easel.description_placeholder",
        comment: "Placeholder of the picture description field.",
    )

    static let easelDescriptionSave = NSLocalizedString(
        "browser.easel.description_save",
        comment: "Button that saves a picture's text description.",
    )

    static let easelUndoDescription = NSLocalizedString(
        "browser.easel.undo_description",
        comment: "Undo action name for changing a picture's text description.",
    )

    static let easelPicture = NSLocalizedString(
        "browser.easel.picture",
        comment: "Accessibility label of an Easel picture without a text description.",
    )

    static let easelLiveCapture = NSLocalizedString(
        "browser.easel.live_capture",
        comment: "Easel capture menu item: refresh the picture from its open page while the Easel is shown.",
    )

    static let easelOpenPage = NSLocalizedString(
        "browser.easel.open_page",
        comment: "Easel capture menu item.",
    )

    static let easelCopyPageLink = NSLocalizedString(
        "browser.easel.copy_page_link",
        comment: "Easel capture menu item.",
    )

    static let easelLinkTitle = NSLocalizedString(
        "browser.easel.link_title",
        comment: "Title of the dialog that links the selected Easel text (Command-K).",
    )

    static let easelLinkDone = NSLocalizedString(
        "browser.easel.link_done",
        comment: "Button that links the selected Easel text to the typed address.",
    )

    static let easelLinkRemove = NSLocalizedString(
        "browser.easel.link_remove",
        comment: "Button that removes the link from the selected Easel text.",
    )

    static let easelShowLivePage = NSLocalizedString(
        "browser.easel.show_live_page",
        comment: "Easel link card menu item: show the live page on the canvas instead of the card.",
    )

    static let easelPlayVideo = NSLocalizedString(
        "browser.easel.play_video",
        comment: "Easel link card menu item: embed the page's video on the canvas.",
    )

    static let easelShowAsCard = NSLocalizedString(
        "browser.easel.show_as_card",
        comment: "Easel menu item: show a live page or video as its link card again.",
    )

    static let easelOpenLink = NSLocalizedString(
        "browser.easel.open_link",
        comment: "Easel text menu item that opens a link in the text; the argument is its address.",
    )

    static let easelColorPalette = NSLocalizedString(
        "browser.easel.color_palette",
        comment: "Easel canvas menu item with the palettes.",
    )

    static let easelUseAlignmentGuides = NSLocalizedString(
        "browser.easel.use_alignment_guides",
        comment: "Easel canvas menu toggle.",
    )

    static let easelShare = NSLocalizedString(
        "browser.easel.share",
        comment: "Easel share button tooltip.",
    )

    static let easelShareVia = NSLocalizedString(
        "browser.easel.share_via",
        comment: "Easel share menu item.",
    )

    static let easelSaveImage = NSLocalizedString(
        "browser.easel.save_image",
        comment: "Easel share menu item.",
    )

    static let easelExportPage = NSLocalizedString(
        "browser.easel.export_page",
        comment: "Easel share and Library menu item: save the Easel as a web page folder.",
    )

    static let easelExportAll = NSLocalizedString(
        "browser.easel.export_all",
        comment: "Library and File menu item: save every Easel in one ZIP.",
    )

    static let easelExportPageMessage = NSLocalizedString(
        "browser.easel.export_page_message",
        comment: "Message in the save panel of Export as Web Page.",
    )

    static let easelExportPrompt = NSLocalizedString(
        "browser.easel.export_prompt",
        comment: "Button of the Easel export save panels.",
    )

    static let easelExportArchiveName = NSLocalizedString(
        "browser.easel.export_archive_name",
        comment: "Suggested file name of the ZIP with every Easel.",
    )

    static let easelExportFooter = NSLocalizedString(
        "browser.easel.export_footer",
        comment: "Footer of an exported Easel page; the argument is the date.",
    )

    static let easelExportAllEasels = NSLocalizedString(
        "browser.easel.export_all_easels",
        comment: "Link from an exported Easel back to the list of all of them.",
    )

    static let easelExportIndexTitle = NSLocalizedString(
        "browser.easel.export_index_title",
        comment: "Heading of the exported list of Easels.",
    )

    static let easelExportIndexSummaryOne = NSLocalizedString(
        "browser.easel.export_index_summary_one",
        comment: "Under the heading of an exported list with one Easel; the argument is the date.",
    )

    static let easelExportIndexSummary = NSLocalizedString(
        "browser.easel.export_index_summary",
        comment: "Under the heading of the exported list of Easels; the arguments are the count and the date.",
    )

    static let easelExportFailed = NSLocalizedString(
        "browser.easel.export_failed",
        comment: "Title of the alert when an Easel export fails.",
    )

    static let easelCopyImage = NSLocalizedString(
        "browser.easel.copy_image",
        comment: "Easel share menu item.",
    )

    static let easelMissing = NSLocalizedString(
        "browser.easel.missing",
        comment: "Shown on an Easel tab that came through sync without its drawing.",
    )

    static let easelLiveBadge = NSLocalizedString(
        "browser.easel.live_badge",
        comment: "Badge on a capture that updates from its page.",
    )

    static let easelCanvasLabel = NSLocalizedString(
        "browser.easel.canvas_label",
        comment: "Accessibility label of the Easel canvas.",
    )

    static let easelRemoveFromSidebar = NSLocalizedString(
        "browser.easel.remove_from_sidebar",
        comment: "Sidebar row menu item; the Easel stays in the Library.",
    )

    static let easelDeleteMenu = NSLocalizedString(
        "browser.easel.delete_menu",
        comment: "Sidebar row and Library menu item.",
    )

    static let easelDeleteTitle = NSLocalizedString(
        "browser.easel.delete_title",
        comment: "Delete Easel confirmation title.",
    )

    static let easelDeleteMessage = NSLocalizedString(
        "browser.easel.delete_message",
        comment: "Delete Easel confirmation message.",
    )

    static let easelDeleteConfirm = NSLocalizedString(
        "browser.easel.delete_confirm",
        comment: "Delete Easel confirmation button.",
    )

    static let easelOpenMenu = NSLocalizedString(
        "browser.easel.open_menu",
        comment: "Library Easel menu item.",
    )

    static let captureToastNewEasel = NSLocalizedString(
        "browser.capture.toast_new_easel",
        comment: "Tooltip of the capture note's Easel button.",
    )

    static let easelTextLarger = NSLocalizedString(
        "browser.easel.text_larger",
        comment: "Easel text menu button.",
    )

    static let easelTextSmaller = NSLocalizedString(
        "browser.easel.text_smaller",
        comment: "Easel text menu button.",
    )

    static let easelTextFont = NSLocalizedString(
        "browser.easel.text_font",
        comment: "Easel text menu button.",
    )

    static let easelFileName = NSLocalizedString(
        "browser.easel.file_name",
        comment: "Default file name of a saved Easel picture.",
    )

    static func easelEdited(_ date: Date) -> String {
        String(
            format: NSLocalizedString(
                "browser.easel.edited",
                comment: "Library Easel detail with the date it was last edited.",
            ),
            date.formatted(date: .abbreviated, time: .shortened),
        )
    }
}
