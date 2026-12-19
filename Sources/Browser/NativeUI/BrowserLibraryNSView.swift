// BrowserLibraryNSView.swift

import AppKit
import Combine
import UniformTypeIdentifiers

// MARK: - BrowserLibrarySection

enum BrowserLibrarySection: String, CaseIterable {
    case media
    case downloads
    case easels
    case spaces
    case boosts
    case archive
    case mobile

    // MARK: Internal

    var title: String {
        switch self {
        case .media: BrowserStrings.libraryMedia
        case .downloads: BrowserStrings.libraryDownloads
        case .easels: BrowserStrings.libraryEasels
        case .spaces: BrowserStrings.librarySpaces
        case .boosts: BrowserStrings.libraryBoosts
        case .archive: BrowserStrings.libraryArchive
        case .mobile: BrowserStrings.libraryMobile
        }
    }

    var symbol: String {
        switch self {
        case .media: "photo.on.rectangle"
        case .downloads: "arrow.down.circle"
        case .easels: "scribble.variable"
        case .spaces: "square.on.square"
        case .boosts: "paintbrush.pointed"
        case .archive: "archivebox"
        case .mobile: "iphone"
        }
    }

    /// The column's icon; Easels and Boosts draw their own.
    var iconSymbol: String {
        switch self {
        case .media: "photo.on.rectangle.angled"
        case .spaces: "rectangle.portrait.on.rectangle.portrait.angled"
        default: symbol
        }
    }
}

// MARK: - BrowserLibraryLayout

enum BrowserLibraryLayout {
    static let width: CGFloat = 417
    static let columnWidth: CGFloat = 112
    static let sectionX: CGFloat = 8
    /// The list beside the column sits a little darker than the window.
    static let listShade = NSColor.black.withAlphaComponent(0.15)
    static let sectionSize = NSSize(width: 97, height: 80)
    static let sectionStride: CGFloat = 100
    static let searchX: CGFloat = 120
    static let searchHeight: CGFloat = 36
    static let searchCornerRadius: CGFloat = 12
    static let filterWidth: CGFloat = 73
    static let spaceCardWidth: CGFloat = 240
    /// Space cards start this far after the column, this far apart, and this far from the
    /// top and bottom; the new Space button follows the last one.
    static let spaceCardLeading: CGFloat = 28
    static let spaceCardGap: CGFloat = 24
    static let spaceCardVerticalInset: CGFloat = 48
    static let newSpaceButtonSize: CGFloat = 32
    static let newSpaceButtonLeading: CGFloat = 31.5
    static let newSpaceButtonTrailing: CGFloat = 36.5
    static let spaceCardCornerRadius: CGFloat = 12
    /// A held card is this faint where it may not be dropped.
    static let spaceCardRefusedOpacity: CGFloat = 0.5
    /// A held card this near the strip's side edge scrolls the cards, up to this fast.
    static let spaceDragScrollEdge: CGFloat = 32
    static let spaceDragScrollSpeed: CGFloat = 480
    /// The lists start under the search field.
    static let listTop: CGFloat = 56
    static let rowHeight: CGFloat = 56
    static let headerHeight: CGFloat = 27
    static let mediaTileSize: CGFloat = 132
    static let mediaTileGap: CGFloat = 16

    /// The first window control's corner: lower and further in than on the sidebar.
    static let windowControlsOrigin = CGPoint(x: 16, y: 21)

    /// Spaces show only as wide as their cards and the new Space button, after the
    /// column of sections.
    static func spacesWidth(spaceCount: Int) -> CGFloat {
        columnWidth + spaceCardLeading + CGFloat(spaceCount) * (spaceCardWidth + spaceCardGap) - spaceCardGap
            + newSpaceButtonLeading + newSpaceButtonSize + newSpaceButtonTrailing
    }

    /// The strip of Space cards, as the core measures a held card's place along it.
    static func spaceStrip(count: Int) -> CoreSpaceStrip {
        CoreSpaceStrip(leading: spaceCardLeading, cardWidth: spaceCardWidth, gap: spaceCardGap, count: UInt32(count))
    }

    /// Where the card at a place starts along the strip.
    static func spaceCardX(place: Int) -> CGFloat {
        spaceCardLeading + CGFloat(place) * (spaceCardWidth + spaceCardGap)
    }
}

// MARK: - BrowserLibraryNSView

/// Replaces the sidebar with sections of saved things: media, downloads, Spaces,
/// archived tabs and the tabs open on phones and tablets, beside the page. Spaces
/// are as wide as their cards.
final class BrowserLibraryNSView: NSView, NSTextFieldDelegate {
    // MARK: Private

    private enum Row {
        case header(String)
        case item(BrowserLibraryRowContent)
        case tile(URL)
        case easel(BrowserLibraryEaselContent)

        /// What a row shows; a download's file icon follows its name.
        var signature: [AnyHashable?] {
            switch self {
            case .header(let title): ["header", title]
            case .item(let content): [
                    "item",
                    content.identity,
                    content.title,
                    content.detail,
                    content.faviconPageURL,
                    content.faviconImage.map(ObjectIdentifier.init),
                    content.fileIcon != nil,
                    content.progress,
                    content.isOn,
                ]
            case .tile(let url): ["tile", url]
            case .easel(let easel): ["easel", easel.id, easel.title]
            }
        }
    }

    /// The archive store hands out at most this many entries at a time.
    private static let archivePageSize = 100
    private static let archiveMaximumCount = 500

    // MARK: Internal

    override var isFlipped: Bool { true }

    /// Set while a hidden Library skipped a refresh; it refreshes as it shows again.
    private(set) var hasDeferredRefresh = false
    /// How many times the list's row views were built, for tests.
    private(set) var documentBuildCount = 0
    /// Taps the trackpad as a held Space's card takes a new place.
    var performSpaceDragTick: () -> Void = {
        NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
    }

    private let model: BrowserChromeModel
    private let listBackground = BrowserNativeSurface()
    /// The column of sections lightens toward its edge and ends in a thin light line,
    /// so it stands over the list beside it.
    private let columnShade = BrowserLibraryColumnShade()
    private var sectionButtons = [BrowserLibrarySection: BrowserLibrarySectionButton]()
    private let windowControls = BrowserWindowControlsHostView()
    private let backButton = BrowserNativeChromeButton(
        symbol: "arrow.left",
        title: BrowserStrings.libraryBack,
        style: .sidebarNavigation,
        pressEffect: .left,
        action: {},
    )
    private let searchPill = BrowserNativeSurface()
    private let searchIcon = NSImageView()
    private let searchField = NSTextField()
    private let filterPill = BrowserNativeSurface()
    private let filterButton = NSPopUpButton(frame: .zero, pullsDown: true)
    private let scroll = BrowserLibraryScrollView()
    private let document = BrowserLibraryDocument()
    private let spacesScroll = BrowserLibraryScrollView()
    private let spacesDocument = BrowserLibraryDocument()
    private let emptyState = BrowserLibraryEmptyState()
    /// Model changes refresh the view once per run loop pass.
    private lazy var coalescedRefresh = BrowserCoalescedRefresh { [weak self] in self?.refresh() }
    private var shownSection: BrowserLibrarySection?
    private var shownDownloadLaunchID: String?
    private var filter: String?
    private var mobileDevices = [CoreMobileTabGroup]()
    private var rows = [Row]() {
        didSet { rowsGeneration &+= 1 }
    }

    private var rowsGeneration = 0
    /// The rows and width the document's views were last built for.
    private var builtDocument: (generation: Int, width: CGFloat)?
    private var rowViews = [NSView]()
    /// Archive favicons decoded at row size, kept while their page icon stays the same.
    private var archiveFavicons = [String: (data: Data, image: NSImage)]()
    private var listScrollObservation: NSObjectProtocol?
    private var spaceCards = [String: BrowserLibrarySpaceCard]()
    private let newSpaceButton = BrowserLibraryNewSpaceButton()
    /// The Space card held to reorder the Spaces, until it lies in its place again.
    private var spaceDrag: BrowserLibrarySpaceDrag?
    private let spaceDragEvents = BrowserSidebarDragEventSession()
    private let spaceTransitions = BrowserNativeFrameTransitions()
    private let spaceLanding = BrowserNativeAnimation()
    /// The outlined place a held card would take.
    private let spaceDropMarker = BrowserNativeSurface()
    /// Under a held card: the strip's own color, so the cards it passes over do not show
    /// through, and the shadow that lifts it.
    private let spaceLift = BrowserNativeSurface()
    private var lastSpaceDragWindowPoint = CGPoint.zero
    private var archiveEntries = [BrowserTabArchiveEntry]()
    private var loadedArchiveKey: String?
    private var archiveTask: Task<Void, Never>?

    private var query: String { searchField.stringValue.trimmingCharacters(in: .whitespaces).lowercased() }

