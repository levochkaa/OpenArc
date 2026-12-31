// BrowserMobileDownloadsViewController.swift

import UIKit
import UniformTypeIdentifiers

// MARK: - BrowserMobileDownloadsPresenting

@MainActor protocol BrowserMobileDownloadsPresenting: AnyObject {
    var entries: [BrowserMobileDownload] { get }
    var isLoading: Bool { get }
    var error: String? { get }
    var canRetryPersistence: Bool { get }
    func load() async
    func observe(_ observer: @escaping @MainActor () -> Void) -> UUID
    func removeObserver(_ id: UUID)
    func isPrivate(id: UUID) -> Bool
    func cancel(id: UUID)
    func retryPersistence() async
    func acquireExport(id: UUID) async throws -> BrowserMobileDownloadExportLease
    func canDelete(id: UUID) -> Bool
    func isDeleting(id: UUID) -> Bool
    func rename(id: UUID, to typed: String) async -> Bool
    func remove(id: UUID) async -> Bool
    var asideIDs: Set<UUID> { get }
    func setAside(id: UUID) -> Bool
    func bringBack(id: UUID)
    func deleteAside(id: UUID)
    var canClearCompleted: Bool { get }
    var isClearingCompleted: Bool { get }
    func captureCompletedClear() -> BrowserMobileDownloadClearScope?
    func clearCompleted(_ scope: BrowserMobileDownloadClearScope) async -> BrowserMobileDownloadClearResult
}

// MARK: - BrowserMobileDownloads + BrowserMobileDownloadsPresenting

extension BrowserMobileDownloads: BrowserMobileDownloadsPresenting {}

// MARK: - BrowserMobileDownloadsViewController

