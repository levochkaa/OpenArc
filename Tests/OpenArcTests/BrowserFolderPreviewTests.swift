// BrowserFolderPreviewTests.swift

import AppKit
import Testing

// MARK: - BrowserFolderPreviewTests

@Suite(.serialized)
@MainActor struct BrowserFolderPreviewTests {
    @Test func aFolderPreviewListsItsTabsAndSubfoldersInSidebarOrder() {
        let f = SidebarDragFixture(
            pinned: [("a", "outer"), ("b", "inner"), ("c", nil)],
            temporary: ["x"],
            folders: [
                .init(id: "outer", spaceID: "s", title: "Outer", isExpanded: false),
                .init(id: "inner", spaceID: "s", parentFolderID: "outer", title: "Inner", isExpanded: false),
            ],
        )
        let state = BrowserNativeSidebarState(model: f.model, snapshot: f.model.sidebarSnapshot, sidebarWidth: 240)
        let items = state.folderPreviewItems(folderID: "outer")
        #expect(items.map(\.title) == ["a", "b"])
        #expect(state.folderPreviewItems(folderID: "missing").isEmpty)
    }

    @Test func thePreviewFiltersAndSelectsFromTheKeyboard() {
        let items = ["Mail", "Calendar", "Docs"].map {
            BrowserFolderPreviewItem(
                id: $0,
                title: $0,
                urlString: "https://\($0.lowercased()).example",
                faviconURL: nil,
            )
        }
        let panel = BrowserFolderPreviewPanel(items: items)
        defer { panel.orderOut(nil) }
        #expect(panel.preferredSize.height == BrowserFolderPreviewPanel.size(forRowCount: 3).height)
        var selected = [String]()
        panel.onSelect = { selected.append($0) }
        panel.searchField.stringValue = "cal"
        panel.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: panel.searchField))
        #expect(panel.visibleItems.map(\.id) == ["Calendar"])
        let editor = NSTextView()
        #expect(panel.control(
            panel.searchField,
            textView: editor,
            doCommandBy: #selector(NSResponder.insertNewline(_:)),
        ))
        #expect(selected == ["Calendar"])

        panel.searchField.stringValue = ""
        panel.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: panel.searchField))
        _ = panel.control(panel.searchField, textView: editor, doCommandBy: #selector(NSResponder.moveDown(_:)))
        #expect(panel.selectedIndex == 1)
        var cancelled = false
        panel.onCancel = { cancelled = true }
        _ = panel.control(panel.searchField, textView: editor, doCommandBy: #selector(NSResponder.cancelOperation(_:)))
        #expect(cancelled)
    }

    @Test func thePreviewOpensBesideTheRowOnThePageSide() throws {
        let window = NSWindow(
            contentRect: NSRect(x: 200, y: 200, width: 1000, height: 700),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let row = NSView(frame: NSRect(x: 10, y: 500, width: 200, height: 30))
        window.contentView?.addSubview(row)
        let size = NSSize(width: 280, height: 120)
        let frame = BrowserFolderPreviewCoordinator.frame(for: size, beside: row)
        let rowFrame = window.convertToScreen(row.convert(row.bounds, to: nil))
        #expect(frame.minX >= rowFrame.maxX, "A left sidebar opens the preview to the right")
        #expect(frame.size == size)

        let coordinator = BrowserFolderPreviewCoordinator()
        coordinator.items = { _ in [BrowserFolderPreviewItem(
            id: "t",
            title: "T",
            urlString: "https://t.example",
            faviconURL: nil,
            subtitle: "1 hour ago",
        )] }
        coordinator.name = { _ in "Work" }
        coordinator.show(folderID: "f", beside: row)
        let panel = try #require(coordinator.panel)
        #expect(panel.parent === window)
        let editor = panel.firstResponder as? NSTextView
        #expect(
            panel.firstResponder === panel.searchField || editor?.delegate === panel.searchField,
            "Typing goes to the search at once",
        )
        #expect(panel.searchField.placeholderString == String(
            format: BrowserStrings.folderPreviewSearchNamedPlaceholder,
            "Work",
        ))
        #expect(
            panel.preferredSize.height == BrowserFolderPreviewPanel.size(
                forRowCount: 1,
                rowHeight: BrowserFolderPreviewPanel.twoLineRowHeight,
            )
            .height,
            "A second line makes the rows taller",
        )
        #expect(!panel.hasQuery)
        #expect(coordinator.shownFolderID == "f")
        coordinator.isEnabled = { false }
        coordinator.dismiss()
        coordinator.show(folderID: "f", beside: row)
        #expect(coordinator.panel == nil, "Turned off in Settings")
    }

    @Test func passingOverAnotherFolderStillHidesThePreview() async throws {
        let window = NSWindow(
            contentRect: NSRect(x: 200, y: 200, width: 1000, height: 700),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let rowA = NSView(frame: NSRect(x: 10, y: 500, width: 200, height: 30))
        let rowB = NSView(frame: NSRect(x: 10, y: 460, width: 200, height: 30))
        window.contentView?.addSubview(rowA)
        window.contentView?.addSubview(rowB)
        let coordinator = BrowserFolderPreviewCoordinator()
        coordinator.items = { id in
            [BrowserFolderPreviewItem(id: id, title: id, urlString: "https://\(id).example", faviconURL: nil)]
        }
        defer { coordinator.dismiss() }

        coordinator.show(folderID: "a", beside: rowA)
        coordinator.rowHoverChanged(folderID: "a", row: rowA, hovered: false)
        coordinator.rowHoverChanged(folderID: "b", row: rowB, hovered: true)
        coordinator.rowHoverChanged(folderID: "b", row: rowB, hovered: false)
        try await Task.sleep(for: .milliseconds(450))
        #expect(coordinator.panel == nil, "Sweeping across folder B still hides A's preview")

        coordinator.show(folderID: "a", beside: rowA)
        coordinator.rowHoverChanged(folderID: "a", row: rowA, hovered: false)
        coordinator.rowHoverChanged(folderID: "b", row: rowB, hovered: true)
        try await Task.sleep(for: .milliseconds(800))
        #expect(coordinator.shownFolderID == "b", "Resting on B replaces A's preview after it hides")
    }
}

