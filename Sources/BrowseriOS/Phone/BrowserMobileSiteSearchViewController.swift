// BrowserMobileSiteSearchViewController.swift

import UIKit

final class BrowserMobileSiteSearchViewController: UITableViewController, UISearchResultsUpdating {
    private let defaults: UserDefaults
    private var custom = [CoreSiteSearch]()
    private var builtIns = [CoreSiteSearch]()
    private let filter = UISearchController(searchResultsController: nil)

    init(defaults: UserDefaults) {
        self.defaults = defaults
        super.init(style: .insetGrouped)
        title = BrowserStrings.settingsSiteSearchTitle
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        filter.obscuresBackgroundDuringPresentation = false
        filter.searchResultsUpdater = self
        navigationItem.searchController = filter
        definesPresentationContext = true
        refresh()
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(refresh),
            name: BrowserMobileSiteSearch.changed,
            object: nil,
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(refresh),
            name: UIApplication.didBecomeActiveNotification,
            object: nil,
        )
    }

    override func numberOfSections(in _: UITableView) -> Int { 3 }

    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int {
        section == 0 ? 2 : sites(section).count + (section == 1 ? 1 : 0)
    }

    override func tableView(_: UITableView, titleForFooterInSection section: Int) -> String? {
        switch section {
        case 0: String(mobile: "Type a shortcut, then tap the site or press space twice.")
        case 1: String(mobile: "Custom sites sync across your devices with your OpenArc account.")
        default: nil
        }
    }

    override func tableView(_: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .value1, reuseIdentifier: nil)
        if let site = site(indexPath) {
            cell.textLabel?.text = site.name
            cell.detailTextLabel?.text = site.keyword
            cell.accessoryType = .disclosureIndicator
        } else if indexPath.section == 0, indexPath.row == 0 {
            let toggle = UISwitch()
            toggle.isOn = !defaults.bool(forKey: BrowserMobileSiteSearch.disabled)
            toggle.addAction(UIAction { [defaults, weak toggle] _ in
                defaults.set(toggle?.isOn == false, forKey: BrowserMobileSiteSearch.disabled)
            }, for: .valueChanged)
            cell.textLabel?.text = title
            cell.accessoryView = toggle
            cell.selectionStyle = .none
        } else {
            cell.textLabel?.text = indexPath.section == 0
                ? BrowserStrings.settingsSiteSearchRestoreDefaults
                : BrowserStrings.settingsSiteSearchAdd
            cell.textLabel?.textColor = .tintColor
            cell.imageView?.image = UIImage(systemName: indexPath.section == 0 ? "arrow.counterclockwise" : "plus")
        }
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        if indexPath.section == 0 {
            if indexPath.row == 1 {
                defaults.removeObject(forKey: BrowserMobileSiteSearch.hidden)
                refresh()
            }
            return
        }
        let original = site(indexPath)
        let id = indexPath.section == 1 ? original?.id ?? UUID().uuidString : UUID().uuidString
        let alert = UIAlertController(
            title: original?.name ?? BrowserStrings.settingsSiteSearchAdd,
            message: String(mobile: "Use a unique shortcut without spaces and replace the query in the URL with %s."),
            preferredStyle: .alert,
        )
        for (placeholder, text) in [
            (BrowserStrings.settingsSiteSearchName, original?.name),
            (BrowserStrings.settingsSiteSearchKeyword, original?.keyword),
            (BrowserStrings.settingsSiteSearchURL, original?.urlTemplate),
        ] {
            alert.addTextField { field in
                field.placeholder = placeholder
                field.text = text
                field.autocapitalizationType = .none
                field.autocorrectionType = .no
                field.clearButtonMode = .whileEditing
                if placeholder == BrowserStrings.settingsSiteSearchURL { field.keyboardType = .URL }
            }
        }
        let fields = alert.textFields ?? []
        let values = { fields.map { ($0.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines) } }
        let save = UIAlertAction(title: String(mobile: "Save"), style: .default) { [weak self] _ in
            let v = values()
            let entry = CoreSiteSearch(
                id: id,
                name: v[0],
                keyword: coreSiteSearchNormalizedKeyword(keyword: v[1]),
                urlTemplate: v[2],
                colorHex: original?.colorHex,
            )
            if BrowserMobileSiteSearch.save(entry) { self?.refresh() } else { self?.failure() }
        }
        let taken = Set((custom + builtIns).filter { $0.id != original?.id }.map(\.keyword))
        let validate = { [weak save, weak alert] in
            guard let fields = alert?.textFields else { return }
            let v = fields.map { ($0.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines) }
            save?.isEnabled = !v[0].isEmpty && !taken
                .contains(coreSiteSearchNormalizedKeyword(keyword: v[1])) && coreSiteSearchIsUsable(
                    keyword: v[1],
                    urlTemplate: v[2],
                )
        }
        for field in fields {
            field.addAction(UIAction { _ in validate() }, for: .editingChanged)
        }
        validate()
        alert.addAction(UIAlertAction(title: String(mobile: "Cancel"), style: .cancel))
        alert.addAction(save)
        present(alert, animated: true)
    }

    override func tableView(_: UITableView, canEditRowAt indexPath: IndexPath) -> Bool { site(indexPath) != nil }

    override func tableView(
        _: UITableView,
        commit editingStyle: UITableViewCell.EditingStyle,
        forRowAt indexPath: IndexPath,
    ) {
        guard editingStyle == .delete, let entry = site(indexPath) else { return }
        if indexPath.section == 1 {
            guard BrowserMobileSiteSearch.remove(entry) else { failure()
                return
            }
        } else {
            defaults.set(
                (defaults.stringArray(forKey: BrowserMobileSiteSearch.hidden) ?? []) + [entry.keyword],
                forKey: BrowserMobileSiteSearch.hidden,
            )
        }
        refresh()
    }

    func updateSearchResults(for _: UISearchController) { tableView.reloadData() }

    @objc private func refresh() {
        custom = BrowserMobileSiteSearch.custom()
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        builtIns = BrowserMobileSiteSearch.builtIns(excluding: custom, defaults: defaults)
        tableView.reloadData()
    }

    private func sites(_ section: Int) -> [CoreSiteSearch] {
        let query = filter.searchBar.text ?? ""
        return (section == 1 ? custom : builtIns).filter {
            query.isEmpty || $0.name.localizedCaseInsensitiveContains(query) || $0.keyword
                .localizedCaseInsensitiveContains(query)
        }
    }

    private func site(_ path: IndexPath) -> CoreSiteSearch? {
        let index = path.row - (path.section == 1 ? 1 : 0)
        return path.section > 0 && index >= 0 ? sites(path.section)[index] : nil
    }

    private func failure() {
        let alert = UIAlertController(
            title: String(mobile: "Couldn’t save site search"),
            message: nil,
            preferredStyle: .alert,
        )
        alert.addAction(UIAlertAction(title: String(mobile: "OK"), style: .default))
        present(alert, animated: true)
    }
}