    init(model: BrowserChromeModel) {
        self.model = model
        super.init(frame: .zero)
        wantsLayer = true
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("browser.library")
        addSubview(listBackground)
        addSubview(columnShade)
        listBackground.strokeWidth = 0
        listBackground.fillColor = BrowserLibraryLayout.listShade
        for section in BrowserLibrarySection.allCases {
            let button = BrowserLibrarySectionButton(section: section)
            button.onClick = { [weak model] _ in model?.librarySection = section }
            sectionButtons[section] = button
            addSubview(button)
        }
        windowControls.managesSystemButtons = false
        windowControls.showsInSidebar = true
        addSubview(windowControls)
        backButton.onAction = { [weak model] in model?.closeLibrary() }
        backButton.setAccessibilityIdentifier("browser.library.back")
        addSubview(backButton)
        for pill in [searchPill, filterPill] {
            pill.strokeWidth = 0
            pill.cornerRadius = BrowserLibraryLayout.searchCornerRadius
            pill.fillColor = BrowserChromeColors.currentURLRow
            addSubview(pill)
        }
        searchIcon.image = NSImage(systemSymbolName: "magnifyingglass", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 17, weight: .medium))
        searchIcon.contentTintColor = BrowserChromeColors.librarySearchIcon
        searchPill.addSubview(searchIcon)
        searchField.font = .systemFont(ofSize: 14, weight: .medium)
        searchField.isBordered = false
        searchField.drawsBackground = false
        searchField.textColor = BrowserChromeColors.primaryText
        searchField.focusRingType = .none
        searchField.delegate = self
        searchField.cell?.isScrollable = true
        searchField.setAccessibilityIdentifier("browser.library.search")
        searchPill.addSubview(searchField)
        filterPill.addSubview(filterButton)
        filterButton.isBordered = false
        (filterButton.cell as? NSPopUpButtonCell)?.arrowPosition = .noArrow
        (filterButton.cell as? NSPopUpButtonCell)?.imagePosition = .imageLeading
        filterButton.alignment = .center
        filterButton.imageHugsTitle = true
        filterButton.contentTintColor = BrowserChromeColors.currentURLText
        filterButton.font = .systemFont(ofSize: 14, weight: .medium)
        filterButton.setAccessibilityIdentifier("browser.library.filter")
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.autohidesScrollers = true
        scroll.scrollerStyle = .overlay
        scroll.automaticallyAdjustsContentInsets = false
        scroll.documentView = document
        addSubview(scroll)
        // Rows scrolled under a still pointer take and drop its hover.
        scroll.contentView.postsBoundsChangedNotifications = true
        self.listScrollObservation = NotificationCenter.default.addObserver(
            forName: NSView.boundsDidChangeNotification,
            object: scroll.contentView,
            queue: .main,
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.rowViews.forEach { ($0 as? BrowserNativePressableView)?.syncHoverWithPointer() }
            }
        }
        spacesScroll.drawsBackground = false
        spacesScroll.hasHorizontalScroller = true
        spacesScroll.autohidesScrollers = true
        spacesScroll.scrollerStyle = .overlay
        spacesScroll.documentView = spacesDocument
        addSubview(spacesScroll)
        let radius = BrowserLibraryLayout.spaceCardCornerRadius
        let thickness = BrowserChromeLayout.sidebarDropIndicatorThickness
        spaceDropMarker.cornerRadius = radius - thickness / 2
        spaceDropMarker.strokeWidth = thickness
        spaceDropMarker.strokeColor = BrowserChromeColors.sidebarDropIndicator
        spaceDropMarker.fillColor = BrowserChromeColors.sidebarDropIndicator.withAlphaComponent(0.08)
        spaceDropMarker.isHidden = true
        spacesDocument.addSubview(spaceDropMarker)
        spaceLift.cornerRadius = radius
        spaceLift.strokeWidth = 0
        spaceLift.fillColor = BrowserChromeColors.solidBackground
        spaceLift.shadow = NSShadow()
        spaceLift.shadow?.shadowColor = NSColor.black.withAlphaComponent(0.32)
        spaceLift.shadow?.shadowBlurRadius = BrowserChromeLayout.sidebarDragPreviewShadowRadius
        spaceLift.shadow?.shadowOffset = NSSize(width: 0, height: -BrowserChromeLayout.sidebarDragPreviewShadowY)
        spaceLift.isHidden = true
        spaceLift.wantsLayer = true
        spacesDocument.addSubview(spaceLift)
        spaceDragEvents.onMove = { [weak self] point in self?.updateSpaceDrag(atWindowPoint: point) }
        spaceDragEvents.onRelease = { [weak self] point in self?.finishSpaceDrag(atWindowPoint: point) }
        spaceDragEvents.onCancel = { [weak self] in self?.cancelSpaceDrag() }
        spaceDragEvents.onTick = { [weak self] elapsed in self?.autoscrollSpaceDrag(elapsed: elapsed) }
        addSubview(emptyState)
        coalescedRefresh.observe([
            model.objectWillChange.eraseToAnyPublisher(),
            model.downloadsModel.objectWillChange.eraseToAnyPublisher(),
            model.userPreferencesStore.objectWillChange.eraseToAnyPublisher(),
            NotificationCenter.default
                .publisher(for: BrowserEaselStore.didChangeNotification)
                .map { _ in () }
                .eraseToAnyPublisher(),
            NotificationCenter.default
                .publisher(for: BrowserCaptureStore.didChangeNotification)
                .map { _ in () }
                .eraseToAnyPublisher(),
            NotificationCenter.default
                .publisher(for: BrowserMobileTabsFeed.didChange)
                .map { _ in () }
                .eraseToAnyPublisher(),
        ])
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    isolated deinit {
        if let listScrollObservation {
            NotificationCenter.default.removeObserver(listScrollObservation)
        }
    }

    override func layout() {
        super.layout()
        let height = bounds.height
        let sections = model.librarySections
        for (section, button) in sectionButtons {
            button.isHidden = !sections.contains(section)
        }
        // A short window packs the column closer, down to the buttons' own height.
        let stride = min(
            BrowserLibraryLayout.sectionStride,
            max(BrowserLibraryLayout.sectionSize.height + 2, (height - 100) / CGFloat(max(sections.count, 1))),
        )
        let group = CGFloat(sections.count) * stride
        var y = (height - group) / 2
        for section in sections {
            sectionButtons[section]?.frame = NSRect(
                x: BrowserLibraryLayout.sectionX,
                y: y,
                width: BrowserLibraryLayout.sectionSize.width,
                height: BrowserLibraryLayout.sectionSize.height,
            )
            y += stride
        }
        backButton.frame = NSRect(x: 8, y: height - 40, width: 32, height: 32)
        let controlsWidth = windowControls.intrinsicContentSize.width
        windowControls.frame = NSRect(
            origin: BrowserLibraryLayout.windowControlsOrigin,
            size: NSSize(width: controlsWidth, height: BrowserWindowControlsLayout.controlsHeight),
        )
        let listX = BrowserLibraryLayout.columnWidth
        listBackground.frame = NSRect(x: listX, y: 0, width: max(bounds.width - listX, 0), height: height)
        columnShade.frame = NSRect(x: 0, y: 0, width: listX + 1, height: height)
        let showsSpaces = shownSection == .spaces
        listBackground.fillColor = showsSpaces
            ? BrowserChromeColors.solidBackground
            : BrowserLibraryLayout.listShade
        let showsFilter = shownSection == .archive || shownSection == .downloads ||
            (shownSection == .mobile && mobileDevices.count > 1)
        let searchX = BrowserLibraryLayout.searchX
        let trailing = BrowserLibraryLayout.width - 8
        let filterWidth = max(BrowserLibraryLayout.filterWidth, ceil(filterButton.intrinsicContentSize.width))
        let searchWidth = trailing - searchX - (showsFilter ? filterWidth + 3 : 0)
        searchPill.frame = NSRect(x: searchX, y: 10, width: searchWidth, height: BrowserLibraryLayout.searchHeight)
        searchIcon.frame = NSRect(x: 13.5, y: (BrowserLibraryLayout.searchHeight - 17) / 2, width: 17, height: 17)
        searchField.frame = NSRect(
            x: 43,
            y: (BrowserLibraryLayout.searchHeight - 18) / 2,
            width: max(searchWidth - 43 - 10, 0),
            height: 18,
        )
        if let shownSection {
            let prompt = BrowserStrings.librarySearch(shownSection.title)
            let attributes: [NSAttributedString.Key: Any] = [
                .font: NSFont.systemFont(ofSize: 14, weight: .medium),
                .foregroundColor: BrowserChromeColors.librarySearchPrompt,
            ]
            let fits = (prompt as NSString).size(withAttributes: attributes).width <= searchField.bounds.width - 4
            let text = fits ? prompt : BrowserStrings.settingsSearch
            if searchField.placeholderAttributedString?.string != text {
                searchField.placeholderAttributedString = NSAttributedString(string: text, attributes: attributes)
            }
        }
        filterPill.frame = NSRect(
            x: trailing - filterWidth,
            y: 10,
            width: filterWidth,
            height: BrowserLibraryLayout.searchHeight,
        )
        // The pop-up cell pads its leading side; the icon starts 10 pt into the pill.
        filterButton.frame = filterPill.bounds.offsetBy(dx: -2.5, dy: 0)
        let listTop = BrowserLibraryLayout.listTop
        scroll.frame = NSRect(
            x: listX,
            y: listTop,
            width: BrowserLibraryLayout.width - listX,
            height: max(height - listTop, 0),
        )
        spacesScroll.frame = NSRect(x: listX, y: 0, width: max(bounds.width - listX, 0), height: height)
        emptyState.frame = NSRect(x: listX, y: 0, width: BrowserLibraryLayout.width - listX, height: height)
        searchPill.isHidden = showsSpaces
        filterPill.isHidden = !showsFilter
        scroll.isHidden = showsSpaces
        spacesScroll.isHidden = !showsSpaces
        guard !isHiddenOrHasHiddenAncestor else {
            settleSpaceDrag()
            return
        }
        layoutDocument()
        layoutSpaces()
    }

    override func viewDidHide() {
        super.viewDidHide()
        // A Space card held as the Library goes lies back in its place.
        settleSpaceDrag()
    }

    override func viewDidUnhide() {
        super.viewDidUnhide()
        guard hasDeferredRefresh else { return }
        refresh()
    }

    /// The newest archived tabs, read page by page within the store's page size.
    static func loadArchive(
        model: BrowserChromeModel,
        query: String,
        maximumCount: Int = BrowserLibraryNSView.archiveMaximumCount,
        filter: String? = nil,
    ) async -> [BrowserTabArchiveEntry] {
        var entries = [BrowserTabArchiveEntry]()
        var cursor: BrowserTabArchiveCursor?
        while entries.count < maximumCount, !Task.isCancelled {
            let remaining = maximumCount - entries.count
            let limit = filter == nil ? min(Self.archivePageSize, remaining) : Self.archivePageSize
            guard let page = try? await model.loadArchivedTabs(query: query, before: cursor, limit: limit)
            else { break }
            entries += page.entries.lazy.filter { archiveEntry($0, matches: filter) }.prefix(remaining)
            guard let next = page.nextCursor, !page.entries.isEmpty else { break }
            cursor = next
        }
        return entries
    }

    /// Pictures saved to these folders, newest first, without looking into subfolders.
    static func mediaFiles(in folders: [URL], query: String, limit: Int = 120) -> [URL] {
        let keys: [URLResourceKey] = [.contentModificationDateKey, .contentTypeKey]
        var seen = Set<String>()
        let media = folders.filter { seen.insert($0.standardizedFileURL.path).inserted }.flatMap { folder in
            let files = (try? FileManager.default.contentsOfDirectory(
                at: folder,
                includingPropertiesForKeys: keys,
                options: [.skipsHiddenFiles],
            )) ?? []
            return files.compactMap { url -> (URL, Date)? in
                let values = try? url.resourceValues(forKeys: Set(keys))
                guard let type = values?.contentType, type.conforms(to: .image) else { return nil }
                if !query.isEmpty, !url.lastPathComponent.lowercased().contains(query) { return nil }
                return (url, values?.contentModificationDate ?? .distantPast)
            }
        }
        return media.sorted { $0.1 > $1.1 }.prefix(limit).map(\.0)
    }

    /// Downloads and Archived Tabs combine recent dates into weeks.
    static func dayHeader(
        for date: Date,
        calendar: Calendar = .current,
        now: Date = Date(),
    ) -> String {
        let days = calendar.dateComponents(
            [.day],
            from: calendar.startOfDay(for: date),
            to: calendar.startOfDay(for: now),
        )
        .day
        if days == 0 { return BrowserStrings.libraryToday }
        if days == 1 { return BrowserStrings.libraryYesterday }
        if let days, let weeks = coreLibraryWeeksAgo(daysAgo: Int64(days)) {
            return BrowserStrings.libraryWeeksAgo(weeks)
        }
        let formatter = DateFormatter()
        formatter.dateStyle = .medium
        formatter.timeStyle = .none
        return formatter.string(from: date)
    }

    /// A finished download's kind and the site it came from, such as
    /// "Zip Archive from github.com" for a file from codeload.github.com.
    static func downloadDetail(fileName: String, urlString: String) -> String {
        let kind = downloadKind(fileName: fileName)
        guard let host = URLComponents(string: urlString)?.host, !host.isEmpty else { return kind }
        let site = BrowserPublicSuffixDomainParser.shared.parse(host: host)?.registrableDomain
            ?? (host.hasPrefix("www.") ? String(host.dropFirst(4)) : host)
        return BrowserStrings.libraryDownloadKindFromHost(kind: kind, host: site)
    }

    /// A short kind for a downloaded file by its extension; anything else is a "Download".
    static func downloadKind(fileName: String) -> String {
        guard let type = UTType(filenameExtension: (fileName as NSString).pathExtension) else {
            return BrowserStrings.libraryDownloadKindDownload
        }
        let kinds: [(UTType, String)] = [
            (.zip, BrowserStrings.libraryDownloadKindZipArchive),
            (.diskImage, BrowserStrings.libraryDownloadKindDiskImage),
            (.archive, BrowserStrings.libraryDownloadKindArchive),
            (.pdf, BrowserStrings.libraryDownloadKindPDF),
            (.image, BrowserStrings.libraryDownloadKindImage),
            (.movie, BrowserStrings.libraryDownloadKindMovie),
            (.audio, BrowserStrings.libraryDownloadKindAudio),
        ]
        return kinds.first { type.conforms(to: $0.0) }?.1 ?? BrowserStrings.libraryDownloadKindDownload
    }

    /// The archived page's address without `https://` and `www.`, its path and
    /// query kept; other schemes stay whole.
    static func archiveDetail(for urlString: String) -> String {
        var text = urlString
        for prefix in ["https://", "http://"] where text.lowercased().hasPrefix(prefix) {
            text.removeFirst(prefix.count)
            if text.lowercased().hasPrefix("www.") { text.removeFirst(4) }
        }
        if text.hasSuffix("/"), text.dropLast().contains(where: { $0 != "/" }) {
            text.removeLast()
        }
        return text
    }

    /// A running download stops or shows its file; a finished one gets the file's menu.
    static func downloadMenu(
        for item: BrowserDownloadItem,
        in downloads: BrowserDownloadsModel?,
        onNote: ((String) -> Void)? = nil,
    ) -> NSMenu {
        if item.state == .completed, let url = item.fileURL, FileManager.default.fileExists(atPath: url.path) {
            return BrowserDownloadFileMenu.menu(
                for: BrowserDownloadFile(url: url),
                inTray: false,
                onNote: onNote,
                onRemoveFromList: { [weak downloads] in downloads?.remove(item) },
                onTrashed: { [weak downloads] in downloads?.remove(item) },
            )
        }
        let menu = BrowserNativeMenus.menu()
        if item.state == .inProgress {
            BrowserNativeMenus.add(BrowserStrings.downloadsCancelAction, to: menu) { downloads?.cancel(item) }
            if item.fileURL != nil {
                BrowserNativeMenus.add(BrowserStrings.libraryRevealInFinder, to: menu) { downloads?.reveal(item) }
            }
        } else {
            BrowserNativeMenus.add(BrowserStrings.downloadsRemoveFromList, to: menu) { downloads?.remove(item) }
        }
        return menu
    }

    /// The tabs whose title or address holds the typed text, in the feed's order.
    static func mobileTabs(_ tabs: [BrowserSyncMobileTabEntry], matching query: String) -> [BrowserSyncMobileTabEntry] {
        guard !query.isEmpty else { return tabs }
        return tabs.filter { tab in
            (tab.record.title?.lowercased().contains(query) ?? false)
                || tab.record.urlString.lowercased().contains(query)
        }
    }

    static func archiveEntry(_ entry: BrowserTabArchiveEntry, matches filter: String?) -> Bool {
        guard let filter else { return true }
        if filter.hasPrefix("closed:") {
            return archiveKindFilter(entry.closeKind) == filter
        }
        return entry.tab.spaceID.map { "space:" + $0 } == filter
    }

    private static func matches(fileName: String, kind: String) -> Bool {
        let type = UTType(filenameExtension: (fileName as NSString).pathExtension)
        return switch kind {
        case "image": type?.conforms(to: .image) == true
        case "document": type?.conforms(to: .pdf) == true || type?.conforms(to: .text) == true
            || type?.conforms(to: .presentation) == true || type?.conforms(to: .spreadsheet) == true
        case "archive": type?.conforms(to: .archive) == true
        default: true
        }
    }

    /// The Archive filter's value for entries that closed one way; Space filters are Space ids.
    private static func archiveKindFilter(_ kind: BrowserTabArchiveCloseKind) -> String {
        "closed:" + kind.rawValue
    }

    private static func archiveGroupIcon(_ group: BrowserTabArchiveGroup) -> NSImage? {
        let name = group.systemImageName.flatMap { NSImage(systemSymbolName: $0, accessibilityDescription: nil) }
        return (name ?? NSImage(
            systemSymbolName: group.kind == .space ? "square.grid.2x2" : "folder",
            accessibilityDescription: nil,
        ))?
            .withSymbolConfiguration(.init(pointSize: 14, weight: .regular))
    }

    /// Whether the Spaces cards can still scroll the way a sideways swipe with this delta
    /// goes; a swipe that has nowhere to scroll them closes the Library instead.
    func canScrollSpaces(byDelta delta: CGFloat) -> Bool {
        guard shownSection == .spaces, !spacesScroll.isHidden else { return false }
        let offset = spacesScroll.contentView.bounds.origin.x
        let maxOffset = max(spacesDocument.frame.width - spacesScroll.contentView.bounds.width, 0)
        return delta < 0 ? offset < maxOffset - 0.5 : offset > 0.5
    }

    func refresh() {
        // Closed, it keeps the section it opens on, so a swipe brings that one in.
        let section = model.librarySection ?? model.lastLibrarySection
        for (candidate, button) in sectionButtons {
            button.isSelected = candidate == section
        }
        // Leave an active search alone. A closed Library prepares the first row for the next visit.
        let newDownload = section == .downloads && shownDownloadLaunchID != model.downloadLaunch?.id
            && (model.librarySection == nil || section != shownSection)
        if section == .mobile {
            let groups = BrowserMobileTabsFeed.current?.groups ?? []
            if groups != mobileDevices {
                mobileDevices = groups
                if !groups.contains(where: { $0.id == filter }) { filter = nil }
                if shownSection == .mobile { reloadFilterMenu() }
            }
        }
        if section != shownSection || newDownload {
            if newDownload {
                shownDownloadLaunchID = model.downloadLaunch?.id
                scroll.contentView.scroll(to: .zero)
            }
            shownSection = section
            searchField.stringValue = ""
            // VoiceOver names the field; the placeholder goes once text is typed.
            searchField.setAccessibilityLabel(BrowserStrings.librarySearch(section.title))
            filter = nil
            reloadFilterMenu()
        }
        // Hidden, it builds no rows: the archive still loads, so it opens filled.
        guard !isHiddenOrHasHiddenAncestor else {
            hasDeferredRefresh = true
            if section == .archive {
                loadArchiveIfNeeded()
            }
            return
        }
        hasDeferredRefresh = false
        switch section {
        case .archive:
            loadArchiveIfNeeded()
            show(archiveRows())
        case .downloads: show(downloadRows())
        case .media: show(mediaRows())
        case .spaces: show([])
        case .boosts: show(boostRows())
        case .easels: show(easelRows())
        case .mobile: show(mobileTabRows())
        }
        updateEmptyState()
        needsLayout = true
    }

    func controlTextDidChange(_: Notification) {
        if shownSection == .archive {
            loadedArchiveKey = nil
        }
        refresh()
    }

    /// The Space menu, as on its sidebar header; Rename goes back to the sidebar to type.
    private func spaceMenu(_ space: BrowserChromeModel.Space) -> NSMenu {
        BrowserNativeMenus.space(
            space,
            canDelete: model.spaces.count > 1,
            canResetTabs: model.canResetSpaceTabs(spaceID: space.id),
            onRename: { [weak model] in
                model?.closeLibrary()
                model?.selectSpace(id: space.id)
                model?.sidebarSpaceRenameRequestID &+= 1
            },
            onChangeIcon: { [weak model] in model?.setIcon($0, forSpaceID: space.id) },
            onEditTheme: { [weak model] in model?.onEditSpaceTheme?(space.id) },
            profiles: model.profileDirectories?.profiles() ?? [],
            selectedProfile: model.profileDirectory(forSpaceID: space.id),
            onSetProfile: { [weak model] in model?.requestProfile($0, forSpaceID: space.id) },
            onShare: model.onShareSpace.map { share in { share(space.id) } },
            exportTargets: model.spaces.filter { $0.id != space.id },
            onExport: { [weak model] targetID in
                _ = model?.exportSpace(id: space.id, intoFolderInSpaceID: targetID)
            },
            onResetTabs: { [weak model] in model?.resetSpaceTabs(spaceID: space.id) },
            onDelete: { [weak model, weak self] in
                guard let model else { return }
                BrowserContainerDeletion.deleteSpace(id: space.id, model: model, in: self?.window)
            },
        )
    }

    private func reloadFilterMenu() {
        filterButton.removeAllItems()
        filterButton.addItem(withTitle: shownSection == .mobile
            ? BrowserStrings.libraryDevice
            : BrowserStrings.libraryFilter)
        filterButton.menu?.items.first?.image = NSImage(
            systemSymbolName: "line.3.horizontal.decrease.circle",
            accessibilityDescription: nil,
        )?
            .withSymbolConfiguration(.init(pointSize: 15, weight: .regular))
        let options: [(title: String, value: String?)] =
            switch shownSection {
            case .mobile:
                [(BrowserStrings.libraryFilterAll, nil)] + mobileDevices.compactMap { group in
                    group.name.map { ($0, group.id) }
                }
            case .archive:
                [(BrowserStrings.libraryFilterAll, nil)] + model.spaces.map { ($0.title, "space:" + $0.id) }
                    + [
                        (BrowserStrings.archiveFilterClosedManually, Self.archiveKindFilter(.manual)),
                        (BrowserStrings.archiveFilterClosedAutomatically, Self.archiveKindFilter(.automatic)),
                        (BrowserStrings.archiveFilterDeletedContainers, Self.archiveKindFilter(.deletedContainer)),
                    ]
            case .downloads:
                [
                    (BrowserStrings.libraryFilterAll, nil),
                    (BrowserStrings.libraryFilterImages, "image"),
                    (BrowserStrings.libraryFilterDocuments, "document"),
                    (BrowserStrings.libraryFilterArchives, "archive"),
                ]
            default: []
            }
        for option in options {
            // How the tabs closed follows the Spaces, apart from them.
            if option.value == Self.archiveKindFilter(.manual) {
                filterButton.menu?.addItem(.separator())
            }
            let item = NSMenuItem(title: option.title, action: #selector(chooseFilter(_:)), keyEquivalent: "")
            item.target = self
            item.representedObject = option.value
            filterButton.menu?.addItem(item)
        }
    }

    @objc private func chooseFilter(_ sender: NSMenuItem) {
        filter = sender.representedObject as? String
        loadedArchiveKey = nil
        refresh()
    }

    private func loadArchiveIfNeeded() {
        let key = "\(query)|\(filter ?? "")|\(model.archiveRevision)"
        guard key != loadedArchiveKey else { return }
        loadedArchiveKey = key
        archiveTask?.cancel()
        let query = query
        let filter = filter
        archiveTask = Task { [weak self, model] in
            let entries = await Self.loadArchive(model: model, query: query, filter: filter)
            guard let self, !Task.isCancelled else { return }
            archiveEntries = entries
            guard !isHiddenOrHasHiddenAncestor else {
                hasDeferredRefresh = true
                return
            }
            show(archiveRows())
            updateEmptyState()
            needsLayout = true
        }
    }

    /// Takes new rows only when they differ from the shown ones, so opening the Library
    /// or a model change that leaves its contents alone keeps the row views.
    private func show(_ newRows: [Row]) {
        guard newRows.map(\.signature) != rows.map(\.signature) else { return }
        rows = newRows
    }

    private func archiveFavicon(for urlString: String, data: Data?) -> NSImage? {
        guard let data else {
            archiveFavicons[urlString] = nil
            return nil
        }
        if let cached = archiveFavicons[urlString], cached.data == data {
            return cached.image
        }
        guard let image = BrowserImageThumbnailer.image(data: data, maximumPixelSize: 32) else { return nil }
        archiveFavicons[urlString] = (data, image)
        return image
    }

    private func archiveRows() -> [Row] {
        var result = [Row]()
        var lastHeader: String?
        let model = model
        let now = Date()
        let icons = model.pageIcons(for: archiveEntries.map(\.tab.urlString))
        for entry in archiveEntries {
            let date = Date(timeIntervalSince1970: entry.archivedAt)
            let header = Self.dayHeader(for: date, now: now)
            if header != lastHeader {
                result.append(.header(header))
                lastHeader = header
            }
            let urlString = entry.tab.urlString
            let host = URLComponents(string: urlString)?.host.map { $0.replacingOccurrences(of: "www.", with: "") }
            let id = entry.id
            // A deleted Space or folder is one row, with its own icon and how many tabs it held.
            let group = entry.group
            result.append(.item(BrowserLibraryRowContent(
                title: group?.title ?? entry.title ?? host ?? urlString,
                detail: group.map {
                    BrowserStrings.archiveGroupDetail(isSpace: $0.kind == .space, tabCount: $0.tabs.count)
                } ?? Self.archiveDetail(for: urlString),
                faviconPageURL: group == nil ? urlString : nil,
                faviconImage: group == nil ? archiveFavicon(for: urlString, data: icons[urlString]) : nil,
                fileIcon: group.flatMap { Self.archiveGroupIcon($0) },
                progress: nil,
                onOpen: { [weak model] in
                    _ = model?.restoreArchivedTab(id: id)
                    model?.closeLibrary()
                },
                menu: { [weak model] in
                    let menu = BrowserNativeMenus.menu()
                    BrowserNativeMenus.add(BrowserStrings.archiveRestore, to: menu) {
                        _ = model?.restoreArchivedTab(id: id)
                    }
                    BrowserNativeMenus.add(BrowserStrings.archiveRemove, to: menu) {
                        Task { _ = await model?.deleteArchivedTab(id: id) }
                    }
                    return menu
                },
                identity: id,
            )))
        }
        return result
    }

    private func downloadRows() -> [Row] {
        let model = model
        let downloads = model.downloadsModel
        var result = [Row]()
        var lastHeader: String?
        // A click opens a file in the viewer among the others listed, in the list's order, or in its app.
        let files = downloads.items.compactMap { item in
            item.state == .completed ? item.fileURL : nil
        }
        let now = Date()
        // A canceled download left nothing behind to list.
        for item in downloads.items where item.state != .canceled {
            let name = item.fileName
            if !query.isEmpty, !name.lowercased().contains(query) { continue }
            if let filter, !Self.matches(fileName: name, kind: filter) { continue }
            let header = Self.dayHeader(for: item.finishedAt ?? item.startedAt, now: now)
            if header != lastHeader {
                result.append(.header(header))
                lastHeader = header
            }
            let total = item.totalBytes
            let progress: Double? = item.state == .inProgress && total > 0
                ? Double(item.receivedBytes) / Double(total)
                : nil
            let detail = item.state == .completed
                ? Self.downloadDetail(fileName: name, urlString: item.urlString)
                : downloads.detailText(for: item)
            result.append(.item(BrowserLibraryRowContent(
                title: name,
                detail: detail,
                faviconPageURL: nil,
                fileIcon: NSWorkspace.shared
                    .icon(for: UTType(filenameExtension: (name as NSString).pathExtension) ?? .data),
                progress: progress,
                onOpen: { [weak self, weak downloads, weak model] in
                    if item.state == .completed, let url = item.fileURL {
                        BrowserDownloadOpening.open(url, among: files, in: self?.window) { link in
                            model?.openURLInNewTab(link)
                        }
                    } else {
                        downloads?.open(item)
                    }
                },
                menu: { [weak downloads, weak model] in
                    Self.downloadMenu(for: item, in: downloads, onNote: model?.onPageToolNote)
                },
                identity: item.id,
                fileURL: item.state == .completed ? item.fileURL : nil,
                isDownload: true,
                downloadFiles: files,
            )))
        }
        return result
    }

    /// Each Boost with its site and a switch; a click opens the site with its editor.
    private func boostRows() -> [Row] {
        let model = model
        let defaultTitle = BrowserStrings.boostDefaultTitle
        let boosts = model.userPreferencesStore.boosts
        let icons = model.pageIcons(for: boosts.map { "https://\($0.host)/" })
        return boosts.compactMap { boost -> Row? in
            let host = boost.host
            let id = boost.syncID
            let title = boost.displayTitle(defaultTitle: defaultTitle)
            if !query.isEmpty, !title.lowercased().contains(query), !host.contains(query) {
                return nil
            }
            let isEnabled = boost.isEnabled
            return .item(BrowserLibraryRowContent(
                title: title,
                detail: isEnabled ? host : "\(host) · \(BrowserStrings.boostStateOff)",
                faviconPageURL: "https://\(host)/",
                faviconImage: archiveFavicon(for: "https://\(host)/", data: icons["https://\(host)/"]),
                fileIcon: nil,
                progress: nil,
                onOpen: { [weak model] in model?.openBoostedSite(id: id) },
                menu: { [weak self, weak model] in
                    let menu = BrowserNativeMenus.menu()
                    BrowserNativeMenus.add(BrowserStrings.boostRenameMenu, to: menu) {
                        guard let self, let model else { return }
                        BrowserBoostDialogs.rename(
                            title: model.boost(BrowserBoostTarget(id: id, host: host)).title ?? "",
                            in: self.window,
                        ) { model.renameBoost(BrowserBoostTarget(id: id, host: host), title: $0) }
                    }
                    BrowserNativeMenus.add(
                        isEnabled ? BrowserStrings.boostTurnOff : BrowserStrings.boostTurnOn,
                        to: menu,
                    ) { model?.setBoostEnabled(id: id, !isEnabled) }
                    if let share = model?.onShareBoost {
                        BrowserNativeMenus.add(BrowserStrings.shareBoostAction, to: menu) { share(id) }
                    }
                    menu.addItem(.separator())
                    BrowserNativeMenus.add(BrowserStrings.boostDeleteMenu, to: menu) {
                        guard let self else { return }
                        BrowserBoostDialogs.confirmDelete(in: self.window) { model?.removeBoost(id: id) }
                    }
                    return menu
                },
                identity: "boost.\(id)",
                isOn: isEnabled,
                onToggle: { [weak model] on in model?.setBoostEnabled(id: id, on) },
            ))
        }
    }

    /// A card per Easel, newest first; a click opens it.
    private func easelRows() -> [Row] {
        let model = model
        return model.easelStore.allDocuments.compactMap { document -> Row? in
            let title = document.title
            if !query.isEmpty, !title.lowercased().contains(query) {
                return nil
            }
            let id = document.id
            return .easel(BrowserLibraryEaselContent(
                id: id,
                title: title,
                onOpen: { [weak model] in _ = model?.openEasel(id: id) },
                menu: { [weak self, weak model] in
                    let menu = BrowserNativeMenus.menu()
                    BrowserNativeMenus.add(BrowserStrings.easelOpenMenu, to: menu) { _ = model?.openEasel(id: id) }
                    menu.addItem(.separator())
                    BrowserNativeMenus.add(BrowserStrings.easelExportPage, to: menu) {
                        guard let model else { return }
                        BrowserEaselExport.exportPage(
                            easelID: id,
                            title: title,
                            store: model.easelStore,
                            window: self?.window,
                        )
                    }
                    BrowserNativeMenus.add(BrowserStrings.easelExportAll, to: menu) {
                        guard let model else { return }
                        BrowserEaselExport.exportAll(store: model.easelStore, window: self?.window)
                    }
                    menu.addItem(.separator())
                    BrowserNativeMenus.add(BrowserStrings.easelDeleteMenu, to: menu) {
                        BrowserEaselDialogs.confirmDelete(in: self?.window) { model?.deleteEasel(id: id) }
                    }
                    return menu
                },
            ))
        }
    }

    /// One section per device, with its most recently used tabs
    /// first. Opening one makes an ordinary tab here; the phone keeps its own.
    private func mobileTabRows() -> [Row] {
        let model = model
        let groups = mobileDevices.filter { filter == nil || filter == $0.id }.map { group in
            (group.name, Self.mobileTabs(group.tabs.map(BrowserSyncMobileTabEntry.init), matching: query))
        }
        let tabs = groups.flatMap(\.1)
        let icons = model.pageIcons(for: tabs.map(\.record.urlString))
        var result = [Row]()
        for (name, tabs) in groups where !tabs.isEmpty {
            if let name { result.append(.header(name)) }
            for tab in tabs {
                let urlString = tab.record.urlString
                let detail = Self.archiveDetail(for: urlString)
                let open = { [weak model] in
                    guard let model, let url = URL(string: urlString), model.canCreateTab else { return }
                    model.openURLInNewTab(url)
                    model.closeLibrary()
                }
                result.append(.item(BrowserLibraryRowContent(
                    title: tab.record.title ?? detail,
                    detail: detail,
                    faviconPageURL: urlString,
                    faviconImage: archiveFavicon(for: urlString, data: icons[urlString]),
                    fileIcon: nil,
                    progress: nil,
                    onOpen: open,
                    menu: { [weak model] in
                        let menu = BrowserNativeMenus.menu()
                        BrowserNativeMenus.add(BrowserStrings.bookmarksOpenInNewTab, to: menu, action: open)
                        BrowserNativeMenus.add(BrowserStrings.libraryCaptureCopyURL, to: menu) {
                            model?.copyPageLink(urlString)
                        }
                        return menu
                    },
                    identity: "mobile.\(tab.id)",
                )))
            }
        }
        return result
    }

    /// Pictures and videos in the download folder, newest first.
    private func mediaRows() -> [Row] {
        let preferences = model.userPreferencesStore
        let folders = BrowserLibraryMediaSource.allCases
            .filter { !preferences.hiddenMediaSources.contains($0) }
            .compactMap { $0.folder(downloadDirectoryPath: preferences.downloadDirectoryPath) }
        return Self.mediaFiles(in: folders, query: query).map { .tile($0) }
    }

    private func updateEmptyState() {
        let section = shownSection
        emptyState.isHidden = section == .spaces || !rows.isEmpty
        guard let section else { return }
        let detail =
            switch section {
            case .media: BrowserStrings.libraryEmptyMedia
            case .boosts: BrowserStrings.libraryEmptyBoosts
            case .easels: BrowserStrings.libraryEmptyEasels
            case .mobile: BrowserStrings.libraryEmptyMobile
            default: BrowserStrings.libraryEmptyDetail
            }
        emptyState.configure(symbol: section.symbol, detail: detail)
    }

    /// One row or tile per entry; rows are rebuilt with the section's contents.
    private func layoutDocument() {
        let width = scroll.contentSize.width
        guard builtDocument?.generation != rowsGeneration || builtDocument?.width != width else { return }
        builtDocument = (rowsGeneration, width)
        documentBuildCount += 1
        for view in rowViews {
            view.removeFromSuperview()
        }
        rowViews.removeAll()
        var y: CGFloat = 0
        var tileColumn = 0
        let tileGap = BrowserLibraryLayout.mediaTileGap
        let tileSize = min(BrowserLibraryLayout.mediaTileSize, (width - 25 - tileGap) / 2)
        for row in rows {
            switch row {
            case .header(let title):
                // The date or week above its rows.
                let label = NSTextField(labelWithString: title)
                label.font = .systemFont(ofSize: 12, weight: .semibold)
                label.textColor = BrowserChromeColors.librarySectionText
                label.frame = NSRect(x: 10, y: y + 8, width: width - 24, height: 15)
                document.addSubview(label)
                rowViews.append(label)
                y += BrowserLibraryLayout.headerHeight
            case .item(let content):
                let view = BrowserLibraryRow(content: content)
                view.frame = NSRect(x: 8, y: y, width: width - 17, height: BrowserLibraryLayout.rowHeight)
                document.addSubview(view)
                rowViews.append(view)
                y += BrowserLibraryLayout.rowHeight
            case .easel, .tile:
                let x = 12 + CGFloat(tileColumn) * (tileSize + tileGap)
                let view: NSView
                if case .tile(let url) = row {
                    view = BrowserLibraryMediaTile(url: url, model: model)
                    view.frame = NSRect(x: x, y: y + 5.5, width: tileSize, height: tileSize - 2)
                } else if case .easel(let easel) = row {
                    view = BrowserLibraryEaselTile(content: easel)
                    view.frame = NSRect(x: x, y: y + 5.5, width: tileSize, height: tileSize)
                } else {
                    continue
                }
                document.addSubview(view)
                rowViews.append(view)
                tileColumn += 1
                if tileColumn == 2 {
                    tileColumn = 0
                    y += tileSize + tileGap
                }
            }
        }
        if tileColumn != 0 { y += tileSize + tileGap }
        document.frame = NSRect(x: 0, y: 0, width: width, height: max(y + 12, scroll.contentSize.height))
    }

    /// A card per Space, in dock order, each looking like its sidebar. While one is held,
    /// the others stand where they would with it dropped, and its place is outlined.
    private func layoutSpaces(animated: Bool = false) {
        guard shownSection == .spaces else {
            settleSpaceDrag()
            return
        }
        if let drag = spaceDrag, drag.phase == .dragging, drag.order != model.spaces.map(\.id) {
            // The Spaces changed under the held card: it goes back among them.
            settleSpaceDrag()
            return
        }
        let height = spacesScroll.contentSize.height
        let ids = Set(model.spaces.map(\.id))
        for id in Set(spaceCards.keys).subtracting(ids) {
            spaceCards.removeValue(forKey: id)?.removeFromSuperview()
        }
        let model = model
        let snapshot = model.sidebarSnapshot
        let drag = spaceDrag
        // Only a held card moves the others; one that lands finds them in the Spaces' own order.
        let places = drag.flatMap { $0.phase == .dragging ? $0.places : nil } ?? Array(model.spaces.indices)
        let inset = BrowserLibraryLayout.spaceCardVerticalInset
        let cardSize = NSSize(width: BrowserLibraryLayout.spaceCardWidth, height: max(height - inset * 2, 0))
        for (index, space) in model.spaces.enumerated() {
            let card = spaceCards[space.id] ?? BrowserLibrarySpaceCard()
            if spaceCards[space.id] == nil {
                spaceCards[space.id] = card
                spacesDocument.addSubview(card)
            }
            card.update(
                space: space,
                theme: model.spaceThemesByID[space.id],
                rows: BrowserLibrarySpaceRow.rows(for: space.id, in: snapshot),
                isSelected: space.id == model.selectedSpaceID,
                profileName: model.profileDisplayName,
            )
            card.onOpen = { [weak model] in
                model?.selectSpace(id: space.id)
                model?.closeLibrary()
            }
            card.onEditTheme = { [weak model] in model?.onEditSpaceTheme?(space.id) }
            // A card dragged along the strip takes the place it is dropped at.
            card.dragCoordinateView = spacesDocument
            card.onBeginDragSession = { [weak self] value in
                self?.beginSpaceDrag(id: space.id, value: value) ?? false
            }
            card.menuProvider = { [weak self] in
                self?.spaceMenu(space) ?? NSMenu()
            }
            if space.id == drag?.spaceID {
                // The held card follows the pointer, then lands; only the strip's height reaches it.
                card.frame.size = cardSize
                spaceLift.frame = card.frame
                continue
            }
            let origin = CGPoint(x: BrowserLibraryLayout.spaceCardX(place: places[index]), y: inset)
            spaceTransitions.slide(
                card,
                to: NSRect(origin: origin, size: cardSize),
                animated: animated,
                curve: .rowMove,
            )
        }
        if let drag, drag.phase == .dragging, let target = drag.target {
            let origin = CGPoint(x: BrowserLibraryLayout.spaceCardX(place: target), y: inset)
            // It appears in place, then moves with the cards.
            let moves = animated && !spaceDropMarker.isHidden
            spaceDropMarker.isHidden = false
            spaceTransitions.slide(
                spaceDropMarker,
                to: NSRect(origin: origin, size: cardSize),
                animated: moves,
                curve: .rowMove,
            )
        } else {
            spaceDropMarker.isHidden = true
        }
        // A new Space starts from the button after the last one, halfway down.
        if newSpaceButton.superview == nil {
            newSpaceButton.onClick = { [weak model] _ in
                model?.closeLibrary()
                model?.beginCreatingSpace()
            }
            spacesDocument.addSubview(newSpaceButton)
        }
        let buttonSize = BrowserLibraryLayout.newSpaceButtonSize
        let buttonX = BrowserLibraryLayout.spaceCardX(place: model.spaces.count) - BrowserLibraryLayout.spaceCardGap
            + BrowserLibraryLayout.newSpaceButtonLeading
        newSpaceButton.frame = NSRect(x: buttonX, y: (height - buttonSize) / 2, width: buttonSize, height: buttonSize)
        let width = buttonX + buttonSize + BrowserLibraryLayout.newSpaceButtonTrailing
        spacesDocument.frame = NSRect(x: 0, y: 0, width: max(width, spacesScroll.contentSize.width), height: height)
    }
}

