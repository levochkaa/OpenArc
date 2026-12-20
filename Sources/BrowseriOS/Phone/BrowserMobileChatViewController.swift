// BrowserMobileChatViewController.swift

import UIKit

/// Keep a conversation in memory only while the sheet is open.
final class BrowserMobileChatViewController: UIViewController, UITextFieldDelegate {
    private let question: String
    private let scroll = UIScrollView()
    private let messages = UIStackView()
    private let field = UITextField()
    private let send = UIButton(type: .system)
    private var history = [BrowserMobileSummaries.Message]()
    private var task: Task<Void, Never>?

    init(question: String) {
        self.question = question
        super.init(nibName: nil, bundle: nil)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = "ChatGPT"
        navigationItem.rightBarButtonItem = UIBarButtonItem(
            systemItem: .close,
            primaryAction: UIAction { [weak self] _ in self?.dismiss(animated: true) },
        )
        view.backgroundColor = .systemBackground
        messages.axis = .vertical
        messages.spacing = 18
        scroll.keyboardDismissMode = .interactive
        scroll.alwaysBounceVertical = true
        scroll.addSubview(messages)
        field.borderStyle = .roundedRect
        field.font = .preferredFont(forTextStyle: .body)
        field.adjustsFontForContentSizeCategory = true
        field.placeholder = String(mobile: "Ask a follow-up…")
        field.returnKeyType = .send
        field.delegate = self
        send.setImage(
            UIImage(systemName: "arrow.up.circle.fill", withConfiguration: UIImage.SymbolConfiguration(pointSize: 27)),
            for: .normal,
        )
        send.accessibilityLabel = String(mobile: "Send")
        send.addAction(UIAction { [weak self] _ in self?.submit() }, for: .touchUpInside)
        let input = UIStackView(arrangedSubviews: [field, send])
        input.spacing = 6
        view.addSubview(scroll)
        view.addSubview(input)
        for child in [messages, scroll, input] {
            child.translatesAutoresizingMaskIntoConstraints = false
        }
        let guide = view.readableContentGuide
        let content = scroll.contentLayoutGuide
        NSLayoutConstraint.activate([
            scroll.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            scroll.leadingAnchor.constraint(equalTo: guide.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: guide.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: input.topAnchor, constant: -12),
            messages.widthAnchor.constraint(equalTo: scroll.frameLayoutGuide.widthAnchor),
            messages.leadingAnchor.constraint(equalTo: content.leadingAnchor),
            messages.trailingAnchor.constraint(equalTo: content.trailingAnchor),
            messages.topAnchor.constraint(equalTo: content.topAnchor, constant: 12),
            messages.bottomAnchor.constraint(equalTo: content.bottomAnchor, constant: -12),
            input.leadingAnchor.constraint(equalTo: guide.leadingAnchor),
            input.trailingAnchor.constraint(equalTo: guide.trailingAnchor),
            input.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor, constant: -8),
            send.widthAnchor.constraint(equalToConstant: 44),
            input.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
        ])
        field.text = question
        submit()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        task?.cancel()
    }

    func textFieldShouldReturn(_: UITextField) -> Bool {
        submit()
        return false
    }

    private func label(_ text: String) -> UILabel {
        let label = UILabel()
        label.font = .preferredFont(forTextStyle: .body)
        label.adjustsFontForContentSizeCategory = true
        label.numberOfLines = 0
        label.text = text
        messages.addArrangedSubview(label)
        return label
    }

    private func submit() {
        guard task == nil, let text = field.text?.trimmingCharacters(in: .whitespacesAndNewlines),
              !text.isEmpty else { return }
        field.text = nil
        send.isEnabled = false
        let prompt = label(text)
        prompt.textAlignment = .right
        prompt.font = .preferredFont(forTextStyle: .headline)
        prompt.textColor = view.tintColor
        let answer = label("…")
        view.layoutIfNeeded()
        scroll.scrollRectToVisible(answer.frame, animated: true)
        let input = Array(history.suffix(12)) + [BrowserMobileSummaries.Message(role: "user", content: text)]
        task = Task { [weak self] in
            defer {
                self?.send.isEnabled = true
                self?.task = nil
            }
            do {
                var output = ""
                var last: CFTimeInterval = 0
                try await BrowserMobileSummaries.respond(
                    to: input,
                    instructions: "Answer concisely in the user’s language. Use plain text, with ## for headings only.",
                ) { value in
                    output = value
                    guard let self, CACurrentMediaTime() - last >= 0.1 else { return }
                    last = CACurrentMediaTime()
                    let scroll = self.scroll
                    let follows = scroll.contentOffset.y + scroll.bounds.height >= scroll.contentSize.height - 44
                    answer.attributedText = BrowserMobileSummaryViewController.formatted(value)
                    if follows, !scroll.isDragging {
                        self.view.layoutIfNeeded()
                        scroll.setContentOffset(
                            CGPoint(x: 0, y: max(0, scroll.contentSize.height - scroll.bounds.height)),
                            animated: false,
                        )
                    }
                }
                try Task.checkCancellation()
                answer.attributedText = BrowserMobileSummaryViewController.formatted(output)
                self?.history = input + [.init(role: "assistant", content: output)]
            } catch {
                answer.text = error.localizedDescription
                answer.textColor = .secondaryLabel
                if self?.field.text?.isEmpty == true { self?.field.text = text }
            }
        }
    }
}
