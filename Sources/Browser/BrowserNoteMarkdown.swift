// BrowserNoteMarkdown.swift

import AppKit
import Foundation

// MARK: - BrowserNoteBlock

/// What a paragraph of a note is. Every character of a paragraph carries it.
enum BrowserNoteBlock: Hashable {
    case paragraph
    /// Levels 1 to 3.
    case heading(Int)
    case bulleted(level: Int)
    case numbered(level: Int)

    // MARK: Internal

    static let maximumLevel = 5

    var rawValue: String {
        coreNoteBlockRaw(block: core)
    }

    var core: CoreNoteBlock {
        switch self {
        case .paragraph: .paragraph
        case .heading(let level): .heading(level: UInt32(clamping: level))
        case .bulleted(let level): .bulleted(level: UInt32(clamping: level))
        case .numbered(let level): .numbered(level: UInt32(clamping: level))
        }
    }

    var isList: Bool {
        switch self {
        case .bulleted, .numbered: true
        case .heading, .paragraph: false
        }
    }

    var listLevel: Int {
        switch self {
        case .bulleted(let level), .numbered(let level): level
        case .heading, .paragraph: 0
        }
    }

    init(rawValue: String) {
        self.init(coreNoteBlockFromRaw(raw: rawValue))
    }

    init(_ core: CoreNoteBlock) {
        self =
            switch core {
            case .paragraph: .paragraph
            case .heading(let level): .heading(Int(level))
            case .bulleted(let level): .bulleted(level: Int(level))
            case .numbered(let level): .numbered(level: Int(level))
            }
    }

    /// The same kind of list one level in or out.
    func withListLevel(_ level: Int) -> Self {
        let clamped = min(max(level, 0), Self.maximumLevel)
        return switch self {
        case .bulleted: .bulleted(level: clamped)
        case .numbered: .numbered(level: clamped)
        case .heading, .paragraph: self
        }
    }
}

// MARK: - NSAttributedString.Key + Notes

extension NSAttributedString.Key {
    static let browserNoteBlock = NSAttributedString.Key("OpenArcNoteBlock")
    static let browserNoteBold = NSAttributedString.Key("OpenArcNoteBold")
    static let browserNoteItalic = NSAttributedString.Key("OpenArcNoteItalic")
    static let browserNoteImageID = NSAttributedString.Key("OpenArcNoteImageID")
    /// The number an item of a numbered list shows.
    static let browserNoteListNumber = NSAttributedString.Key("OpenArcNoteListNumber")
}

// MARK: - BrowserNoteTextStyle

/// Fonts, spacing and list indents of the note editor.
enum BrowserNoteTextStyle {
    static let bodySize: CGFloat = 15
    static let lineHeightMultiple: CGFloat = 1.25
    static let listIndent: CGFloat = 24
    static let titleSize: CGFloat = 30
    static let maximumImageWidth: CGFloat = 640

    static func baseFont(for block: BrowserNoteBlock) -> NSFont {
        switch block {
        case .heading(1): .systemFont(ofSize: 26, weight: .bold)
        case .heading(2): .systemFont(ofSize: 21, weight: .bold)
        case .heading: .systemFont(ofSize: 17, weight: .semibold)
        case .bulleted, .numbered, .paragraph: .systemFont(ofSize: bodySize)
        }
    }

    static func font(for block: BrowserNoteBlock, bold: Bool, italic: Bool) -> NSFont {
        var font = baseFont(for: block)
        if bold, !font.fontDescriptor.symbolicTraits.contains(.bold) {
            font = NSFontManager.shared.convert(font, toHaveTrait: .boldFontMask)
        }
        if italic {
            font = NSFontManager.shared.convert(font, toHaveTrait: .italicFontMask)
        }
        return font
    }

    static func paragraphStyle(for block: BrowserNoteBlock) -> NSParagraphStyle {
        let style = NSMutableParagraphStyle()
        style.lineHeightMultiple = lineHeightMultiple
        switch block {
        case .heading(let level):
            style.paragraphSpacingBefore = level == 1 ? 14 : 10
            style.paragraphSpacing = 4
        case .bulleted(let level), .numbered(let level):
            let indent = listIndent * CGFloat(level + 1)
            style.firstLineHeadIndent = indent
            style.headIndent = indent
            style.paragraphSpacing = 2
        case .paragraph:
            style.paragraphSpacing = 6
        }
        return style
    }

