// BrowserEaselsTests.swift

import AppKit
import Foundation
import Testing
import WebKit

// MARK: - BrowserEaselModelTests

@MainActor struct BrowserEaselModelTests {
    @Test func easelAddressesNameTheirEasel() {
        let urlString = BrowserEaselURL.urlString(forEaselID: "A1B2-C3")
        #expect(urlString == "openarc://easel/A1B2-C3")
        #expect(BrowserEaselURL.easelID(from: urlString) == "A1B2-C3")
        #expect(BrowserEaselURL.easelID(from: "OPENARC://EASEL/abc") == "abc")
        #expect(BrowserEaselURL.easelID(from: "openarc://easel/") == nil)
        #expect(BrowserEaselURL.easelID(from: "openarc://easel/a/b") == nil)
        #expect(BrowserEaselURL.easelID(from: "openarc://easel/..%2F") == nil)
        #expect(BrowserEaselURL.easelID(from: "https://easel/abc") == nil)
        #expect(BrowserEaselURL.easelID(from: "openarc://settings/") == nil)
    }

    @Test func theEngineServesEaselPagesItselfRatherThanChromium() {
        #expect(BrowserInternalURLNormalizer.canonicalURLString(for: "openarc://easel/abc") == nil)
        #expect(BrowserInternalURLNormalizer.chromiumURLString(forCanonicalURLString: "openarc://easel/abc") == nil)
        #expect(BrowserInternalURLNormalizer.host(for: "openarc://easel/abc") == nil)
        #expect(BrowserInternalURLNormalizer.chromiumURLString(forCanonicalURLString: "openarc://history") != nil)
    }

    @Test func aNewEaselHoldsItsTitleAtTheTop() {
        let document = BrowserEaselDocument.new(id: "e", title: "Trip")
        #expect(document.objects.count == 1)
        #expect(document.title == "Trip")
        #expect(document.titleObject?.frame == BrowserEaselDocument.titleFrame)
        #expect(document.titleObject?.content.text?.style == .h2)
        #expect(BrowserEaselDocument.new(id: "f", title: "  ").title == BrowserStrings.easelUntitled)
    }

    @Test func paletteColorsSwapBlackAndWhiteInTheDark() {
        #expect(BrowserEaselColor.lightGreen.rgb(palette: .vibrant, isDark: false) == 0x34E895)
        #expect(BrowserEaselColor.lightGreen.rgb(palette: .chill, isDark: false) == 0xD0D87F)
        #expect(BrowserEaselColor.black.rgb(palette: .vibrant, isDark: true) == 0xFFFFFF)
        #expect(BrowserEaselColor.white.rgb(palette: .chill, isDark: true) == 0x000000)
        #expect(BrowserEaselColor.pickerRows.flatMap(\.self).count == BrowserEaselColor.allCases.count)
    }

    @Test func textStylesStepBetweenUltraAndBody() {
        #expect(BrowserEaselTextStyle.body.larger == .h2)
        #expect(BrowserEaselTextStyle.ultra.larger == nil)
        #expect(BrowserEaselTextStyle.body.smaller == nil)
        #expect(BrowserEaselFont.mono.next == .clean)
        #expect(BrowserEaselFont.clean.metrics(for: .h2).size == 24)
        #expect(BrowserEaselFont.fancy.metrics(for: .h1).size == 48)
    }

    @Test func documentsRoundTripThroughJSON() throws {
        var document = BrowserEaselDocument.new(id: "doc", title: "Board")
        document.objects.append(BrowserEaselObject(
            id: "arrow",
            frame: CGRect(x: 10, y: 20, width: 30, height: 40),
            content: .shape(BrowserEaselShape(
                kind: .arrow,
                color: .purple,
                arrowStart: CGPoint(x: 1, y: 0),
                arrowEnd: CGPoint(x: 0, y: 1),
            )),
        ))
        document.objects.append(BrowserEaselObject(
            id: "capture",
            frame: CGRect(x: 0, y: 100, width: 300, height: 200),
            content: .capture(BrowserEaselCapture(
                fileName: "a.png",
                urlString: "https://example.com",
                title: "Example",
                region: CGRect(x: 0.1, y: 0.2, width: 0.3, height: 0.4),
                isLive: true,
                capturedAt: Date(timeIntervalSince1970: 100),
            )),
        ))
        let data = try JSONEncoder().encode(document)
        #expect(try JSONDecoder().decode(BrowserEaselDocument.self, from: data) == document)
        #expect(document.fileNames == ["a.png"])
        #expect(document.contentBottom == 300)
    }
}

// MARK: - BrowserEaselStoreTests

@MainActor struct BrowserEaselStoreTests {
    static func png(color: NSColor = .systemRed, size: CGSize = CGSize(width: 40, height: 20)) -> Data? {
        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(size.width),
            pixelsHigh: Int(size.height),
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0,
        )
        guard let rep, let context = NSGraphicsContext(bitmapImageRep: rep) else { return nil }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = context
        color.setFill()
        CGRect(origin: .zero, size: size).fill()
        NSGraphicsContext.restoreGraphicsState()
        return rep.representation(using: .png, properties: [:])
    }

    @Test func savedEaselsLoadAgainNewestFirstAndDeleteWithTheirPictures() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("easels-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = BrowserEaselStore(directory: directory)
        let older = BrowserEaselDocument.new(id: "older", title: "Older", now: Date(timeIntervalSince1970: 10))
        var newer = BrowserEaselDocument.new(id: "newer", title: "Newer", now: Date(timeIntervalSince1970: 20))
        let png = try #require(Self.png())
        let name = store.addImage(png, toEaselID: "newer")
        newer.objects.append(BrowserEaselObject(
            frame: CGRect(x: 0, y: 0, width: 10, height: 10),
            content: .image(BrowserEaselImage(fileName: name)),
        ))
        final class Notified: @unchecked Sendable { var ids = [String]() }
        let notified = Notified()
        let observer = NotificationCenter.default.addObserver(
            forName: BrowserEaselStore.didChangeNotification,
            object: store,
            queue: nil,
        ) { notified.ids.append($0.userInfo?["id"] as? String ?? "") }
        defer { NotificationCenter.default.removeObserver(observer) }
        store.save(older)
        store.save(newer)
        store.save(newer)
        #expect(notified.ids == ["older", "newer"], "Saving the same document again changes nothing")

        let reloaded = BrowserEaselStore(directory: directory)
        #expect(reloaded.allDocuments.map(\.id) == ["newer", "older"])
        #expect(reloaded.document(id: "newer") == newer)
        #expect(reloaded.image(named: name, easelID: "newer") != nil)
        #expect(FileManager.default.fileExists(atPath: directory.appendingPathComponent("newer/easel.json").path))

        reloaded.delete(id: "newer")
        #expect(reloaded.document(id: "newer") == nil)
        #expect(!FileManager.default.fileExists(atPath: directory.appendingPathComponent("newer").path))
        #expect(BrowserEaselStore(directory: directory).allDocuments.map(\.id) == ["older"])
    }

    @Test func missingAndInvalidPictureNamesNeverReachTheStore() throws {
        let store = BrowserEaselStore(directory: nil)
        let data = try #require(Self.png())
        for name in ["", ".", "..", "../other.png", #"..\other.png"#] {
            store.writeImage(data, named: name, easelID: "a")
            #expect(store.imageData(named: name, easelID: "a") == nil)
            #expect(store.image(named: name, easelID: "a") == nil)
        }
    }

    @Test func aStoreWithoutAFolderKeepsEverythingInMemory() throws {
        let store = BrowserEaselStore(directory: nil)
        store.save(.new(id: "a", title: "A"))
        #expect(store.document(id: "a")?.title == "A")
        let name = try store.addImage(#require(Self.png()), toEaselID: "a")
        #expect(store.imageData(named: name, easelID: "a") != nil)
    }
}

