// BrowserScripting.swift

import AppKit
import Foundation

// MARK: - BrowserScriptState

/// Both interfaces use the same scripting dictionary, object specifiers and Apple Events permission check.
struct BrowserScriptState: Decodable {
    struct Tab: Decodable {
        let id: String
        let spaceID: String
        let displayTitle: String
        let urlString: String
        let location: String
        let isLoading: Bool
        let hasPage: Bool
    }

    struct Space: Decodable {
        let id: String
        let title: String
    }

    let tabs: [Tab]
    let spaces: [Space]
    let selectedTabID: String?
    let selectedSpaceID: String?
}

// MARK: - BrowserScriptAction

enum BrowserScriptAction: String {
    case select, back, forward, reload, stop, close, togglePin, focus
}

// MARK: - BrowserScriptModel

@MainActor protocol BrowserScriptModel: AnyObject {
    var isIncognito: Bool { get }
    var scriptTabs: [BrowserScriptState.Tab] { get }
    var scriptSpaces: [BrowserScriptState.Space] { get }
    var scriptSelectedTabID: String? { get }
    var scriptSelectedSpaceID: String? { get }
    var scriptAllowsJavaScript: Bool { get }
    func scriptTab(id: String) -> BrowserScriptState.Tab?
    func scriptOpen(url: URL?, spaceID: String?) -> String?
    func scriptNavigate(id: String, url: String)
    func scriptAction(_ action: BrowserScriptAction, id: String)
    func scriptEvaluate(_ code: String, id: String, completion: @escaping @MainActor (String?) -> Void)
}

// MARK: - BrowserChromeModel + BrowserScriptModel

extension BrowserChromeModel: BrowserScriptModel {
    var scriptTabs: [BrowserScriptState.Tab] { tabs.map(scriptTabState) }

    func scriptTab(id: String) -> BrowserScriptState.Tab? {
        tabs.first { $0.id == id }.map(scriptTabState)
    }

    private func scriptTabState(_ tab: Tab) -> BrowserScriptState.Tab {
        let location =
            switch tab.placement {
            case .app: "topApp"
            case .spacePinned: "pinned"
            case .temporary: "unpinned"
            }
        return .init(
            id: tab.id,
            spaceID: tab.spaceID,
            displayTitle: tab.displayTitle,
            urlString: tab.urlString,
            location: location,
            isLoading: tab.isLoading,
            hasPage: !hasNoPage(tab.id),
        )
    }

    var scriptSpaces: [BrowserScriptState.Space] { spaces.map { .init(id: $0.id, title: $0.title) } }
    var scriptSelectedTabID: String? { currentTab?.id }
    var scriptSelectedSpaceID: String? { selectedSpaceID }
    var scriptAllowsJavaScript: Bool { userPreferencesStore.allowsJavaScriptFromAppleEvents }

    func scriptOpen(url: URL?, spaceID: String?) -> String? {
        if let spaceID {
            guard canCreateTab, supportsSpaces, spaces.contains(where: { $0.id == spaceID }) else { return nil }
            selectSpace(id: spaceID)
            guard selectedSpaceID == spaceID else { return nil }
        }
        if let url { return openURLInNewTab(url) }
        return createNewTab()
    }

    func scriptNavigate(id: String, url: String) {
        navigateTab(id: id, toURLString: url)
    }

    func scriptAction(_ action: BrowserScriptAction, id: String) {
        switch action {
        case .focus: selectSpace(id: id)
        case .togglePin: togglePinned(forTabID: id)
        case .close: closeTab(id: id)
        case .select: selectTab(id: id)
        case .back:
            selectTab(id: id)
            goBack()
        case .forward:
            selectTab(id: id)
            goForward()
        case .reload:
            selectTab(id: id)
            reloadCurrentTab()
        case .stop:
            selectTab(id: id)
            stopLoadingCurrentTab()
        }
    }

    func scriptEvaluate(_ code: String, id: String, completion: @escaping @MainActor (String?) -> Void) {
        evaluateJavaScript(code, inTabWithID: id, completion: completion)
    }
}

// MARK: - BrowserScriptWindow

/// A browser window as AppleScript sees it. `make new window` creates one
/// empty and the controller fills it in when it inserts it.
@MainActor @objc(BrowserScriptWindow) final class BrowserScriptWindow: NSObject {
    override var objectSpecifier: NSScriptObjectSpecifier? {
        guard let scriptID, let application = NSScriptClassDescription(for: NSApplication.self) else { return nil }
        return NSUniqueIDSpecifier(
            containerClassDescription: application,
            containerSpecifier: nil,
            key: "appleScriptWindows",
            uniqueID: scriptID,
        )
    }

    private(set) var window: NSWindow?
    private(set) var model: (any BrowserScriptModel)?

    private var pendingIncognito = false
    private var windowOrder: () -> [NSWindow] = { [] }

    /// Apple events arrive on the main thread, but the specifier's override is not isolated.
    private nonisolated(unsafe) var scriptID: String?

    // MARK: Internal

