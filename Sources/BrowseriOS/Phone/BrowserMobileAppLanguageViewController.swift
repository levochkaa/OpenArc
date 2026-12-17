// BrowserMobileAppLanguageViewController.swift

import UIKit

final class BrowserMobileAppLanguageViewController: UITableViewController {
    private let defaults: UserDefaults

    init(defaults: UserDefaults) {
        self.defaults = defaults
        super.init(style: .insetGrouped)
        title = BrowserAppLanguage.title
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.accessibilityIdentifier = "browser.appLanguages"
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "Language")
    }

    override func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int {
        BrowserAppLanguage.options.count
    }

    override func tableView(_: UITableView, titleForHeaderInSection _: Int) -> String? {
        BrowserAppLanguage.detail
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let code = BrowserAppLanguage.options[indexPath.row]
        let cell = tableView.dequeueReusableCell(withIdentifier: "Language", for: indexPath)
        var content = UIListContentConfiguration.cell()
        content.text = BrowserAppLanguage.name(code)
        cell.contentConfiguration = content
        cell.accessoryType = code == BrowserAppLanguage.selected(defaults) ? .checkmark : .none
        cell.accessibilityIdentifier = "browser.appLanguage." + (code.isEmpty ? "system" : code)
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        BrowserAppLanguage.select(BrowserAppLanguage.options[indexPath.row], in: defaults)
        tableView.reloadData()
    }
}
