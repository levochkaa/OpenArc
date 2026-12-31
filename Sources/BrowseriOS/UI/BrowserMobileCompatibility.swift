// BrowserMobileCompatibility.swift

import UIKit

extension DispatchTime {
    func elapsed(until end: Self) -> BrowserDelay {
        .init(nanoseconds: end.uptimeNanoseconds - min(end.uptimeNanoseconds, uptimeNanoseconds))
    }
}

extension UIView {
    static func browserSpring(
        springDuration: TimeInterval,
        bounce: CGFloat = 0,
        initialSpringVelocity: CGFloat = 0,
        delay: TimeInterval = 0,
        options: AnimationOptions = [],
        animations: @escaping () -> Void,
        completion: ((Bool) -> Void)? = nil,
    ) {
        if #available(iOS 17,*) {
            animate(
                springDuration: springDuration,
                bounce: bounce,
                initialSpringVelocity: initialSpringVelocity,
                delay: delay,
                options: options,
                animations: animations,
                completion: completion,
            )
        } else {
            animate(
                withDuration: springDuration,
                delay: delay,
                usingSpringWithDamping: max(0.1, 1 - bounce),
                initialSpringVelocity: initialSpringVelocity,
                options: options,
                animations: animations,
                completion: completion,
            )
        }
    }
}

// MARK: - BrowserEmptyList

struct BrowserEmptyList {
    var image: UIImage?
    var text: String?
    var secondaryText: String?
    var actionTitle: String?
    var action: (() -> Void)?
    var secondActionTitle: String?
    var secondAction: (() -> Void)?
}

extension UITableViewController {
    /// Sits behind the rows and is named to VoiceOver, which otherwise reads a table without rows as "Empty list"
    /// and cannot reach the message's buttons.
    var browserEmptyListText: String? {
        guard #available(iOS 17, *) else { return nil }
        return (tableView.backgroundView as? BrowserEmptyListView)?.message.text
    }

    func setBrowserEmptyList(_ message: BrowserEmptyList?) {
        defer { tableView.accessibilityElements = tableView.backgroundView.map { [$0] } }
        if #available(iOS 17,*) {
            guard let message else {
                tableView.backgroundView = nil
                return
            }
            let background = tableView.backgroundView as? BrowserEmptyListView ?? BrowserEmptyListView()
            background.message = message
            if tableView.backgroundView !== background {
                tableView.backgroundView = background
            }
        } else {
            tableView.backgroundView = message.map { value -> UIView in
                let label = UILabel()
                label.numberOfLines = 0
                label.textAlignment = .center
                label.textColor = .secondaryLabel
                label.text = [value.text, value.secondaryText].compactMap(\.self).joined(separator: "\n")
                let background = UIView()
                let buttons = BrowserEmptyListButtons()
                buttons.message = value
                label.translatesAutoresizingMaskIntoConstraints = false
                background.addSubview(label)
                buttons.stand(in: background, under: label)
                NSLayoutConstraint.activate([
                    label.topAnchor.constraint(equalTo: background.safeAreaLayoutGuide.topAnchor),
                    label.leadingAnchor.constraint(equalTo: background.layoutMarginsGuide.leadingAnchor),
                    label.trailingAnchor.constraint(equalTo: background.layoutMarginsGuide.trailingAnchor),
                ])
                return background
            }
        }
    }
}

// MARK: - BrowserEmptyListButtons

/// What an empty list offers to do: wide buttons at the bottom, by the thumb, the first of them filled. On a short
/// screen they stand side by side.
private final class BrowserEmptyListButtons: UIStackView {
    var message = BrowserEmptyList() {
        didSet { update() }
    }

    private var bottom: NSLayoutConstraint?
    /// Where the message ends: over the buttons, or, without any, at the screen's bottom or the keyboard.
    private var contentOverButtons: NSLayoutConstraint?
    private var contentAlone: NSLayoutConstraint?
    private let first = UIButton()
    private let second = UIButton()

