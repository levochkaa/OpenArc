// BrowserMobilePrivacySettings.swift

import WebKit

// MARK: - BrowserMobilePrivacySettings

final class BrowserMobilePrivacySettings: UITableViewController {
    private typealias Filter = BrowserMobileFilter
    private typealias Privacy = BrowserMobilePrivacy

    var defaults = UserDefaults.standard
    var store = WKWebsiteDataStore.default()
    var more = false

    private var extras: [Filter] { Filter.allCases.filter { $0 != .adult } }
    private var core: [BrowserFilterListKind] { BrowserFilterListKind.mobileOrder }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = more ? String(mobile: "More Block Lists") : String(mobile: "Privacy & Security")
        NotificationCenter.default.addObserver(self, selector: #selector(refresh), name: Privacy.changed, object: nil)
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

    override func numberOfSections(in _: UITableView) -> Int { more ? 1 : 3 }
    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int {
        more ? extras.count : [core.count + 4, 2, 1][section]
    }

    override func tableView(_: UITableView, titleForHeaderInSection section: Int) -> String? {
        !more && section == 0 ? String(mobile: "Block") : nil
    }

    override func tableView(_: UITableView, titleForFooterInSection section: Int) -> String? {
        if more { return String(mobile: "Lists download when enabled. Changes apply the next time a page loads.") }
        if section ==
            1
        {
            return String(
                mobile: "Known adult sites open in private tabs after the list downloads. Existing tabs and archives stay unchanged.",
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
            show(kind.mobileTitle, BrowserMobileContentBlocking.settings(defaults).blocks(kind)) { [defaults] value in
                BrowserMobileContentBlocking.update(defaults) { $0.setBlocks(
                    kind,
                    value,
                ) }
            }
        } else if path.section == 0 && path.row == core.count {
            filter(.annoyances)
        } else if path.section == 1 && path.row == 1 {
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
        } else {
            cell.textLabel?.text = path.section == 0
                ? (path.row == core.count + 2
                    ? String(mobile: "More Block Lists")
                    : String(mobile: "Updates and Exceptions"))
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
            let settings = BrowserMobileContentBlockingViewController()
            settings.defaults = defaults
            navigationController?.pushViewController(settings, animated: true)
        } else if path.section == 2 {
            let data = BrowserMobileWebsiteData(style: .insetGrouped)
            data.store = store
            navigationController?.pushViewController(data, animated: true)
        }
    }

    @objc private func refresh() { tableView.reloadData() }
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
                case WKWebsiteDataTypeScreenTime: "Screen Time"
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