// MARK: - BrowserFolderCopyAllLinksTests

@Suite(.serialized)
@MainActor struct BrowserFolderCopyAllLinksTests {
    @Test func copyAllLinksPutsEveryTabOfTheFolderOnItsOwnLine() {
        let f = SidebarDragFixture(
            pinned: [("one", "folder"), ("two", "folder"), ("out", nil)],
            folders: [.init(id: "folder", spaceID: "s", title: "Folder")],
        )
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }
        f.model.pasteboard = pasteboard
        var notes = [String]()
        var items = [String]()
        f.model.onCopiedLinks = { title, item in
            notes.append(title)
            items.append(item)
        }
        #expect(f.model.copyAllLinks(inFolderID: "folder"))
        #expect(pasteboard.string(forType: .string) == "https://one.example\nhttps://two.example")
        #expect(!f.model.copyAllLinks(inFolderID: "missing"))
        #expect(notes.count == 1)
        #expect(f.model.copyAllLinksAsMarkdown(inFolderID: "folder"))
        #expect(notes.count == 2)
        #expect(notes.first == notes.last)
        #expect(notes.first == "Copied URLs")
        #expect(items.first == "https://one.example\nhttps://two.example")
        #expect(items.last == pasteboard.string(forType: .string))
    }
}

// MARK: - BrowserCopyURLNoteTests

