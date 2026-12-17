// BrowserNotes.swift

import Combine
import Foundation

// MARK: - BrowserNote

/// A rich-text note. Its body is kept as Markdown; images live beside it and
/// the Markdown names them as `note-image:<id>`.
struct BrowserNote: Codable, Equatable, Identifiable {
    // MARK: Internal

    let id: String
    var title: String
    var markdown: String
    var createdAt: Date
    var updatedAt: Date

    /// The title, or "Untitled" for a note without one.
    var displayTitle: String {
        coreNoteDisplayTitle(title: title, untitled: BrowserStrings.noteUntitled)
    }

    /// The body without Markdown marks, for search and previews.
    var plainText: String {
        BrowserNoteMarkdownText.plainText(fromMarkdown: markdown)
    }

    /// No title and no text: closing it deletes it.
    var isEmpty: Bool {
        coreNoteIsEmpty(title: title, markdown: markdown)
    }

    /// Image IDs the body shows, in order.
    var imageIDs: [String] {
        BrowserNoteMarkdownText.imageIDs(inMarkdown: markdown)
    }

    /// What the search index keeps of it.
    var coreText: CoreNoteText {
        CoreNoteText(id: id, title: title, markdown: markdown, updatedAt: updatedAt.timeIntervalSinceReferenceDate)
    }
}

// MARK: - BrowserNoteURL

/// A note opens in a tab at `openarc://notes/<id>`; the sidebar, folders,
/// pinning, Split View and Archive treat it as any other tab.
enum BrowserNoteURL {
    static let host = BrowserInternalURLNormalizer.notesHost
    /// A note's icon in the sidebar, the command bar and menus.
    static let symbolName = "note.text"

    static func urlString(forNoteID noteID: String) -> String {
        coreNoteUrlString(noteId: noteID)
    }

    /// The note a tab address shows, if it is a note address.
    static func noteID(fromURLString urlString: String?) -> String? {
        urlString.flatMap { coreNoteId(url: $0) }
    }

    static func isNoteURLString(_ urlString: String?) -> Bool {
        noteID(fromURLString: urlString) != nil
    }

    /// IDs are UUIDs; a hand-made address with anything else opens no note.
    static func isValidNoteID(_ id: String) -> Bool {
        coreNoteIsValidId(id: id)
    }
}

// MARK: - BrowserNotesPersisting

/// Where a profile's notes are kept. The session database keeps them, so
/// restore points include them.
protocol BrowserNotesPersisting: AnyObject {
    func loadNotes() throws -> [BrowserNote]
    func saveNote(_ note: BrowserNote) throws
    func deleteNote(id: String) throws
    func loadNoteImage(id: String) throws -> Data?
    func saveNoteImages(_ images: [String: Data], noteID: String) throws
    /// Drops the note's images its body no longer shows.
    func deleteNoteImages(noteID: String, keeping imageIDs: Set<String>) throws
}

// MARK: - BrowserInMemoryNotesPersistence

/// Notes for windows without a session database, and for tests.
final class BrowserInMemoryNotesPersistence: BrowserNotesPersisting {
    // MARK: Internal

    private(set) var notes = [String: BrowserNote]()
    private(set) var images = [String: (noteID: String, data: Data)]()

    func loadNotes() -> [BrowserNote] {
        Array(notes.values)
    }

    func saveNote(_ note: BrowserNote) {
        notes[note.id] = note
    }

    func deleteNote(id: String) {
        notes.removeValue(forKey: id)
        images = images.filter { $0.value.noteID != id }
    }

    func loadNoteImage(id: String) -> Data? {
        images[id]?.data
    }

    func saveNoteImages(_ newImages: [String: Data], noteID: String) {
        for (id, data) in newImages {
            images[id] = (noteID, data)
        }
    }

    func deleteNoteImages(noteID: String, keeping imageIDs: Set<String>) {
        images = images.filter { $0.value.noteID != noteID || imageIDs.contains($0.key) }
    }
}

// MARK: - BrowserNotesStore

/// A profile's notes, shared by its windows. Every change is written at once.
@MainActor final class BrowserNotesStore {
    // MARK: Internal

    struct Change: Equatable {
        enum Kind: Equatable {
            case created
            case updated
            case deleted
        }

        let noteID: String
        let kind: Kind
        /// The editor that made the change, which already shows it.
        let origin: ObjectIdentifier?
    }

    let changes = PassthroughSubject<Change, Never>()

    /// How long a note must stay closed before an empty one is deleted. A
    /// tab can leave a window's list for a moment while its page restarts or
    /// moves, so the check waits.
    var emptyNoteGracePeriod: TimeInterval = 1

