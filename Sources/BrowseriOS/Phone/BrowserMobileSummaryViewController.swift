// BrowserMobileSummaryViewController.swift

import SafariServices
import UIKit

// MARK: - BrowserMobileSummarySettings

final class BrowserMobileSummarySettings: UITableViewController, @preconcurrency SFSafariViewControllerDelegate {
    typealias Service = BrowserMobileSummaries

    private var registration: String?
    private var login: Task<Void, Never>?

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Page Summaries")
        Service.shareRegistrationIfNeeded()
        registration = Service.registeredClient
    }

    override func numberOfSections(in _: UITableView) -> Int { 2 }
    override func tableView(
        _: UITableView,
        numberOfRowsInSection section: Int,
    ) -> Int { section == 0 || (registration != nil && !Service.signedIn)
        ? 2
        : 1
    }

    override func tableView(_: UITableView, titleForFooterInSection section: Int) -> String? {
        if section == 1, registration != nil {
            return String(mobile: "iCloud Keychain shares the ChatGPT registration. Confirm sign-in on each device.")
        }
        return section == 0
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
                : (path.row == 1 ? String(mobile: "Use Another Account") : BrowserStrings.chatSignInButton)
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
        } else { signIn(select: path.section == 0, client: path.section == 1 && path.row == 1 ? nil : registration) }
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

    private func signIn(select: Bool, client: String?) {
        guard login == nil else { return }
        let key = "BrowserMobileSettings.summaryDeviceID"
        let id = UserDefaults.standard.string(forKey: key).flatMap(UUID.init(uuidString:)) ?? UUID()
        UserDefaults.standard.set(id.uuidString, forKey: key)
        let auth = BrowserChatGPTAuthorization.request(deviceID: id, registeredClient: client)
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
                let result = try BrowserChatGPTAuthorization.callback(
                    from: url,
                    state: auth.state,
                    registeredClient: client,
                )
                _ = try await Service.exchange(
                    body: BrowserChatGPTAuthorization.tokenRequestBody(callback: result, verifier: auth.verifier),
                    clientID: result.clientID,
                )
                if select { UserDefaults.standard.set(true, forKey: Service.preference) }
                self?.registration = Service.registeredClient
                self?.tableView.reloadData()
                browser.dismiss(animated: true)
            } catch {
                if !Task.isCancelled { browser.dismiss(animated: true) { self?.failed() } }
            }
        }
    }
}

// MARK: - BrowserMobileSummaryViewController

final class BrowserMobileSummaryViewController: UIViewController, UIAdaptivePresentationControllerDelegate {
    private typealias Service = BrowserMobileSummaries

    override var preferredStatusBarStyle: UIStatusBarStyle { .lightContent }

    private let pageTab: BrowserMobileTab
    private let backdrop = UIVisualEffectView()
    private let heading = UILabel()
    private let scroll = UIScrollView()
    private let preview = UIView()
    private let snapshot: UIView
    private let metadata = UIStackView()
    private let answer = UILabel()
    private let progress = UIActivityIndicatorView(style: .medium)
    private let settings = UIButton(type: .system)
    private let closeButton = UIButton(type: .system)
    private var task: Task<Void, Never>?
    private var page: BrowserMobilePageText?
    private var isVisible = false
    private var isClosing = false
    private var lastUpdate: CFTimeInterval = 0

    private var motion: Bool { !UIAccessibility.isReduceMotionEnabled }

