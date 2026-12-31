// BrowserMobilePhoneBarStressTests.swift

import BrowserMobileTestHost
import Foundation
import Testing
import UIKit

// MARK: - BrowserMobileUITests.PhoneBarStress

extension BrowserMobileUITests {
    /// Turns the screen, opens and closes panels and the switcher, each often in the middle of the last one's
    /// animation, and looks whether the bar and the page end up where they stand when nothing has happened.
    @MainActor @Suite(.serialized) struct PhoneBarStress {
        private static let rounds = Int(ProcessInfo.processInfo.environment["STRESS_ROUNDS"] ?? "") ?? 3

        @Test(arguments: BrowserMobileBarStyle.allCases)
        func panelGoesBackIntoTheBarOfATurnedScreen(style: BrowserMobileBarStyle) async throws {
            try await withShell(style: style) { shell in
                for opener in ["browser.newTab", "browser.pageMenu"] {
                    shell.resize(to: CGSize(width: 951, height: 669))
                    try await shell.pause(500)
                    try #require(
                        shell.tap(opener),
                        "\(shell.style) \(opener): \(shell.reach(opener)) \(shell.root.mode)",
                    )
                    try await shell.pause(700)
                    shell.resize(to: CGSize(width: 669, height: 951))
                    try await shell.pause(500)
                    try #require(shell.tap("browser.dismissPanel"))
                    // The panel's own end of the way, set as soon as it starts.
                    let end = try #require(shell.panel?.frame)
                    let bar = shell.bar.frame
                    #expect(bar.width == 669 && bar.maxY == 951)
                    #expect(end == shell.bar.panelFrame.offsetBy(dx: 0, dy: bar.minY))
                    try await shell.settle()
                    #expect(shell.faults() == [])
                }
            }
        }

        @Test func closedShareSheetLeavesThePageMenuOpen() async throws {
            try await withShell(style: .address) { shell in
                try #require(shell.tap("browser.pageMenu"))
                try await shell.pause(700)
                try #require(shell.tap("browser.share"))
                // The system takes seconds to make the sheet on a busy machine.
                for _ in 0..<100 where shell.root.presentedViewController == nil { try await shell.pause(100) }
                try await shell.pause(900)
                let sheet = try #require(shell.root.presentedViewController as? UIActivityViewController)
                sheet.completionWithItemsHandler?(nil, false, nil, nil)
                sheet.dismiss(animated: false)
                try await shell.pause(800)
                #expect(shell.root.presentedViewController == nil)
                #expect(shell.root.mode == .pageMenu)
            }
        }

        @Test(arguments: [1, 2, 3] as [UInt64])
        func barStandsWhereItShouldAfterAnyOrderOfThings(seed: UInt64) async throws {
            var random = SeededGenerator(state: seed)
            let start = BrowserMobileBarStyle.allCases[Int(seed % 3)]
            try await withShell(style: start) { shell in
                for _ in 0..<Self.rounds {
                    shell.root.workspace.selectTab(id: "a")
                    var steps = [String]()
                    for _ in 0..<Int.random(in: 2...6, using: &random) {
                        let step = shell.act(using: &random)
                        let wait = Bool.random(using: &random) ? Int.random(in: 0...250, using: &random) : 600
                        steps.append("\(step) +\(wait)")
                        try await shell.pause(wait)
                    }
                    try await shell.settle()
                    let faults = shell.faults()
                    #expect(
                        faults == [],
                        "\(shell.style) \(shell.window.bounds.size): \(steps.joined(separator: ", "))",
                    )
                }
            }
        }
    }
}

// MARK: - SeededGenerator

private struct SeededGenerator: RandomNumberGenerator {
    var state: UInt64

    mutating func next() -> UInt64 {
        state &+= 0x9E37_79B9_7F4A_7C15
        var mixed = state
        mixed = (mixed ^ (mixed >> 30)) &* 0xBF58_476D_1CE4_E5B9
        mixed = (mixed ^ (mixed >> 27)) &* 0x94D0_49BB_1331_11EB
        return mixed ^ (mixed >> 31)
    }
}

// MARK: - Shell

@MainActor private final class Shell {
    static let sizes = [
        CGSize(width: 402, height: 874), CGSize(width: 874, height: 402), CGSize(width: 669, height: 951),
        CGSize(width: 951, height: 669), CGSize(width: 466, height: 678), CGSize(width: 1024, height: 1366),
    ]

    let window: UIWindow
    let root: BrowserMobilePhoneViewController
    let engine: BrowserWebKitEngine

    /// What stands in the window when nothing has happened.
    private var resting = Set<ObjectIdentifier>()

    var style: BrowserMobileBarStyle { bar.style }

    var bar: BrowserMobilePhoneBarView { find("browser.phoneBar") as! BrowserMobilePhoneBarView }

    /// The panel the search field or the page menu is in.
    var panel: UIView? {
        (find("browser.searchPanel") ?? find("browser.pageMenuPanel"))?.superview
    }

