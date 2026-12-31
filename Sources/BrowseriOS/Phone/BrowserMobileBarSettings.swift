// BrowserMobileBarSettings.swift

import UIKit

// MARK: - BrowserMobileBarSettingsViewController

/// Settings ▸ Bottom Bar: the bar's looks to choose from, each shown as it is, and what else there is to choose about
/// it.
final class BrowserMobileBarSettingsViewController: UITableViewController {
    private enum Item: Equatable {
        case style(BrowserMobileBarStyle)
        /// Whether scrolling takes all of the bar away.
        case scroll(hides: Bool)
    }

    /// A card for each bar, and one for what scrolling does with the chosen one.
    private static let sections: [[Item]] =
        BrowserMobileBarStyle.allCases.map { [.style($0)] } + [[.scroll(hides: false), .scroll(hides: true)]]

    private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        super.init(style: .insetGrouped)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Bottom Bar")
        tableView.accessibilityIdentifier = "browser.barSettings"
        tableView.register(BrowserMobileBarChoiceCell.self, forCellReuseIdentifier: "Choice")
        tableView.register(UITableViewHeaderFooterView.self, forHeaderFooterViewReuseIdentifier: "Title")
        tableView.sectionHeaderHeight = UITableView.automaticDimension
        tableView.estimatedSectionHeaderHeight = 60
        tableView.estimatedRowHeight = 150
    }

    override func numberOfSections(in _: UITableView) -> Int { Self.sections.count }

    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int { Self.sections[section].count }

    /// A title of its own size parts what scrolling does from the bars.
    override func tableView(_ tableView: UITableView, viewForHeaderInSection section: Int) -> UIView? {
        guard isScroll(section),
              let header = tableView.dequeueReusableHeaderFooterView(withIdentifier: "Title") else { return nil }
        var content = UIListContentConfiguration.prominentInsetGroupedHeader()
        content.text = String(mobile: "On Scroll")
        content.directionalLayoutMargins.top = 32
        content.directionalLayoutMargins.bottom = 12
        header.contentConfiguration = content
        return header
    }

    override func tableView(_: UITableView, heightForHeaderInSection section: Int) -> CGFloat {
        isScroll(section) ? UITableView.automaticDimension : section == 0 ? 8 : 14
    }

    override func tableView(_: UITableView, heightForFooterInSection _: Int) -> CGFloat { .leastNormalMagnitude }
    override func tableView(_: UITableView, viewForFooterInSection _: Int) -> UIView? { nil }

    override func tableView(_ tableView: UITableView, cellForRowAt path: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "Choice", for: path)
        if let cell = cell as? BrowserMobileBarChoiceCell { show(Self.sections[path.section][path.row], in: cell) }
        return cell
    }

    override func tableView(_: UITableView, didSelectRowAt path: IndexPath) {
        switch Self.sections[path.section][path.row] {
        case .style(let style): style.save(in: defaults)
        case .scroll(let hides):
            defaults.set(hides, forKey: BrowserMobileTabLayout.hidesBarKey)
            NotificationCenter.default.post(name: BrowserMobileTabLayout.didChange, object: defaults)
        }
        for case let cell as BrowserMobileBarChoiceCell in tableView.visibleCells {
            guard let path = tableView.indexPath(for: cell) else { continue }
            show(Self.sections[path.section][path.row], in: cell)
        }
    }

    private func isScroll(_ section: Int) -> Bool { section == Self.sections.count - 1 }

    private func show(_ item: Item, in cell: BrowserMobileBarChoiceCell) {
        let chosen = BrowserMobileBarStyle.current(defaults)
        switch item {
        case .style(let style):
            cell.show(style.title, style: style, isChosen: style == chosen)
            cell.accessibilityIdentifier = "browser.barSettings.style.\(style.rawValue)"
        case .scroll(let hides):
            cell.show(
                String(mobile: hides ? "Hide Completely" : "Collapse"), style: chosen,
                scrolled: hides ? .hidden : .collapsed,
                isChosen: hides == defaults.bool(forKey: BrowserMobileTabLayout.hidesBarKey),
            )
            cell.accessibilityIdentifier = "browser.barSettings.scroll.\(hides ? "hide" : "collapse")"
        }
    }
}

// MARK: - BrowserMobileBarChoiceCell

/// A bar as it looks over a page, with its name and whether it is the chosen one under it.
private final class BrowserMobileBarChoiceCell: UITableViewCell {
    private let preview = BrowserMobileBarPreview()
    private let title = UILabel()
    private let mark = UIImageView()

