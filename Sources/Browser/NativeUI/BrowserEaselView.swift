// BrowserEaselView.swift

import AppKit
import UniformTypeIdentifiers
import WebKit

// MARK: - BrowserEaselView

/// An Easel on screen: the canvas scrolls down the page, the tools float at the
/// bottom leading corner and Share at the bottom trailing one.
@MainActor final class BrowserEaselView: NSView {
    override var isFlipped: Bool { true }

    // MARK: Internal

    let easelID: String
    let editor: BrowserEaselEditor?
    let canvas: BrowserEaselCanvasView

    /// The tab's title follows the Easel's.
    var onDocumentChange: ((BrowserEaselEditor) -> Void)?
    var onCapture: ((String) -> Void)?
    var onOpenCapture: ((BrowserEaselCapture) -> Void)?
    var onOpenLink: ((URL) -> Void)?
    /// Share View-Only Link…; nil where the window cannot share.
    var onShareLink: ((String) -> Void)?
    /// Asks the page of a live capture for a new picture.
    var refreshLiveCapture: ((BrowserEaselCapture, @escaping @MainActor (Data?) -> Void) -> Void)?

    // MARK: Private

    private let store: BrowserEaselStore
    private let scroll = NSScrollView()
    private let toolbar = BrowserEaselToolbar()
    /// Share sits on the same floating panel as the tools.
    private let sharePanel = BrowserEaselToolbar(tools: [], showsCapture: false)
    private let shareButton = BrowserEaselToolbarButton(
        symbol: "person.crop.circle.badge.plus",
        title: BrowserStrings.easelShare,
    )
    private let missingLabel = NSTextField(labelWithString: BrowserStrings.easelMissing)
    private var storeObserver: NSObjectProtocol?
    private var liveTimer: Timer?
    private var pendingLiveRefreshes = Set<String>()
    private lazy var offersTitle = editor.map { Self.isBrandNew($0.document) } ?? false

    var onCopyPageLink: ((String) -> Void)? {
        get { canvas.onCopyPageLink }
        set { canvas.onCopyPageLink = newValue }
    }

    init(easelID: String, store: BrowserEaselStore) {
        self.easelID = easelID
        self.store = store
        let document = store.document(id: easelID)
        self.editor = document.map { BrowserEaselEditor(document: $0) }
        self.canvas = BrowserEaselCanvasView(store: store)
        super.init(frame: .zero)
        wantsLayer = true
        layer?.masksToBounds = true
        scroll.drawsBackground = false
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.autohidesScrollers = true
        // A pinch zooms in on the canvas, which fills the width at its smallest.
        scroll.allowsMagnification = true
        scroll.minMagnification = 1
        scroll.maxMagnification = 4
        scroll.scrollerStyle = .overlay
        scroll.documentView = canvas
        scroll.contentView.postsBoundsChangedNotifications = true
        addSubview(scroll)
        addSubview(toolbar)
        sharePanel.addSubview(shareButton)
        addSubview(sharePanel)
        missingLabel.alignment = .center
        missingLabel.textColor = .secondaryLabelColor
        missingLabel.font = .systemFont(ofSize: 13)
        missingLabel.isHidden = editor != nil
        addSubview(missingLabel)
        toolbar.isHidden = editor == nil
        sharePanel.isHidden = editor == nil
        setAccessibilityIdentifier("browser.easel")

        canvas.editor = editor
        canvas.onToolChange = { [weak self] tool in self?.toolbar.selectedTool = tool }
        canvas.onDocumentChange = { [weak self] in self?.documentChanged() }
        canvas.onOpenCapture = { [weak self] capture in self?.onOpenCapture?(capture) }
        canvas.onOpenLink = { [weak self] url in self?.onOpenLink?(url) }
        toolbar.onSelectTool = { [weak self] tool in self?.canvas.select(tool: tool) }
        toolbar.onCapture = { [weak self] in
            guard let self else { return }
            onCapture?(easelID)
        }
        shareButton.onClick = { [weak self] in self?.showShareMenu() }
        editor?.onChange = { [weak self] document in
            guard let self else { return }
            self.offersTitle = false
            store.save(document)
            documentChanged()
        }
        self.storeObserver = NotificationCenter.default.addObserver(
            forName: BrowserEaselStore.didChangeNotification,
            object: store,
            queue: .main,
        ) { [weak self] notification in
            let id = notification.userInfo?["id"] as? String
            MainActor.assumeIsolated {
                guard let self, id == self.easelID else { return }
                self.storeChanged()
            }
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    isolated deinit {
        liveTimer?.invalidate()
        if let storeObserver { NotificationCenter.default.removeObserver(storeObserver) }
    }

    override func layout() {
        super.layout()
        scroll.frame = bounds
        canvas.layoutForWidth(scroll.contentSize.width, visibleHeight: scroll.contentSize.height)
        let toolbarSize = toolbar.fittingSize
        toolbar.frame = CGRect(
            x: 12,
            y: bounds.height - 12 - toolbarSize.height,
            width: toolbarSize.width,
            height: toolbarSize.height,
        )
        sharePanel.frame = CGRect(x: bounds.width - 12 - 44, y: bounds.height - 12 - 44, width: 44, height: 44)
        shareButton.frame = CGRect(x: 4, y: 4, width: 36, height: 36)
        missingLabel.frame = CGRect(x: 24, y: bounds.midY - 10, width: max(bounds.width - 48, 0), height: 20)
    }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        updateLiveTimer()
    }

    override func viewDidHide() {
        super.viewDidHide()
        updateLiveTimer()
    }

    override func viewDidUnhide() {
        super.viewDidUnhide()
        updateLiveTimer()
    }

    private static func isBrandNew(_ document: BrowserEaselDocument) -> Bool {
        document.objects.count == 1 && document.createdAt == document.modifiedAt
            && Date().timeIntervalSince(document.createdAt) < 10
    }

    /// Gives the canvas the keyboard, unless a field of it has it already. A
    /// new Easel's title waits selected for typing until the first edit.
    func focusCanvas() {
        guard let window, !isHiddenOrHasHiddenAncestor else { return }
        if let responder = window.firstResponder as? NSView, responder.isDescendant(of: self) { return }
        if offersTitle, let id = editor?.document.titleObject?.id {
            canvas.beginEditingText(id, selectsAll: true)
            return
        }
        window.makeFirstResponder(canvas)
    }

    /// Asks every live capture's page for a picture now.
    func refreshLiveCaptures() {
        guard let editor, let refreshLiveCapture else { return }
        for object in editor.document.objects {
            guard let capture = object.content.capture, capture.isLive, !pendingLiveRefreshes.contains(object.id)
            else { continue }
            pendingLiveRefreshes.insert(object.id)
            let objectID = object.id
            refreshLiveCapture(capture) { [weak self] data in
                guard let self else { return }
                pendingLiveRefreshes.remove(objectID)
                guard let data, NSImage(data: data) != nil else { return }
                store.writeImage(data, named: capture.fileName, easelID: easelID)
                canvas.needsDisplay = true
            }
        }
    }

    private func documentChanged() {
        canvas.documentDidChange()
        needsLayout = true
        updateLiveTimer()
        if let editor { onDocumentChange?(editor) }
    }

    private func storeChanged() {
        guard let editor, let newer = store.document(id: easelID), newer != editor.document else { return }
        editor.replaceDocument(newer)
        documentChanged()
    }

    private func updateLiveTimer() {
        let hasLive = editor?.document.objects.contains { $0.content.capture?.isLive == true } ?? false
        let shows = window != nil && !isHiddenOrHasHiddenAncestor && hasLive
        if shows, liveTimer == nil {
            let timer = Timer(
                timeInterval: BrowserChromeModel.easelLiveCaptureInterval,
                repeats: true,
            ) { [weak self] _ in
                MainActor.assumeIsolated { self?.refreshLiveCaptures() }
            }
            RunLoop.main.add(timer, forMode: .common)
            liveTimer = timer
            refreshLiveCaptures()
        } else if !shows {
            liveTimer?.invalidate()
            liveTimer = nil
        }
    }

    private func showShareMenu() {
        guard let editor else { return }
        let menu = BrowserNativeMenus.menu()
        if let onShareLink {
            BrowserNativeMenus.add(BrowserStrings.shareEaselAction, to: menu) { [easelID] in onShareLink(easelID) }
            menu.addItem(.separator())
        }
        BrowserNativeMenus.add(BrowserStrings.easelShareVia, to: menu) { [weak self] in
            guard let self, let url = exportedImageURL(editor.document) else { return }
            NSSharingServicePicker(items: [url])
                .show(relativeTo: shareButton.bounds, of: shareButton, preferredEdge: .minY)
        }
        BrowserNativeMenus.add(BrowserStrings.easelSaveImage, to: menu) { [weak self] in
            guard let self, let window, let png = pngData(editor.document) else { return }
            let panel = NSSavePanel()
            panel.allowedContentTypes = [.png]
            panel.nameFieldStringValue = editor.document.title
            panel.beginSheetModal(for: window) { response in
                guard response == .OK, let url = panel.url else { return }
                try? png.write(to: url)
            }
        }
        BrowserNativeMenus.add(BrowserStrings.easelCopyImage, to: menu) { [weak self] in
            guard let self, let png = pngData(editor.document) else { return }
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setData(png, forType: .png)
        }
        menu.addItem(.separator())
        BrowserNativeMenus.add(BrowserStrings.easelExportPage, to: menu) { [weak self] in
            guard let self else { return }
            BrowserEaselExport.exportPage(easelID: easelID, title: editor.document.title, store: store, window: window)
        }
        menu.popUp(positioning: nil, at: CGPoint(x: 0, y: shareButton.bounds.height + 4), in: shareButton)
    }

    private func pngData(_ document: BrowserEaselDocument) -> Data? {
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        return BrowserEaselRenderer.image(document, pixelWidth: 2000, isDark: isDark, store: store)?
            .representation(using: .png, properties: [:])
    }

    private func exportedImageURL(_ document: BrowserEaselDocument) -> URL? {
        guard let png = pngData(document) else { return nil }
        let name = document.title.replacingOccurrences(of: "/", with: "-")
        let url = FileManager.default.temporaryDirectory.appendingPathComponent(name + ".png")
        return (try? png.write(to: url)) == nil ? nil : url
    }
}

// MARK: - BrowserEaselCanvasView

/// The page an Easel draws on. One Easel point is `scale` view points, so the
/// drawing grows and shrinks with the window's width.
@MainActor final class BrowserEaselCanvasView: NSView, NSTextViewDelegate, NSUserInterfaceValidations {
    // MARK: Private