    init() {
        super.init(frame: .zero)
        axis = .vertical
        distribution = .fillEqually
        spacing = 10
        first.addAction(UIAction { [weak self] _ in self?.message.action?() }, for: .primaryActionTriggered)
        second.addAction(UIAction { [weak self] _ in self?.message.secondAction?() }, for: .primaryActionTriggered)
        for button in [first, second] {
            // The message takes the rest of the screen, not they.
            button.setContentHuggingPriority(.required, for: .vertical)
            button.setContentCompressionResistancePriority(.required, for: .vertical)
            addArrangedSubview(button)
        }
        update()
    }

    @available(*, unavailable) required init(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    @available(iOS, deprecated: 17.0)
    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        update()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        // A table tells its background nothing of the home indicator's strip.
        let lift = -12 - (window?.safeAreaInsets.bottom ?? 0)
        if bottom?.constant != lift { bottom?.constant = lift }
    }

    private static func look(_ title: String?, isMain: Bool) -> UIButton.Configuration {
        var look = isMain ? UIButton.Configuration.filled() : .gray()
        look.title = title
        look.titleTextAttributesTransformer = UIConfigurationTextAttributesTransformer { attributes in
            var attributes = attributes
            attributes.font = .preferredFont(forTextStyle: .headline)
            return attributes
        }
        look.cornerStyle = .capsule
        look.buttonSize = .large
        if !isMain { look.baseForegroundColor = .label }
        return look
    }

    /// `content` keeps the room over the buttons, or all of it without any.
    func stand(in view: UIView, under content: UIView) {
        translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(self)
        let width = widthAnchor.constraint(equalTo: view.safeAreaLayoutGuide.widthAnchor, constant: -48)
        width.priority = .defaultHigh
        let bottom = bottomAnchor.constraint(equalTo: view.bottomAnchor, constant: -12)
        bottom.priority = .defaultHigh
        self.bottom = bottom
        contentOverButtons = topAnchor.constraint(equalTo: content.bottomAnchor, constant: 12)
        contentAlone = content.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor)
        NSLayoutConstraint.activate([
            width,
            widthAnchor.constraint(lessThanOrEqualToConstant: 440),
            centerXAnchor.constraint(equalTo: view.safeAreaLayoutGuide.centerXAnchor),
            bottomAnchor.constraint(lessThanOrEqualTo: view.keyboardLayoutGuide.topAnchor, constant: -12),
            bottom,
        ])
        update()
    }

    private func update() {
        axis = traitCollection.verticalSizeClass == .compact ? .horizontal : .vertical
        let hasFirst = message.actionTitle != nil
        first.isHidden = !hasFirst
        second.isHidden = message.secondActionTitle == nil
        isHidden = first.isHidden && second.isHidden
        // The one that goes leaves first, or the two fight for a moment.
        (isHidden ? contentOverButtons : contentAlone)?.isActive = false
        (isHidden ? contentAlone : contentOverButtons)?.isActive = true
        first.configuration = Self.look(message.actionTitle, isMain: true)
        second.configuration = Self.look(message.secondActionTitle, isMain: !hasFirst)
    }
}

// MARK: - BrowserEmptyListView

@available(iOS 17, *) private final class BrowserEmptyListView: UIView {
    var message = BrowserEmptyList() {
        didSet {
            content.configuration = configuration
            buttons.message = message
        }
    }

    private let buttons = BrowserEmptyListButtons()

    private let content = UIContentUnavailableView(configuration: .empty())

    private var configuration: UIContentUnavailableConfiguration {
        var config = UIContentUnavailableConfiguration.empty()
        config.image = message.image
        config.text = message.text
        config.secondaryText = message.secondaryText
        return config
    }

    override init(frame: CGRect) {
        super.init(frame: frame)
        content.translatesAutoresizingMaskIntoConstraints = false
        addSubview(content)
        NSLayoutConstraint.activate([
            content.topAnchor.constraint(equalTo: safeAreaLayoutGuide.topAnchor),
            content.leadingAnchor.constraint(equalTo: leadingAnchor),
            content.trailingAnchor.constraint(equalTo: trailingAnchor),
        ])
        buttons.stand(in: self, under: content)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError("init(coder:) is not used")
    }
}