@MainActor final class BrowserMobileDownloadsViewController: UITableViewController,
                                                             UIAdaptivePresentationControllerDelegate
{
    // MARK: Internal

    override var keyCommands: [UIKeyCommand]? {
        [UIKeyCommand(input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(close))]
    }

    /// The window that opens a file in a tab; without one a tap saves the file to Files.
    weak var workspace: BrowserMobileWorkspace?
    /// A file opened in a new tab, which is now the selected one.
    var didOpenTab: (() -> Void)?

    // MARK: Private

    private let downloads: any BrowserMobileDownloadsPresenting
    private let exportPresenter: @MainActor (UIViewController, UIDocumentPickerViewController) -> Void
    private let addToPhotos: BrowserMobilePhotos.Add
    /// The rows: those of `kind`, or all of them.
    private var entries = [BrowserMobileDownload]()
    private var kind: CoreMobileDownloadKind?
    private let kindBar = BrowserMobileDownloadKindBar()
    private let header = UIStackView()
    private var observation: UUID?
    private var loadTask: Task<Void, Never>?
    private var retryTask: Task<Void, Never>?
    private var exportTask: Task<Void, Never>?
    private var deleteTask: Task<Void, Never>?
    private var clearTask: Task<Void, Never>?
    private var confirmation: DownloadConfirmation?
    private var exportAttempt: UUID?
    private var exportingID: UUID?
    private var isExportingToPhotos = false
    /// Files this list has put into Photos, which their rows say.
    private var savedToPhotosIDs = Set<UUID>()
    private weak var exportPicker: UIDocumentPickerViewController?
    private var isClosing = false
    private var presentationGeneration = UUID()
    private var sceneAllowsPresentation = true
    private var interactionError: String?
    private var interactionErrorItemIDs: Set<UUID>?
    private let statusLabel = UILabel()
    private var doneButton = UIBarButtonItem()
    private var clearButton = UIBarButtonItem()
    private let retryButton = UIButton(type: .system)
    private let statusStack = UIStackView()

    private var hasPendingAction: Bool {
        deleteTask != nil || clearTask != nil || retryTask != nil || exportingID != nil
    }

    private var canStartAction: Bool { canPresent && !hasPendingAction && confirmation == nil }

    private var canPresent: Bool {
        guard !isClosing, sceneAllowsPresentation, let window = viewIfLoaded?.window, !window.isHidden,
              window.windowScene?.activationState == .foregroundActive,
              !isBeingDismissed, navigationController?.isBeingDismissed != true else { return false }
        var ancestor: UIViewController? = self
        while let controller = ancestor {
            guard controller.presentedViewController == nil else { return false }
            ancestor = controller.parent
        }
        return true
    }

    init(
        downloads: any BrowserMobileDownloadsPresenting,
        exportPresenter: (@MainActor (UIViewController, UIDocumentPickerViewController) -> Void)? = nil,
        addToPhotos: @escaping BrowserMobilePhotos.Add = BrowserMobilePhotos.add,
    ) {
        self.downloads = downloads
        self.exportPresenter = exportPresenter ?? { owner, picker in owner.present(picker, animated: true) }
        self.addToPhotos = addToPhotos
        super.init(style: .insetGrouped)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    isolated deinit {
        exportTask?.cancel()
        loadTask?.cancel()
        retryTask?.cancel()
        if let observation {
            downloads.removeObserver(observation)
        }
        NotificationCenter.default.removeObserver(self)
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = Self.localized("Downloads")
        tableView.accessibilityIdentifier = "browser.downloads.list"
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 68
        tableView.register(BrowserMobileDownloadCell.self, forCellReuseIdentifier: "Download")
        doneButton = UIBarButtonItem(barButtonSystemItem: .done, target: self, action: #selector(close))
        doneButton.accessibilityLabel = Self.localized("Done")
        doneButton.accessibilityIdentifier = "browser.downloads.done"
        clearButton = UIBarButtonItem(
            image: UIImage(systemName: "trash"), style: .plain,
            target: self, action: #selector(requestClearCompleted),
        )
        clearButton.accessibilityLabel = Self.localized("Clear Completed…")
        clearButton.accessibilityIdentifier = "browser.downloads.clear-completed"
        placeBarButtons()
        statusLabel.font = .preferredFont(forTextStyle: .subheadline)
        statusLabel.adjustsFontForContentSizeCategory = true
        statusLabel.numberOfLines = 0
        statusLabel.textColor = .secondaryLabel
        statusLabel.accessibilityIdentifier = "browser.downloads.status"
        retryButton.setTitle(Self.localized("Retry"), for: .normal)
        retryButton.accessibilityIdentifier = "browser.downloads.retry"
        retryButton.addTarget(self, action: #selector(retryPersistence), for: .touchUpInside)
        retryButton.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        statusStack.axis = .vertical
        statusStack.spacing = 8
        statusStack.isLayoutMarginsRelativeArrangement = true
        statusStack.directionalLayoutMargins = .init(top: 12, leading: 20, bottom: 12, trailing: 20)
        statusStack.addArrangedSubview(statusLabel)
        statusStack.addArrangedSubview(retryButton)
        header.axis = .vertical
        header.addArrangedSubview(kindBar)
        header.addArrangedSubview(statusStack)
        kindBar.onChoose = { [weak self] kind in
            self?.kind = kind
            self?.render()
        }
        observation = downloads.observe { [weak self] in self?.render() }
        for name in [
            UIScene.willDeactivateNotification,
            UIScene.didEnterBackgroundNotification,
            UIScene.didDisconnectNotification,
            UIScene.didActivateNotification,
        ] {
            NotificationCenter.default.addObserver(self, selector: #selector(sceneChanged), name: name, object: nil)
        }
        render()
        loadTask = Task { [weak self, downloads] in
            await downloads.load()
            guard let self, !isClosing else { return }
            render()
        }
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        sceneAllowsPresentation = view.window?.windowScene?.activationState == .foregroundActive
        (navigationController?.presentationController ?? presentationController)?.delegate = self
        render()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        sizeStatusHeader()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if isBeingDismissed || navigationController?.isBeingDismissed == true ||
            isMovingFromParent || navigationController?.isMovingFromParent == true
        {
            invalidate()
        } else if exportTask != nil {
            // Full-screen children can detach this view without ending its
            // lifetime. Keep its observation and any already presented picker.
            cancelPendingExport()
            render()
        }
    }

    override func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int { entries.count }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "Download", for: indexPath)
        if let cell = cell as? BrowserMobileDownloadCell {
            configure(cell, entry: entries[indexPath.row])
        }
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard entries.indices.contains(indexPath.row), entries[indexPath.row].status == .completed,
              exportingID == nil, !downloads.isDeleting(id: entries[indexPath.row].id) else { return }
        let entry = entries[indexPath.row]
        if canOpen(entry) {
            open(id: entry.id)
        } else if canAddToWallet(entry) {
            addToWallet(id: entry.id)
        } else if canSaveToPhotos(entry), #available(iOS 17.4, *),
                  let cell = tableView.cellForRow(at: indexPath) as? BrowserMobileDownloadCell
        {
            cell.showSaveMenu()
        } else {
            beginExport(id: entry.id)
        }
    }

    override func tableView(
        _: UITableView, trailingSwipeActionsConfigurationForRowAt indexPath: IndexPath,
    ) -> UISwipeActionsConfiguration? {
        guard entries.indices.contains(indexPath.row), downloads.canDelete(id: entries[indexPath.row].id) else {
            return nil
        }
        let id = entries[indexPath.row].id
        let action = UIContextualAction(style: .destructive, title: Self.localized("Delete")) {
            [weak self] _, _, completion in
            // A swipe asks nothing: the file goes once Undo does.
            completion(self?.setAside(id: id) ?? false)
        }
        return UISwipeActionsConfiguration(actions: [action])
    }

    override func tableView(
        _: UITableView, contextMenuConfigurationForRowAt indexPath: IndexPath, point _: CGPoint,
    ) -> UIContextMenuConfiguration? {
        guard entries.indices.contains(indexPath.row) else { return nil }
        let entry = entries[indexPath.row]
        let link = entry.linkURL
        let offersDelete = entry.status == .completed || downloads.canDelete(id: entry.id)
        guard link != nil || offersDelete else { return nil }
        return UIContextMenuConfiguration(identifier: entry.id as NSUUID, previewProvider: nil) { [weak self] _ in
            guard let self else { return nil }
            var actions = [UIAction]()
            if canOpen(entry) {
                actions.append(UIAction(
                    title: Self.localized("Open"), image: UIImage(systemName: "plus.square.on.square"),
                ) { [weak self] _ in
                    self?.open(id: entry.id)
                })
            }
            if canAddToWallet(entry) {
                actions.append(UIAction(
                    title: Self.localized("Add to Wallet"), image: UIImage(systemName: "wallet.pass"),
                ) { [weak self] _ in
                    self?.addToWallet(id: entry.id)
                })
            }
            if canSaveToPhotos(entry) {
                actions.append(UIAction(
                    title: Self.localized("Save to Photos"), image: UIImage(systemName: "photo"),
                ) { [weak self] _ in
                    self?.saveToPhotos(id: entry.id)
                })
            }
            if entry.status == .completed {
                actions.append(UIAction(
                    title: Self.localized("Save to Files"), image: UIImage(systemName: "square.and.arrow.down"),
                ) { [weak self] _ in
                    self?.beginExport(id: entry.id)
                })
                actions.append(UIAction(
                    title: Self.localized("Rename"), image: UIImage(systemName: "pencil"),
                    attributes: downloads.canDelete(id: entry.id) ? [] : .disabled,
                ) { [weak self] _ in
                    self?.askForName(id: entry.id)
                })
            }
            if let link {
                actions.append(UIAction(
                    title: Self.localized("Copy Link"),
                    image: UIImage(systemName: "link"),
                ) { _ in
                    UIPasteboard.general.url = link
                })
            }
            if offersDelete {
                let attributes: UIMenuElement.Attributes = downloads.canDelete(id: entry.id)
                    ? .destructive
                    : [.destructive, .disabled]
                actions.append(UIAction(
                    title: Self.localized("Delete"),
                    image: UIImage(systemName: "trash"),
                    attributes: attributes,
                ) { [weak self] _ in
                    _ = self?.requestDeletion(id: entry.id)
                })
            }
            return UIMenu(children: actions)
        }
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        placeBarButtons()
    }

    private static func localized(_ key: String) -> String {
        BrowserAppLanguage.localized(key, tableName: "Mobile", comment: "Downloads")
    }

    func askForName(id: UUID) {
        guard canStartAction, let entry = downloads.entries.first(where: { $0.id == id }) else { return }
        let title = Self.localized("Rename")
        let alert = UIAlertController(title: title, message: nil, preferredStyle: .alert)
        alert.addTextField { field in
            field.text = entry.filename
            field.accessibilityLabel = title
            field.accessibilityIdentifier = "browser.downloads.name"
            field.autocorrectionType = .no
            field.clearButtonMode = .whileEditing
        }
        alert.addAction(UIAlertAction(title: Self.localized("Cancel"), style: .cancel) { [weak self] _ in
            self?.render()
        })
        let save = UIAlertAction(title: Self.localized("Save"), style: .default) { [weak self, weak alert] _ in
            self?.rename(id: id, to: alert?.textFields?.first?.text ?? "")
        }
        alert.addAction(save)
        alert.preferredAction = save
        present(alert, animated: true) { [weak alert] in
            // The ending stays unless the person goes for it.
            guard let field = alert?.textFields?.first else { return }
            let stem = (entry.filename as NSString).deletingPathExtension
            field.selectedTextRange = field.position(from: field.beginningOfDocument, offset: stem.utf16.count)
                .flatMap { field.textRange(from: field.beginningOfDocument, to: $0) }
        }
    }

    func rename(id: UUID, to name: String) {
        interactionError = nil
        interactionErrorItemIDs = nil
        Task { [weak self, downloads] in
            let isRenamed = await downloads.rename(id: id, to: name)
            guard let self else { return }
            if !isRenamed {
                interactionError = Self.localized("This file can’t be renamed.")
                interactionErrorItemIDs = [id]
            }
            render()
        }
    }

    func confirmDeletion(id: UUID, dismissing alert: UIAlertController) {
        guard case .delete(let capturedID) = confirmation?.action, capturedID == id else { return }
        dismissConfirmation(alert) { owner, window in
            let downloads = owner.downloads
            guard downloads.entries.contains(where: { $0.id == id }), downloads.canDelete(id: id) else {
                owner.interactionError = Self.localized("This download can no longer be deleted.")
                owner.interactionErrorItemIDs = [id]
                owner.render()
                return
            }
            owner.interactionError = nil
            let generation = owner.presentationGeneration
            owner.deleteTask = Task { [weak owner, weak window, downloads] in
                guard owner?.canAdmitAction(in: window, generation: generation) == true else {
                    owner?.deleteTask = nil
                    owner?.render()
                    return
                }
                let removed = await downloads.remove(id: id)
                guard let owner else { return }
                owner.deleteTask = nil
                if !removed {
                    // Shared persistence errors must clear when another window
                    // retries successfully. Keep only local admission errors here.
                    owner.interactionError = downloads.error == nil
                        ? Self.localized("This download can no longer be deleted.")
                        : nil
                    owner.interactionErrorItemIDs = owner.interactionError == nil ? nil : [id]
                }
                owner.render()
            }
            owner.render()
        }
    }

    func cancelDeletion(dismissing alert: UIAlertController) {
        guard case .delete = confirmation?.action else { return }
        cancelConfirmation(alert)
    }

    func confirmClearCompleted(dismissing alert: UIAlertController) {
        guard case .clear(let scope) = confirmation?.action else { return }
        dismissConfirmation(alert) { owner, window in
            owner.interactionError = nil
            owner.interactionErrorItemIDs = nil
            let generation = owner.presentationGeneration
            owner.clearTask = Task { [weak owner, weak window, downloads = owner.downloads] in
                guard owner?.canAdmitAction(in: window, generation: generation) == true else {
                    owner?.clearTask = nil
                    owner?.render()
                    return
                }
                let result = await downloads.clearCompleted(scope)
                guard let owner else { return }
                owner.clearTask = nil
                owner.interactionError =
                    switch result {
                    case .failed,
                         .removed:
                        // Persistence failures belong to the shared coordinator so
                        // Retry in another window clears the same visible error.
                        nil
                    case .busy:
                        Self.localized(
                            "Finish any Save to Files actions or retry pending deletions, then try Clear Completed again.",
                        )
                    case .invalidScope:
                        Self.localized("This Clear Completed request is no longer available.")
                    }
                owner.interactionErrorItemIDs = owner.interactionError == nil ? nil : scope.ids
                owner.render()
            }
            owner.render()
        }
    }

    func cancelClearCompleted(dismissing alert: UIAlertController) {
        guard case .clear = confirmation?.action else { return }
        cancelConfirmation(alert)
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        if presentationController.presentedViewController === navigationController ||
            presentationController.presentedViewController === self
        {
            invalidate()
        }
    }

    func invalidate() {
        guard !isClosing else { return }
        isClosing = true
        presentationGeneration = UUID()
        confirmation = nil
        exportPicker = nil
        cancelPendingExport()
        loadTask?.cancel()
        retryTask?.cancel()
        if let observation {
            downloads.removeObserver(observation)
            self.observation = nil
        }
        NotificationCenter.default.removeObserver(self)
    }

    /// Delete in a menu asks; a swipe does not.
    @discardableResult func requestDeletion(id: UUID) -> Bool {
        guard canStartAction, let window = view.window,
              downloads.canDelete(id: id),
              let entry = downloads.entries.first(where: { $0.id == id }) else { return false }
        let alert = UIAlertController(
            title: Self.localized("Delete Download?"),
            message: String(
                format: Self.localized("Delete “%@” from this browser? Copies saved to Files will remain."),
                entry.filename,
            ), preferredStyle: .alert,
        )
        alert.view.accessibilityIdentifier = "browser.downloads.delete-confirmation"
        confirmation = DownloadConfirmation(alert: alert, window: window, action: .delete(id))
        alert.addAction(UIAlertAction(title: Self.localized("Delete"), style: .destructive) {
            [weak self, weak alert] _ in
            guard let alert else { return }
            self?.confirmDeletion(id: id, dismissing: alert)
        })
        alert.addAction(UIAlertAction(title: Self.localized("Cancel"), style: .cancel) { [weak self, weak alert] _ in
            guard let alert else { return }
            self?.cancelDeletion(dismissing: alert)
        })
        present(alert, animated: true)
        render()
        return true
    }

    private func canAdmitAction(in window: UIWindow?, generation: UUID) -> Bool {
        guard let window else { return false }
        return presentationGeneration == generation && viewIfLoaded?.window === window && canPresent
    }

    private func render() {
        guard isViewLoaded, !isClosing else { return }
        if let ids = interactionErrorItemIDs, !downloads.entries.contains(where: { ids.contains($0.id) }) {
            interactionError = nil
            interactionErrorItemIDs = nil
        }
        let previousIDs = entries.map(\.id)
        let aside = downloads.asideIDs
        let all = downloads.entries.filter { !aside.contains($0.id) }
        let kinds = Set(all.map(\.kind))
        // The last file of the kind has gone.
        if let kind, !kinds.contains(kind) { self.kind = nil }
        kindBar.show(kinds, chosen: kind)
        entries = all.filter { kind == nil || $0.kind == kind }
        if previousIDs != entries.map(\.id) {
            showRows(insteadOf: previousIDs)
        } else {
            for index in tableView.indexPathsForVisibleRows ?? [] where entries.indices.contains(index.row) {
                if let cell = tableView.cellForRow(at: index) as? BrowserMobileDownloadCell {
                    configure(cell, entry: entries[index.row])
                }
            }
        }
        statusLabel.text = interactionError ?? downloads.error ?? (downloads.isLoading
            ? Self.localized("Loading Downloads…")
            : nil)
        // Nothing downloaded yet: the list's middle says so, as the archive does.
        if entries.isEmpty, statusLabel.text == nil, !downloads.isLoading {
            var empty = BrowserEmptyList()
            empty.text = Self.localized("No Downloads")
            empty.secondaryText = Self.localized("Files you download appear here.")
            setBrowserEmptyList(empty)
        } else {
            setBrowserEmptyList(nil)
        }
        retryButton.isHidden = !downloads.canRetryPersistence
        retryButton.isEnabled = !hasPendingAction && confirmation == nil && !downloads.isLoading
        clearButton.isEnabled = canStartAction && downloads.canClearCompleted &&
            !downloads.isClearingCompleted && (kind == nil || entries.contains { $0.status == .completed })
        statusStack.isHidden = statusLabel.text == nil && retryButton.isHidden
        sizeStatusHeader()
    }

    /// Rows that only went, or only came, do so in front of the person.
    private func showRows(insteadOf previousIDs: [UUID]) {
        let changes = entries.map(\.id).difference(from: previousIDs)
        guard tableView.window != nil, !previousIDs.isEmpty, !entries.isEmpty,
              changes.insertions.isEmpty || changes.removals.isEmpty
        else {
            tableView.reloadData()
            return
        }
        let paths = changes.map { change in
            switch change {
            case .insert(let row, _, _),
                 .remove(let row, _, _): IndexPath(row: row, section: 0)
            }
        }
        if changes.removals.isEmpty {
            tableView.insertRows(at: paths, with: .automatic)
        } else {
            tableView.deleteRows(at: paths, with: .automatic)
        }
    }

    private func configure(_ cell: BrowserMobileDownloadCell, entry: BrowserMobileDownload) {
        let id = entry.id
        let export: BrowserMobileDownloadCell.Export? =
            if exportingID == id {
                isExportingToPhotos ? .addingToPhotos : .preparing
            } else {
                savedToPhotosIDs.contains(id) ? .savedToPhotos : nil
            }
        cell.configure(
            entry: entry,
            export: export,
            exportAvailable: exportingID == nil,
            deleting: downloads.isDeleting(id: id),
        )
        cell.photosAction = canSaveToPhotos(entry) ? { [weak self] in self?.saveToPhotos(id: id) } : nil
        cell.action = { [weak self] in self?.performAction(id: id) }
        cell.deleteAction = downloads.canDelete(id: id)
            ? { [weak self] in self?.requestDeletion(id: id) ?? false }
            : nil
    }

    private func performAction(id: UUID) {
        guard !isClosing, let entry = downloads.entries.first(where: { $0.id == id }) else { return }
        switch entry.status {
        case .downloading:
            downloads.cancel(id: id)
        case .completed:
            beginExport(id: id)
        case .cancelled,
             .failed,
             .saving:
            break
        }
    }

    private func setAside(id: UUID) -> Bool {
        guard canStartAction, downloads.setAside(id: id), let host = navigationController?.view ?? view else {
            return false
        }
        let undo = BrowserMobileToast.Action(
            title: BrowserStrings.contextUndo, onLeave: { [downloads] in downloads.deleteAside(id: id) },
            perform: { [downloads] in downloads.bringBack(id: id) },
        )
        BrowserMobileToast.show(
            Self.localized("Download Deleted"), action: undo, in: host,
            barTop: host.bounds.height - host.safeAreaInsets.bottom,
        )
        return true
    }

    @objc private func requestClearCompleted() {
        guard canStartAction, let window = view.window, downloads.canClearCompleted,
              let captured = downloads.captureCompletedClear() else { return }
        let scope = kind == nil ? captured : captured.limited(to: Set(entries.map(\.id)))
        guard !scope.ids.isEmpty else { return }
        let message = scope.count == 1
            ? Self.localized("Remove this completed download from this browser? Copies saved to Files will remain.")
            : String(
                format: Self.localized(
                    "Remove %d completed downloads from this browser? Copies saved to Files will remain.",
                ), scope.count,
            )
        let alert = UIAlertController(
            title: Self.localized("Clear Completed Downloads?"), message: message, preferredStyle: .alert,
        )
        alert.view.accessibilityIdentifier = "browser.downloads.clear-confirmation"
        confirmation = DownloadConfirmation(alert: alert, window: window, action: .clear(scope))
        alert.addAction(UIAlertAction(title: Self.localized("Clear Completed"), style: .destructive) {
            [weak self, weak alert] _ in
            guard let alert else { return }
            self?.confirmClearCompleted(dismissing: alert)
        })
        alert.addAction(UIAlertAction(title: Self.localized("Cancel"), style: .cancel) { [weak self, weak alert] _ in
            guard let alert else { return }
            self?.cancelClearCompleted(dismissing: alert)
        })
        interactionError = nil
        interactionErrorItemIDs = nil
        present(alert, animated: true)
        render()
    }

    private func dismissConfirmation(
        _ alert: UIAlertController,
        perform: @escaping @MainActor (BrowserMobileDownloadsViewController, UIWindow) -> Void,
    ) {
        guard let captured = confirmation, captured.alert === alert, !captured.isDismissing else { return }
        captured.isDismissing = true
        alert.dismiss(animated: true) { [weak self] in
            guard let self, confirmation === captured else { return }
            confirmation = nil
            guard let window = captured.window, viewIfLoaded?.window === window, canStartAction else {
                render()
                return
            }
            perform(self, window)
        }
    }

    private func cancelConfirmation(_ alert: UIAlertController) {
        guard confirmation?.alert === alert else { return }
        confirmation = nil
        alert.dismiss(animated: true) { [weak self] in self?.render() }
        render()
    }

    private func canOpen(_ entry: BrowserMobileDownload) -> Bool {
        workspace != nil && entry.status == .completed && BrowserMobileOpenedFiles.canOpen(entry.filename)
    }

    /// Opens a copy of the file in a tab and closes the sheet over it.
    private func open(id: UUID) {
        guard canStartAction, let workspace, let entry = downloads.entries.first(where: { $0.id == id }),
              canOpen(entry) else { return }
        let attempt = UUID()
        exportAttempt = attempt
        exportingID = id
        interactionError = nil
        render()
        exportTask = Task { [weak self, downloads] in
            var opened: URL?
            if let lease = try? await downloads.acquireExport(id: id) {
                opened = try? await BrowserMobileOpenedFiles.take(lease.url, name: entry.filename)
                lease.finish()
            }
            guard let self, exportAttempt == attempt, !Task.isCancelled else {
                if let opened { BrowserMobileOpenedFiles.remove(opened.absoluteString) }
                return
            }
            cancelPendingExport()
            guard let opened else {
                interactionError = Self.localized("This file can’t be opened.")
                interactionErrorItemIDs = [id]
                render()
                return
            }
            let isPrivate = downloads.isPrivate(id: id)
            let didOpenTab = didOpenTab
            invalidate()
            (navigationController ?? self).dismiss(animated: true) {
                workspace.openFile(opened, isPrivate: isPrivate)
                didOpenTab?()
            }
        }
    }

    private func canAddToWallet(_ entry: BrowserMobileDownload) -> Bool {
        entry.status == .completed && BrowserMobileWallet.isPass(filename: entry.filename)
            && BrowserMobileWallet.isAvailable
    }

    private func addToWallet(id: UUID) {
        guard canStartAction, let entry = downloads.entries.first(where: { $0.id == id }),
              canAddToWallet(entry) else { return }
        let attempt = UUID()
        exportAttempt = attempt
        exportingID = id
        interactionError = nil
        render()
        exportTask = Task { [weak self, downloads] in
            var isPass = false
            if let lease = try? await downloads.acquireExport(id: id) {
                if let self, exportAttempt == attempt {
                    isPass = await BrowserMobileWallet.add(from: lease.url, over: self)
                }
                lease.finish()
            }
            guard let self, exportAttempt == attempt else { return }
            cancelPendingExport()
            if !isPass {
                interactionError = Self.localized("This file can’t be opened.")
                interactionErrorItemIDs = [id]
            }
            render()
        }
    }

    private func canSaveToPhotos(_ entry: BrowserMobileDownload) -> Bool {
        entry.status == .completed && BrowserMobilePhotos.kind(of: entry.filename) != nil
    }

    /// Once begun, the copy goes on after the list closes.
    private func saveToPhotos(id: UUID) {
        guard canStartAction, let entry = downloads.entries.first(where: { $0.id == id }), canSaveToPhotos(entry),
              let kind = BrowserMobilePhotos.kind(of: entry.filename) else { return }
        let attempt = UUID()
        exportAttempt = attempt
        exportingID = id
        isExportingToPhotos = true
        interactionError = nil
        render()
        // Not `exportTask`, which ends when the scene goes inactive, as it does under the system's question.
        Task { [weak self, downloads, addToPhotos] in
            var outcome = BrowserMobilePhotos.Outcome.failed
            var isBusy = false
            do {
                let lease = try await downloads.acquireExport(id: id)
                outcome = await addToPhotos(lease.url, entry.filename, kind)
                lease.finish()
            } catch {
                isBusy = error as? BrowserMobileDownloadError == .busy
            }
            guard let self, exportAttempt == attempt else { return }
            cancelPendingExport()
            switch outcome {
            case .saved:
                savedToPhotosIDs.insert(id)
                UINotificationFeedbackGenerator().notificationOccurred(.success)
                UIAccessibility.post(notification: .announcement, argument: Self.localized("Saved to Photos"))
            case .declined:
                break
            case .denied:
                showPhotosAccess()
            case .failed:
                interactionError = Self.localized(
                    isBusy ? "This download cannot be saved while its removal is pending." : "Couldn’t save to Photos",
                )
                interactionErrorItemIDs = [id]
            }
            render()
        }
    }

    /// The system asks once. After a no, only Settings can allow it.
    private func showPhotosAccess() {
        guard canPresent else { return }
        let alert = UIAlertController(
            title: Self.localized("Couldn’t save to Photos"),
            message: Self.localized("Allow OpenArc to add to your photo library in Settings."), preferredStyle: .alert,
        )
        alert.view.accessibilityIdentifier = "browser.downloads.photos-access"
        alert.addAction(UIAlertAction(title: Self.localized("Cancel"), style: .cancel) { [weak self] _ in
            self?.render()
        })
        let settings = UIAlertAction(title: Self.localized("Settings"), style: .default) { _ in
            guard let url = URL(string: UIApplication.openSettingsURLString) else { return }
            UIApplication.shared.open(url)
        }
        alert.addAction(settings)
        alert.preferredAction = settings
        present(alert, animated: true)
    }

    private func beginExport(id: UUID) {
        guard canStartAction, let window = view.window,
              downloads.entries.first(where: { $0.id == id })?.status == .completed else { return }
        let attempt = UUID()
        exportAttempt = attempt
        exportingID = id
        interactionError = nil
        render()
        exportTask = Task { [weak self, weak window, downloads] in
            do {
                let lease = try await downloads.acquireExport(id: id)
                var transferred = false
                defer {
                    if !transferred {
                        lease.finish()
                    }
                }
                guard let self, exportAttempt == attempt else { return }
                guard !Task.isCancelled, let window, viewIfLoaded?.window === window, canPresent,
                      downloads.entries.first(where: { $0.id == id })?.status == .completed
                else {
                    cancelPendingExport()
                    render()
                    return
                }
                let picker = BrowserMobileDownloadExportPicker(lease: lease) { [weak self] picker in
                    self?.finishExport(picker)
                }
                transferred = true
                exportPicker = picker
                exportTask = nil
                exportPresenter(self, picker)
                picker.presentationController?.delegate = picker
            } catch {
                guard let self, exportAttempt == attempt else { return }
                cancelPendingExport()
                interactionError = error as? BrowserMobileDownloadError == .busy
                    ? Self.localized("This download cannot be saved while its removal is pending.")
                    : Self.localized("This file could not be prepared. Try Save to Files again.")
                interactionErrorItemIDs = [id]
                render()
            }
        }
    }

    private func finishExport(_ picker: UIDocumentPickerViewController) {
        guard exportPicker === picker else { return }
        exportPicker = nil
        cancelPendingExport()
        render()
    }

    private func cancelPendingExport() {
        exportAttempt = nil
        exportingID = nil
        isExportingToPhotos = false
        exportTask?.cancel()
        exportTask = nil
    }

    @objc private func sceneChanged(_ notification: Notification) {
        guard let scene = notification.object as? UIWindowScene, viewIfLoaded?.window?.windowScene === scene else {
            return
        }
        sceneAllowsPresentation = notification.name == UIScene.didActivateNotification
        if !sceneAllowsPresentation {
            presentationGeneration = UUID()
            if exportTask != nil {
                cancelPendingExport()
            }
            if let alert = confirmation?.alert {
                cancelConfirmation(alert)
            }
        }
        render()
    }

    @objc private func retryPersistence() {
        guard !isClosing, !hasPendingAction, confirmation == nil, downloads.canRetryPersistence else { return }
        interactionError = nil
        retryTask = Task { [weak self, downloads] in
            await downloads.retryPersistence()
            guard let self else { return }
            retryTask = nil
            render()
        }
        render()
    }

    @objc private func close() {
        invalidate()
        (navigationController ?? self).dismiss(animated: true)
    }

    /// Shown on its own, the list has Done and Clear Completed on either
    /// side; pushed inside Settings, the back button keeps its place and
    /// Clear Completed moves to the right.
    private func placeBarButtons() {
        let isPushed = navigationController.map { $0.viewControllers.first !== self } ?? false
        navigationItem.leftBarButtonItem = isPushed ? nil : clearButton
        navigationItem.rightBarButtonItem = isPushed ? clearButton : doneButton
    }

    private func sizeStatusHeader() {
        guard isViewLoaded else { return }
        if statusStack.isHidden, kindBar.isHidden {
            if tableView.tableHeaderView != nil {
                tableView.tableHeaderView = nil
            }
            return
        }
        let width = tableView.bounds.width
        let size = header.systemLayoutSizeFitting(
            CGSize(width: width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required, verticalFittingPriority: .fittingSizeLevel,
        )
        if header.frame.size != size || tableView.tableHeaderView !== header {
            header.frame = CGRect(origin: .zero, size: size)
            tableView.tableHeaderView = header
        }
    }
}

// MARK: - DownloadConfirmation

@MainActor private final class DownloadConfirmation {
    // MARK: Internal

    enum Action {
        case delete(UUID)
        case clear(BrowserMobileDownloadClearScope)
    }

    weak var alert: UIAlertController?
    weak var window: UIWindow?
    let action: Action
    var isDismissing = false

    init(alert: UIAlertController, window: UIWindow, action: Action) {
        self.alert = alert
        self.window = window
        self.action = action
    }
}

// MARK: - BrowserMobileDownloadExportPicker

@MainActor private final class BrowserMobileDownloadExportPicker: UIDocumentPickerViewController,
                                                                  UIDocumentPickerDelegate,
                                                                  UIAdaptivePresentationControllerDelegate
{
    // MARK: Private

    private var lease: BrowserMobileDownloadExportLease?
    private var onFinish: (@MainActor (UIDocumentPickerViewController) -> Void)?

    init(
        lease: BrowserMobileDownloadExportLease,
        onFinish: @escaping @MainActor (UIDocumentPickerViewController) -> Void,
    ) {
        self.lease = lease
        self.onFinish = onFinish
        super.init(forExporting: [lease.url], asCopy: true)
        loadViewIfNeeded()
        shouldShowFileExtensions = true
        modalPresentationStyle = .formSheet
        delegate = self
        view.accessibilityIdentifier = "browser.downloads.export"
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    isolated deinit { lease?.finish() }

    // MARK: Internal

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        presentationController?.delegate = self
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        if controller === self {
            finish()
        }
    }

    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt _: [URL]) {
        if controller === self {
            finish()
        }
    }

    func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
        if presentationController.presentedViewController === self {
            finish()
        }
    }

    private func finish() {
        guard let lease else { return }
        self.lease = nil
        lease.finish()
        let callback = onFinish
        onFinish = nil
        callback?(self)
    }
}

// MARK: - BrowserMobileDownloadCell

@MainActor private final class BrowserMobileDownloadCell: UITableViewCell {
    // MARK: Internal

    /// What happens to a finished file's copy, or has happened.
    enum Export { case preparing, addingToPhotos, savedToPhotos }

    var action: (() -> Void)?

    /// Set for a file Photos takes: the button then opens a menu with both places.
    var photosAction: (() -> Void)? {
        didSet {
            let offersPhotos = photosAction != nil
            guard offersPhotos != actionButton.showsMenuAsPrimaryAction else { return }
            actionButton.menu = offersPhotos ? saveMenu() : nil
            actionButton.showsMenuAsPrimaryAction = offersPhotos
        }
    }

    var deleteAction: (() -> Bool)? {
        didSet {
            filenameLabel.accessibilityCustomActions = deleteAction == nil
                ? nil
                : [
                    UIAccessibilityCustomAction(name: Self.localized("Delete")) { [deleteAction] _ in
                        deleteAction?() ?? false
                    },
                ]
        }
    }

    // MARK: Private

    private let fileIcon = UIImageView()
    private let filenameLabel = UILabel()
    private let statusLabel = UILabel()
    private let progress = UIProgressView(progressViewStyle: .default)
    private let actionButton = UIButton(type: .system)

    override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
        super.init(style: style, reuseIdentifier: reuseIdentifier)
        selectionStyle = .none
        fileIcon.contentMode = .scaleAspectFit
        fileIcon.preferredSymbolConfiguration = .init(pointSize: 26, weight: .regular)
        fileIcon.isAccessibilityElement = false
        let labels = UIStackView(arrangedSubviews: [filenameLabel, statusLabel, progress])
        labels.axis = .vertical
        labels.spacing = 2
        labels.setCustomSpacing(6, after: statusLabel)
        let row = UIStackView(arrangedSubviews: [fileIcon, labels, actionButton])
        row.alignment = .center
        row.spacing = 12
        row.setCustomSpacing(6, after: labels)
        row.translatesAutoresizingMaskIntoConstraints = false
        contentView.addSubview(row)
        let actionWidth = actionButton.widthAnchor.constraint(equalToConstant: 44)
        actionWidth.priority = .init(999)
        let bottom = row.bottomAnchor.constraint(equalTo: contentView.bottomAnchor, constant: -10)
        bottom.priority = .init(999)
        NSLayoutConstraint.activate([
            row.leadingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.leadingAnchor),
            row.trailingAnchor.constraint(equalTo: contentView.layoutMarginsGuide.trailingAnchor, constant: 6),
            row.topAnchor.constraint(equalTo: contentView.topAnchor, constant: 10),
            bottom,
            fileIcon.widthAnchor.constraint(equalToConstant: 32),
            fileIcon.heightAnchor.constraint(equalToConstant: 36),
            actionButton.heightAnchor.constraint(equalToConstant: 44),
            actionWidth,
        ])
        separatorInset = UIEdgeInsets(top: 0, left: 64, bottom: 0, right: 0)
        filenameLabel.font = .preferredFont(forTextStyle: .body)
        filenameLabel.adjustsFontForContentSizeCategory = true
        filenameLabel.numberOfLines = 0
        statusLabel.font = .preferredFont(forTextStyle: .footnote)
        statusLabel.adjustsFontForContentSizeCategory = true
        statusLabel.numberOfLines = 0
        actionButton.setPreferredSymbolConfiguration(.init(pointSize: 19, weight: .medium), forImageIn: .normal)
        actionButton.addTarget(self, action: #selector(activate), for: .touchUpInside)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    private static func localized(_ key: String) -> String {
        BrowserAppLanguage.localized(key, tableName: "Mobile", comment: "Downloads")
    }

    @available(iOS 17.4, *) func showSaveMenu() { actionButton.performPrimaryAction() }

    func configure(entry: BrowserMobileDownload, export: Export?, exportAvailable: Bool, deleting: Bool) {
        let prefix = "browser.downloads." + entry.id.uuidString
        accessibilityIdentifier = prefix
        if filenameLabel.text != entry.filename { showFileIcon(for: entry.filename) }
        filenameLabel.text = entry.filename
        selectionStyle = entry.status == .completed && exportAvailable && !deleting ? .default : .none
        statusLabel.accessibilityLabel = nil
        statusLabel.textColor = entry.status == .failed ? .systemRed : .secondaryLabel
        actionButton.isHidden = deleting || (entry.status != .downloading && entry.status != .completed)
        let cancel = entry.status == .downloading
        let save = BrowserMobilePhotos.kind(of: entry.filename) == nil ? "Save to Files" : "Save"
        actionButton.accessibilityLabel = Self.localized(cancel ? "Cancel" : save)
        actionButton.setImage(UIImage(systemName: cancel ? "xmark.circle.fill" : "square.and.arrow.down"), for: .normal)
        actionButton.tintColor = cancel ? .secondaryLabel : .systemBlue
        filenameLabel.accessibilityIdentifier = prefix + ".filename"
        statusLabel.accessibilityIdentifier = prefix + ".status"
        progress.accessibilityIdentifier = prefix + ".progress"
        actionButton.accessibilityIdentifier = prefix + ".action"
        let received = ByteCountFormatter.string(fromByteCount: max(0, entry.receivedBytes), countStyle: .file)
        var amount = received
        if let total = entry.totalBytes, total > 0 {
            let formatted = ByteCountFormatter.string(fromByteCount: total, countStyle: .file)
            amount = String(format: Self.localized("%@ of %@"), received, formatted)
            progress.progress = Float(min(1, max(0, Double(entry.receivedBytes) / Double(total))))
        }
        progress.isHidden = entry.status != .downloading || (entry.totalBytes ?? 0) <= 0
        actionButton.isEnabled = !deleting && (entry.status == .downloading || exportAvailable)
        if deleting {
            statusLabel.text = Self.localized("Deleting…")
            progress.isHidden = true
            return
        }
        switch entry.status {
        case .downloading:
            statusLabel.text = Self.localized("Downloading") + " · " + amount
        case .completed:
            let detail =
                switch export {
                case .preparing: Self.localized("Preparing File…")
                case .addingToPhotos: Self.localized("Saving…")
                case .savedToPhotos: Self.localized("Saved to Photos")
                case nil: entry.sourceURL?.host
                }
            statusLabel.text = [received, detail].compactMap(\.self).joined(separator: " · ")
            statusLabel.accessibilityLabel = export == .preparing || export == .addingToPhotos
                ? nil
                : Self.localized("Completed") + " · " + (statusLabel.text ?? "")
        case .saving:
            statusLabel.text = Self.localized("Saving…")
        case .cancelled:
            statusLabel.text = Self.localized("Cancelled")
        case .failed:
            statusLabel.text = Self.localized("Failed") + (entry.error.map { "\n" + $0 } ?? "")
        }
    }

    private func saveMenu() -> UIMenu {
        UIMenu(children: [
            UIAction(title: Self.localized("Save to Photos"), image: UIImage(systemName: "photo")) { [weak self] _ in
                self?.photosAction?()
            },
            UIAction(
                title: Self.localized("Save to Files"), image: UIImage(systemName: "square.and.arrow.down"),
            ) { [weak self] _ in
                self?.action?()
            },
        ])
    }

    private func showFileIcon(for filename: String) {
        let type = UTType(filenameExtension: (filename as NSString).pathExtension) ?? .data
        let symbol: String
        let color: UIColor
        (symbol, color) =
            switch type {
            case _ where type.conforms(to: .archive): ("doc.zipper", .systemOrange)
            case _ where type.conforms(to: .pdf): ("doc.richtext.fill", .systemRed)
            case _ where type.conforms(to: .image): ("photo.fill", .systemTeal)
            case _ where type.conforms(to: .movie): ("film.fill", .systemIndigo)
            case _ where type.conforms(to: .audio): ("music.note", .systemPink)
            default: ("doc.text.fill", .systemBlue)
            }
        fileIcon.image = UIImage(systemName: symbol)
        fileIcon.tintColor = color
    }

    @objc private func activate() { action?() }
}
