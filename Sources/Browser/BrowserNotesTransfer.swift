// BrowserNotesTransfer.swift

import AppKit
import Foundation

// MARK: - BrowserNotesExport

/// Export Notes: one Markdown file per note in a folder the user picks; the
/// title is the first line, as a heading, and images go to `attachments/`.
enum BrowserNotesExport {
    // MARK: Internal

    static let attachmentsFolder = "attachments"

    /// Writes the notes and returns the files written.
    @discardableResult static func export(
        _ notes: [BrowserNote],
        imageData: (String) -> Data?,
        to directory: URL,
        fileManager: FileManager = .default,
    ) throws -> [URL] {
        try fileManager.createDirectory(at: directory, withIntermediateDirectories: true)
        let names = coreNotesExportFileNames(
            titles: notes.map(\.title),
            existing: (try? fileManager.contentsOfDirectory(atPath: directory.path)) ?? [],
            untitled: BrowserStrings.noteUntitled,
        )
        var written = [URL]()
        for (note, name) in zip(notes, names) {
            let file = directory.appendingPathComponent(name)
            var images = [CoreNoteExportImage]()
            for imageID in note.imageIDs {
                guard let data = imageData(imageID) else { continue }
                let folder = directory.appendingPathComponent(attachmentsFolder, isDirectory: true)
                try fileManager.createDirectory(at: folder, withIntermediateDirectories: true)
                let fileName = "\(imageID).\(coreNotesExportImageExtension(head: data.prefix(4)))"
                try data.write(to: folder.appendingPathComponent(fileName), options: .atomic)
                images.append(CoreNoteExportImage(id: imageID, fileName: fileName))
            }
            let body = coreNotesExportBody(markdown: note.markdown, images: images)
            try document(title: note.displayTitle, body: body).write(to: file, atomically: true, encoding: .utf8)
            try? fileManager.setAttributes(
                [.creationDate: note.createdAt, .modificationDate: note.updatedAt],
                ofItemAtPath: file.path,
            )
            written.append(file)
        }
        return written
    }

    static func document(title: String, body: String) -> String {
        coreNotesExportDocument(title: title, body: body)
    }

    /// A file name from a title: no path separators or leading dots, at most 100 characters.
    static func fileName(for title: String) -> String {
        coreNotesExportFileName(title: title, untitled: BrowserStrings.noteUntitled)
    }
}

// MARK: - BrowserNotesImport

/// Import Notes: Markdown, text and HTML files, folders of them, and zip
/// archives such as another browser's notes export.
enum BrowserNotesImport {
    // MARK: Internal

    struct ImportedNote: Equatable {
        var title: String
        var markdown: String
        var images = [String: Data]()
        var createdAt: Date?
        var updatedAt: Date?
    }

    static let fileExtensions: Set = ["md", "markdown", "txt", "text", "html", "htm"]

    /// Reads every note in these files, folders and archives.
    @MainActor static func notes(from urls: [URL], fileManager: FileManager = .default) throws -> [ImportedNote] {
        var result = [ImportedNote]()
        for url in urls {
            let isDirectory = (try? url.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) ?? false
            if isDirectory {
                result += try notes(inDirectory: url, fileManager: fileManager)
            } else if url.pathExtension.lowercased() == "zip" {
                let unpacked = fileManager.temporaryDirectory
                    .appendingPathComponent("OpenArc-Notes-\(UUID().uuidString)", isDirectory: true)
                defer { try? fileManager.removeItem(at: unpacked) }
                try unzip(url, to: unpacked)
                result += try notes(inDirectory: unpacked, fileManager: fileManager)
            } else if fileExtensions.contains(url.pathExtension.lowercased()), let note = try note(fromFile: url) {
                result.append(note)
            }
        }
        return result
    }