// MARK: - BrowserEaselEditorTests

@MainActor struct BrowserEaselEditorTests {
    @Test func shapesTakeTheDraggedRectangleOrTheDefaultSizeOnAClick() {
        let editor = makeEditor()
        let dragged = editor.insertShape(.rectangle, from: CGPoint(x: 300, y: 200), to: CGPoint(x: 100, y: 120))
        #expect(editor.document.object(dragged)?.frame == CGRect(x: 100, y: 120, width: 200, height: 80))
        #expect(editor.document.object(dragged)?.content.shape?.color == .lightGreen)
        #expect(editor.selectedObjectID == dragged)

        let clicked = editor.insertShape(.circle, from: CGPoint(x: 500, y: 500), to: CGPoint(x: 501, y: 500))
        #expect(editor.document.object(clicked)?.frame == CGRect(x: 425, y: 425, width: 150, height: 150))
        #expect(editor.document.object(clicked)?.content.shape?.color == .red)

        let square = editor.insertShape(
            .rectangle,
            from: CGPoint(x: 0, y: 0),
            to: CGPoint(x: 50, y: 20),
            keepsSquare: true,
        )
        #expect(editor.document.object(square)?.frame.size == CGSize(width: 50, height: 50))
        #expect(editor.document.modifiedAt == Date(timeIntervalSince1970: 50))
    }

    @Test func arrowsKeepTheirDirection() throws {
        let editor = makeEditor()
        let id = editor.insertShape(.arrow, from: CGPoint(x: 400, y: 100), to: CGPoint(x: 100, y: 300))
        let shape = try #require(editor.document.object(id)?.content.shape)
        #expect(shape.arrowStart == CGPoint(x: 1, y: 0))
        #expect(shape.arrowEnd == CGPoint(x: 0, y: 1))

        let object = try #require(editor.document.object(id))
        let (frame, moved) = BrowserEaselEditor.movedArrow(
            frame: object.frame,
            shape: shape,
            handle: .arrowEnd,
            to: CGPoint(x: 600, y: 100),
        )
        #expect(frame == CGRect(x: 400, y: 99.5, width: 200, height: 1))
        #expect(moved.arrowStart.x == 0 && moved.arrowEnd.x == 1)

        #expect(BrowserEaselEditor.hitObject(at: CGPoint(x: 250, y: 200), in: editor.document, tolerance: 4) == id)
        #expect(BrowserEaselEditor.hitObject(at: CGPoint(x: 120, y: 120), in: editor.document, tolerance: 4) == nil)
    }