// MARK: - Reordering Spaces

/// A Space's card dragged along the strip reorders the Spaces as a tile dragged in the
/// sidebar's grid does: the other cards make room where it would land, that place is
/// outlined, each new place taps the trackpad, and the card lands in it once let go.
/// Outside the strip the card dims and goes back; Escape puts it back too.
extension BrowserLibraryNSView {
    /// The place a held card would take; none while no card is held or where it may not be dropped.
    var spaceDragTarget: Int? { spaceDrag?.phase == .dragging ? spaceDrag?.target : nil }
    var isDraggingSpace: Bool { spaceDrag?.phase == .dragging }
    /// The outlined place, in the strip's document; none while it is hidden.
    var spaceDropMarkerFrame: CGRect? { spaceDropMarker.isHidden ? nil : spaceDropMarker.frame }

    /// A Space's card in the strip's document, and how faint it is.
    func spaceCardFrame(id: String) -> CGRect? { spaceCards[id]?.frame }
    func spaceCardOpacity(id: String) -> CGFloat? { spaceCards[id]?.alphaValue }

    /// A point of the strip's document, in the window.
    func windowPoint(inSpaceStrip point: CGPoint) -> CGPoint { spacesDocument.convert(point, to: nil) }

    @discardableResult func beginSpaceDrag(id: String, value: BrowserNativeDragValue) -> Bool {
        // A card still landing lies down first, so it can be picked up again at once.
        settleSpaceDrag()
        guard shownSection == .spaces, let card = spaceCards[id],
              let from = model.spaces.firstIndex(where: { $0.id == id }) else { return false }
        let anchor = value.grabAnchor ?? CGPoint(x: 0.5, y: 0.5)
        spaceDrag = BrowserLibrarySpaceDrag(
            spaceID: id,
            order: model.spaces.map(\.id),
            from: from,
            grab: CGPoint(x: card.frame.width * anchor.x, y: card.frame.height * anchor.y),
            pointer: value.location,
        )
        spaceTransitions.finishAll()
        // Over the other cards by layer order; the card keeps its place among the strip's views.
        spaceLift.layer?.zPosition = 1
        card.layer?.zPosition = 2
        spaceLift.isHidden = false
        spaceDragEvents.start(in: window)
        layoutSpaces()
        updateSpaceDrag(atWindowPoint: spacesDocument.convert(value.location, to: nil))
        return true
    }

