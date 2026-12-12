// BrowserSiteControlCenterViewController.swift

import AppKit
import Combine

// MARK: - BrowserSiteControlCenterViewController

/// Site control center: page actions, extensions, the site's own
/// settings, and its connection with a menu of site tools.
final class BrowserSiteControlCenterViewController: NSViewController {
    // MARK: Internal

    enum Action: Equatable {
        case copyURL
        /// The current site's Boost editor: its first Boost, or a new one.
        case editBoost
        /// One more Boost for the current site.
        case newBoost
        /// The editor of one of the current site's Boosts.
        case editSiteBoost(String)
        /// The Library's Boosts.
        case manageBoosts
        case capture
        case captureFullPage
        /// Option-click on Capture Full Page: the page in Portrait Mode.
        case capturePortrait
        case clearCache
        case clearCookies
        case allSiteSettings
        /// The connection's certificate in the system's certificate panel.
        case showCertificate
        case reader
        case summarize
        case notifyMe
        case darkMode
        case videoViewer
        case describeBoost
    }

    // MARK: Private

    private struct PageAction {
        let symbol: String
        let title: String
        let identifier: String
        let action: Action?
        let isAvailable: @MainActor (BrowserChromeModel) -> Bool
    }

    var onManage: () -> Void = {}
    var onAdd: () -> Void = {}
    var onSelectExtension: (String) -> Void = { _ in }
    var menuForExtension: (BrowserExtension) -> NSMenu = { _ in NSMenu() }
    /// Page actions that close the popover first.
    var onAction: (Action) -> Void = { _ in }
    /// The content grew or shrank, with a Boost or a site setting that came or went.
    var onContentSizeChange: (NSSize) -> Void = { _ in }

    private let model: BrowserChromeModel
    private let root = BrowserNativeSurface()
    private let extensionsHeading = BrowserNativeControls.label(
        BrowserStrings.extensionsSectionTitle,
        size: 13,
        weight: .semibold,
    )
    private let settingsHeading = BrowserNativeControls.label(
        BrowserStrings.siteControlSettingsSection,
        size: 13,
        weight: .semibold,
    )
    private let boostsHeading = BrowserNativeControls.label(
        BrowserStrings.siteControlBoosts,
        size: 13,
        weight: .semibold,
    )
    /// A row per Boost of the site, in the order they were made.
    private var boostRows = [BrowserSiteBoostRowView]()
    private let manage = BrowserActionButton(BrowserStrings.extensionsManageAction, action: {})
    private let divider = BrowserNativeSurface()
    private let security = BrowserNativePressableView()
    private let securityIcon = NSImageView()
    private let securityLabel = BrowserNativeControls.label("", size: 12, weight: .medium, color: .secondaryLabelColor)
    private let more = BrowserSiteControlButton(symbol: "ellipsis", lightness: 0.21)
    private var actionButtons = [BrowserSiteControlButton]()
    private var tiles = [String: BrowserNativeExtensionButton]()
    private var settingViews = [BrowserSiteSettingRowView]()
    private var siteSettings = [BrowserSiteSettingRow]()
    private var siteSettingsURLString = ""
    /// Model changes refresh the panel once per run loop pass.
    private var coalescedRefresh: BrowserCoalescedRefresh?

    private let pageActions: [PageAction] = [
        PageAction(
            symbol: "square.and.arrow.up",
            title: BrowserStrings.siteControlShare,
            identifier: "share",
            action: nil,
        ) { _ in true },
        PageAction(
            symbol: "paintbrush.pointed",
            title: BrowserStrings.siteControlNewBoost,
            identifier: "boost",
            action: .editBoost,
        ) {
            $0.canEditBoost
        },
        PageAction(
            symbol: "camera.viewfinder",
            title: BrowserStrings.siteControlCapture,
            identifier: "capture",
            action: .capture,
        ) {
            $0.canCaptureArea
        },
        PageAction(
            symbol: "rectangle.dashed.and.paperclip",
            title: BrowserStrings.siteCaptureFullPageAction,
            identifier: "capture-full-page",
            action: .captureFullPage,
        ) { _ in true },
    ]