    override init(style: CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        separatorInset = .zero
        isAccessibilityElement = true
        title.font = .preferredFont(forTextStyle: .body)
        title.adjustsFontForContentSizeCategory = true
        title.numberOfLines = 0
        mark.preferredSymbolConfiguration = .init(textStyle: .title3)
        mark.setContentHuggingPriority(.required, for: .horizontal)
        mark.setContentCompressionResistancePriority(.required, for: .horizontal)
        for view in [preview, title, mark] as [UIView] {
            view.translatesAutoresizingMaskIntoConstraints = false
            contentView.addSubview(view)
        }
        let bottom = title.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -13)
        // The table's own height for the cell comes first while it measures.
        bottom.priority = .defaultHigh
        NSLayoutConstraint.activate([
            preview.topAnchor.constraint(equalTo: contentView.topAnchor),
            preview.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            preview.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            preview.heightAnchor.constraint(equalToConstant: 108),
            title.topAnchor.constraint(equalTo: preview.bottomAnchor, constant: 13),
            title.leadingAnchor.constraint(equalTo: contentView.leadingAnchor, constant: 16),
            title.trailingAnchor.constraint(lessThanOrEqualTo: mark.leadingAnchor, constant: -12),
            mark.trailingAnchor.constraint(equalTo: contentView.trailingAnchor, constant: -16),
            mark.centerYAnchor.constraint(equalTo: title.centerYAnchor),
            bottom,
        ])
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    func show(
        _ name: String, style: BrowserMobileBarStyle, scrolled: BrowserMobileBarPreview.Scrolled? = nil, isChosen: Bool,
    ) {
        title.text = name
        preview.show(style, scrolled: scrolled)
        mark.image = UIImage(systemName: isChosen ? "checkmark.circle.fill" : "circle")
        mark.tintColor = isChosen ? .systemBlue : .tertiaryLabel
        accessibilityLabel = name
        accessibilityTraits = isChosen ? [.button, .selected] : .button
    }
}

// MARK: - BrowserMobileBarPreview

/// The browser's own bar over a made-up page, so the picture is the bar as it is. It takes no touches, and VoiceOver
/// does not see it.
final class BrowserMobileBarPreview: UIView {
    /// What a page scrolled down leaves of the bar.
    enum Scrolled { case collapsed, hidden }

    private static let page = UIColor { UIColor(white: $0.userInterfaceStyle == .dark ? 0.07 : 0.93, alpha: 1) }
    private static let text = UIColor { UIColor(white: $0.userInterfaceStyle == .dark ? 0.32 : 0.74, alpha: 1) }

    /// The widths of the page's lines of text, as shares of the room for them.
    private static let lines: [CGFloat] = [0.62, 1, 0.94, 0.98, 0.7, 1, 0.9]

    let bar = BrowserMobilePhoneBarView(frame: CGRect(x: 0, y: 0, width: 320, height: 68))

    private var scrolled: Scrolled?
    /// The home indicator, which tells the bar's strip from the page under it.
    private let indicator = UIView()
    private let page = lines.map { _ in UIView() }

    override init(frame: CGRect) {
        super.init(frame: frame)
        clipsToBounds = true
        isUserInteractionEnabled = false
        accessibilityElementsHidden = true
        backgroundColor = Self.page
        for line in page {
            line.backgroundColor = Self.text
            line.layer.cornerRadius = 3.5
            addSubview(line)
        }
        addSubview(bar.edgeBlur)
        addSubview(bar)
        indicator.backgroundColor = .label
        indicator.layer.cornerRadius = 2
        addSubview(indicator)
        bar.sideInsets = (0, 0)
        bar.updateAddress("example.com", isInsecure: false, isLoading: false)
        Self.forgetNames(bar)
        if #available(iOS 17,*) {
            registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: Self, _) in self.setNeedsLayout() }
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        bar.isDark = traitCollection.userInterfaceStyle == .dark
        let safeBottom: CGFloat = scrolled == nil ? 0 : 34
        bar.safeBottom = safeBottom
        let height = bar.style.isFloating
            ? BrowserMobileFloatingBarLayout.height(safeBottom: safeBottom)
            : BrowserMobilePhoneBarView.height(safeBottom: safeBottom, collapsed: false)
        // The address's glass shrinks in place; the other bars slide down to their strip.
        let drop = scrolled == nil || bar.style == .address
            ? 0
            : height - BrowserMobilePhoneBarView.height(safeBottom: safeBottom, collapsed: true)
        bar.frame = CGRect(x: 0, y: bounds.height - height + drop, width: bounds.width, height: height)
        indicator.frame = CGRect(x: bounds.midX - 60, y: bounds.height - 12, width: 120, height: 4)
        bar.layoutIfNeeded()
        bar.edgeBlur.frame = CGRect(
            x: 0, y: bar.frame.minY - BrowserMobileEdgeBlur.reach, width: bounds.width,
            height: height + BrowserMobileEdgeBlur.reach,
        )
        let room = bounds.width - 40
        for (index, line) in page.enumerated() {
            line.frame = CGRect(x: 20, y: 14 + CGFloat(index) * 15, width: room * Self.lines[index], height: 7)
        }
    }

    @available(iOS, deprecated: 17.0)
    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if #available(iOS 17, *) { return }
        setNeedsLayout()
    }

    /// The names a check finds the browser's bar by are that one's alone.
    private static func forgetNames(_ view: UIView) {
        view.accessibilityIdentifier = nil
        view.subviews.forEach(forgetNames)
    }

    func show(_ style: BrowserMobileBarStyle, scrolled: Scrolled? = nil) {
        self.scrolled = scrolled
        bar.style = style
        bar.isHidden = scrolled == .hidden
        bar.setCollapsed(scrolled != nil)
        indicator.isHidden = scrolled == nil
        setNeedsLayout()
    }
}