    /// A Markdown note: the first line's heading is its title, else the file's name.
    static func note(fromMarkdown text: String, fallbackTitle: String, baseURL: URL? = nil) -> ImportedNote {
        let imported = coreNotesImportMarkdown(text: text, fallbackTitle: fallbackTitle)
        var markdown = imported.markdown
        var images = [String: Data]()
        if let baseURL {
            (markdown, images) = embeddingLocalImages(in: markdown, baseURL: baseURL)
        }
        return ImportedNote(title: imported.title, markdown: markdown, images: images)
    }

    /// An HTML note: its `<title>` or first heading names it.
    @MainActor static func note(fromHTML data: Data, fallbackTitle: String) -> ImportedNote? {
        guard let html = try? NSAttributedString(
            data: data,
            options: [
                .documentType: NSAttributedString.DocumentType.html,
                .characterEncoding: String.Encoding.utf8
                    .rawValue,
            ],
            documentAttributes: nil,
        ) else { return nil }
        let rich = noteText(fromHTMLText: html)
        var images = [String: Data]()
        let body = NSMutableAttributedString(attributedString: rich)
        // Embedded pictures become the note's images.
        body.enumerateAttribute(.attachment, in: NSRange(location: 0, length: body.length)) { value, range, _ in
            guard let attachment = value as? NSTextAttachment else { return }
            let data = attachment.fileWrapper?.regularFileContents
                ?? attachment.image.flatMap(BrowserNoteImages.pngData(for:))
            guard let data else { return }
            let id = UUID().uuidString
            images[id] = data
            body.addAttribute(.browserNoteImageID, value: id, range: range)
        }
        let note = coreNotesImportHtml(
            title: coreNotesHtmlTitle(data: data),
            markdown: BrowserNoteMarkdown.markdown(from: body),
            fallbackTitle: fallbackTitle,
        )
        return ImportedNote(title: note.title, markdown: note.markdown, images: images)
    }

    /// Rich text from elsewhere in the note's terms: bold, italic, underline,
    /// strikethrough and links stay; large bold text becomes headings and
    /// list paragraphs become list items.
    static func noteText(fromHTMLText text: NSAttributedString) -> NSAttributedString {
        let source = text.string as NSString
        let result = NSMutableAttributedString()
        var location = 0
        while location < source.length {
            let paragraph = source.paragraphRange(for: NSRange(location: location, length: 0))
            location = NSMaxRange(paragraph)
            var content = paragraph
            while content.length > 0, [10, 13, 0x2029].contains(source.character(at: NSMaxRange(content) - 1)) {
                content.length -= 1
            }
            let style = text.attribute(
                .paragraphStyle,
                at: paragraph.location,
                effectiveRange: nil,
            ) as? NSParagraphStyle
            var block = BrowserNoteBlock.paragraph
            if let lists = style?.textLists, let list = lists.last {
                let level = min(lists.count - 1, BrowserNoteBlock.maximumLevel)
                block = list.isOrdered ? .numbered(level: level) : .bulleted(level: level)
                // Drop the marker the HTML reader put in the text ("\t•\t", "\t1.\t").
                let marker = source.substring(with: content)
                if marker.hasPrefix("\t"), let tab = marker.dropFirst().firstIndex(of: "\t") {
                    let markerLength = marker[...tab].utf16.count
                    content.location += markerLength
                    content.length -= markerLength
                }
            } else if content.length > 0, let font = text.attribute(.font, at: content.location, effectiveRange: nil)
                as? NSFont, font.fontDescriptor.symbolicTraits.contains(.bold)
            {
                block = font.pointSize >= 22
                    ? .heading(1)
                    : font.pointSize >= 17
                        ? .heading(2)
                        : font
                            .pointSize >= 14.5 ? .heading(3) : .paragraph
            }
            let line = NSMutableAttributedString()
            text.enumerateAttributes(in: content) { attributes, range, _ in
                var mapped = BrowserNoteTextStyle.attributes(for: block)
                if let font = attributes[.font] as? NSFont {
                    let traits = font.fontDescriptor.symbolicTraits
                    if traits.contains(.bold), block == .paragraph || block.isList {
                        mapped[.browserNoteBold] = true
                    }
                    if traits.contains(.italic) {
                        mapped[.browserNoteItalic] = true
                    }
                }
                for key in [NSAttributedString.Key.underlineStyle, .strikethroughStyle, .link, .attachment] {
                    if let value = attributes[key] {
                        mapped[key] = value
                    }
                }
                // A link's underline is the link's, not the text's.
                if attributes[.link] != nil {
                    mapped.removeValue(forKey: .underlineStyle)
                }
                line.append(NSAttributedString(string: source.substring(with: range), attributes: mapped))
            }
            BrowserNoteFormatting.restyle(line, in: NSRange(location: 0, length: line.length))
            result.append(line)
            if location < source.length {
                result.append(NSAttributedString(string: "\n", attributes: BrowserNoteTextStyle.attributes(for: block)))
            }
        }
        return result
    }