    private enum Drag {
        case move(id: String, start: CGRect, from: CGPoint)
        /// Several selected objects, each from its own frame.
        case moveGroup(starts: [String: CGRect], from: CGPoint)
        /// A rectangle drawn over the canvas selects what it touches, added to `base`.
        case marquee(from: CGPoint, to: CGPoint, base: [String])
        case resize(id: String, handle: BrowserEaselHandle, start: BrowserEaselObject)
        case create(kind: BrowserEaselShapeKind, from: CGPoint, to: CGPoint)
        case draw(points: [CGPoint])
    }

    // MARK: Internal

    static let pasteboardType = NSPasteboard.PasteboardType("com.levochkaa.OpenArc.easel-object")
    static let selectionColor = NSColor(srgbRed: 108 / 255, green: 186 / 255, blue: 217 / 255, alpha: 1)

    override var isFlipped: Bool { true }
    override var acceptsFirstResponder: Bool { true }

    weak var editor: BrowserEaselEditor? {
        didSet {
            editor?.onSelectionChange = { [weak self] in self?.selectionChanged() }
            documentDidChange()
        }
    }

    var onToolChange: ((BrowserEaselTool) -> Void)?
    var onDocumentChange: (() -> Void)?
    var onOpenCapture: ((BrowserEaselCapture) -> Void)?
    var onOpenLink: ((URL) -> Void)?
    var onCopyPageLink: ((String) -> Void)?

    private let store: BrowserEaselStore
    private let colorPicker = BrowserEaselColorPicker()
    private let textMenu = BrowserEaselTextMenu()
    private var visibleHeight: CGFloat = 0
    private var drag: Drag?
    /// The document while a drag or typing changes it, before the change is saved.
    private var liveDocument: BrowserEaselDocument?
    private var guides: (verticals: [CGFloat], horizontals: [CGFloat]) = ([], [])
    private var hoveredObjectID: String?
    private var trackingArea: NSTrackingArea?
    private var editingTextID: String?
    private var editingOriginal: BrowserEaselObject?
    private var textView: BrowserEaselTextView?
    /// The live page or video of each live link card, by object.
    private var liveLinkViews = [String: (url: URL, view: WKWebView)]()
    /// The font the text being typed has where it carries no format of its own.
    private var editingBaseFont: NSFont?
    private let textUndoManager = UndoManager()

    /// View points per Easel point.
    var scale: CGFloat { max(bounds.width, 1) / BrowserEaselDocument.width }

    private var canPaste: Bool {
        let pasteboard = NSPasteboard.general
        return pasteboard.availableType(from: [Self.pasteboardType, .png, .tiff, .string]) != nil
            || pasteboard.canReadObject(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true])
    }

    /// The selected objects in the document's order.
    private var selectedObjects: [BrowserEaselObject] {
        guard let editor else { return [] }
        let ids = Set(editor.selectedObjectIDs)
        return editor.document.objects.filter { ids.contains($0.id) }
    }

    init(store: BrowserEaselStore) {
        self.store = store
        super.init(frame: .zero)
        wantsLayer = true
        registerForDraggedTypes([.fileURL, .URL, .png, .tiff])
        setAccessibilityElement(true)
        setAccessibilityRole(.layoutArea)
        setAccessibilityLabel(BrowserStrings.easelCanvasLabel)
        setAccessibilityIdentifier("browser.easel.canvas")
        colorPicker.isHidden = true
        colorPicker.onPick = { [weak self] color in
            guard let self, let editor, let id = editor.selectedObjectID else { return }
            editor.setColor(color, of: id)
        }
        addSubview(colorPicker)
        textMenu.isHidden = true
        textMenu.onLarger = { [weak self] in self?.stepTextStyle(larger: true) }
        textMenu.onSmaller = { [weak self] in self?.stepTextStyle(larger: false) }
        textMenu.onFont = { [weak self] in
            guard let self, let editor, let id = editor.selectedObjectID else { return }
            editor.cycleFont(of: id)
        }
        addSubview(textMenu)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }

    // MARK: Accessibility

    /// The canvas's pictures, texts, captures and link cards, back to front, for screen readers: a picture by its
    /// text description.
    override func accessibilityChildren() -> [Any]? {
        let views = super.accessibilityChildren() ?? []
        guard let editor else { return views }
        let document = liveDocument ?? editor.document
        return views + document.objects.compactMap { accessibilityElement(for: $0) }
    }

    // MARK: Drawing

    override func draw(_ dirtyRect: NSRect) {
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        BrowserEaselRenderer.background(isDark: isDark).setFill()
        dirtyRect.fill()
        guard let editor else { return }
        let document = liveDocument ?? editor.document
        BrowserEaselRenderer.draw(
            document,
            scale: scale,
            isDark: isDark,
            store: store,
            hiddenObjectID: editingTextID,
            placeholderObjectID: editor.selectedObjectID,
        )
        for object in document.objects {
            if let capture = object.content.capture {
                drawCaptureChrome(capture, rect: viewRect(object.frame), hovered: object.id == hoveredObjectID)
            }
        }
        drawGuides()
        drawPending(document: document, isDark: isDark)
        if let id = editor.selectedObjectID, let object = document.object(id) {
            drawSelection(object)
        } else {
            // Several selected objects show their outlines, without handles.
            for id in editor.selectedObjectIDs {
                if let object = document.object(id) { drawSelection(object, handles: false) }
            }
        }
        drawMarquee()
    }

