// BrowserNativeCommandBarTests.swift

import AppKit
import Testing

@Suite(.serialized)
@MainActor struct BrowserNativeCommandBarTests {
    // MARK: Internal

    @Test func privateCommandBarsDoNotReadOrPopulateTheSharedIconCache() {
        let regular = SidebarDragFixture()
        let incognito = SidebarDragFixture(windowMode: .incognito)
        let cache = BrowserFaviconCache(dataLoader: { _ in nil })
        for model in [incognito.model.commandBarModel, incognito.model.currentPageCommandBarModel] {
            let bar = BrowserCommandBarNSView(model: model, faviconCache: cache)
            #expect(bar.faviconCache == nil)
        }
        for model in [regular.model.commandBarModel, regular.model.currentPageCommandBarModel] {
            let bar = BrowserCommandBarNSView(model: model, faviconCache: cache)
            #expect(bar.faviconCache === cache)
        }
    }

    @Test func compactPanelUsesWindowAnchorAndClampsLongInput() {
        let anchor = CGRect(x: 220, y: 720, width: 400, height: 28)
        let anchored = BrowserCommandBarLayout(
            availableSize: CGSize(width: 1200, height: 800),
            style: .compact(
                anchorFrame: anchor,
                sidebarWidth: 240,
                matchesAnchorWidth: true,
            ),
            displayText: "example.com",
            suggestionCount: 2,
        )
        #expect(anchored.panelFrame.minX == 220)
        #expect(anchored.panelFrame.minY == 52)
        #expect(anchored.panelWidth == anchor.width)
        let growing = BrowserCommandBarLayout(
            availableSize: CGSize(width: 1200, height: 800),
            style: .compact(
                anchorFrame: anchor,
                sidebarWidth: 240,
                matchesAnchorWidth: false,
            ),
            displayText: String(repeating: "long-input", count: 100),
            suggestionCount: 10,
        )
        #expect(growing.panelWidth == 600)
        #expect(growing.visibleSuggestionCount == 5)
        let narrow = BrowserCommandBarLayout(
            availableSize: CGSize(width: 320, height: 480),
            style: .standard,
            displayText: "",
            suggestionCount: 0,
        )
        #expect(narrow.panelFrame.minX >= 0)
        #expect(narrow.panelFrame.maxX <= 320)
        let centered = BrowserCommandBarLayout(
            availableSize: CGSize(width: 1200, height: 800),
            style: .standard,
            displayText: "",
            suggestionCount: 0,
        )
        #expect(centered.panelFrame.midX == 600)
        #expect(centered.panelFrame.minY == 231.5)
        #expect(centered.panelWidth == BrowserChromeLayout.commandBarWidth)
    }