    @Test func penStrokesKeepTheirPointsWithinTheirFrame() throws {
        let editor = makeEditor()
        #expect(editor.insertDrawing([CGPoint(x: 1, y: 1)]) == nil)
        let id = try #require(editor.insertDrawing([
            CGPoint(x: 100, y: 100),
            CGPoint(x: 200, y: 150),
            CGPoint(x: 300, y: 100),
        ]))
        let object = try #require(editor.document.object(id))
        #expect(object.frame == CGRect(x: 100, y: 100, width: 200, height: 50))
        #expect(object.content.shape?.points == [CGPoint(x: 0, y: 0), CGPoint(x: 0.5, y: 1), CGPoint(x: 1, y: 0)])
        #expect(editor.selectedObjectID == nil, "The pen goes on drawing")
    }

    @Test func everyEditIsOneUndoStep() {
        let editor = makeEditor()
        var saved = [BrowserEaselDocument]()
        editor.onChange = { saved.append($0) }
        let id = editor.insertShape(.rectangle, from: .zero, to: CGPoint(x: 100, y: 100))
        editor.setColor(.darkBlue, of: id)
        editor.setFrame(CGRect(x: 50, y: 60, width: 100, height: 100), of: id)
        #expect(saved.count == 3)
        #expect(editor.undoManager.undoActionName == BrowserStrings.easelUndoMove)

        editor.undoManager.undo()
        #expect(editor.document.object(id)?.frame.origin == .zero)
        editor.undoManager.undo()
        #expect(editor.document.object(id)?.content.shape?.color == .lightGreen)
        editor.undoManager.undo()
        #expect(editor.document.object(id) == nil)
        #expect(editor.selectedObjectID == nil, "Undo takes away the selection of a removed object")
        editor.undoManager.redo()
        #expect(editor.document.object(id) != nil)
        #expect(saved.count == 7)
        #expect(!editor.change("Nothing") { _ in }, "An edit that changes nothing records nothing")
    }

    @Test func objectsMoveToTheFrontOrBackAndDuplicateBesideThemselves() throws {
        let editor = makeEditor()
        let first = editor.insertShape(.rectangle, from: .zero, to: CGPoint(x: 10, y: 10))
        let second = editor.insertShape(.circle, from: .zero, to: CGPoint(x: 10, y: 10))
        editor.bringToFront(first)
        #expect(editor.document.objects.last?.id == first)
        editor.sendToBack(first)
        #expect(editor.document.objects.first?.id == first)
        editor.selectedObjectID = second
        let copy = try #require(editor.duplicateSelection())
        #expect(editor.document.object(copy)?.frame.origin == CGPoint(x: 20, y: 20))
        #expect(editor.selectedObjectID == copy)
        editor.deleteSelection()
        #expect(editor.document.object(copy) == nil)
    }

    @Test func titleCopiesAreNotTitlesAndAnyTextCanBecomeTheTitle() throws {
        let editor = makeEditor()
        let title = try #require(editor.document.titleObject?.id)
        editor.selectedObjectID = title
        let copy = try #require(editor.duplicateSelection())
        #expect(editor.document.object(copy)?.content.text?.isTitle == false)
        editor.setText("Plans", of: copy)
        editor.makeTitle(copy)
        #expect(editor.document.title == "Plans")
        #expect(editor.document.object(title)?.content.text?.isTitle == false)
    }

    @Test func textStepsThroughStylesAndFontsAndFitsItsLines() throws {
        let editor = makeEditor()
        let id = editor.insertText(at: CGPoint(x: 100, y: 400), string: "Hello")
        let bodyHeight = try #require(editor.document.object(id)?.frame.height)
        #expect(editor.stepTextStyle(of: id, larger: true))
        #expect(editor.document.object(id)?.content.text?.style == .h2)
        #expect(try #require(editor.document.object(id)?.frame.height) > bodyHeight)
        for _ in 0..<3 {
            editor.stepTextStyle(of: id, larger: true)
        }
        #expect(editor.document.object(id)?.content.text?.style == .ultra)
        #expect(!editor.stepTextStyle(of: id, larger: true))
        editor.cycleFont(of: id)
        #expect(editor.document.object(id)?.content.text?.font == .hip)
    }

    @Test func liveCapturesAndPaletteAndGuidesAreUndoable() {
        let editor = makeEditor()
        let id = editor.insertCapture(
            BrowserEaselCapture(
                fileName: "c.png",
                urlString: "https://example.com",
                title: "E",
                region: CGRect(x: 0, y: 0, width: 1, height: 1),
                capturedAt: Date(),
            ),
            size: CGSize(width: 1000, height: 500),
            center: CGPoint(x: 500, y: 500),
        )
        #expect(editor.document.object(id)?.frame == CGRect(x: 250, y: 375, width: 500, height: 250))
        editor.setLive(true, of: id)
        #expect(editor.document.object(id)?.content.capture?.isLive == true)
        editor.setPalette(.chill)
        editor.setUsesAlignmentGuides(false)
        #expect(editor.document.palette == .chill && !editor.document.usesAlignmentGuides)
        editor.undoManager.undo()
        editor.undoManager.undo()
        editor.undoManager.undo()
        #expect(editor.document.palette == .vibrant && editor.document.object(id)?.content.capture?.isLive == false)
    }

    @Test func cornersResizeAgainstTheOppositeCorner() {
        let frame = CGRect(x: 100, y: 100, width: 200, height: 100)
        #expect(BrowserEaselEditor.resizedFrame(
            frame,
            handle: .bottomRight,
            to: CGPoint(x: 400, y: 300),
            keepsAspect: false,
        )
            == CGRect(x: 100, y: 100, width: 300, height: 200))
        #expect(BrowserEaselEditor.resizedFrame(frame, handle: .topLeft, to: CGPoint(x: 0, y: 150), keepsAspect: false)
            == CGRect(x: 0, y: 150, width: 300, height: 50))
        #expect(BrowserEaselEditor.resizedFrame(
            frame,
            handle: .bottomRight,
            to: CGPoint(x: 500, y: 150),
            keepsAspect: true,
        )
            == CGRect(x: 100, y: 100, width: 400, height: 200))
        #expect(BrowserEaselEditor.resizedFrame(
            frame,
            handle: .bottomRight,
            to: CGPoint(x: 100, y: 100),
            keepsAspect: false,
        )
        .size == CGSize(width: BrowserEaselEditor.minimumSize, height: BrowserEaselEditor.minimumSize))
    }

    @Test func movingObjectsSnapToOtherObjectsAndThePageCenter() {
        let others = [CGRect(x: 100, y: 100, width: 100, height: 100)]
        let snap = BrowserEaselEditor.snapOffset(for: CGRect(x: 203, y: 297, width: 50, height: 50), among: others)
        #expect(snap.offset == CGPoint(x: -3, y: 0))
        #expect(snap.verticals == [200])
        #expect(snap.horizontals.isEmpty)
        let below = BrowserEaselEditor.snapOffset(for: CGRect(x: 600, y: 196, width: 50, height: 50), among: others)
        #expect(below.offset == CGPoint(x: 0, y: 4) && below.horizontals == [200])
        let centered = BrowserEaselEditor.snapOffset(for: CGRect(x: 448, y: 0, width: 100, height: 10), among: [])
        #expect(centered.offset.x == 2 && centered.verticals == [500])
        let far = BrowserEaselEditor.snapOffset(for: CGRect(x: 700, y: 700, width: 10, height: 10), among: others)
        #expect(far.offset == .zero && far.verticals.isEmpty && far.horizontals.isEmpty)
    }

    @Test func listsStartAndContinueAsTheyAreTyped() throws {
        func apply(_ typed: String, at location: Int, to string: String) -> (String, Int)? {
            guard let edit = BrowserEaselTextList.edit(
                typing: typed,
                in: NSRange(location: location, length: 0),
                of: string,
            ) else { return nil }
            return ((string as NSString).replacingCharacters(in: edit.range, with: edit.text), edit.caret)
        }
        // A dash and a space start a bulleted item.
        #expect(apply(" ", at: 6, to: "Pack\n-")?.0 == "Pack\n• ")
        #expect(apply(" ", at: 1, to: "*")?.0 == "• ")
        #expect(apply(" ", at: 2, to: "a-") == nil, "Only at a line's start")
        // Return continues a bulleted or numbered item.
        let bullet = try #require(apply("\n", at: 7, to: "• boots"))
        #expect(bullet.0 == "• boots\n• " && bullet.1 == 10)
        #expect(apply("\n", at: 8, to: "1. boots")?.0 == "1. boots\n2. ")
        // Return on an empty item ends the list.
        #expect(apply("\n", at: 10, to: "• boots\n• ")?.0 == "• boots\n")
        #expect(apply("\n", at: 12, to: "1. boots\n2. ")?.0 == "1. boots\n")
        #expect(apply("\n", at: 5, to: "plain") == nil)
    }

    @Test func formattedTextKeepsItsFormatsThroughDrawingAndStyleChanges() throws {
        let formats = [
            BrowserEaselTextFormat(location: 0, length: 4, bold: true),
            BrowserEaselTextFormat(location: 5, length: 3, italic: true, underline: true),
            BrowserEaselTextFormat(location: 9, length: 4, strikethrough: true),
            BrowserEaselTextFormat(location: 14, length: 4, link: "https://example.com/"),
        ]
        let text = BrowserEaselText(string: "Bold and over link", formats: formats)
        let font = text.font.font(style: text.style, scale: 1)
        let drawn = BrowserEaselRenderer.attributedText(text, font: font, color: .black)
        #expect(BrowserEaselTextFormat.formats(in: drawn, base: font) == formats)
        let plain = BrowserEaselRenderer.attributedText(BrowserEaselText(string: "Plain"), font: font, color: .black)
        #expect(BrowserEaselTextFormat.formats(in: plain, base: font) == nil)

        // Two runs that look alike join into one.
        let split = NSMutableAttributedString(attributedString: drawn)
        split.addAttribute(.foregroundColor, value: NSColor.red, range: NSRange(location: 2, length: 1))
        #expect(BrowserEaselTextFormat.formats(in: split, base: font)?.first == formats.first)

        let editor = makeEditor()
        let id = editor.insertText(at: CGPoint(x: 100, y: 300), string: text.string)
        editor.updateContent(of: id, actionName: "") { content in
            content = .text(text)
        }
        #expect(editor.stepTextStyle(of: id, larger: true))
        editor.cycleFont(of: id)
        let styled = try #require(editor.document.object(id)?.content.text)
        #expect(styled.formats == formats && styled.style != text.style && styled.font != text.font)
    }

    @Test func textShrinksToItsFixedFrameInsteadOfGrowingIt() {
        let short = BrowserEaselText(string: "Hi")
        let long = BrowserEaselText(string: String(repeating: "A long line of words that wraps. ", count: 12))
        let frame = CGSize(width: 300, height: BrowserEaselEditor.textHeight(short, width: 300))
        #expect(BrowserEaselEditor.textFit(short, in: frame) == 1)
        let fit = BrowserEaselEditor.textFit(long, in: frame)
        #expect(fit < 1 && fit >= 0.25)
        #expect(BrowserEaselEditor.textHeight(long, width: 300, fit: fit) <= frame.height + 0.5)
        // A taller frame lets it grow back toward its style's size.
        let taller = CGSize(width: 300, height: frame.height * 4)
        #expect(BrowserEaselEditor.textFit(long, in: taller) > fit)
    }

    @Test func aPastedAddressBecomesALinkCardThatFillsInWithinItsOwnUndoStep() throws {
        #expect(BrowserEaselLink.address(in: " https://www.example.com/a?b=1 \n")?
            .absoluteString == "https://www.example.com/a?b=1")
        #expect(BrowserEaselLink.address(in: "see https://example.com") == nil)
        #expect(BrowserEaselLink.address(in: "file:///tmp/a.png") == nil)
        #expect(BrowserEaselLink.address(in: "example.com") == nil)

        let editor = makeEditor()
        let url = try #require(URL(string: "https://www.example.com/a"))
        let id = editor.insertLink(url, center: CGPoint(x: 500, y: 300))
        let inserted = try #require(editor.document.object(id))
        #expect(inserted.frame.size == BrowserEaselLink.sizeWithoutPicture)
        #expect(inserted.content.link?.host == "example.com")

        var filled = try #require(inserted.content.link)
        filled.title = "Example Domain"
        filled.summary = "For documentation."
        filled.fileName = "page.png"
        editor.fillLink(filled, of: id)
        let card = try #require(editor.document.object(id))
        #expect(card.content.link == filled)
        #expect(card.content.fileNames == ["page.png"])
        #expect(card.frame.width == 320 && card.frame.height == 268, "A picture makes the card taller")

        // A card whose address changed meanwhile keeps what it has.
        var other = filled
        other.urlString = "https://other.example/"
        editor.fillLink(other, of: id)
        #expect(editor.document.object(id)?.content.link == filled)

        editor.undoManager.undo()
        #expect(editor.document.object(id) == nil, "The fill joined the insert's step")
        editor.undoManager.redo()
        #expect(editor.document.object(id)?.content.link == filled)
    }

    @Test func aLinkCardSurvivesSavingWithAndWithoutItsPicture() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("easels-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = BrowserEaselStore(directory: directory)
        var document = BrowserEaselDocument.new(id: "links", title: "Links", now: Date(timeIntervalSince1970: 0))
        let png = try #require(BrowserEaselStoreTests.png())
        let name = store.addImage(png, toEaselID: "links")
        document.objects += [
            BrowserEaselObject(
                frame: CGRect(x: 0, y: 200, width: 320, height: 268),
                content: .link(BrowserEaselLink(
                    urlString: "https://example.com/", title: "Example", summary: "About", fileName: name,
                )),
            ),
            BrowserEaselObject(
                frame: CGRect(x: 400, y: 200, width: 320, height: 96),
                content: .link(BrowserEaselLink(urlString: "https://example.org/", title: "https://example.org/")),
            ),
        ]
        store.save(document)
        let reopened = try #require(BrowserEaselStore(directory: directory).document(id: "links"))
        #expect(reopened.objects == document.objects)
        #expect(store.imageData(named: name, easelID: "links") != nil)
    }

    @Test func severalObjectsSelectMoveAndDeleteTogether() throws {
        let editor = makeEditor()
        let first = editor.insertShape(.rectangle, from: CGPoint(x: 100, y: 200), to: CGPoint(x: 200, y: 300))
        let second = editor.insertShape(.circle, from: CGPoint(x: 400, y: 200), to: CGPoint(x: 500, y: 300))
        let third = editor.insertShape(.rectangle, from: CGPoint(x: 100, y: 600), to: CGPoint(x: 200, y: 700))
        #expect(editor.selectedObjectIDs == [third])

        editor.select(editor.objectIDs(intersecting: CGRect(x: 50, y: 150, width: 400, height: 100)))
        #expect(editor.selectedObjectIDs == [first, second])
        #expect(editor.selectedObjectID == nil, "Handles and colors are for one object")
        editor.toggleSelection(third)
        editor.toggleSelection(first)
        #expect(editor.selectedObjectIDs == [second, third])
        editor.select([second, "missing", second])
        #expect(editor.selectedObjectID == second)

        editor.select([first, second])
        editor.moveSelection(by: CGPoint(x: 10, y: -20))
        let movedFirst = try #require(editor.document.object(first)).frame.origin
        let movedSecond = try #require(editor.document.object(second)).frame.origin
        #expect(movedFirst == CGPoint(x: 110, y: 180) && movedSecond == CGPoint(x: 410, y: 180))
        #expect(try #require(editor.document.object(third)).frame.origin == CGPoint(x: 100, y: 600))
        editor.undoManager.undo()
        #expect(try #require(editor.document.object(first)).frame.origin == CGPoint(x: 100, y: 200))
        #expect(try #require(editor.document.object(second)).frame.origin == CGPoint(x: 400, y: 200))

        editor.selectAll()
        #expect(editor.selectedObjectIDs.count == editor.document.objects.count)
        editor.select([first, third])
        editor.deleteSelection()
        #expect(editor.document.object(first) == nil && editor.document.object(third) == nil)
        #expect(editor.document.object(second) != nil && editor.selectedObjectIDs.isEmpty)
        editor.undoManager.undo()
        #expect(editor.document.object(first) != nil && editor.document.object(third) != nil)
    }

    private func makeEditor() -> BrowserEaselEditor {
        BrowserEaselEditor(document: .new(id: "e", title: "Title", now: Date(timeIntervalSince1970: 0))) {
            Date(timeIntervalSince1970: 50)
        }
    }
}