    // MARK: Mouse

    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        guard let editor else { return }
        let point = documentPoint(event)
        if editingTextID != nil {
            endEditingText(commit: true)
        }
        switch editor.tool {
        case .pointer:
            // Shift or Command adds to the selection or takes out of it.
            let extends = !event.modifierFlags.intersection([.shift, .command]).isEmpty
            if !extends, event.clickCount == 2, let id = hitObject(at: point),
               editor.document.object(id)?.content.text != nil
            {
                beginEditingText(id, selectsAll: false)
                return
            }
            if !extends, let selected = editor.selectedObject, let handle = handle(at: point, of: selected) {
                drag = .resize(id: selected.id, handle: handle, start: selected)
                return
            }
            if let id = hitObject(at: point), let object = editor.document.object(id) {
                if extends {
                    editor.toggleSelection(id)
                    if editor.selectedObjectIDs.contains(id) { beginGroupMove(from: point) }
                } else if editor.selectedObjectIDs.count > 1, editor.selectedObjectIDs.contains(id) {
                    beginGroupMove(from: point)
                } else {
                    editor.selectedObjectID = id
                    // ⌘-click follows a link in a text.
                    if event.modifierFlags.contains(.command), let url = textLink(at: point, in: object) {
                        onOpenLink?(url)
                        return
                    }
                    if event.clickCount == 2, let link = object.content.link, let url = URL(string: link.urlString) {
                        onOpenLink?(url)
                        return
                    }
                    if event.clickCount == 1, object.content.capture != nil,
                       captureOpenRect(object.frame).contains(point)
                    {
                        if let capture = object.content.capture { onOpenCapture?(capture) }
                        return
                    }
                    drag = .move(id: id, start: object.frame, from: point)
                }
            } else {
                let base = extends ? editor.selectedObjectIDs : []
                editor.select(base)
                drag = .marquee(from: point, to: point, base: base)
            }
        case .text:
            let id = editor.insertText(at: point)
            setTool(.pointer)
            beginEditingText(id, selectsAll: false)
        case .freehand:
            drag = .draw(points: [point])
        case .arrow, .circle, .rectangle:
            drag = .create(kind: editor.tool.shapeKind ?? .rectangle, from: point, to: point)
        case .image:
            break
        }
        needsDisplay = true
    }

    override func mouseDragged(with event: NSEvent) {
        guard let editor, let drag else { return }
        let point = documentPoint(event)
        switch drag {
        case .move(let id, let start, let from):
            var frame = start.offsetBy(dx: point.x - from.x, dy: point.y - from.y)
            guides = ([], [])
            if editor.document.usesAlignmentGuides, !event.modifierFlags.contains(.command) {
                let others = editor.document.objects.filter { $0.id != id }.map(\.frame)
                let snap = BrowserEaselEditor.snapOffset(for: frame, among: others, distance: 6 / scale)
                frame = frame.offsetBy(dx: snap.offset.x, dy: snap.offset.y)
                guides = (snap.verticals, snap.horizontals)
            }
            setLiveFrame(frame, of: id)
        case .moveGroup(let starts, let from):
            var offset = CGPoint(x: point.x - from.x, y: point.y - from.y)
            guides = ([], [])
            if editor.document.usesAlignmentGuides, !event.modifierFlags.contains(.command),
               let union = starts.values.reduce(nil, { ($0 as CGRect?)?.union($1) ?? $1 })
            {
                let others = editor.document.objects.filter { starts[$0.id] == nil }.map(\.frame)
                let moved = union.offsetBy(dx: offset.x, dy: offset.y)
                let snap = BrowserEaselEditor.snapOffset(for: moved, among: others, distance: 6 / scale)
                offset.x += snap.offset.x
                offset.y += snap.offset.y
                guides = (snap.verticals, snap.horizontals)
            }
            for (id, start) in starts {
                setLiveFrame(start.offsetBy(dx: offset.x, dy: offset.y), of: id)
            }
        case .marquee(let from, _, let base):
            self.drag = .marquee(from: from, to: point, base: base)
            editor.select(base + editor.objectIDs(intersecting: Self.rect(from, point)))
        case .resize(let id, let handle, let start):
            if case .shape(let shape) = start.content, shape.kind == .arrow,
               handle == .arrowStart || handle == .arrowEnd
            {
                let (frame, moved) = BrowserEaselEditor.movedArrow(
                    frame: start.frame,
                    shape: shape,
                    handle: handle,
                    to: point,
                )
                setLive(id) { $0.frame = frame
                    $0.content = .shape(moved)
                }
            } else {
                let keepsAspect = event.modifierFlags.contains(.shift) || start.content.fileNames.isEmpty == false
                let frame = BrowserEaselEditor.resizedFrame(
                    start.frame,
                    handle: handle,
                    to: point,
                    keepsAspect: keepsAspect,
                )
                setLiveFrame(frame, of: id)
                if editingTextID == id, let view = textView,
                   let text = (liveDocument ?? editor.document)?.object(id)?.content.text
                {
                    applyTextStyle(text, to: view, frameSize: frame.size)
                }
            }
        case .create(let kind, let from, _):
            self.drag = .create(kind: kind, from: from, to: point)
        case .draw(var points):
            points.append(point)
            self.drag = .draw(points: points)
        }
        layoutAccessories()
        needsDisplay = true
    }

    override func mouseUp(with event: NSEvent) {
        guard let editor, let drag else { return }
        self.drag = nil
        guides = ([], [])
        switch drag {
        case .move(let id, let start, _):
            if let frame = liveDocument?.object(id)?.frame, frame != start {
                editor.setFrame(frame, of: id)
            }
        case .moveGroup(let starts, _):
            if let (id, start) = starts.first, let frame = liveDocument?.object(id)?.frame {
                editor.moveSelection(by: CGPoint(x: frame.minX - start.minX, y: frame.minY - start.minY))
            }
        case .marquee:
            break
        case .resize(let id, _, _):
            if let object = liveDocument?.object(id) {
                editor.change(BrowserStrings.easelUndoResize) { document in
                    guard let index = document.index(of: id) else { return }
                    document.objects[index] = object
                }
            }
        case .create(let kind, let from, let to):
            _ = editor.insertShape(kind, from: from, to: to, keepsSquare: event.modifierFlags.contains(.shift))
            setTool(.pointer)
        case .draw(let points):
            // The pen stays on for the next stroke.
            editor.insertDrawing(points)
        }
        liveDocument = nil
        layoutAccessories()
        needsDisplay = true
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingArea { removeTrackingArea(trackingArea) }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.activeInKeyWindow, .inVisibleRect, .mouseMoved, .mouseEnteredAndExited, .cursorUpdate],
            owner: self,
        )
        addTrackingArea(area)
        trackingArea = area
    }

    override func mouseMoved(with event: NSEvent) {
        guard let editor else { return }
        let point = documentPoint(event)
        let hovered = hitObject(at: point)
            .flatMap { id in editor.document.object(id)?.content.capture != nil ? id : nil }
        if hovered != hoveredObjectID {
            hoveredObjectID = hovered
            needsDisplay = true
        }
        cursor(at: point).set()
    }

    override func mouseExited(with _: NSEvent) {
        if hoveredObjectID != nil {
            hoveredObjectID = nil
            needsDisplay = true
        }
    }

    override func cursorUpdate(with event: NSEvent) {
        cursor(at: documentPoint(event)).set()
    }

    override func menu(for event: NSEvent) -> NSMenu? {
        guard let editor else { return nil }
        endEditingText(commit: true)
        let point = documentPoint(event)
        if let id = hitObject(at: point) {
            editor.selectedObjectID = id
            return objectMenu(id)
        }
        editor.selectedObjectID = nil
        return canvasMenu()
    }

    // MARK: Keys

    override func keyDown(with event: NSEvent) {
        guard let editor else { return super.keyDown(with: event) }
        let modifiers = event.modifierFlags.intersection([.command, .control, .option])
        switch event.keyCode {
        case 51, 117:
            editor.deleteSelection()
            return
        case 53:
            if editor.tool != .pointer {
                setTool(.pointer)
            } else {
                editor.selectedObjectID = nil
            }
            needsDisplay = true
            return
        case 36, 76:
            if let id = editor.selectedObjectID, editor.document.object(id)?.content.text != nil {
                beginEditingText(id, selectsAll: false)
                return
            }
        case 123, 124, 125, 126:
            if !editor.selectedObjectIDs.isEmpty {
                let step: CGFloat = event.modifierFlags.contains(.shift) ? 10 : 1
                let delta =
                    switch event.keyCode {
                    case 123: CGPoint(x: -step, y: 0)
                    case 124: CGPoint(x: step, y: 0)
                    case 125: CGPoint(x: 0, y: step)
                    default: CGPoint(x: 0, y: -step)
                    }
                editor.moveSelection(by: delta)
                return
            }
        default:
            break
        }
        if modifiers.isEmpty, let key = event.charactersIgnoringModifiers?.lowercased(),
           let tool = BrowserEaselTool.allCases.first(where: { $0.key == key })
        {
            select(tool: tool)
            return
        }
        super.keyDown(with: event)
    }

    // MARK: Drag and drop

    override func draggingEntered(_: NSDraggingInfo) -> NSDragOperation {
        editor == nil ? [] : .copy
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        let point = documentPoint(convert(sender.draggingLocation, from: nil))
        if insertImages(from: sender.draggingPasteboard, at: point) { return true }
        return insertLinks(from: sender.draggingPasteboard, at: point)
    }

    @objc override func selectAll(_: Any?) {
        endEditingText(commit: true)
        setTool(.pointer)
        editor?.selectAll()
        needsDisplay = true
    }

    private static func rect(_ from: CGPoint, _ to: CGPoint) -> CGRect {
        CGRect(x: min(from.x, to.x), y: min(from.y, to.y), width: abs(to.x - from.x), height: abs(to.y - from.y))
    }

    /// A page's picture at most 1200 pixels on its long side, as PNG.
    private static func linkPicture(at url: URL) async -> Data? {
        var request = URLRequest(url: url, timeoutInterval: 10)
        request.setValue(BrowserLinkFetch.userAgent, forHTTPHeaderField: "User-Agent")
        guard let (data, response) = try? await BrowserLinkFetch.session.data(for: request),
              (response as? HTTPURLResponse).map({ (200..<300).contains($0.statusCode) }) ?? false,
              data.count <= 8_000_000,
              let image = BrowserImageThumbnailer.image(data: data, maximumPixelSize: 1200),
              let tiff = image.tiffRepresentation
        else { return nil }
        return NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
    }

    func layoutForWidth(_ width: CGFloat, visibleHeight: CGFloat) {
        self.visibleHeight = visibleHeight
        let scale = max(width, 1) / BrowserEaselDocument.width
        let bottom = (editor?.document.contentBottom ?? 0) + 400
        let height = max(bottom * scale, visibleHeight)
        if frame.size != CGSize(width: width, height: height) {
            setFrameSize(CGSize(width: width, height: height))
            // The text being typed keeps its field, at the new scale.
            if let id = editingTextID, let view = textView,
               let text = (liveDocument ?? editor?.document)?.object(id)?.content.text
            {
                applyTextStyle(text, to: view)
                positionTextView(for: id)
            }
        }
        layoutAccessories()
        layoutLiveLinks()
        needsDisplay = true
    }

    func documentDidChange() {
        layoutForWidth(bounds.width, visibleHeight: visibleHeight)
        layoutLiveLinks()
        if let editingTextID, editor?.document.object(editingTextID) == nil {
            endEditingText(commit: false)
        }
        layoutAccessories()
        needsDisplay = true
    }

    func select(tool: BrowserEaselTool) {
        endEditingText(commit: true)
        if tool == .image {
            chooseImages()
            setTool(.pointer)
            return
        }
        setTool(tool)
        if tool != .pointer { editor?.selectedObjectID = nil }
        window?.makeFirstResponder(self)
    }

    // MARK: Edit menu

    @objc func undo(_: Any?) {
        endEditingText(commit: true)
        editor?.undoManager.undo()
    }

    @objc func redo(_: Any?) {
        editor?.undoManager.redo()
    }

    @objc func copy(_: Any?) {
        let objects = selectedObjects
        guard !objects.isEmpty else { return }
        write(objects)
    }

    @objc func cut(_: Any?) {
        let objects = selectedObjects
        guard let editor, !objects.isEmpty else { return }
        write(objects)
        editor.deleteSelection()
    }

    @objc func delete(_: Any?) {
        editor?.deleteSelection()
    }

    @objc func paste(_: Any?) {
        paste(at: nil)
    }

    @objc func duplicate(_: Any?) {
        editor?.duplicateSelection()
    }

    func validateUserInterfaceItem(_ item: NSValidatedUserInterfaceItem) -> Bool {
        guard let editor else { return false }
        switch item.action {
        case #selector(undo(_:)): return editor.undoManager.canUndo
        case #selector(redo(_:)): return editor.undoManager.canRedo
        case #selector(copy(_:)), #selector(cut(_:)), #selector(delete(_:)):
            return !editor.selectedObjectIDs.isEmpty
        case #selector(duplicate(_:)):
            return editor.selectedObjectID != nil
        case #selector(selectAll(_:)):
            return !editor.document.objects.isEmpty
        case #selector(paste(_:)): return canPaste
        default: return true
        }
    }

    // MARK: Text editing

    func beginEditingText(_ id: String, selectsAll: Bool) {
        guard let editor, let object = editor.document.object(id), let text = object.content.text else { return }
        endEditingText(commit: true)
        editor.selectedObjectID = id
        editingTextID = id
        editingOriginal = object
        let view = BrowserEaselTextView()
        view.delegate = self
        view.drawsBackground = false
        view.isRichText = true
        view.importsGraphics = false
        view.linkTextAttributes = [
            .foregroundColor: NSColor.linkColor,
            .underlineStyle: NSUnderlineStyle.single.rawValue,
            .cursor: NSCursor.pointingHand,
        ]
        view.onFormat = { [weak self] format in self?.toggleFormat(format) }
        view.allowsUndo = true
        view.textContainerInset = .zero
        view.textContainer?.lineFragmentPadding = 0
        view.textContainer?.widthTracksTextView = true
        view.isVerticallyResizable = false
        view.isHorizontallyResizable = false
        view.insertionPointColor = Self.selectionColor
        view.onEscape = { [weak self] in self?.endEditingText(commit: true) }
        textView = view
        view.string = text.string
        applyTextStyle(text, to: view)
        addSubview(view, positioned: .below, relativeTo: colorPicker)
        positionTextView(for: id)
        window?.makeFirstResponder(view)
        if selectsAll { view.selectAll(nil) }
        layoutAccessories()
        needsDisplay = true
    }

    /// Lists continue and start as they are typed (`BrowserEaselTextList`).
    func textView(_ view: NSTextView, shouldChangeTextIn range: NSRange, replacementString text: String?) -> Bool {
        guard view === textView, let text, !view.hasMarkedText(),
              let edit = BrowserEaselTextList.edit(typing: text, in: range, of: view.string)
        else { return true }
        guard view.shouldChangeText(in: edit.range, replacementString: edit.text) else { return false }
        view.textStorage?.replaceCharacters(in: edit.range, with: NSAttributedString(
            string: edit.text,
            attributes: view.typingAttributes,
        ))
        view.didChangeText()
        view.setSelectedRange(NSRange(location: edit.caret, length: 0))
        return false
    }

    func textDidChange(_ notification: Notification) {
        guard let view = notification.object as? NSTextView, let id = editingTextID,
              var object = liveDocument?.object(id) ?? editor?.document.object(id), var text = object.content.text
        else { return }
        text.string = view.string
        text.formats = editingFormats(in: view)
        object.content = .text(text)
        setLive(id) { $0 = object }
        // The frame stays; what would overflow it shrinks as it is typed.
        applyTextStyle(text, to: view, frameSize: object.frame.size)
        positionTextView(for: id)
        layoutAccessories()
    }

    /// Typing has its own Undo: the window's manager records only whole browser actions.
    func undoManager(for _: NSTextView) -> UndoManager? {
        textUndoManager
    }

    func textDidEndEditing(_: Notification) {
        endEditingText(commit: true, restoresFocus: false)
    }

    func endEditingText(commit: Bool, restoresFocus: Bool = true) {
        guard let id = editingTextID, let view = textView, let editor else { return }
        editingTextID = nil
        textView = nil
        let string = view.string
        let formats = editingFormats(in: view)
        // The window takes the keyboard back from a removed field, so whether the field had it is read first.
        let hadKeyboard = window?.firstResponder === view
        view.delegate = nil
        view.removeFromSuperview()
        // The whole edit becomes one step of the Easel's Undo.
        textUndoManager.removeAllActions()
        let original = editingOriginal
        editingOriginal = nil
        liveDocument = nil
        if commit, let original, var text = original.content.text {
            if string.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty, !text.isTitle {
                editor.change(BrowserStrings.easelUndoTyping) { $0.objects.removeAll { $0.id == id } }
                editor.selectedObjectID = nil
            } else if string != text.string || formats != text.formats {
                text.string = string
                text.formats = formats
                editor.change(BrowserStrings.easelUndoTyping) { document in
                    guard let index = document.index(of: id) else { return }
                    document.objects[index].content = .text(text)
                }
            }
        }
        if restoresFocus, hadKeyboard || window?.firstResponder == nil || window?.firstResponder === window {
            window?.makeFirstResponder(self)
        }
        layoutAccessories()
        needsDisplay = true
    }

    /// Add or Edit Text Description…: a sheet with the picture's description; Save keeps what was typed, and an
    /// empty field removes it.
    func askForDescription(of id: String) {
        guard let window, let image = editor?.document.object(id)?.content.image else { return }
        let alert = NSAlert()
        alert.messageText = BrowserStrings.easelDescriptionTitle
        alert.informativeText = BrowserStrings.easelDescriptionMessage
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 300, height: 24))
        field.placeholderString = BrowserStrings.easelDescriptionPlaceholder
        field.stringValue = image.altText ?? ""
        field.setAccessibilityIdentifier("browser.easel.description-field")
        alert.accessoryView = field
        alert.addButton(withTitle: BrowserStrings.easelDescriptionSave)
        alert.addButton(withTitle: BrowserStrings.boostCancel)
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self] response in
            guard let self, response == .alertFirstButtonReturn else { return }
            editor?.setAltText(field.stringValue, of: id)
            window.makeFirstResponder(self)
        }
    }

    private func accessibilityElement(for object: BrowserEaselObject) -> NSAccessibilityElement? {
        let element = NSAccessibilityElement()
        switch object.content {
        case .image(let image):
            element.setAccessibilityRole(.image)
            element.setAccessibilityLabel(image.altText ?? BrowserStrings.easelPicture)
        case .capture(let capture):
            element.setAccessibilityRole(.image)
            element.setAccessibilityLabel(capture.title)
        case .link(let link):
            element.setAccessibilityRole(.link)
            element.setAccessibilityLabel(link.title.isEmpty ? link.urlString : link.title)
            element.setAccessibilityURL(URL(string: link.urlString))
        case .text(let text) where !text.string.isEmpty:
            element.setAccessibilityRole(.staticText)
            element.setAccessibilityValue(text.string)
        default:
            return nil
        }
        element.setAccessibilityIdentifier("browser.easel.object.\(object.id)")
        element.setAccessibilityParent(self)
        element.setAccessibilityFrameInParentSpace(viewRect(object.frame))
        return element
    }

    private func setTool(_ tool: BrowserEaselTool) {
        editor?.tool = tool
        onToolChange?(tool)
        window?.invalidateCursorRects(for: self)
    }

    private func documentPoint(_ event: NSEvent) -> CGPoint {
        documentPoint(convert(event.locationInWindow, from: nil))
    }

    private func documentPoint(_ point: CGPoint) -> CGPoint {
        CGPoint(x: point.x / scale, y: point.y / scale)
    }

    private func viewRect(_ frame: CGRect) -> CGRect {
        CGRect(x: frame.minX * scale, y: frame.minY * scale, width: frame.width * scale, height: frame.height * scale)
    }

    private func hitObject(at point: CGPoint) -> String? {
        guard let editor else { return nil }
        return BrowserEaselEditor.hitObject(at: point, in: editor.document, tolerance: 8 / scale)
    }

    private func setLiveFrame(_ frame: CGRect, of id: String) {
        setLive(id) { $0.frame = frame }
    }

    private func setLive(_ id: String, _ body: (inout BrowserEaselObject) -> Void) {
        guard let editor else { return }
        var document = liveDocument ?? editor.document
        guard let index = document.index(of: id) else { return }
        body(&document.objects[index])
        liveDocument = document
        layoutLiveLinks()
        needsDisplay = true
    }

    /// A live link card's page sits under its bar and moves with it; cards that are no longer live let theirs go.
    private func layoutLiveLinks() {
        guard let document = liveDocument ?? editor?.document else { return }
        var shown = Set<String>()
        for object in document.objects {
            guard let link = object.content.link, link.isLive, let url = link.liveURL else { continue }
            shown.insert(object.id)
            let view: WKWebView
            if let existing = liveLinkViews[object.id], existing.url == url {
                view = existing.view
            } else {
                liveLinkViews[object.id]?.view.removeFromSuperview()
                let configuration = WKWebViewConfiguration()
                configuration.mediaTypesRequiringUserActionForPlayback = .all
                view = WKWebView(frame: .zero, configuration: configuration)
                view.setAccessibilityIdentifier("browser.easel.live-link.\(object.id)")
                view.load(URLRequest(url: url))
                addSubview(view, positioned: .below, relativeTo: colorPicker)
                liveLinkViews[object.id] = (url, view)
            }
            let rect = viewRect(object.frame)
            let bar = BrowserEaselRenderer.liveLinkBarHeight * scale
            view.frame = CGRect(x: rect.minX, y: rect.minY + bar, width: rect.width, height: max(rect.height - bar, 1))
            view.layer?.cornerRadius = 0
        }
        for (id, entry) in liveLinkViews where !shown.contains(id) {
            entry.view.removeFromSuperview()
            liveLinkViews[id] = nil
        }
    }

    private func cursor(at point: CGPoint) -> NSCursor {
        guard let editor else { return .arrow }
        switch editor.tool {
        case .pointer:
            if let selected = editor.selectedObject, handle(at: point, of: selected) != nil { return .crosshair }
            if let id = hitObject(at: point), let object = editor.document.object(id) {
                if object.content.capture != nil, captureOpenRect(object.frame).contains(point) { return .pointingHand }
                return .openHand
            }
            return .arrow
        case .text: return .iBeam
        default: return .crosshair
        }
    }

    private func handlePoints(of object: BrowserEaselObject) -> [(BrowserEaselHandle, CGPoint)] {
        let frame = object.frame
        if case .shape(let shape) = object.content, shape.kind == .arrow {
            return [
                (
                    .arrowStart,
                    CGPoint(
                        x: frame.minX + shape.arrowStart.x * frame.width,
                        y: frame.minY + shape.arrowStart.y * frame.height,
                    ),
                ),
                (
                    .arrowEnd,
                    CGPoint(
                        x: frame.minX + shape.arrowEnd.x * frame.width,
                        y: frame.minY + shape.arrowEnd.y * frame.height,
                    ),
                ),
            ]
        }
        let pad = 4 / scale
        let box = frame.insetBy(dx: -pad, dy: -pad)
        return [
            (.topLeft, CGPoint(x: box.minX, y: box.minY)),
            (.topRight, CGPoint(x: box.maxX, y: box.minY)),
            (.bottomLeft, CGPoint(x: box.minX, y: box.maxY)),
            (.bottomRight, CGPoint(x: box.maxX, y: box.maxY)),
        ]
    }

    private func handle(at point: CGPoint, of object: BrowserEaselObject) -> BrowserEaselHandle? {
        let reach = 7 / scale
        return handlePoints(of: object).first { hypot($0.1.x - point.x, $0.1.y - point.y) <= reach }?.0
    }

    private func beginGroupMove(from point: CGPoint) {
        guard let editor else { return }
        var starts = [String: CGRect]()
        for id in editor.selectedObjectIDs {
            if let object = editor.document.object(id) { starts[id] = object.frame }
        }
        drag = .moveGroup(starts: starts, from: point)
    }

    private func drawMarquee() {
        guard case .marquee(let from, let to, _) = drag else { return }
        let rect = viewRect(Self.rect(from, to))
        guard rect.width > 0 || rect.height > 0 else { return }
        Self.selectionColor.withAlphaComponent(0.12).setFill()
        rect.fill()
        let outline = NSBezierPath(rect: rect.insetBy(dx: 0.5, dy: 0.5))
        outline.lineWidth = 1
        Self.selectionColor.setStroke()
        outline.stroke()
    }

    private func drawSelection(_ object: BrowserEaselObject, handles: Bool = true) {
        Self.selectionColor.setStroke()
        if !handles, object.content.shape?.kind == .arrow {
            let box = viewRect(object.frame).insetBy(dx: -4, dy: -4)
            let outline = NSBezierPath(roundedRect: box, xRadius: 6, yRadius: 6)
            outline.lineWidth = 2
            outline.stroke()
            return
        }
        if object.content.shape?.kind != .arrow {
            let box = viewRect(object.frame).insetBy(dx: -4, dy: -4)
            let outline = NSBezierPath(roundedRect: box, xRadius: 6, yRadius: 6)
            outline.lineWidth = 2
            outline.stroke()
        }
        guard handles else { return }
        for (_, point) in handlePoints(of: object) {
            let center = CGPoint(x: point.x * scale, y: point.y * scale)
            let dot = NSBezierPath(ovalIn: CGRect(x: center.x - 3.5, y: center.y - 3.5, width: 7, height: 7))
            BrowserEaselRenderer
                .background(isDark: effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua)
                .setFill()
            dot.fill()
            dot.lineWidth = 1.5
            dot.stroke()
        }
    }

    private func drawGuides() {
        guard !guides.verticals.isEmpty || !guides.horizontals.isEmpty else { return }
        let path = NSBezierPath()
        for x in guides.verticals {
            path.move(to: CGPoint(x: x * scale, y: 0))
            path.line(to: CGPoint(x: x * scale, y: bounds.height))
        }
        for y in guides.horizontals {
            path.move(to: CGPoint(x: 0, y: y * scale))
            path.line(to: CGPoint(x: bounds.width, y: y * scale))
        }
        path.lineWidth = 1
        path.setLineDash([4, 4], count: 2, phase: 0)
        Self.selectionColor.setStroke()
        path.stroke()
    }

    private func drawPending(document: BrowserEaselDocument, isDark: Bool) {
        switch drag {
        case .create(let kind, let from, let to):
            let rect = CGRect(
                x: min(from.x, to.x),
                y: min(from.y, to.y),
                width: abs(to.x - from.x),
                height: abs(to.y - from.y),
            )
            var shape = BrowserEaselShape(kind: kind, color: kind.defaultColor)
            if kind == .arrow {
                shape.arrowStart = CGPoint(x: from.x <= to.x ? 0 : 1, y: from.y <= to.y ? 0 : 1)
                shape.arrowEnd = CGPoint(x: 1 - shape.arrowStart.x, y: 1 - shape.arrowStart.y)
            }
            BrowserEaselRenderer.drawShape(
                shape,
                in: viewRect(rect),
                scale: scale,
                palette: document.palette,
                isDark: isDark,
            )
        case .draw(let points):
            guard let first = points.first else { return }
            let path = NSBezierPath()
            path.move(to: CGPoint(x: first.x * scale, y: first.y * scale))
            for point in points.dropFirst() {
                path.line(to: CGPoint(x: point.x * scale, y: point.y * scale))
            }
            path.lineWidth = BrowserEaselRenderer.strokeWidth * scale
            path.lineCapStyle = .round
            path.lineJoinStyle = .round
            BrowserEaselColor.black.color(palette: document.palette, isDark: isDark).setStroke()
            path.stroke()
        default:
            break
        }
    }

    /// The page's name and an open arrow along the bottom of a hovered capture;
    /// a live one shows a badge.
    private func drawCaptureChrome(_ capture: BrowserEaselCapture, rect: CGRect, hovered: Bool) {
        if capture.isLive {
            let badge = NSAttributedString(string: BrowserStrings.easelLiveBadge, attributes: [
                .font: NSFont.systemFont(ofSize: 10, weight: .semibold),
                .foregroundColor: NSColor.white,
            ])
            let size = badge.size()
            let pill = CGRect(x: rect.minX + 8, y: rect.minY + 8, width: size.width + 12, height: 18)
            NSColor(srgbRed: 0.85, green: 0.2, blue: 0.2, alpha: 0.9).setFill()
            NSBezierPath(roundedRect: pill, xRadius: 9, yRadius: 9).fill()
            badge.draw(at: CGPoint(x: pill.minX + 6, y: pill.minY + (18 - size.height) / 2))
        }
        guard hovered, rect.width > 80, rect.height > 50 else { return }
        let bar = CGRect(x: rect.minX + 6, y: rect.maxY - 42, width: rect.width - 12, height: 36)
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        (isDark ? NSColor(srgbRed: 0.145, green: 0.157, blue: 0.196, alpha: 1) : .white).setFill()
        NSBezierPath(roundedRect: bar, xRadius: 8, yRadius: 8).fill()
        let title = NSAttributedString(string: capture.title.isEmpty ? capture.urlString : capture.title, attributes: [
            .font: NSFont.systemFont(ofSize: 13),
            .foregroundColor: NSColor.labelColor,
            .paragraphStyle: {
                let style = NSMutableParagraphStyle()
                style.lineBreakMode = .byTruncatingTail
                return style
            }(),
        ])
        title.draw(in: CGRect(x: bar.minX + 12, y: bar.minY + 9, width: bar.width - 50, height: 18))
        let open = CGRect(x: bar.maxX - 29, y: bar.minY + 6.5, width: 23, height: 23)
        (isDark ? NSColor(white: 0.96, alpha: 0.11) : NSColor(white: 0.035, alpha: 0.07)).setFill()
        NSBezierPath(roundedRect: open, xRadius: 5, yRadius: 5).fill()
        if let symbol = NSImage(systemSymbolName: "arrow.up.forward", accessibilityDescription: nil) {
            let configured = symbol.withSymbolConfiguration(.init(pointSize: 10, weight: .semibold)) ?? symbol
            let size = configured.size
            configured.draw(in: CGRect(
                x: open.midX - size.width / 2,
                y: open.midY - size.height / 2,
                width: size.width,
                height: size.height,
            ))
        }
    }

    /// The open arrow's place on a capture, in Easel points.
    private func captureOpenRect(_ frame: CGRect) -> CGRect {
        let rect = viewRect(frame)
        guard rect.width > 80, rect.height > 50 else { return .null }
        let open = CGRect(x: rect.maxX - 6 - 29, y: rect.maxY - 42 + 6.5, width: 23, height: 23)
        return CGRect(
            x: open.minX / scale,
            y: open.minY / scale,
            width: open.width / scale,
            height: open.height / scale,
        )
    }

    private func selectionChanged() {
        layoutAccessories()
        needsDisplay = true
    }

    /// The color picker sits above a selected shape; the text menu left of selected text.
    private func layoutAccessories() {
        guard let editor, drag == nil, let id = editor.selectedObjectID,
              let object = (liveDocument ?? editor.document).object(id)
        else {
            colorPicker.isHidden = true
            textMenu.isHidden = true
            return
        }
        let rect = viewRect(object.frame)
        if let shape = object.content.shape {
            colorPicker.selectedColor = shape.color
            colorPicker.palette = editor.document.palette
            let size = colorPicker.fittingSize
            var origin = CGPoint(x: rect.midX - size.width / 2, y: rect.minY - 10 - size.height)
            if origin.y < 4 { origin.y = rect.maxY + 10 }
            origin.x = min(max(origin.x, 4), max(bounds.width - size.width - 4, 4))
            colorPicker.frame = CGRect(origin: origin, size: size)
            colorPicker.isHidden = false
            colorPicker.needsDisplay = true
        } else {
            colorPicker.isHidden = true
        }
        if let text = object.content.text {
            let size = textMenu.fittingSize
            textMenu.frame = CGRect(
                x: max(rect.minX - 10 - size.width, 4),
                y: rect.minY - 4,
                width: size.width,
                height: size.height,
            )
            textMenu.canGrow = text.style.larger != nil
            textMenu.canShrink = text.style.smaller != nil
            textMenu.isHidden = false
        } else {
            textMenu.isHidden = true
        }
    }

    private func stepTextStyle(larger: Bool) {
        guard let editor, let id = editor.selectedObjectID else { return }
        let wasEditing = editingTextID == id
        endEditingText(commit: true)
        editor.stepTextStyle(of: id, larger: larger)
        if wasEditing { beginEditingText(id, selectsAll: false) }
    }

    private func applyTextStyle(_ text: BrowserEaselText, to view: NSTextView, frameSize: CGSize? = nil) {
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let palette = editor?.document.palette ?? .vibrant
        let size = frameSize ?? editingTextID.flatMap { (liveDocument ?? editor?.document)?.object($0)?.frame.size }
        let fit = size.map { BrowserEaselEditor.textFit(text, in: $0) } ?? 1
        let attributes = BrowserEaselRenderer.textAttributes(
            text,
            font: text.font.font(style: text.style, scale: scale * fit),
            color: BrowserEaselColor.black.color(palette: palette, isDark: isDark),
        )
        view.defaultParagraphStyle = attributes[.paragraphStyle] as? NSParagraphStyle
        let font = attributes[.font] as? NSFont
        editingBaseFont = font
        // Typing in a marked (composed) run must not be disturbed; the next change restyles it.
        if let storage = view.textStorage, !view.hasMarkedText(), let font {
            let ranges = view.selectedRanges
            var current = text
            current.string = view.string
            storage.setAttributedString(BrowserEaselRenderer.attributedText(
                current,
                font: font,
                color: attributes[.foregroundColor] as? NSColor ?? .labelColor,
            ))
            view.selectedRanges = ranges
        }
        var typing = attributes
        if let storage = view.textStorage, storage.length > 0 {
            let location = min(max(view.selectedRange().location - 1, 0), storage.length - 1)
            typing.merge(storage.attributes(at: location, effectiveRange: nil)) { _, new in new }
            typing[.link] = nil
        }
        view.typingAttributes = typing
    }

    /// The link of a text under a document point, laid out as the canvas draws it.
    private func textLink(at point: CGPoint, in object: BrowserEaselObject) -> URL? {
        guard let text = object.content.text,
              text.formats?.contains(where: { $0.link != nil }) == true else { return nil }
        let fit = BrowserEaselEditor.textFit(text, in: object.frame.size)
        let font = text.font.font(style: text.style, scale: fit)
        let storage = NSTextStorage(attributedString: BrowserEaselRenderer.attributedText(
            text,
            font: font,
            color: .black,
        ))
        let layout = NSLayoutManager()
        let container = NSTextContainer(size: CGSize(
            width: max(object.frame.width - 2 * BrowserEaselRenderer.textInset, 1),
            height: .greatestFiniteMagnitude,
        ))
        container.lineFragmentPadding = 0
        layout.addTextContainer(container)
        storage.addLayoutManager(layout)
        let local = CGPoint(
            x: point.x - object.frame.minX - BrowserEaselRenderer.textInset,
            y: point.y - object.frame.minY,
        )
        var fraction: CGFloat = 0
        let index = layout.characterIndex(
            for: local,
            in: container,
            fractionOfDistanceBetweenInsertionPoints: &fraction,
        )
        guard index < storage.length, layout.boundingRect(
            forGlyphRange: layout.glyphRange(
                forCharacterRange: NSRange(location: index, length: 1),
                actualCharacterRange: nil,
            ),
            in: container,
        )
        .insetBy(dx: -2, dy: -2)
        .contains(local) else { return nil }
        switch storage.attribute(.link, at: index, effectiveRange: nil) {
        case let url as URL: return url
        case let string as String: return URL(string: string)
        default: return nil
        }
    }

    /// The formats typed so far, over the font the text view's style last set.
    private func editingFormats(in view: NSTextView) -> [BrowserEaselTextFormat]? {
        guard let storage = view.textStorage, let base = editingBaseFont else { return nil }
        return BrowserEaselTextFormat.formats(in: storage, base: base)
    }

    /// ⌘B, ⌘I, ⌘U, ⇧⌘X turn a format on for the selection, or off when all of it has it; ⌘K links it.
    private func toggleFormat(_ format: BrowserEaselTextView.Format) {
        guard let view = textView, let storage = view.textStorage, let base = editingBaseFont else { return }
        let range = view.selectedRange()
        guard range.length > 0 else { return }
        let manager = NSFontManager.shared
        func all(_ test: ([NSAttributedString.Key: Any]) -> Bool) -> Bool {
            var every = true
            storage.enumerateAttributes(in: range) { attributes, _, stop in
                if !test(attributes) {
                    every = false
                    stop.pointee = true
                }
            }
            return every
        }
        storage.beginEditing()
        switch format {
        case .bold, .italic:
            let trait: NSFontTraitMask = format == .bold ? .boldFontMask : .italicFontMask
            let isOn = all { manager.traits(of: $0[.font] as? NSFont ?? base).contains(trait) }
            storage.enumerateAttribute(.font, in: range) { value, run, _ in
                let font = value as? NSFont ?? base
                let changed = isOn
                    ? manager.convert(font, toNotHaveTrait: trait)
                    : manager.convert(font, toHaveTrait: trait)
                storage.addAttribute(.font, value: changed, range: run)
            }
        case .strikethrough, .underline:
            let key: NSAttributedString.Key = format == .underline ? .underlineStyle : .strikethroughStyle
            let isOn = all { ($0[key] as? Int ?? 0) != 0 }
            if isOn {
                storage.removeAttribute(key, range: range)
            } else {
                storage.addAttribute(key, value: NSUnderlineStyle.single.rawValue, range: range)
            }
        case .link:
            storage.endEditing()
            askForLink(range: range)
            return
        }
        storage.endEditing()
        view.didChangeText()
    }

    private func askForLink(range: NSRange) {
        guard let view = textView, let storage = view.textStorage, let window else { return }
        let alert = BrowserAlert()
        alert.messageText = BrowserStrings.easelLinkTitle
        let field = BrowserAlert.textField(value: "")
        field.placeholderString = "https://"
        if let current = storage.attribute(.link, at: range.location, effectiveRange: nil) {
            field.stringValue = (current as? URL)?.absoluteString ?? (current as? String) ?? ""
        }
        alert.accessoryView = field
        alert.addButton(withTitle: BrowserStrings.easelLinkDone)
        alert.addButton(withTitle: BrowserStrings.easelLinkRemove)
        alert.addButton(withTitle: BrowserStrings.boostCancel)
        alert.window.initialFirstResponder = field
        alert.beginSheetModal(for: window) { [weak self, weak view] response in
            guard let self, let view, view === textView, let storage = view.textStorage else { return }
            let address = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
            switch response {
            case .alertFirstButtonReturn where !address.isEmpty:
                let link = URL(string: address)?.scheme == nil ? "https://\(address)" : address
                storage.addAttribute(.link, value: link, range: range)
            case .alertFirstButtonReturn, .alertSecondButtonReturn:
                storage.removeAttribute(.link, range: range)
            default:
                return
            }
            view.didChangeText()
            window.makeFirstResponder(view)
        }
    }

    private func positionTextView(for id: String) {
        guard let view = textView, let object = (liveDocument ?? editor?.document)?.object(id) else { return }
        if view.superview == nil { addSubview(view, positioned: .below, relativeTo: colorPicker) }
        let rect = viewRect(object.frame)
        let inset = BrowserEaselRenderer.textInset * scale
        view.frame = CGRect(
            x: rect.minX + inset,
            y: rect.minY,
            width: max(rect.width - 2 * inset, 10),
            height: max(rect.height, 10),
        )
    }

    private func objectMenu(_ id: String) -> NSMenu {
        let menu = BrowserNativeMenus.menu()
        guard let editor, let object = editor.document.object(id) else { return menu }
        let textLinks = (object.content.text?.formats ?? []).compactMap { $0.link.flatMap(URL.init(string:)) }
        for url in textLinks.reduce(into: [URL](), { if !$0.contains($1) { $0.append($1) } }) {
            let name = url.host(percentEncoded: false) ?? url.absoluteString
            BrowserNativeMenus.add(String(format: BrowserStrings.easelOpenLink, name), to: menu) { [weak self] in
                self?.onOpenLink?(url)
            }
        }
        if !textLinks.isEmpty {
            menu.addItem(.separator())
        }
        if let link = object.content.link, let url = URL(string: link.urlString) {
            if link.isLive {
                BrowserNativeMenus.add(BrowserStrings.easelShowAsCard, to: menu) { [weak editor] in
                    editor?.setLinkLive(false, of: id)
                }
            } else {
                BrowserNativeMenus.add(
                    link.videoURLString == nil ? BrowserStrings.easelShowLivePage : BrowserStrings.easelPlayVideo,
                    to: menu,
                ) { [weak editor] in editor?.setLinkLive(true, of: id) }
            }
            BrowserNativeMenus.add(BrowserStrings.easelOpenPage, to: menu) { [weak self] in self?.onOpenLink?(url) }
            BrowserNativeMenus.add(BrowserStrings.easelCopyPageLink, to: menu) { [weak self] in
                self?.copyPageLink(link.urlString)
            }
            menu.addItem(.separator())
        }
        if let capture = object.content.capture {
            BrowserNativeMenus
                .add(BrowserStrings.easelOpenPage, to: menu) { [weak self] in self?.onOpenCapture?(capture) }
            BrowserNativeMenus.add(BrowserStrings.easelCopyPageLink, to: menu) { [weak self] in
                self?.copyPageLink(capture.urlString)
            }
            let live = BrowserNativeMenus.add(BrowserStrings.easelLiveCapture, to: menu) { [weak editor] in
                editor?.setLive(!capture.isLive, of: id)
            }
            live.state = capture.isLive ? .on : .off
            menu.addItem(.separator())
        }
        if let text = object.content.text, !text.isTitle {
            BrowserNativeMenus.add(BrowserStrings.easelMakeTitle, to: menu) { [weak editor] in editor?.makeTitle(id) }
            menu.addItem(.separator())
        }
        if let image = object.content.image {
            let title = image.altText == nil ? BrowserStrings.easelAddDescription : BrowserStrings.easelEditDescription
            BrowserNativeMenus.add(title, to: menu) { [weak self] in self?.askForDescription(of: id) }
            menu.addItem(.separator())
        }
        BrowserNativeMenus.add(BrowserStrings.easelBringToFront, to: menu) { [weak editor] in editor?.bringToFront(id) }
        BrowserNativeMenus.add(BrowserStrings.easelSendToBack, to: menu) { [weak editor] in editor?.sendToBack(id) }
        BrowserNativeMenus.add(BrowserStrings.easelDeleteObject, to: menu) { [weak editor] in
            editor?.selectedObjectID = id
            editor?.deleteSelection()
        }
        menu.addItem(.separator())
        BrowserNativeMenus.add(BrowserStrings.menuCut, to: menu) { [weak self] in self?.cut(nil) }
        BrowserNativeMenus.add(BrowserStrings.menuCopy, to: menu) { [weak self] in self?.copy(nil) }
        BrowserNativeMenus
            .add(BrowserStrings.menuPaste, to: menu, enabled: canPaste) { [weak self] in self?.paste(nil) }
        menu.addItem(.separator())
        BrowserNativeMenus
            .add(BrowserStrings.easelDuplicate, to: menu) { [weak editor] in editor?.duplicateSelection() }
        return menu
    }

    private func canvasMenu() -> NSMenu {
        let menu = BrowserNativeMenus.menu()
        guard let editor else { return menu }
        let point = window.map { documentPoint(convert($0.mouseLocationOutsideOfEventStream, from: nil)) }
        BrowserNativeMenus.add(BrowserStrings.menuPaste, to: menu, enabled: canPaste) { [weak self] in
            self?.paste(at: point)
        }
        menu.addItem(.separator())
        let palettes = BrowserNativeMenus.submenu(BrowserStrings.easelColorPalette, in: menu)
        for palette in BrowserEaselPalette.allCases {
            let item = BrowserNativeMenus
                .add(palette.title, to: palettes) { [weak editor] in editor?.setPalette(palette) }
            item.state = editor.document.palette == palette ? .on : .off
        }
        let guides = BrowserNativeMenus.add(BrowserStrings.easelUseAlignmentGuides, to: menu) { [weak editor] in
            guard let editor else { return }
            editor.setUsesAlignmentGuides(!editor.document.usesAlignmentGuides)
        }
        guides.state = editor.document.usesAlignmentGuides ? .on : .off
        return menu
    }

    private func write(_ objects: [BrowserEaselObject]) {
        guard let editor else { return }
        var payload = [[String: Any]]()
        for object in objects {
            guard let data = try? JSONEncoder().encode(object) else { continue }
            var entry: [String: Any] = ["object": data]
            for name in object.content.fileNames {
                if let image = store.imageData(named: name, easelID: editor.document.id) {
                    entry["image"] = image
                }
            }
            payload.append(entry)
        }
        let pasteboard = NSPasteboard.general
        pasteboard.clearContents()
        if let data = try? NSKeyedArchiver.archivedData(withRootObject: payload, requiringSecureCoding: false) {
            pasteboard.setData(data, forType: Self.pasteboardType)
        }
        if let object = objects.first {
            switch object.content {
            case .text(let text): pasteboard.setString(text.string, forType: .string)
            case .capture, .image:
                if let name = object.content.fileNames.first,
                   let data = store.imageData(named: name, easelID: editor.document.id)
                {
                    pasteboard.setData(data, forType: .png)
                }
            case .link(let link): pasteboard.setString(link.urlString, forType: .string)
            case .shape: break
            }
        }
    }

    private func copyPageLink(_ urlString: String) {
        if let onCopyPageLink {
            onCopyPageLink(urlString)
        } else {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(urlString, forType: .string)
        }
    }

    private func paste(at point: CGPoint?) {
        guard let editor else { return }
        endEditingText(commit: true)
        let pasteboard = NSPasteboard.general
        let center = point ?? visibleCenter()
        if let data = pasteboard.data(forType: Self.pasteboardType),
           let payload = try? NSKeyedUnarchiver.unarchivedObject(
               ofClasses: [NSArray.self, NSDictionary.self, NSString.self, NSData.self],
               from: data,
           ) as? [[String: Any]]
        {
            for entry in payload {
                guard let objectData = entry["object"] as? Data,
                      var object = try? JSONDecoder().decode(BrowserEaselObject.self, from: objectData)
                else { continue }
                object.id = UUID().uuidString
                object.frame.origin = CGPoint(
                    x: center.x - object.frame.width / 2,
                    y: center.y - object.frame.height / 2,
                )
                if let image = entry["image"] as? Data {
                    let name = store.addImage(image, toEaselID: editor.document.id)
                    switch object.content {
                    case .image(var picture):
                        picture.fileName = name
                        object.content = .image(picture)
                    case .capture(var capture):
                        capture.fileName = name
                        object.content = .capture(capture)
                    case .link(var link):
                        link.fileName = name
                        object.content = .link(link)
                    default: break
                    }
                }
                if case .text(var text) = object.content {
                    text.isTitle = false
                    object.content = .text(text)
                }
                editor.insert(object)
            }
            return
        }
        if insertImages(from: pasteboard, at: center) { return }
        if insertLinks(from: pasteboard, at: center) { return }
        if let string = pasteboard.string(forType: .string)?.trimmingCharacters(in: .whitespacesAndNewlines),
           !string.isEmpty
        {
            let id = editor.insertText(at: CGPoint(x: center.x - 150, y: center.y), string: string)
            editor.fitTextHeight(of: id)
        }
    }

    /// Web addresses become link cards that fill in from their pages.
    @discardableResult private func insertLinks(from pasteboard: NSPasteboard, at point: CGPoint) -> Bool {
        guard let editor else { return false }
        var urls = (pasteboard.readObjects(forClasses: [NSURL.self]) as? [URL] ?? []).filter { !$0.isFileURL }
        if urls.isEmpty, let string = pasteboard.string(forType: .string),
           let url = BrowserEaselLink.address(in: string)
        {
            urls = [url]
        }
        urls = urls.compactMap { BrowserEaselLink.address(in: $0.absoluteString) }
        var offset: CGFloat = 0
        for url in urls {
            let id = editor.insertLink(url, center: CGPoint(x: point.x + offset, y: point.y + offset))
            fetchLink(url, objectID: id)
            offset += 20
        }
        return !urls.isEmpty
    }

    private func fetchLink(_ url: URL, objectID: String) {
        let easelID = editor?.document.id
        Task { @MainActor [weak self] in
            guard let html = await BrowserLinkFetch.html(at: url) else { return }
            let page = BrowserMaxText.pageContent(fromHTML: html, baseURL: url)
            var link = BrowserEaselLink(
                urlString: url.absoluteString,
                title: page.title ?? BrowserEaselLink(urlString: url.absoluteString, title: "").host,
                summary: page.description,
                videoURLString: page.videoURL?.absoluteString,
            )
            if let imageURL = page.imageURL, let png = await Self.linkPicture(at: imageURL),
               let self, let easelID, editor?.document.id == easelID
            {
                link.fileName = store.addImage(png, toEaselID: easelID)
            }
            guard let self, let editor, editor.document.id == easelID else { return }
            editor.fillLink(link, of: objectID)
            needsDisplay = true
        }
    }

    @discardableResult private func insertImages(from pasteboard: NSPasteboard, at point: CGPoint) -> Bool {
        guard let editor else { return false }
        var datas = [Data]()
        if let urls = pasteboard
            .readObjects(forClasses: [NSURL.self], options: [.urlReadingFileURLsOnly: true]) as? [URL]
        {
            datas += urls.compactMap { url in
                guard let type = UTType(filenameExtension: url.pathExtension),
                      type.conforms(to: .image) else { return nil }
                return try? Data(contentsOf: url)
            }
        }
        if datas.isEmpty, let png = pasteboard.data(forType: .png) {
            datas.append(png)
        } else if datas.isEmpty, let tiff = pasteboard.data(forType: .tiff),
                  let png = NSBitmapImageRep(data: tiff)?.representation(using: .png, properties: [:])
        {
            datas.append(png)
        }
        var offset: CGFloat = 0
        for data in datas {
            // Pictures keep at most 2400 pixels on their long side.
            guard let image = BrowserImageThumbnailer.image(data: data, maximumPixelSize: 2400),
                  let png = image.tiffRepresentation
                    .flatMap({ NSBitmapImageRep(data: $0) })?
                    .representation(using: .png, properties: [:])
            else { continue }
            let name = store.addImage(png, toEaselID: editor.document.id)
            let rep = image.representations.first
            let size = CGSize(
                width: CGFloat(rep?.pixelsWide ?? Int(image.size.width)) / 2,
                height: CGFloat(rep?.pixelsHigh ?? Int(image.size.height)) / 2,
            )
            editor.insertImage(fileName: name, size: size, center: CGPoint(x: point.x + offset, y: point.y + offset))
            offset += 20
        }
        return !datas.isEmpty
    }

    private func chooseImages() {
        guard let window else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.image]
        panel.allowsMultipleSelection = true
        let center = visibleCenter()
        panel.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let self else { return }
            let pasteboard = NSPasteboard(name: NSPasteboard.Name("BrowserEaselImagePicker"))
            pasteboard.clearContents()
            pasteboard.writeObjects(panel.urls as [NSURL])
            insertImages(from: pasteboard, at: center)
        }
    }

    private func visibleCenter() -> CGPoint {
        let visible = visibleRect.isEmpty ? bounds : visibleRect
        return documentPoint(CGPoint(x: visible.midX, y: visible.midY))
    }
}