    @Test func nativeKeyboardNavigationPreviewsWithoutChangingCommittedQuery() async throws {
        let model = BrowserCommandBarModel(
            suggestionProvider: FakeSuggestionProvider(suggestionsByQuery: ["browser": ["browser command bar"]]),
            suggestionDebounceNanoseconds: 0,
            submitHandler: { _ in },
        )
        let view = BrowserCommandBarNSView(model: model, faviconCache: BrowserFaviconCache(dataLoader: { _ in nil }))
        view.frame = NSRect(x: 0, y: 0, width: 1000, height: 700)
        model.present(initialQuery: "browser")
        await model.waitForPendingSuggestionLoad()
        try await waitUntil { view.displayedSuggestions == model.suggestions }
        let editor = NSTextView()
        for _ in 0..<2 {
            #expect(view.control(view.queryField, textView: editor, doCommandBy: #selector(NSResponder.moveDown(_:))))
        }
        try await waitUntil { view.queryField.previewDisplayText == "browser command bar" }
        #expect(model.query == "browser")
        #expect(view.queryField.stringValue == "browser command bar")
        #expect(view.control(view.queryField, textView: editor, doCommandBy: #selector(NSResponder.moveRight(_:))))
        #expect(model.query == "browser command bar")
        #expect(view.control(
            view.queryField,
            textView: editor,
            doCommandBy: #selector(NSResponder.cancelOperation(_:)),
        ))
        #expect(!model.isPresented)
    }

    @Test func overlayPassesSidebarClicksThroughAndDismissesFromPageBackdrop() {
        let model = BrowserCommandBarModel(suggestionProvider: FakeSuggestionProvider(), submitHandler: { _ in })
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 1000, height: 700))
        let view = BrowserCommandBarNSView(model: model)
        root.addSubview(view)
        view.frame = root.bounds
        model.present()
        view.configure(blockedLeadingInset: 240, style: .standard, faviconCandidate: nil)
        view.layoutSubtreeIfNeeded()
        #expect(view.hitTest(NSPoint(x: 20, y: 20)) == nil)
        #expect(view.hitTest(NSPoint(x: 980, y: 20)) === view)
        model.dismiss()
        #expect(view.hitTest(NSPoint(x: 980, y: 20)) == nil)
    }

    @Test func delayedFocusCannotReclaimResponderAfterPresentationIsRevoked() async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 500, height: 200),
            styleMask: [.titled],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        let root = NSView(frame: NSRect(x: 0, y: 0, width: 500, height: 200))
        window.contentView = root
        let field = BrowserCommandNSTextField(frame: NSRect(x: 0, y: 0, width: 200, height: 28))
        let other = NSTextField(frame: NSRect(x: 0, y: 50, width: 200, height: 28))
        root.addSubview(field)
        root.addSubview(other)
        defer { window.makeFirstResponder(nil)
            window.contentView = nil
            window.close()
        }
        var permission = true
        field.focusPermission = { permission }
        field.syncCommandPresentation(
            text: "example",
            previewDisplayText: nil,
            inlineCompletionSuffix: nil,
            shouldFocus: true,
            focusRequestID: 1,
            fontSize: 22,
            selectAllOnFocus: false,
        )
        permission = false
        #expect(window.makeFirstResponder(other))
        try await Task.sleep(for: .milliseconds(25))
        #expect(window.firstResponder === other || window.firstResponder === other.currentEditor())
    }

    @Test func completionSelectionUsesUTF16OffsetsAndDoesNotCommitPreview() {
        let field = BrowserCommandNSTextField()
        field.syncCommandPresentation(
            text: "😀",
            previewDisplayText: "😀example",
            inlineCompletionSuffix: "example",
            shouldFocus: false,
            focusRequestID: 0,
            fontSize: 22,
            selectAllOnFocus: false,
        )
        #expect(field.previewSelectionRange == NSRange(location: 2, length: 7))
        #expect(field.committedText == "😀")
        #expect(field.stringValue == "😀example")
    }

    @Test func longCompletionKeepsTheTypedPrefixVisibleAfterTheKeyEvent() async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 300, height: 80),
            styleMask: [.titled],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        let field = BrowserCommandNSTextField(frame: NSRect(x: 0, y: 0, width: 260, height: 28))
        field.focusPermission = { false }
        window.contentView?.addSubview(field)
        defer {
            window.makeFirstResponder(nil)
            window.close()
        }
        #expect(window.makeFirstResponder(field))
        let editor = try #require(field.currentEditor() as? NSTextView)
        let suffix = ".example/" + String(repeating: "a-long-section/", count: 20)
        let address = "café" + suffix
        field.syncCommandPresentation(
            text: "cafe\u{301}",
            previewDisplayText: address,
            inlineCompletionSuffix: suffix,
            shouldFocus: true,
            focusRequestID: 0,
            fontSize: 22,
            selectAllOnFocus: false,
        )
        // Simulate the field editor revealing the end of its selection after textDidChange.
        editor.scrollRangeToVisible(NSRange(location: address.utf16.count, length: 0))
        #expect(editor.visibleRect.minX > field.bounds.width)
        try await waitUntil { editor.visibleRect.minX < 5 }
        #expect(editor.string == address)
        #expect(editor.selectedRange() == NSRange(location: 4, length: suffix.utf16.count))
        editor.insertText("z", replacementRange: editor.selectedRange())
        #expect(editor.string == "caféz")
    }

    @Test func unrelatedRefreshPreservesSelectionAndAcceptingPreviewCollapsesOnlyItsSuffix() throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 500, height: 100),
            styleMask: [.titled],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        let field = BrowserCommandNSTextField(frame: NSRect(x: 0, y: 0, width: 300, height: 28))
        field.focusPermission = { false }
        field.stringValue = "abcdef"
        window.contentView = field
        defer { window.makeFirstResponder(nil)
            window.contentView = nil
            window.close()
        }
        #expect(window.makeFirstResponder(field))
        let editor = try #require(field.currentEditor() as? NSTextView)
        editor.setSelectedRange(NSRange(location: 2, length: 2))
        field.syncCommandPresentation(
            text: "abcdef",
            previewDisplayText: nil,
            inlineCompletionSuffix: nil,
            shouldFocus: true,
            focusRequestID: 1,
            fontSize: 22,
            selectAllOnFocus: false,
        )
        #expect(editor.selectedRange() == NSRange(location: 2, length: 2))
        field.syncCommandPresentation(
            text: "abc",
            previewDisplayText: "abcdef",
            inlineCompletionSuffix: "def",
            shouldFocus: true,
            focusRequestID: 1,
            fontSize: 22,
            selectAllOnFocus: false,
        )
        #expect(editor.selectedRange() == NSRange(location: 3, length: 3))
        field.syncCommandPresentation(
            text: "abcdef",
            previewDisplayText: nil,
            inlineCompletionSuffix: nil,
            shouldFocus: true,
            focusRequestID: 1,
            fontSize: 22,
            selectAllOnFocus: false,
        )
        #expect(editor.selectedRange() == NSRange(location: 6, length: 0))
    }

    @Test func suggestionRefreshDoesNotReplaceActiveInputMethodComposition() throws {
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 500, height: 100),
            styleMask: [.titled],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        let field = BrowserCommandNSTextField(frame: NSRect(x: 0, y: 0, width: 300, height: 28))
        field.focusPermission = { false }
        window.contentView = field
        defer { window.makeFirstResponder(nil)
            window.contentView = nil
            window.close()
        }
        #expect(window.makeFirstResponder(field))
        let editor = try #require(field.currentEditor() as? NSTextView)
        editor.setMarkedText(
            "に",
            selectedRange: NSRange(location: 1, length: 0),
            replacementRange: NSRange(location: NSNotFound, length: 0),
        )
        #expect(editor.hasMarkedText())
        field.syncCommandPresentation(
            text: "に",
            previewDisplayText: "日本",
            inlineCompletionSuffix: nil,
            shouldFocus: true,
            focusRequestID: 1,
            fontSize: 22,
            selectAllOnFocus: false,
        )
        #expect(editor.string == "に")
        #expect(editor.hasMarkedText())
        editor.unmarkText()
    }

    @Test func typingOverACompletionKeepsItInTheSameKeystroke() throws {
        let page = BrowserCommandSuggestion(
            kind: .history,
            displayText: "Shopify",
            detailText: "shopify.com",
            resolvedURLString: "https://shopify.com",
        )
        let model = BrowserCommandBarModel(
            suggestionProvider: FakeSuggestionProvider(suggestionsByQuery: [:]),
            suggestionDebounceNanoseconds: 0,
            localSuggestionProvider: { query, _ in "shopify.com".hasPrefix(query) ? [page] : [] },
            remoteSuggestionsEnabledProvider: { false },
            submitHandler: { _ in },
        )
        let view = BrowserCommandBarNSView(model: model, faviconCache: BrowserFaviconCache(dataLoader: { _ in nil }))
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1000, height: 700),
            styleMask: [.titled],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        view.frame = NSRect(x: 0, y: 0, width: 1000, height: 700)
        window.contentView = view
        defer { window.makeFirstResponder(nil)
            window.contentView = nil
            window.close()
        }
        model.present()
        view.queryField.focusPermission = { false }
        #expect(window.makeFirstResponder(view.queryField))
        let editor = try #require(view.queryField.currentEditor() as? NSTextView)
        // An address completes from the second letter. No run loop pass
        // between the keys: the field must already show the completion when
        // the key's event ends, or it draws without it once.
        editor.insertText("s", replacementRange: editor.selectedRange())
        for (typed, key) in [(2, "h"), (3, "o"), (4, "p")] {
            editor.insertText(key, replacementRange: editor.selectedRange())
            #expect(editor.string == "shopify.com", "\(key): \(editor.string)")
            #expect(editor.selectedRange() == NSRange(location: typed, length: 11 - typed))
        }
    }

    @Test func shortSuggestionTitlesAndShortcutBadgesFitWithoutEllipses() throws {
        let row = BrowserCommandSuggestionNSView(frame: NSRect(x: 0, y: 0, width: 704, height: 42))
        row.update(
            suggestion: .init(kind: .search, displayText: "find", shortcut: BrowserKeyboardShortcut("f")),
            selected: true,
            favicon: nil,
        )
        row.layoutSubtreeIfNeeded()
        func descendants(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(descendants) }
        for label in descendants(row).compactMap({ $0 as? NSTextField })
            where ["find", "⌘F"].contains(label.stringValue)
        {
            let drawingRect = try #require(label.cell).drawingRect(forBounds: label.bounds)
            let width = try (label.stringValue as NSString).size(withAttributes: [.font: #require(label.font)]).width
            #expect(drawingRect.width >= ceil(width))
            #expect(row.bounds.contains(label.convert(label.bounds, to: row)))
        }
        #expect(row.title == "find")
    }

    /// A row the pointer was on when it left the list hears no mouse-exited: the table hands it out again for
    /// another row, or the bar closes on a click on it. It must not come back lit with the pointer elsewhere.
    @Test func aSuggestionRowLeavingTheListEndsItsHover() throws {
        let row = BrowserCommandSuggestionNSView()
        let event = try #require(NSEvent.mouseEvent(
            with: .mouseMoved, location: .zero, modifierFlags: [], timestamp: 1,
            windowNumber: 0, context: nil, eventNumber: 1, clickCount: 0, pressure: 0,
        ))
        row.mouseEntered(with: event)
        #expect(row.hovered)
        row.prepareForReuse()
        #expect(!row.hovered, "A reused row starts without hover")
        row.mouseEntered(with: event)
        row.viewDidHide()
        #expect(!row.hovered, "A hidden row ends its hover")
        row.mouseEntered(with: event)
        row.viewDidMoveToWindow()
        #expect(!row.hovered, "A row out of its window ends its hover")
        row.mouseEntered(with: event)
        row.mouseExited(with: event)
        #expect(!row.hovered)
    }

    @Test func alreadyPresentedCompactEditorStillRequestsInitialSelectAll() {
        let model = BrowserCommandBarModel(suggestionProvider: FakeSuggestionProvider(), submitHandler: { _ in })
        model.present(initialQuery: "https://example.com")
        let view = BrowserCommandBarNSView(model: model)
        view.configure(
            blockedLeadingInset: 0,
            style: .compact(anchorFrame: nil, sidebarWidth: 240, matchesAnchorWidth: false),
            faviconCandidate: nil,
        )
        #expect(view.queryField.selectAllOnFocus)
        #expect(view.queryField.focusSelectionRequestID == model.focusRequestID)
    }

    @Test func keyboardSelectionRevealsRowsWithoutCenteringOrLeavingABottomGap() async throws {
        let suggestions = (0..<9).map { "browser suggestion \($0)" }
        let model = BrowserCommandBarModel(
            suggestionProvider: FakeSuggestionProvider(suggestionsByQuery: ["browser": suggestions]),
            suggestionDebounceNanoseconds: 0, submitHandler: { _ in },
        )
        let view = BrowserCommandBarNSView(model: model, faviconCache: BrowserFaviconCache(dataLoader: { _ in nil }))
        view.frame = NSRect(x: 0, y: 0, width: 1000, height: 700)
        model.present(initialQuery: "browser")
        await model.waitForPendingSuggestionLoad()
        try await waitUntil { view.displayedSuggestions == model.suggestions }
        view.layoutSubtreeIfNeeded()
        func descendants(_ view: NSView) -> [NSView] { view.subviews.flatMap { [$0] + descendants($0) } }
        let scroll = try #require(descendants(view).compactMap { $0 as? NSScrollView }.first)
        let table = try #require(scroll.documentView as? NSTableView)
        let initialOrigin = scroll.contentView.bounds.minY
        model.moveSelection(by: 2)
        try await waitUntil { table.selectedRow == model.selectedSuggestionIndex }
        view.layoutSubtreeIfNeeded()
        #expect(scroll.contentView.bounds.minY == initialOrigin)
        model.moveSelection(by: 100)
        try await waitUntil { table.selectedRow == model.selectedSuggestionIndex }
        view.layoutSubtreeIfNeeded()
        let last = table.rect(ofRow: table.numberOfRows - 1)
        let viewport = scroll.contentView.bounds
        #expect(viewport.contains(last.insetBy(dx: 1, dy: 1)))
        #expect(viewport.maxY - last.maxY <= 1)
    }

    @Test func noRowPastTheVisibleOnesShowsAtRest() async throws {
        let suggestions = (0..<9).map { "browser suggestion \($0)" }
        let model = BrowserCommandBarModel(
            suggestionProvider: FakeSuggestionProvider(suggestionsByQuery: ["browser": suggestions]),
            suggestionDebounceNanoseconds: 0, submitHandler: { _ in },
        )
        let view = BrowserCommandBarNSView(model: model, faviconCache: BrowserFaviconCache(dataLoader: { _ in nil }))
        view.frame = NSRect(x: 0, y: 0, width: 1000, height: 700)
        model.present(initialQuery: "browser")
        await model.waitForPendingSuggestionLoad()
        try await waitUntil { view.displayedSuggestions == model.suggestions }
        view.layoutSubtreeIfNeeded()
        func descendants(_ view: NSView) -> [NSView] { view.subviews.flatMap { [$0] + descendants($0) } }
        let scroll = try #require(descendants(view).compactMap { $0 as? NSScrollView }.first)
        let table = try #require(scroll.documentView as? NSTableView)
        let visible = BrowserCommandBarModel.maximumVisibleSuggestions
        try #require(table.numberOfRows > visible)
        let viewport = scroll.contentView.bounds
        #expect(table.rect(ofRow: visible - 1).maxY == viewport.maxY)
        #expect(table.rect(ofRow: visible).minY >= viewport.maxY)
    }

    @Test(arguments: [0, 1, 3])
    func keyboardSelectionKeepsFullyVisibleSuggestionsInPlace(providerSuggestionCount: Int) async throws {
        let suggestions = (0..<providerSuggestionCount).map { "browser suggestion \($0)" }
        let model = BrowserCommandBarModel(
            suggestionProvider: FakeSuggestionProvider(suggestionsByQuery: ["browser": suggestions]),
            suggestionDebounceNanoseconds: 0, submitHandler: { _ in },
        )
        let view = BrowserCommandBarNSView(model: model, faviconCache: BrowserFaviconCache(dataLoader: { _ in nil }))
        view.frame = NSRect(x: 0, y: 0, width: 1000, height: 700)
        model.present(initialQuery: "browser")
        await model.waitForPendingSuggestionLoad()
        try await waitUntil { view.displayedSuggestions == model.suggestions }
        try #require((2...BrowserCommandBarModel.maximumVisibleSuggestions).contains(model.suggestions.count))
        view.layoutSubtreeIfNeeded()
        func descendants(_ view: NSView) -> [NSView] { view.subviews.flatMap { [$0] + descendants($0) } }
        let scroll = try #require(descendants(view).compactMap { $0 as? NSScrollView }.first)
        let table = try #require(scroll.documentView as? NSTableView)
        let initialOrigin = scroll.contentView.bounds.minY
        for _ in 1..<model.suggestions.count {
            model.moveSelection(by: 1)
            try await waitUntil { table.selectedRow == model.selectedSuggestionIndex }
            view.layoutSubtreeIfNeeded()
            #expect(scroll.contentView.bounds.minY == initialOrigin)
        }
        // The rows fill the scroll view, which lies the list's inset inside the panel's list area.
        let viewport = scroll.contentView.bounds
        #expect(table.rect(ofRow: 0).minY == viewport.minY)
        #expect(table.rect(ofRow: table.numberOfRows - 1).maxY == viewport.maxY)
    }

    // MARK: Private

    private func waitUntil(_ predicate: () -> Bool) async throws {
        for _ in 0..<100 {
            if predicate() {
                return
            }
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(predicate())
    }
}