    func updateSpaceDrag(atWindowPoint point: CGPoint) {
        guard var drag = spaceDrag, drag.phase == .dragging else { return }
        lastSpaceDragWindowPoint = point
        let old = drag.target
        let ticked = drag.move(
            to: spacesDocument.convert(point, from: nil),
            // Only over the strip does the card have a place.
            accepted: spacesScroll.frame.contains(convert(point, from: nil)),
            strip: BrowserLibraryLayout.spaceStrip(count: drag.order.count),
        )
        spaceDrag = drag
        if ticked, model.userPreferencesStore.hapticFeedbackEnabled {
            performSpaceDragTick()
        }
        if drag.target != old {
            layoutSpaces(animated: true)
        }
        layoutHeldSpaceCard()
    }

    /// Let go over the strip, the card takes the outlined place; anywhere else it goes back.
    func finishSpaceDrag(atWindowPoint point: CGPoint) {
        guard spaceDrag?.phase == .dragging else { return }
        updateSpaceDrag(atWindowPoint: point)
        endSpaceDrag(cancelled: false)
    }

    func cancelSpaceDrag() {
        guard let drag = spaceDrag else { return }
        if drag.phase == .settling {
            settleSpaceDrag()
        } else {
            endSpaceDrag(cancelled: true)
        }
    }