// MARK: - BrowserEaselTextView

private final class BrowserEaselTextView: NSTextView {
    enum Format { case bold, italic, underline, strikethrough, link }

    var onEscape: () -> Void = {}
    var onFormat: (Format) -> Void = { _ in }

    override func cancelOperation(_: Any?) {
        onEscape()
    }

    /// ⌘B, ⌘I, ⌘U, ⇧⌘X and ⌘K format the selection. A layout without Latin letters, such as Russian, finds
    /// them by the key's place.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        let modifiers = event.modifierFlags.intersection([.command, .shift, .option, .control])
        let key = event.charactersIgnoringModifiers?.lowercased() ?? ""
        let isLatin = !key.isEmpty && key.unicodeScalars.allSatisfy(\.isASCII)
        func pressed(_ letter: String, _ keyCode: UInt16) -> Bool {
            isLatin ? key == letter : event.keyCode == keyCode
        }
        let format: Format? =
            if modifiers == .command, pressed("b", 11) {
                .bold
            } else if modifiers == .command, pressed("i", 34) {
                .italic
            } else if modifiers == .command, pressed("u", 32) {
                .underline
            } else if modifiers == [.command, .shift], pressed("x", 7) {
                .strikethrough
            } else if modifiers == .command, pressed("k", 40) {
                .link
            } else {
                nil
            }
        guard let format, window?.firstResponder === self else { return super.performKeyEquivalent(with: event) }
        onFormat(format)
        return true
    }
}

