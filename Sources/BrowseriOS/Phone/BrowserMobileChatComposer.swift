// BrowserMobileChatComposer.swift

import UIKit

final class BrowserMobileChatComposer: UIView, UITextViewDelegate {
    override var keyCommands: [UIKeyCommand]? {
        [UIKeyCommand(input: "\r", modifierFlags: .command, action: #selector(submit))]
    }

    var onSend: ((String) -> Void)?
    var onStop: (() -> Void)?
    var onError: ((String) -> Void)?
    var responding = false { didSet { update() } }

    private let bubble = UIVisualEffectView(effect: nil)
    private let field = UITextView()
    private let hint = UILabel()
    private let microphone = UIButton(type: .system)
    private let send = UIButton(type: .system)
    private let dictation = BrowserMobileDictation()
    private var prefix = ""

    var hasDraft: Bool { !field.text.isEmpty }

    private var draft: String { field.text.trimmingCharacters(in: .whitespacesAndNewlines) }

    override init(frame: CGRect) {
        super.init(frame: frame)
        applyMaterial()
        addSubview(bubble)
        bubble.layer.borderColor = UIColor.white.withAlphaComponent(0.24).cgColor
        bubble.clipsToBounds = true
        bubble.layer.cornerCurve = .continuous
        for child in [field, hint, microphone, send] {
            bubble.contentView.addSubview(child)
        }

        field.delegate = self
        field.backgroundColor = .clear
        field.font = .preferredFont(forTextStyle: .body)
        field.adjustsFontForContentSizeCategory = true
        field.textContainer.lineFragmentPadding = 0
        field.textContainerInset = .zero
        field.accessibilityLabel = String(mobile: "Ask a follow-up…")
        hint.font = field.font
        hint.adjustsFontForContentSizeCategory = true
        hint.textColor = .secondaryLabel
        hint.text = field.accessibilityLabel
        hint.isAccessibilityElement = false
        microphone.addAction(UIAction { [weak self] _ in self?.dictate() }, for: .touchUpInside)
        send.addAction(UIAction { [weak self] _ in self?.activate() }, for: .touchUpInside)
        dictation.taskHint = .dictation
        dictation.onListeningChange = { [weak self] _ in self?.update() }
        dictation.onError = { [weak self] reason in self?.onError?(reason) }
        dictation.onText = { [weak self] text in
            guard let self else { return }
            field.text = prefix + text
            update()
        }
        update()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        // A chat outlives its screen, and Settings may have changed since.
        if window != nil { applyMaterial() }
    }

    override func sizeThatFits(_ size: CGSize) -> CGSize {
        let text = field.sizeThatFits(CGSize(width: max(1, size.width - 114), height: .greatestFiniteMagnitude))
        let line = ceil(field.font?.lineHeight ?? 21)
        return CGSize(
            width: size.width,
            height: max(54, min(max(line, ceil(text.height)), line * 5, max(line, size.height - 30)) + 30),
        )
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        bubble.frame = bounds
        bubble.layer.cornerRadius = 27
        let width = max(1, bounds.width - 114)
        let line = ceil(field.font?.lineHeight ?? 21)
        let height = bounds.height - 30
        field.frame = CGRect(x: 20, y: 15, width: width, height: height)
        hint.frame = CGRect(x: 20, y: (bounds.height - line) / 2, width: width, height: line)
        microphone.frame = CGRect(x: bounds.width - 92, y: bounds.height - 49, width: 44, height: 44)
        send.frame = CGRect(x: bounds.width - 49, y: bounds.height - 49, width: 44, height: 44)
    }

    func textViewDidChange(_: UITextView) {
        if dictation.isListening { dictation.stop() }
        update()
    }

    func stopDictation() { dictation.stop() }

    private func applyMaterial() {
        if #available(iOS 26, *), BrowserMobileGlass.isOn() {
            let glass = UIGlassEffect()
            glass.isInteractive = true
            bubble.effect = glass
            bubble.layer.borderWidth = 0
        } else {
            bubble.effect = UIBlurEffect(style: .systemMaterialDark)
            bubble.layer.borderWidth = 0.5
        }
    }

    private func update() {
        hint.isHidden = !field.text.isEmpty
        let listening = dictation.isListening
        microphone.tintColor = listening ? .systemRed : .white
        microphone.setImage(
            UIImage(
                systemName: listening ? "waveform" : "mic",
                withConfiguration: UIImage.SymbolConfiguration(pointSize: 20),
            ),
            for: .normal,
        )
        microphone.accessibilityLabel = listening ? String(mobile: "Stop Dictation") : String(mobile: "Dictate")
        send.setImage(
            UIImage(
                systemName: responding ? "stop.circle.fill" : "arrow.up.circle.fill",
                withConfiguration: UIImage.SymbolConfiguration(
                    pointSize: 32,
                    weight: .medium,
                ),
            ),
            for: .normal,
        )
        send.tintColor = .white
        send.accessibilityLabel = responding ? BrowserStrings.chatStop : String(mobile: "Send")
        send.isEnabled = responding || !draft.isEmpty
        superview?.setNeedsLayout()
    }

    private func dictate() {
        if dictation.isListening {
            dictation.finish()
        } else {
            prefix = draft.isEmpty ? "" : draft + " "
            dictation
                .start(
                    language: BrowserMobileVoiceSearchLanguages
                        .language(keyboard: field.textInputMode?.primaryLanguage),
                )
        }
    }

    private func activate() {
        if responding { onStop?() } else { submit() }
    }

    @objc private func submit() {
        let text = draft
        guard !responding, !text.isEmpty else { return }
        dictation.stop()
        field.text = ""
        update()
        onSend?(text)
    }
}
