// BrowserMobilePhoneSettingsViewController.swift

import UIKit
import WebKit

// MARK: - BrowserMobileSearchEngineSetting

/// The search engine typed searches go to, kept for the app.
enum BrowserMobileSearchEngineSetting {
    private static let key = "BrowserMobileSettings.searchEngine"

    static func current(_ defaults: UserDefaults = .standard) -> BrowserSearchEngine {
        defaults.string(forKey: key).flatMap(BrowserSearchEngine.init(rawValue:)) ?? .google
    }

    static func set(_ engine: BrowserSearchEngine, defaults: UserDefaults = .standard) {
        defaults.set(engine.rawValue, forKey: key)
    }
}

// MARK: - BrowserMobileAutoOpenKeyboardSetting

/// Whether a launch opens the search field with its keyboard up, over the last tab.
enum BrowserMobileAutoOpenKeyboardSetting {
    private static let key = "BrowserMobileSettings.autoOpenKeyboard"

    static func isOn(_ defaults: UserDefaults = .standard) -> Bool {
        defaults.object(forKey: key) as? Bool ?? true
    }

    static func set(_ on: Bool, defaults: UserDefaults = .standard) {
        defaults.set(on, forKey: key)
    }
}

// MARK: - BrowserMobileSystemPlayerSetting

/// Whether videos always go full screen in the system player. Otherwise a
/// window as wide as an iPad's lets a site's own player fill the screen.
enum BrowserMobileSystemPlayerSetting {
    static let didChangeNotification = Notification.Name("BrowserMobileSystemPlayerSetting.didChange")

    private static let key = "BrowserMobileSettings.alwaysSystemPlayer"

    static func isOn(_ defaults: UserDefaults = .standard) -> Bool {
        defaults.bool(forKey: key)
    }

    static func set(_ on: Bool, defaults: UserDefaults = .standard) {
        defaults.set(on, forKey: key)
        NotificationCenter.default.post(name: didChangeNotification, object: nil)
    }

    /// Sites' players fill the screen only in a regular-width window: an
    /// iPad, or an iPhone Duo open; a phone's narrow window keeps the system player.
    static func allowsSitePlayer(horizontalSizeClass: UIUserInterfaceSizeClass, defaults: UserDefaults = .standard)
        -> Bool
    {
        horizontalSizeClass == .regular && !isOn(defaults)
    }
}

// MARK: - BrowserMobileAppLinksSetting

/// Whether a tapped link to another site opens in the app that claims it
/// (a universal link) instead of the tab.
enum BrowserMobileAppLinksSetting {
    private static let key = "BrowserMobileSettings.opensAppLinksInApps"

    static func opensInApps(_ defaults: UserDefaults = .standard) -> Bool {
        defaults.object(forKey: key) as? Bool ?? true
    }

    static func set(_ inApps: Bool, defaults: UserDefaults = .standard) {
        defaults.set(inApps, forKey: key)
    }

    /// A tap on a web link that leaves the page's site, or a page's script
    /// run by that tap (an Open in App button); navigation within a site,
    /// typed addresses and redirects a page starts by itself stay in the tab.
    static func mayOpenInApp(_ url: URL?, from page: URL?, isUserAction: Bool, isMainFrame: Bool) -> Bool {
        guard isUserAction, isMainFrame, let url, url.scheme?.lowercased() == "https",
              let host = url.host?.lowercased() else { return false }
        let pageHost = page?.host?.lowercased()
        return host != pageHost
    }
}

/// Settings from the bar's gear on every device:
/// Downloads and Archive, the blocker, the search engine and website data,
/// then the account and the licenses.
// MARK: - BrowserMobileDefaultBrowser

/// OpenArc as the system's default browser, which needs Apple's
/// `com.apple.developer.web-browser` entitlement; `OPENARC_DEFAULT_BROWSER`
/// says the build has it.
enum BrowserMobileDefaultBrowser {
    static var isAvailable: Bool {
        Bundle.main.object(forInfoDictionaryKey: "OpenArcDefaultBrowser") as? String == "YES"
    }

    /// Whether OpenArc opens the web links of other apps. The system limits how
    /// often an app may ask; a refused check reads as no.
    @MainActor static func isDefault() -> Bool {
        guard #available(iOS 18.2,*) else { return false }
        return (try? UIApplication.shared.isDefault(.webBrowser)) ?? false
    }

    /// Opens Settings ▸ Apps ▸ Default Apps, where the browser is picked; the
    /// app's own Settings page has no such row.
    @MainActor static func openSystemSettings() {
        let path: String =
            if #available(iOS 18.3,*) {
                UIApplication.openDefaultApplicationsSettingsURLString
            } else {
                UIApplication.openSettingsURLString
            }
        guard let url = URL(string: path) else { return }
        UIApplication.shared.open(url)
    }
}

// MARK: - BrowserMobileSupport

/// Where Settings sends questions and the legal pages.
enum BrowserMobileSupport {
    static let address = "support@openarcbrowser.app"
    static let privacyPolicyURL = URL(string: "https://openarcbrowser.app/privacy/")!
    static let termsURL = URL(string: "https://openarcbrowser.app/terms/")!

    /// A new email to the team, its subject naming the app's version and the
    /// device, so a reply needs no questions about them.
    @MainActor static func contactURL(
        version: String = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "",
        build: String = Bundle.main.infoDictionary?["CFBundleVersion"] as? String ?? "",
        system: String = "\(UIDevice.current.systemName) \(UIDevice.current.systemVersion)",
    ) -> URL {
        var components = URLComponents()
        components.scheme = "mailto"
        components.path = address
        components.queryItems = [URLQueryItem(name: "subject", value: "OpenArc \(version) (\(build)), \(system)")]
        return components.url ?? URL(string: "mailto:\(address)")!
    }
}

// MARK: - BrowserMobilePhoneSettingsViewController