    /// Font, paragraph style and color for a run with these marks.
    static func attributes(for block: BrowserNoteBlock, bold: Bool = false, italic: Bool = false)
        -> [NSAttributedString.Key: Any]
    {
        var attributes: [NSAttributedString.Key: Any] = [
            .browserNoteBlock: block.rawValue,
            .font: font(for: block, bold: bold, italic: italic),
            .paragraphStyle: paragraphStyle(for: block),
            .foregroundColor: NSColor.textColor,
        ]
        if bold {
            attributes[.browserNoteBold] = true
        }
        if italic {
            attributes[.browserNoteItalic] = true
        }
        return attributes
    }

    /// The marker drawn before a list item.
    static func listMarker(for block: BrowserNoteBlock, number: Int) -> String? {
        coreNoteListMarker(block: block.core, number: Int64(number))
    }
}

// MARK: - BrowserNoteInlineMarkdown

/// Emphasis, links and images inside one line of Markdown. The Rust core
/// (`notes::markdown`) reads and writes the marks; this draws them.
enum BrowserNoteInlineMarkdown {
    // MARK: Internal

    /// The line as rich text: the block's attributes plus the marks.
    /// Images become attachment characters named by `browserNoteImageID`.
    static func attributedString(
        _ line: String,
        block: BrowserNoteBlock = .paragraph,
        image: @escaping (String) -> NSImage? = { _ in nil },
    ) -> NSAttributedString {
        attributedString(runs: coreNoteInlineRuns(line: line), block: block, image: image)
    }

    /// Runs the core read, drawn in a block's style.
    static func attributedString(
        runs: [CoreNoteRun],
        block: BrowserNoteBlock,
        image: (String) -> NSImage?,
    ) -> NSAttributedString {
        let output = NSMutableAttributedString()
        for run in runs {
            if let id = run.imageId {
                let attachment = NSTextAttachment()
                if let picture = image(id) {
                    attachment.image = picture
                    attachment.bounds = BrowserNoteImages.bounds(for: picture.size)
                }
                let attachmentString = NSMutableAttributedString(attachment: attachment)
                let range = NSRange(location: 0, length: attachmentString.length)
                attachmentString.addAttributes(BrowserNoteTextStyle.attributes(for: block), range: range)
                attachmentString.addAttribute(.browserNoteImageID, value: id, range: range)
                output.append(attachmentString)
                continue
            }
            var attributes = BrowserNoteTextStyle.attributes(for: block, bold: run.bold, italic: run.italic)
            if run.underline {
                attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue
            }
            if run.strike {
                attributes[.strikethroughStyle] = NSUnderlineStyle.single.rawValue
            }
            if let link = run.link, let url = URL(string: link) {
                attributes[.link] = url
            }
            output.append(NSAttributedString(string: run.text, attributes: attributes))
        }
        return output
    }

    /// The text of a line without marks, and without images.
    static func plainText(_ line: String) -> String {
        coreNoteInlinePlainText(line: line)
    }

    /// One paragraph's rich text as Markdown, without the paragraph's own prefix.
    static func markdown(from text: NSAttributedString) -> String {
        guard text.length > 0 else { return "" }
        let block = (text.attribute(.browserNoteBlock, at: 0, effectiveRange: nil) as? String)
            .map(BrowserNoteBlock.init(rawValue:)) ?? .paragraph
        let isHeading =
            if case .heading = block {
                true
            } else {
                false
            }
        return coreNoteInlineMarkdown(runs: runs(in: text), heading: isHeading)
    }