@Suite(.serialized)
@MainActor struct BrowserCopyURLNoteTests {
    @Test func shareUsesTheSameCleanAddressAsTheClipboard() {
        let f = SidebarDragFixture()
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }
        f.model.pasteboard = pasteboard
        let original = "https://example.com/page?utm_source=mail&q=1"
        let clean = "https://example.com/page?q=1"
        var noted = [URL]()
        f.model.onCopiedCurrentURL = { _ in Issue.record("Expected the note about tracking parameters") }
        f.model.onCopiedCleanURL = { noted.append($0) }
        #expect(!f.model.copyPageLink(""))
        #expect(f.model.copyPageLink(original))
        #expect(pasteboard.string(forType: .string) == clean)
        #expect(f.model.copyPageLink(original, markdownTitle: "Page"))
        #expect(pasteboard.string(forType: .string) == "[Page](\(clean))")
        #expect(noted.map(\.absoluteString) == [clean, clean])
    }

    @Test func copyURLFromTheMenuCopiesAndAsksForTheNote() {
        let f = SidebarDragFixture()
        f.model.selectTab(id: f.id("x"))
        let pasteboard = NSPasteboard.withUniqueName()
        defer { pasteboard.releaseGlobally() }
        f.model.pasteboard = pasteboard
        var noted = [URL]()
        f.model.onCopiedCurrentURL = { noted.append($0) }
        #expect(f.model.copyCurrentURLWithNote())
        #expect(pasteboard.string(forType: .string) == "https://x.example")
        #expect(noted.map(\.absoluteString) == ["https://x.example"])
    }
}

// MARK: - BrowserImportPasswordsCommandTests

@Suite(.serialized)
@MainActor struct BrowserImportPasswordsCommandTests {
    @Test func importPasswordsFromAFieldsMenuOpensTheImport() {
        let f = SidebarDragFixture(temporary: ["x"])
        var opened = 0
        f.model.onImportFromBrowser = { _ in opened += 1 }
        f.driver.onPageContextCommand?(.importPasswords, "")
        #expect(opened == 1)
    }
}

// MARK: - BrowserCertificateChainTests

@Suite(.serialized)
@MainActor struct BrowserCertificateChainTests {
    @Test func onlyASecurePageHasACertificateToShow() throws {
        let f = SidebarDragFixture(temporary: ["x"])
        f.driver.certificateChain = [Data([0x30, 0x01])]
        let id = try #require(f.model.selectedTabID)
        f.driver.emitUpdate(id: id, urlString: "http://plain.example")
        #expect(f.model.certificateChainOfSelectedTab().isEmpty, "A plain connection has no certificate")
        f.driver.emitUpdate(id: id, urlString: "https://secure.example")
        #expect(f.model.certificateChainOfSelectedTab() == [Data([0x30, 0x01])])
    }
}

// MARK: - BrowserCloseSelectionTests

@Suite(.serialized)
@MainActor struct BrowserCloseSelectionTests {
    @Test func closingTheSelectedTabGoesBackToTheTabSelectedBefore() {
        let f = SidebarDragFixture(temporary: ["x", "y", "z", "w"])
        f.driver.automaticallyConfirmsCloseRequests = true
        f.model.selectTab(id: f.id("x"))
        f.model.selectTab(id: f.id("z"))
        let x = f.id("x"), y = f.id("y")
        #expect(f.model.archiveSelectedTab())
        #expect(f.model.selectedTabID == x, "The tab selected before, not a neighbor of z")

        f.model.selectTab(id: y)
        #expect(f.model.archiveSelectedTab())
        #expect(f.model.selectedTabID == x)
    }
}

// MARK: - BrowserCommandBarRecentTabsTests

@Suite(.serialized)
@MainActor struct BrowserCommandBarRecentTabsTests {
    @Test func anEmptyCommandBarListsRecentTabsOfEverySpaceNamingTheOthers() throws {
        let f = SidebarDragFixture(temporary: ["x", "y"])
        let otherSpaceTab = f.id("y")
        let firstSpace = try #require(f.model.selectedSpaceID)
        f.model.createNewSpace()
        let secondSpace = try #require(f.model.selectedSpaceID)
        #expect(secondSpace != firstSpace)
        f.model.selectSpace(id: firstSpace)
        f.model.selectTab(id: f.id("x"))
        #expect(f.model.moveTabToSpace(id: otherSpaceTab, spaceID: secondSpace))

        f.model.presentCommandBar()
        let suggestions = f.model.commandBarModel.suggestions
        let other = try #require(suggestions.first { $0.tabID == otherSpaceTab })
        #expect(other.spaceTitle == f.model.spaces.first { $0.id == secondSpace }?.title)
        #expect(!suggestions.contains { $0.tabID == f.id("x") }, "Not the tab on screen")
    }
}