final class BrowserMobilePhoneSettingsViewController: UITableViewController {
    // MARK: Internal

    /// A page the page menu or an extension opens Settings on.
    enum Page {
        /// The installed extensions, or the page of the one with this ID.
        case extensions(id: String? = nil)
    }

    // MARK: Private

    private struct Row {
        let title: String
        var subtitle: String?
        let symbol: String
        let color: UIColor
        let id: String
        let isEnabled: Bool
        var value: String?
        var opensPage = true
        var toggle: UISwitch?
        var picker: (() -> UIMenu)?
        let action: () -> Void
    }

    /// A white symbol on a rounded square of the row's color.
    static let tileSide: CGFloat = 28

    private static let defaultBrowserRowID = "browser.settings.defaultBrowser"
    private static let archivalRowID = "browser.settings.archiveInactiveTabs"
    private static let exportRowID = "browser.settings.exportData"
    private static let layoutRowID = "browser.settings.tabLayout"
    private static let barRowID = "browser.settings.barStyle"
    private static let plusRowID = "browser.settings.plusMotion"
    private static let appLinksRowID = "browser.settings.appLinks"

    private static let whisperRowID = "browser.settings.whisper"

    private static var whisperValue: String {
        BrowserDictationKey.read()?.isEmpty == false
            ? String(mobile: "On")
            : String(mobile: "Off")
    }

    /// Pushes Downloads and Archive here unless the host shows them itself.
    var showDownloads: (() -> Void)?
    var showArchive: (() -> Void)?
    var didRestoreFromArchive: (() -> Void)?
    /// A link from Settings opened in a new tab, which is now the selected one.
    var didOpenTab: (() -> Void)?
    var defaults = UserDefaults.standard
    var websiteDataStore = WKWebsiteDataStore.default()

    private let workspace: BrowserMobileWorkspace
    private var rows = [[Row]]()
    private var pickerButtons = [String: UIButton]()
    private var tiles = [String: UIImage]()
    private let movingRecent = UISwitch()
    private let aiFirst = UISwitch()

    private var archivalLifetime: BrowserTemporaryTabLifetime? {
        workspace.automaticTabArchivalEnabled ? workspace.temporaryTabLifetime : nil
    }