    /// Reader, Dark Mode, Summarize and Notify Me, the row under the page actions.
    /// Hiding items lives in the Boost editor's Zap.
    private let toolActions: [PageAction] = [
        PageAction(
            symbol: "doc.plaintext",
            title: BrowserStrings.menuToggleReader,
            identifier: "reader",
            action: .reader,
        ) { $0.canUsePageTools },
        PageAction(
            symbol: "moon",
            title: BrowserStrings.menuToggleSiteDarkMode,
            identifier: "dark-mode",
            action: .darkMode,
        ) { $0.canToggleSiteDarkMode },
        PageAction(
            symbol: "sparkles.rectangle.stack",
            title: BrowserStrings.menuSummarizePage,
            identifier: "summarize",
            action: .summarize,
        ) { $0.canUsePageTools },
        PageAction(
            symbol: "bell.badge",
            title: BrowserStrings.menuWatchPage,
            identifier: "notify-me",
            action: .notifyMe,
        ) { $0.canUsePageTools && !$0.isIncognito },
    ]
    private var toolButtons = [BrowserSiteControlButton]()

    init(model: BrowserChromeModel) { self.model = model
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func loadView() {
        view = root
        root.setAccessibilityElement(true)
        root.setAccessibilityRole(.group)
        root.setAccessibilityIdentifier("browser.extensions.control-center")
        for (index, action) in pageActions.enumerated() {
            let button = BrowserSiteControlButton(symbol: action.symbol)
            button.tooltipTitle = action.title
            button.setAccessibilityLabel(action.title)
            button.setAccessibilityIdentifier("browser.site-control.\(action.identifier)")
            button.onClick = { [weak self, weak button] event in
                guard let self else { return }
                let option = (event?.modifierFlags ?? NSEvent.modifierFlags).contains(.option)
                if index == 0, let button {
                    share(from: button)
                } else if action.action == .captureFullPage, option {
                    onAction(.capturePortrait)
                } else if let mapped = action.action {
                    onAction(mapped)
                }
            }
            actionButtons.append(button)
            root.addSubview(button)
        }
        for action in toolActions {
            let button = BrowserSiteControlButton(symbol: action.symbol)
            button.tooltipTitle = action.title
            button.setAccessibilityLabel(action.title)
            button.setAccessibilityIdentifier("browser.site-control.\(action.identifier)")
            button.onClick = { [weak self] _ in
                if let mapped = action.action { self?.onAction(mapped) }
            }
            toolButtons.append(button)
            root.addSubview(button)
        }
        root.addSubview(extensionsHeading)
        root.addSubview(manage)
        manage.isBordered = false
        manage.bezelStyle = .inline
        manage.font = .systemFont(ofSize: 12, weight: .medium)
        manage.contentTintColor = .linkColor
        manage.setAccessibilityIdentifier("browser.extensions.manage")
        manage.onAction = { [weak self] in self?.onManage() }
        root.addSubview(boostsHeading)
        root.addSubview(settingsHeading)
        root.addSubview(divider)
        divider.fillColor = .separatorColor
        root.addSubview(security)
        security.setAccessibilityIdentifier("browser.site-control.security")
        security.fillColor = .quaternaryLabelColor
        security.cornerRadius = 8
        security.addSubview(securityIcon)
        security.addSubview(securityLabel)
        security.onClick = { [weak self] _ in self?.onAction(.showCertificate) }
        securityIcon.symbolConfiguration = .init(pointSize: 11, weight: .semibold)
        more.cornerRadius = BrowserChromeLayout.siteControlItemHeight / 2
        more.tooltipTitle = BrowserStrings.siteControlMore
        more.setAccessibilityLabel(BrowserStrings.siteControlMore)
        more.setAccessibilityIdentifier("browser.site-control.more")
        more.onClick = { [weak self] _ in self?.showMoreMenu() }
        root.addSubview(more)
        let changes = BrowserCoalescedRefresh { [weak self] in self?.refresh() }
        changes.observe([
            model.objectWillChange.eraseToAnyPublisher(),
            model.userPreferencesStore.objectWillChange.eraseToAnyPublisher(),
        ])
        coalescedRefresh = changes
        reloadSiteSettings()
    }

    /// Reads the site's settings again, as the popover opens or after a change.
    func reloadSiteSettings() {
        guard isViewLoaded else { return }
        loadSiteSettings()
        refresh()
    }

    func refresh() {
        guard isViewLoaded else { return }
        let padding = BrowserChromeLayout.siteControlPopoverPadding
        let spacing = BrowserChromeLayout.siteControlPopoverSpacing
        let width = BrowserChromeLayout.siteControlPopoverWidth
        let content = width - padding * 2
        let tab = model.currentTab
        let itemHeight = BrowserChromeLayout.siteControlItemHeight
        var y = padding - 1

        // Page actions, four across.
        let actionGap: CGFloat = 8
        let actionWidth = (content - actionGap * CGFloat(pageActions.count - 1)) / CGFloat(pageActions.count)
        for (index, button) in actionButtons.enumerated() {
            button.frame = NSRect(
                x: padding + CGFloat(index) * (actionWidth + actionGap),
                y: y,
                width: actionWidth,
                height: itemHeight,
            )
            button.isInteractionEnabled = tab != nil && pageActions[index].isAvailable(model)
            button.alphaValue = button.isInteractionEnabled ? 1 : 0.4
        }
        y += itemHeight + actionGap
        let toolWidth = (content - actionGap * CGFloat(toolActions.count - 1)) / CGFloat(toolActions.count)
        for (index, button) in toolButtons.enumerated() {
            button.frame = NSRect(
                x: padding + CGFloat(index) * (toolWidth + actionGap),
                y: y,
                width: toolWidth,
                height: itemHeight,
            )
            button.isInteractionEnabled = tab != nil && toolActions[index].isAvailable(model)
            button.alphaValue = button.isInteractionEnabled ? 1 : 0.4
            button.isSelected = toolActions[index].action == .reader && model.isReaderShown
                || toolActions[index].action == .darkMode && model.isSiteDarkModeOn
                || toolActions[index].action == .notifyMe && model.isCurrentPageWatched
        }
        y += itemHeight + spacing

        // Extensions, wrapping four to a row.
        extensionsHeading.frame = NSRect(x: padding, y: y, width: 170, height: 18)
        let manageWidth = ceil(manage.intrinsicContentSize.width)
        manage.frame = NSRect(x: width - padding - manageWidth, y: y - 2, width: manageWidth, height: 22)
        y += 18 + 8
        let items = BrowserExtensionControlCenterModel.gridItems(for: model.browserExtensions)
        let ids = Set(items.map(\.id))
        for id in Set(tiles.keys).subtracting(ids) {
            tiles.removeValue(forKey: id)?.removeFromSuperview()
        }
        let tileSize = BrowserChromeLayout.extensionTileSize
        let tileGap = BrowserChromeLayout.extensionGridSpacing
        let columns = max(Int((content + tileGap) / (tileSize + tileGap)), 1)
        for (index, item) in items.enumerated() {
            let tile = tiles[item.id] ?? BrowserNativeExtensionButton(tile: true)
            if tiles[item.id] == nil {
                tiles[item.id] = tile
                root.addSubview(tile)
            }
            switch item.kind {
            case .installed(let browserExtension):
                tile.update(browserExtension)
                tile.onClick = { [weak self] _ in self?.onSelectExtension(browserExtension.id) }
                tile.menuProvider = { [weak self] in self?.menuForExtension(browserExtension) ?? NSMenu() }
            case .add:
                tile.update(nil)
                tile.onClick = { [weak self] _ in self?.onAdd() }
                tile.menuProvider = nil
            }
            tile.frame = NSRect(
                x: padding + CGFloat(index % columns) * (tileSize + tileGap),
                y: y + CGFloat(index / columns) * (itemHeight + tileGap),
                width: tileSize,
                height: itemHeight,
            )
        }
        let rows = (items.count + columns - 1) / columns
        y += CGFloat(rows) * itemHeight + CGFloat(max(rows - 1, 0)) * tileGap

        // The site's Boosts: a click turns one on or off, its arrow edits it.
        let boosts = model.isIncognito ? [] : model.currentSiteBoosts
        boostsHeading.isHidden = boosts.isEmpty
        while boostRows.count < boosts.count {
            let row = BrowserSiteBoostRowView()
            root.addSubview(row)
            boostRows.append(row)
        }
        while boostRows.count > boosts.count {
            boostRows.removeLast().removeFromSuperview()
        }
        if !boosts.isEmpty {
            y += spacing + 6
            boostsHeading.frame = NSRect(x: padding, y: y, width: content, height: 18)
            y += 18 + 6
            let rowHeight = BrowserChromeLayout.siteControlSettingRowHeight
            for (row, boost) in zip(boostRows, boosts) {
                let id = boost.syncID
                row.boostID = id
                row.onClick = { [weak model] _ in
                    guard let model, let boost = model.userPreferencesStore.boosts.boost(id: id) else { return }
                    model.setBoostEnabled(id: id, !boost.isEnabled)
                }
                row.onEdit = { [weak self] in self?.onAction(.editSiteBoost(id)) }
                row.update(boost)
                row.frame = NSRect(x: padding - 4, y: y, width: content + 8, height: rowHeight)
                y += rowHeight
            }
        }

        // The site's settings that differ from the defaults.
        // The rows and their menus belong to one site; a page that moves to
        // another origin while the popover is open shows that site's own.
        if BrowserSitePermissionRequest.origin(ofURLString: tab?.urlString ?? "")
            != BrowserSitePermissionRequest.origin(ofURLString: siteSettingsURLString)
        {
            loadSiteSettings()
        }
        settingsHeading.isHidden = siteSettings.isEmpty
        let rowViews = settingRows(for: siteSettings, urlString: siteSettingsURLString)
        if !siteSettings.isEmpty {
            y += spacing + 6
            settingsHeading.frame = NSRect(x: padding, y: y, width: content, height: 18)
            y += 18 + 6
            let rowHeight = BrowserChromeLayout.siteControlSettingRowHeight
            for row in rowViews {
                row.frame = NSRect(x: padding - 4, y: y, width: content + 8, height: rowHeight)
                y += rowHeight
            }
        }

        // Connection and site tools.
        y += spacing / 2
        divider.frame = NSRect(x: padding, y: y, width: content, height: 1)
        y += 1 + spacing / 2
        // The engine's view of the connection: a certificate error or other danger in red, plain http in gray.
        let pageSecurity = tab?.security ?? .none
        security.isHidden = pageSecurity == .none
        let secure = pageSecurity == .secure
        let dangerous = pageSecurity == .dangerous
        securityIcon.image = NSImage(
            systemSymbolName: secure ? "lock.fill" : dangerous ? "lock.slash.fill" : "lock.open",
            accessibilityDescription: nil,
        )
        securityIcon.contentTintColor = dangerous ? .systemRed : .secondaryLabelColor
        securityLabel.textColor = dangerous ? .systemRed : .secondaryLabelColor
        securityLabel.stringValue = secure ? BrowserStrings.siteControlSecure : BrowserStrings.siteControlNotSecure
        // The fitting size counts the cell's inset around the text; the intrinsic width alone cut its last letter.
        let labelWidth = ceil(securityLabel.fittingSize.width)
        security.frame = NSRect(x: padding, y: y, width: labelWidth + 36, height: itemHeight)
        securityIcon.frame = NSRect(x: 9, y: (itemHeight - 14) / 2, width: 14, height: 14)
        securityLabel.frame = NSRect(x: 27, y: (itemHeight - 16) / 2, width: labelWidth, height: 16)
        security.setAccessibilityLabel(securityLabel.stringValue)
        // A certificate the page was shown despite its error opens in the panel too.
        security.isInteractionEnabled = secure || dangerous
        security.setAccessibilityRole(security.isInteractionEnabled ? .button : .staticText)
        more.frame = NSRect(x: width - padding - itemHeight, y: y, width: itemHeight, height: itemHeight)
        more.isInteractionEnabled = tab != nil
        y += itemHeight + padding - 1

        let size = NSSize(width: width, height: y)
        let didResize = size != preferredContentSize
        preferredContentSize = size
        // The popover offsets its content past the arrow; only the size is ours.
        view.setFrameSize(size)
        if didResize {
            onContentSizeChange(size)
        }
    }

    private func settingRows(for rows: [BrowserSiteSettingRow], urlString: String) -> [BrowserSiteSettingRowView] {
        while settingViews.count < rows.count {
            let view = BrowserSiteSettingRowView()
            settingViews.append(view)
            root.addSubview(view)
        }
        for (index, view) in settingViews.enumerated() {
            guard rows.indices.contains(index) else {
                view.isHidden = true
                continue
            }
            let row = rows[index]
            view.isHidden = false
            view.update(row)
            view.onClick = { [weak self, weak view] _ in
                guard let self, let view else { return }
                let menu = settingMenu(for: row, urlString: urlString)
                menu.popUp(positioning: nil, at: NSPoint(x: view.bounds.maxX - 8, y: view.bounds.midY), in: view)
            }
        }
        return Array(settingViews.prefix(rows.count))
    }

    private func loadSiteSettings() {
        siteSettingsURLString = model.currentTab?.urlString ?? ""
        siteSettings = model.siteSettingRows(forURLString: siteSettingsURLString)
    }

    private func settingMenu(for row: BrowserSiteSettingRow, urlString: String) -> NSMenu {
        let menu = BrowserNativeMenus.menu()
        for value in row.kind.choices {
            let item = BrowserNativeMenus.add(row.kind.menuTitle(for: value), to: menu) { [weak self] in
                guard let self else { return }
                model.setSiteSetting(row.kind, value: value, forURLString: urlString)
                reloadSiteSettings()
            }
            item.state = value == row.value || (value == .ask && row.value == .default) ? .on : .off
        }
        menu.addItem(.separator())
        BrowserNativeMenus.add(BrowserStrings.siteControlAllSiteSettings, to: menu) { [weak self] in
            self?.onAction(.allSiteSettings)
        }
        return menu
    }

    private func showMoreMenu() {
        let menu = BrowserNativeMenus.menu()
        BrowserNativeMenus
            .add(BrowserStrings.siteControlClearCache, to: menu, enabled: model.canReload) { [weak self] in
                self?.onAction(.clearCache)
            }
        BrowserNativeMenus
            .add(BrowserStrings.siteControlClearCookies, to: menu, enabled: model.canReload) { [weak self] in
                self?.onAction(.clearCookies)
            }
        menu.addItem(.separator())
        if model.canToggleDeveloperMode {
            BrowserNativeMenus.add(
                model.isDeveloperModeOn
                    ? BrowserStrings.menuTurnOffDeveloperMode
                    : BrowserStrings.menuTurnOnDeveloperMode,
                to: menu,
            ) { [weak model] in model?.toggleDeveloperMode() }
            if model.isDeveloperModeOn {
                let format = BrowserNativeMenus.add(BrowserStrings.developerFormatJSON, to: menu) { [weak model] in
                    model?.toggleFormatsJSON()
                }
                format.state = model.userPreferencesStore.formatsJSON ? .on : .off
            }
        }
        if !model.isIncognito {
            BrowserNativeMenus
                .add(BrowserStrings.siteControlManageBoosts, to: menu, enabled: model.canViewBoosts) { [weak self] in
                    self?.onAction(.manageBoosts)
                }
            BrowserNativeMenus.add(BrowserStrings.siteControlNewBoostMenu, to: menu, enabled: model.canEditBoost) {
                [weak self] in self?.onAction(.newBoost)
            }
            BrowserNativeMenus.add(BrowserStrings.menuDescribeBoost, to: menu, enabled: model.canEditBoost) {
                [weak self] in self?.onAction(.describeBoost)
            }
        }
        menu.addItem(.separator())
        BrowserNativeMenus.add(BrowserStrings.menuToggleVideoViewer, to: menu, enabled: model.canUsePageTools) {
            [weak self] in self?.onAction(.videoViewer)
        }
        BrowserNativeMenus.add(BrowserStrings.extensionsManageAction, to: menu) { [weak self] in self?.onManage() }
        BrowserNativeMenus.add(BrowserStrings.extensionsAddAction, to: menu) { [weak self] in self?.onAdd() }
        menu.addItem(.separator())
        let isWeb = model.currentTab
            .flatMap { BrowserSitePermissionRequest.origin(ofURLString: $0.urlString) }?
            .hasPrefix("http") == true
        BrowserNativeMenus.add(BrowserStrings.siteControlAllSiteSettings, to: menu, enabled: isWeb) { [weak self] in
            self?.onAction(.allSiteSettings)
        }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: more.bounds.maxY + 4), in: more)
    }

    private func share(from button: NSView) {
        guard let tab = model.currentTab else { return }
        let items: [Any] = tab.pageURL.map { [$0] } ?? [NSString(string: tab.urlString)]
        NSSharingServicePicker(items: items).show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
    }
}