// MARK: - BrowserLittleWindowBarSuggestionsTests

@Suite(.serialized)
@MainActor struct BrowserLittleWindowBarSuggestionsTests {
    @Test func theSmallWindowBarOffersTabsAsPagesToOpenThere() throws {
        let f = SidebarDragFixture(temporary: ["x", "y"])
        f.model.selectTab(id: f.id("x"))
        let bar = f.model.littleWindowCommandBarModel

        bar.present()
        let urls = bar.suggestions.map(\.resolvedURLString)
        let onScreen = try #require(f.model.tabs.first { $0.id == f.id("x") })
        #expect(urls.contains(onScreen.urlString), "The tab on screen is offered too")
        #expect(bar.suggestions.allSatisfy { $0.kind != .openTab && $0.tabIDs.isEmpty }, "Nothing switches tabs")

        let page = BrowserChromeModel.pageSuggestion(forTabSuggestion: BrowserCommandSuggestion(
            kind: .openTab,
            displayText: "Example Domain",
            resolvedURLString: "https://example.com/",
            tabIDs: ["t"],
        ))
        #expect(page.kind == .history && page.tabIDs.isEmpty && page.resolvedURLString == "https://example.com/")
        #expect(page.detailText == BrowserURLDisplayFormatter.displayString(for: "https://example.com/"))
        bar.dismiss()
    }
}

// MARK: - BrowserOpenLocationPlacementTests

@Suite(.serialized)
@MainActor struct BrowserOpenLocationPlacementTests {
    @Test func commandLCentersTheAddressBarAndAClickAnchorsIt() {
        let f = SidebarDragFixture(temporary: ["x"])
        f.model.selectTab(id: f.id("x"))
        f.model.presentCurrentPageCommandBar(centered: true)
        #expect(f.model.currentPageCommandBarModel.isPresented)
        #expect(f.model.isCurrentPageCommandBarCentered, "Command-L: centered like New Tab")
        f.model.currentPageCommandBarModel.dismiss()
        f.model.presentCurrentPageCommandBar()
        #expect(!f.model.isCurrentPageCommandBarCentered, "A click on the address: at the address")
        f.model.currentPageCommandBarModel.dismiss()
    }
}

// MARK: - BrowserDownloadOnlyTabTests

@Suite(.serialized)
@MainActor struct BrowserDownloadOnlyTabTests {
    @Test func aTodayTabThatOnlyDownloadedClosesAndTheEarlierSplitComesBack() throws {
        let f = SidebarDragFixture()
        let x = f.id("x"), y = f.id("y")
        #expect(f.model.openInSplitView(tabID: x, anchorTabID: y))
        let previous = try #require(f.model.selectedTabID)
        let url = try #require(URL(string: "https://files.example/report"))
        f.model.openURLInNewTab(url, atTop: true)
        f.driver.flushPendingCreateEvents()
        let download = try #require(f.model.selectedTabID)
        #expect(download != previous)
        f.driver.onTabUpdated?(download, nil, "about:blank", nil)
        f.driver.onDownloadWithoutPage?(download)
        f.driver.onTabCreated?(download, "Late", url.absoluteString, true)
        #expect(!f.model.tabs.contains { $0.id == download })
        #expect(f.model.selectedTabID == previous)
        #expect(f.model.splitGroup(containingTabID: x) != nil)
        #expect(f.model.archiveRevision == 0)
    }

