// BrowserMobileChatViewController.swift

import SafariServices
import UIKit
import WebKit

/// A local transcript hosted within a browser tab.
final class BrowserMobileChatViewController: BrowserMobileAnswerViewController, WKNavigationDelegate {
    private typealias Turn = BrowserMobileChatThread.Turn

    private final class Actions: NSObject, WKScriptMessageHandler {
        weak var chat: BrowserMobileChatViewController?

        func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
            guard let body = message.body as? [String: Any], let chat else { return }
            switch body["name"] as? String {
            case "copy":
                if let text = body["value"] as? String { UIPasteboard.general.string = text }
            case "retry":
                if let id = body["value"] as? Int, id == chat.turns.indices.last,
                   let prompt = chat.turns.last?.prompt, chat.task == nil
                {
                    chat.turns.removeLast()
                    chat.ask(prompt)
                }
            default: break
            }
        }
    }

    override var appearingViews: [UIView] { [transcript, composer] }

    var onOpenLink: ((URL) -> Void)?
    var onShowTabs: (() -> Void)?
    let thread: BrowserMobileChatThread?
    var respond = BrowserMobileSummaries.respond

    private let question: String
    private let composer = BrowserMobileChatComposer()
    private lazy var height = composer.heightAnchor.constraint(equalToConstant: 54)
    private let transcript: WKWebView
    private let edgeFade = CAGradientLayer()
    private lazy var transcriptTop = transcript.topAnchor.constraint(
        equalTo: view.safeAreaLayoutGuide.topAnchor,
        constant: 48,
    )
    private var ready = false
    private var turns = [Turn]()
    private var task: Task<Void, Never>?

    var keepsState: Bool { task != nil || composer.hasDraft }
    var tabTitle: String? { turns.first.map { String($0.prompt.prefix(100)) } }

    init(question: String, thread: BrowserMobileChatThread? = nil) {
        self.thread = thread
        self.question = question
        let config = WKWebViewConfiguration()
        config.websiteDataStore = .nonPersistent()
        config.defaultWebpagePreferences.allowsContentJavaScript = false
        let actions = Actions()
        config.userContentController.add(actions, contentWorld: .defaultClient, name: "chatAction")
        let bundle = Bundle(for: BrowserMobileChatViewController.self)
        if let url = bundle.url(forResource: "BrowserMobileChat", withExtension: "js"),
           let script = try? String(contentsOf: url, encoding: .utf8)
        {
            config.userContentController.addUserScript(WKUserScript(
                source: script, injectionTime: .atDocumentEnd, forMainFrameOnly: true, in: .defaultClient,
            ))
        }
        self.transcript = WKWebView(frame: .zero, configuration: config)
        super.init(title: BrowserMobileAISearch.chatGPT.title)
        actions.chat = self
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        if let thread {
            closeButton.isHidden = true
            view.accessibilityViewIsModal = false
            view.backgroundColor = .secondarySystemBackground
            turns = thread.load()
            for index in turns.indices where !turns[index].complete {
                turns[index].complete = true
                turns[index].note = BrowserStrings.chatStopped
            }
        }
        edgeFade.colors = [UIColor.clear.cgColor, UIColor.black.cgColor, UIColor.black.cgColor, UIColor.clear.cgColor]
        transcript.layer.mask = edgeFade
        transcript.isOpaque = false
        transcript.backgroundColor = .clear
        transcript.scrollView.contentInsetAdjustmentBehavior = .never
        let dismissKeyboard = UITapGestureRecognizer(target: self, action: #selector(endTyping))
        dismissKeyboard.cancelsTouchesInView = false
        transcript.addGestureRecognizer(dismissKeyboard)
        transcript.scrollView.keyboardDismissMode = .interactive
        transcript.scrollView.alwaysBounceVertical = true
        transcript.allowsLinkPreview = false
        transcript.navigationDelegate = self
        for child in appearingViews {
            child.alpha = 0
            view.addSubview(child)
            child.translatesAutoresizingMaskIntoConstraints = false
        }
        let safe = view.safeAreaLayoutGuide
        let width = composer.widthAnchor.constraint(equalTo: safe.widthAnchor, constant: -24)
        width.priority = .defaultHigh
        NSLayoutConstraint.activate([
            composer.centerXAnchor.constraint(equalTo: safe.centerXAnchor),
            width, composer.widthAnchor.constraint(lessThanOrEqualToConstant: 656), height,
            composer.bottomAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor, constant: -8),
            transcriptTop,
            transcript.leadingAnchor.constraint(equalTo: safe.leadingAnchor),
            transcript.trailingAnchor.constraint(equalTo: safe.trailingAnchor),
            transcript.bottomAnchor.constraint(equalTo: composer.topAnchor, constant: -8),
        ])
        composer.onSend = { [weak self] in self?.ask($0) }
        composer.onStop = { [weak self] in
            self?.task?.cancel()
            self?.finish(note: BrowserStrings.chatStopped)
        }
        composer.onError = { [weak self] reason in
            guard let self else { return }
            BrowserMobileToast.show(reason, in: view, barTop: composer.frame.minY)
        }
        loadTranscript()
        if !question.isEmpty, turns.isEmpty { ask(question) }
    }

    override func viewWillLayoutSubviews() {
        super.viewWillLayoutSubviews()
        let safe = view.safeAreaLayoutGuide.layoutFrame
        transcriptTop.constant = 48 + max(0, 10 - safe.minY)
        let size = CGSize(width: min(656, safe.width - 24), height: safe.height / 3)
        height.constant = composer.sizeThatFits(size).height
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        let safe = view.safeAreaLayoutGuide.layoutFrame
        heading.frame.origin.y = max(10, safe.minY)
        closeButton.frame = CGRect(x: safe.maxX - 68, y: heading.frame.minY + 2, width: 52, height: 44)
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        edgeFade.frame = transcript.bounds
        let edge = min(0.1, 14 / max(1, transcript.bounds.height))
        edgeFade.locations = [0, NSNumber(value: Double(edge)), NSNumber(value: Double(1 - edge)), 1]
        CATransaction.commit()
    }

    override func accessibilityPerformEscape() -> Bool {
        guard let onShowTabs else { return super.accessibilityPerformEscape() }
        onShowTabs()
        return true
    }

    override func prepareToClose() {
        task?.cancel()
        composer.stopDictation()
        view.endEditing(true)
    }

    override func animateClosing() {
        transcript.alpha = 0
        composer.alpha = 0
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if isBeingDismissed || isClosing {
            task?.cancel()
            composer.stopDictation()
        }
    }

    func resignInput() {
        composer.stopDictation()
        view.endEditing(true)
    }

    func webViewWebContentProcessDidTerminate(_: WKWebView) { loadTranscript() }

    func webView(_: WKWebView, didFinish _: WKNavigation!) {
        ready = true
        for index in turns.indices {
            render(index)
        }
    }

    func webView(
        _: WKWebView,
        decidePolicyFor action: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void,
    ) {
        guard let url = action.request.url else { return decisionHandler(.cancel) }
        if url.absoluteString == "about:blank" { return decisionHandler(.allow) }
        if action.navigationType == .linkActivated, ["http", "https"].contains(url.scheme?.lowercased()) {
            if let onOpenLink { onOpenLink(url) }
            else { present(SFSafariViewController(url: url), animated: true) }
        }
        return decisionHandler(.cancel)
    }

    @objc private func endTyping() { view.endEditing(true) }

    private func loadTranscript() {
        ready = false
        let bundle = Bundle(for: BrowserMobileChatViewController.self)
        guard let url = bundle.url(forResource: "BrowserMobileChat", withExtension: "html"),
              let html = try? String(contentsOf: url, encoding: .utf8) else { return }
        transcript.loadHTMLString(html, baseURL: nil)
    }

    private func render(_ index: Int) {
        guard ready else { return }
        let turn = turns[index]
        let data: [String: Any] = [
            "id": index, "prompt": turn.prompt, "text": turn.text, "html": BrowserMobileChatMarkup.render(turn.text),
            "complete": turn.complete, "note": turn.note,
        ]
        let labels = [
            "copy": BrowserStrings.menuCopy, "retry": String(mobile: "Retry"),
            "code": String(mobile: "Code"), "preview": String(mobile: "Preview"),
        ]
        transcript.callAsyncJavaScript(
            "window.renderTurn(turn, labels)",
            arguments: ["turn": data, "labels": labels],
            in: nil,
            in: .defaultClient,
            completionHandler: nil,
        )
    }

    private func ask(_ question: String) {
        guard task == nil, !isClosing else { return }
        var input = [BrowserMobileSummaries.Message]()
        for turn in turns.suffix(6) where turn.note.isEmpty {
            input.append(.init(role: "user", content: turn.prompt))
            input.append(.init(role: "assistant", content: turn.text))
        }
        input.append(.init(role: "user", content: question))
        let index = turns.count
        turns.append(Turn(prompt: question))
        saveTranscript()
        composer.responding = true
        render(index)
        task = Task { [weak self, respond] in
            do {
                var last: CFTimeInterval = 0
                try await respond(input, """
                Answer in the user's language. Use Markdown for structure and name languages in code fences.
                For a requested visual HTML preview, use an html-preview fence with self-contained static HTML,
                inline styles, no scripts or external resources. Use html fences for HTML source code.
                """) { value in
                    guard !Task.isCancelled, let self else { return }
                    self.turns[index].text = value
                    guard CACurrentMediaTime() - last >= 0.1 else { return }
                    last = CACurrentMediaTime()
                    self.render(index)
                }
                if !Task.isCancelled { self?.finish() }
            } catch {
                if !Task.isCancelled { self?.finish(note: error.localizedDescription) }
            }
        }
    }

    private func saveTranscript() {
        do { try thread?.save(turns) } catch {
            BrowserMobileToast.show(
                String(mobile: "Tabs could not be saved. Try again."),
                in: view,
                barTop: composer.frame.minY,
            )
        }
    }

    private func finish(note: String = "") {
        guard let index = turns.indices.last else { return }
        task = nil
        turns[index].complete = true
        turns[index].note = note
        saveTranscript()
        composer.responding = false
        render(index)
    }
}