// MARK: - BrowserEaselChromeModelTests

@MainActor struct BrowserEaselChromeModelTests {
    @Test func newEaselsArePinnedAtTheEndOfTheSpaceAndShowTheirTitle() throws {
        let (model, driver) = makeEaselModel()
        let tabID = try #require(model.createEasel(.new(id: "first", title: "Moodboard")))
        driver.flushPendingCreateEvents()
        let tab = try #require(model.tabs.first { $0.id == model.selectedTabID })
        #expect(tab.id == tabID)
        #expect(tab.urlString == "openarc://easel/first")
        #expect(tab.placement == .spacePinned)
        #expect(tab.displayTitle == "Moodboard")
        #expect(model.easelID(forTabID: tabID) == "first")
        #expect(model.visibleEaselTabIDs == [tabID])
        #expect(model.easelStore.document(id: "first")?.title == "Moodboard")
        #expect(model.sidebarSnapshot.tabIcons[tabID] == "scribble.variable")

        let second = try #require(model.createEasel())
        let pinned = model.tabs.filter { $0.placement == .spacePinned }.map(\.id)
        #expect(pinned.suffix(2) == [tabID, second], "Each new Easel goes below the last pinned row")
    }

    @Test func openingAnEaselSelectsItsTabOrPinsANewOne() throws {
        let (model, _) = makeEaselModel()
        let tabID = try #require(model.createEasel(.new(id: "e1", title: "One")))
        try model.selectTab(id: #require(model.tabs.first { $0.urlString.hasPrefix("https") }?.id))
        #expect(model.openEasel(id: "e1"))
        #expect(model.selectedTabID == tabID)

        model.easelStore.save(.new(id: "e2", title: "Two"))
        #expect(model.openEasel(id: "e2"))
        #expect(model.easelID(forTabID: model.selectedTabID) == "e2")
        #expect(!model.openEasel(id: "missing"))
    }

    @Test func deletingAnEaselRemovesItsDrawingAndItsTab() throws {
        let (model, _) = makeEaselModel()
        let tabID = try #require(model.createEasel(.new(id: "gone", title: "Gone")))
        model.deleteEasel(id: "gone")
        #expect(!model.tabs.contains { $0.id == tabID })
        #expect(model.easelStore.document(id: "gone") == nil)
    }

    @Test func theTitleFollowsTheCanvasAndTheRowRename() throws {
        let (model, _) = makeEaselModel()
        let tabID = try #require(model.createEasel(.new(id: "t", title: "Before")))
        let editor = try BrowserEaselEditor(document: #require(model.easelStore.document(id: "t")))
        // The canvas syncs as it shows, then the title changes on it.
        model.syncEaselTitle(tabID: tabID, editor: editor)
        try editor.setText("After", of: #require(editor.document.titleObject?.id))
        model.syncEaselTitle(tabID: tabID, editor: editor)
        #expect(model.tabs.first { $0.id == tabID }?.displayTitle == "After")

        model.setUserTitleOverride("Renamed", forTabID: tabID)
        model.syncEaselTitle(tabID: tabID, editor: editor)
        #expect(editor.document.title == "Renamed")

        // A row renamed while the Easel was not on screen wins over its canvas.
        model.setUserTitleOverride("Offscreen", forTabID: tabID)
        let reopened = BrowserEaselEditor(document: editor.document)
        model.syncEaselTitle(tabID: tabID, editor: reopened)
        #expect(reopened.document.title == "Offscreen")
    }

    @Test func easelsBelongToNormalWindowsAndTheLibrary() {
        let (model, _) = makeEaselModel()
        #expect(model.librarySections.contains(.easels))
        #expect(model.isCommandBarActionAvailable(.newEasel))
        #expect(model.viewEasels())
        #expect(model.librarySection == .easels)
        #expect(BrowserCommandID.newEasel.defaultDescriptor.shortcut
            == BrowserKeyboardShortcut("e", modifiers: [.control, .shift]))

        let (incognito, _) = makeEaselModel(windowMode: .incognito)
        #expect(!incognito.librarySections.contains(.easels))
        #expect(incognito.createEasel() == nil)
        #expect(!incognito.viewEasels())
        #expect(!incognito.isCommandBarActionAvailable(.newEasel))
    }

    @Test func aCaptureJoinsTheEaselThatAskedForIt() throws {
        let (model, _) = makeEaselModel()
        let pageID = try #require(model.tabs.first?.id)
        let easelTab = try #require(model.createEasel(.new(id: "cap", title: "Captures")))
        #expect(model.openInSplitView(tabID: pageID, anchorTabID: easelTab))
        model.easelCaptureTargetID = "cap"
        model.noteAreaCapture(fraction: CGRect(x: 0.1, y: 0.2, width: 0.5, height: 0.25), tabID: pageID)
        let png = try #require(BrowserEaselStoreTests.png(size: CGSize(width: 400, height: 200)))
        model.didCopyAreaCapture(png: png)
        let document = try #require(model.easelStore.document(id: "cap"))
        let capture = try #require(document.objects.last?.content.capture)
        #expect(capture.urlString == "https://example.com")
        #expect(capture.region == CGRect(x: 0.1, y: 0.2, width: 0.5, height: 0.25))
        #expect(document.objects.last?.frame.size == CGSize(width: 200, height: 100))
        #expect(model.easelStore.image(named: capture.fileName, easelID: "cap") != nil)
        #expect(model.easelCaptureTargetID == nil)

        model.didCopyAreaCapture(png: png)
        #expect(
            model.easelStore.document(id: "cap")?.objects.count == document.objects.count,
            "Captures without a waiting Easel stay on the clipboard only",
        )
    }

    @Test func liveCapturesAskTheirOpenPageForTheSameRegion() throws {
        let (model, driver) = makeEaselModel()
        let pageID = try #require(model.tabs.first?.id)
        let region = CGRect(x: 0.25, y: 0.5, width: 0.5, height: 0.25)
        let capture = BrowserEaselCapture(
            fileName: "c.png",
            urlString: "https://example.com",
            title: "Example",
            region: region,
            isLive: true,
            capturedAt: Date(),
        )
        driver.tabRegionPNG = BrowserEaselStoreTests.png()
        var received: Data?
        model.refreshLiveCapture(capture) { received = $0 }
        #expect(driver.capturedTabRegions.map(\.tabID) == [pageID])
        #expect(driver.capturedTabRegions.first?.fraction == region)
        #expect(received != nil)

        var closed: Data? = Data()
        var other = capture
        other.urlString = "https://elsewhere.example"
        model.refreshLiveCapture(other) { closed = $0 }
        #expect(closed == nil, "A page that is not open keeps its last picture")
        #expect(driver.capturedTabRegions.count == 1)
    }

    @Test func sendToNewEaselMakesAnEaselWithThePicture() throws {
        let (model, _) = makeEaselModel()
        let pageID = try #require(model.tabs.first?.id)
        model.noteAreaCapture(fraction: CGRect(x: 0, y: 0, width: 1, height: 1), tabID: pageID)
        let png = try #require(BrowserEaselStoreTests.png())
        let tabID = try #require(model.sendCaptureToNewEasel(png: png))
        let id = try #require(model.easelID(forTabID: tabID))
        let objects = try #require(model.easelStore.document(id: id)?.objects)
        #expect(objects.count == 2)
        #expect(objects.last?.content.capture?.urlString == "https://example.com")
    }

    @Test func theCaptureCardsNewEaselStartsAnEaselWithThePicture() throws {
        let (model, _) = makeEaselModel()
        let pageID = try #require(model.selectedTabID)
        let png = try #require(BrowserEaselStoreTests.png())
        model.noteAreaCapture(fraction: CGRect(x: 0, y: 0, width: 0.5, height: 0.5), tabID: pageID)
        let card = BrowserCaptureCardView(
            picture: NSImage(size: NSSize(width: 40, height: 20)),
            pictureFrame: CGRect(x: 10, y: 10, width: 40, height: 20),
            pageFrame: CGRect(x: 0, y: 0, width: 800, height: 600),
            backdrop: nil,
            menu: BrowserCaptureCardPresenter.menu(for: model),
        )
        #expect(card.sendToMenu.canCreateEasel)
        let presenter = BrowserCaptureCardPresenter(
            request: BrowserCaptureRequest(
                png: png, kind: .area, placement: .outlined(CGRect(x: 0, y: 0, width: 0.5, height: 0.5)),
                pagePNG: nil, pageURL: "https://example.com", title: "Example", tabID: pageID,
            ),
            card: card,
            model: model,
        )
        var closed = 0
        presenter.onClose = { closed += 1 }

        presenter.perform(.newEasel)

        #expect(closed == 1)
        let id = try #require(model.easelID(forTabID: model.selectedTabID))
        let capture = try #require(model.easelStore.document(id: id)?.objects.last?.content.capture)
        #expect(capture.urlString == "https://example.com")
        #expect(capture.region == CGRect(x: 0, y: 0, width: 0.5, height: 0.5))
        let (incognito, _) = makeEaselModel(windowMode: .incognito)
        #expect(!BrowserCaptureCardPresenter.menu(for: incognito).canCreateEasel)
        #expect(!BrowserCaptureCardPresenter.menu(for: incognito).canSaveToLibrary)
    }

    @Test func anEaselsCaptureButtonCopiesThePartInsteadOfOpeningTheCard() throws {
        let (model, driver) = makeEaselModel()
        let content = BrowserContentNSView(hostView: NSView())
        content.frame = NSRect(x: 0, y: 0, width: 800, height: 600)
        content.bindTabCreation(to: model)
        model.easelCaptureTargetID = "easel"
        #expect(model.beginAreaCapture())
        let overlay = try #require(content.areaCapture)
        overlay.onFinish(CGRect(x: 0.1, y: 0.1, width: 0.2, height: 0.2))
        #expect(driver.regionCaptures == [CGRect(x: 0.1, y: 0.1, width: 0.2, height: 0.2)])
        #expect(content.captureCard == nil)
    }

    private func makeEaselModel(
        windowMode: BrowserWindowMode = .normal,
    ) -> (BrowserChromeModel, FakeBrowserTabDriver) {
        let driver = FakeBrowserTabDriver()
        let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserEaselModelTests"))!
        let model = BrowserChromeModel(
            tabDriver: driver,
            sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(
                tabs: [.init(urlString: "https://example.com")],
            )),
            sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 0),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
            shortcutStore: BrowserShortcutStore(userDefaults: defaults),
            extensionManager: FakeBrowserExtensionManager(),
            windowMode: windowMode,
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        model.easelStoreOverride = BrowserEaselStore(directory: nil)
        model.handleContextReady()
        driver.flushPendingCreateEvents()
        for tab in model.tabs {
            driver.emitTabCreationState(id: tab.id, state: .ready)
        }
        return (model, driver)
    }
}

