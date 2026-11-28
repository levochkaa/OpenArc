// BrowserSQLiteSessionStore+Notes.swift

import Foundation

// MARK: - BrowserSQLiteSessionStore + BrowserNotesPersisting

extension BrowserSQLiteSessionStore: BrowserNotesPersisting {
    func loadNotes() throws -> [BrowserNote] {
        try core.loadNotes().map { note in
            BrowserNote(
                id: note.id,
                title: note.title,
                markdown: note.markdown,
                createdAt: Date(timeIntervalSince1970: note.createdAt),
                updatedAt: Date(timeIntervalSince1970: note.updatedAt),
            )
        }
    }

    func saveNote(_ note: BrowserNote) throws {
        try core.saveNote(note: .init(
            id: note.id, title: note.title, markdown: note.markdown,
            createdAt: note.createdAt.timeIntervalSince1970, updatedAt: note.updatedAt.timeIntervalSince1970,
        ))
    }

    func deleteNote(id: String) throws {
        try core.deleteNote(id: id)
    }

    func loadNoteImage(id: String) throws -> Data? {
        try core.loadNoteImage(id: id)
    }

    func saveNoteImages(_ images: [String: Data], noteID: String) throws {
        try core.saveNoteImages(images: images, noteId: noteID)
    }

    func deleteNoteImages(noteID: String, keeping imageIDs: Set<String>) throws {
        try core.deleteNoteImages(noteId: noteID, keeping: Array(imageIDs))
    }
}
