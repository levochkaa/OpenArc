// BrowserMobileTranslationSettings.swift

import Translation
import UIKit

final class BrowserMobileTranslationSettings: UITableViewController {
    typealias Translator = BrowserMobilePageTranslator

    var defaults = UserDefaults.standard

    private var languages = [Locale.Language]()

    private var excluded: [String] { Translator.excluded(defaults).sorted { name($0) < name($1) } }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Translation")
        Task { [weak self] in
            let all = await Self.supported()
            guard let self else { return }
            languages = all.sorted { name($0.minimalIdentifier) < name($1.minimalIdentifier) }
            tableView.reloadData()
        }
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
        let button = UIButton(type: .system)
        let current = Translator.target(defaults).minimalIdentifier
        button.setTitle(target ? name(current) : String(mobile: "Add Language"), for: .normal)
        button.showsMenuAsPrimaryAction = true
        let omitted = Translator.excluded(defaults)
        var seen = Set<String>()
        var actions = [UIAction]()
        if target {
            actions.append(UIAction(
                title: String(mobile: "App Language"),
                state: defaults.string(forKey: Translator.targetKey) == nil
                    ? .on
                    : .off,
            ) { [weak self] _ in
                self?.defaults.removeObject(forKey: Translator.targetKey)
                self?.tableView.reloadData()
            })
        }
        for language in languages {
            guard let base = language.languageCode?.identifier else { continue }
            let id = target ? language.minimalIdentifier : base
            guard target || !omitted.contains(id), seen.insert(id).inserted else { continue }
            actions.append(UIAction(
                title: name(id),
                state: target && defaults.string(forKey: Translator.targetKey) == id
                    ? .on
                    : .off,
            ) { [weak self] _ in
                guard let self else { return }
                if target { defaults.set(id, forKey: Translator.targetKey) }
                else { defaults.set(excluded + [id], forKey: Translator.excludedKey) }
                tableView.reloadData()
            })
        }
        button.menu = UIMenu(children: actions)
        button.isEnabled = !languages.isEmpty && !actions.isEmpty
        button.sizeToFit()
        cell.selectionStyle = .none
        if target {
            cell.textLabel?.text = String(mobile: "Translate Into")
            cell.accessoryView = button
        } else {
            button.translatesAutoresizingMaskIntoConstraints = false
            cell.contentView.addSubview(button)
            NSLayoutConstraint.activate([
                button.leadingAnchor.constraint(equalTo: cell.contentView.layoutMarginsGuide.leadingAnchor),
                button.centerYAnchor.constraint(equalTo: cell.contentView.centerYAnchor),
            ])
        }
        return cell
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
        var codes = excluded
        codes.remove(at: path.row)
        defaults.set(codes, forKey: Translator.excludedKey)
        tableView.reloadData()
    }

    private nonisolated static func supported() async -> [Locale.Language] { await LanguageAvailability()
        .supportedLanguages
    }

    private func name(_ code: String) -> String {
        Locale.current.localizedString(forIdentifier: code) ?? code
    }
}
