// BrowserMobileArchiveViewController.swift

import UIKit

/// Bounded pages of profile-local recovery records. The document owns restore
/// identity, persistence, and publication to all windows.
final class BrowserMobileArchiveViewController: UITableViewController, UISearchResultsUpdating,
                                                UISearchBarDelegate, UISearchControllerDelegate
{
    struct Section {
        let title: String
        var entries: [BrowserTabArchiveEntry]

        static func group(
            _ entries: [BrowserTabArchiveEntry],
            now: Date = Date(),
            calendar: Calendar = .current,
        ) -> [Self] {
            let formatter = RelativeDateTimeFormatter()
            formatter.dateTimeStyle = .named
            let weeks = RelativeDateTimeFormatter()
            weeks.dateTimeStyle = .numeric
            let today = calendar.startOfDay(for: now)
            var result = [Self]()
            for entry in entries {
                let date = calendar.startOfDay(for: Date(timeIntervalSince1970: entry.archivedAt))
                let days = max(0, calendar.dateComponents([.day], from: date, to: today).day ?? 0)
                let title: String
                if days == 0 { title = String(mobile: "Today") }
                else if days < 7 { title = formatter.localizedString(from: DateComponents(day: -days)) }
                else if days < 35 {
                    // A standalone weekOfYear component formats as an empty string.
                    let start = calendar.date(byAdding: .day, value: -(days / 7) * 7, to: today) ?? date
                    title = weeks.localizedString(for: start, relativeTo: today)
                } else { title = date.formatted(.dateTime.month(.wide).year()) }
                if result.last?.title != title { result.append(Self(title: title, entries: [])) }
                result[result.count - 1].entries.append(entry)
            }
            return result
        }
    }

    // MARK: Private

    private enum Removal {
        case entry(String)
        case clear(BrowserTabArchiveBoundary)
    }

    private enum ArchivalChoice {
        case off
        case interval(BrowserTemporaryTabLifetime)

        // MARK: Internal

        var lifetime: BrowserTemporaryTabLifetime? {
            switch self {
            case .off: nil
            case .interval(let value): value
            }
        }
    }

    // MARK: Internal

    override var keyCommands: [UIKeyCommand]? {
        [UIKeyCommand(input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(cancelOrClose))]
    }

    let workspace: BrowserMobileWorkspace
    var didRestore: (() -> Void)?
    private(set) var pendingClearBoundary: BrowserTabArchiveBoundary?

    private let searchLoader: @MainActor (String, BrowserTabArchiveCursor?, Int) async throws -> BrowserTabArchivePage
    private let searchController = UISearchController(searchResultsController: nil)
    private var searchTask: Task<Void, Never>?
    private var loadGeneration = 0
    private var query = ""
    private var pendingSearchAction: (() -> Void)?
    private var isClosing = false
    private var isLoading = false
    private var isChangingArchive = false
    private var isCapturingBoundary = false
    private var boundaryLoadFailed = false
    private var isQueryInvalid = false
    private var failedRemoval: Removal?
    private var actionError: String?
    private var sections = [Section]()
    private var cursors: [BrowserTabArchiveCursor?] = [nil]
    private var nextCursor: BrowserTabArchiveCursor?
    private var lastRevision: Int?
    private var loadError: String?
    private var interactionError: String?
    private var newerButton = UIBarButtonItem()
    private var olderButton = UIBarButtonItem()
    private var clearButton = UIBarButtonItem()
    private var timingButton = UIBarButtonItem()
    private var doneButton = UIBarButtonItem()
    private var failedAutomaticArchival: ArchivalChoice?
    private let errorLabel = UILabel()
    private let retryButton = UIButton(type: .system)
    private let statusStack = UIStackView()
    private var isRetrying = false

    private var mayManage: Bool {
        workspace.canManageArchive && !isChangingArchive && !isCapturingBoundary && !isRetrying && !isClosing
    }

    private var mayRestore: Bool { mayManage && !isLoading && loadError == nil && failedRemoval == nil }

    init(
        workspace: BrowserMobileWorkspace,
        searchLoader: (@MainActor (String, BrowserTabArchiveCursor?, Int) async throws -> BrowserTabArchivePage)? = nil,
    ) {
        self.workspace = workspace
        self.searchLoader = searchLoader ?? { query, cursor, limit in
            try await workspace.searchArchivePage(query: query, before: cursor, limit: limit)
        }
        super.init(style: .insetGrouped)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func viewDidLoad() {
        super.viewDidLoad()
        title = String(mobile: "Archive")
        tableView.accessibilityIdentifier = "browser.archive.list"
        tableView.register(UITableViewCell.self, forCellReuseIdentifier: "Archive")
        tableView.rowHeight = UITableView.automaticDimension
        tableView.estimatedRowHeight = 50
        doneButton = UIBarButtonItem(barButtonSystemItem: .done, target: self, action: #selector(close))
        doneButton.accessibilityIdentifier = "browser.archive.done"
        timingButton = UIBarButtonItem(
            title: String(mobile: "Auto-Archive"),
            menu: UIMenu(children: []),
        )
        timingButton.accessibilityIdentifier = "browser.archive.timing"
        placeBarButtons()
        newerButton = UIBarButtonItem(
            title: String(mobile: "Newer"), style: .plain,
            target: self, action: #selector(showNewer),
        )
        olderButton = UIBarButtonItem(
            title: String(mobile: "Older"), style: .plain,
            target: self, action: #selector(showOlder),
        )
        newerButton.accessibilityIdentifier = "browser.archive.newer"
        olderButton.accessibilityIdentifier = "browser.archive.older"
        clearButton = UIBarButtonItem(
            image: UIImage(systemName: "trash"), style: .plain,
            target: self, action: #selector(requestClear),
        )
        clearButton.accessibilityLabel = String(mobile: "Clear Archive")
        clearButton.tintColor = .systemRed
        clearButton.accessibilityIdentifier = "browser.archive.clear"
        searchController.searchResultsUpdater = self
        searchController.delegate = self
        searchController.searchBar.delegate = self
        searchController.obscuresBackgroundDuringPresentation = false
        searchController.hidesNavigationBarDuringPresentation = false
        searchController.searchBar.placeholder = String(mobile: "Search Archive")
        searchController.searchBar.searchTextField.accessibilityIdentifier = "browser.archive.search"
        navigationItem.searchController = searchController
        if #available(iOS 26, *) {
            navigationItem.preferredSearchBarPlacement = BrowserMobileGlass.isOn() ? .integrated : .stacked
        }
        tableView.keyboardDismissMode = .interactive
        navigationItem.hidesSearchBarWhenScrolling = false
        definesPresentationContext = true
        errorLabel.font = .preferredFont(forTextStyle: .subheadline)
        errorLabel.adjustsFontForContentSizeCategory = true
        errorLabel.numberOfLines = 0
        errorLabel.textColor = .secondaryLabel
        retryButton.setTitle(String(mobile: "Retry"), for: .normal)
        retryButton.accessibilityIdentifier = "browser.archive.retry"
        retryButton.heightAnchor.constraint(greaterThanOrEqualToConstant: 44).isActive = true
        retryButton.addTarget(self, action: #selector(retry), for: .touchUpInside)
        statusStack.axis = .vertical
        statusStack.spacing = 8
        statusStack.isLayoutMarginsRelativeArrangement = true
        statusStack.directionalLayoutMargins = .init(top: 12, leading: 20, bottom: 12, trailing: 20)
        statusStack.addArrangedSubview(errorLabel)
        statusStack.addArrangedSubview(retryButton)
        render()
    }

    override func viewWillAppear(_ animated: Bool) {
        super.viewWillAppear(animated)
        placeBarButtons()
        updateToolbar(animated: animated)
        render()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        sizeStatusHeader()
    }

    override func viewDidDisappear(_ animated: Bool) {
        super.viewDidDisappear(animated)
        if isBeingDismissed || navigationController?.isBeingDismissed == true {
            isClosing = true
            searchTask?.cancel()
            loadGeneration &+= 1
        }
    }

    override func numberOfSections(in _: UITableView) -> Int { max(1, sections.count) }

    override func tableView(_: UITableView, numberOfRowsInSection section: Int) -> Int {
        sections.isEmpty ? 0 : sections[section].entries.count
    }

    override func tableView(_: UITableView, titleForHeaderInSection section: Int) -> String? {
        sections.isEmpty ? nil : sections[section].title
    }

    override func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "Archive", for: indexPath)
        guard let entry = entry(at: indexPath) else { return cell }
        let address = entry.tab.urlString
        let chat = BrowserMobileChatThread.id(in: address) != nil
        let file = BrowserMobileOpenedFiles.name(of: address)
        let url = URL(string: address)
        var content = cell.defaultContentConfiguration()
        content.text = entry.tab.userTitleOverride ?? entry.title ?? file ?? url?.host ?? address
        content.secondaryText = chat
            ? "OpenArc Chat"
            : file ?? address.replacingOccurrences(
                of: "^https?://", with: "", options: [.regularExpression, .caseInsensitive],
            )
        let icons = BrowserMobileFavicons.shared
        let icon = traitCollection.userInterfaceStyle == .dark
            ? icons.iconOnDark(forPage: address)
            : icons.icon(forPage: address)
        content.image = chat
            ? UIImage(systemName: "bubble.left.and.bubble.right.fill")
            : icon ?? UIImage(systemName: file == nil ? "globe" : "doc")
        content.imageProperties.maximumSize = CGSize(width: 20, height: 20)
        content.imageProperties.reservedLayoutSize = CGSize(width: 20, height: 20)
        content.imageProperties.cornerRadius = 4
        if icon == nil { content.imageProperties.tintColor = .secondaryLabel }
        content.imageToTextPadding = 12
        content.textToSecondaryTextVerticalPadding = 1
        content.directionalLayoutMargins = .init(top: 6, leading: 14, bottom: 6, trailing: 14)
        let lines = traitCollection.preferredContentSizeCategory.isAccessibilityCategory ? 0 : 1
        content.textProperties.numberOfLines = lines
        content.textProperties.font = .preferredFont(forTextStyle: .callout)
        content.secondaryTextProperties.numberOfLines = lines
        content.secondaryTextProperties.font = .preferredFont(forTextStyle: .caption1)
        content.secondaryTextProperties.color = .secondaryLabel
        cell.contentConfiguration = content
        cell.separatorInset = .init(top: 0, left: 46, bottom: 0, right: 0)
        cell.accessibilityValue = Date(timeIntervalSince1970: entry.archivedAt).formatted(
            date: .abbreviated,
            time: .shortened,
        )
        cell.accessibilityIdentifier = "browser.archive.entry." + entry.id
        cell.accessibilityHint = String(mobile: "Restore Tab")
        cell.selectionStyle = mayRestore ? .default : .none
        cell.contentView.alpha = mayRestore ? 1 : 0.5
        return cell
    }

    override func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: true)
        guard mayRestore, !isEditing, let entry = entry(at: indexPath) else { return }
        finishSearchThen { [weak self] in self?.selectEntry(entry) }
    }

    override func tableView(
        _: UITableView, trailingSwipeActionsConfigurationForRowAt indexPath: IndexPath,
    ) -> UISwipeActionsConfiguration? {
        guard mayRestore, let id = entry(at: indexPath)?.id else { return nil }
        let action = UIContextualAction(
            style: .destructive, title: String(mobile: "Delete"),
        ) { [weak self] _, _, completion in
            guard let self, mayRestore else { completion(false)
                return
            }
            remove(.entry(id), completion: completion)
        }
        let configuration = UISwipeActionsConfiguration(actions: [action])
        configuration.performsFirstActionWithFullSwipe = false
        return configuration
    }

    override func setEditing(_ editing: Bool, animated: Bool) {
        super.setEditing(editing, animated: animated)
        updateToolbar(animated: animated)
    }

    override func tableView(
        _: UITableView,
        commit editingStyle: UITableViewCell.EditingStyle,
        forRowAt indexPath: IndexPath,
    ) {
        guard editingStyle == .delete, mayRestore, let id = entry(at: indexPath)?.id else { return }
        remove(.entry(id))
    }

    func updateSearchResults(for searchController: UISearchController) {
        guard searchController.searchBar.searchTextField.markedTextRange == nil else { return }
        let text = String((searchController.searchBar.text ?? "").prefix(256))
        if searchController.searchBar.text != text {
            searchController.searchBar.text = text
        }
        setQuery(text.trimmingCharacters(in: .whitespacesAndNewlines), debounce: true)
    }

    func searchBarTextDidEndEditing(_ searchBar: UISearchBar) {
        guard searchBar.searchTextField.markedTextRange == nil else { return }
        updateSearchResults(for: searchController)
    }

    func didDismissSearchController(_: UISearchController) {
        searchController.searchBar.text = ""
        setQuery("", debounce: false)
        let action = pendingSearchAction
        pendingSearchAction = nil
        if !isClosing {
            action?()
        }
    }

    func chooseClearBoundary(_ boundary: BrowserTabArchiveBoundary, dismissing picker: UIAlertController) {
        guard pendingClearBoundary == boundary else { return }
        pendingClearBoundary = nil
        picker.dismiss(animated: true) { [weak self] in self?.remove(.clear(boundary)) }
    }

    func cancelClear(dismissing picker: UIAlertController) {
        pendingClearBoundary = nil
        picker.dismiss(animated: true)
    }

    /// Used by the native menu. Publish the checkmark only after the profile's
    /// atomic preference write succeeds; Retry retains the exact chosen value.
    func chooseAutomaticArchival(_ lifetime: BrowserTemporaryTabLifetime?) {
        guard workspace.canConfigureAutomaticTabArchival, !isChangingArchive, !isCapturingBoundary,
              !isRetrying, !isClosing else { return }
        let succeeded = workspace.setAutomaticTabArchival(lifetime: lifetime)
        failedAutomaticArchival = succeeded ? nil : lifetime.map(ArchivalChoice.interval) ?? .off
        render()
    }

    func render() {
        guard isViewLoaded else { return }
        if !workspace.spaces.isEmpty {
            interactionError = nil
        }
        if lastRevision != workspace.archiveRevision {
            lastRevision = workspace.archiveRevision
            cursors = [nil]
            loadPage()
        }
        updatePresentation()
    }

    private func entry(at path: IndexPath) -> BrowserTabArchiveEntry? {
        guard sections.indices.contains(path.section), sections[path.section].entries.indices.contains(path.row)
        else { return nil }
        return sections[path.section].entries[path.row]
    }

    private func placeBarButtons() {
        let isPushed = navigationController.map { $0.viewControllers.first !== self } ?? false
        navigationItem.leftBarButtonItem = isPushed ? nil : editButtonItem
        navigationItem.rightBarButtonItem = isPushed ? editButtonItem : doneButton
    }

    private func updateToolbar(animated: Bool) {
        var items = [UIBarButtonItem]()
        if isEditing {
            items = [timingButton, UIBarButtonItem(systemItem: .flexibleSpace), clearButton]
        } else {
            if cursors.count > 1 { items.append(newerButton) }
            if #available(iOS 26, *), BrowserMobileGlass.isOn() {
                items.append(navigationItem.searchBarPlacementBarButtonItem)
            } else if !items.isEmpty { items.append(UIBarButtonItem(systemItem: .flexibleSpace)) }
            if nextCursor != nil { items.append(olderButton) }
        }
        if toolbarItems != items { setToolbarItems(items, animated: animated) }
        if let navigationController, navigationController.topViewController === self {
            navigationController.setToolbarHidden(items.isEmpty, animated: animated)
        }
    }

    private func setQuery(_ value: String, debounce: Bool) {
        guard query != value, !isClosing else { return }
        query = value
        cursors = [nil]
        loadPage(debounce: debounce)
    }

    private func loadPage(debounce: Bool = false) {
        guard !isClosing else { return }
        loadGeneration &+= 1
        let generation = loadGeneration
        searchTask?.cancel()
        let query = query
        let cursor = cursors.last ?? nil
        let loader = searchLoader
        isLoading = true
        loadError = nil
        isQueryInvalid = false
        sections = []
        nextCursor = nil
        tableView.reloadData()
        updatePresentation()
        searchTask = Task { @MainActor [weak self] in
            do {
                if debounce {
                    try await Task.browserSleep(for: .milliseconds(200))
                }
                try Task.checkCancellation()
                let page = try await loader(query, cursor, 50)
                guard let self, !Task.isCancelled, !isClosing, loadGeneration == generation else { return }
                sections = Section.group(page.entries)
                nextCursor = page.nextCursor
                isLoading = false
                tableView.reloadData()
                updatePresentation()
            } catch {
                guard let self, !Task.isCancelled, !isClosing, loadGeneration == generation else { return }
                isLoading = false
                isQueryInvalid = error as? BrowserTabArchiveError == .invalidQuery
                loadError = isQueryInvalid
                    ? String(mobile: "Use a shorter search.")
                    : String(mobile: "The archive could not be loaded. Try again.")
                updatePresentation()
            }
        }
    }

    private func finishSearchThen(_ action: @escaping () -> Void) {
        guard !isClosing else { return }
        if searchController.isActive {
            pendingSearchAction = action
            searchController.isActive = false
        } else {
            guard presentedViewController == nil else { return }
            view.endEditing(true)
            action()
        }
    }

    private func selectEntry(_ entry: BrowserTabArchiveEntry) {
        // Search dismissal may reload the list. The captured identity is checked
        // against the document again, independently of the new rendered rows.
        guard mayManage, presentedViewController == nil else { return }
        // An archived tab opens again as a mobile tab.
        restore(entry)
    }

    private func remove(_ action: Removal, completion: ((Bool) -> Void)? = nil) {
        guard mayManage else { completion?(false)
            return
        }
        isChangingArchive = true
        failedRemoval = nil
        actionError = nil
        searchTask?.cancel()
        loadGeneration &+= 1
        isLoading = false
        updatePresentation()
        let workspace = workspace
        Task { @MainActor [weak self] in
            let succeeded: Bool =
                switch action {
                case .entry(let id): await workspace.deleteArchivedTab(id: id)
                case .clear(let boundary): await workspace.clearArchive(through: boundary)
                }
            completion?(succeeded)
            guard let self else { return }
            isChangingArchive = false
            if !succeeded {
                failedRemoval = action
                actionError = workspace.archiveError ?? String(mobile: "The archive could not be changed. Try again.")
            }
            lastRevision = workspace.archiveRevision
            cursors = [nil]
            loadPage()
        }
    }

    private func updatePresentation() {
        updateTimingMenu()
        updateToolbar(animated: false)
        newerButton.isEnabled = cursors.count > 1 && !isLoading && !isChangingArchive && !isRetrying
        olderButton.isEnabled = nextCursor != nil && !isLoading && !isChangingArchive && !isRetrying
        // An archive known to be empty, unfiltered and fully loaded has nothing to clear.
        let knownEmpty = sections.isEmpty && query.isEmpty && cursors.count == 1 && nextCursor == nil
            && !isLoading && loadError == nil
        clearButton.isEnabled = mayManage && failedRemoval == nil && !knownEmpty
        errorLabel.text = workspace.sessionError ?? actionError ?? loadError ?? interactionError ?? workspace
            .automaticTabArchivalError ?? workspace.archiveError
        retryButton.isHidden = workspace.sessionError == nil && (loadError == nil || isQueryInvalid)
            && failedRemoval == nil && !boundaryLoadFailed && workspace.automaticTabArchivalError == nil
        retryButton.isEnabled = !isRetrying && !isChangingArchive && !isCapturingBoundary
        tableView.tableHeaderView = errorLabel.text == nil ? nil : statusStack
        sizeStatusHeader()
        if sections.isEmpty, errorLabel.text == nil {
            var empty = BrowserEmptyList()
            if isLoading || isCapturingBoundary {
                empty.text = String(mobile: "Loading Archive…")
            } else if !query.isEmpty {
                empty.text = String(mobile: "No Matching Tabs")
            } else {
                empty.text = String(mobile: "No Archived Tabs")
                empty.secondaryText = String(mobile: "Tabs you close appear here.")
            }
            setBrowserEmptyList(empty)
        } else {
            setBrowserEmptyList(nil)
        }
        for cell in tableView.visibleCells {
            cell.contentView.alpha = mayRestore ? 1 : 0.5
            cell.selectionStyle = mayRestore ? .default : .none
        }
    }

    private func updateTimingMenu() {
        timingButton.isEnabled = workspace.canConfigureAutomaticTabArchival && mayManage
        let enabled = workspace.automaticTabArchivalEnabled
        var actions = [UIAction(
            title: String(mobile: "Off"), identifier: .init("browser.archive.timing.off"),
            state: enabled ? .off : .on,
        ) { [weak self] _ in self?.chooseAutomaticArchival(nil) }]
        for lifetime in BrowserTemporaryTabLifetime.allCases {
            let title =
                switch lifetime {
                case .twelveHours: String(mobile: "After 12 Hours")
                case .twentyFourHours: String(mobile: "After 1 Day")
                case .threeDays: String(mobile: "After 3 Days")
                case .sevenDays: String(mobile: "After 7 Days")
                case .thirtyDays: String(mobile: "After 30 Days")
                }
            actions.append(UIAction(
                title: title, identifier: .init("browser.archive.timing." + lifetime.rawValue),
                state: enabled && workspace.temporaryTabLifetime == lifetime ? .on : .off,
            ) { [weak self] _ in self?.chooseAutomaticArchival(lifetime) })
        }
        timingButton.menu = UIMenu(
            title: String(mobile: "Auto-Archive Today Tabs"),
            children: actions,
        )
    }

    private func sizeStatusHeader() {
        guard tableView.tableHeaderView === statusStack else { return }
        let width = tableView.bounds.width
        let size = statusStack.systemLayoutSizeFitting(
            CGSize(width: width, height: UIView.layoutFittingCompressedSize.height),
            withHorizontalFittingPriority: .required, verticalFittingPriority: .fittingSizeLevel,
        )
        guard statusStack.frame.size != CGSize(width: width, height: size.height) else { return }
        statusStack.frame = CGRect(x: 0, y: 0, width: width, height: size.height)
        tableView.tableHeaderView = statusStack
    }

    private func restore(_ entry: BrowserTabArchiveEntry) {
        guard mayManage, failedRemoval == nil else { return }
        if workspace.restoreArchivedTab(id: entry.id) != nil,
           workspace.sessionError == nil, workspace.canRestoreArchivedTab
        {
            let presenter = navigationController?.presentingViewController ?? presentingViewController
            presenter?.dismiss(animated: true, completion: didRestore)
        } else {
            render()
        }
    }

    @objc private func cancelOrClose() {
        if searchController.isActive {
            pendingSearchAction = nil
            searchController.isActive = false
            return
        }
        close()
    }

    @objc private func close() {
        isClosing = true
        searchTask?.cancel()
        loadGeneration &+= 1
        let presenter = navigationController?.presentingViewController ?? presentingViewController
        presenter?.dismiss(animated: true)
    }

    @objc private func requestClear() {
        guard mayManage, failedRemoval == nil else { return }
        finishSearchThen { [weak self] in self?.captureClearBoundary() }
    }

    private func captureClearBoundary() {
        guard mayManage, presentedViewController == nil else { return }
        isCapturingBoundary = true
        boundaryLoadFailed = false
        actionError = nil
        updatePresentation()
        let workspace = workspace
        Task { @MainActor [weak self] in
            do {
                let boundary = try await workspace.archiveClearBoundary()
                guard let self, !isClosing else { return }
                isCapturingBoundary = false
                guard presentedViewController == nil else { updatePresentation()
                    return
                }
                pendingClearBoundary = boundary
                let picker = UIAlertController(
                    title: String(mobile: "Clear Archive?"),
                    message: String(
                        mobile: "Remove all currently archived tabs, including those hidden by search? Tabs archived after this confirmation opens will be kept.",
                    ),
                    preferredStyle: .actionSheet,
                )
                picker.addAction(UIAlertAction(
                    title: String(mobile: "Clear Archive"), style: .destructive,
                ) { [weak self, weak picker] _ in
                    guard let picker else { return }
                    self?.chooseClearBoundary(boundary, dismissing: picker)
                })
                picker.addAction(UIAlertAction(
                    title: String(mobile: "Cancel"), style: .cancel,
                ) { [weak self, weak picker] _ in
                    guard let picker else { return }
                    self?.cancelClear(dismissing: picker)
                })
                picker.popoverPresentationController?.barButtonItem = clearButton
                present(picker, animated: true)
                updatePresentation()
            } catch {
                guard let self, !isClosing else { return }
                isCapturingBoundary = false
                boundaryLoadFailed = true
                actionError = String(mobile: "The archive could not be loaded. Try again.")
                updatePresentation()
            }
        }
    }

    @objc private func showOlder() {
        guard let nextCursor, !isLoading, !isChangingArchive, !isRetrying else { return }
        cursors.append(nextCursor)
        loadPage()
        updatePresentation()
        tableView.setContentOffset(CGPoint(x: 0, y: -tableView.adjustedContentInset.top), animated: false)
    }

    @objc private func showNewer() {
        guard cursors.count > 1, !isLoading, !isChangingArchive, !isRetrying else { return }
        cursors.removeLast()
        loadPage()
        updatePresentation()
        tableView.setContentOffset(CGPoint(x: 0, y: -tableView.adjustedContentInset.top), animated: false)
    }

    @objc private func retry() {
        guard !isRetrying, !isChangingArchive, !isCapturingBoundary else { return }
        if let failedAutomaticArchival, workspace.sessionError == nil {
            chooseAutomaticArchival(failedAutomaticArchival.lifetime)
            return
        }
        if workspace.automaticTabArchivalError != nil, workspace.sessionError == nil {
            workspace.reloadAutomaticTabArchivalSettings()
            render()
            return
        }
        if boundaryLoadFailed, workspace.sessionError == nil {
            requestClear()
            return
        }
        if let failedRemoval, workspace.sessionError == nil {
            remove(failedRemoval)
            return
        }
        isRetrying = true
        updatePresentation()
        Task { @MainActor [weak self] in
            guard let self else { return }
            _ = await workspace.retryPersistence()
            isRetrying = false
            lastRevision = workspace.archiveRevision
            cursors = [nil]
            loadPage()
            updatePresentation()
        }
    }
}