    @objc var mode: String {
        get { isIncognito ? "incognito" : "normal" }
        set { isIncognito = newValue == "incognito" }
    }

    @objc var id: String { window.map { String($0.windowNumber) } ?? "" }
    @objc var uniqueID: String { id }
    @objc var title: String { window?.title ?? "" }
    @objc var orderedIndex: Int {
        // The dictionary lists browser windows only. Recheck the current order for retained references.
        get { (windowOrder().firstIndex { $0 === window } ?? 0) + 1 }
        set {
            guard newValue == 1 else { return }
            window?.makeKeyAndOrderFront(nil)
        }
    }

    @objc var hasCloseBox: Bool { window?.styleMask.contains(.closable) ?? false }
    @objc var isMiniaturizable: Bool { window?.styleMask.contains(.miniaturizable) ?? false }
    @objc var isResizable: Bool { window?.styleMask.contains(.resizable) ?? false }
    @objc var isZoomable: Bool { window?.isZoomable ?? false }
    @objc var isMiniaturized: Bool {
        get { window?.isMiniaturized ?? false }
        set { newValue ? window?.miniaturize(nil) : window?.deminiaturize(nil) }
    }

    @objc var isVisible: Bool {
        get { window?.isVisible ?? false }
        set { newValue ? window?.orderFront(nil) : window?.orderOut(nil) }
    }

    @objc var isZoomed: Bool {
        get { window?.isZoomed ?? false }
        set { if newValue != isZoomed { window?.zoom(nil) } }
    }

    @objc var isIncognito: Bool {
        get { model?.isIncognito ?? pendingIncognito }
        set { if window == nil { pendingIncognito = newValue } }
    }

    @objc var activeTab: BrowserScriptTab? {
        guard let model, let tabID = model.scriptSelectedTabID else { return nil }
        return BrowserScriptTab(window: self, model: model, tabID: tabID)
    }

    @objc var activeSpace: BrowserScriptSpace? {
        guard let model, let spaceID = model.scriptSelectedSpaceID else { return nil }
        return BrowserScriptSpace(window: self, model: model, spaceID: spaceID)
    }

    @objc var appleScriptTabs: [BrowserScriptTab] {
        guard let model else { return [] }
        return model.scriptTabs.map { BrowserScriptTab(window: self, model: model, tabID: $0.id) }
    }

    @objc var appleScriptSpaces: [BrowserScriptSpace] {
        guard let model else { return [] }
        return model.scriptSpaces.map { BrowserScriptSpace(window: self, model: model, spaceID: $0.id) }
    }

    override init() {
        super.init()
    }

    convenience init(window: NSWindow, model: any BrowserScriptModel, windowOrder: @escaping () -> [NSWindow]) {
        self.init()
        attach(window: window, model: model, windowOrder: windowOrder)
    }

    func attach(window: NSWindow, model: any BrowserScriptModel, windowOrder: @escaping () -> [NSWindow]) {
        self.window = window
        self.model = model
        self.windowOrder = windowOrder
        scriptID = String(window.windowNumber)
    }

    @objc(insertInAppleScriptTabs:) func insertInAppleScriptTabs(_ tab: BrowserScriptTab) {
        guard let model else { return }
        tab.open(window: self, model: model)
    }

    @objc(insertObject:inAppleScriptTabsAtIndex:) func insertObject(
        _ tab: BrowserScriptTab,
        inAppleScriptTabsAt _: Int,
    ) {
        insertInAppleScriptTabs(tab)
    }

    @objc(close:) func close(_: NSScriptCommand) -> Any? {
        window?.performClose(nil)
        return nil
    }
}

// MARK: - BrowserScriptSpace

@MainActor @objc(BrowserScriptSpace) final class BrowserScriptSpace: NSObject {
    override var objectSpecifier: NSScriptObjectSpecifier? {
        guard let container = window.objectSpecifier,
              let description = container.keyClassDescription else { return nil }
        return NSUniqueIDSpecifier(
            containerClassDescription: description,
            containerSpecifier: container,
            key: "appleScriptSpaces",
            uniqueID: spaceID,
        )
    }

    // MARK: Internal

    private let window: BrowserScriptWindow
    private let model: any BrowserScriptModel
    private let spaceID: String
    private nonisolated let scriptID: String
    private nonisolated(unsafe) let containerSpecifier: NSScriptObjectSpecifier?

    @objc var id: String { spaceID }
    @objc var uniqueID: String { spaceID }
    @objc var title: String { model.scriptSpaces.first { $0.id == spaceID }?.title ?? "" }

    @objc var appleScriptTabs: [BrowserScriptTab] {
        model.scriptTabs.filter { $0.spaceID == spaceID }.map { BrowserScriptTab(
            window: window,
            model: model,
            tabID: $0.id,
        ) }
    }

    init(window: BrowserScriptWindow, model: any BrowserScriptModel, spaceID: String) {
        self.window = window
        self.model = model
        self.spaceID = spaceID
        self.scriptID = spaceID
        self.containerSpecifier = window.objectSpecifier
        super.init()
    }