    /// Ends a drag at once: every card lies in its place.
    func settleSpaceDrag() {
        guard let drag = spaceDrag else { return }
        spaceDrag = nil
        spaceDragEvents.stop()
        spaceLanding.cancel()
        spaceLift.isHidden = true
        spaceDropMarker.isHidden = true
        spaceCards[drag.spaceID]?.alphaValue = 1
        spaceCards[drag.spaceID]?.layer?.zPosition = 0
        layoutSpaces()
    }

    private func endSpaceDrag(cancelled: Bool) {
        spaceDragEvents.stop()
        guard var drag = spaceDrag, let card = spaceCards[drag.spaceID] else {
            settleSpaceDrag()
            return
        }
        let target = cancelled ? nil : drag.target
        drag.phase = .settling
        spaceDrag = drag
        if let target, target != drag.from {
            model.moveSpace(id: drag.spaceID, toIndex: target)
        }
        // The others take their places in the Spaces' order; the let-go card flies to its own.
        layoutSpaces(animated: true)
        guard let place = model.spaces.firstIndex(where: { $0.id == drag.spaceID }) else {
            settleSpaceDrag()
            return
        }
        let from = card.frame
        let to = NSRect(
            origin: CGPoint(
                x: BrowserLibraryLayout.spaceCardX(place: place),
                y: BrowserLibraryLayout.spaceCardVerticalInset,
            ),
            size: from.size,
        )
        let fromOpacity = card.alphaValue
        spaceLanding.start(.landing) { [weak self, weak card] progress in
            guard let self, let card else { return }
            card.frame = BrowserNativeAnimation.interpolate(from, to, progress)
            card.alphaValue = fromOpacity + (1 - fromOpacity) * progress
            spaceLift.frame = card.frame
            // The shadow goes as the card comes down.
            spaceLift.alphaValue = 1 - progress
        } completion: { [weak self] in self?.settleSpaceDrag() }
    }

    /// The held card under the pointer by the point it was picked up at, kept inside the
    /// strip, and faint where it may not be dropped.
    private func layoutHeldSpaceCard() {
        guard let drag = spaceDrag, drag.phase == .dragging, let card = spaceCards[drag.spaceID] else { return }
        let visible = spacesScroll.contentView.bounds
        let size = card.frame.size
        card.frame.origin = CGPoint(
            x: min(max(drag.pointer.x - drag.grab.x, visible.minX), max(visible.maxX - size.width, visible.minX)),
            y: min(max(drag.pointer.y - drag.grab.y, visible.minY), max(visible.maxY - size.height, visible.minY)),
        )
        // Only the card dims: what it lies on stays solid, so the cards under it do not show through.
        card.alphaValue = drag.target == nil ? BrowserLibraryLayout.spaceCardRefusedOpacity : 1
        spaceLift.frame = card.frame
        spaceLift.alphaValue = 1
    }