    // MARK: Private

    private let persistence: BrowserNotesPersisting
    private let dateProvider: () -> Date
    private var notesByID = [String: BrowserNote]()
    private var imageCache = [String: Data?]()
    private var openNoteIDsByOwner = [ObjectIdentifier: Set<String>]()
    /// The notes by their words, in the Rust core.
    private let index = CoreNotesIndex(untitled: BrowserStrings.noteUntitled)

    /// Every note, the latest edited first.
    var notes: [BrowserNote] {
        notesByID.values.sorted { lhs, rhs in
            lhs.updatedAt == rhs.updatedAt ? lhs.id < rhs.id : lhs.updatedAt > rhs.updatedAt
        }
    }

    init(persistence: BrowserNotesPersisting? = nil, dateProvider: @escaping () -> Date = Date.init) {
        self.persistence = persistence ?? BrowserInMemoryNotesPersistence()
        self.dateProvider = dateProvider
        do {
            for note in try self.persistence.loadNotes() {
                notesByID[note.id] = note
                index.set(note: note.coreText)
            }
        } catch {
            NSLog("OpenArc notes: loading failed: \(error)")
        }
    }

    func note(id: String) -> BrowserNote? {
        notesByID[id]
    }

    /// A blank note has no edits to recover. Only add its tab if the initial save succeeded.
    func createEmptyNoteForTab() throws -> BrowserNote {
        let now = dateProvider()
        let note = BrowserNote(id: UUID().uuidString, title: "", markdown: "", createdAt: now, updatedAt: now)
        try persistence.saveNote(note)
        return registerNewNote(note)
    }

    @discardableResult func createNote(title: String = "", markdown: String = "", images: [String: Data] = [:])
        -> BrowserNote
    {
        let now = dateProvider()
        let note = BrowserNote(
            id: UUID().uuidString,
            title: title,
            markdown: markdown,
            createdAt: now,
            updatedAt: now,
        )
        write(note, images: images)
        return registerNewNote(note)
    }

    /// Saves an edit; nil leaves that part as it is. An unchanged note is not written.
    func update(
        id: String,
        title: String? = nil,
        markdown: String? = nil,
        images: [String: Data] = [:],
        origin: AnyObject? = nil,
    ) {
        guard var note = notesByID[id] else { return }
        let newTitle = title ?? note.title
        let newMarkdown = markdown ?? note.markdown
        guard newTitle != note.title || newMarkdown != note.markdown || !images.isEmpty else { return }
        note.title = newTitle
        note.markdown = newMarkdown
        note.updatedAt = max(dateProvider(), note.updatedAt)
        notesByID[id] = note
        index.set(note: note.coreText)
        write(note, images: images)
        changes.send(Change(noteID: id, kind: .updated, origin: origin.map(ObjectIdentifier.init)))
    }

    /// Drops images the note no longer shows; its editor calls this when it
    /// closes, so Undo can bring an image back while it is open.
    func removeUnusedImages(noteID: String) {
        guard let note = notesByID[noteID] else { return }
        do {
            try persistence.deleteNoteImages(noteID: noteID, keeping: Set(note.imageIDs))
        } catch {
            NSLog("OpenArc notes: removing images failed: \(error)")
        }
    }

    func delete(id: String) {
        guard let note = notesByID.removeValue(forKey: id) else { return }
        index.remove(id: id)
        for imageID in note.imageIDs {
            imageCache.removeValue(forKey: imageID)
        }
        do {
            try persistence.deleteNote(id: id)
        } catch {
            NSLog("OpenArc notes: deleting failed: \(error)")
        }
        changes.send(Change(noteID: id, kind: .deleted, origin: nil))
    }

