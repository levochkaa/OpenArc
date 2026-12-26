// BrowserMobileTipJarViewController.swift

import UIKit

/// Settings ▸ Support OpenArc: the one-time tips the App Store sells.
final class BrowserMobileTipJarViewController: UITableViewController {
    private enum State {
        case loading
        case unavailable
        case ready([BrowserMobileTip])
    }

    private let store: any BrowserMobileTipSelling
    private var state = State.loading
    private var buying: BrowserMobileTip?
    private var loading: Task<Void, Never>?

    init(store: any BrowserMobileTipSelling = BrowserMobileTipJar.shared) {
        self.store = store
        super.init(style: .insetGrouped)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    deinit { loading?.cancel() }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Support OpenArc")
        navigationItem.backButtonDisplayMode = .minimal
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 52
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "Tip")
        load()
    }

    // MARK: - Table

    override func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int {
        if case .ready(let tips) = state { tips.count } else { 1 }
    }

    override func tableView(_: UITableView, titleForHeaderInSection _: Int) -> String? {
        String(mobile: "One-Time Tip")
    }

    override func tableView(_: UITableView, titleForFooterInSection _: Int) -> String? {
        let purpose = String(
            mobile: "OpenArc is free and open source. Tips pay for its development and don’t unlock anything.",
        )
        guard case .unavailable = state else { return purpose }
        return String(mobile: "Tips aren’t available right now.") + "\n\n" + purpose
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "Tip", for: indexPath)
        var content = UIListContentConfiguration.valueCell()
        content.directionalLayoutMargins.top = 15
        content.directionalLayoutMargins.bottom = 15
        content.textProperties.numberOfLines = 0
        cell.accessoryView = nil
        cell.selectionStyle = .default
        cell.accessibilityTraits = .button
        switch state {
        case .loading:
            // The text holds the row's height for the spinner.
            content.text = " "
            cell.accessoryView = Self.spinner()
            cell.selectionStyle = .none
            cell.accessibilityTraits = .updatesFrequently
            cell.accessibilityIdentifier = "browser.tips.loading"
        case .unavailable:
            content.text = String(mobile: "Try Again")
            content.textProperties.color = .tintColor
            cell.accessibilityIdentifier = "browser.tips.retry"
        case .ready(let tips):
            let tip = tips[indexPath.row]
            content.text = tip.size.name
            content.secondaryText = tip.price
            content.secondaryTextProperties.color = .tintColor
            if tip == buying {
                content.secondaryText = nil
                cell.accessoryView = Self.spinner()
            } else if buying != nil {
                content.textProperties.color = .tertiaryLabel
                content.secondaryTextProperties.color = .tertiaryLabel
                cell.accessibilityTraits.insert(.notEnabled)
            }
            cell.accessibilityIdentifier = "browser.tips." + tip.size.rawValue
        }
        cell.contentConfiguration = content
        return cell
    }

    override func tableView(_: UITableView, shouldHighlightRowAt _: IndexPath) -> Bool {
        if case .loading = state { false } else { buying == nil }
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        switch state {
        case .loading: break
        case .unavailable: load()
        case .ready(let tips): Task { await buy(tips[indexPath.row]) }
        }
    }

    private static func spinner() -> UIActivityIndicatorView {
        let spinner = UIActivityIndicatorView(style: .medium)
        spinner.startAnimating()
        return spinner
    }

    // MARK: - Purchase

    func buy(_ tip: BrowserMobileTip) async {
        guard buying == nil else { return }
        buying = tip
        tableView.reloadData()
        let title: String?
        var message: String?
        do {
            title =
                switch try await store.buy(tip, in: view.window?.windowScene) {
                case .paid: String(mobile: "Thank you for supporting OpenArc!")
                case .pending: String(mobile: "Your tip is waiting for approval.")
                case .cancelled: nil
                }
        } catch {
            title = String(mobile: "The tip didn’t go through.")
            message = error.localizedDescription
        }
        buying = nil
        tableView.reloadData()
        guard let title else { return }
        let alert = UIAlertController(title: title, message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: String(mobile: "OK"), style: .default))
        present(alert, animated: true)
    }

    private func load() {
        show(.loading)
        loading?.cancel()
        loading = Task { [weak self, store] in
            let tips = await (try? store.tips()) ?? []
            guard !Task.isCancelled else { return }
            self?.show(tips.isEmpty ? .unavailable : .ready(tips))
        }
    }

    private func show(_ state: State) {
        self.state = state
        tableView.reloadData()
    }
}