// MARK: - BrowserEaselRenderTests

/// Offscreen pictures of the canvas. With OPENARC_EASEL_SNAPSHOTS set (through
/// TEST_RUNNER_OPENARC_EASEL_SNAPSHOTS) the PNGs are written to that folder.
@MainActor struct BrowserEaselRenderTests {
    private static func render(_ view: NSView) -> NSBitmapImageRep? {
        let window = NSWindow(contentRect: view.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.appearance = view.appearance
        window.contentView = view
        view.layoutSubtreeIfNeeded()
        view.displayIfNeeded()
        guard let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return nil }
        view.cacheDisplay(in: view.bounds, to: rep)
        return rep
    }

    @Test func theCanvasDrawsShapesTextAndCapturesAtTheWindowsScale() throws {
        let store = BrowserEaselStore(directory: nil)
        var document = BrowserEaselDocument.new(id: "render", title: "Weekend Trip")
        let png = try #require(BrowserEaselStoreTests.png(color: .systemTeal, size: CGSize(width: 600, height: 300)))
        let picture = store.addImage(png, toEaselID: "render")
        document.objects += [
            BrowserEaselObject(
                id: "rect",
                frame: CGRect(x: 100, y: 160, width: 250, height: 180),
                content: .shape(BrowserEaselShape(kind: .rectangle, color: .lightGreen)),
            ),
            BrowserEaselObject(
                id: "circle",
                frame: CGRect(x: 420, y: 160, width: 180, height: 180),
                content: .shape(BrowserEaselShape(kind: .circle, color: .red)),
            ),
            BrowserEaselObject(
                frame: CGRect(x: 100, y: 400, width: 250, height: 120),
                content: .shape(BrowserEaselShape(
                    kind: .arrow,
                    color: .lightBlue,
                    arrowStart: CGPoint(x: 0, y: 0),
                    arrowEnd: CGPoint(x: 1, y: 1),
                )),
            ),
            BrowserEaselObject(
                frame: CGRect(x: 420, y: 400, width: 250, height: 120),
                content: .shape(BrowserEaselShape(
                    kind: .freehand,
                    color: .black,
                    points: [
                        CGPoint(x: 0, y: 0),
                        CGPoint(x: 0.3, y: 1),
                        CGPoint(x: 0.6, y: 0.2),
                        CGPoint(x: 1, y: 0.8),
                    ],
                )),
            ),
            BrowserEaselObject(
                frame: CGRect(x: 100, y: 560, width: 300, height: 30),
                content: .text(BrowserEaselText(string: "Pack the tent")),
            ),
            BrowserEaselObject(
                frame: CGRect(x: 650, y: 560, width: 300, height: 150),
                content: .capture(BrowserEaselCapture(
                    fileName: picture,
                    urlString: "https://example.com",
                    title: "Example",
                    region: CGRect(x: 0, y: 0, width: 1, height: 1),
                    isLive: true,
                    capturedAt: Date(),
                )),
            ),
        ]
        store.save(document)
        let directory = ProcessInfo.processInfo.environment["OPENARC_EASEL_SNAPSHOTS"].map {
            URL(fileURLWithPath: $0, isDirectory: true)
        }
        for (name, appearance) in [("light", NSAppearance.Name.aqua), ("dark", .darkAqua)] {
            let view = BrowserEaselView(easelID: "render", store: store)
            view.frame = CGRect(x: 0, y: 0, width: 1000, height: 760)
            view.appearance = NSAppearance(named: appearance)
            view.editor?.selectedObjectID = "rect"
            let rep = try #require(Self.render(view))
            #expect(rep.pixelsWide == 1000 * Int(rep.size.width > 0 ? CGFloat(rep.pixelsWide) / rep.size.width : 1))
            let ratio = CGFloat(rep.pixelsWide) / rep.size.width
            func color(_ x: CGFloat, _ y: CGFloat) throws -> NSColor {
                try #require(rep.colorAt(x: Int(x * ratio), y: Int(y * ratio))?.usingColorSpace(.sRGB))
            }
            let background = try color(980, 60)
            let isDark = name == "dark"
            #expect(abs(background.redComponent - (isDark ? 14 : 254) / 255) < 0.03, "\(name) canvas")
            // A rectangle fills with 75 % of its color over the canvas.
            let fill = try color(225, 250)
            #expect(fill.greenComponent > fill.redComponent + 0.2, "\(name) rectangle is green")
            let circle = try color(510, 250)
            #expect(circle.redComponent > circle.greenComponent + 0.3, "\(name) circle is red")
            let toolbar = try color(14, 760 - 34)
            #expect(isDark ? toolbar.redComponent < 0.2 : toolbar.redComponent > 0.8, "\(name) toolbar")
            if let directory {
                try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
                try rep.representation(using: .png, properties: [:])?
                    .write(to: directory.appendingPathComponent("easel-\(name).png"))
            }
        }
        let export = try #require(BrowserEaselRenderer.image(document, pixelWidth: 800, isDark: false, store: store))
        #expect(export.pixelsWide == 800)
        #expect(export.pixelsHigh == Int(ceil((document.contentBottom + 40) * 0.8)))
    }