    init(workspace: BrowserMobileWorkspace) {
        self.workspace = workspace
        super.init(style: .insetGrouped)
        title = String(mobile: "Settings")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    @available(iOS, deprecated: 17.0)
    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if #available(iOS 17, *) { return }
        tiles.removeAll()
        if isViewLoaded { tableView.reloadData() }
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        NotificationCenter.default.addObserver(
            self, selector: #selector(reloadLanguage), name: BrowserAppLanguage.didChange, object: nil,
        )
        tableView.accessibilityIdentifier = "browser.settingsList"
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "Row")
        tableView.rowHeight = 52
        tableView.estimatedRowHeight = 52
        if #available(iOS 17,*) {
            registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitDisplayScale.self]) {
                (controller: BrowserMobilePhoneSettingsViewController, _: UITraitCollection) in
                controller.tiles.removeAll()
                controller.tableView.reloadData()
            }
        }
        reloadLanguage()
    }

    override func numberOfSections(in _: UITableView) -> Int { rows.count }

    override func tableView(_: UITableView, titleForHeaderInSection section: Int) -> String? {
        rows[section].first?.id == "browser.settings.aiSearch" ? String(mobile: "AI") : nil
    }

    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int { rows[section].count }

    override func tableView(_ tableView: UITableView, heightForRowAt indexPath: IndexPath) -> CGFloat {
        let row = rows[indexPath.section][indexPath.row]
        return row.subtitle != nil || row.toggle != nil || row.picker != nil
            ? UITableView.automaticDimension
            : tableView.rowHeight
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let row = rows[indexPath.section][indexPath.row]
        let cell = tableView.dequeueReusableCell(withIdentifier: "Row", for: indexPath)
        // A plain cell draws a subtitle under the title and keeps the rows' icon and text columns.
        var content: UIListContentConfiguration = row.subtitle != nil || row.value == nil ? .cell() : .valueCell()
        content.text = row.title
        if row.toggle != nil || row.picker != nil {
            content.textProperties.numberOfLines = 0
            content.directionalLayoutMargins.top = 11
            content.directionalLayoutMargins.bottom = 11
        } else if row.value == nil {
            // "Privacy & Security" is longer than the row in some languages.
            content.textProperties.adjustsFontSizeToFitWidth = true
            content.textProperties.minimumScaleFactor = 0.8
        }
        content.secondaryText = row.subtitle ?? row.value
        if row.subtitle != nil {
            content.secondaryTextProperties.color = .secondaryLabel
            content.secondaryTextProperties.font = .preferredFont(forTextStyle: .caption1)
        }
        let tileKey = row.id + (row.isEnabled ? "" : ".disabled")
        if tiles[tileKey] == nil {
            tiles[tileKey] = Self.tile(symbol: row.symbol, color: row.isEnabled ? row.color : .systemGray)
        }
        content.image = tiles[tileKey]
        Self.layOutTile(in: &content)
        if row.opensPage { content.directionalLayoutMargins.trailing = 8 }
        content.textProperties.color = row.isEnabled ? .label : .secondaryLabel
        cell.contentConfiguration = content
        cell.accessoryType = row.opensPage ? .disclosureIndicator : .none
        if let picker = row.picker {
            var configuration = UIButton.Configuration.plain()
            if #available(iOS 16,*) { configuration.indicator = .popup }
            configuration.titleLineBreakMode = .byTruncatingTail
            configuration.baseForegroundColor = .secondaryLabel
            configuration.contentInsets = .zero
            let button = pickerButtons[row.id] ?? UIButton(configuration: configuration)
            pickerButtons[row.id] = button
            button.showsMenuAsPrimaryAction = true
            button.changesSelectionAsPrimaryAction = true
            button.menu = picker()
            button.isEnabled = row.isEnabled
            button.accessibilityLabel = row.title
            button.sizeToFit()
            button.frame.size.height = 44
            cell.accessoryView = button
        } else {
            cell.accessoryView = row.toggle
        }
        cell.accessibilityIdentifier = row.id
        cell.selectionStyle = row.isEnabled && row.toggle == nil && row.picker == nil
            ? .default
            : .none
        return cell
    }

    override func tableView(_: UITableView, titleForFooterInSection section: Int) -> String? {
        guard section == rows.count - 1 else { return nil }
        let info = Bundle.main.infoDictionary
        let version = info?["CFBundleShortVersionString"] as? String ?? ""
        let build = info?["CFBundleVersion"] as? String ?? ""
        return "OpenArc \(version) (\(build))"
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let row = rows[indexPath.section][indexPath.row]
        guard row.isEnabled else { return }
        if row.picker != nil {
            if #available(iOS 17.4,*) {
                (tableView.cellForRow(at: indexPath)?.accessoryView as? UIButton)?.performPrimaryAction()
            }
        } else {
            row.action()
        }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        navigationController?.setToolbarHidden(true, animated: animated)
        refreshDefaultBrowser()
        updateValue(
            BrowserMobileSummaries.signedIn ? String(mobile: "Signed In") : String(mobile: "Sign In"),
            ofRow: "browser.settings.chatAccount",
        )
        // Archive's own page sets the same timing.
        refreshPicker(Self.archivalRowID)
        updateSwitches()
        for choice in BrowserMobileChoiceList.Setting.allCases {
            updateValue(choice.selection(in: defaults).title, ofRow: "browser.settings." + choice.rawValue)
        }
    }

    /// Shares the open tabs' addresses through the share sheet.
    /// The tabs' addresses, one per line, leaving out private and blank tabs, chats and files.
    static func exportedURLs(_ tabs: [BrowserMobileTab]) -> String? {
        let urls = tabs.filter { !$0.isPrivate && $0.chatID == nil && $0.fileName == nil }
            .map(\.urlString)
            .filter { !$0.isEmpty && $0 != "about:blank" }
        return urls.isEmpty ? nil : urls.joined(separator: "\n")
    }

    /// Keeps a row's tile at full size, which the list cell otherwise shrinks to the title's line height.
    static func layOutTile(in content: inout UIListContentConfiguration) {
        content.imageProperties.maximumSize = CGSize(width: tileSide, height: tileSide)
        content.imageProperties.reservedLayoutSize = CGSize(width: tileSide, height: tileSide)
        content.imageToTextPadding = 12
        // The default vertical margins leave a fixed 52 pt row only 22 pt for the tile.
        content.directionalLayoutMargins.top = 8
        content.directionalLayoutMargins.bottom = 8
        content.directionalLayoutMargins.leading = 14
        content.directionalLayoutMargins.trailing = 16
        content.axesPreservingSuperviewLayoutMargins = []
    }

    private static func tile(symbol: String, color: UIColor) -> UIImage {
        let side = tileSide
        let glyph = UIImage(
            systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .medium),
        )?.withTintColor(.white, renderingMode: .alwaysOriginal)
        return UIGraphicsImageRenderer(size: CGSize(width: side, height: side)).image { _ in
            color.setFill()
            UIBezierPath(roundedRect: CGRect(x: 0, y: 0, width: side, height: side), cornerRadius: 7).fill()
            guard let glyph else { return }
            let scale = min(1, 19 / max(glyph.size.width, glyph.size.height))
            let size = CGSize(width: glyph.size.width * scale, height: glyph.size.height * scale)
            glyph.draw(in: CGRect(
                x: (side - size.width) / 2, y: (side - size.height) / 2, width: size.width, height: size.height,
            ))
        }
    }

    private static func archivalTitle(_ lifetime: BrowserTemporaryTabLifetime?) -> String {
        switch lifetime {
        case nil: BrowserStrings.settingsAutomaticArchivalNever
        case .twelveHours: String(mobile: "After 12 Hours")
        case .twentyFourHours: String(mobile: "After 1 Day")
        case .threeDays: String(mobile: "After 3 Days")
        case .sevenDays: String(mobile: "After 7 Days")
        case .thirtyDays: String(mobile: "After 30 Days")
        }
    }

    private static func appLinksTitle(inApps: Bool) -> String {
        inApps ? String(mobile: "Native App") : "OpenArc"
    }

    /// Opens one of the pages with Settings behind it.
    func show(_ page: Page, animated: Bool) {
        switch page {
        case .extensions(let id): showExtensions(id: id, animated: animated)
        }
    }

    /// Settings › Extensions, and over it the page of the extension with this ID, if it is installed; a store link
    /// closes Settings and opens in a new tab.
    func showExtensions(id: String? = nil, animated: Bool) {
        guard #available(iOS 18.4,*) else { return }
        let controller = BrowserMobileExtensionsViewController()
        controller.openURL = { [weak self] url in self?.openInNewTab(url) }
        navigationController?.setViewControllers([self, controller], animated: animated && id == nil)
        if id != nil { controller.show(id: id, animated: animated) }
    }

    private func updateSwitches() {
        movingRecent.isOn = BrowserMobileTabLayout.movesRecent(defaults)
        aiFirst.isEnabled = BrowserMobileAISearch.current(defaults) != .off
        aiFirst.isOn = aiFirst.isEnabled && defaults.bool(forKey: BrowserMobileAISearch.firstKey)
    }

    private func toggleRow(
        _ title: String,
        symbol: String,
        color: UIColor,
        key: String,
        toggle: UISwitch = UISwitch(),
    ) -> Row {
        toggle.isOn = defaults.bool(forKey: key)
        toggle.accessibilityIdentifier = key
        toggle.addAction(UIAction(identifier: .init(key)) { [weak toggle, defaults] _ in
            defaults.set(toggle?.isOn == true, forKey: key)
            if key != BrowserMobileAISearch.firstKey {
                NotificationCenter.default.post(name: BrowserMobileTabLayout.didChange, object: defaults)
            }
        }, for: .valueChanged)
        return .init(
            title: title,
            symbol: symbol,
            color: color,
            id: key,
            isEnabled: true,
            opensPage: false,
            toggle: toggle,
        ) {}
    }

    private func duoRows() -> [Row] {
        guard BrowserMobileTabLayout.isDuo else { return [] }
        return [
            toggleRow(
                String(mobile: "Desktop Sites When Unfolded"),
                symbol: "desktopcomputer",
                color: .systemBlue,
                key: BrowserMobileTabLayout.desktopKey,
            ),
            toggleRow(
                String(mobile: "Full Width"),
                symbol: "arrow.left.and.right",
                color: .systemTeal,
                key: BrowserMobileTabLayout.fullWidthKey,
            ),
        ]
    }

    @objc private func reloadLanguage() {
        title = String(mobile: "Settings")
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            title: String(mobile: "Done"), style: .plain,
            target: self, action: #selector(close),
        )
        navigationItem.rightBarButtonItem?.accessibilityIdentifier = "browser.settings.done"
        tableView.tableHeaderView = makeShortcuts()
        rows = [
            [
                .init(
                    title: String(mobile: "Privacy & Security"),
                    symbol: "hand.raised.fill",
                    color: .systemRed,
                    id: "browser.settings.globalSiteSettings",
                    isEnabled: true,
                ) { [weak self] in
                    guard let self else { return }
                    let controller = BrowserMobilePrivacySettings(style: .insetGrouped)
                    controller.store = websiteDataStore
                    controller.defaults = defaults
                    navigationController?.pushViewController(controller, animated: true)
                },
                .init(
                    title: String(mobile: "Extensions"),
                    symbol: "puzzlepiece.extension.fill",
                    color: .systemTeal,
                    id: "browser.settings.extensions",
                    isEnabled: true,
                ) { [weak self] in self?.showExtensions(animated: true) },
            ],
            [
                .init(
                    title: String(mobile: "Change App Icon"),
                    symbol: "app.badge.fill",
                    color: .systemBlue,
                    id: "browser.settings.appIcon",
                    isEnabled: UIApplication.shared.supportsAlternateIcons,
                    opensPage: false,
                ) { [weak self] in
                    guard let self else { return }
                    BrowserMobileAppIconViewController.present(from: self)
                },
                .init(
                    title: String(mobile: "Add to Home Screen"),
                    symbol: "apps.iphone",
                    color: .systemPurple,
                    id: "browser.settings.addToHomeScreen",
                    isEnabled: true,
                    opensPage: false,
                ) { [weak self] in
                    guard let self else { return }
                    BrowserMobileHomeScreenViewController.present(from: self)
                },
            ],
            [
                .init(
                    title: String(mobile: "Translation"),
                    symbol: "translate",
                    color: .systemBlue,
                    id: "browser.settings.translation",
                    isEnabled: true,
                ) { [weak self] in
                    guard let self, #available(iOS 18,*) else { return }
                    let vc = BrowserMobileTranslationSettings(style: .insetGrouped)
                    vc.defaults = defaults
                    navigationController?.pushViewController(vc, animated: true)
                },
                choiceRow(.searchEngine, symbol: "magnifyingglass", color: .systemBlue),
                .init(
                    title: BrowserStrings.settingsSiteSearchTitle,
                    symbol: "text.magnifyingglass",
                    color: .systemBlue,
                    id: "browser.settings.siteSearch",
                    isEnabled: true,
                ) { [weak self] in
                    guard let self else { return }
                    navigationController?.pushViewController(
                        BrowserMobileSiteSearchViewController(defaults: defaults),
                        animated: true,
                    )
                },
            ],
            [
                choiceRow(.aiSearch, symbol: "text.bubble.fill", color: .systemIndigo),
                toggleRow(
                    String(mobile: "Ask AI First"),
                    symbol: "sparkles",
                    color: .systemIndigo,
                    key: BrowserMobileAISearch.firstKey,
                    toggle: aiFirst,
                ),
                .init(
                    title: String(mobile: "Page Summaries"),
                    symbol: "text.quote",
                    color: .systemPurple,
                    id: "browser.settings.summaries",
                    isEnabled: true,
                ) { [weak self] in
                    self?.navigationController?.pushViewController(
                        BrowserMobileSummarySettings(style: .insetGrouped),
                        animated: true,
                    )
                },
                .init(
                    title: "ChatGPT",
                    symbol: "person.crop.circle",
                    color: .systemTeal,
                    id: "browser.settings.chatAccount",
                    isEnabled: true,
                    value: BrowserMobileSummaries.signedIn
                        ? String(mobile: "Signed In")
                        : String(mobile: "Sign In"),
                ) { [weak self] in
                    let account = BrowserMobileSummarySettings(style: .insetGrouped)
                    account.accountOnly = true
                    self?.navigationController?.pushViewController(account, animated: true)
                },
            ],
            [
                .init(
                    title: String(mobile: "Tab Layout"),
                    symbol: "square.grid.2x2.fill",
                    color: .systemTeal,
                    id: Self.layoutRowID,
                    isEnabled: true,
                    opensPage: false,
                    picker: { [weak self, defaults] in
                        let current = BrowserMobileTabLayout.current(defaults)
                        return UIMenu(
                            options: .singleSelection,
                            children: BrowserMobileTabLayout.allCases.map { layout in
                                UIAction(title: layout.title, state: layout == current ? .on : .off) { _ in
                                    layout.save(in: defaults)
                                    self?.refreshPicker(Self.layoutRowID)
                                    self?.updateSwitches()
                                }
                            },
                        )
                    },
                ) {},
                .init(
                    title: "Address Bar",
                    symbol: "platter.filled.bottom.iphone",
                    color: .systemBlue,
                    id: Self.barRowID,
                    isEnabled: true,
                    opensPage: false,
                    picker: { [weak self, defaults] in
                        let current = BrowserMobileBarStyle.current(defaults)
                        return UIMenu(
                            options: .singleSelection,
                            children: BrowserMobileBarStyle.allCases.map { style in
                                UIAction(title: style.title, state: style == current ? .on : .off) { _ in
                                    style.save(in: defaults)
                                    self?.refreshPicker(Self.barRowID)
                                }
                            },
                        )
                    },
                ) {},
                .init(
                    title: "New Tab in Tab View",
                    symbol: "plus",
                    color: .systemBlue,
                    id: Self.plusRowID,
                    isEnabled: true,
                    opensPage: false,
                    picker: { [weak self, defaults] in
                        let current = BrowserMobilePlusMotion.current(defaults)
                        return UIMenu(
                            options: .singleSelection,
                            children: BrowserMobilePlusMotion.allCases.map { motion in
                                UIAction(title: motion.title, state: motion == current ? .on : .off) { _ in
                                    motion.save(in: defaults)
                                    self?.refreshPicker(Self.plusRowID)
                                }
                            },
                        )
                    },
                ) {},
                toggleRow(
                    String(mobile: "Move Recent Tabs to End"),
                    symbol: "arrow.right.to.line",
                    color: .systemOrange,
                    key: BrowserMobileTabLayout.recentKey,
                    toggle: movingRecent,
                ),
                toggleRow(
                    String(mobile: "Fully Hide Bottom Bar on Scroll"),
                    symbol: "iphone.gen3",
                    color: .systemIndigo,
                    key: BrowserMobileTabLayout.hidesBarKey,
                ),
            ] + duoRows() + archivalRows(),
            [
                .init(
                    title: BrowserAppLanguage.title,
                    symbol: "globe",
                    color: .systemBlue,
                    id: "browser.settings.app-language",
                    isEnabled: true,
                    value: BrowserAppLanguage.name(BrowserAppLanguage.selected(defaults)),
                ) { [weak self] in
                    guard let self else { return }
                    navigationController?.pushViewController(
                        BrowserMobileAppLanguageViewController(defaults: defaults), animated: true,
                    )
                },
                .init(
                    title: String(mobile: "Voice Search"),
                    symbol: "character.bubble.fill",
                    color: .systemGreen,
                    id: "browser.settings.languages",
                    isEnabled: true,
                ) { [weak self] in
                    guard let self else { return }
                    navigationController?.pushViewController(
                        BrowserMobileLanguagesViewController(defaults: defaults), animated: true,
                    )
                },
            ],
            [
                .init(
                    title: String(mobile: "Auto-Open Keyboard"),
                    symbol: "keyboard.fill",
                    color: .systemYellow,
                    id: "browser.settings.autoOpenKeyboard",
                    isEnabled: true,
                    opensPage: false,
                    toggle: autoOpenSwitch(),
                ) {},
                .init(
                    title: String(mobile: "Always Use System Player"),
                    subtitle: String(mobile: "Videos fill the screen in the iOS player, not the site's"),
                    symbol: "play.rectangle.fill",
                    color: .systemIndigo,
                    id: "browser.settings.systemPlayer",
                    isEnabled: true,
                    opensPage: false,
                    toggle: systemPlayerSwitch(),
                ) {},
                .init(
                    title: String(mobile: "Adaptive Dark Mode"),
                    subtitle: String(mobile: "Light websites turn dark in Dark Mode"),
                    symbol: "moon.fill",
                    color: .systemPurple,
                    id: "browser.settings.adaptiveDarkMode",
                    isEnabled: true,
                    opensPage: false,
                    toggle: adaptiveDarkModeSwitch(),
                ) {},
                whisperRow(),
            ] + [
                appLinksRow(),
                .init(
                    title: String(mobile: "Clear Browsing Data…"),
                    symbol: "eraser.fill",
                    color: .systemRed,
                    id: "browser.settings.clearWebsiteData",
                    isEnabled: true,
                    opensPage: false,
                )
                    { [weak self] in self?.confirmClearWebsiteData() },
                .init(
                    title: String(mobile: "Export Data"),
                    subtitle: String(mobile: "Share your open tab URLs"),
                    symbol: "square.and.arrow.up",
                    color: .systemBlue,
                    id: Self.exportRowID,
                    isEnabled: true,
                    opensPage: false,
                )
                    { [weak self] in self?.exportTabURLs() },
            ],
        ]
        if #unavailable(iOS 18.4) { rows = rows.map { $0.filter { $0.id != "browser.settings.extensions" } } }
        if #unavailable(iOS 18) { rows = rows.map { $0.filter { $0.id != "browser.settings.translation" } } }
        if BrowserMobileDefaultBrowser.isAvailable {
            rows[1].insert(
                .init(
                    title: String(mobile: "Default Browser"),
                    symbol: "safari.fill",
                    color: .systemBlue,
                    id: Self.defaultBrowserRowID,
                    isEnabled: true,
                    value: BrowserMobileDefaultBrowser.isDefault() ? "OpenArc" : nil,
                ) { BrowserMobileDefaultBrowser.openSystemSettings() },
                at: 0,
            )
            NotificationCenter.default.addObserver(
                self, selector: #selector(refreshDefaultBrowser),
                name: UIApplication.didBecomeActiveNotification, object: nil,
            )
        }
        updateSwitches()
        if let session = workspace.syncSession {
            rows.append([
                .init(
                    title: String(mobile: "Account"),
                    symbol: "person.crop.circle.fill",
                    color: .systemIndigo,
                    id: "browser.settings.account",
                    isEnabled: true,
                ) { [weak self] in
                    self?.navigationController?.pushViewController(
                        BrowserMobileAccountViewController(session: session), animated: true,
                    )
                },
            ])
        }
        var about = [Row]()
        if BrowserMobileTipJar.isAvailable {
            about.append(.init(
                title: String(mobile: "Support OpenArc"),
                symbol: "heart.fill",
                color: .systemRed,
                id: "browser.settings.tips",
                isEnabled: true,
            ) { [weak self] in
                self?.navigationController?.pushViewController(BrowserMobileTipJarViewController(), animated: true)
            })
        }
        about += [
            .init(
                title: String(mobile: "Release Notes"), symbol: "newspaper.fill", color: .systemGray,
                id: "browser.settings.releaseNotes",
                isEnabled: true, opensPage: false,
            ) { [weak self] in self?.openInNewTab(URL(string: "https://openarcbrowser.app/releases/")!) },
            .init(
                title: String(mobile: "Rate OpenArc"),
                symbol: "star.fill",
                color: .systemGray,
                id: "browser.settings.rate",
                isEnabled: true,
                opensPage: false,
            ) {
                UIApplication.shared.open(BrowserMobileReview.url) { opened in
                    if opened { BrowserMobileReview().recordRequest() }
                }
            },
            .init(
                title: String(mobile: "Contact the Team"),
                symbol: "envelope.fill",
                color: .systemGray,
                id: "browser.settings.contact",
                isEnabled: true,
                opensPage: false,
            ) { UIApplication.shared.open(BrowserMobileSupport.contactURL()) },
            .init(
                title: String(mobile: "Show Onboarding"),
                symbol: "hand.wave.fill",
                color: .systemGray,
                id: "browser.settings.onboarding",
                isEnabled: true,
                opensPage: false,
            ) { [weak self] in self?.showOnboarding() },
            .init(
                title: String(mobile: "Privacy Policy"),
                symbol: "hand.raised.fill",
                color: .systemGray,
                id: "browser.settings.privacyPolicy",
                isEnabled: true,
                opensPage: false,
            ) { [weak self] in self?.openInNewTab(BrowserMobileSupport.privacyPolicyURL) },
            .init(
                title: String(mobile: "Terms of Use"),
                symbol: "doc.plaintext.fill",
                color: .systemGray,
                id: "browser.settings.terms",
                isEnabled: true,
                opensPage: false,
            ) { [weak self] in self?.openInNewTab(BrowserMobileSupport.termsURL) },
            .init(
                title: String(mobile: "Open Source Licenses"),
                symbol: "doc.text.fill",
                color: .systemGray,
                id: "browser.settings.licenses",
                isEnabled: true,
            )
                { [weak self] in self?.showLicenses() },
        ]
        rows.append(about)
        tableView.reloadData()
    }

    /// Closes Settings and opens the page in a new tab.
    private func openInNewTab(_ url: URL) {
        let workspace = workspace
        let opened = didOpenTab
        // An extension's page may be open under Settings, when its link led here.
        (navigationController?.view.window?.rootViewController ?? self).dismiss(animated: true) {
            workspace.openLinkInNewTab(url, inBackground: false)
            opened?()
        }
    }

    /// Closes Settings and shows the welcome over the browser.
    private func showOnboarding() {
        guard let host = navigationController?.presentingViewController ?? presentingViewController else { return }
        let defaults = defaults
        host.dismiss(animated: true) {
            BrowserMobileOnboardingViewController.present(over: host, defaults: defaults)
        }
    }

    @objc private func close() {
        dismiss(animated: true)
    }

    /// How long a Today tab stays open before Archive takes it, picked from a
    /// menu in place.
    private func archivalRows() -> [Row] {
        guard workspace.supportsArchive else { return [] }
        return [.init(
            title: String(mobile: "Archive Inactive Tabs"),
            symbol: "archivebox.fill",
            color: .systemPurple,
            id: Self.archivalRowID,
            isEnabled: workspace.canConfigureAutomaticTabArchival,
            opensPage: false,
            picker: { [weak self] in self?.archivalMenu() ?? UIMenu(children: []) },
        ) {}]
    }

    private func choiceRow(_ choice: BrowserMobileChoiceList.Setting, symbol: String, color: UIColor) -> Row {
        .init(
            title: choice.title,
            symbol: symbol,
            color: color,
            id: "browser.settings." + choice.rawValue,
            isEnabled: true,
            value: choice.selection(in: defaults).title,
        ) { [weak self] in
            guard let self else { return }
            navigationController?.pushViewController(
                BrowserMobileChoiceList(choice, defaults: defaults),
                animated: true,
            )
        }
    }

    private func archivalMenu() -> UIMenu {
        let current = archivalLifetime
        let choices: [BrowserTemporaryTabLifetime?] = [nil] + BrowserTemporaryTabLifetime.allCases
        return UIMenu(options: .singleSelection, children: choices.map { lifetime in
            UIAction(
                title: Self.archivalTitle(lifetime),
                identifier: .init("browser.settings.archiveInactiveTabs." + (lifetime?.rawValue ?? "off")),
                state: lifetime == current ? .on : .off,
            ) { [weak self] _ in
                guard let self else { return }
                workspace.setAutomaticTabArchival(lifetime: lifetime)
                refreshPicker(Self.archivalRowID)
            }
        })
    }

    /// Where a tapped link to a site with its own app opens, picked in place.
    private func appLinksRow() -> Row {
        .init(
            title: String(mobile: "Open App Links in…"),
            symbol: "arrow.up.forward.app.fill",
            color: .systemBlue,
            id: Self.appLinksRowID,
            isEnabled: true,
            opensPage: false,
            picker: { [weak self] in self?.appLinksMenu() ?? UIMenu(children: []) },
        ) {}
    }

    private func appLinksMenu() -> UIMenu {
        let current = BrowserMobileAppLinksSetting.opensInApps(defaults)
        return UIMenu(options: .singleSelection, children: [true, false].map { inApps in
            UIAction(
                title: Self.appLinksTitle(inApps: inApps),
                identifier: .init("browser.settings.appLinks." + (inApps ? "app" : "browser")),
                state: inApps == current ? .on : .off,
            ) { [weak self] _ in
                guard let self else { return }
                BrowserMobileAppLinksSetting.set(inApps, defaults: defaults)
                refreshPicker(Self.appLinksRowID)
            }
        })
    }

    /// A table accessory keeps its frame when UIKit changes the selected
    /// action. Reconfigure it so the new title gets its own intrinsic width.
    private func refreshPicker(_ id: String) {
        guard let index = tableView.indexPathsForVisibleRows?.first(where: {
            rows[$0.section][$0.row].id == id
        }) else { return }
        tableView.reconfigureRows(at: [index])
    }

    private func updateValue(_ value: String, ofRow id: String) {
        guard let section = rows.firstIndex(where: { $0.contains { $0.id == id } }),
              let row = rows[section].firstIndex(where: { $0.id == id }),
              rows[section][row].value != value else { return }
        rows[section][row].value = value
        if isViewLoaded {
            tableView.reloadRows(at: [IndexPath(row: row, section: section)], with: .none)
        }
    }

    /// Downloads and Archive side by side above the list.
    private func makeShortcuts() -> UIView {
        func button(_ title: String, _ symbol: String, _ id: String, enabled: Bool, _ action: @escaping () -> Void)
            -> UIButton
        {
            // A press dims the title and glyph while the capsule keeps its fill.
            var configuration = UIButton.Configuration.plain()
            configuration.title = title
            configuration.image = UIImage(
                systemName: symbol, withConfiguration: UIImage.SymbolConfiguration(pointSize: 15, weight: .medium),
            )
            configuration.imagePadding = 8
            configuration.background.backgroundColor = .secondarySystemGroupedBackground
            configuration.baseForegroundColor = .label
            configuration.cornerStyle = .capsule
            let button = UIButton(configuration: configuration, primaryAction: UIAction { _ in action() })
            button.configurationUpdateHandler = { button in
                button.configuration?.baseForegroundColor = button.isHighlighted ? .tertiaryLabel : .label
            }
            button.isEnabled = enabled
            button.accessibilityIdentifier = id
            return button
        }
        let stack = UIStackView(arrangedSubviews: [
            button(
                String(mobile: "Downloads"), "folder", "browser.settings.downloads",
                enabled: workspace.downloads != nil,
            ) { [weak self] in self?.openDownloads() },
            button(
                String(mobile: "Archive"), "archivebox", "browser.settings.archive",
                enabled: workspace.supportsArchive,
            ) { [weak self] in self?.openArchive() },
        ])
        stack.axis = .horizontal
        stack.distribution = .fillEqually
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        let header = UIView(frame: CGRect(x: 0, y: 0, width: 320, height: 72))
        header.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: header.layoutMarginsGuide.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: header.layoutMarginsGuide.trailingAnchor),
            stack.topAnchor.constraint(equalTo: header.topAnchor, constant: 8),
            stack.heightAnchor.constraint(equalToConstant: 40),
        ])
        header.preservesSuperviewLayoutMargins = true
        return header
    }

    /// The system's Default Apps page is where OpenArc becomes the browser;
    /// coming back from it shows whether it did.
    @objc private func refreshDefaultBrowser() {
        guard let section = rows.indices.first(where: { rows[$0].contains { $0.id == Self.defaultBrowserRowID } }),
              let row = rows[section].firstIndex(where: { $0.id == Self.defaultBrowserRowID })
        else { return }
        let value: String? = BrowserMobileDefaultBrowser.isDefault() ? "OpenArc" : nil
        guard rows[section][row].value != value else { return }
        rows[section][row].value = value
        tableView.reloadRows(at: [IndexPath(row: row, section: section)], with: .none)
    }

    private func autoOpenSwitch() -> UISwitch {
        let toggle = UISwitch()
        toggle.isOn = BrowserMobileAutoOpenKeyboardSetting.isOn(defaults)
        toggle.accessibilityIdentifier = "browser.settings.autoOpenKeyboard.switch"
        toggle.addAction(UIAction { [weak self, weak toggle] _ in
            guard let self, let toggle else { return }
            BrowserMobileAutoOpenKeyboardSetting.set(toggle.isOn, defaults: defaults)
        }, for: .valueChanged)
        return toggle
    }

    /// Dictation through OpenAI's Whisper, with the person's own key.
    private func whisperRow() -> Row {
        .init(
            title: String(mobile: "Whisper Dictation"),
            symbol: "waveform",
            color: .systemTeal,
            id: Self.whisperRowID,
            isEnabled: true,
            value: Self.whisperValue,
        ) { [weak self] in
            let controller = BrowserMobileWhisperKeyViewController()
            controller.didChange = { [weak self] in self?.updateValue(Self.whisperValue, ofRow: Self.whisperRowID) }
            self?.navigationController?.pushViewController(controller, animated: true)
        }
    }

    /// Adaptive Dark Mode, the Mac's setting: open pages follow it at once.
    private func adaptiveDarkModeSwitch() -> UISwitch {
        let toggle = UISwitch()
        toggle.isOn = BrowserSiteDarkMode.shared.isEnabled
        toggle.accessibilityIdentifier = "browser.settings.adaptiveDarkMode.switch"
        toggle.addAction(UIAction { [weak toggle] _ in
            guard let toggle else { return }
            BrowserSiteDarkMode.shared.isEnabled = toggle.isOn
        }, for: .valueChanged)
        return toggle
    }

    private func systemPlayerSwitch() -> UISwitch {
        let toggle = UISwitch()
        toggle.isOn = BrowserMobileSystemPlayerSetting.isOn(defaults)
        toggle.accessibilityIdentifier = "browser.settings.systemPlayer.switch"
        toggle.addAction(UIAction { [weak self, weak toggle] _ in
            guard let self, let toggle else { return }
            BrowserMobileSystemPlayerSetting.set(toggle.isOn, defaults: defaults)
        }, for: .valueChanged)
        return toggle
    }

    private func openDownloads() {
        if let showDownloads {
            showDownloads()
        } else {
            pushDownloads()
        }
    }

    private func pushDownloads() {
        guard let downloads = workspace.downloads else { return }
        let controller = BrowserMobileDownloadsViewController(downloads: downloads)
        controller.workspace = workspace
        controller.didOpenTab = didOpenTab
        navigationController?.pushViewController(controller, animated: true)
    }

    private func openArchive() {
        if let showArchive {
            showArchive()
            return
        }
        let archive = BrowserMobileArchiveViewController(workspace: workspace)
        archive.didRestore = { [weak self] in
            self?.dismiss(animated: true)
            self?.didRestoreFromArchive?()
        }
        navigationController?.pushViewController(archive, animated: true)
    }

    private func exportTabURLs() {
        guard let text = Self.exportedURLs(workspace.tabs) else { return }
        let share = UIActivityViewController(activityItems: [text], applicationActivities: nil)
        if let index = rows.indices.first(where: { rows[$0].contains { $0.id == Self.exportRowID } }),
           let row = rows[index].firstIndex(where: { $0.id == Self.exportRowID }),
           let cell = tableView.cellForRow(at: IndexPath(row: row, section: index))
        {
            share.popoverPresentationController?.sourceView = cell
            share.popoverPresentationController?.sourceRect = cell.bounds
        }
        present(share, animated: true)
    }

    private func confirmClearWebsiteData() {
        let sheet = BrowserMobileClearDataViewController(store: websiteDataStore) { [workspace] in
            await workspace.clearPageTraces()
        }
        let navigation = UINavigationController(rootViewController: sheet)
        navigation.overrideUserInterfaceStyle = traitCollection.userInterfaceStyle
        navigation.modalPresentationStyle = .formSheet
        if let presentation = navigation.sheetPresentationController {
            presentation.detents =
                if #available(iOS 16, *) {
                    [.custom { [weak sheet] context in
                        min(context.maximumDetentValue, sheet?.preferredContentSize.height ?? 340)
                    }, .large()]
                } else {
                    [.medium(), .large()]
                }
        }
        present(navigation, animated: true)
    }

    private func showLicenses() {
        navigationController?.pushViewController(BrowserMobileLicensesViewController(), animated: true)
    }
}

