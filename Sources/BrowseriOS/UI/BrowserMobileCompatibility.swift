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
                var buttons = [UIButton]()
                if let title = value.actionTitle, let action = value.action {
                    buttons.append(UIButton(
                        configuration: .borderedProminent(), primaryAction: UIAction(title: title) { _ in action() },
                    ))
                }
                if let title = value.secondActionTitle, let action = value.secondAction {
                    buttons.append(UIButton(
                        configuration: .bordered(), primaryAction: UIAction(title: title) { _ in action() },
                    ))
                }
                guard !buttons.isEmpty else { return label }
                let stack = UIStackView(arrangedSubviews: [label] + buttons)
                stack.axis = .vertical
                stack.alignment = .center
                stack.spacing = 16
                stack.translatesAutoresizingMaskIntoConstraints = false
                let background = UIView()
                background.addSubview(stack)
                NSLayoutConstraint.activate([
                    stack.centerYAnchor.constraint(equalTo: background.centerYAnchor),
                    stack.leadingAnchor.constraint(equalTo: background.layoutMarginsGuide.leadingAnchor),
                    stack.trailingAnchor.constraint(equalTo: background.layoutMarginsGuide.trailingAnchor),
                ])
                return background
            }
        }
    }
}

// MARK: - BrowserEmptyListView

@available(iOS 17, *) private final class BrowserEmptyListView: UIView {
    var message = BrowserEmptyList() {
        didSet { content.configuration = configuration }
    }

    private let content = UIContentUnavailableView(configuration: .empty())

    private var configuration: UIContentUnavailableConfiguration {
        var config = UIContentUnavailableConfiguration.empty()
        config.image = message.image
        config.text = message.text
        config.secondaryText = message.secondaryText
        if let title = message.actionTitle, let action = message.action {
            config.button = .borderedProminent()
            config.button.title = title
            config.buttonProperties.primaryAction = UIAction { _ in action() }
        }
        if let title = message.secondActionTitle, let action = message.secondAction {
            config.secondaryButton = .bordered()
            config.secondaryButton.title = title
            config.secondaryButtonProperties.primaryAction = UIAction { _ in action() }
        }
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
            content.bottomAnchor.constraint(equalTo: keyboardLayoutGuide.topAnchor),
        ])
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError("init(coder:) is not used")
    }
}