    /// A card held near the strip's side edge scrolls the cards that way, faster deeper
    /// into the edge, so a Space can go to a place out of view.
    func autoscrollSpaceDrag(elapsed: TimeInterval) {
        guard let drag = spaceDrag, drag.phase == .dragging else { return }
        let clip = spacesScroll.contentView
        let visible = clip.bounds
        let point = spacesDocument.convert(lastSpaceDragWindowPoint, from: nil)
        if point != drag.pointer {
            // The cards scrolled under a still pointer.
            updateSpaceDrag(atWindowPoint: lastSpaceDragWindowPoint)
        }
        guard point.y >= visible.minY, point.y <= visible.maxY,
              point.x >= visible.minX - 8, point.x <= visible.maxX + 8 else { return }
        let edge = min(BrowserLibraryLayout.spaceDragScrollEdge, visible.width / 4)
        guard edge > 0 else { return }
        let speed: CGFloat
        if point.x < visible.minX + edge {
            speed = -min((visible.minX + edge - point.x) / edge, 1) * BrowserLibraryLayout.spaceDragScrollSpeed
        } else if point.x > visible.maxX - edge {
            speed = min((point.x - visible.maxX + edge) / edge, 1) * BrowserLibraryLayout.spaceDragScrollSpeed
        } else {
            return
        }
        let x = min(max(visible.minX + speed * elapsed, 0), max(spacesDocument.frame.width - visible.width, 0))
        guard x != visible.minX else { return }
        clip.scroll(to: CGPoint(x: x, y: 0))
        spacesScroll.reflectScrolledClipView(clip)
        updateSpaceDrag(atWindowPoint: lastSpaceDragWindowPoint)
    }
}

// MARK: - BrowserLibraryDocument

private final class BrowserLibraryDocument: NSView {
    override var isFlipped: Bool { true }
}

// MARK: - BrowserLibraryScrollView

/// Scrolls on the main thread. A responsive scroll view takes a gesture's later events off
/// the main event path, out of reach of the swipe that closes the Library.
private final class BrowserLibraryScrollView: NSScrollView {
    override class var isCompatibleWithResponsiveScrolling: Bool { false }
}

// MARK: - BrowserLibrarySectionButton

/// A column button: an icon over a title, lit when its section shows.
private final class BrowserLibrarySectionButton: BrowserNativePressableView {
    // MARK: Private

    private static let iconCenterY: CGFloat = 30.5
    private static let labelTop: CGFloat = 48

    // MARK: Internal

    var isSelected = false {
        didSet {
            guard isSelected != oldValue else { return }
            updateIcon()
            needsDisplay = true
            // A section that becomes the shown one plays its icon's motion as it fills in.
            if isSelected, window != nil, !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
                playIcon()
            }
        }
    }

    private let section: BrowserLibrarySection
    private let iconLayer = CALayer()

    private var iconScale: CGFloat {
        window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2
    }

    private var iconColors: BrowserLibrarySectionIcon.Colors {
        var colors: BrowserLibrarySectionIcon.Colors?
        effectiveAppearance.performAsCurrentDrawingAppearance {
            colors = BrowserLibrarySectionIcon.Colors(
                outline: (isSelected
                    ? BrowserChromeColors.librarySectionSelectedIcon
                    : BrowserChromeColors.librarySectionText).cgColor,
                fill: BrowserChromeColors.librarySectionSelectedIconFill.cgColor,
            )
        }
        return colors!
    }

    init(section: BrowserLibrarySection) {
        self.section = section
        super.init(frame: .zero)
        setAccessibilityLabel(section.title)
        setAccessibilityIdentifier("browser.library.section.\(section.rawValue)")
        cornerRadius = 12
        strokeWidth = 0
        iconLayer.contentsGravity = .center
        iconLayer.actions = ["contents": NSNull(), "position": NSNull(), "bounds": NSNull()]
        layer?.addSublayer(iconLayer)
        updateIcon()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        let size = BrowserLibrarySectionIcon.canvas
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        iconLayer.bounds = CGRect(origin: .zero, size: size)
        // A flipped view's layer counts from the top as the view does.
        iconLayer.position = CGPoint(x: bounds.midX, y: isFlipped ? Self.iconCenterY : bounds.height - Self.iconCenterY)
        CATransaction.commit()
    }

    override func viewDidChangeBackingProperties() {
        super.viewDidChangeBackingProperties()
        updateIcon()
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        updateIcon()
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        if isSelected || isHovered {
            (isSelected ? BrowserChromeColors.librarySectionSelected : BrowserChromeColors.librarySectionHover)
                .setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 12, yRadius: 12).fill()
        }
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = .center
        paragraph.lineBreakMode = .byWordWrapping
        let attributes: [NSAttributedString.Key: Any] = [
            .paragraphStyle: paragraph,
            .font: NSFont.systemFont(ofSize: 11, weight: .bold),
            .foregroundColor: isSelected
                ? BrowserChromeColors.librarySectionSelectedText
                : BrowserChromeColors.librarySectionText,
        ]
        (section.title as NSString).draw(
            in: NSRect(x: 0, y: Self.labelTop, width: bounds.width, height: bounds.height - Self.labelTop),
            withAttributes: attributes,
        )
    }

    private func updateIcon() {
        iconLayer.contentsScale = iconScale
        iconLayer.contents = BrowserLibrarySectionIcon.image(
            for: section,
            selected: isSelected,
            colors: iconColors,
            scale: iconScale,
        )
    }

    private func playIcon() {
        let pictures = BrowserLibrarySectionIcon.motion(
            for: section,
            selected: isSelected,
            colors: iconColors,
            scale: iconScale,
        )
        guard pictures.count > 1 else { return }
        let motion = CAKeyframeAnimation(keyPath: "contents")
        motion.values = pictures
        motion.calculationMode = .discrete
        motion.duration = BrowserLibrarySectionIcon.duration(for: section)
        iconLayer.add(motion, forKey: "motion")
    }
}

// MARK: - BrowserLibraryColumnShade

private final class BrowserLibraryColumnShade: NSView {
    private let gradient = CAGradientLayer()
    private let edge = CALayer()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.addSublayer(gradient)
        layer?.addSublayer(edge)
        gradient.startPoint = CGPoint(x: 0, y: 0.5)
        gradient.endPoint = CGPoint(x: 1, y: 0.5)
        for sublayer in [gradient, edge] as [CALayer] {
            sublayer.actions = [
                "bounds": NSNull(),
                "position": NSNull(),
                "colors": NSNull(),
                "backgroundColor": NSNull(),
            ]
        }
        updateColors()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func hitTest(_: NSPoint) -> NSView? { nil }

    override func layout() {
        super.layout()
        gradient.frame = CGRect(x: 0, y: 0, width: max(bounds.width - 1, 0), height: bounds.height)
        edge.frame = CGRect(x: max(bounds.width - 1, 0), y: 0, width: 1, height: bounds.height)
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        updateColors()
    }

    private func updateColors() {
        effectiveAppearance.performAsCurrentDrawingAppearance {
            // From the list's own shade at the window edge to a lift at the list.
            gradient.colors = [
                BrowserLibraryLayout.listShade.cgColor,
                BrowserChromeColors.libraryColumnLight.cgColor,
            ]
            edge.backgroundColor = BrowserChromeColors.libraryColumnEdge.cgColor
        }
    }
}

// MARK: - BrowserLibraryRowContent

struct BrowserLibraryRowContent {
    let title: String
    let detail: String
    let faviconPageURL: String?
    /// The page's saved icon, in place of the square.
    var faviconImage: NSImage?
    let fileIcon: NSImage?
    let progress: Double?
    let onOpen: () -> Void
    let menu: () -> NSMenu
    /// The archived tab or download the row stands for.
    var identity = ""
    /// A switch at the row's end, shown when set.
    var isOn: Bool?
    var onToggle: ((Bool) -> Void)?
    /// A finished download's file, which the row can be dragged out as.
    var fileURL: URL?
    /// A download row shows "…" for its menu, and its full name, while hovered.
    var isDownload = false
    /// The list's finished downloads, which Space previews beside the row's file.
    var downloadFiles = [URL]()
}

// MARK: - BrowserLibraryRow

final class BrowserLibraryRow: BrowserNativePressableView {
    /// A row's name waits longer than a button's before its tooltip shows.
    override var tooltipTarget: BrowserTooltipCoordinator.Target { .row }

    // MARK: Private

    private let content: BrowserLibraryRowContent
    private let moreButton = BrowserNativeChromeButton(
        symbol: "ellipsis",
        title: BrowserStrings.downloadsMoreActions,
        style: .libraryRowMore,
        action: {},
    )
    private let favicon = BrowserFaviconNSView()
    private let pageIcon = NSImageView()
    private let title = NSTextField(labelWithString: "")
    private let detail = NSTextField(labelWithString: "")
    private let toggle = BrowserActionToggle()
    /// A Boost's site sits on a white-framed tile instead of beside a bare icon.
    private let tile = BrowserNativeSurface()

    var isMoreButtonShown: Bool { !moreButton.isHidden }

    private var isTiled: Bool { content.isOn != nil }

    // MARK: Internal

    init(content: BrowserLibraryRowContent) {
        self.content = content
        super.init(frame: .zero)
        setAccessibilityLabel(content.title)
        onClick = { [content] _ in content.onOpen() }
        menuProvider = { [content] in content.menu() }
        pressedScale = 1
        if isTiled {
            tile.fillColor = NSColor(white: 0.9, alpha: 1)
            tile.strokeColor = .white
            tile.strokeWidth = 2.5
            tile.cornerRadius = 9
            addSubview(tile)
        }
        if let image = content.faviconImage {
            pageIcon.image = image
            pageIcon.imageScaling = .scaleProportionallyUpOrDown
            addSubview(pageIcon)
        } else if let page = content.faviconPageURL {
            // A page without its icon is a plain square, as in the sidebar.
            favicon.fallback = .square
            favicon.update(url: nil, pageURLString: page)
            addSubview(favicon)
        } else if content.isDownload, let url = content.fileURL, FileManager.default.fileExists(atPath: url.path) {
            // A finished download shows the file itself: the picture, or its QuickLook thumbnail.
            let thumbnail = BrowserDownloadThumbnailView(frame: NSRect(x: 10, y: 16, width: 24, height: 24))
            addSubview(thumbnail)
            thumbnail.show(url, side: 24)
        } else if let icon = content.fileIcon {
            let image = NSImageView(image: icon)
            image.imageScaling = .scaleProportionallyUpOrDown
            image.frame = NSRect(x: 10, y: 16, width: 24, height: 24)
            addSubview(image)
        }
        title.stringValue = content.title
        title.font = .systemFont(ofSize: 14)
        title.textColor = BrowserChromeColors.libraryRowTitle
        title.lineBreakMode = .byTruncatingTail
        detail.stringValue = content.detail
        detail.font = .systemFont(ofSize: 12)
        detail.textColor = BrowserChromeColors.libraryRowDetail
        detail.lineBreakMode = .byTruncatingTail
        addSubview(title)
        addSubview(detail)
        if let isOn = content.isOn {
            toggle.controlSize = .mini
            toggle.state = isOn ? .on : .off
            toggle.setAccessibilityLabel(content.title)
            toggle.setAccessibilityIdentifier("browser.library.row-switch.\(content.identity)")
            toggle.onChange = { [content] on in content.onToggle?(on) }
            addSubview(toggle)
        }
        moreButton.isHidden = true
        guard content.isDownload else { return }
        tooltipTitle = content.title
        moreButton.onAction = { [weak self] in self?.showMoreMenu() }
        addSubview(moreButton)
        if let url = content.fileURL {
            onBeginDragSession = { [weak self] _ in
                guard let self else { return false }
                return BrowserDownloadFileDrag.shared.begin(fileURL: url, from: self) { [weak self] in
                    self?.resetInteraction()
                }
            }
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        // A site's icon at 16 pt, or 22 pt on a Boost's 44 pt tile.
        tile.frame = NSRect(x: 6, y: 6, width: 44, height: 44)
        favicon.frame = isTiled
            ? NSRect(x: 17, y: 17, width: 22, height: 22)
            : NSRect(x: 14, y: (bounds.height - 16) / 2, width: 16, height: 16)
        pageIcon.frame = favicon.frame
        let moreSize = BrowserNativeChromeButtonStyle.libraryRowMore.size
        // Its dots center 28 pt in from the row's end.
        moreButton.frame = NSRect(
            x: bounds.width - moreSize / 2 - 28.25,
            y: (bounds.height - moreSize) / 2,
            width: moreSize,
            height: moreSize,
        )
        // Text stops short of the trailing edge, where the row's controls sit.
        var trailing: CGFloat = content.isOn == nil ? 33 : 8 + 26 + 8
        if content.isOn != nil {
            toggle.frame = NSRect(x: bounds.width - 8 - 26, y: (bounds.height - 16) / 2, width: 26, height: 16)
        }
        if content.isDownload {
            trailing += moreSize + 4
        }
        // A label draws 2 pt in from its frame.
        let textX: CGFloat = isTiled ? 56 : 42
        title.frame = NSRect(x: textX, y: 10.75, width: max(bounds.width - textX - trailing, 0), height: 17)
        detail.frame = NSRect(x: textX, y: 29.75, width: max(bounds.width - textX - trailing, 0), height: 15)
    }

    override func interactionChanged() {
        super.interactionChanged()
        if content.isDownload {
            moreButton.isHidden = !isHovered
            // Space previews a finished file while the pointer rests on it.
            if let url = content.fileURL {
                BrowserDownloadSpacePreview.shared.hover(
                    url,
                    among: content.downloadFiles,
                    row: self,
                    hovered: isHovered,
                )
            }
        }
        title.textColor = isHovered ? BrowserChromeColors.libraryRowTitleHover : BrowserChromeColors.libraryRowTitle
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        if isHovered {
            BrowserChromeColors.libraryRowHover.setFill()
            NSBezierPath(roundedRect: bounds, xRadius: 12, yRadius: 12).fill()
        }
        if let progress = content.progress {
            BrowserChromeColors.rowHover.setFill()
            NSRect(x: 44, y: bounds.height - 6, width: bounds.width - 52, height: 2).fill()
            NSColor.controlAccentColor.setFill()
            NSRect(x: 44, y: bounds.height - 6, width: (bounds.width - 52) * progress, height: 2).fill()
        }
    }

    func showMoreMenu() {
        let menu = content.menu()
        guard !menu.items.isEmpty else { return }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: moreButton.bounds.maxY + 4), in: moreButton)
        synchronizeHoverWithPointer()
    }
}

