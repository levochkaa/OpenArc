// BrowserMobilePrivacySettings.swift

import Combine
import WebKit

// MARK: - BrowserMobilePrivacySettings

final class BrowserMobilePrivacySettings: UITableViewController {
    private typealias Filter = BrowserMobileFilter
    private typealias Privacy = BrowserMobilePrivacy

    private struct Exception {
        let site: String
        /// What the site lets through, or nothing blocked at all.
        let allowed: [String]?
    }

    var defaults = UserDefaults.standard
    var store = WKWebsiteDataStore.default()
    var more = false

    private var exceptions = [Exception]()
    private var updaterObservation: AnyCancellable?

    private var updating: Bool {
        BrowserFilterListUpdater.shared.isUpdating || Filter.allCases.contains { Privacy.shared.loading($0) }
    }

    private var canUpdate: Bool {
        !updating &&
            (BrowserMobileContentBlocking.settings(defaults).isEnabled || Filter.allCases
                .contains { $0.enabled(defaults) })
    }

    private var supportsHTTPSOnly: Bool {
        if #available(iOS 18.2, *) { return true }
        return false
    }

    private var extras: [Filter] { Filter.allCases.filter { $0 != .adult && $0 != .annoyances } }
    private var core: [BrowserFilterListKind] { BrowserFilterListKind.mobileOrder }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = more ? String(mobile: "More Block Lists") : String(mobile: "Privacy & Security")
        NotificationCenter.default.addObserver(self, selector: #selector(refresh), name: Privacy.changed, object: nil)
        if !more {
            tableView.accessibilityIdentifier = "browser.contentBlocking"
            updaterObservation = BrowserFilterListUpdater.shared
                .changes
                .receive(on: DispatchQueue.main)
                .sink { [weak self] in
                    MainActor.assumeIsolated { self?.refresh() }
                }
        }
        if more {
            navigationItem.rightBarButtonItem = UIBarButtonItem(
                title: String(mobile: "Enable All"),
                primaryAction: UIAction { [weak self] _ in
                    guard let self else { return }
                    for filter in extras where !filter.enabled(defaults) {
                        Privacy.shared.set(
                            filter,
                            on: true,
                            defaults: defaults,
                        )
                    }
                    refresh()
                },
            )
        }
    }

    override func viewWillAppear(_ animated: Bool) { super.viewWillAppear(animated)
        refresh()
    }

    override func numberOfSections(in _: UITableView) -> Int { more ? 1 : (exceptions.isEmpty ? 4 : 5) }
    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int {
        more ? extras.count : [core.count + 4, supportsHTTPSOnly ? 2 : 1, 1, 1, exceptions.count][section]
    }

    override func tableView(_: UITableView, titleForHeaderInSection section: Int) -> String? {
        if section == 4 { return String(mobile: "Sites with Exceptions") }
        return !more && section == 0 ? String(mobile: "Block") : nil
    }

    override func tableView(_: UITableView, titleForFooterInSection section: Int) -> String? {
        if more { return String(mobile: "Lists download when enabled. Changes apply the next time a page loads.") }
        if section == 0 {
            if updating { return String(mobile: "Updating filter lists…") }
            if let date = BrowserFilterListUpdater.shared.lastDownloaded {
                return String(mobile: "Filter lists updated \(date.formatted(.relative(presentation: .named))).")
            }
            return nil
        }
        if section == 1 {
            return String(
                mobile: "Known adult sites open in private tabs after the list downloads. Existing tabs and archives stay unchanged.",
            )
        }
        if section == 2 {
            return String(
                mobile: "Once a day, OpenArc tells our server that it was used, with the system, the version and the week you installed it. No ID, and nothing about you or the pages you visit.",
            )
        }
        return nil
    }