// MARK: - BrowserSiteControlButton

/// An icon button of the site control center.
final class BrowserSiteControlButton: BrowserNativePressableView {
    // MARK: Internal

    /// On, as Reader on the page: the key takes the accent color.
    var isSelected = false {
        didSet {
            if isSelected != oldValue {
                interactionChanged()
            }
        }
    }

    // MARK: Private

    private let icon = NSImageView()
    private let restingFill: NSColor

    /// Dark keys over the popover's color; "…" is a lighter one.
    init(symbol: String, lightness: CGFloat = 0.1) {
        self.restingFill = NSColor(white: lightness, alpha: 0.92)
        super.init(frame: .zero)
        cornerRadius = 8
        // A keycap: a faint light rim and a short shadow below.
        strokeColor = NSColor(white: 1, alpha: 0.09)
        strokeWidth = 1
        wantsLayer = true
        shadow = {
            let shadow = NSShadow()
            shadow.shadowColor = NSColor.black.withAlphaComponent(0.35)
            shadow.shadowOffset = NSSize(width: 0, height: -1)
            shadow.shadowBlurRadius = 2
            return shadow
        }()
        addSubview(icon)
        icon.image = NSImage(systemSymbolName: symbol, accessibilityDescription: nil)?
            .withSymbolConfiguration(.init(pointSize: 14, weight: .medium))
        icon.contentTintColor = .labelColor
        icon.setAccessibilityElement(false)
        interactionChanged()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    override func interactionChanged() {
        super.interactionChanged()
        let resting = isSelected ? NSColor.controlAccentColor : restingFill
        fillColor = isHovered && isInteractionEnabled
            ? resting.blended(withFraction: 0.12, of: .white) ?? resting
            : resting
        icon.contentTintColor = isSelected ? .white : .labelColor
    }

    override func layout() {
        super.layout()
        icon.frame = NSRect(x: (bounds.width - 18) / 2, y: (bounds.height - 18) / 2, width: 18, height: 18)
    }
}

// MARK: - BrowserSiteSettingRowView

/// One of the site's settings: icon, name and value; a click offers the
/// other values.
final class BrowserSiteSettingRowView: BrowserNativePressableView {
    // MARK: Private