    @Test func aPinchZoomsTheCanvasButNotPastItsWidth() async throws {
        _ = NSApplication.shared
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("easels-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = BrowserEaselStore(directory: directory)
        store.save(.new(id: "zoom", title: "Zoom", now: Date(timeIntervalSince1970: 0)))
        let screen = try #require(NSScreen.main)
        // On screen for the window to route the pinch to the view under it, but invisible.
        let window = NSWindow(
            contentRect: CGRect(
                x: screen.visibleFrame.midX - 300,
                y: screen.visibleFrame.midY - 200,
                width: 600,
                height: 400,
            ),
            styleMask: [.borderless], backing: .buffered, defer: false,
        )
        window.isReleasedWhenClosed = false
        window.alphaValue = 0
        let view = BrowserEaselView(easelID: "zoom", store: store)
        window.contentView = view
        window.orderFrontRegardless()
        defer { window.close() }
        view.layoutSubtreeIfNeeded()
        func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }
        let scroll = try #require(descendants(view).compactMap { $0 as? NSScrollView }.first)

        typealias SetWindowLocation = @convention(c) (CGEvent, CGPoint) -> Void
        let setWindowLocation = try unsafeBitCast(
            #require(dlsym(dlopen(nil, RTLD_NOW), "CGEventSetWindowLocation")),
            to: SetWindowLocation.self,
        )
        func pinch(_ phase: Int64, _ magnification: Double) throws {
            struct GestureCreationFailed: Error {}
            guard let event = CGEvent(source: nil) else { throw GestureCreationFailed() }
            event.type = try #require(CGEventType(rawValue: 29))
            try event.setIntegerValueField(#require(CGEventField(rawValue: 110)), value: 8)
            try event.setDoubleValueField(#require(CGEventField(rawValue: 113)), value: magnification)
            try event.setIntegerValueField(#require(CGEventField(rawValue: 132)), value: phase)
            try event.setIntegerValueField(#require(CGEventField(rawValue: 51)), value: Int64(window.windowNumber))
            // Where the window server says the pinch lands: the middle of the canvas.
            setWindowLocation(event, CGPoint(x: 300, y: 200))
            try window.sendEvent(#require(NSEvent(cgEvent: event)))
        }
        try pinch(1, 0)
        for _ in 0..<10 {
            try pinch(2, 0.06)
        }
        try pinch(4, 0)
        #expect(scroll.magnification > 1.5)
        try pinch(1, 0)
        for _ in 0..<40 {
            try pinch(2, -0.1)
        }
        try pinch(4, 0)
        // Let AppKit commit the gesture's animation before checking the spring back to the minimum.
        // A nested run loop can keep the enclosing Core Animation transaction open.
        let deadline = Date().addingTimeInterval(2)
        while scroll.magnification < 0.999, Date() < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(abs(scroll.magnification - 1) < 0.001, "The canvas never stays narrower than the view")
    }

    @Test func aLinkCardShowsItsLivePageOrVideoAndGoesBackToTheCard() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("easels-\(UUID().uuidString)")
        defer { try? FileManager.default.removeItem(at: directory) }
        let store = BrowserEaselStore(directory: directory)
        var document = BrowserEaselDocument.new(id: "live", title: "Live", now: Date(timeIntervalSince1970: 0))
        let link = BrowserEaselLink(
            urlString: "https://example.com/", title: "Example", videoURLString: "https://example.com/v.mp4",
        )
        document.objects.append(BrowserEaselObject(
            id: "card",
            frame: CGRect(origin: CGPoint(x: 100, y: 200), size: BrowserEaselLink.sizeWithoutPicture),
            content: .link(link),
        ))
        store.save(document)
        let view = BrowserEaselView(easelID: "live", store: store)
        view.frame = CGRect(x: 0, y: 0, width: 1000, height: 700)
        view.layoutSubtreeIfNeeded()
        let editor = try #require(view.editor)
        func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }
        func webViews() -> [WKWebView] { descendants(view).compactMap { $0 as? WKWebView } }
        #expect(webViews().isEmpty)

        editor.setLinkLive(true, of: "card")
        let live = try #require(editor.document.object("card"))
        #expect(live.content.link?.isLive == true)
        #expect(live.frame.origin == CGPoint(x: 100, y: 200) && live.frame.size == BrowserEaselLink.liveSize)
        #expect(
            live.content.link?.liveURL?.absoluteString == "https://example.com/v.mp4",
            "A video plays instead of the page",
        )
        view.canvas.documentDidChange()
        #expect(webViews().count == 1, "The live card shows its page under its bar")

        editor.undoManager.undo()
        view.canvas.documentDidChange()
        #expect(editor.document.object("card")?.content.link?.isLive == false)
        #expect(editor.document.object("card")?.frame.size == BrowserEaselLink.sizeWithoutPicture)
        #expect(webViews().isEmpty, "Back to the card, the page goes")
    }

    @Test func theToolbarShowsTheSelectToolChosenFromTheStart() throws {
        let toolbar = BrowserEaselToolbar()
        func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }
        let buttons = descendants(toolbar).compactMap { $0 as? BrowserEaselToolbarButton }
        let pointer = try #require(buttons.first { $0.accessibilityIdentifier() == "browser.easel.tool.pointer" })
        #expect(pointer.isSelected)
        #expect(buttons.filter(\.isSelected).count == 1)
    }

    @Test func endingTypingGivesTheCanvasTheKeyboardBack() throws {
        let store = BrowserEaselStore(directory: nil)
        let document = BrowserEaselDocument.new(id: "typing", title: "Moodboard")
        store.save(document)
        let view = BrowserEaselView(easelID: "typing", store: store)
        view.frame = CGRect(x: 0, y: 0, width: 1000, height: 600)
        let window = NSWindow(contentRect: view.frame, styleMask: [.titled], backing: .buffered, defer: false)
        window.contentView = view
        view.layoutSubtreeIfNeeded()
        let title = try #require(document.titleObject?.id)
        view.canvas.beginEditingText(title, selectsAll: true)
        #expect(window.firstResponder is NSTextView)
        // Escape in the field: the selection stays, and the canvas's keys (arrows, Delete) work again.
        view.canvas.endEditingText(commit: true)
        #expect(window.firstResponder === view.canvas)
        #expect(view.editor?.selectedObjectID == title)
    }

    @Test func anEaselWithoutItsDrawingSaysSo() {
        let view = BrowserEaselView(easelID: "elsewhere", store: BrowserEaselStore(directory: nil))
        #expect(view.editor == nil)
        view.frame = CGRect(x: 0, y: 0, width: 600, height: 400)
        view.layoutSubtreeIfNeeded()
        func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }
        let labels = descendants(view).compactMap { $0 as? NSTextField }.filter { !$0.isHiddenOrHasHiddenAncestor }
        #expect(labels.map(\.stringValue) == [BrowserStrings.easelMissing])
    }
}