    /// The marks of rich text, run by run, as the core reads them.
    static func runs(in text: NSAttributedString) -> [CoreNoteRun] {
        var runs = [CoreNoteRun]()
        let string = text.string as NSString
        text.enumerateAttributes(in: NSRange(location: 0, length: text.length)) { attributes, range, _ in
            runs.append(CoreNoteRun(
                text: string.substring(with: range),
                bold: attributes[.browserNoteBold] as? Bool ?? false,
                italic: attributes[.browserNoteItalic] as? Bool ?? false,
                underline: (attributes[.underlineStyle] as? Int ?? 0) != 0,
                strike: (attributes[.strikethroughStyle] as? Int ?? 0) != 0,
                link: linkString(attributes[.link]),
                imageId: attributes[.browserNoteImageID] as? String,
            ))
        }
        return runs
    }

    // MARK: Private

    private static func linkString(_ value: Any?) -> String? {
        if let url = value as? URL {
            return url.absoluteString
        }
        return value as? String
    }
}

// MARK: - BrowserNoteImages

enum BrowserNoteImages {
    /// An image is shown at its size, narrowed to the column.
    static func bounds(for size: CGSize, maximumWidth: CGFloat = BrowserNoteTextStyle.maximumImageWidth) -> CGRect {
        guard size.width > 0, size.height > 0 else { return .zero }
        let scale = min(1, maximumWidth / size.width)
        return CGRect(x: 0, y: 0, width: floor(size.width * scale), height: floor(size.height * scale))
    }

    /// PNG data for a pasted or dropped image.
    static func pngData(for image: NSImage) -> Data? {
        guard let tiff = image.tiffRepresentation, let rep = NSBitmapImageRep(data: tiff) else { return nil }
        return rep.representation(using: .png, properties: [:])
    }
}

// MARK: - BrowserNoteMarkdown

/// A note's body as rich text and back. One paragraph is one line.
enum BrowserNoteMarkdown {
    // MARK: Internal

    static func attributedString(
        fromMarkdown markdown: String,
        image: @escaping (String) -> NSImage? = { _ in nil },
    ) -> NSAttributedString {
        let result = NSMutableAttributedString()
        let paragraphs = coreNoteBody(markdown: markdown)
        for (index, paragraph) in paragraphs.enumerated() {
            let block = BrowserNoteBlock(paragraph.block)
            result.append(BrowserNoteInlineMarkdown.attributedString(runs: paragraph.runs, block: block, image: image))
            if index < paragraphs.count - 1 {
                result.append(NSAttributedString(string: "\n", attributes: BrowserNoteTextStyle.attributes(for: block)))
            }
        }
        BrowserNoteFormatting.renumberLists(in: result)
        return result
    }

    /// The text as Markdown, one line per paragraph.
    static func markdown(from text: NSAttributedString) -> String {
        var paragraphs = [CoreNoteParagraph]()
        let string = text.string as NSString
        var location = 0
        repeat {
            let range = string.paragraphRange(for: NSRange(location: location, length: 0))
            var content = range
            if content.length > 0, string.character(at: NSMaxRange(content) - 1) == 10 {
                content.length -= 1
            }
            let block = BrowserNoteFormatting.block(in: text, at: range.location)
            paragraphs.append(CoreNoteParagraph(
                block: block.core,
                runs: BrowserNoteInlineMarkdown.runs(in: text.attributedSubstring(from: content)),
            ))
            location = NSMaxRange(range)
        } while location < string.length
        let endsWithLineBreak = string.length > 0 && string.character(at: string.length - 1) == 10
        return coreNoteMarkdown(paragraphs: paragraphs, endsWithLineBreak: endsWithLineBreak)
    }

    /// Text that starts like a numbered item ("1. ") keeps its number as text.
    static func escapingListNumber(_ line: String) -> String {
        coreNoteEscapingListNumber(line: line)
    }

    /// A line's block and the text after its prefix.
    static func parseBlock(_ line: String) -> (BrowserNoteBlock, String) {
        let parsed = coreNoteParseBlock(line: line)
        return (BrowserNoteBlock(parsed.block), parsed.content)
    }
}

// MARK: - BrowserNoteFormatting

/// Edits on a note's rich text that the editor, its menus and its Markdown
/// shortcuts share. Each works on any mutable attributed string, so tests run
/// them without a view.
enum BrowserNoteFormatting {
    // MARK: Internal