    private let badge = BrowserNativeSurface()
    private let icon = NSImageView()
    private let title = BrowserNativeControls.label("", size: 13, weight: .medium)
    private let value = BrowserNativeControls.label("", size: 11, color: .secondaryLabelColor)

    override init(frame: NSRect) {
        super.init(frame: frame)
        cornerRadius = 8
        badge.cornerRadius = 16
        badge.fillColor = Self.badgeFill(active: false)
        badge.addSubview(icon)
        icon.symbolConfiguration = .init(pointSize: 13, weight: .semibold)
        // A dark glyph cut into a light badge, as the popover shows through.
        icon.contentTintColor = NSColor(white: 0.13, alpha: 1)
        for view in [badge, title, value] as [NSView] {
            view.setAccessibilityElement(false)
            addSubview(view)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    override func interactionChanged() {
        super.interactionChanged()
        fillColor = isHovered ? .quaternaryLabelColor.withAlphaComponent(0.5) : .clear
    }

    override func layout() {
        super.layout()
        badge.frame = NSRect(x: 4, y: (bounds.height - 32) / 2, width: 32, height: 32)
        icon.frame = NSRect(x: 7, y: 7, width: 18, height: 18)
        title.frame = NSRect(x: 44, y: bounds.height / 2 - 17, width: bounds.width - 48, height: 17)
        value.frame = NSRect(x: 44, y: bounds.height / 2, width: bounds.width - 48, height: 15)
    }

    /// A setting that is on or allowed has a white badge; one that is off or
    /// blocked a faint one.
    static func badgeFill(active: Bool) -> NSColor {
        NSColor(white: 1, alpha: active ? 0.94 : 0.32)
    }

    func update(_ row: BrowserSiteSettingRow) {
        // The blocker is on when it blocks.
        let active = row.kind == .contentBlocking ? row.value == .block : [.on, .allow].contains(row.value)
        badge.fillColor = Self.badgeFill(active: active)
        icon.image = NSImage(systemSymbolName: row.kind.systemImageName, accessibilityDescription: nil)
        title.stringValue = row.kind.title
        value.stringValue = row.value.title
        setAccessibilityLabel("\(row.kind.title), \(row.value.title)")
        setAccessibilityIdentifier("browser.site-control.setting.\(row.kind.rawValue)")
    }
}

// MARK: - BrowserSiteBoostRowView

/// The site's Boost in the site control center: a brush badge that is white
/// while the Boost is on, its name and state, and an arrow that edits it.
final class BrowserSiteBoostRowView: BrowserNativePressableView {
    // MARK: Internal

    var onEdit: () -> Void = {}
    /// The Boost the row shows, which names the row and its arrow for accessibility.
    var boostID = "" {
        didSet {
            setAccessibilityIdentifier("browser.site-control.boost-row.\(boostID)")
            edit.setAccessibilityIdentifier("browser.site-control.boost-edit.\(boostID)")
        }
    }

    // MARK: Private

    private let badge = BrowserNativeSurface()
    private let icon = NSImageView()
    private let title = BrowserNativeControls.label("", size: 13, weight: .medium)
    private let value = BrowserNativeControls.label("", size: 11, color: .secondaryLabelColor)
    private let edit = BrowserSiteControlButton(symbol: "chevron.right", lightness: 0.21)

    override init(frame: NSRect) {
        super.init(frame: frame)
        cornerRadius = 8
        badge.cornerRadius = 16
        badge.addSubview(icon)
        icon.image = NSImage(systemSymbolName: "paintbrush.pointed.fill", accessibilityDescription: nil)
        icon.symbolConfiguration = .init(pointSize: 13, weight: .semibold)
        icon.contentTintColor = NSColor(white: 0.13, alpha: 1)
        for view in [badge, title, value] as [NSView] {
            view.setAccessibilityElement(false)
            addSubview(view)
        }
        edit.cornerRadius = 12
        edit.tooltipTitle = BrowserStrings.boostEdit
        edit.setAccessibilityLabel(BrowserStrings.boostEdit)
        edit.onClick = { [weak self] _ in self?.onEdit() }
        addSubview(edit)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    // MARK: Internal

    override func interactionChanged() {
        super.interactionChanged()
        fillColor = isHovered ? .quaternaryLabelColor.withAlphaComponent(0.5) : .clear
    }

    override func layout() {
        super.layout()
        badge.frame = NSRect(x: 4, y: (bounds.height - 32) / 2, width: 32, height: 32)
        icon.frame = NSRect(x: 7, y: 7, width: 18, height: 18)
        edit.frame = NSRect(x: bounds.width - 4 - 24, y: (bounds.height - 24) / 2, width: 24, height: 24)
        let textWidth = max(bounds.width - 48 - 32, 0)
        title.frame = NSRect(x: 44, y: bounds.height / 2 - 17, width: textWidth, height: 17)
        value.frame = NSRect(x: 44, y: bounds.height / 2, width: textWidth, height: 15)
    }

    func update(_ boost: BrowserBoost) {
        badge.fillColor = BrowserSiteSettingRowView.badgeFill(active: boost.isEnabled)
        title.stringValue = boost.displayTitle(defaultTitle: BrowserStrings.boostDefaultTitle)
        value.stringValue = boost.isEnabled ? BrowserStrings.boostStateOn : BrowserStrings.boostStateOff
        setAccessibilityRole(.checkBox)
        setAccessibilityLabel(title.stringValue)
        setAccessibilityValue(NSNumber(value: boost.isEnabled ? 1 : 0))
    }
}