    @objc(insertInAppleScriptTabs:) func insertInAppleScriptTabs(_ tab: BrowserScriptTab) {
        tab.open(window: window, model: model, spaceID: spaceID)
    }

    @objc(insertObject:inAppleScriptTabsAtIndex:) func insertObject(
        _ tab: BrowserScriptTab,
        inAppleScriptTabsAt _: Int,
    ) {
        insertInAppleScriptTabs(tab)
    }

    @objc(focus:) func focus(_: NSScriptCommand) -> Any? {
        model.scriptAction(.focus, id: spaceID)
        return nil
    }
}

// MARK: - BrowserScriptTab

/// A tab as AppleScript sees it. `make new tab` creates one with only a URL;
/// its container opens the page and fills in the rest.
@MainActor @objc(BrowserScriptTab) final class BrowserScriptTab: NSObject {
    // MARK: Internal

    static let javaScriptTurnedOffMessage = BrowserStrings.scriptJavaScriptTurnedOff

    override var objectSpecifier: NSScriptObjectSpecifier? {
        guard let containerSpecifier, let scriptID, let description = containerSpecifier.keyClassDescription else {
            return nil
        }
        return NSUniqueIDSpecifier(
            containerClassDescription: description,
            containerSpecifier: containerSpecifier,
            key: "appleScriptTabs",
            uniqueID: scriptID,
        )
    }

    private(set) var pendingURLString: String?

    private var window: BrowserScriptWindow?
    private var model: (any BrowserScriptModel)?
    private var tabID: String? {
        didSet { scriptID = tabID }
    }

    private nonisolated(unsafe) var scriptID: String?
    private nonisolated(unsafe) var containerSpecifier: NSScriptObjectSpecifier?

    @objc var id: String { tabID ?? "" }
    @objc var uniqueID: String { id }
    @objc var title: String { tab?.displayTitle ?? "" }
    @objc var loading: Bool { tab?.isLoading ?? false }

    @objc var URL: String {
        get { tab?.urlString ?? pendingURLString ?? "" }
        set {
            guard let model, let tabID else {
                pendingURLString = newValue
                return
            }
            model.scriptNavigate(id: tabID, url: newValue)
        }
    }

    @objc var location: String {
        get { tab?.location ?? "unpinned" }
        set {
            guard let model, let tabID, let tab else { return }
            // Only move tabs between Pinned and Today. A different location must never unpin a tab.
            switch (tab.location, newValue) {
            case ("pinned", "unpinned"), ("unpinned", "pinned"):
                model.scriptAction(.togglePin, id: tabID)
            default: break
            }
        }
    }

    private var tab: BrowserScriptState.Tab? {
        guard let model, let tabID else { return nil }
        return model.scriptTab(id: tabID)
    }

    override init() {
        super.init()
    }

    init(window: BrowserScriptWindow, model: any BrowserScriptModel, tabID: String) {
        self.window = window
        self.model = model
        self.tabID = tabID
        self.scriptID = tabID
        self.containerSpecifier = window.objectSpecifier
        super.init()
    }

    /// Opens the page of a tab made by `make new tab`.
    func open(window: BrowserScriptWindow, model: any BrowserScriptModel, spaceID: String? = nil) {
        let url = pendingURLString.flatMap { Foundation.URL(string: $0) }
        let opened = model.scriptOpen(url: url, spaceID: spaceID)
        self.window = window
        self.model = model
        containerSpecifier = window.objectSpecifier
        tabID = opened
        pendingURLString = nil
    }

    @objc(select:) func select(_: NSScriptCommand) -> Any? {
        perform(.select)
        return nil
    }

    @objc(goBack:) func goBack(_: NSScriptCommand) -> Any? {
        perform(.back)
        return nil
    }

    @objc(goForward:) func goForward(_: NSScriptCommand) -> Any? {
        perform(.forward)
        return nil
    }

    @objc(reload:) func reload(_: NSScriptCommand) -> Any? {
        perform(.reload)
        return nil
    }

    @objc(stopLoading:) func stopLoading(_: NSScriptCommand) -> Any? {
        perform(.stop)
        return nil
    }

    @objc(close:) func close(_: NSScriptCommand) -> Any? {
        perform(.close)
        return nil
    }

    /// Answers with the expression's value once the page has it.
    @objc(executeJavascript:) func executeJavascript(_ command: NSScriptCommand) -> Any? {
        guard let model, let tabID, let code = command.evaluatedArguments?["javascript"] as? String else {
            return nil
        }
        guard model.scriptAllowsJavaScript else {
            command.scriptErrorNumber = errAEEventNotPermitted
            command.scriptErrorString = Self.javaScriptTurnedOffMessage
            return nil
        }
        command.suspendExecution()
        model.scriptEvaluate(code, id: tabID) { value in
            command.resumeExecution(withResult: value ?? "")
        }
        return nil
    }

    private func perform(_ action: BrowserScriptAction) {
        if let tabID {
            model?.scriptAction(action, id: tabID)
        }
    }
}

// MARK: - errAEEventNotPermitted

private let errAEEventNotPermitted = -1743