    enum InlineMark: CaseIterable {
        case bold
        case italic
        case underline
        case strikethrough
    }

    // MARK: Markdown shortcuts

    /// A change the editor makes after a keystroke: replace a range with
    /// text and put the caret at a location.
    struct ShortcutEdit: Equatable {
        let range: NSRange
        let replacement: NSAttributedString
        let selection: Int
        let block: BrowserNoteBlock?
    }

    static func block(in text: NSAttributedString, at location: Int) -> BrowserNoteBlock {
        guard text.length > 0 else { return .paragraph }
        let index = min(max(location, 0), text.length - 1)
        return (text.attribute(.browserNoteBlock, at: index, effectiveRange: nil) as? String)
            .map(BrowserNoteBlock.init(rawValue:)) ?? .paragraph
    }

    /// Paragraph ranges, newline included, that touch a range.
    static func paragraphRanges(in text: NSAttributedString, touching range: NSRange) -> [NSRange] {
        let string = text.string as NSString
        guard string.length > 0 else { return [NSRange(location: 0, length: 0)] }
        var ranges = [NSRange]()
        var location = min(range.location, string.length)
        let end = min(NSMaxRange(range), string.length)
        repeat {
            let paragraph = string.paragraphRange(for: NSRange(location: min(location, string.length), length: 0))
            ranges.append(paragraph)
            location = NSMaxRange(paragraph)
        } while location < end
        return ranges
    }

    /// Restores fonts and paragraph styles from the marks, paragraph by
    /// paragraph; a paragraph takes the block of its first character.
    static func restyle(_ text: NSMutableAttributedString, in range: NSRange) {
        guard text.length > 0 else { return }
        for paragraph in paragraphRanges(in: text, touching: range) where paragraph.length > 0 {
            let block = block(in: text, at: paragraph.location)
            text.addAttribute(.browserNoteBlock, value: block.rawValue, range: paragraph)
            text.addAttribute(.paragraphStyle, value: BrowserNoteTextStyle.paragraphStyle(for: block), range: paragraph)
            text.enumerateAttributes(in: paragraph) { attributes, run, _ in
                let bold = attributes[.browserNoteBold] as? Bool ?? false
                let italic = attributes[.browserNoteItalic] as? Bool ?? false
                text.addAttribute(
                    .font,
                    value: BrowserNoteTextStyle.font(for: block, bold: bold, italic: italic),
                    range: run,
                )
                if attributes[.foregroundColor] == nil {
                    text.addAttribute(.foregroundColor, value: NSColor.textColor, range: run)
                }
            }
        }
    }

    /// Gives each numbered item its number: items count up within a level and
    /// start over after a paragraph or heading.
    static func renumberLists(in text: NSMutableAttributedString) {
        var counters = [Int](repeating: 0, count: BrowserNoteBlock.maximumLevel + 1)
        for paragraph in paragraphRanges(in: text, touching: NSRange(location: 0, length: text.length))
            where paragraph.length > 0
        {
            let block = block(in: text, at: paragraph.location)
            switch block {
            case .numbered(let level):
                for deeper in (level + 1)..<counters.count {
                    counters[deeper] = 0
                }
                counters[level] += 1
                let current = text.attribute(
                    .browserNoteListNumber,
                    at: paragraph.location,
                    effectiveRange: nil,
                ) as? Int
                if current != counters[level] {
                    text.addAttribute(.browserNoteListNumber, value: counters[level], range: paragraph)
                }
            case .bulleted(let level):
                for deeper in (level + 1)..<counters.count {
                    counters[deeper] = 0
                }
                counters[level] = 0
            case .heading, .paragraph:
                counters = counters.map { _ in 0 }
            }
        }
    }

