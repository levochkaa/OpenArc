// BrowserAppLanguagePicker.swift

import AppKit

final class BrowserAppLanguagePicker: NSViewController, NSSearchFieldDelegate, NSTableViewDataSource,
NSTableViewDelegate {
    private let search = NSSearchField()
    private let table = NSTableView()
    private var shown = BrowserAppLanguage.options
    private let choose: (String) -> Void

    init(choose: @escaping (String) -> Void) {
        self.choose = choose
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func loadView() {
        let scroll = NSScrollView()
        scroll.hasVerticalScroller = true
        scroll.backgroundColor = .controlBackgroundColor
        scroll.wantsLayer = true
        scroll.layer?.cornerRadius = 6
        table.headerView = nil
        table.backgroundColor = .controlBackgroundColor
        table.rowHeight = 24
        table.addTableColumn(NSTableColumn(identifier: .init("language")))
        table.columnAutoresizingStyle = .uniformColumnAutoresizingStyle
        table.dataSource = self
        table.delegate = self
        table.target = self
        table.action = #selector(selectLanguage)
        scroll.documentView = table
        search.placeholderString = BrowserStrings.settingsSearch
        search.delegate = self
        let stack = NSStackView(views: [search, scroll])
        stack.orientation = .vertical
        stack.alignment = .width
        stack.edgeInsets = NSEdgeInsets(top: 10, left: 10, bottom: 10, right: 10)
        stack.frame = NSRect(x: 0, y: 0, width: 284, height: 336)
        view = stack
    }

    override func viewDidAppear() {
        super.viewDidAppear()
        view.window?.makeFirstResponder(search)
        if let index = shown.firstIndex(of: BrowserAppLanguage.selected(.standard)) {
            table.scrollRowToVisible(index)
        }
    }

    func controlTextDidChange(_: Notification) {
        shown = BrowserAppLanguage.filtered(search.stringValue)
        table.reloadData()
        if !shown.isEmpty { table.scrollRowToVisible(0) }
    }

    func numberOfRows(in _: NSTableView) -> Int { shown.count }

    func tableView(_: NSTableView, viewFor _: NSTableColumn?, row: Int) -> NSView? {
        let code = shown[row]
        let check = NSImageView()
        check.widthAnchor.constraint(equalToConstant: 14).isActive = true
        if code == BrowserAppLanguage.selected(.standard) {
            check.image = NSImage(systemSymbolName: "checkmark", accessibilityDescription: nil)
            check.contentTintColor = .controlAccentColor
        }
        return NSStackView(views: [check, BrowserNativeControls.label(BrowserAppLanguage.name(code))])
    }

    func control(_: NSControl, textView _: NSTextView, doCommandBy command: Selector) -> Bool {
        guard command == #selector(NSResponder.insertNewline(_:)), let first = shown.first else { return false }
        choose(first)
        return true
    }

    @objc private func selectLanguage() {
        if shown.indices.contains(table.clickedRow) { choose(shown[table.clickedRow]) }
    }
}