// MARK: - BrowserLibraryMediaTile

/// A picture from a media folder; a click opens it. A saved capture's menu
/// also reaches its page and sends or deletes it.
private final class BrowserLibraryMediaTile: BrowserNativePressableView {
    private let url: URL
    /// The picture fits inside the card with a white frame around it.
    private let image = NSImageView()

    init(url: URL, model: BrowserChromeModel) {
        self.url = url
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 12
        layer?.cornerCurve = .continuous
        layer?.masksToBounds = true
        layer?.backgroundColor = BrowserChromeColors.libraryCardFill.cgColor
        setAccessibilityLabel(url.lastPathComponent)
        image.imageScaling = .scaleAxesIndependently
        image.wantsLayer = true
        image.layer?.borderColor = NSColor.white.cgColor
        image.layer?.borderWidth = 2
        addSubview(image)
        onClick = { _ in NSWorkspace.shared.open(url) }
        menuProvider = { [weak self, weak model] in
            let menu = BrowserNativeMenus.menu()
            if let store = BrowserCaptureStore.shared, let capture = store.capture(forFileURL: url) {
                self?.addCaptureItems(to: menu, capture: capture, store: store, model: model)
                menu.addItem(.separator())
            }
            BrowserNativeMenus.add(BrowserStrings.libraryRevealInFinder, to: menu) {
                NSWorkspace.shared.activateFileViewerSelecting([url])
            }
            return menu
        }
        Task.detached { [weak self] in
            let data = try? Data(contentsOf: url, options: .mappedIfSafe)
            let thumbnail = data.flatMap { BrowserImageThumbnailer.image(data: $0, maximumPixelSize: 400) }
            await MainActor.run {
                self?.image.image = thumbnail
                self?.needsLayout = true
            }
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        let area = bounds.insetBy(dx: 8, dy: 8)
        guard let size = image.image?.size, size.width > 0, size.height > 0, area.width > 0, area.height > 0 else {
            image.frame = area
            return
        }
        let scale = min(area.width / size.width, area.height / size.height)
        let fitted = NSSize(width: (size.width * scale).rounded(), height: (size.height * scale).rounded())
        image.frame = NSRect(
            x: area.midX - fitted.width / 2,
            y: area.midY - fitted.height / 2,
            width: fitted.width,
            height: fitted.height,
        )
    }

    private func addCaptureItems(
        to menu: NSMenu,
        capture: BrowserCapture,
        store: BrowserCaptureStore,
        model: BrowserChromeModel?,
    ) {
        let pageURL = capture.pageURL.flatMap(URL.init(string:))
        BrowserNativeMenus
            .add(BrowserStrings.libraryCaptureCopyURL, to: menu, enabled: pageURL != nil) { [weak model] in
                guard let pageURL else { return }
                if let model {
                    model.copyPageLink(pageURL.absoluteString)
                } else {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(pageURL.absoluteString, forType: .string)
                }
            }
        BrowserNativeMenus
            .add(BrowserStrings.libraryCaptureOpenURL, to: menu, enabled: pageURL != nil) { [weak model] in
                guard let pageURL else { return }
                model?.closeLibrary()
                model?.openURLInNewTab(pageURL)
            }
        let fileURL = store.fileURL(for: capture)
        for (title, name) in [
            (BrowserStrings.libraryCaptureAirDrop, NSSharingService.Name.sendViaAirDrop),
            (BrowserStrings.libraryCaptureSendMessage, NSSharingService.Name.composeMessage),
        ] {
            let service = NSSharingService(named: name)
            BrowserNativeMenus.add(title, to: menu, enabled: service?.canPerform(withItems: [fileURL]) == true) {
                service?.perform(withItems: [fileURL])
            }
        }
        BrowserNativeMenus.add(BrowserStrings.libraryCaptureDelete, to: menu) { [weak self] in
            let alert = BrowserAlert()
            alert.symbolName = "trash"
            alert.messageText = BrowserStrings.libraryCaptureDeleteTitle
            alert.informativeText = BrowserStrings.libraryCaptureDeleteDetail
            alert.addButton(withTitle: BrowserStrings.menuDelete).hasDestructiveAction = true
            alert.addButton(withTitle: BrowserStrings.cancelAction)
            let delete = { (response: NSApplication.ModalResponse) in
                if response == .alertFirstButtonReturn { store.delete(capture) }
            }
            if let window = self?.window {
                alert.beginSheetModal(for: window, completionHandler: delete)
            } else {
                delete(alert.runModal())
            }
        }
    }
}

// MARK: - BrowserLibraryEmptyState

private final class BrowserLibraryEmptyState: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }

    // MARK: Private

    private let icon = NSImageView()
    private let title = NSTextField(labelWithString: BrowserStrings.libraryEmptyTitle)
    private let detail = NSTextField(wrappingLabelWithString: "")

    init() {
        super.init(frame: .zero)
        title.font = .systemFont(ofSize: 15, weight: .semibold)
        title.textColor = BrowserChromeColors.sidebarRowText
        title.alignment = .center
        detail.font = .systemFont(ofSize: 12)
        detail.textColor = BrowserChromeColors.sidebarDimText
        detail.alignment = .center
        detail.maximumNumberOfLines = 3
        for view in [icon, title, detail] {
            addSubview(view)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        let midY = bounds.midY
        icon.frame = NSRect(x: bounds.midX - 24, y: midY - 76, width: 48, height: 48)
        title.frame = NSRect(x: 12, y: midY - 18, width: bounds.width - 24, height: 20)
        detail.frame = NSRect(x: 24, y: midY + 6, width: bounds.width - 48, height: 48)
    }

    override func hitTest(_: NSPoint) -> NSView? { nil }

    func configure(symbol: String, detail text: String) {
        icon.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 36, weight: .light))
        icon.contentTintColor = BrowserChromeColors.sidebarDimText
        detail.stringValue = text
    }
}

// MARK: - BrowserLibrarySpaceCard

/// A Space drawn like its sidebar, on its own theme: its icon and name, then its
/// rows with their icons. A click goes to it.
private final class BrowserLibrarySpaceCard: BrowserNativePressableView {
    // MARK: Private

    private static let rowStep: CGFloat = 41
    /// The header line's middle, and the first row's, below the card's top.
    private static let headerCenter: CGFloat = 33
    private static let firstRowCenter: CGFloat = 72

    override var isFlipped: Bool { true }

    // MARK: Internal

    var onOpen: () -> Void = {}
    var onEditTheme: () -> Void = {}

    private let editButton = BrowserNativeChromeButton(
        symbol: "paintbrush.pointed.fill",
        title: "",
        style: .librarySpaceCardControl,
        action: {},
    )
    /// The window's profile, which every Space in it browses with.
    private let profileChip = BrowserLibraryProfileChip()
    private let moreButton = BrowserNativeChromeButton(symbol: "ellipsis", title: "", style: .chrome, action: {})
    private let background = BrowserChromeBackgroundNSView()
    private let icon = NSImageView()
    /// Shows the card moves; the whole card can be dragged.
    private let handle = NSImageView()
    private let title = NSTextField(labelWithString: "")
    private var rowViews = [NSView]()
    private var rows = [BrowserLibrarySpaceRow]()

    init() {
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 12
        layer?.cornerCurve = .continuous
        layer?.masksToBounds = true
        layer?.borderWidth = 1
        pressedScale = 0.985
        onClick = { [weak self] _ in self?.onOpen() }
        addSubview(background)
        title.font = .systemFont(ofSize: 13, weight: .semibold)
        title.lineBreakMode = .byTruncatingTail
        addSubview(icon)
        addSubview(title)
        addSubview(profileChip)
        editButton.setAccessibilityLabel(BrowserStrings.spaceEditThemeAction)
        editButton.toolTip = BrowserStrings.spaceEditThemeAction
        editButton.onRelease = { [weak self] in self?.onEditTheme() }
        moreButton.setAccessibilityLabel(BrowserStrings.libraryMoreActions)
        moreButton.onRelease = { [weak self] in
            guard let self else { return }
            menuProvider?().popUp(positioning: nil, at: NSPoint(x: 0, y: moreButton.bounds.maxY + 4), in: moreButton)
        }
        handle.image = NSImage(
            systemSymbolName: "arrow.up.and.down.and.arrow.left.and.right",
            accessibilityDescription: nil,
        )?
            .withSymbolConfiguration(.init(pointSize: 11, weight: .medium))
        addSubview(handle)
        addSubview(editButton)
        addSubview(moreButton)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        background.frame = bounds
        let header = Self.headerCenter
        icon.frame = NSRect(x: 16, y: header - 8, width: 16, height: 16)
        // The brush's middle sits 27 pt in from the card's end.
        editButton.frame = NSRect(x: bounds.width - 39.25, y: header - 12, width: 24, height: 24)
        // The handle and "…" sit 22 pt in from the bottom corners.
        moreButton.frame = NSRect(x: bounds.width - 34.5, y: bounds.height - 34, width: 24, height: 24)
        handle.frame = NSRect(x: 13.5, y: bounds.height - 30, width: 16, height: 16)
        let titleX: CGFloat = icon.image == nil ? 16 : 44
        // The name takes what it needs; the profile chip follows it 12 pt on, and goes
        // when the name would be left too little room.
        let available = max(editButton.frame.minX - 6 - titleX, 0)
        let titleWidth = ceil(title.attributedStringValue.size().width) + 4
        let chipWidth = profileChip.preferredWidth
        profileChip.isHidden = available - chipWidth - 10 < 40
        let shownTitleWidth = profileChip.isHidden ? available : min(titleWidth, available - chipWidth - 10)
        title.frame = NSRect(x: titleX, y: header - 9, width: shownTitleWidth, height: 18)
        profileChip.frame = NSRect(x: title.frame.maxX + 10, y: header - 9, width: chipWidth, height: 18)
        var y = Self.firstRowCenter - 10
        for (view, row) in zip(rowViews, rows) {
            let isDivider = row == .divider
            let height: CGFloat = isDivider ? 1 : 20
            let top = isDivider ? y + 6 : y
            view.frame = NSRect(x: 16, y: top, width: bounds.width - 32, height: height)
            view.isHidden = top + height > bounds.height - 44
            y += isDivider ? 14 : Self.rowStep
        }
    }

