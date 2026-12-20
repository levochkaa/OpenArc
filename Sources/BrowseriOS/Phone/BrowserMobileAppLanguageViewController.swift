// BrowserMobileAppLanguageViewController.swift

import UIKit

final class BrowserMobileAppLanguageViewController: UITableViewController, UISearchResultsUpdating {
    private var shown = BrowserAppLanguage.options
    private let defaults: UserDefaults

    init(defaults: UserDefaults) {
        self.defaults = defaults
        super.init(style: .insetGrouped)
        title = BrowserAppLanguage.title
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        NotificationCenter.default.addObserver(
            self, selector: #selector(languageChanged), name: BrowserAppLanguage.didChange, object: nil,
        )
        let search = UISearchController(searchResultsController: nil)
        search.searchBar.placeholder = BrowserStrings.settingsSearch
        search.searchResultsUpdater = self
        search.obscuresBackgroundDuringPresentation = false
        navigationItem.searchController = search
        if #available(iOS 16,*) { navigationItem.preferredSearchBarPlacement = .stacked }
        navigationItem.hidesSearchBarWhenScrolling = false
        tableView.keyboardDismissMode = .interactive
        tableView.accessibilityIdentifier = "browser.appLanguages"
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "Language")
    }

    @available(
        iOS 17,
        *
    ) override func updateContentUnavailableConfiguration(using _: UIContentUnavailableConfigurationState) {
        contentUnavailableConfiguration = shown.isEmpty ? UIContentUnavailableConfiguration.search() : nil
    }

    override func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int {
        shown.count
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let code = shown[indexPath.row]
        let cell = tableView.dequeueReusableCell(withIdentifier: "Language", for: indexPath)
        var content = UIListContentConfiguration.cell()
        content.text = BrowserAppLanguage.name(code)
        cell.contentConfiguration = content
        cell.accessoryType = code == BrowserAppLanguage.selected(defaults) ? .checkmark : .none
        cell.accessibilityIdentifier = "browser.appLanguage." + (code.isEmpty ? "system" : code)
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        BrowserAppLanguage.select(shown[indexPath.row], in: defaults)
        tableView.reloadData()
    }

    func updateSearchResults(for searchController: UISearchController) {
        shown = BrowserAppLanguage.filtered(searchController.searchBar.text ?? "")
        tableView.reloadData()
        if #available(iOS 17,*) { setNeedsUpdateContentUnavailableConfiguration() }
    }

    @objc private func languageChanged() {
        title = BrowserAppLanguage.title
        guard let search = navigationItem.searchController else { return }
        search.searchBar.placeholder = BrowserStrings.settingsSearch
        updateSearchResults(for: search)
    }
}
