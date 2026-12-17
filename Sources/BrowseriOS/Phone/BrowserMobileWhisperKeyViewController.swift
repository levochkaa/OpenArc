// BrowserMobileWhisperKeyViewController.swift

import SafariServices
import UIKit

// MARK: - BrowserMobileWhisperKeyViewController

/// Settings ▸ Whisper Dictation: the person's OpenAI key. With one, dictation
/// sends its recording to OpenAI's Whisper instead of the system's recognizer.
/// The key is saved as it is typed, in iCloud Keychain.
final class BrowserMobileWhisperKeyViewController: UITableViewController, UITextFieldDelegate {
    // MARK: Internal

    /// The key was saved or removed.
    var didChange: (() -> Void)?

    // MARK: Private

    private let field = UITextField()

    private var hasKey: Bool { BrowserDictationKey.read()?.isEmpty == false }

    init() {
        super.init(style: .insetGrouped)
        title = String(mobile: "Whisper Dictation")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        tableView.keyboardDismissMode = .onDrag
        field.text = BrowserDictationKey.read()
        field.placeholder = "sk-…"
        field.isSecureTextEntry = true
        field.autocapitalizationType = .none
        field.autocorrectionType = .no
        field.spellCheckingType = .no
        field.smartDashesType = .no
        field.smartQuotesType = .no
        field.clearButtonMode = .whileEditing
        field.returnKeyType = .done
        field.accessibilityIdentifier = "browser.settings.whisper.key"
        field.accessibilityLabel = String(mobile: "OpenAI API Key")
        field.delegate = self
        field.addAction(UIAction { [weak self] _ in self?.save() }, for: .editingChanged)
    }

    override func numberOfSections(in _: UITableView) -> Int {
        hasKey ? 2 : 1
    }

    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int { section == 0 ? 2 : 1 }

    override func tableView(_: UITableView, titleForHeaderInSection section: Int) -> String? {
        section == 0 ? String(mobile: "OpenAI API Key") : nil
    }

    override func tableView(_: UITableView, titleForFooterInSection section: Int) -> String? {
        guard section == 0 else { return nil }
        return String(
            mobile: """
            Create an API key on OpenAI’s website and paste it above to use Whisper. When you pause, OpenArc sends the recording to OpenAI for transcription. Without a key, dictation uses system speech recognition. iCloud Keychain syncs the key across your iPhones and iPads. On Mac, enter it separately in Settings › Chat.
            """,
        )
    }

    override func tableView(_: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .default, reuseIdentifier: nil)
        if indexPath.section == 0, indexPath.row == 1 {
            var content = cell.defaultContentConfiguration()
            content.text = String(mobile: "Create an OpenAI API Key")
            content.textProperties.color = view.tintColor
            cell.contentConfiguration = content
            cell.accessoryView = UIImageView(image: UIImage(systemName: "arrow.up.right"))
            cell.accessibilityIdentifier = "browser.settings.whisper.create-key"
            cell.accessibilityTraits.insert(.link)
        } else if indexPath.section == 0 {
            cell.selectionStyle = .none
            field.translatesAutoresizingMaskIntoConstraints = false
            cell.contentView.addSubview(field)
            NSLayoutConstraint.activate([
                field.leadingAnchor.constraint(equalTo: cell.contentView.layoutMarginsGuide.leadingAnchor),
                field.trailingAnchor.constraint(equalTo: cell.contentView.layoutMarginsGuide.trailingAnchor),
                field.topAnchor.constraint(equalTo: cell.contentView.topAnchor),
                field.bottomAnchor.constraint(equalTo: cell.contentView.bottomAnchor),
                field.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
            ])
        } else {
            var content = cell.defaultContentConfiguration()
            content.text = String(mobile: "Remove Key")
            content.textProperties.color = .systemRed
            cell.contentConfiguration = content
            cell.accessibilityIdentifier = "browser.settings.whisper.remove"
        }
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard indexPath.section == 1 else {
            if indexPath.row == 1, let url = URL(string: "https://platform.openai.com/api-keys") {
                field.resignFirstResponder()
                present(SFSafariViewController(url: url), animated: true)
            } else {
                field.becomeFirstResponder()
            }
            return
        }
        field.text = ""
        save()
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        textField.resignFirstResponder()
        return true
    }

    private func save() {
        let hadKey = hasKey
        BrowserDictationKey.write(field.text)
        didChange?()
        guard hadKey != hasKey else { return }
        if hasKey {
            tableView.insertSections(IndexSet(integer: 1), with: .fade)
        } else {
            tableView.deleteSections(IndexSet(integer: 1), with: .fade)
        }
    }
}