    override func tableView(_: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        let toggle = UISwitch()
        func show(_ title: String, _ on: Bool, _ apply: @escaping (Bool) -> Void) {
            cell.textLabel?.text = title
            cell.textLabel?.numberOfLines = 0
            cell.accessoryView = toggle
            cell.selectionStyle = .none
            toggle.isOn = on
            toggle.addAction(UIAction { [weak toggle] _ in apply(toggle?.isOn == true) }, for: .valueChanged)
        }
        func filter(_ f: Filter) {
            show(f.title, f.enabled(defaults)) { [defaults] value in
                Privacy.shared.set(f, on: value, defaults: defaults)
            }
            if Privacy.shared
                .failed
                .contains(f) { cell.detailTextLabel?.text = String(mobile: "Update failed. Toggle to retry.") }
            else if Privacy.shared.loading(f) { cell.detailTextLabel?.text = String(mobile: "Updating filter lists…") }
            else if more {
                cell.detailTextLabel?.text =
                    switch f {
                    case .badware, .extra, .tracking: "uAssets"
                    case .scams: "HaGeZi"
                    case .adult, .gambling: "Steven Black"
                    default: "AdGuard"
                    }
            }
            cell.detailTextLabel?.textColor = .secondaryLabel
        }
        if more { filter(extras[path.row])
            return cell
        }
        if path.section == 0 && path.row < core.count {
            let kind = core[path.row]
            toggle.accessibilityIdentifier = "browser.contentBlocking.\(kind.rawValue)"
            show(kind.mobileTitle, BrowserMobileContentBlocking.settings(defaults).blocks(kind)) { [
                weak self,
                defaults,
            ] value in
                BrowserMobileContentBlocking.update(defaults) { $0.setBlocks(
                    kind,
                    value,
                ) }
                self?.refresh()
            }
        } else if path.section == 0 && path.row == core.count {
            filter(.annoyances)
        } else if path.section == 1 && (path.row == 1 || !supportsHTTPSOnly) {
            filter(.adult)
        } else if path.section == 0 && path.row == core.count + 1 || path.section == 1 {
            let popup = path.section == 0
            let key = popup ? Privacy.popups : Privacy.https
            show(
                popup ? String(mobile: "Pop-ups") : String(mobile: "HTTPS Only"),
                Privacy.enabled(key, defaults: defaults),
            ) { [defaults] on in
                defaults.set(on, forKey: key)
                BrowserWebKitContentRules.shared.changes.send()
            }
        } else if path.section == 0, path.row == core.count + 3 {
            cell.textLabel?.text = String(mobile: "Update Filter Lists")
            cell.textLabel?.textColor = canUpdate ? tableView.tintColor : .secondaryLabel
            cell.isUserInteractionEnabled = canUpdate
            cell.accessibilityIdentifier = "browser.contentBlocking.update"
        } else if path.section == 2 {
            let key = BrowserMobileUsageMarks.enabledKey
            toggle.accessibilityIdentifier = "browser.privacy.usageMark"
            show(
                String(mobile: "Anonymous Usage Count"), Privacy.enabled(key, defaults: defaults),
            ) { [defaults] on in defaults.set(on, forKey: key) }
        } else if path.section == 4 {
            let exception = exceptions[path.row]
            cell.textLabel?.text = exception.site
            cell.detailTextLabel?.text = exception.allowed?.joined(separator: ", ") ?? String(mobile: "Nothing blocked")
            cell.detailTextLabel?.numberOfLines = 0
            cell.selectionStyle = .none
            cell.accessibilityIdentifier = "browser.contentBlocking.site.\(exception.site)"
        } else {
            cell.textLabel?.text = path.section == 0
                ? String(mobile: "More Block Lists")
                : String(mobile: "Website Data")
            cell.accessoryType = .disclosureIndicator
        }
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt path: IndexPath) {
        tableView.deselectRow(at: path, animated: true)
        guard !more else { return }
        if path.section == 0, path.row == core.count + 2 {
            let vc = BrowserMobilePrivacySettings(style: .insetGrouped)
            vc.more = true
            vc.defaults = defaults
            navigationController?.pushViewController(vc, animated: true)
        } else if path.section == 0, path.row == core.count + 3 {
            guard canUpdate else { return }
            Privacy.shared.start(defaults, force: true)
            if BrowserMobileContentBlocking.settings(defaults).isEnabled {
                Task { await BrowserFilterListUpdater.shared.checkForUpdates(force: true) }
            }
            refresh()
        } else if path.section == 3 {
            let data = BrowserMobileWebsiteData(style: .insetGrouped)
            data.store = store
            navigationController?.pushViewController(data, animated: true)
        }
    }

    override func tableView(
        _: UITableView, trailingSwipeActionsConfigurationForRowAt indexPath: IndexPath,
    ) -> UISwipeActionsConfiguration? {
        guard indexPath.section == 4 else { return nil }
        let site = exceptions[indexPath.row].site
        let remove = UIContextualAction(
            style: .destructive, title: String(mobile: "Block"),
        ) { [weak self] _, _, done in
            guard let self else { return done(false) }
            BrowserMobileContentBlocking.update(defaults) { $0.removeAllowedSite(site) }
            let hadSection = !exceptions.isEmpty
            reloadExceptions()
            if exceptions.isEmpty, hadSection {
                tableView.deleteSections(IndexSet(integer: 4), with: .automatic)
            } else {
                tableView.reloadSections(IndexSet(integer: 4), with: .automatic)
            }
            done(true)
        }
        return UISwipeActionsConfiguration(actions: [remove])
    }

    @objc private func refresh() {
        if !more { reloadExceptions() }
        tableView.reloadData()
    }