// MARK: - BrowserEaselDescriptionTests

@MainActor struct BrowserEaselDescriptionTests {
    @Test func aPictureKeepsItsDescriptionAsOneParagraphAndUndoTakesItBack() throws {
        var document = BrowserEaselDocument.new(id: "e", title: "Trip")
        let picture = BrowserEaselObject(
            frame: CGRect(x: 0, y: 200, width: 100, height: 100),
            content: .image(BrowserEaselImage(fileName: "p.png")),
        )
        document.objects.append(picture)
        let editor = BrowserEaselEditor(document: document)
        editor.setAltText("  A red\n barn ", of: picture.id)
        #expect(editor.document.object(picture.id)?.content.image?.altText == "A red barn")
        editor.setAltText(" ", of: picture.id)
        #expect(editor.document.object(picture.id)?.content.image?.altText == nil)
        editor.undoManager.undo()
        #expect(editor.document.object(picture.id)?.content.image?.altText == "A red barn")
        // A text has no description to set.
        let title = try #require(editor.document.titleObject)
        editor.setAltText("Words", of: title.id)
        #expect(editor.document.object(title.id) == title)
    }

    @Test func anEaselLinkCarriesItsPicturesAndDescriptions() throws {
        let store = BrowserEaselStore(directory: nil)
        var document = BrowserEaselDocument.new(id: "e", title: "Trip")
        let png = try #require(NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: 4,
            pixelsHigh: 4,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0,
        )?.representation(using: .png, properties: [:]))
        let name = store.addImage(png, toEaselID: "e")
        document.objects.append(BrowserEaselObject(
            frame: CGRect(x: 0, y: 200, width: 100, height: 100),
            content: .image(BrowserEaselImage(fileName: name, altText: "A barn")),
        ))
        store.save(document)
        let defaults =
            try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserEaselDescriptionTests")))
        let model = BrowserChromeModel(
            tabDriver: FakeBrowserTabDriver(),
            sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(tabs: [])),
            sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 0),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
            shortcutStore: BrowserShortcutStore(userDefaults: defaults),
            extensionManager: FakeBrowserExtensionManager(),
            windowMode: .normal,
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        model.easelStoreOverride = store
        let link = try #require(model.easelShareDocument(id: "e"))
        #expect(link.kind == .easel && link.title == "Trip")
        let request = try #require(JSONSerialization.jsonObject(with: Data(link.json.utf8)) as? [String: Any])
        #expect(request["kind"] as? String == "easel")
        #expect((request["images"] as? [[String: Any]])?.count == 1)
        let objects = try #require(request["objects"] as? [[String: Any]])
        #expect(objects.last?["alt"] as? String == "A barn")
        model.deleteEasel(id: "e")
        #expect(model.easelShareDocument(id: "e") == nil)
        #expect(store.imageData(named: name, easelID: "e") == nil)
        #expect(store.allDocuments.isEmpty)
    }
}