// MARK: - BrowserMobileChoiceList

final class BrowserMobileChoiceList: UITableViewController {
    enum Setting: String, CaseIterable {
        case searchEngine, aiSearch

        var title: String {
            switch self {
            case .searchEngine: String(mobile: "Search Engine")
            case .aiSearch: BrowserStrings.settingsAISearchProvider
            }
        }

        @MainActor func selection(in defaults: UserDefaults) -> (id: String, title: String) {
            switch self {
            case .searchEngine:
                let engine = BrowserMobileSearchEngineSetting.current(defaults)
                return (engine.rawValue, engine.title)
            case .aiSearch:
                let provider = BrowserMobileAISearch.current(defaults)
                return (provider.rawValue, provider.title)
            }
        }
    }

    private struct Option {
        let id: String
        let title: String
        let select: () -> Void
    }

    var onSelection: ((String) -> Void)?

    private let options: [[Option]]
    private let setting: Setting
    private let defaults: UserDefaults

    init(_ setting: Setting, defaults: UserDefaults) {
        self.setting = setting
        self.defaults = defaults
        switch setting {
        case .searchEngine:
            self.options = [BrowserSearchEngine.allCases.map { engine in
                Option(id: engine.rawValue, title: engine.title) { BrowserMobileSearchEngineSetting.set(
                    engine,
                    defaults: defaults,
                ) }
            }]
        case .aiSearch:
            func option(_ provider: BrowserMobileAISearch) -> Option {
                Option(id: provider.rawValue, title: provider.title) { provider.save(in: defaults) }
            }
            self.options = [
                [option(.openArcChat)],
                BrowserMobileAISearch.allCases.filter { $0 != .off && $0 != .openArcChat }.map(option),
                [option(.off)],
            ]
        }
        super.init(style: .insetGrouped)
        title = setting.title
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.accessibilityIdentifier =
            switch setting {
            case .searchEngine: "browser.searchEngines"
            case .aiSearch: "browser.aiSearchProviders"
            }
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "Option")
    }

    override func numberOfSections(in _: UITableView) -> Int { options.count }

    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int { options[section].count }

    override func tableView(_: UITableView, titleForHeaderInSection section: Int) -> String? {
        setting == .aiSearch && section == 1 ? String(mobile: "Websites") : nil
    }

    override func tableView(_: UITableView, titleForFooterInSection section: Int) -> String? {
        setting == .aiSearch && section == 0
            ? String(mobile: "Chat with ChatGPT in an OpenArc tab. Conversations are saved on this device.")
            : nil
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let option = options[indexPath.section][indexPath.row]
        let cell = tableView.dequeueReusableCell(withIdentifier: "Option", for: indexPath)
        var content = UIListContentConfiguration.cell()
        content.text = option.title
        if option.id == BrowserMobileAISearch.openArcChat.rawValue {
            content.image = UIImage(systemName: "bubble.left.and.bubble.right.fill")
            content.secondaryText = BrowserMobileSummaries.signedIn ? "ChatGPT" : BrowserStrings.chatSignInButton
        }
        cell.contentConfiguration = content
        cell.accessoryType = option.id == setting.selection(in: defaults).id ? .checkmark : .none
        cell.accessibilityIdentifier = "browser." + setting.rawValue + "." + option.id
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        let option = options[indexPath.section][indexPath.row]
        option.select()
        for cell in tableView.visibleCells {
            cell.accessoryType = tableView.indexPath(for: cell) == indexPath ? .checkmark : .none
        }
        onSelection?(option.title)
    }
}