    /// The notes a window shows in its tabs. A note that stays closed and
    /// empty everywhere is deleted.
    func setOpenNoteIDs(_ ids: Set<String>, owner: AnyObject) {
        let key = ObjectIdentifier(owner)
        let previous = openNoteIDsByOwner[key] ?? []
        guard previous != ids else { return }
        openNoteIDsByOwner[key] = ids.isEmpty ? nil : ids
        let closed = previous.subtracting(ids).filter { notesByID[$0]?.isEmpty == true }
        guard !closed.isEmpty else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + emptyNoteGracePeriod) { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                for id in closed where !self.isOpen(noteID: id) && self.note(id: id)?.isEmpty == true {
                    self.delete(id: id)
                }
            }
        }
    }

    func isOpen(noteID: String) -> Bool {
        openNoteIDsByOwner.values.contains { $0.contains(noteID) }
    }

    func imageData(id: String) -> Data? {
        if let cached = imageCache[id] {
            return cached
        }
        let data = try? persistence.loadNoteImage(id: id)
        imageCache[id] = data
        return data
    }

    /// Notes whose title or text contain every word of the query; title
    /// matches first, then the latest edited.
    func search(_ query: String, limit: Int = 20) -> [BrowserNote] {
        index.search(query: query, limit: UInt32(clamping: max(limit, 0))).compactMap { notesByID[$0] }
    }

    /// A line of the note's text around the first match, for a result's detail.
    func snippet(for note: BrowserNote, matching query: String, length: Int = 80) -> String? {
        coreNoteSnippet(markdown: note.markdown, query: query, length: UInt32(clamping: max(length, 0)))
    }

    private func registerNewNote(_ note: BrowserNote) -> BrowserNote {
        notesByID[note.id] = note
        index.set(note: note.coreText)
        changes.send(Change(noteID: note.id, kind: .created, origin: nil))
        return note
    }

    private func write(_ note: BrowserNote, images: [String: Data]) {
        for (id, data) in images {
            imageCache[id] = data
        }
        do {
            try persistence.saveNote(note)
            if !images.isEmpty {
                try persistence.saveNoteImages(images, noteID: note.id)
            }
        } catch {
            NSLog("OpenArc notes: saving failed: \(error)")
        }
    }
}

// MARK: - BrowserNoteMarkdownText

/// Reads the Markdown a note keeps without building rich text.
enum BrowserNoteMarkdownText {
    static let imageScheme = "note-image"

    static func imageIDs(inMarkdown markdown: String) -> [String] {
        coreNoteImageIds(markdown: markdown)
    }

    /// The text a reader sees: no heading, list or emphasis marks, link text
    /// without its address, no images.
    static func plainText(fromMarkdown markdown: String) -> String {
        coreNotePlainText(markdown: markdown)
    }
}

// MARK: - BrowserStrings + Notes