    @Test func aDownloadCanReturnToAFavorite() throws {
        let f = SidebarDragFixture(apps: ["app"])
        f.model.selectTab(id: f.id("app"))
        f.driver.flushPendingCreateEvents()
        let favorite = f.id("app")
        try f.model.openURLInNewTab(#require(URL(string: "https://files.example/report")))
        f.driver.flushPendingCreateEvents()
        let download = try #require(f.model.selectedTabID)
        #expect(download != favorite)
        f.driver.onDownloadWithoutPage?(download)
        #expect(f.model.selectedTabID == favorite)
    }

    @Test func aRestoredTabAndAnExistingBlankTabStay() throws {
        let f = SidebarDragFixture()
        let restored = f.id("x")
        f.driver.onDownloadWithoutPage?(restored)
        #expect(f.model.tabs.contains { $0.id == restored })
        try f.model.openURLInNewTab(#require(URL(string: "about:blank")))
        f.driver.flushPendingCreateEvents()
        let blank = try #require(f.model.selectedTabID)
        f.driver.onDownloadWithoutPage?(blank)
        #expect(f.model.selectedTabID == blank)
    }

    @Test func aLateDownloadDoesNotCloseAReusedOrRenamedTab() throws {
        let f = SidebarDragFixture()
        let url = try #require(URL(string: "https://files.example/report"))
        f.model.openURLInNewTab(url)
        f.driver.flushPendingCreateEvents()
        let reused = try #require(f.model.selectedTabID)
        f.model.navigateTab(id: reused, toURLString: "https://forms.example/")
        f.driver.onDownloadWithoutPage?(reused)
        #expect(f.model.selectedTabID == reused)
        f.model.openURLInNewTab(url)
        f.driver.flushPendingCreateEvents()
        let named = try #require(f.model.selectedTabID)
        f.model.setUserTitleOverride("Keep", forTabID: named)
        f.driver.onDownloadWithoutPage?(named)
        #expect(f.model.selectedTabID == named)
    }

    @Test func finishingInTheBackgroundKeepsTheCurrentSelection() throws {
        let f = SidebarDragFixture()
        try f.model.openURLInNewTab(#require(URL(string: "https://files.example/report")))
        f.driver.flushPendingCreateEvents()
        let download = try #require(f.model.selectedTabID)
        let current = f.id("y")
        f.model.selectTab(id: current)
        f.driver.onDownloadWithoutPage?(download)
        #expect(!f.model.tabs.contains { $0.id == download })
        #expect(f.model.selectedTabID == current)
    }

    @Test func aPinnedTabThatDownloadsStays() {
        let f = SidebarDragFixture(pinned: [("a", nil)], temporary: ["x"])
        f.model.selectTab(id: f.id("a"))
        f.driver.onDownloadWithoutPage?(f.id("a"))
        #expect(f.model.tabs.contains { $0.id == f.id("a") })
    }
}

// MARK: - BrowserFolderDropTargetIconTests

@MainActor struct BrowserFolderDropTargetIconTests {
    @Test func aClosedFolderOpensItsIconWhileATabIsHeldOverIt() {
        let row = BrowserNativeSidebarRowNSView()
        let folder = BrowserChromeModel.PinnedTabFolder(
            id: "f", spaceID: "s", title: "Drop", isExpanded: false,
        )
        row.update(folder: folder, renaming: false, indentLevel: 0, dropTargeted: false, isResizing: false, resetID: 0)
        #expect(!row.folderIcon.isTilted)
        row.setDropHighlighted(true)
        #expect(row.folderIcon.isTilted, "Held over, it opens")
        row.setDropHighlighted(false)
        #expect(!row.folderIcon.isTilted, "And closes again when the tab leaves")
        var open = folder
        open.isExpanded = true
        row.update(folder: open, renaming: false, indentLevel: 0, dropTargeted: false, isResizing: false, resetID: 0)
        row.setDropHighlighted(true)
        row.setDropHighlighted(false)
        #expect(row.folderIcon.isTilted, "An expanded folder stays open")
    }
}