    init(workspace: BrowserMobileWorkspace, engine: BrowserWebKitEngine) throws {
        self.engine = engine
        self.root = BrowserMobilePhoneViewController(workspace: workspace, contentView: engine.hostView)
        self.window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.rootViewController = root
        window.makeKeyAndVisible()
    }

    func resize(to size: CGSize) {
        UIView.animate(withDuration: 0.3, delay: 0, options: [.allowUserInteraction, .beginFromCurrentState]) {
            self.window.frame.size = size
            self.root.view.frame = self.window.bounds
            self.root.view.setNeedsLayout()
            self.root.view.layoutIfNeeded()
        }
    }

    func pause(_ milliseconds: Int) async throws { try await Task.sleep(for: .milliseconds(milliseconds)) }

    func note() { resting = Set(root.view.subviews.map(ObjectIdentifier.init)) }

    /// A finger on the middle of a control, when a finger can reach it.
    @discardableResult func tap(_ identifier: String) -> Bool {
        guard let view = find(identifier), view.window != nil else { return false }
        bar.seat()
        let point = identifier == "browser.dismissPanel"
            ? CGPoint(x: window.bounds.midX, y: 2)
            : view.convert(CGPoint(x: view.bounds.midX, y: view.bounds.midY), to: root.view)
        var hit = root.view.hitTest(point, with: nil)
        while let now = hit, !(now is UIControl) { hit = now.superview }
        guard let control = hit as? UIControl, control.accessibilityIdentifier == identifier else { return false }
        control.sendActions(for: .touchDown)
        control.sendActions(for: .touchUpInside)
        return true
    }

    /// What a finger on the middle of a control lands on.
    func reach(_ identifier: String) -> String {
        guard let view = find(identifier) else { return "none" }
        let point = view.convert(CGPoint(x: view.bounds.midX, y: view.bounds.midY), to: root.view)
        let hit = root.view.hitTest(point, with: nil)
        return "\(point) \(hit.map { "\(type(of: $0)) \($0.accessibilityIdentifier ?? "") \($0.frame) in \($0.superview.map { "\(type(of: $0))" } ?? "")" } ?? "nothing")"
    }

    func act(using random: inout SeededGenerator) -> String {
        let moves = [
            "turn", "turn", "browser.newTab", "browser.newTab", "browser.pageMenu", "browser.address",
            "browser.address",
            "browser.showTabs", "browser.dismissPanel", "browser.dismissPanel", "card", "style", "submit", "suggestion",
        ]
        let move = moves[Int.random(in: 0..<moves.count, using: &random)]
        switch move {
        case "turn":
            let size = Self.sizes[Int.random(in: 0..<Self.sizes.count, using: &random)]
            resize(to: size)
            return "turn \(Int(size.width))x\(Int(size.height))"
        case "card":
            let id = Bool.random(using: &random) ? "a" : "b"
            return openCard(id) ? "card \(id)" : "(card)"
        case "style":
            BrowserMobileBarStyle.allCases.filter { $0 != style }.randomElement(using: &random)?.save()
            return "style"
        case "submit":
            guard root.mode == .search,
                  let field = find("browser.searchField") as? UITextField else { return "(submit)" }
            field.text = "about:blank"
            field.sendActions(for: .editingChanged)
            _ = field.delegate?.textFieldShouldReturn?(field)
            return "submit"
        case "suggestion":
            guard root.mode == .search, let table = find("browser.searchSuggestions") as? UITableView,
                  table.numberOfRows(inSection: 0) > 0 else { return "(suggestion)" }
            table.delegate?.tableView?(table, didSelectRowAt: IndexPath(row: 0, section: 0))
            return "suggestion"
        default: return tap(move) ? move : "(\(move))"
        }
    }

    /// Leaves whatever is open and waits until nothing moves.
    func settle() async throws {
        root.workspace.selectTab(id: "a")
        for _ in 0..<40 {
            try await pause(150)
            switch root.mode {
            case .browsing: if panel == nil, find("browser.tabSwitcher") == nil { return try await pause(700) }
            case .switcher: openCard("a")
            case .pageMenu, .search: tap("browser.dismissPanel")
            }
        }
    }