extension BrowserStrings {
    static var noteUntitled: String { BrowserAppLanguage.localized(
        "browser.notes.untitled",
        comment: "Title of a note the user has not named.",
    ) }
    static var noteTitlePlaceholder: String { BrowserAppLanguage.localized(
        "browser.notes.title_placeholder",
        comment: "Placeholder of a note's title field.",
    ) }
    static var noteBodyPlaceholder: String { BrowserAppLanguage.localized(
        "browser.notes.body_placeholder",
        comment: "Placeholder of an empty note's text.",
    ) }
    static var menuNewNote: String { BrowserAppLanguage.localized(
        "browser.menu.new_note",
        comment: "Menu, command and sidebar plus menu: create a note in a new tab.",
    ) }
    static var menuNewNoteInSplitView: String { BrowserAppLanguage.localized(
        "browser.menu.new_note_in_split",
        comment: "Menu and command: create a note beside the page on screen.",
    ) }
    static var menuExportNotes: String { BrowserAppLanguage.localized(
        "browser.menu.export_notes",
        comment: "Menu and command: save every note as Markdown files in a folder.",
    ) }
    static var menuImportNotes: String { BrowserAppLanguage.localized(
        "browser.menu.import_notes",
        comment: "Menu and command: add notes from Markdown, text, HTML or zip files.",
    ) }
    static var notesExportPanelPrompt: String { BrowserAppLanguage.localized(
        "browser.notes.export_prompt",
        comment: "Button of the folder panel of Export Notes.",
    ) }
    static var notesExportPanelMessage: String { BrowserAppLanguage.localized(
        "browser.notes.export_message",
        comment: "Message of the folder panel of Export Notes.",
    ) }
    static var notesImportPanelMessage: String { BrowserAppLanguage.localized(
        "browser.notes.import_message",
        comment: "Message of the open panel of Import Notes.",
    ) }
    static var notesImportPanelPrompt: String { BrowserAppLanguage.localized(
        "browser.notes.import_prompt",
        comment: "Button of the open panel of Import Notes.",
    ) }
    static var notesNothingToImport: String { BrowserAppLanguage.localized(
        "browser.notes.nothing_to_import",
        comment: "Alert after Import Notes found nothing.",
    ) }
    static var notesTransferFailed: String { BrowserAppLanguage.localized(
        "browser.notes.transfer_failed",
        comment: "Alert title when Export or Import Notes fails.",
    ) }
    static var noteDeleteMenu: String { BrowserAppLanguage.localized(
        "browser.notes.delete",
        comment: "Note menu: delete the note for good.",
    ) }
    static var noteDeleteConfirmTitle: String { BrowserAppLanguage.localized(
        "browser.notes.delete_confirm_title",
        comment: "Alert title before deleting a note; the argument is its title.",
    ) }
    static var noteDeleteConfirmMessage: String { BrowserAppLanguage.localized(
        "browser.notes.delete_confirm_message",
        comment: "Alert message before deleting a note.",
    ) }
    static var noteDeleteButton: String { BrowserAppLanguage.localized(
        "browser.notes.delete_button",
        comment: "Alert button: delete the note.",
    ) }
    static var noteCancelButton: String { BrowserAppLanguage.localized(
        "browser.notes.cancel_button",
        comment: "Alert button: keep the note.",
    ) }
    static var noteCopyMarkdown: String { BrowserAppLanguage.localized(
        "browser.notes.copy_markdown",
        comment: "Note menu: copy the whole note as Markdown.",
    ) }
    static var noteExportMarkdown: String { BrowserAppLanguage.localized(
        "browser.notes.export_markdown",
        comment: "Note menu: save this note as a Markdown file.",
    ) }
    static var noteMenuButton: String { BrowserAppLanguage.localized(
        "browser.notes.menu_button",
        comment: "Accessibility label of the note's menu button.",
    ) }
    static var noteFormatText: String { BrowserAppLanguage.localized(
        "browser.notes.format.text",
        comment: "Format bar: plain paragraph.",
    ) }
    static var noteFormatHeading1: String { BrowserAppLanguage.localized(
        "browser.notes.format.heading1",
        comment: "Format bar: large heading.",
    ) }
    static var noteFormatHeading2: String { BrowserAppLanguage.localized(
        "browser.notes.format.heading2",
        comment: "Format bar: medium heading.",
    ) }
    static var noteFormatHeading3: String { BrowserAppLanguage.localized(
        "browser.notes.format.heading3",
        comment: "Format bar: small heading.",
    ) }
    static var noteFormatBold: String { BrowserAppLanguage.localized(
        "browser.notes.format.bold",
        comment: "Format bar button.",
    ) }
    static var noteFormatItalic: String { BrowserAppLanguage.localized(
        "browser.notes.format.italic",
        comment: "Format bar button.",
    ) }
    static var noteFormatUnderline: String { BrowserAppLanguage.localized(
        "browser.notes.format.underline",
        comment: "Format bar button.",
    ) }
    static var noteFormatStrikethrough: String { BrowserAppLanguage.localized(
        "browser.notes.format.strikethrough",
        comment: "Format bar button.",
    ) }
    static var noteFormatBulletedList: String { BrowserAppLanguage.localized(
        "browser.notes.format.bulleted_list",
        comment: "Format bar button.",
    ) }
    static var noteFormatNumberedList: String { BrowserAppLanguage.localized(
        "browser.notes.format.numbered_list",
        comment: "Format bar button.",
    ) }
    static var noteFormatLink: String { BrowserAppLanguage.localized(
        "browser.notes.format.link",
        comment: "Format bar button: add or edit a link.",
    ) }
    static var noteLinkPrompt: String { BrowserAppLanguage.localized(
        "browser.notes.link_prompt",
        comment: "Title of the panel that asks for a link's address.",
    ) }
    static var noteLinkApply: String { BrowserAppLanguage.localized(
        "browser.notes.link_apply",
        comment: "Button that adds the typed link.",
    ) }
    static var noteLinkRemove: String { BrowserAppLanguage.localized(
        "browser.notes.link_remove",
        comment: "Button that removes the selection's link.",
    ) }
    static var noteMissingTitle: String { BrowserAppLanguage.localized(
        "browser.notes.missing_title",
        comment: "Shown in place of a note kept on another computer or deleted.",
    ) }
    static var noteMissingMessage: String { BrowserAppLanguage.localized(
        "browser.notes.missing_message",
        comment: "Detail under the missing note title.",
    ) }
    static func notesExported(_ count: Int) -> String {
        count == 1
            ? BrowserAppLanguage.localized(
                "browser.notes.exported_one",
                comment: "Alert after Export Notes with one note.",
            )
            : String(
                format: BrowserAppLanguage.localized(
                    "browser.notes.exported",
                    comment: "Alert after Export Notes; the argument is the number of notes.",
                ),
                count,
            )
    }

    static func notesImported(_ count: Int) -> String {
        count == 1
            ? BrowserAppLanguage.localized(
                "browser.notes.imported_one",
                comment: "Alert after Import Notes with one note.",
            )
            : String(
                format: BrowserAppLanguage.localized(
                    "browser.notes.imported",
                    comment: "Alert after Import Notes; the argument is the number of notes.",
                ),
                count,
            )
    }
}