// MARK: - BrowserEaselToolbar

/// The tools in a row, then the capture button after a divider.
@MainActor final class BrowserEaselToolbar: NSView {
    override var isFlipped: Bool { true }

    override var fittingSize: NSSize {
        let tools = CGFloat(tools.count) * 38
        return NSSize(width: tools + 51, height: 44)
    }

    override var wantsUpdateLayer: Bool { true }

    // MARK: Internal

    var onSelectTool: ((BrowserEaselTool) -> Void)?
    var onCapture: (() -> Void)?

    var selectedTool = BrowserEaselTool.pointer {
        didSet { updateButtons() }
    }

    // MARK: Private

    private let tools: [BrowserEaselTool]
    private var buttons = [BrowserEaselTool: BrowserEaselToolbarButton]()
    private let captureButton = BrowserEaselToolbarButton(
        symbol: "plus.rectangle.on.rectangle",
        title: BrowserStrings.easelToolCapture,
    )
    private let divider = NSView()

    init(tools: [BrowserEaselTool] = BrowserEaselTool.allCases, showsCapture: Bool = true) {
        self.tools = tools
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 12
        layer?.cornerCurve = .continuous
        captureButton.isHidden = !showsCapture
        divider.isHidden = !showsCapture
        for tool in tools {
            let button = BrowserEaselToolbarButton(
                symbol: tool.symbol,
                title: tool.title,
                key: tool.key?.uppercased(),
            )
            button.onClick = { [weak self] in self?.onSelectTool?(tool) }
            button.setAccessibilityIdentifier("browser.easel.tool.\(tool.rawValue)")
            buttons[tool] = button
            addSubview(button)
        }
        captureButton.onClick = { [weak self] in self?.onCapture?() }
        captureButton.setAccessibilityIdentifier("browser.easel.capture")
        addSubview(captureButton)
        divider.wantsLayer = true
        addSubview(divider)
        // An initializer's assignment calls no observer: the first tool shows selected from the start.
        updateButtons()
        setAccessibilityElement(true)
        setAccessibilityRole(.toolbar)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        var x: CGFloat = 4
        for tool in tools {
            buttons[tool]?.frame = CGRect(x: x, y: 4, width: 36, height: 36)
            x += 38
        }
        divider.frame = CGRect(x: x + 1, y: 10, width: 1, height: 24)
        captureButton.frame = CGRect(x: x + 5, y: 4, width: 36, height: 36)
    }