    func update(
        space: BrowserChromeModel.Space,
        theme: BrowserSpaceTheme?,
        rows: [BrowserLibrarySpaceRow],
        isSelected: Bool,
        profileName: String,
    ) {
        background.setTheme(theme, animated: false)
        if profileChip.name != profileName {
            profileChip.name = profileName
            needsLayout = true
        }
        background.mode = .black
        // A Space without a color is a faint card over the list; a colored one shows its theme.
        background.isHidden = theme == nil
        layer?.backgroundColor = BrowserChromeColors.libraryCardFill.cgColor
        let palette = theme?.chromePalette
        appearance = palette.flatMap { NSAppearance(named: $0.isLightContent ? .aqua : .darkAqua) }
        title.stringValue = space.title
        title.textColor = BrowserChromeColors.sidebarDimText
        icon.image = BrowserIconImage.image(named: space.systemImageName, pointSize: 13)
        icon.contentTintColor = BrowserChromeColors.sidebarDimText
        handle.contentTintColor = BrowserChromeColors.sidebarDimText
        setAccessibilityLabel(space.title)
        layer?.borderColor = (isSelected ? NSColor.controlAccentColor : .clear).cgColor
        guard rows != self.rows else { return }
        self.rows = rows
        rowViews.forEach { $0.removeFromSuperview() }
        let textColor = palette?.title.nsColor ?? BrowserChromeColors.sidebarRowText
        rowViews = rows.map { row in
            let view: NSView =
                switch row {
                case .divider:
                    BrowserLibrarySpaceDivider()
                case .tab(let title, let faviconURL, let urlString):
                    BrowserLibrarySpaceRowView(title: title, color: textColor) { favicon in
                        favicon.update(url: faviconURL, pageURLString: urlString)
                    }
                case .folder(let title):
                    BrowserLibrarySpaceRowView(title: title, color: textColor, folder: true)
                }
            addSubview(view)
            return view
        }
        needsLayout = true
    }
}

// MARK: - BrowserLibraryProfileChip

/// A sunken capsule with a smiling avatar and the profile's name.
private final class BrowserLibraryProfileChip: NSView {
    private static let font = NSFont.systemFont(ofSize: 11, weight: .semibold)

    override var isFlipped: Bool { true }

    var name = "" {
        didSet {
            setAccessibilityLabel(name)
            needsDisplay = true
        }
    }

    /// The avatar, the name and the padding around them.
    var preferredWidth: CGFloat {
        24 + ceil((name as NSString).size(withAttributes: textAttributes).width) + 8
    }

    private var textAttributes: [NSAttributedString.Key: Any] {
        [.font: Self.font, .foregroundColor: BrowserChromeColors.librarySpaceCardControl]
    }

    override func draw(_: NSRect) {
        BrowserChromeColors.librarySpaceChip.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: bounds.height / 2, yRadius: bounds.height / 2).fill()
        let avatar = NSRect(x: 6, y: (bounds.height - 14) / 2, width: 14, height: 14)
        BrowserChromeColors.librarySpaceAvatar.setFill()
        NSBezierPath(ovalIn: avatar).fill()
        BrowserChromeColors.librarySpaceAvatarFace.set()
        for eyeX in [avatar.midX - 2.4, avatar.midX + 2.4] {
            NSBezierPath(
                roundedRect: NSRect(x: eyeX - 0.7, y: avatar.minY + 3.6, width: 1.4, height: 2.6),
                xRadius: 0.7,
                yRadius: 0.7,
            ).fill()
        }
        let smile = NSBezierPath()
        smile.appendArc(
            withCenter: NSPoint(x: avatar.midX, y: avatar.midY + 0.2),
            radius: 3.6,
            startAngle: 30,
            endAngle: 150,
        )
        smile.lineWidth = 1.2
        smile.lineCapStyle = .round
        smile.stroke()
        let size = (name as NSString).size(withAttributes: textAttributes)
        (name as NSString).draw(
            in: NSRect(x: 24, y: (bounds.height - size.height) / 2, width: bounds.width - 30, height: size.height),
            withAttributes: textAttributes,
        )
    }

    override func hitTest(_: NSPoint) -> NSView? { nil }
}

// MARK: - BrowserLibraryEaselContent

struct BrowserLibraryEaselContent {
    let id: String
    let title: String
    let onOpen: () -> Void
    let menu: () -> NSMenu
}

// MARK: - BrowserLibraryEaselTile

/// An Easel's card: a framed panel with the Easel mark over its name.
private final class BrowserLibraryEaselTile: BrowserNativePressableView {
    override var isFlipped: Bool { true }

    private let mark = NSImageView()
    private let title = NSTextField(wrappingLabelWithString: "")

    private var panel: NSRect { bounds.insetBy(dx: 8, dy: 8) }

    init(content: BrowserLibraryEaselContent) {
        super.init(frame: .zero)
        setAccessibilityLabel(content.title)
        onClick = { _ in content.onOpen() }
        menuProvider = { content.menu() }
        pressedScale = 0.97
        mark.image = NSImage(systemSymbolName: "scribble.variable", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 18, weight: .bold))
        mark.contentTintColor = BrowserChromeColors.libraryEaselMark
        addSubview(mark)
        title.stringValue = content.title
        title.font = .systemFont(ofSize: 14, weight: .bold)
        title.textColor = BrowserChromeColors.libraryEaselTitle
        title.maximumNumberOfLines = 3
        title.lineBreakMode = .byWordWrapping
        title.cell?.truncatesLastVisibleLine = true
        addSubview(title)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func layout() {
        super.layout()
        // The name sits on the panel's bottom-left; the mark stands just above it.
        let width = max(panel.width - 17, 0)
        title.preferredMaxLayoutWidth = width
        let height = ceil(title.sizeThatFits(NSSize(width: width, height: .greatestFiniteMagnitude)).height)
        title.frame = NSRect(x: panel.minX + 8.5, y: panel.maxY - 10 - height, width: width, height: height)
        mark.frame = NSRect(x: panel.minX + 8.5, y: title.frame.minY - 19, width: 22, height: 22)
    }

    override func draw(_ dirtyRect: NSRect) {
        super.draw(dirtyRect)
        BrowserChromeColors.libraryCardFill.setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 12, yRadius: 12).fill()
        let inner = NSBezierPath(roundedRect: panel.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8)
        BrowserChromeColors.libraryEaselPanel.setFill()
        inner.fill()
        BrowserChromeColors.libraryEaselPanelEdge.setStroke()
        inner.lineWidth = 1
        inner.stroke()
        if isHovered {
            BrowserChromeColors.libraryRowHover.setFill()
            inner.fill()
        }
    }
}

// MARK: - BrowserLibraryNewSpaceButton

/// A light disc with a dark plus after the last Space; it starts a new one.
private final class BrowserLibraryNewSpaceButton: BrowserNativePressableView {
    // MARK: Private

    private let plus = NSImageView()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.backgroundColor = NSColor.white.withAlphaComponent(0.92).cgColor
        pressedScale = 0.92
        plus.image = NSImage(systemSymbolName: "plus", accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 13, weight: .semibold))
        plus.contentTintColor = .black
        addSubview(plus)
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(BrowserStrings.spaceNewAction)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    // MARK: Internal

    override func layout() {
        super.layout()
        layer?.cornerRadius = min(bounds.width, bounds.height) / 2
        plus.frame = bounds.insetBy(dx: 6, dy: 6)
    }
}

// MARK: - BrowserLibrarySpaceRowView

private final class BrowserLibrarySpaceRowView: NSView {
    // MARK: Internal

    override var isFlipped: Bool { true }

    // MARK: Private

    private let favicon = BrowserFaviconNSView()
    private let symbol = NSImageView()
    private let label = NSTextField(labelWithString: "")

    init(title: String, color: NSColor, folder: Bool = false, configure: (BrowserFaviconNSView) -> Void = { _ in }) {
        super.init(frame: .zero)
        label.stringValue = title
        label.font = .systemFont(ofSize: 14, weight: folder ? .medium : .regular)
        label.textColor = color
        label.lineBreakMode = .byTruncatingTail
        addSubview(label)
        if folder {
            symbol.image = NSImage(systemSymbolName: "folder", accessibilityDescription: nil)
            symbol.contentTintColor = color
            addSubview(symbol)
        } else {
            configure(favicon)
            addSubview(favicon)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func hitTest(_: NSPoint) -> NSView? { nil }

    override func layout() {
        super.layout()
        favicon.frame = NSRect(x: 0, y: (bounds.height - 16) / 2, width: 16, height: 16)
        symbol.frame = favicon.frame
        label.frame = NSRect(x: 28, y: (bounds.height - 18) / 2, width: max(bounds.width - 28, 0), height: 18)
    }
}

// MARK: - BrowserLibrarySpaceDivider

/// The line between a Space's pinned rows and its temporary tabs.
private final class BrowserLibrarySpaceDivider: NSView {
    override var wantsUpdateLayer: Bool { true }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func hitTest(_: NSPoint) -> NSView? { nil }

    override func updateLayer() {
        layer?.backgroundColor = BrowserChromeColors.sidebarDivider.cgColor
    }
}

// MARK: - BrowserLibrarySpaceRow

/// One line of a Space's card: what its sidebar shows, pinned rows first.
enum BrowserLibrarySpaceRow: Equatable {
    case tab(title: String, faviconURL: URL?, urlString: String)
    case folder(title: String)
    case divider

    /// Pinned tabs and top-level folders in sidebar order, then the temporary tabs,
    /// with a divider between them when there are both.
    static func rows(for spaceID: String, in snapshot: BrowserSidebarSnapshot) -> [Self] {
        let tree = BrowserSidebarTabTree(snapshot: snapshot)
        let pinned: [Self] = tree.items(in: .pinned(spaceID)).compactMap { item in
            switch item {
            case .tab(let id):
                snapshot.tab(withID: id).map {
                    .tab(title: $0.displayTitle, faviconURL: $0.faviconURL, urlString: $0.urlString)
                }
            case .folder(let id):
                snapshot.pinnedTabFolder(withID: id).map { .folder(title: $0.title) }
            }
        }
        let temporary: [Self] = tree.items(in: .temporary(spaceID)).compactMap { item in
            guard case .tab(let id) = item, let tab = snapshot.tab(withID: id) else { return nil }
            return .tab(title: tab.displayTitle, faviconURL: tab.faviconURL, urlString: tab.urlString)
        }
        return pinned.isEmpty || temporary.isEmpty ? pinned + temporary : pinned + [.divider] + temporary
    }
}