    /// Everything that is not as in a bar laid out just now.
    func faults() -> [String] {
        var faults = [String]()
        let size = root.view.bounds.size
        if root.mode != .browsing { faults.append("mode \(root.mode)") }
        if panel != nil { faults.append("a panel is left") }
        for view in root.view.subviews where !resting.contains(ObjectIdentifier(view)) {
            faults.append("left \(type(of: view)) \(view.accessibilityIdentifier ?? "")")
        }
        let page = engine.hostView.convert(engine.hostView.bounds, to: root.view)
        if page.width != size.width { faults.append("page \(page)") }
        let bar = bar
        if bar.frame.width != size.width || bar.frame.maxY != size.height { faults.append("bar \(bar.frame)") }
        let fresh = BrowserMobilePhoneBarView(frame: bar.frame)
        fresh.safeBottom = bar.safeBottom
        fresh.sideInsets = bar.sideInsets
        fresh.style = bar.style
        fresh.setShowsSwitcherControls(bar.showsSwitcherControls)
        fresh.updateAddress(bar.addressButton.title, isInsecure: bar.addressButton.isInsecure, isLoading: false)
        fresh.layoutIfNeeded()
        bar.unseat()
        bar.layoutIfNeeded()
        func compare(_ name: String, _ now: UIView, _ then: UIView) {
            let apart = max(
                abs(now.center.x - then.center.x), abs(now.center.y - then.center.y),
                abs(now.bounds.width - then.bounds.width), abs(now.bounds.height - then.bounds.height),
            )
            if apart > 0.5 { faults.append("\(name) at \(now.frame), not \(then.frame)") }
            if abs(now.alpha - then.alpha) > 0.01 { faults.append("\(name) alpha \(now.alpha), not \(then.alpha)") }
            if now.isHidden != then.isHidden { faults.append("\(name) hidden \(now.isHidden)") }
            if now.transform != then.transform { faults.append("\(name) transform \(now.transform)") }
            if now.isUserInteractionEnabled != then.isUserInteractionEnabled { faults.append("\(name) touches") }
            if then.backgroundColor != now.backgroundColor, name != "glass" { faults.append("\(name) color") }
        }
        var parts: [(String, (BrowserMobilePhoneBarView) -> UIView)] = [
            ("tabs", { $0.tabStack }), ("plus", { $0.plusButton }), ("capsule", { $0.plusCapsule }),
            ("glyph", { $0.plusGlyph }), ("arrow", { $0.moreButton }), ("spaces", { $0.spacesButton }),
            ("settings", { $0.settingsButton }),
        ]
        if bar.style.isFloating {
            parts += [
                ("address", { $0.addressButton }), ("reload", { $0.reloadButton }), (
                    "glass left",
                    { $0.glass.leading },
                ),
                ("glass right", { $0.glass.trailing }), ("glass middle", { $0.glass.address }),
            ]
        }
        for (name, path) in parts {
            compare(name, path(bar), path(fresh))
        }
        return faults
    }

    @discardableResult private func openCard(_ id: String) -> Bool {
        guard root.mode == .switcher, let switcher = find("browser.tabSwitcher") as? BrowserMobileTabSwitcherView
        else { return false }
        switcher.onOpen?(id)
        return true
    }

    private func find(_ identifier: String) -> UIView? {
        var queue: [UIView] = [window]
        var found: UIView?
        while !queue.isEmpty {
            let view = queue.removeFirst()
            // The page menu's address row and the bar's name share an id: the one on top is meant.
            if view.accessibilityIdentifier == identifier { found = view }
            queue += view.subviews
        }
        return found
    }
}

@MainActor private func withShell(style: BrowserMobileBarStyle, _ body: (Shell) async throws -> Void) async throws {
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent("BarStress-\(UUID())")
    let name = "BarStress.\(UUID().uuidString)"
    let before = UserDefaults.standard.string(forKey: BrowserMobileBarStyle.key)
    style.save()
    defer {
        UserDefaults.standard.set(before, forKey: BrowserMobileBarStyle.key)
        UserDefaults.standard.removePersistentDomain(forName: name)
        try? FileManager.default.removeItem(at: directory)
    }
    try await run(directory: directory, name: name, body)
}

/// A frame of its own lets go of the store before its files are removed.
@MainActor private func run(directory: URL, name: String, _ body: (Shell) async throws -> Void) async throws {
    let store = try BrowserSQLiteSessionStore(databaseURL: directory.appendingPathComponent("Profile.sqlite"))
    try store.saveMobileTabs(["a", "b"].map {
        .init(id: $0, record: .init(urlString: "about:blank", createdAt: Date(timeIntervalSince1970: 1_800_000_000)))
    })
    let document = try BrowserMobileProfileDocument(store: store, initialSnapshot: store.loadSnapshotStrict())
    let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
    let workspace = try BrowserMobileWorkspace(
        engine: engine, sceneID: UUID().uuidString, profileLoader: { document },
        preferences: #require(UserDefaults(suiteName: name)),
    )
    await workspace.restore()
    try #require(workspace.isReady)
    let shell = try Shell(workspace: workspace, engine: engine)
    defer {
        engine.shutdown()
        shell.window.endEditing(true)
        shell.window.isHidden = true
        shell.window.rootViewController = nil
    }
    shell.resize(to: Shell.sizes[0])
    for id in ["b", "a"] {
        workspace.selectTab(id: id)
        let runtime = try #require(workspace.selectedTab?.runtimeID)
        engine.loadHTMLString(
            "<title>\(id)</title><p>\(id)",
            baseURL: URL(string: "https://\(id).example/"),
            id: runtime,
        )
        try await shell.pause(400)
    }
    shell.root.render()
    try await shell.pause(300)
    shell.note()
    do { try await body(shell) } catch {
        _ = await workspace.shutdown()
        throw error
    }
    #expect(await workspace.shutdown())
}