    override func updateLayer() {
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = (isDark ? NSColor.black : NSColor.white).cgColor
        layer?.borderWidth = 1
        layer?.borderColor = (isDark ? NSColor(white: 1, alpha: 0.06) : NSColor(white: 0, alpha: 0.06)).cgColor
        layer?.shadowOpacity = isDark ? 0 : 0.08
        layer?.shadowRadius = 6
        layer?.shadowOffset = CGSize(width: 0, height: -1)
        divider.layer?.backgroundColor = (isDark ? NSColor(white: 1, alpha: 0.12) : NSColor(white: 0, alpha: 0.1))
            .cgColor
    }

    override func mouseDown(with _: NSEvent) {}

    private func updateButtons() {
        for (tool, button) in buttons {
            button.isSelected = tool == selectedTool
            button.showsKey = tool == selectedTool && tool == .freehand
        }
    }
}

// MARK: - BrowserEaselToolbarButton

@MainActor final class BrowserEaselToolbarButton: NSView {
    override var wantsUpdateLayer: Bool { true }

    // MARK: Internal

    var onClick: () -> Void = {}

    var isSelected = false { didSet { needsDisplay = true
        updateLayer()
    } }

    var showsKey = false { didSet { keyLabel.isHidden = !showsKey } }

    // MARK: Private

