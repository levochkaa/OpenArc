// BrowserMobileSummaryViewController.swift

import SafariServices
import UIKit

// MARK: - BrowserMobileSummarySettings

final class BrowserMobileSummarySettings: UITableViewController, @preconcurrency SFSafariViewControllerDelegate {
    typealias Service = BrowserMobileSummaries

    private var login: Task<Void, Never>?

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Page Summaries")
    }

    override func numberOfSections(in _: UITableView) -> Int { 2 }
    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int { section == 0 ? 2 : 1 }
    override func tableView(_: UITableView, titleForFooterInSection section: Int) -> String? {
        section == 0
            ?
            String(
                mobile: "Apple Intelligence processes text on your device. Choosing ChatGPT sends page text to OpenAI only when you tap Summarize. Private tabs always use Apple Intelligence.",
            )
            : nil
    }

    override func tableView(_: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = UITableViewCell(style: .subtitle, reuseIdentifier: nil)
        if path.section == 1 {
            cell.textLabel?.text = Service.signedIn
                ? String(mobile: "Sign Out of ChatGPT")
                : BrowserStrings.chatSignInButton
            cell.textLabel?.textColor = Service.signedIn ? .systemRed : .systemBlue
        } else {
            let cloud = path.row == 1
            cell.textLabel?.text = cloud ? "ChatGPT" : "Apple Intelligence"
            if !cloud && !Service
                .hasAppleModel { cell.detailTextLabel?.text = String(mobile: "Unavailable on this device") }
            if cloud && !Service.signedIn { cell.detailTextLabel?.text = BrowserStrings.chatSignInButton }
            cell.accessoryType = cloud == Service.usesCloud ? .checkmark : .none
        }
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt path: IndexPath) {
        tableView.deselectRow(at: path, animated: true)
        if path.section == 0, path.row == 0 || Service.signedIn {
            UserDefaults.standard.set(path.row == 1, forKey: Service.preference)
        } else if Service.signedIn {
            do { try Service.signOut() } catch { failed() }
        } else { signIn(select: path.section == 0) }
        tableView.reloadData()
    }

    func safariViewControllerDidFinish(_: SFSafariViewController) { login?.cancel() }

    private func failed() {
        let alert = UIAlertController(
            title: String(mobile: "Couldn’t update ChatGPT sign-in"),
            message: nil,
            preferredStyle: .alert,
        )
        alert.addAction(.init(title: String(mobile: "OK"), style: .default))
        present(alert, animated: true)
    }

    private func signIn(select: Bool) {
        guard login == nil else { return }
        let key = "BrowserMobileSettings.summaryDeviceID"
        let id = UserDefaults.standard.string(forKey: key).flatMap(UUID.init(uuidString:)) ?? UUID()
        UserDefaults.standard.set(id.uuidString, forKey: key)
        let auth = BrowserChatGPTAuthorization.request(deviceID: id)
        let browser = SFSafariViewController(url: auth.url)
        browser.delegate = self
        let server = BrowserChatGPTCallbackServer()
        present(browser, animated: true)
        login = Task { [weak self] in
            defer { server.stop()
                self?.login = nil
            }
            do {
                let url = try await server.callbackURL()
                let result = try BrowserChatGPTAuthorization.callback(from: url, state: auth.state)
                _ = try await Service.exchange(
                    body: BrowserChatGPTAuthorization.tokenRequestBody(callback: result, verifier: auth.verifier),
                    clientID: result.clientID,
                )
                if select { UserDefaults.standard.set(true, forKey: Service.preference) }
                self?.tableView.reloadData()
                browser.dismiss(animated: true)
            } catch {
                if !Task.isCancelled { browser.dismiss(animated: true) { self?.failed() } }
            }
        }
    }
}

// MARK: - BrowserMobileSummaryViewController

final class BrowserMobileSummaryViewController: UIViewController {
    var isPrivate = false

    private let text = UITextView()
    private let symbol = UIImageView(image: UIImage(systemName: "sparkles"))
    private var task: Task<Void, Never>?
    private var page: BrowserMobilePageText?
    private var awaitingSettings = false

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Summary")
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            systemItem: .close,
            primaryAction: UIAction { [weak self] _ in self?.dismiss(animated: true) },
        )
        navigationItem.leftBarButtonItem = UIBarButtonItem(
            image: UIImage(systemName: "gearshape"),
            primaryAction: UIAction { [weak self] _ in
                guard let self else { return }
                task?.cancel()
                awaitingSettings = true
                navigationController?.pushViewController(
                    BrowserMobileSummarySettings(style: .insetGrouped),
                    animated: true,
                )
            },
        )
        view.backgroundColor = .systemBackground
        text.backgroundColor = .clear
        text.isEditable = false
        text.font = .preferredFont(forTextStyle: .title3)
        text.adjustsFontForContentSizeCategory = true
        text.textContainerInset = UIEdgeInsets(top: 8, left: 20, bottom: 28, right: 20)
        text.text = String(mobile: "Summarizing…")
        symbol.contentMode = .scaleAspectFit
        for child in [text, symbol] as [UIView] {
            child.translatesAutoresizingMaskIntoConstraints = false
            view.addSubview(child)
        }
        NSLayoutConstraint.activate([
            symbol.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor, constant: 12),
            symbol.leadingAnchor.constraint(equalTo: view.leadingAnchor, constant: 24),
            symbol.heightAnchor.constraint(equalToConstant: 32), symbol.widthAnchor.constraint(equalToConstant: 32),
            text.topAnchor.constraint(equalTo: symbol.bottomAnchor, constant: 8),
            text.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            text.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            text.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        if awaitingSettings { awaitingSettings = false
            show(page)
        }
    }

    override func viewWillDisappear(_ animated: Bool) {
        super.viewWillDisappear(animated)
        task?.cancel()
    }

    func show(_ value: BrowserMobilePageText?) {
        task?.cancel()
        page = value
        loadViewIfNeeded()
        symbol.removeAllSymbolEffects()
        let cloud = !isPrivate && BrowserMobileSummaries.usesCloud
        guard let value,!value.texts.isEmpty else { text.text = String(mobile: "No readable text on this page.")
            return
        }
        guard cloud ? BrowserMobileSummaries.signedIn : BrowserMobileSummaries.hasAppleModel else {
            text.text = isPrivate
                ? String(mobile: "Private summaries require Apple Intelligence.")
                : String(mobile: "Enable Apple Intelligence in Settings or choose ChatGPT in Page Summaries.")
            return
        }
        if !UIAccessibility.isReduceMotionEnabled { symbol.addSymbolEffect(.pulse, options: .repeating) }
        text.text = String(mobile: "Summarizing…")
        task = Task { [weak self] in
            defer { if !Task.isCancelled { self?.symbol.removeAllSymbolEffects() }}
            do {
                var first = true
                try await BrowserMobileSummaries
                    .summary(value.texts.joined(separator: "\n"), cloud: cloud) { [weak self] answer in
                        guard let self else { return }
                        text.text = answer
                        if first, !UIAccessibility.isReduceMotionEnabled {
                            first = false
                            text.alpha = 0
                            text.transform = .init(translationX: 0, y: 12)
                            UIView.animate(springDuration: 0.36) { self.text.alpha = 1
                                self.text.transform = .identity
                            }
                        }
                    }
            } catch {
                if !Task
                    .isCancelled
                {
                    self?.text.text = String(mobile: "Couldn’t summarize this page. Check your summary settings.")
                }
            }
        }
    }
}
