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

extension UIViewController {
    func setBrowserEmptyList(_ message: BrowserEmptyList?) {
        if #available(iOS 17,*) {
            contentUnavailableConfiguration = message.map { value in
                var config = UIContentUnavailableConfiguration.empty()
                config.image = value.image
                config.text = value.text
                config.secondaryText = value.secondaryText
                if let title = value.actionTitle, let action = value.action {
                    config.button = .borderedProminent()
                    config.button.title = title
                    config.buttonProperties.primaryAction = UIAction { _ in action() }
                }
                if let title = value.secondActionTitle, let action = value.secondAction {
                    config.secondaryButton = .bordered()
                    config.secondaryButton.title = title
                    config.secondaryButtonProperties.primaryAction = UIAction { _ in action() }
                }
                return config
            }
        } else {
            let table = (view as? UITableView) ?? view.subviews.compactMap { $0 as? UITableView }.first
            table?.backgroundView = message.map { value -> UIView in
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