    /// Makes every paragraph the range touches one kind; choosing the kind the
    /// paragraphs already are turns them back into text.
    static func setBlock(_ block: BrowserNoteBlock, in text: NSMutableAttributedString, range: NSRange) {
        let paragraphs = paragraphRanges(in: text, touching: range)
        let toggledOff = paragraphs.allSatisfy { paragraph in
            sameKind(self.block(in: text, at: paragraph.location), block)
        } && block != .paragraph
        for paragraph in paragraphs where paragraph.length > 0 {
            let current = self.block(in: text, at: paragraph.location)
            let target: BrowserNoteBlock = toggledOff
                ? .paragraph
                : block.isList && current.isList
                    ? block.withListLevel(current.listLevel)
                    : block
            text.addAttribute(.browserNoteBlock, value: target.rawValue, range: paragraph)
        }
        restyle(text, in: range)
        renumberLists(in: text)
    }

    /// Moves list items in or out by one level.
    static func indentList(in text: NSMutableAttributedString, range: NSRange, by offset: Int) -> Bool {
        let paragraphs = paragraphRanges(in: text, touching: range).filter { $0.length > 0 }
        guard !paragraphs.isEmpty,
              paragraphs.allSatisfy({ block(in: text, at: $0.location).isList })
        else { return false }
        for paragraph in paragraphs {
            let current = block(in: text, at: paragraph.location)
            text.addAttribute(
                .browserNoteBlock,
                value: current.withListLevel(current.listLevel + offset).rawValue,
                range: paragraph,
            )
        }
        restyle(text, in: range)
        renumberLists(in: text)
        return true
    }

    /// Whether every character in the range has the mark.
    static func hasMark(_ mark: InlineMark, in text: NSAttributedString, range: NSRange) -> Bool {
        guard range.length > 0 else { return false }
        var all = true
        text.enumerateAttribute(key(for: mark), in: range) { value, _, stop in
            if !isOn(value) {
                all = false
                stop.pointee = true
            }
        }
        return all
    }

    /// Adds the mark to the range, or removes it when the whole range has it.
    static func toggleMark(_ mark: InlineMark, in text: NSMutableAttributedString, range: NSRange) {
        guard range.length > 0 else { return }
        let remove = hasMark(mark, in: text, range: range)
        if remove {
            text.removeAttribute(key(for: mark), range: range)
        } else {
            text.addAttribute(key(for: mark), value: value(for: mark), range: range)
        }
        restyle(text, in: range)
    }

    /// The typing attributes with a mark turned on or off.
    static func toggledTypingAttributes(
        _ attributes: [NSAttributedString.Key: Any],
        mark: InlineMark,
    ) -> [NSAttributedString.Key: Any] {
        var result = attributes
        let key = key(for: mark)
        if isOn(attributes[key]) {
            result.removeValue(forKey: key)
        } else {
            result[key] = value(for: mark)
        }
        let block = (result[.browserNoteBlock] as? String).map(BrowserNoteBlock.init(rawValue:)) ?? .paragraph
        result[.font] = BrowserNoteTextStyle.font(
            for: block,
            bold: isOn(result[.browserNoteBold]),
            italic: isOn(result[.browserNoteItalic]),
        )
        return result
    }

    static func setLink(_ url: URL?, in text: NSMutableAttributedString, range: NSRange) {
        guard range.length > 0 else { return }
        if let url {
            text.addAttribute(.link, value: url, range: range)
        } else {
            text.removeAttribute(.link, range: range)
        }
    }

    /// The block a typed prefix asks for when the user types a space after it
    /// at the start of a paragraph: "#", "##", "###", "-", "*", "1.".
    static func blockShortcut(forPrefix prefix: String, current: BrowserNoteBlock) -> BrowserNoteBlock? {
        coreNoteBlockShortcut(prefix: prefix, current: current.core).map(BrowserNoteBlock.init)
    }

    /// The block a shortcut typed before the caret asks for, if any.
    static func blockShortcutTarget(in text: NSAttributedString, caret: Int) -> BrowserNoteBlock? {
        let string = text.string as NSString
        guard caret > 0, caret <= string.length else { return nil }
        let paragraph = string.paragraphRange(for: NSRange(location: caret - 1, length: 0))
        let typed = string.substring(with: NSRange(location: paragraph.location, length: caret - paragraph.location))
        guard typed.hasSuffix(" ") else { return nil }
        let prefix = String(typed.dropLast())
        guard !prefix.isEmpty, !prefix.contains(" ") else { return nil }
        return blockShortcut(forPrefix: prefix, current: block(in: text, at: paragraph.location))
    }