    /// Each site with a list allowed, and which lists.
    private func reloadExceptions() {
        let settings = BrowserMobileContentBlocking.settings(defaults)
        // The names exceptions are kept under, in the order of the switches.
        let titles = BrowserFilterListKind.mobileOrder.map { ($0.rawValue, $0.mobileAllowedTitle) }
            + [
                (Filter.annoyances.rawValue, String(mobile: "Overlays and widgets allowed")),
                (BrowserMobileContentBlocking.popups, String(mobile: "Pop-ups allowed")),
            ]
        let sites = Set(settings.allowedSites).union(
            titles.flatMap { settings.allowedSitesByKind[$0.0] ?? [] },
        )
        exceptions = sites.sorted().map { site in
            let allowed = titles.filter { settings.allowedSitesByKind[$0.0]?.contains(site) == true }.map(\.1)
            let isAllAllowed = settings.allowedSites.contains(site) || allowed.count == titles.count
            return Exception(site: site, allowed: isAllAllowed ? nil : allowed)
        }
    }
}

extension BrowserFilterListKind {
    /// What a site's exception lets through, in the list of exceptions.
    var mobileAllowedTitle: String {
        switch self {
        case .ads: String(mobile: "Ads allowed")
        case .cookieBanners: String(mobile: "Cookie banners allowed")
        case .trackers: String(mobile: "Trackers allowed")
        }
    }
}

// MARK: - BrowserMobileWebsiteData

final class BrowserMobileWebsiteData: UITableViewController, UISearchResultsUpdating {
    var store = WKWebsiteDataStore.default()

    private let search = UISearchController(searchResultsController: nil)
    private var all = [WKWebsiteDataRecord]()
    private var shown = [WKWebsiteDataRecord]()

    private var types: Set<String> { WKWebsiteDataStore.allWebsiteDataTypes() }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Website Data")
        navigationItem.searchController = search
        search.searchResultsUpdater = self
        search.obscuresBackgroundDuringPresentation = false
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            systemItem: .trash,
            primaryAction: UIAction { [weak self] _ in self?.confirm(nil) },
        )
        reload()
    }

    override func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int { shown.count }
    override func tableView(_: UITableView, titleForHeaderInSection _: Int) -> String? {
        String(mobile: "Websites") + " · " + shown.count.formatted()
    }

    override func tableView(_: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        let record = shown[path.row]
        cell.textLabel?.text = record.displayName
        cell.detailTextLabel?.text = record.dataTypes
            .map { type in
                switch type {
                case WKWebsiteDataTypeCookies: "Cookies"
                case WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache: String(mobile: "Cache")
                case WKWebsiteDataTypeLocalStorage: String(mobile: "Local Storage")
                case WKWebsiteDataTypeSessionStorage: String(mobile: "Session Storage")
                case WKWebsiteDataTypeIndexedDBDatabases: "IndexedDB"
                case WKWebsiteDataTypeServiceWorkerRegistrations: "Service Workers"
                case "WKWebsiteDataTypeScreenTime": "Screen Time"
                default: type.replacingOccurrences(of: "WKWebsiteDataType", with: "")
                }
            }
            .reduce(into: Set<String>()) { $0.insert($1) }.sorted().joined(separator: ", ")
        cell.detailTextLabel?.numberOfLines = 0
        cell.detailTextLabel?.textColor = .secondaryLabel
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt path: IndexPath) {
        tableView.deselectRow(at: path, animated: true)
        confirm(shown[path.row])
    }

    override func tableView(_: UITableView, commit style: UITableViewCell.EditingStyle, forRowAt path: IndexPath) {
        if style == .delete { confirm(shown[path.row]) }
    }

    func updateSearchResults(for controller: UISearchController) {
        let query = controller.searchBar.text ?? ""
        shown = all.filter { query.isEmpty || $0.displayName.localizedCaseInsensitiveContains(query) }
        tableView.reloadData()
    }

    private func reload() {
        navigationItem.rightBarButtonItem?.isEnabled = false
        store.fetchDataRecords(ofTypes: types) { [weak self] records in
            guard let self else { return }
            all = records.sorted { $0.displayName.localizedStandardCompare($1.displayName) == .orderedAscending }
            navigationItem.rightBarButtonItem?.isEnabled = !all.isEmpty
            updateSearchResults(for: search)
        }
    }

    private func confirm(_ record: WKWebsiteDataRecord?) {
        let alert = UIAlertController(
            title: record?.displayName ?? String(mobile: "Clear Website Data?"),
            message: record == nil
                ?
                String(
                    mobile: "This removes cookies, caches and other data websites keep on this device. You will be signed out of websites. Your tabs stay.",
                )
                : String(mobile: "Remove this site’s stored data? You may be signed out."),
            preferredStyle: .alert,
        )
        alert.addAction(.init(title: String(mobile: "Cancel"), style: .cancel))
        alert.addAction(.init(title: String(mobile: "Clear Website Data"), style: .destructive) { [weak self] _ in
            guard let self else { return }
            if let record { store.removeData(ofTypes: record.dataTypes, for: [record]) { [weak self] in
                self?.reload()
            } } else { store.removeData(ofTypes: types, modifiedSince: .distantPast) { [weak self] in self?.reload() }}
        })
        present(alert, animated: true)
    }
}