    init(tab: BrowserMobileTab, source: UIView) {
        self.pageTab = tab
        self.snapshot = source.snapshotView(afterScreenUpdates: false) ?? UIView()
        super.init(nibName: nil, bundle: nil)
        modalPresentationStyle = .overFullScreen
        modalPresentationCapturesStatusBarAppearance = true
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func viewDidLoad() {
        super.viewDidLoad()
        overrideUserInterfaceStyle = .dark
        view.accessibilityViewIsModal = true
        view.addSubview(backdrop)
        view.addSubview(scroll)
        scroll.contentInsetAdjustmentBehavior = .never
        scroll.alwaysBounceVertical = true
        scroll.clipsToBounds = false
        scroll.isScrollEnabled = false
        scroll.addSubview(preview)
        preview.clipsToBounds = true
        preview.layer.cornerCurve = .continuous
        preview.backgroundColor = .secondarySystemBackground
        preview.addSubview(snapshot)
        preview.isAccessibilityElement = false
        progress.alpha = 0
        snapshot.accessibilityElementsHidden = true
        view.addSubview(heading)
        heading.text = String(mobile: "Summary")
        heading.font = .preferredFont(forTextStyle: .headline)
        heading.textAlignment = .center
        heading.accessibilityTraits.insert(.header)

        let host = URL(string: pageTab.urlString)?.host ?? ""
        let title = UILabel()
        title.font = .preferredFont(forTextStyle: .headline)
        title.numberOfLines = 3
        title.text = pageTab.title.isEmpty ? host : pageTab.title
        let domain = UILabel()
        domain.font = .preferredFont(forTextStyle: .subheadline)
        domain.textColor = .secondaryLabel
        domain.text = host
        domain.lineBreakMode = .byTruncatingMiddle
        metadata.axis = .vertical
        metadata.spacing = 4
        metadata.addArrangedSubview(title)
        if title.text != host { metadata.addArrangedSubview(domain) }
        scroll.addSubview(metadata)
        answer.font = .preferredFont(forTextStyle: .body)
        answer.numberOfLines = 0
        answer.accessibilityIdentifier = "browser.summary.text"
        answer.text = String(mobile: "Summarizing…")
        scroll.addSubview(answer)
        scroll.addSubview(progress)
        progress.startAnimating()
        settings.titleLabel?.font = .preferredFont(forTextStyle: .footnote)
        settings.titleLabel?.numberOfLines = 0
        settings.tintColor = .secondaryLabel
        settings.contentHorizontalAlignment = .leading
        settings.setImage(UIImage(systemName: "gearshape"), for: .normal)
        settings.addAction(UIAction { [weak self] _ in self?.showSettings() }, for: .touchUpInside)
        scroll.addSubview(settings)
        updateSettingsTitle()
        var configuration = UIButton.Configuration.filled()
        configuration.image = UIImage(systemName: "xmark")
        configuration.baseForegroundColor = .black
        configuration.baseBackgroundColor = .white.withAlphaComponent(0.84)
        configuration.cornerStyle = .capsule
        closeButton.configuration = configuration
        closeButton.accessibilityLabel = String(mobile: "Close")
        closeButton.addAction(UIAction { [weak self] _ in self?.close() }, for: .touchUpInside)
        view.addSubview(closeButton)
        for child in [heading, metadata, answer, settings, closeButton] {
            child.alpha = 0
        }
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        guard !isClosing else { return }
        backdrop.frame = view.bounds
        let safe = view.safeAreaLayoutGuide.layoutFrame
        heading.frame = CGRect(x: safe.minX, y: safe.minY, width: safe.width, height: 48)
        closeButton.frame = CGRect(x: safe.midX - 56, y: safe.maxY - 52, width: 112, height: 48)
        scroll.frame = CGRect(
            x: safe.minX,
            y: heading.frame.maxY,
            width: safe.width,
            height: max(1, closeButton.frame.minY - heading.frame.maxY - 8),
        )
        let width = min(640, max(1, safe.width - 40))
        let x = (safe.width - width) / 2
        let side = min(width * 0.29, 146)
        let labelWidth = max(1, width - side - 16)
        let labelHeight = metadata.systemLayoutSizeFitting(
            CGSize(width: labelWidth, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required, verticalFittingPriority: .fittingSizeLevel,
        )
        .height
        let height = max(labelHeight, side * 1.25)
        metadata.frame = CGRect(
            x: x + side + 16,
            y: 8 + (height - labelHeight) / 2,
            width: labelWidth,
            height: labelHeight,
        )
        if isVisible {
            placePreview(in: CGRect(x: x, y: 8, width: side, height: side * 1.25))
        } else {
            placePreview(in: scroll.convert(view.bounds, from: view))
        }
        let padding: CGFloat = progress.isAnimating ? 30 : 0
        let textWidth = max(1, width - padding)
        let textHeight = answer.sizeThatFits(CGSize(width: textWidth, height: .greatestFiniteMagnitude)).height
        answer.frame = CGRect(x: x + padding, y: height + 32, width: textWidth, height: ceil(textHeight))
        progress.center = CGPoint(x: x + 10, y: answer.frame.minY + 11)
        let footerHeight = settings.sizeThatFits(CGSize(width: width, height: .greatestFiniteMagnitude)).height
        settings.frame = CGRect(x: x, y: answer.frame.maxY + 14, width: width, height: max(48, footerHeight))
        scroll.contentSize = CGSize(width: scroll.bounds.width, height: settings.frame.maxY + 12)
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !isVisible, !isClosing else { return }
        view.layoutIfNeeded()
        isVisible = true
        UIView.animate(withDuration: motion ? 0.43 : 0, delay: 0, options: [.curveEaseInOut]) {
            self.backdrop.effect = UIBlurEffect(style: .systemChromeMaterialDark)
            self.view.setNeedsLayout()
            self.view.layoutIfNeeded()
        } completion: { _ in
            self.scroll.clipsToBounds = true
            self.scroll.isScrollEnabled = true
        }
        UIView.animate(withDuration: motion ? 0.26 : 0, delay: motion ? 0.19 : 0) {
            for child in [self.heading, self.metadata, self.answer, self.progress, self.settings, self.closeButton] {
                child.alpha = 1
            }
        }
    }

    override func accessibilityPerformEscape() -> Bool {
        close()
        return true
    }

    static func formatted(_ text: String) -> NSAttributedString {
        let output = NSMutableAttributedString()
        for line in text.split(separator: "\n") {
            let content = line.trimmingCharacters(in: .whitespacesAndNewlines)
            if content == "#" || content == "##" { continue }
            let heading = content.hasPrefix("## ")
            let value = heading ? String(content.dropFirst(3)) : content
            guard !value.isEmpty else { continue }
            let lead = output.length == 0 && !heading
            if output.length > 0 { output.append(NSAttributedString(string: "\n")) }
            let style = NSMutableParagraphStyle()
            style.paragraphSpacingBefore = heading ? 18 : 2
            style.lineSpacing = 1
            output.append(NSAttributedString(string: value, attributes: [
                .font: UIFont.preferredFont(forTextStyle: lead ? .title3 : heading ? .headline : .body),
                .foregroundColor: UIColor.white.withAlphaComponent(lead || heading ? 1 : 0.8),
                .paragraphStyle: style,
            ]))
        }
        return output
    }

    func presentationControllerDidDismiss(_: UIPresentationController) { resume() }

    func show(_ value: BrowserMobilePageText?) {
        guard !isClosing else { return }
        task?.cancel()
        page = value
        loadViewIfNeeded()
        let cloud = !pageTab.isPrivate && Service.usesCloud
        guard let value, !value.texts.isEmpty else {
            message(String(mobile: "No readable text on this page."))
            return
        }
        let input = value.texts.joined(separator: "\n")
        let key = Service.cacheKey(url: pageTab.urlString, text: input, cloud: cloud, isPrivate: pageTab.isPrivate)
        if let cached = Service.cached(key) {
            display(cached)
            return
        }
        guard cloud ? Service.signedIn : Service.hasAppleModel else {
            message(pageTab.isPrivate
                ? String(mobile: "Private summaries require Apple Intelligence.")
                : String(mobile: "Enable Apple Intelligence in Settings or choose ChatGPT in Page Summaries."))
            return
        }
        progress.startAnimating()
        answer.text = String(mobile: "Summarizing…")
        view.setNeedsLayout()
        task = Task { [weak self] in
            do {
                var result = ""
                try await Service.summary(input, cloud: cloud) { text in
                    guard !Task.isCancelled, let self else { return }
                    result = text
                    if CACurrentMediaTime() - self.lastUpdate >= 0.1 { self.display(text) }
                }
                try Task.checkCancellation()
                guard !result.isEmpty else { throw URLError(.zeroByteResource) }
                self?.display(result)
                Service.remember(result, for: key)
            } catch {
                if !Task.isCancelled {
                    self?.message(cloud
                        ? error.localizedDescription
                        : String(mobile: "Couldn’t summarize this page. Check your summary settings."))
                }
            }
        }
    }

    private func placePreview(in rect: CGRect) {
        preview.frame = rect
        preview.layer.cornerRadius = isVisible ? 20 : 0
        let size = snapshot.bounds.size
        guard size.width > 0, size.height > 0 else { return }
        let scale = max(rect.width / size.width, rect.height / size.height)
        snapshot.transform = CGAffineTransform(scaleX: scale, y: scale)
        snapshot.center = CGPoint(x: rect.width / 2, y: size.height * scale / 2)
    }

    private func close() {
        guard !isClosing else { return }
        isClosing = true
        task?.cancel()
        let frame = scroll.convert(preview.frame, to: view)
        view.addSubview(preview)
        preview.frame = frame
        isVisible = false
        UIView.animate(withDuration: motion ? 0.32 : 0, delay: 0, options: [.beginFromCurrentState, .curveEaseInOut]) {
            self.backdrop.effect = nil
            self.heading.alpha = 0
            self.scroll.alpha = 0
            self.closeButton.alpha = 0
            self.placePreview(in: self.view.bounds)
        } completion: { _ in self.dismiss(animated: false) }
    }

    private func updateSettingsTitle() {
        let provider = !pageTab.isPrivate && Service.usesCloud ? "ChatGPT" : "Apple Intelligence"
        settings.setTitle("  " + provider + " · " + String(mobile: "Page Summaries"), for: .normal)
    }

    private func showSettings() {
        let controller = BrowserMobileSummarySettings(style: .insetGrouped)
        controller.navigationItem.rightBarButtonItem = UIBarButtonItem(
            systemItem: .done,
            primaryAction: UIAction { [weak self] _ in
                self?.dismiss(animated: true) { self?.resume() }
            },
        )
        let nav = UINavigationController(rootViewController: controller)
        nav.presentationController?.delegate = self
        task?.cancel()
        present(nav, animated: true)
    }

    private func resume() {
        updateSettingsTitle()
        show(page)
    }

    private func message(_ text: String) {
        progress.stopAnimating()
        answer.text = text
        view.setNeedsLayout()
    }

    private func display(_ text: String) {
        lastUpdate = CACurrentMediaTime()
        progress.stopAnimating()
        let formatted = Self.formatted(text)
        guard answer.attributedText != formatted else { return }
        if motion, isVisible {
            let fade = CATransition()
            fade.type = .fade
            fade.duration = 0.15
            answer.layer.add(fade, forKey: "stream")
        }
        answer.attributedText = formatted
        view.setNeedsLayout()
    }
}
