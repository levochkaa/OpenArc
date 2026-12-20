// BrowserMobileTranslationSettings.swift

import Translation
import UIKit

// MARK: - BrowserMobileTranslationSettings

@available(iOS 18,*) final class BrowserMobileTranslationSettings: UITableViewController {
    typealias Translator = BrowserMobilePageTranslator

    var defaults = UserDefaults.standard

    private let languages = Task { await BrowserMobileTranslationSettings.supported() }

    private var excluded: [String] { Translator.excluded(defaults).sorted { name($0) < name($1) } }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Translation")
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(reload),
            name: UIApplication.didBecomeActiveNotification,
            object: nil,
        )
    }

    override func numberOfSections(in _: UITableView) -> Int { 2 }
    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int {
        section == 0 ? 1 : excluded.count + 1
    }

    override func tableView(_: UITableView, titleForHeaderInSection section: Int) -> String? {
        section == 1 ? String(mobile: "Never Translate") : nil
    }

    override func tableView(_: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .value1, reuseIdentifier: nil)
        if path.section == 1, path.row < excluded.count {
            cell.textLabel?.text = name(excluded[path.row])
            cell.selectionStyle = .none
            return cell
        }
        let target = path.section == 0
        let current = Translator.target(defaults).minimalIdentifier
        cell.textLabel?.text = target ? String(mobile: "Translate Into") : String(mobile: "Add Language")
        cell.detailTextLabel?.text = target ? name(current) : nil
        cell.accessoryType = .disclosureIndicator
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt path: IndexPath) {
        tableView.deselectRow(at: path, animated: true)
        let target = path.section == 0
        guard target || path.row == excluded.count else { return }
        let picker = LanguageList(style: .insetGrouped)
        picker.title = target ? String(mobile: "Translate Into") : String(mobile: "Add Language")
        picker.selected = target ? defaults.string(forKey: Translator.targetKey) ?? "" : nil
        Task { [weak self, weak picker, languages] in
            let all = await languages.value
            guard let self, let picker else { return }
            let omitted = Translator.excluded(defaults)
            var seen = Set<String>()
            var choices: [LanguageList.Choice] = all.compactMap { language in
                guard let base = language.languageCode?.identifier else { return nil }
                let id = target ? language.minimalIdentifier : base
                guard target || !omitted.contains(id), seen.insert(id).inserted else { return nil }
                return (id, name(id), Locale(identifier: id).localizedString(forIdentifier: id) ?? "")
            }
            .sorted { $0.1.localizedStandardCompare($1.1) == .orderedAscending }
            if target { choices.insert(("", String(mobile: "App Language"), ""), at: 0) }
            picker.setChoices(choices)
        }
        picker.onSelect = { [weak self] code in
            guard let self else { return }
            if target { defaults.set(code.isEmpty ? nil : code, forKey: Translator.targetKey) }
            else { Translator.setExcluded(code, true, in: defaults) }
            reload()
        }
        navigationController?.pushViewController(picker, animated: true)
    }

    override func tableView(_: UITableView, canEditRowAt path: IndexPath) -> Bool {
        path.section == 1 && path.row < excluded.count
    }

    override func tableView(
        _ tableView: UITableView,
        commit style: UITableViewCell.EditingStyle,
        forRowAt path: IndexPath,
    ) {
        guard style == .delete else { return }
        Translator.setExcluded(excluded[path.row], false, in: defaults)
        tableView.reloadData()
    }

    private nonisolated static func supported() async -> [Locale.Language] { await LanguageAvailability()
        .supportedLanguages
    }

    @objc private func reload() { tableView.reloadData() }

    private func name(_ code: String) -> String {
        Locale.current.localizedString(forIdentifier: code) ?? code
    }
}

// MARK: - LanguageList

private final class LanguageList: UITableViewController, UISearchResultsUpdating {
    typealias Choice = (code: String, name: String, native: String)

    var selected: String?
    var onSelect: ((String) -> Void)?

    private var choices = [Choice]()

    private var shown = [Choice]()

    override func viewDidLoad() {
        super.viewDidLoad()
        let search = UISearchController(searchResultsController: nil)
        search.obscuresBackgroundDuringPresentation = false
        search.searchResultsUpdater = self
        navigationItem.searchController = search
        navigationItem.hidesSearchBarWhenScrolling = false
        definesPresentationContext = true
        tableView.keyboardDismissMode = .onDrag
        shown = choices
    }

    override func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int { shown.count }
    override func tableView(_ tableView: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "Language") ?? UITableViewCell(
            style: .subtitle,
            reuseIdentifier: "Language",
        )
        let row = shown[path.row]
        cell.textLabel?.text = row.name
        cell.detailTextLabel?.text = row.native.isEmpty || row.name == row.native ? nil : row.native
        cell.detailTextLabel?.textColor = .secondaryLabel
        cell.accessoryType = row.code == selected ? .checkmark : .none
        return cell
    }

    override func tableView(_: UITableView, didSelectRowAt path: IndexPath) {
        onSelect?(shown[path.row].code)
        navigationController?.popViewController(animated: true)
    }

    func setChoices(_ list: [Choice]) {
        choices = list
        if let search = navigationItem.searchController { updateSearchResults(for: search) }
    }

    func updateSearchResults(for searchController: UISearchController) {
        let query = (searchController.searchBar.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        shown = query.isEmpty
            ? choices
            : choices.filter {
                [$0.code, $0.name, $0.native].contains { $0.localizedStandardContains(query) }
            }
        tableView.reloadData()
    }
}