    private let key: String?
    private let image = NSImageView()
    private let keyLabel = NSTextField(labelWithString: "")
    private var isHovered = false
    private var isPressed = false

    init(symbol: String, title: String, key: String? = nil) {
        self.key = key
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerRadius = 8
        layer?.cornerCurve = .continuous
        image.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)?
            .withSymbolConfiguration(.init(pointSize: 15, weight: .medium))
        image.imageScaling = .scaleNone
        image.contentTintColor = .labelColor
        addSubview(image)
        keyLabel.font = .systemFont(ofSize: 9, weight: .bold)
        keyLabel.textColor = .labelColor
        keyLabel.stringValue = key?.lowercased() ?? ""
        keyLabel.isHidden = true
        addSubview(keyLabel)
        toolTip = key.map { "\(title) (\($0))" } ?? title
        setAccessibilityElement(true)
        setAccessibilityRole(.button)
        setAccessibilityLabel(title)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        image.frame = bounds
        keyLabel.frame = CGRect(x: bounds.width - 12, y: 2, width: 10, height: 12)
    }

    override func updateLayer() {
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        let fill: NSColor =
            if isPressed {
                isDark ? NSColor(white: 1, alpha: 0.22) : NSColor(white: 0, alpha: 0.12)
            } else if isSelected {
                isDark ? NSColor(white: 40 / 255, alpha: 1) : NSColor(white: 0, alpha: 0.07)
            } else if isHovered {
                isDark ? NSColor(white: 1, alpha: 0.08) : NSColor(white: 0, alpha: 0.04)
            } else {
                .clear
            }
        layer?.backgroundColor = fill.cgColor
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        trackingAreas.forEach(removeTrackingArea)
        addTrackingArea(NSTrackingArea(
            rect: .zero,
            options: [.activeAlways, .inVisibleRect, .mouseEnteredAndExited],
            owner: self,
        ))
    }

    override func mouseEntered(with _: NSEvent) {
        isHovered = true
        updateLayer()
    }

    override func mouseExited(with _: NSEvent) {
        isHovered = false
        updateLayer()
    }

    override func mouseDown(with _: NSEvent) {
        isPressed = true
        updateLayer()
    }

    override func mouseUp(with event: NSEvent) {
        isPressed = false
        updateLayer()
        if bounds.contains(convert(event.locationInWindow, from: nil)) { onClick() }
    }

    override func accessibilityPerformPress() -> Bool {
        onClick()
        return true
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }
}