    /// Applies a block shortcut when the paragraph holding the caret starts with
    /// one and the caret sits right after it. Returns the caret's new location.
    /// An empty last paragraph has no character to hold its block, so the
    /// editor gives it to the typing attributes.
    static func applyBlockShortcut(in text: NSMutableAttributedString, caret: Int) -> Int? {
        guard let target = blockShortcutTarget(in: text, caret: caret) else { return nil }
        let string = text.string as NSString
        let paragraph = string.paragraphRange(for: NSRange(location: caret - 1, length: 0))
        let typed = string.substring(with: NSRange(location: paragraph.location, length: caret - paragraph.location))
        text.replaceCharacters(in: NSRange(location: paragraph.location, length: typed.utf16.count), with: "")
        let updated = (text.string as NSString).paragraphRange(for: NSRange(location: paragraph.location, length: 0))
        if updated.length > 0 {
            text.addAttribute(.browserNoteBlock, value: target.rawValue, range: updated)
            restyle(text, in: updated)
        }
        renumberLists(in: text)
        return paragraph.location
    }

    /// Inline shortcuts, checked after each typed character: `**bold**` and
    /// `*bold*`, `_italic_`, `~~strike~~`, `~strike~` and `-strike-` after a space.
    /// Returns the caret's new location when one applied.
    static func applyInlineShortcut(in text: NSMutableAttributedString, caret: Int) -> Int? {
        let string = text.string as NSString
        guard caret > 1, caret <= string.length else { return nil }
        let paragraph = string.paragraphRange(for: NSRange(location: caret - 1, length: 0))
        let before = string.substring(with: NSRange(location: paragraph.location, length: caret - paragraph.location))
        guard let shortcut = coreNoteInlineShortcut(before: before) else { return nil }
        let mark: InlineMark =
            switch shortcut.mark {
            case .bold: .bold
            case .italic: .italic
            case .strikethrough: .strikethrough
            }
        let openLocation = paragraph.location + Int(shortcut.openLocation)
        let innerRange = NSRange(
            location: openLocation + Int(shortcut.delimiterLength),
            length: Int(shortcut.innerLength),
        )
        let content = NSMutableAttributedString(attributedString: text.attributedSubstring(from: innerRange))
        content.addAttribute(
            key(for: mark),
            value: value(for: mark),
            range: NSRange(location: 0, length: content.length),
        )
        restyle(content, in: NSRange(location: 0, length: content.length))
        if shortcut.trailingSpace {
            var attributes = text.attributes(at: max(caret - 1, 0), effectiveRange: nil)
            attributes.removeValue(forKey: key(for: mark))
            content.append(NSAttributedString(string: " ", attributes: attributes))
        }
        text.replaceCharacters(in: NSRange(location: openLocation, length: caret - openLocation), with: content)
        return openLocation + content.length
    }

    // MARK: Private

    static func sameKind(_ lhs: BrowserNoteBlock, _ rhs: BrowserNoteBlock) -> Bool {
        switch (lhs, rhs) {
        case (.bulleted, .bulleted), (.numbered, .numbered), (.paragraph, .paragraph): true
        case (.heading(let a), .heading(let b)): a == b
        default: false
        }
    }

    private static func key(for mark: InlineMark) -> NSAttributedString.Key {
        switch mark {
        case .bold: .browserNoteBold
        case .italic: .browserNoteItalic
        case .underline: .underlineStyle
        case .strikethrough: .strikethroughStyle
        }
    }

    private static func value(for mark: InlineMark) -> Any {
        switch mark {
        case .bold, .italic: true
        case .strikethrough, .underline: NSUnderlineStyle.single.rawValue
        }
    }

    private static func isOn(_ value: Any?) -> Bool {
        if let bool = value as? Bool {
            return bool
        }
        if let number = value as? Int {
            return number != 0
        }
        return false
    }
}
