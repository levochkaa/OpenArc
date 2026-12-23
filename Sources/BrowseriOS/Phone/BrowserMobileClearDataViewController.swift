// BrowserMobileClearDataViewController.swift

import UIKit
import WebKit

final class BrowserMobileClearDataViewController: UIViewController {
    enum Category: String, CaseIterable {
        case history, cache, sites

        var title: String {
            switch self {
            case .history: String(mobile: "Clear History")
            case .cache: String(mobile: "Clear Cache")
            case .sites: String(mobile: "Clear Cookies and Site Data")
            }
        }
    }

    private let store: WKWebsiteDataStore
    /// Clears what the app itself keeps of the sites, along with history.
    private let clearPageTraces: @MainActor () async -> Void
    private let content = UIStackView()
    private let clear = UIButton(type: .system)
    private var switches = [Category: UISwitch]()

    init(store: WKWebsiteDataStore, clearPageTraces: @escaping @MainActor () async -> Void) {
        self.store = store
        self.clearPageTraces = clearPageTraces
        super.init(nibName: nil, bundle: nil)
        preferredContentSize = CGSize(width: 430, height: 340)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Clear Data")
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            systemItem: .close,
            primaryAction: UIAction { [weak self] _ in
                self?.dismiss(animated: true)
            },
        )
        // A compact sheet can inherit the presenting window's light glass
        // even when Settings uses dark controls.
        let backdrop = UIView(frame: view.bounds)
        backdrop.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        backdrop.backgroundColor = UIColor.systemGroupedBackground.withAlphaComponent(0.94)
        view.addSubview(backdrop)
        let scroll = UIScrollView()
        scroll.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(scroll)
        content.translatesAutoresizingMaskIntoConstraints = false
        content.axis = .vertical
        content.spacing = 24
        scroll.addSubview(content)
        let group = UIStackView()
        group.axis = .vertical
        group.backgroundColor = .secondarySystemFill
        group.layer.cornerCurve = .continuous
        group.layer.cornerRadius = 14
        content.addArrangedSubview(group)
        for category in Category.allCases {
            let label = UILabel()
            label.text = category.title
            label.numberOfLines = 0
            label.font = .preferredFont(forTextStyle: .body)
            label.adjustsFontForContentSizeCategory = true
            label.isAccessibilityElement = false
            let toggle = UISwitch()
            toggle.isOn = true
            toggle.accessibilityLabel = category.title
            toggle.accessibilityIdentifier = "browser.clear." + category.rawValue
            toggle.addTarget(self, action: #selector(updateClear), for: .valueChanged)
            switches[category] = toggle
            let row = UIStackView(arrangedSubviews: [label, toggle])
            row.alignment = .center
            row.spacing = 10
            row.isLayoutMarginsRelativeArrangement = true
            row.directionalLayoutMargins = .init(top: 9, leading: 16, bottom: 9, trailing: 16)
            group.addArrangedSubview(row)
            if category != .sites {
                let line = UIView()
                line.backgroundColor = .separator
                line.translatesAutoresizingMaskIntoConstraints = false
                row.addSubview(line)
                NSLayoutConstraint.activate([
                    line.heightAnchor.constraint(equalToConstant: 1 / traitCollection.displayScale),
                    line.bottomAnchor.constraint(equalTo: row.bottomAnchor),
                    line.leadingAnchor.constraint(equalTo: label.leadingAnchor),
                    line.trailingAnchor.constraint(equalTo: toggle.trailingAnchor),
                ])
            }
        }
        var style = UIButton.Configuration.filled()
        style.title = String(mobile: "Clear")
        style.baseBackgroundColor = .systemIndigo
        style.cornerStyle = .large
        clear.configuration = style
        clear.accessibilityIdentifier = "browser.clear.confirm"
        clear.addTarget(self, action: #selector(clearSelected), for: .touchUpInside)
        content.addArrangedSubview(clear)
        let guide = scroll.contentLayoutGuide
        NSLayoutConstraint.activate([
            scroll.leadingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: view.safeAreaLayoutGuide.trailingAnchor),
            scroll.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            scroll.bottomAnchor.constraint(equalTo: view.safeAreaLayoutGuide.bottomAnchor),
            content.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor, constant: -40),
            content.topAnchor.constraint(equalTo: guide.topAnchor, constant: 12),
            content.leadingAnchor.constraint(equalTo: guide.leadingAnchor, constant: 20),
            content.trailingAnchor.constraint(equalTo: guide.trailingAnchor, constant: -20),
            content.bottomAnchor.constraint(equalTo: guide.bottomAnchor, constant: -20),
            clear.heightAnchor.constraint(greaterThanOrEqualToConstant: 46),
        ])
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let height = ceil(content.bounds.height + 32 + (navigationController?.navigationBar.frame.height ?? 0))
        guard content.bounds.height > 0, preferredContentSize.height != height else { return }
        preferredContentSize.height = height
        if #available(iOS 16, *) { navigationController?.sheetPresentationController?.invalidateDetents() }
    }

    static func types(for selection: Set<Category>) -> Set<String> {
        let all = WKWebsiteDataStore.allWebsiteDataTypes()
        let cache = Set([
            WKWebsiteDataTypeDiskCache,
            WKWebsiteDataTypeMemoryCache,
            WKWebsiteDataTypeFetchCache,
            "WKWebsiteDataTypeOfflineWebApplicationCache",
        ])
        var history = Set<String>()
        if #available(iOS 17, *) { history.insert(WKWebsiteDataTypeSearchFieldRecentSearches) }
        if #available(iOS 26, *) { history.insert(WKWebsiteDataTypeScreenTime) }
        var types = selection.contains(.sites) ? all.subtracting(cache).subtracting(history) : []
        if selection.contains(.cache) { types.formUnion(cache) }
        if selection.contains(.history) { types.formUnion(history) }
        return types.intersection(all)
    }

    @objc private func updateClear() {
        clear.isEnabled = switches.values.contains(where: \.isOn)
    }

    @objc private func clearSelected() {
        let selection = Set(switches.compactMap { $0.value.isOn ? $0.key : nil })
        guard !selection.isEmpty, clear.isEnabled else { return }
        clear.isEnabled = false
        clear.configuration?.showsActivityIndicator = true
        switches.values.forEach { $0.isEnabled = false }
        navigationItem.rightBarButtonItem?.isEnabled = false
        navigationController?.isModalInPresentation = true
        Task { [store, clearPageTraces] in
            let types = Self.types(for: selection)
            if !types.isEmpty { await store.removeData(ofTypes: types, modifiedSince: .distantPast) }
            if selection.contains(.history) {
                BrowserWebKitEngine.clearHistory(in: store)
                await clearPageTraces()
            }
            dismiss(animated: true)
        }
    }
}