// MARK: - BrowserEaselColorPicker

/// Two rows of palette colors above a selected shape; the shape's own has a check.
@MainActor final class BrowserEaselColorPicker: NSView {
    // MARK: Internal

    static let dot: CGFloat = 16
    static let pitch: CGFloat = 21

    override var isFlipped: Bool { true }

    override var fittingSize: NSSize {
        let gap: CGFloat = Self.pitch - Self.dot
        let width: CGFloat = 24 + 6 * Self.pitch - gap
        let height: CGFloat = 20 + 2 * Self.pitch - gap
        return NSSize(width: width, height: height)
    }

    var onPick: (BrowserEaselColor) -> Void = { _ in }
    var selectedColor = BrowserEaselColor.black
    var palette = BrowserEaselPalette.vibrant

    override func draw(_: NSRect) {
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        (isDark ? NSColor.black : NSColor.white).setFill()
        NSBezierPath(roundedRect: bounds, xRadius: 8, yRadius: 8).fill()
        if !isDark {
            NSColor(white: 0, alpha: 0.08).setStroke()
            NSBezierPath(roundedRect: bounds.insetBy(dx: 0.5, dy: 0.5), xRadius: 8, yRadius: 8).stroke()
        }
        for (color, rect) in dots() {
            let fill = color.color(palette: palette, isDark: isDark)
            fill.setFill()
            let path = NSBezierPath(ovalIn: rect)
            path.fill()
            if color == .white || color == .black {
                NSColor(white: 0.5, alpha: 0.4).setStroke()
                path.lineWidth = 1
                path.stroke()
            }
            if color == selectedColor, let check = NSImage(
                systemSymbolName: "checkmark",
                accessibilityDescription: nil,
            )?
                .withSymbolConfiguration(.init(pointSize: 8, weight: .bold))
            {
                let tinted = NSImage(size: check.size, flipped: false) { bounds in
                    check.draw(in: bounds)
                    (fill.brightnessComponentIsLight ? NSColor.black : NSColor.white).set()
                    bounds.fill(using: .sourceAtop)
                    return true
                }
                tinted.draw(in: CGRect(
                    x: rect.midX - check.size.width / 2,
                    y: rect.midY - check.size.height / 2,
                    width: check.size.width,
                    height: check.size.height,
                ))
            }
        }
    }

    override func mouseDown(with event: NSEvent) {
        let point = convert(event.locationInWindow, from: nil)
        if let color = dots().first(where: { $0.1.insetBy(dx: -2, dy: -2).contains(point) })?.0 {
            selectedColor = color
            needsDisplay = true
            onPick(color)
        }
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }

    // MARK: Private

    private func dots() -> [(BrowserEaselColor, CGRect)] {
        var result = [(BrowserEaselColor, CGRect)]()
        for (row, colors) in BrowserEaselColor.pickerRows.enumerated() {
            let rowWidth = CGFloat(colors.count) * Self.pitch - (Self.pitch - Self.dot)
            let startX = (bounds.width - rowWidth) / 2
            for (column, color) in colors.enumerated() {
                result.append((color, CGRect(
                    x: startX + CGFloat(column) * Self.pitch,
                    y: 10 + CGFloat(row) * Self.pitch,
                    width: Self.dot,
                    height: Self.dot,
                )))
            }
        }
        return result
    }
}

// MARK: - BrowserEaselTextMenu

/// +, Aa and − beside selected text: larger style, next font, smaller style.
@MainActor final class BrowserEaselTextMenu: NSView {
    override var isFlipped: Bool { true }
    override var wantsUpdateLayer: Bool { true }

    override var fittingSize: NSSize { NSSize(width: 28, height: 84) }

    // MARK: Internal

    var onLarger: () -> Void = {}
    var onSmaller: () -> Void = {}
    var onFont: () -> Void = {}

    var canGrow = true { didSet { larger.isEnabled = canGrow } }
    var canShrink = true { didSet { smaller.isEnabled = canShrink } }

    // MARK: Private

    private let larger = NSButton()
    private let font = NSButton()
    private let smaller = NSButton()

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        layer?.cornerRadius = 6
        for (button, title) in [
            (larger, BrowserStrings.easelTextLarger),
            (font, BrowserStrings.easelTextFont),
            (smaller, BrowserStrings.easelTextSmaller),
        ] {
            button.isBordered = false
            button.toolTip = title
            button.setAccessibilityLabel(title)
            button.contentTintColor = .labelColor
            addSubview(button)
        }
        larger.image = NSImage(systemSymbolName: "plus", accessibilityDescription: BrowserStrings.easelTextLarger)
        smaller.image = NSImage(systemSymbolName: "minus", accessibilityDescription: BrowserStrings.easelTextSmaller)
        font.title = "Aa"
        font.font = NSFont(descriptor: NSFont.systemFont(ofSize: 13).fontDescriptor.withDesign(.serif)!, size: 13)
        larger.target = self
        larger.action = #selector(growPressed)
        smaller.target = self
        smaller.action = #selector(shrinkPressed)
        font.target = self
        font.action = #selector(fontPressed)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func layout() {
        super.layout()
        larger.frame = CGRect(x: 0, y: 2, width: 28, height: 26)
        font.frame = CGRect(x: 0, y: 29, width: 28, height: 26)
        smaller.frame = CGRect(x: 0, y: 56, width: 28, height: 26)
    }

    override func updateLayer() {
        let isDark = effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        layer?.backgroundColor = (isDark ? NSColor.black : NSColor.white).cgColor
        layer?.borderWidth = isDark ? 0 : 1
        layer?.borderColor = NSColor(white: 0, alpha: 0.08).cgColor
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }

    @objc private func growPressed() { onLarger() }
    @objc private func shrinkPressed() { onSmaller() }
    @objc private func fontPressed() { onFont() }
}

private extension NSColor {
    /// Light enough for black marks on it.
    var brightnessComponentIsLight: Bool {
        guard let rgb = usingColorSpace(.sRGB) else { return true }
        return 0.299 * rgb.redComponent + 0.587 * rgb.greenComponent + 0.114 * rgb.blueComponent > 0.6
    }
}

// MARK: - BrowserEaselDialogs

@MainActor enum BrowserEaselDialogs {
    /// Delete Easel asks first: the drawing cannot come back.
    static func confirmDelete(in window: NSWindow?, delete: @escaping () -> Void) {
        let alert = BrowserAlert()
        alert.symbolName = "trash"
        alert.messageText = BrowserStrings.easelDeleteTitle
        alert.informativeText = BrowserStrings.easelDeleteMessage
        let confirm = alert.addButton(withTitle: BrowserStrings.easelDeleteConfirm)
        confirm.hasDestructiveAction = true
        alert.addButton(withTitle: BrowserStrings.cancelAction)
        let finish = { (response: NSApplication.ModalResponse) in
            if response == .alertFirstButtonReturn { delete() }
        }
        if let window = window?.sheetParent ?? window?.parent ?? window {
            alert.beginSheetModal(for: window, completionHandler: finish)
        } else {
            finish(alert.runModal())
        }
    }
}

// MARK: - BrowserEaselExport

/// Export as Web Page… and Export All Easels…: a save panel over the window, then the Rust core writes the folder or
/// the ZIP off the main thread; a failure says so in an alert.
@MainActor enum BrowserEaselExport {
    /// The faces the app ships, which the pages carry.
    static var fontPaths: [String] {
        ["Inter", "EBGaramond", "SpaceMono-Regular", "SpaceMono-Bold"]
            .compactMap { Bundle.main.url(forResource: $0, withExtension: "ttf")?.path }
    }

    static func strings(count: Int, now: Date = Date()) -> CoreEaselExportStrings {
        let date = DateFormatter.localizedString(from: now, dateStyle: .long, timeStyle: .none)
        return CoreEaselExportStrings(
            untitled: BrowserStrings.easelUntitled,
            footer: String(format: BrowserStrings.easelExportFooter, date),
            allEasels: BrowserStrings.easelExportAllEasels,
            indexTitle: BrowserStrings.easelExportIndexTitle,
            indexSummary: count == 1
                ? String(format: BrowserStrings.easelExportIndexSummaryOne, date)
                : String(format: BrowserStrings.easelExportIndexSummary, count, date),
            language: Bundle.main.preferredLocalizations.first ?? "en",
        )
    }

    /// One Easel as a folder named after it.
    static func exportPage(easelID: String, title: String, store: BrowserEaselStore, window: NSWindow?) {
        guard let directory = store.directory, let window = window?.sheetParent ?? window else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = title.replacingOccurrences(of: "/", with: "-")
        panel.canCreateDirectories = true
        panel.message = BrowserStrings.easelExportPageMessage
        panel.prompt = BrowserStrings.easelExportPrompt
        panel.beginSheetModal(for: window) { response in
            guard response == .OK, let url = panel.url else { return }
            let fonts = fontPaths
            let strings = strings(count: 1)
            run(in: window) {
                try coreEaselExportPage(
                    easelsDirectory: directory.path,
                    easelId: easelID,
                    destination: url.path,
                    fonts: fonts,
                    strings: strings,
                )
            }
        }
    }

    /// Every Easel, newest first, in one ZIP.
    static func exportAll(store: BrowserEaselStore, window: NSWindow?) {
        let ids = store.allDocuments.map(\.id)
        guard let directory = store.directory, !ids.isEmpty, let window = window?.sheetParent ?? window else { return }
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.zip]
        panel.nameFieldStringValue = BrowserStrings.easelExportArchiveName
        panel.canCreateDirectories = true
        panel.prompt = BrowserStrings.easelExportPrompt
        panel.beginSheetModal(for: window) { response in
            guard response == .OK, let url = panel.url else { return }
            let fonts = fontPaths
            let strings = strings(count: ids.count)
            run(in: window) {
                _ = try coreEaselExportAll(
                    easelsDirectory: directory.path,
                    easelIds: ids,
                    destination: url.path,
                    fonts: fonts,
                    strings: strings,
                )
            }
        }
    }

    /// Writes off the main thread; a failure shows in an alert over the window.
    private static func run(in window: NSWindow, _ work: @escaping @Sendable () throws -> Void) {
        Task { @MainActor in
            let failure = await Task.detached(priority: .userInitiated) { () -> String? in
                do {
                    try work()
                    return nil
                } catch {
                    return error.localizedDescription
                }
            }.value
            guard let failure else { return }
            let alert = NSAlert()
            alert.messageText = BrowserStrings.easelExportFailed
            alert.informativeText = failure
            alert.beginSheetModal(for: window, completionHandler: nil)
        }
    }
}