    // MARK: Private

    @MainActor private static func notes(inDirectory directory: URL, fileManager: FileManager) throws
        -> [ImportedNote]
    {
        guard let enumerator = fileManager.enumerator(
            at: directory,
            includingPropertiesForKeys: [.isRegularFileKey],
            options: [.skipsHiddenFiles],
        ) else { return [] }
        var files = [URL]()
        for case let file as URL in enumerator where fileExtensions.contains(file.pathExtension.lowercased()) {
            files.append(file)
        }
        return try files.sorted { $0.path.localizedStandardCompare($1.path) == .orderedAscending }
            .compactMap { try note(fromFile: $0) }
    }

    @MainActor private static func note(fromFile file: URL) throws -> ImportedNote? {
        let data = try Data(contentsOf: file)
        let name = file.deletingPathExtension().lastPathComponent
        let values = try? file.resourceValues(forKeys: [.creationDateKey, .contentModificationDateKey])
        var note: ImportedNote?
        switch file.pathExtension.lowercased() {
        case "htm", "html":
            note = Self.note(fromHTML: data, fallbackTitle: name)
        default:
            guard let text = String(data: data, encoding: .utf8) ?? String(data: data, encoding: .isoLatin1)
            else { return nil }
            note = Self.note(fromMarkdown: text, fallbackTitle: name, baseURL: file.deletingLastPathComponent())
        }
        note?.createdAt = values?.creationDate
        note?.updatedAt = values?.contentModificationDate
        return note
    }

    /// Pictures next to a Markdown file become the note's own.
    private static func embeddingLocalImages(in markdown: String, baseURL: URL) -> (String, [String: Data]) {
        var result = markdown as NSString
        var images = [String: Data]()
        for reference in coreNotesLocalImageReferences(markdown: markdown).reversed() {
            let decoded = reference.path.removingPercentEncoding ?? reference.path
            let file = baseURL.appendingPathComponent(decoded).standardizedFileURL
            guard file.path.hasPrefix(baseURL.standardizedFileURL.path), let data = try? Data(contentsOf: file),
                  NSImage(data: data) != nil
            else { continue }
            let id = UUID().uuidString
            images[id] = data
            let range = NSRange(location: Int(reference.location), length: Int(reference.length))
            result = result.replacingCharacters(
                in: range,
                with: "![](\(BrowserNoteMarkdownText.imageScheme):\(id))",
            ) as NSString
        }
        return (result as String, images)
    }

    private static func unzip(_ archive: URL, to directory: URL) throws {
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let process = Process()
        process.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
        process.arguments = ["-x", "-k", archive.path, directory.path]
        try process.run()
        process.waitUntilExit()
        guard process.terminationStatus == 0 else {
            throw CocoaError(.fileReadCorruptFile, userInfo: [NSFilePathErrorKey: archive.path])
        }
    }
}

// MARK: - BrowserNotesStore + Transfer

extension BrowserNotesStore {
    /// Adds imported notes and returns how many there were.
    @discardableResult func add(_ imported: [BrowserNotesImport.ImportedNote]) -> Int {
        for note in imported {
            createNote(title: note.title, markdown: note.markdown, images: note.images)
        }
        return imported.count
    }
}
