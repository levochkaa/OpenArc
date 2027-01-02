// BrowserMobilePhoneViewController.swift

import Combine
import StoreKit
import UIKit

// MARK: - BrowserMobilePhoneViewController

/// The phone's browser: the page fills the screen under a bottom bar. The bar
/// grows into the page menu or the search panel, and the tab stack opens a
/// switcher of tab pictures.
final class BrowserMobilePhoneViewController: UIViewController {
    // MARK: Internal

    enum Mode: Equatable {
        case browsing
        case pageMenu
        case search
        case switcher
    }

    /// Text size steps Safari uses, as page zoom.
    static let zoomSteps: [CGFloat] = [0.5, 0.75, 0.85, 1, 1.15, 1.25, 1.5, 1.75, 2, 2.5, 3]

    // MARK: Tab stack flights

    /// The stack shows two cards; the others hide behind the back one.
    private static let hiddenStackSlot = 2

    /// How long after a switch, or after its page stops loading, a tab's last
    /// picture keeps deciding the bar: WebKit reports its empty background
    /// for a moment after the page finishes.
    private static let backdropSettleDelay: CFTimeInterval = 0.6

    /// The page menu leaves the bar at full speed and slows all the way in,
    /// about a fifth of the way up in the first frame; it falls back the same
    /// way, a little longer.
    private static let pageMenuRise = UICubicTimingParameters(
        controlPoint1: CGPoint(x: 0.3, y: 1), controlPoint2: CGPoint(x: 0.3, y: 1),
    )
    private static let darkBase = UIColor(red: 22 / 255, green: 22 / 255, blue: 37 / 255, alpha: 1)
    private static let lightBase = UIColor(red: 233 / 255, green: 233 / 255, blue: 241 / 255, alpha: 1)
    private static let pageMenuFall = UICubicTimingParameters(
        controlPoint1: CGPoint(x: 0.25, y: 1), controlPoint2: CGPoint(x: 0.2, y: 1),
    )

    /// By then the second tap of a double tap on a card has come. Sooner, it would hit a link of the page.
    private static let cardPassesTouches: CFTimeInterval = 0.22

    override var canBecomeFirstResponder: Bool { true }

    override var keyCommands: [UIKeyCommand]? {
        let find = UIKeyCommand(
            title: String(mobile: "Find in Page"),
            action: #selector(findInPage), input: "f", modifierFlags: .command,
        )
        find.wantsPriorityOverSystemBehavior = true
        return [
            find,
            UIKeyCommand(
                title: String(mobile: "Open Location"),
                action: #selector(editAddress), input: "l", modifierFlags: .command,
            ),
            UIKeyCommand(
                title: String(mobile: "New Tab"),
                action: #selector(newTab), input: "t", modifierFlags: .command,
            ),
            UIKeyCommand(
                title: String(mobile: "Close Tab"),
                action: #selector(closeCurrentTab), input: "w", modifierFlags: .command,
            ),
            UIKeyCommand(
                title: String(mobile: "Reload"),
                action: #selector(reload), input: "r", modifierFlags: .command,
            ),
            UIKeyCommand(input: UIKeyCommand.inputEscape, modifierFlags: [], action: #selector(escape)),
        ]
    }

    override var prefersStatusBarHidden: Bool {
        if fullWidth, mode == .browsing || mode == .pageMenu { return true }
        if mode == .pageMenu, BrowserMobileTabLayout.isDuo { return pagePanel.isExpanded }
        return statusCorner != nil && Self.hidesStatusCorner(mode)
    }

    override var preferredStatusBarStyle: UIStatusBarStyle {
        // Leaving the switcher, the status bar takes the page's colors as its card starts to grow.
        if mode == .switcher && !isLeavingSwitcher || showsHome { return .lightContent }
        if mode == .search, !searchKeepsPage { return hasLightBase ? .darkContent : .lightContent }
        // A swipe's row of cards shows the app's backdrop until it lets go.
        if let swipe, swipe.isRow, !swipe.isSettling { return .lightContent }
        // The empty state or the load error fills the page's place.
        if currentChat != nil { return .lightContent }
        if contentView.isHidden { return traitCollection.userInterfaceStyle == .dark ? .lightContent : .darkContent }
        return (scrolledStatusDark ?? isStatusBandDark) ? .lightContent : .darkContent
    }

    let workspace: BrowserMobileWorkspace

    private(set) var mode = Mode.browsing {
        didSet {
            if mode != .switcher { reviewTask?.cancel() }
            // A tip goes away once anything opens over the page.
            if mode != .browsing { closeTip() }
            endUndo()
            // The mark sinks behind search and the panels, and comes back with the backdrop.
            if (mode == .browsing) != (oldValue == .browsing) {
                let visible = mode == .browsing
                UIView.animate(
                    withDuration: visible ? 0.25 : 0.15,
                    delay: 0,
                    options: [.allowUserInteraction, .beginFromCurrentState],
                ) {
                    self.homeLogo.alpha = visible ? 1 : 0
                }
            }
            // The loading line belongs to the page; the switcher, search and
            // the page menu hide it.
            bar.loadingLine.isHidden = mode != .browsing
            if (mode == .browsing) != (oldValue == .browsing) {
                let visible = mode == .browsing
                UIView.animate(
                    withDuration: visible ? 0.2 : 0.1,
                    delay: 0,
                    options: [.allowUserInteraction, .beginFromCurrentState],
                ) {
                    self.downloadToasts.alpha = visible ? 1 : 0
                }
            }
            if mode != oldValue, BrowserMobileTabLayout.isDuo || statusCorner != nil {
                setNeedsStatusBarAppearanceUpdate()
            }
        }
    }

    /// Leaves private tabs' pictures out of the tab stack.
    var hidesPrivateCards = false {
        didSet {
            guard hidesPrivateCards != oldValue else { return }
            if hidesPrivateCards {
                // They are only in memory, in a cache the system empties as
                // the app goes to the background.
                for tab in workspace.tabs where tab.isPrivate {
                    hiddenPictures[tab.id] = thumbnails.image(for: tab.id)
                }
            } else {
                for tab in workspace.tabs where tab.isPrivate && thumbnails.image(for: tab.id) == nil {
                    if let picture = hiddenPictures[tab.id] { thumbnails.store(picture, for: tab.id, persist: false) }
                }
                hiddenPictures = [:]
            }
            updateTabStack()
        }
    }

    lazy var javaScriptDialogPresenter =
        BrowserMobileJavaScriptDialogPresenter(host: self) { [weak self] id, response in
            self?.workspace.resolveJavaScriptDialog(id: id, response: response)
        }

    lazy var httpAuthenticationPresenter =
        BrowserMobileHTTPAuthenticationPresenter(host: self) { [weak self] id, response in
            self?.workspace.resolveHTTPAuthentication(id: id, response: response)
        }

    // MARK: Private

    private let contentView: UIView
    private let pageContainer = UIView()
    private let statusBand = BrowserMobileStatusBand()
    /// Goes on with the page's lower edge under the bar, for a site that ends above it.
    private let pageFloor = UIView()
    /// Cuts the status bar's band off the page while it is a card, so the
    /// card starts at the top of the safe area with the page in place under it.
    private let pageCardMask = UIView()
    /// The page's background beside it in the side insets, such as the
    /// camera column on iPhone Duo, which WebKit leaves unpainted on some
    /// systems.
    private let sideBands = [UIView(), UIView()]
    private var isStatusBandDark = false
    private var scrolledStatusDark: Bool? {
        didSet {
            if oldValue != scrolledStatusDark { setNeedsStatusBarAppearanceUpdate() }
        }
    }

    private var isStatusSampleScheduled = false
    /// The last picture `isPictureTopDark` read, and what it found.
    private var pictureTopDarkness: (image: UIImage, dark: Bool)?
    /// Darkens the page while it is the search panel's card.
    private let pageDim = UIView()
    private var currentChat: BrowserMobileChatViewController?
    private var chats = [UUID: BrowserMobileChatViewController]()
    private var chatTitles = [UUID: String]()
    private var pendingChat: (id: UUID, question: String)?
    private let bar = BrowserMobilePhoneBarView()
    private let downloadToasts = BrowserMobileDownloadToasts()
    /// Downloads confirmed in this window, newest first, while their toasts show.
    private var toastDownloadIDs = [UUID]()
    /// The downloads whose confirmation this window asks for.
    private weak var confirmingDownloads: BrowserMobileDownloads?
    /// How far below its place the bar is while a new tab from search comes in.
    private var barEntryDrop: CGFloat = 0
    /// The last toast is sliding away under the bar.
    private var isDroppingToast = false
    /// Fills the screen while no page is open.
    private let appBackdrop = BrowserMobileAppBackdrop()
    private let homeLogo = BrowserMobileHomeLogo()
    /// No page is open: the backdrop shows, with Spaces and Settings in the bar.
    private var showsHome = false
    /// The switcher's chosen card is growing into the page.
    private var isLeavingSwitcher = false {
        didSet { leavingSwitcherSince = isLeavingSwitcher ? CACurrentMediaTime() : 0 }
    }

    private var leavingSwitcherSince: CFTimeInterval = 0
    private var statusCorner: CGRect?
    private var appliedObscuredInsets: UIEdgeInsets?
    private var appliedViewportInsets: (minimum: UIEdgeInsets, maximum: UIEdgeInsets)?
    private let emptyState = UIStackView()
    /// A launch shows the bar on a dark screen while the tabs come back, and
    /// says what it is doing only once that takes longer than a second.
    private var showsRestoreNotice = false
    private var restoreNoticeTimer: Timer?
    private let emptyTitle = UILabel()
    private let emptyMessage = UILabel()
    private let emptyAction = UIButton(type: .system)
    private let loadError = BrowserMobileLoadErrorView()
    private let thumbnails = BrowserMobileTabThumbnails.shared
    /// Private tabs' pictures while they are out of the tab stack.
    private var hiddenPictures = [String: UIImage]()
    private let favicons = BrowserMobileFavicons.shared
    private var isBackdropSampleScheduled = false
    /// Looks at the page's pixels that found it not drawn yet.
    private var backdropRetries = 0
    /// A tab just switched to: until its page has loaded and drawn for a
    /// moment, its last picture decides the bar, not WebKit's empty background.
    private var settlingTab: (id: String, until: CFTimeInterval)?
    private var isSettledSampleScheduled = false
    private var renderedTabID: String?
    private var wasLoading = [String: Bool]()
    private var didAutoOpenSearch = false
    /// What the Home Screen widget asked for, done once the tabs are ready.
    private var pendingAppLink: BrowserMobileAppLink?
    private var shownOpenedLinkCount: Int
    private var shownFileFailureCount = 0

    // Bar collapse while scrolling.
    private var scrollObservation: NSKeyValueObservation?
    private var barScrolling = BrowserMobileBarScrolling()
    /// How far the bar has slid down with the page's scrolling, 0 to 1.
    private var barHidden: CGFloat = 0
    private var barSnap: DispatchWorkItem?
    private weak var observedScrollView: UIScrollView?

    /// Panels.
    /// A panel grown out of the bar; while it is up, it is the bar.
    private var surface: UIView? {
        didSet { bar.background.isCovered = surface != nil }
    }

    /// A dark panel's material: the bar's own while the panel is the bar,
    /// turning into the panel's glass as it rises.
    private var surfaceTint: BrowserMobileBarMaterial?
    /// A light panel's material.
    private var surfaceGlass: UIView?
    private var dismissCatcher: UIView?
    /// Search opened from the page menu: the page stays full screen under
    /// the menu's dimming instead of shrinking into a card.
    private var searchKeepsPage = false
    /// What shows around the page as search's card is light with a light search, until the page is whole again.
    private var hasLightBase = false {
        didSet {
            guard hasLightBase != oldValue else { return }
            view.backgroundColor = hasLightBase ? Self.lightBase : Self.darkBase
            setNeedsStatusBarAppearanceUpdate()
        }
    }

    /// Drags the open search panel down to close it.
    private weak var surfacePan: UIPanGestureRecognizer?
    private var surfaceGhosts = [UIView]()
    /// What the ghosts are copies of, in the same order.
    private var ghostedControls = [UIControl]()
    private var surfaceDragStartTop: CGFloat = 0
    /// Where the finger last turned, in the drag's translation, and whether it
    /// was going up from there: a panel brought back up is let go open.
    private var surfaceDragTurn: CGFloat = 0
    private var surfaceDragGoesUp = false
    /// Search opened from the switcher: it rises over the cards, and closing
    /// it goes back to them instead of to the last tab.
    private var searchOverSwitcher = false
    private lazy var pagePanel = BrowserMobilePagePanel()
    /// The tab whose page still shows what was blocked before a switch in the page menu; it loads again as the menu
    /// closes.
    private var staleBlockingTabID: String?
    /// While the page menu is open: what its cards show can change in Settings over it.
    private var pageMenuObservations = Set<AnyCancellable>()
    private lazy var searchPanel = BrowserMobileSearchPanel()
    private var searchReplacesPage = false
    private var keyboardTop: CGFloat?
    /// The keyboard went down while search stayed open, so the panel sits at the bottom.
    private var isSearchKeyboardDismissed = false
    /// What was last typed for a new tab; the next search for a new tab
    /// starts with it selected, until the app leaves the screen.
    private var leftSearchText: String?
    /// Follows the keyboard's top, as it moves under a finger too.
    private let keyboardTracker = BrowserMobileKeyboardTracker()
    private var laidOutSize = CGSize.zero

    /// Switcher.
    private var switcher: BrowserMobileTabSwitcherView?
    private var tabPinch: BrowserMobileTabPinch?
    private var reviewTask: Task<Void, Never>?
    /// Holds the cards flying between the switcher and the tab stack, over the bar.
    private var switcherFlight: UIView?
    /// Hides the older cards where the page's card covers them (`makeFlightHole`).
    private var flightHole: (ring: UIView, host: UIView)?
    /// The page's card that the flying older tabs pass under, and the mask
    /// that hides them there.
    private var isAnimatingSwitcher = false {
        didSet { switcher?.holdsCards = isAnimatingSwitcher }
    }

    /// The cards are on their way in, with no finger on them: a touch takes them at once (`takeOpeningSwitcher`).
    private var isOpeningSwitcher = false
    /// Counts the cards' ways in and out. One that a touch cut short must not finish.
    private var switcherRun = 0
    /// Takes the page between the fingers or the grid and its place.
    private var pageZoomAnimator: UIViewPropertyAnimator?

    private weak var presentedTabs: BrowserMobileTabsViewController?

    /// The panel on its way back into the bar, and what follows.
    private var closingPanel: (surface: UIView, isPageMenu: Bool, completion: (() -> Void)?)?
    /// One that was let go of midway, until it has faded.
    private weak var leavingSurface: UIView?

    /// Bar swipe between tabs.
    private var swipe: BarSwipe?
    /// The tap a sideways swipe gives as it snaps into the row or back out of it.
    private let rowSnapHaptic = UIImpactFeedbackGenerator(style: .light)
    /// The spoken conversation that holding New Tab starts, and its screen.
    private var voiceAssistant: BrowserMobileVoiceAssistant?
    private var voiceAssistantView: BrowserMobileVoiceAssistantView?
    /// The tip over the page, and pages loaded since the last one closed.
    private var tipView: BrowserMobileTipView?
    private var tipTarget: BrowserMobileTips.Target?
    private var pagesSinceTip = BrowserMobileTips.pagesBetweenTips
    #if DEBUG
        private var didForceTip = false
    #endif
    /// Tabs a swipe in from the left edge closed, the last one last: the
    /// right edge brings one back while its neighbor is still showing.
    private var edgeClosedTabs = [EdgeClosedTab]()
    private weak var undoToast: BrowserMobileToast?
    /// The switcher's cards move to their new places while its tabs change.
    private var movesSwitcherCards = false
    /// The last picture of a tab that was switched to while its page still
    /// loads, so a cold tab does not flash blank.
    private var loadingCover: (view: UIView, tabID: String)?
    private var translationService: AnyObject?
    /// The translation filling in a tab, if one is.
    private var translationRun: (id: UUID, tabID: String)?

    /// What of the window the app switcher must not show.
    var privacyContent: BrowserMobilePrivacyCover.Content {
        let tabs = workspace.tabs
        let isPrivate = { (id: String?) in tabs.contains { $0.id == id && $0.isPrivate } }
        if isPrivate(workspace.selectedTabID) || mode == .search && searchPanel.isIncognito { return .privateTabs }
        if switcher != nil, tabs.contains(where: \.isPrivate) { return .privateTabs }
        if let swipe, isPrivate(swipe.fromID) || isPrivate(swipe.toID) { return .privateTabs }
        return tabs.contains(where: \.isPrivate) ? .privateCards : .regular
    }

    @available(iOS 18,*) private var translator: BrowserMobilePageTranslator {
        if let existing = translationService as? BrowserMobilePageTranslator { return existing }
        let service = BrowserMobilePageTranslator()
        translationService = service
        return service
    }

    private var thumbnailWidth: CGFloat { (view.bounds.width * 0.66).rounded() }
    private var safeBottom: CGFloat { view.safeAreaInsets.bottom }
    private var expandedBarHeight: CGFloat {
        bar.style.isFloating
            ? BrowserMobileFloatingBarLayout.height(safeBottom: safeBottom)
            : BrowserMobilePhoneBarView.height(safeBottom: safeBottom, collapsed: false)
    }

    /// What scrolling down leaves of the bar: the home indicator's strip, or nothing by the person's choice.
    private var collapsedBarHeight: CGFloat {
        BrowserMobileTabLayout.hidesBar()
            ? 0
            : bar.style == .address
                ? BrowserMobileFloatingBarLayout.collapsedHeight(safeBottom: safeBottom)
                : BrowserMobilePhoneBarView.height(safeBottom: safeBottom, collapsed: true)
    }

    /// The bar keeps its full height; collapsed, it slides down until only
    /// `collapsedBarHeight` shows, so its material never resizes.
    private var barFrame: CGRect {
        // The floating bar stays, and its glass shrinks in place around the address.
        let drop = bar.style == .address ? 0 : (expandedBarHeight - collapsedBarHeight) * barHidden
        return CGRect(
            x: 0, y: view.bounds.height - expandedBarHeight + drop + barEntryDrop,
            width: view.bounds.width, height: expandedBarHeight,
        )
    }

    /// The bar as it stands on the screen: what a panel grows out of and goes back into.
    private var restingBarFrame: CGRect {
        bar.style.isFloating ? bar.panelFrame.offsetBy(dx: 0, dy: expandedBarFrame.minY) : expandedBarFrame
    }

    private var restingSurfaceRadius: CGFloat {
        bar.style.isFloating ? BrowserMobileFloatingBarLayout.side / 2 : 0
    }

    /// Where the bar begins now, with its glass shrunk or slid down.
    private var barTop: CGFloat {
        bar.style == .address
            ? barFrame.minY + (expandedBarHeight - collapsedBarHeight) * barHidden
            : barFrame.minY
    }

    /// The side insets the bar's controls keep clear of. A status corner
    /// block (iPhone Duo) makes the safe area's inset on its side, but it ends
    /// above the bar, so the controls there stay at the screen's edge.
    private var barSideInsets: (left: CGFloat, right: CGFloat) {
        let safe = view.safeAreaInsets
        guard let corner = statusCorner, corner.maxY < expandedBarFrame.minY else { return (safe.left, safe.right) }
        return (
            corner.minX <= 1 ? 0 : safe.left,
            corner.maxX >= view.bounds.width - 1 ? 0 : safe.right,
        )
    }

    private var expandedBarFrame: CGRect {
        CGRect(
            x: 0, y: view.bounds.height - expandedBarHeight, width: view.bounds.width, height: expandedBarHeight,
        )
    }

    private var shareURL: URL? {
        workspace.selectedTab.flatMap(Self.webAddress)
    }

    /// The open page's site, for Site Settings.
    private var siteHost: String? {
        shareURL.flatMap { BrowserMobileFavicons.host(forPage: $0.absoluteString) }
    }

    /// Where the search panel ends: the keyboard's top, the screen's bottom once the keyboard
    /// was pulled down, or where the keyboard will come up while it is on its way.
    private var searchKeyboardTop: CGFloat {
        keyboardTop ?? (isSearchKeyboardDismissed ? view.bounds.height : view.bounds.height * 0.655)
    }

    /// The page menu's height: its rows and the home indicator's strip, up
    /// to the top of the safe area. In a taller menu the rows scroll.
    private var pageMenuHeight: CGFloat {
        min(
            pagePanel.contentHeight(width: view.bounds.width) + safeBottom,
            view.bounds.height - view.safeAreaInsets.top,
        )
    }

    /// Where cards flying between the switcher and the tab stack come out
    /// over the page's card: the bar's top, or higher where the stack's
    /// cards reach above it, so they land whole.
    private var stackFlightLine: CGFloat {
        let width = view.bounds.width
        let tops = (0..<Self.hiddenStackSlot).map { slot in
            let pose = stackPose(slot: slot, width: width)
            let box = CGRect(origin: .zero, size: pose.size).applying(pose.transform)
            return pose.center.y - box.height / 2
        }
        return min(bar.frame.minY, tops.min() ?? bar.frame.minY)
    }

    private var usesTabGrid: Bool {
        BrowserMobileTabLayout.current() == .grid
    }

    private var fullWidth: Bool { BrowserMobileTabLayout.isFullWidth }

    private var pageSafeArea: UIEdgeInsets { fullWidth ? .zero : view.safeAreaInsets }

    private var usesInnerDisplay: Bool {
        BrowserMobileTabLayout.isDuo && min(view.bounds.width, view.bounds.height) >= 600
    }

    private var switcherInsets: UIEdgeInsets {
        var insets = view.safeAreaInsets
        if usesInnerDisplay {
            insets.left = 0
            insets.right = 0
        }
        return insets
    }

    // MARK: Theme, icons, tab stack

    /// Over the switcher the bar stays dark, search opened over it included.
    private var isOverSwitcher: Bool { mode == .switcher || (mode == .search && searchOverSwitcher) }

    private var isPanelUp: Bool { surface != nil && closingPanel == nil }

    init(workspace: BrowserMobileWorkspace, contentView: UIView) {
        self.workspace = workspace
        self.contentView = contentView
        self.shownOpenedLinkCount = workspace.openedLinkCount
        super.init(nibName: nil, bundle: nil)
        workspace.onChange = { [weak self] in self?.render() }
        workspace.onPageOpensTab = { [weak self] in self?.flyPageIntoStack() }
        workspace.onTabOpensInBackground = { [weak self] in self?.bar.tabStack.fanOutBack() }
        workspace.onExtensionSettings = { [weak self] id in self?.showExtensionSettings(id: id) }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    isolated deinit { confirmingDownloads?.questions.remove(ObjectIdentifier(self)) }

    override func viewDidLoad() {
        super.viewDidLoad()
        NotificationCenter.default.addObserver(
            self, selector: #selector(languageChanged), name: BrowserAppLanguage.didChange, object: nil,
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(tabLayoutChanged),
            name: BrowserMobileTabLayout.didChange,
            object: UserDefaults.standard,
        )
        let pinch = UIPinchGestureRecognizer(target: self, action: #selector(tabPinched(_:)))
        pinch.delegate = self
        pinch.cancelsTouchesInView = false
        view.addGestureRecognizer(pinch)
        workspace.onPinchTaken = { [weak self, weak pinch] in
            // The page said so after the pinch had begun: the page goes back to its place.
            guard let self, let pinch, case .page = tabPinch?.origin else { return }
            pinch.isEnabled = false
            pinch.isEnabled = true
        }
        if #available(iOS 18,*) { translator.install(in: self) }
        if #available(iOS 17,*) {
            registerForTraitChanges([UITraitUserInterfaceStyle.self]) { (self: Self, _) in
                self.matchSearchToSystem()
                if self.contentView.isHidden { self.setBackdropDark(self.traitCollection.userInterfaceStyle == .dark) }
                // iOS turns a window in the background light and dark for its app switcher pictures; pages
                // follow only a change seen in front, or the one found when the window comes back.
                if self.view.window?.windowScene?.activationState != .background {
                    BrowserSiteDarkMode.shared.appearanceChanged()
                }
            }
        }
        updateElementFullscreen()
        if #available(iOS 17,*) {
            registerForTraitChanges([UITraitHorizontalSizeClass.self]) { (self: Self, _) in
                self.updateElementFullscreen()
            }
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(updateElementFullscreen),
            name: BrowserMobileSystemPlayerSetting.didChangeNotification, object: nil,
        )
        // Shows around the page while it is a card above the search panel.
        view.backgroundColor = Self.darkBase
        pageContainer.backgroundColor = .systemBackground
        pageContainer.layer.cornerCurve = .continuous
        pageContainer.clipsToBounds = true
        pageCardMask.backgroundColor = .black
        pageCardMask.layer.cornerCurve = .continuous
        appBackdrop.isHidden = true
        // A finger across the empty backdrop turns the mark.
        appBackdrop.isUserInteractionEnabled = true
        appBackdrop.addGestureRecognizer(homeLogo.backdropPan)
        view.addSubview(appBackdrop)
        homeLogo.isHidden = true
        view.addSubview(homeLogo)
        view.addSubview(pageContainer)
        pageContainer.addSubview(contentView)
        pageFloor.isUserInteractionEnabled = false
        pageFloor.isHidden = true
        pageContainer.addSubview(pageFloor)
        pageContainer.addSubview(statusBand)
        for band in sideBands {
            band.isUserInteractionEnabled = false
            band.isHidden = true
            pageContainer.addSubview(band)
        }
        pageDim.backgroundColor = .black
        pageDim.alpha = 0
        pageDim.isUserInteractionEnabled = false
        pageContainer.addSubview(pageDim)
        configureEmptyState()
        // Under the bar, so a closed toast slides down behind it.
        downloadToasts.onOpen = { [weak self] id in self?.openDownload(id) }
        downloadToasts.onClose = { [weak self] id in self?.closeDownloadToast(id) }
        view.addSubview(downloadToasts)
        view.addSubview(bar.edgeBlur)
        view.addSubview(bar)
        bar.style = .current()
        bar.addressButton.addAction(UIAction { [weak self] _ in
            guard let self, mode == .browsing else { return }
            openSearch(text: Self.editableAddress(workspace.selectedTab), replacesPage: true)
        }, for: .touchUpInside)
        bar.addressButton.menuProvider = { [weak self] in self?.addressMenu() }
        bar.reloadButton.addAction(UIAction { [weak self] _ in self?.workspace.reloadOrStop() }, for: .touchUpInside)
        bar.tabStack.addAction(UIAction { [weak self] _ in self?.openSwitcher() }, for: .touchUpInside)
        // Holding the tab stack opens the Spaces sheet.
        let holdStack = UILongPressGestureRecognizer(target: self, action: #selector(stackHeld(_:)))
        holdStack.minimumPressDuration = 0.5
        bar.tabStack.addGestureRecognizer(holdStack)
        bar.plusButton.addAction(
            UIAction { [weak self] _ in self?.openSearch(text: "", replacesPage: false) },
            for: .touchUpInside,
        )
        // Holding New Tab opens search listening for speech.
        let holdPlus = UILongPressGestureRecognizer(target: self, action: #selector(plusHeld(_:)))
        holdPlus.minimumPressDuration = 0.5
        bar.plusButton.addGestureRecognizer(holdPlus)
        bar.moreButton.addAction(UIAction { [weak self] _ in self?.openPageMenu() }, for: .touchUpInside)
        // Holding the page menu button shares the page.
        let holdMore = UILongPressGestureRecognizer(target: self, action: #selector(moreHeld(_:)))
        holdMore.minimumPressDuration = 0.5
        bar.moreButton.addGestureRecognizer(holdMore)
        bar.onTouch = { [weak self] in self?.letGoOfClosingPanel() }
        bar.spacesButton.addAction(UIAction { [weak self] _ in self?.showSpaces() }, for: .touchUpInside)
        bar.settingsButton.addAction(UIAction { [weak self] _ in self?.showSettings() }, for: .touchUpInside)
        bar.expandRecognizer.addTarget(self, action: #selector(expandBar))
        configureBarSwipe()
        NotificationCenter.default.addObserver(
            self, selector: #selector(iconsChanged), name: BrowserMobileFavicons.didChange, object: nil,
        )
        NotificationCenter.default.addObserver(
            self, selector: #selector(thumbnailsChanged), name: BrowserMobileTabThumbnails.didChange, object: nil,
        )
        keyboardTracker.isUserInteractionEnabled = false
        keyboardTracker.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(keyboardTracker)
        NSLayoutConstraint.activate([
            keyboardTracker.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            keyboardTracker.trailingAnchor.constraint(equalTo: view.trailingAnchor),
            keyboardTracker.topAnchor.constraint(equalTo: view.keyboardLayoutGuide.topAnchor),
            keyboardTracker.bottomAnchor.constraint(equalTo: view.bottomAnchor),
        ])
        keyboardTracker.onResize = { [weak self] in self?.followKeyboardLayout() }
        for name in [
            UIResponder.keyboardWillShowNotification,
            UIResponder.keyboardWillHideNotification,
            UIResponder.keyboardWillChangeFrameNotification,
        ] {
            NotificationCenter.default.addObserver(
                self, selector: #selector(keyboardChanged(_:)), name: name, object: nil,
            )
        }
        for name in [UIScene.willDeactivateNotification, UIScene.didDisconnectNotification] {
            NotificationCenter.default.addObserver(
                self, selector: #selector(sceneBecameInactive(_:)), name: name, object: nil,
            )
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(sceneBecameActive(_:)), name: UIScene.didActivateNotification, object: nil,
        )
        NotificationCenter.default.addObserver(
            self, selector: #selector(sceneEnteredBackground(_:)), name: UIScene.didEnterBackgroundNotification,
            object: nil,
        )
        render()
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        becomeFirstResponder()
        setNeedsStatusBarAppearanceUpdate()
        updateObscuredInsets()
        render()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        appBackdrop.frame = view.bounds
        let logoSize = homeLogo.intrinsicContentSize
        homeLogo.bounds = CGRect(origin: .zero, size: logoSize)
        homeLogo.center = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
        updateStatusCorner()
        bar.sideInsets = barSideInsets
        // Under an open panel too: the panel goes back into the bar as it stands now.
        layoutBar()
        if laidOutSize != view.bounds.size {
            laidOutSize = view.bounds.size
            layoutOpenPanel()
            backdropRetries = 0
            sampleBackdrop()
        }
        layoutPage()
        if let switcher {
            let resized = switcher.bounds.size != view.bounds.size
            if resized { switcher.frame = view.bounds }
            // A fold can deliver the new safe area after the bounds have
            // changed. Keep the camera strip while the status column hides.
            var insets = switcherInsets
            if !resized, !usesInnerDisplay {
                insets.left = max(insets.left, switcher.pageInsets.left)
                insets.right = max(insets.right, switcher.pageInsets.right)
                insets.top = max(insets.top, switcher.pageInsets.top)
            }
            switcher.pageInsets = insets
        }
    }

    override func viewWillTransition(to size: CGSize, with coordinator: any UIViewControllerTransitionCoordinator) {
        super.viewWillTransition(to: size, with: coordinator)
        if #available(iOS 27.1, *) {
            setNeedsUpdateOfVerticalBarConfiguration()
        }
        // Folding or turning moves the status corner, and the system reports
        // its new block only after the size changes; look again once it settles.
        coordinator.animate(alongsideTransition: nil) { [weak self] _ in
            self?.refreshStatusCorner()
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { self?.refreshStatusCorner() }
        }
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        updateObscuredInsets()
    }

    @available(iOS, deprecated: 17.0)
    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if #available(iOS 17, *) { return }
        if isViewLoaded {
            updateElementFullscreen()
            matchSearchToSystem()
            if contentView.isHidden { setBackdropDark(traitCollection.userInterfaceStyle == .dark) }
            if view.window?.windowScene?
                .activationState != .background { BrowserSiteDarkMode.shared.appearanceChanged() }
        }
    }

    /// The address as the page menu shows it outside editing: the site's host
    /// without `www.`, or the whole address for pages without a web host.
    static func displayAddress(_ urlString: String?) -> String {
        guard let urlString, urlString != "about:blank" else { return "" }
        if BrowserMobileChatThread.id(in: urlString) != nil { return BrowserMobileAISearch.openArcChat.title }
        if let name = BrowserMobileOpenedFiles.name(of: urlString) { return name }
        guard let components = URLComponents(string: urlString),
              let scheme = components.scheme?.lowercased(), ["http", "https"].contains(scheme),
              var host = components.host, !host.isEmpty
        else { return urlString }
        if host.lowercased().hasPrefix("www.") { host.removeFirst(4) }
        return host
    }

    static func nextZoom(from zoom: CGFloat, larger: Bool) -> CGFloat {
        larger
            ? zoomSteps.first { $0 > zoom + 0.001 } ?? zoomSteps[zoomSteps.count - 1]
            : zoomSteps.last { $0 < zoom - 0.001 } ?? zoomSteps[0]
    }

    /// The tab's own pin, which only sorts this device's tabs, then the Spaces. A page in a Space already leaves it;
    /// a Space with folders opens them under itself, and one without pins at once.
    static func pinMenu(
        isTabPinned: Bool, isInSpace: Bool,
        spaces: [BrowserSpaceSessionSnapshot], folders: [BrowserPinnedTabFolderSessionSnapshot],
        choose: @escaping (PinChoice) -> Void,
    ) -> UIMenu {
        let tab = UIAction(
            title: isTabPinned ? String(mobile: "Unpin Tab") : String(mobile: "Pin Tab"),
            image: UIImage(systemName: isTabPinned ? "pin.slash" : "pin"),
        ) { _ in choose(.tab(isPinned: !isTabPinned)) }
        let tabSection = UIMenu(options: .displayInline, children: [tab])
        if isInSpace || spaces.isEmpty {
            let space = UIAction(
                title: isInSpace ? String(mobile: "Unpin from Space") : String(mobile: "Pin to Space"),
                image: UIImage(systemName: isInSpace ? "square.stack.fill" : "square.stack"),
            ) { _ in choose(isInSpace ? .leaveSpace : .offerSpaces) }
            return UIMenu(children: [tabSection, UIMenu(options: .displayInline, children: [space])])
        }
        let destinations = spaces.map { space -> UIMenuElement in
            let image = UIImage(systemName: space.systemImageName)
            let own = folders.filter { $0.spaceID == space.id }
            guard !own.isEmpty else {
                return UIAction(title: space.title, image: image) { _ in choose(.space(space.id, folder: nil)) }
            }
            return UIMenu(title: space.title, image: image, children: [
                UIAction(title: String(mobile: "Pin to Space"), image: UIImage(systemName: "pin")) { _ in
                    choose(.space(space.id, folder: nil))
                },
                UIMenu(options: .displayInline, children: own.map { folder in
                    UIAction(
                        title: own.path(to: folder), image: UIImage(systemName: folder.systemImageName ?? "folder"),
                    ) { _ in choose(.space(space.id, folder: folder.id)) }
                }),
            ])
        }
        return UIMenu(children: [
            tabSection,
            UIMenu(title: String(mobile: "Pin to Space:"), options: .displayInline, children: destinations),
        ])
    }

    /// Whether the bar over the page is dark. The section under it decides, not a photo that happens to lie there, as
    /// the page's script tells it. Until it does, the last picture of a page that just showed goes before its
    /// background.
    static func isBarDark(_ state: BrowserMobilePageState, picture: @autoclosure () -> Bool? = nil) -> Bool? {
        func isDark(_ color: UIColor?) -> Bool? {
            color.flatMap(BrowserMobileBackdrop.luminance(of:)).map(BrowserMobileBackdrop.isDark)
        }
        return isDark(state.edgeColor ?? state.bottomColor) ?? picture() ?? isDark(state.backgroundColor)
    }

    private static func webAddress(_ tab: BrowserMobileTab) -> URL? {
        guard let url = URL(string: tab.urlString), ["http", "https"].contains(url.scheme?.lowercased() ?? "")
        else { return nil }
        return url
    }

    /// The address search opens with, to edit; a blank page and a file have none.
    private static func editableAddress(_ tab: BrowserMobileTab?) -> String {
        guard let tab, tab.urlString != "about:blank", tab.fileName == nil else { return "" }
        return tab.urlString
    }

    private static func hidesStatusCorner(_ mode: Mode) -> Bool {
        mode == .search || mode == .switcher
    }

    func render() {
        guard isViewLoaded else { return }
        endUndo()
        updateDownloadToasts()
        let tab = workspace.selectedTab
        if renderedTabID == tab?.id, let id = tab?.id, observedScrollView !== workspace.scrollView(tabID: id) {
            observeScrolling()
        }
        if renderedTabID != tab?.id {
            if let previous = renderedTabID, mode == .browsing {
                capturePageIfFullScreen(previous)
            }
            renderedTabID = tab?.id
            settlingTab = tab.map { ($0.id, CACurrentMediaTime() + Self.backdropSettleDelay) }
            observeScrolling()
            removeLoadingCover()
            setBarCollapsed(false, animated: false)
            closeTip()
        }
        if let tab, loadingCover?.tabID == tab.id, !tab.state.isLoading {
            removeLoadingCover()
        }
        if let tab, wasLoading[tab.id] == true, !tab.state.isLoading {
            // A page that finished loading is worth a fresh picture.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
                guard let self, workspace.selectedTabID == tab.id, mode == .browsing else { return }
                thumbnails.capture(tab.id, workspace: workspace, width: thumbnailWidth)
            }
            pageFinishedLoading(tab)
        }
        if let tab { wasLoading[tab.id] = tab.state.isLoading }
        bar.loadingLine.update(
            pageID: tab?.id, isLoading: tab?.state.isLoading == true, progress: tab?.state.progress ?? 0,
        )
        if let tab, tab.state.isLoading, let settling = settlingTab, settling.id == tab.id {
            settlingTab?.until = max(settling.until, CACurrentMediaTime() + Self.backdropSettleDelay)
        }
        sampleBackdrop()
        let ordered = workspace.switcherTabs
        updateTabStack(ordered)
        bar.updateAddress(
            Self.displayAddress(tab?.urlString), isInsecure: tab?.state.url?.scheme?.lowercased() == "http",
            isLoading: tab?.state.isLoading == true,
        )
        // Search on its way into the bar turns into the address it opened, and not the one before.
        if surface != nil, mode == .browsing, bar.showsAddress, searchPanel.collapsedTitle != nil {
            searchPanel.collapsedTitle = Self.displayAddress(tab?.urlString)
            searchPanel.isCollapsedTitleInsecure = bar.addressButton.isInsecure
        }
        bar.insecureBadge.isHidden = tab?.state.url?.scheme?.lowercased() != "http"
        favicons.requestIcons(for: ordered, in: workspace)
        updateEmptyState()
        displayChat(for: tab)
        updateStatusBand()
        updateBarHidden()
        if mode == .pageMenu { updatePagePanel() }
        if mode == .search { searchPanel.candidates = searchCandidates() }
        if mode == .switcher, !isAnimatingSwitcher { refreshSwitcherEntries() }
        presentedTabs?.render()
        javaScriptDialogPresenter.update(workspace.javaScriptDialog)
        httpAuthenticationPresenter.update(workspace.httpAuthentication)
        // A link from another app shows its page, not search, the switcher or a panel.
        if shownOpenedLinkCount != workspace.openedLinkCount {
            shownOpenedLinkCount = workspace.openedLinkCount
            didAutoOpenSearch = true
            showOpenedLink()
        }
        if shownFileFailureCount != workspace.openedFileFailureCount {
            shownFileFailureCount = workspace.openedFileFailureCount
            showToast(String(mobile: "This file can’t be opened."))
        }
        performPendingAppLink()
        // A launch opens search over the last tab too, unless Settings turn that off.
        if !didAutoOpenSearch, workspace.isReady, !workspace.isOpeningLink, mode == .browsing, view.window != nil,
           tab?.isBlank ?? true || BrowserMobileAutoOpenKeyboardSetting.isOn()
        {
            didAutoOpenSearch = true
            let openedLinkCount = workspace.openedLinkCount
            DispatchQueue.main.async { [weak self] in
                // A link that launched the app may open right after the tabs restore.
                guard let self, mode == .browsing, presentedViewController == nil,
                      workspace.openedLinkCount == openedLinkCount
                else { return }
                openSearch(text: "", replacesPage: false)
            }
        }
    }

    /// The Home Screen widget's search, voice search or new tab.
    func open(_ link: BrowserMobileAppLink) {
        pendingAppLink = link
        didAutoOpenSearch = true
        performPendingAppLink()
    }

    @objc private func languageChanged() {
        bar.refreshLanguage()
        loadError.refreshLanguage()
        // Settings opens over the switcher or the home screen. Only replace
        // inactive panels, never the page container or a live text field.
        if mode == .pageMenu {
            // Settings may stand over the menu.
            closePanel { [weak self] in self?.pagePanel = BrowserMobilePagePanel() }
        } else {
            pagePanel = BrowserMobilePagePanel()
        }
        if mode != .search { searchPanel = BrowserMobileSearchPanel() }
        render()
    }

    /// A site's own player may fill the screen in a wide window, unless
    /// Settings keeps videos in the system player.
    @objc private func updateElementFullscreen() {
        workspace.setAllowsElementFullscreen(BrowserMobileSystemPlayerSetting.allowsSitePlayer(
            horizontalSizeClass: traitCollection.horizontalSizeClass,
        ))
    }

    private func refreshStatusCorner() {
        if #available(iOS 27.1, *) {
            setNeedsUpdateOfVerticalBarConfiguration()
        }
        updateStatusCorner()
        view.setNeedsLayout()
    }

    /// The page ends where the bar begins, following it as it slides down
    /// into its strip and back up, so a site's fixed footer rides along with
    /// it; the page's small and large viewport units are the expanded and the
    /// collapsed bar. Beside a status corner block (iPhone Duo) the page keeps
    /// the system's side inset, which WebKit fills with the page's background.
    private func updateObscuredInsets() {
        let safe = pageSafeArea
        let collapsed = collapsedBarHeight
        let bottom = (expandedBarHeight - (expandedBarHeight - collapsed) * barHidden).rounded()
        let insets = UIEdgeInsets(top: safe.top, left: safe.left, bottom: bottom, right: safe.right)
        let viewport = (
            minimum: UIEdgeInsets(top: safe.top, left: safe.left, bottom: collapsed, right: safe.right),
            maximum: UIEdgeInsets(top: safe.top, left: safe.left, bottom: expandedBarHeight, right: safe.right),
        )
        if viewport.minimum != appliedViewportInsets?.minimum || viewport.maximum != appliedViewportInsets?.maximum {
            appliedViewportInsets = viewport
            workspace.setViewportInsets(minimum: viewport.minimum, maximum: viewport.maximum)
        }
        guard insets != appliedObscuredInsets else { return }
        appliedObscuredInsets = insets
        layoutPageFloor()
        workspace.setObscuredInsets(insets)
    }

    /// The block the system keeps for the camera and the status bar in a
    /// corner of the screen (iPhone Duo), in this view's coordinates. It
    /// grows with what the status bar shows, a Live Activity for one.
    private func updateStatusCorner() {
        var corner: CGRect?
        if #available(iOS 27.1, *) {
            let size = view.bounds.size
            corner = view.reservedRegions(kind: .occlusion).map(\.frame).first { frame in
                frame.minY <= 1 && (frame.minX <= 1 || frame.maxX >= size.width - 1)
                    && frame.width < size.width / 2 && frame.height < size.height / 2
            }
        }
        // The regions are briefly empty while the device folds or rotates,
        // and the block shrinks to the camera while search hides the status
        // bar; the last block stays until the next one is reported.
        guard let corner, corner != statusCorner else { return }
        statusCorner = corner
        setNeedsStatusBarAppearanceUpdate()
    }

    private func layoutPage() {
        if pageContainer.transform.isIdentity {
            pageContainer.frame = view.bounds
        } else if pageContainer.bounds.size != view.bounds.size {
            // The search card scales a screen-sized page; any other size is mid-animation.
            return
        }
        // WebKit leaves the status area clear at rest and scrolls content behind it.
        let safe = pageSafeArea
        contentView.frame = pageContainer.bounds
        statusBand.frame = CGRect(x: 0, y: 0, width: view.bounds.width, height: safe.top)
        layoutPageFloor()
        updateStatusScroll()
        sideBands[0].frame = CGRect(x: 0, y: 0, width: safe.left, height: pageContainer.bounds.height)
        sideBands[1].frame = CGRect(
            x: pageContainer.bounds.width - safe.right, y: 0, width: safe.right, height: pageContainer.bounds.height,
        )
        pageDim.frame = pageContainer.bounds
        layoutChat()
        emptyState.frame = pageContainer.bounds.inset(by: UIEdgeInsets(
            top: view.safeAreaInsets.top, left: 24, bottom: expandedBarHeight, right: 24,
        ))
        loadError.frame = pageContainer.bounds
        loadError.contentInsets = UIEdgeInsets(
            top: view.safeAreaInsets.top, left: view.safeAreaInsets.left,
            bottom: expandedBarHeight, right: view.safeAreaInsets.right,
        )
    }

    private func layoutPageFloor() {
        let height = appliedObscuredInsets?.bottom ?? 0
        let size = pageContainer.bounds.size
        pageFloor.frame = CGRect(x: 0, y: size.height - height, width: size.width, height: height)
    }

    /// Find on Page takes the bar's place, and a page's keyboard the floating one's: it would stand over the keys.
    private func updateBarHidden() {
        bar.isHidden = mode == .browsing
            && (workspace.isFindInPageVisible || bar.style.isFloating && keyboardTop != nil)
    }

    /// What holding the address offers.
    private func addressMenu() -> UIMenu? {
        guard mode == .browsing else { return nil }
        return UIMenu(children: [
            UIAction(title: String(mobile: "New Tab"), image: UIImage(systemName: "plus")) { [weak self] _ in
                self?.openSearch(text: "", replacesPage: false)
            },
            UIAction(
                title: String(mobile: "Copy Link"), image: UIImage(systemName: "link"),
                attributes: shareURL == nil ? .disabled : [],
            ) { [weak self] _ in self?.copyLink() },
            UIAction(
                title: String(mobile: "Share"), image: UIImage(systemName: "square.and.arrow.up"),
                attributes: workspace.selectedTab.flatMap(sharedItems) == nil ? .disabled : [],
            ) { [weak self] _ in
                guard let self else { return }
                sharePage(from: bar.glass.address)
            },
        ])
    }

    private func layoutBar() {
        bar.safeBottom = safeBottom
        bar.vanishes = BrowserMobileTabLayout.hidesBar()
        bar.frame = barFrame
        bar.placeEdgeLine()
        bar.layoutEdgeBlur()
        layoutDownloadToasts()
        layoutTip()
    }

    /// The toasts sit 20 points above the bar's top edge and ride it, down to the home indicator.
    private func layoutDownloadToasts() {
        let width = min(view.bounds.width - 40, BrowserMobileDownloadToasts.maxWidth)
        let height = downloadToasts.contentHeight
        downloadToasts.bounds = CGRect(x: 0, y: 0, width: width, height: height)
        downloadToasts.center = CGPoint(
            x: view.bounds.midX,
            y: min(barTop, view.bounds.height - safeBottom) - 20 - height / 2,
        )
    }

    /// Folding, unfolding or turning with a panel up: the panel and the
    /// page's search card take the new size.
    private func layoutOpenPanel() {
        guard let surface else { return }
        let size = view.bounds.size
        if let tint = surfaceTint {
            // The blur covers the screen's longer side too.
            let height = max(size.width, size.height) + 100
            tint.frame.origin.y += tint.frame.height - height
            tint.frame.size.height = height
            if bar.style.isFloating {
                tint.frame.origin.x = -size.width
                tint.frame.size.width = size.width * 3
            }
            if let glass = panelGlass(of: surface), !glass.isLiquid { glass.frame = tint.frame }
        }
        placeSurfaceGhosts()
        guard surfacePan.map({ $0.state != .began && $0.state != .changed }) ?? true else { return }
        switch mode {
        case .search:
            dropTurnedMenu()
            layoutSearchPanel(keyboardTop: searchKeyboardTop)
            applyPageCard(searchCardFrame())
        case .pageMenu:
            let height = pageMenuHeight
            pagePanel.bottomInset = safeBottom
            surface.frame = CGRect(x: 0, y: size.height - height, width: size.width, height: height)
            pagePanel.frame.size = CGSize(width: size.width, height: height)
        case .browsing, .switcher:
            // On its way back into the bar, which has moved.
            let resting = restingBarFrame
            matchSearchFieldToBar()
            surface.frame = resting
            for content in [pagePanel, searchPanel] as [UIView] where content.superview === surface {
                content.frame.origin.x = -resting.minX
                content.frame.size.width = size.width
            }
        }
    }

    /// Turns the bar dark over a page whose background is dark. Before the
    /// page reports its background, a picture of the page under the bar
    /// decides.
    private func sampleBackdrop() {
        guard !isOverSwitcher else { return }
        guard let tab = workspace.selectedTab, !contentView.isHidden else {
            // The bar sits over the home backdrop or the empty state, not a page.
            setBackdropDark(
                showsHome || workspace.selectedTab?.chatID != nil || traitCollection
                    .userInterfaceStyle == .dark,
            )
            return
        }
        if tab.state.edgeColor ?? tab.state.bottomColor != nil, let dark = Self.isBarDark(tab.state) {
            thumbnails.keepBarTone(dark, for: tab.id, persist: !tab.isPrivate)
        }
        if let settling = settlingTab, settling.id == tab.id {
            let wait = settling.until - CACurrentMediaTime()
            if wait > 0, let dark = Self.isBarDark(tab.state, picture: pictureBarDark(tab.id)) {
                setBackdropDark(dark)
                if !isSettledSampleScheduled {
                    isSettledSampleScheduled = true
                    DispatchQueue.main.asyncAfter(deadline: .now() + wait + 0.02) { [weak self] in
                        self?.isSettledSampleScheduled = false
                        self?.sampleBackdrop()
                    }
                }
                return
            }
            if wait <= 0 { settlingTab = nil }
        }
        if let dark = Self.isBarDark(tab.state) {
            setBackdropDark(dark)
            return
        }
        guard !isBackdropSampleScheduled else { return }
        isBackdropSampleScheduled = true
        oncePageRests(for: 0.15) { [weak self] in
            guard let self else { return }
            isBackdropSampleScheduled = false
            // Under a panel the bar keeps its look: what is there then is not what the panel goes back into.
            guard mode == .browsing, surface == nil, let id = workspace.selectedTabID, !contentView.isHidden,
                  workspace.selectedTab.flatMap({ Self.isBarDark($0.state) }) == nil
            else { return }
            let height = expandedBarHeight
            let rect = bar.style.isFloating
                ? bar.glass.address.frame.offsetBy(dx: 0, dy: bar.frame.minY)
                : CGRect(x: 0, y: view.bounds.height - height, width: view.bounds.width, height: height)
            workspace.snapshot(tabID: id, rect: rect, width: 32) { [weak self] image in
                guard let self, mode == .browsing, surface == nil, workspace.selectedTabID == id,
                      let image = image?.cgImage else { return }
                guard let luminance = BrowserMobileBackdrop.luminance(of: image) else {
                    // The page has not drawn itself at its new size yet.
                    if backdropRetries < 3 {
                        backdropRetries += 1
                        sampleBackdrop()
                    }
                    return
                }
                backdropRetries = 0
                setBackdropDark(BrowserMobileBackdrop.isDark(luminance: luminance))
            }
        }
    }

    private func updateStatusBand() {
        let state = workspace.selectedTab?.state
        statusBand.isHidden = contentView.isHidden
        statusBand.isPinned = state?.topColor != nil
        pageFloor.isHidden = contentView.isHidden || state?.edgeColor == nil
        pageFloor.backgroundColor = state?.edgeColor
        updateStatusScroll()
        let sideColor = state?.backgroundColor ?? state?.themeColor
        for band in sideBands {
            band.isHidden = contentView.isHidden || sideColor == nil
            band.backgroundColor = sideColor
        }
        let dark: Bool
        if let id = workspace.selectedTabID, isCoveredByPicture(id), let pictureDark = isPictureTopDark(id) {
            // A page still loading under its picture reports WebKit's empty
            // background, black in dark mode; the picture is what shows.
            dark = pictureDark
        } else if let color = state?.statusColor {
            statusBand.setColor(color)
            dark = BrowserMobileBackdrop.luminance(of: color).map(BrowserMobileBackdrop.isDark) ?? false
        } else {
            // Before the page reports its colors, the top of its last picture
            // stands in, or the bar's reading of it, rather than the last page's.
            dark = workspace.selectedTabID.flatMap(isPictureTopDark) ?? bar.isDark
        }
        guard dark != isStatusBandDark else { return }
        isStatusBandDark = dark
        setNeedsStatusBarAppearanceUpdate()
    }

    /// Whether a tab's last picture stands in for its page, which may not
    /// have drawn yet: while a swipe lands on it, or as its loading cover.
    private func isCoveredByPicture(_ tabID: String) -> Bool {
        loadingCover?.tabID == tabID || swipe.map { $0.isSettling && $0.toID == tabID } == true
    }

    /// Whether the top of the page in a tab's last picture, just below the
    /// status bar, is dark; the picture leaves the status bar's place empty.
    private func isPictureTopDark(_ tabID: String) -> Bool? {
        guard let image = thumbnails.image(for: tabID), let cgImage = image.cgImage, cgImage.height > 0 else {
            return nil
        }
        if let cached = pictureTopDarkness, cached.image === image { return cached.dark }
        let pixelsPerPoint = CGFloat(cgImage.width) / max(view.bounds.width, 1)
        let top = view.safeAreaInsets.top * pixelsPerPoint
        guard top + 16 * pixelsPerPoint <= CGFloat(cgImage.height), let strip = cgImage.cropping(to: CGRect(
            x: 0, y: top, width: CGFloat(cgImage.width), height: 16 * pixelsPerPoint,
        )), let luminance = BrowserMobileBackdrop.luminance(of: strip) else { return nil }
        let dark = BrowserMobileBackdrop.isDark(luminance: luminance)
        pictureTopDarkness = (image, dark)
        return dark
    }

    /// Turns the bar to match a tab's background, or its last picture, before
    /// its page shows, so the color changes along with a switch instead of
    /// after it.
    private func matchBackdrop(toPictureOf tabID: String) {
        let state = workspace.tabs.first { $0.id == tabID }?.state ?? BrowserMobilePageState()
        let dark = isCoveredByPicture(tabID)
            ? Self.isBarDark(state, picture: pictureBarDark(tabID))
            : Self.isBarDark(state) ?? pictureBarDark(tabID)
        if let dark { setBackdropDark(dark) }
    }

    /// Whether the bar was dark over a tab's page, else whether the page's last picture is dark there.
    private func pictureBarDark(_ tabID: String) -> Bool? {
        if let dark = thumbnails.wasBarDark(tabID) { return dark }
        guard let image = thumbnails.image(for: tabID)?.cgImage, image.height > 0 else { return nil }
        let screenHeight = view.bounds.height * CGFloat(image.width) / view.bounds.width
        let barHeight = expandedBarHeight * CGFloat(image.width) / view.bounds.width
        let bottom = min(CGFloat(image.height), screenHeight)
        guard let strip = image.cropping(to: CGRect(
            x: 0, y: max(0, bottom - barHeight), width: CGFloat(image.width), height: barHeight,
        )), let luminance = BrowserMobileBackdrop.luminance(of: strip) else { return nil }
        return BrowserMobileBackdrop.isDark(luminance: luminance)
    }

    /// How much the dark panel looks like the bar: 1 is the bar's own
    /// material, 0 the panel's glass. `interactive` holds a share between
    /// them as a finger moves the panel.
    private func setSurfaceTint(_ share: CGFloat, interactive: Bool = false) {
        surfaceTint?.setGlassShare(1 - share, interactive: interactive)
        if !interactive { matchPanelGlass() }
        guard bar.style.isFloating, !bar.glass.isLiquid, let surface else { return }
        // The plain piece's own edge, gone as it turns into the panel.
        surface.layer.borderWidth = 1 / 3
        surface.layer.borderColor = UIColor(white: 0.5, alpha: 0.3 * share).cgColor
    }

    /// The bar may have changed under the panel, as when the switcher it was
    /// over went away.
    private func matchSurfaceTintToBar() {
        guard let tint = surfaceTint else { return }
        tint.overrideUserInterfaceStyle = bar.isDark ? .dark : .light
        guard bar.style.isFloating, let surface else {
            tint.showsMaterial = bar.background.showsMaterial
            tint.isSolid = bar.background.isSolid
            return
        }
        // On the bar's glass it is only the panel's own blur; without Liquid Glass it is the bar's piece itself.
        tint.showsMaterial = panelGlass(of: surface) == nil
    }

    /// `blendsColors`: the controls' colors change in place instead of the
    /// bar crossfading from a picture of itself, which would keep the tab
    /// stack's pictures and dim the New Tab capsule on the way.
    private func setBackdropDark(_ dark: Bool, blendsColors: Bool = false) {
        guard bar.isDark != dark else { return }
        let apply = {
            self.bar.isDark = dark
            if self.surfaceGlass != nil { self.surface?.overrideUserInterfaceStyle = dark ? .dark : .light }
        }
        // Glass turns by itself; crossfading it from a picture would flash.
        if blendsColors || bar.style.isFloating {
            UIView.animate(withDuration: 0.25, delay: 0, options: [.allowUserInteraction], animations: apply)
        } else {
            UIView.transition(
                with: bar, duration: 0.25, options: [.transitionCrossDissolve, .allowUserInteraction],
                animations: apply,
            )
        }
        let state = workspace.selectedTab?.state
        if state?.statusColor == nil { updateStatusBand() }
    }

    private func updateTabStack(_ tabs: [BrowserMobileTab]? = nil) {
        let entries = tabs ?? workspace.switcherTabs
        let ordered = entries.filter { $0.id != workspace.selectedTabID }
        let front = ordered.last
        let back = ordered.dropLast().last
        let width = max(view.bounds.width, 1)
        bar.tabStack.sideCrop = (pageSafeArea.left / width, pageSafeArea.right / width)
        bar.tabStack.topCrop = pageSafeArea.top / width
        let picture = { (tab: BrowserMobileTab?) -> UIImage? in
            guard let tab, !(self.hidesPrivateCards && tab.isPrivate) else { return nil }
            return self.thumbnails.image(for: tab.id)
        }
        bar.tabStack.setImages(front: picture(front), back: picture(back))
        bar.tabStack.accessibilityValue = String(entries.count)
    }

    @objc private func iconsChanged() {
        switcher?.reloadIcons()
        searchPanel.reloadIcons()
    }

    @objc private func thumbnailsChanged(_ notification: Notification) {
        updateTabStack()
        if let id = notification.userInfo?["tabID"] as? String, let switcher, !isAnimatingSwitcher,
           switcher.card(for: id)?.livePicture == nil
        {
            switcher.setPicture(thumbnails.image(for: id), for: id)
        }
    }

    // MARK: Empty and error states

    private func configureEmptyState() {
        emptyState.axis = .vertical
        emptyState.alignment = .center
        emptyState.distribution = .equalCentering
        emptyState.spacing = 12
        emptyTitle.font = .preferredFont(forTextStyle: .title2)
        emptyTitle.adjustsFontForContentSizeCategory = true
        emptyTitle.numberOfLines = 0
        emptyTitle.textAlignment = .center
        emptyMessage.font = .preferredFont(forTextStyle: .body)
        emptyMessage.adjustsFontForContentSizeCategory = true
        emptyMessage.textColor = .secondaryLabel
        emptyMessage.numberOfLines = 0
        emptyMessage.textAlignment = .center
        var configuration = UIButton.Configuration.tinted()
        configuration.cornerStyle = .capsule
        emptyAction.configuration = configuration
        emptyAction.addAction(UIAction { [weak self] _ in
            guard let self else { return }
            if workspace.sessionError != nil {
                Task { await self.workspace.retryPersistence() }
            } else if workspace.selectedTab?.state.error != nil {
                workspace.reloadOrStop()
            } else {
                openSearch(text: "", replacesPage: false)
            }
        }, for: .touchUpInside)
        let inner = UIStackView(arrangedSubviews: [emptyTitle, emptyMessage, emptyAction])
        inner.axis = .vertical
        inner.alignment = .center
        inner.spacing = 12
        emptyState.addArrangedSubview(UIView())
        emptyState.addArrangedSubview(inner)
        emptyState.addArrangedSubview(UIView())
        pageContainer.addSubview(emptyState)
        loadError.isHidden = true
        pageContainer.insertSubview(loadError, belowSubview: pageDim)
    }

    private func showRestoreNotice() {
        showsRestoreNotice = true
        updateEmptyState()
    }

    private func updateEmptyState() {
        let tab = workspace.selectedTab
        let error = workspace.sessionError ?? tab?.state.error ?? workspace.navigationError
        let isBlank = tab?.isBlank ?? true
        let home = workspace.isReady && error == nil && isBlank
        emptyState.isHidden = home || workspace.isReady && error == nil && !isBlank
        contentView.isHidden = !workspace.isReady || tab?.state.error != nil || isBlank || tab?.chatID != nil
        setShowsHome(home)
        let pageError = workspace.isReady && workspace.sessionError == nil ? tab?.state.error : nil
        loadError.isHidden = pageError == nil
        loadError.setMessage(pageError, details: tab?.state.errorDetails)
        setNeedsStatusBarAppearanceUpdate()
        if contentView.isHidden {
            // The bar sits over this view, not the page it last matched.
            setBackdropDark(home || tab?.chatID != nil || traitCollection.userInterfaceStyle == .dark)
        }
        if !workspace.isReady {
            if !showsRestoreNotice, workspace.sessionError == nil {
                emptyState.isHidden = true
                if restoreNoticeTimer == nil {
                    restoreNoticeTimer = Timer.scheduledTimer(withTimeInterval: 1, repeats: false) { [weak self] _ in
                        MainActor.assumeIsolated { self?.showRestoreNotice() }
                    }
                }
            }
            emptyTitle.text = String(mobile: "Opening your tabs")
            emptyMessage.text = workspace.sessionError ?? String(mobile: "Restoring this window’s session…")
            emptyAction.isHidden = workspace.sessionError == nil
            emptyAction.setTitle(String(mobile: "Retry"), for: .normal)
        } else if let error {
            emptyTitle.text = workspace.sessionError == nil
                ? String(mobile: "Page could not load")
                : String(mobile: "Changes could not be saved")
            emptyMessage.text = error
            emptyAction.isHidden = false
            emptyAction.setTitle(
                workspace.sessionError == nil
                    ? String(mobile: "Try Again")
                    : String(mobile: "Retry"),
                for: .normal,
            )
            // A page's own error shows in the load error view.
            emptyState.isHidden = pageError != nil
        } else {
            emptyTitle.text = String(mobile: "Where next?")
            emptyMessage.text = String(mobile: "Search the web or enter an address.")
            emptyAction.isHidden = false
            emptyAction.setTitle(String(mobile: "Search or Enter Address"), for: .normal)
        }
    }

    /// With no page open the backdrop fills the screen, as it does behind
    /// the switcher, and the bar offers Spaces and Settings.
    private func setShowsHome(_ home: Bool) {
        // The switcher may close onto the home after its last tab closed.
        if mode == .browsing, bar.showsSwitcherControls != home {
            bar.setShowsSwitcherControls(home, showsMaterial: true)
            setBarCollapsed(false, animated: false)
        }
        guard home != showsHome else { return }
        showsHome = home
        pageContainer.isHidden = home
        appBackdrop.isHidden = !home
        homeLogo.isHidden = !home
        setNeedsStatusBarAppearanceUpdate()
    }

    // MARK: Bar collapse

    private func updateStatusScroll() {
        let offset = observedScrollView.map { $0.contentOffset.y + $0.adjustedContentInset.top } ?? 0
        statusBand.setScrollDistance(offset)
        guard statusBand.pageUnderClock, !contentView.isHidden else {
            scrolledStatusDark = nil
            return
        }
        // Coalesce scroll events. Read a small strip of page pixels, never the
        // overlaid clock or blur. A page can be much darker than its theme color.
        guard mode == .browsing, !isStatusSampleScheduled else { return }
        isStatusSampleScheduled = true
        oncePageRests(for: 0.12) { [weak self] in
            guard let self else { return }
            isStatusSampleScheduled = false
            guard statusBand.pageUnderClock, mode == .browsing, let id = workspace.selectedTabID,
                  let scroll = observedScrollView, !isCoveredByPicture(id) else { return }
            workspace.snapshot(tabID: id, rect: statusBand.bounds, width: 32) { [weak self, weak scroll] image in
                guard let self, let scroll, observedScrollView === scroll, workspace.selectedTabID == id,
                      statusBand.pageUnderClock, let image = image?.cgImage else { return }
                scrolledStatusDark = BrowserMobileBackdrop.isDarkUnderStatusIcons(image)
            }
        }
    }

    /// Runs `sample` once the page has stood still for `interval`. Reading the page's pixels holds the main thread for
    /// up to a frame at 120 Hz, which shows as a stutter even in a slow scroll.
    private func oncePageRests(for interval: TimeInterval, _ sample: @escaping @MainActor () -> Void) {
        let start = observedScrollView?.contentOffset.y
        DispatchQueue.main.asyncAfter(deadline: .now() + interval) { [weak self] in
            guard let self else { return }
            let scroll = observedScrollView
            // A finger that holds the page still is about to move it again.
            if scroll?.isTracking == true || scroll?.isDecelerating == true
                || BrowserMobileBackdrop.isMoving(from: start, to: scroll?.contentOffset.y)
            {
                oncePageRests(for: interval, sample)
            } else {
                sample()
            }
        }
    }

    private func observeScrolling() {
        scrollObservation = nil
        scrolledStatusDark = nil
        observedScrollView?.panGestureRecognizer.removeTarget(self, action: #selector(pagePanned(_:)))
        observedScrollView = nil
        guard let id = workspace.selectedTabID, let scrollView = workspace.scrollView(tabID: id) else {
            // The page's view may appear after the selection; look again shortly.
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.3) { [weak self] in
                guard let self, scrollObservation == nil, workspace.selectedTabID != nil,
                      workspace.selectedTabID.flatMap({ self.workspace.scrollView(tabID: $0) }) != nil
                else { return }
                observeScrolling()
            }
            return
        }
        barScrolling.reset(offset: scrollView.contentOffset.y + scrollView.adjustedContentInset.top)
        observedScrollView = scrollView
        updateStatusScroll()
        scrollView.panGestureRecognizer.addTarget(self, action: #selector(pagePanned(_:)))
        scrollObservation = scrollView.observe(\.contentOffset, options: [.new]) { [weak self] scrollView, _ in
            MainActor.assumeIsolated { self?.scrolled(scrollView) }
        }
    }

    private func scrolled(_ scrollView: UIScrollView) {
        let y = scrollView.contentOffset.y + scrollView.adjustedContentInset.top
        // Taken before the bar moves: moving it sets the page's obscured
        // insets, and WebKit reports the same offset again from inside that.
        let delta = barScrolling.offsetChanged(to: y)
        updateStatusScroll()
        sampleBackdrop()
        guard mode == .browsing, barScrolling.carriesBar(
            isTracking: scrollView.isTracking, isDecelerating: scrollView.isDecelerating,
        ) else { return }
        guard BrowserMobileSiteSettings.collapsesBar(onPage: workspace.selectedTab?.urlString) else {
            setBarCollapsed(false, animated: true)
            return
        }
        if y <= 0 {
            setBarCollapsed(false, animated: true)
            return
        }
        // The bar rides the scrolling point for point.
        let movement = barScrolling.barMovement(forPageDelta: delta)
        if movement != 0 {
            let travel = max(expandedBarHeight - collapsedBarHeight, bar.style == .address ? 64 : 1)
            setBarHidden(barHidden + movement / max(travel, 1))
        }
        scheduleBarSnap(scrollView)
    }

    /// The bar's share of the way down, as the page's scrolling moves it.
    private func setBarHidden(_ hidden: CGFloat) {
        let hidden = min(max(hidden, 0), 1)
        guard hidden != barHidden, surface == nil else { return }
        barSnap?.cancel()
        barHidden = hidden
        bar.setCollapseProgress(hidden)
        layoutBar()
        updateObscuredInsets()
    }

    /// A finger let go of a page held still still owes the bar its snap.
    @objc private func pagePanned(_ pan: UIPanGestureRecognizer) {
        guard pan.state == .ended || pan.state == .cancelled, let scrollView = observedScrollView else { return }
        // Let go without a flick, it snaps at once; a flick waits for the
        // page to stop.
        DispatchQueue.main.async { [weak self] in
            guard let self, mode == .browsing, !scrollView.isDecelerating, barHidden > 0, barHidden < 1 else {
                self?.scheduleBarSnap(scrollView)
                return
            }
            settleBar(over: scrollView)
        }
    }

    /// Let go with the bar part of the way down, it goes down or comes back up.
    private func scheduleBarSnap(_ scrollView: UIScrollView) {
        barSnap?.cancel()
        let snap = DispatchWorkItem { [weak self, weak scrollView] in
            guard let self, let scrollView, !scrollView.isTracking, !scrollView.isDecelerating,
                  barHidden > 0, barHidden < 1 else { return }
            settleBar(over: scrollView)
        }
        barSnap = snap
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.1, execute: snap)
    }

    /// A part-hidden bar let go springs to its place (critically damped, 0.18 s).
    private func settleBar(over scrollView: UIScrollView) {
        guard surface == nil else { return }
        let pageEnd = scrollView.contentSize.height + scrollView.adjustedContentInset.bottom - scrollView.bounds.height
        let rest = BrowserMobileBarScrolling.rest(
            hidden: barHidden,
            barLeft: (expandedBarHeight - collapsedBarHeight) * (1 - barHidden),
            pageLeft: pageEnd - scrollView.contentOffset.y,
        )
        barHidden = rest
        updateObscuredInsets()
        UIView.browserSpring(springDuration: 0.18, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .beginFromCurrentState, .allowUserInteraction,
        ]) {
            self.bar.setCollapseProgress(rest)
            self.layoutBar()
        }
    }

    private func setBarCollapsed(_ collapsed: Bool, animated: Bool) {
        let target: CGFloat = collapsed ? 1 : 0
        guard barHidden != target, surface == nil else { return }
        barSnap?.cancel()
        barHidden = target
        updateObscuredInsets()
        guard animated, view.window != nil else {
            bar.setCollapseProgress(target)
            layoutBar()
            return
        }
        // Both ways take a few frames; the controls fade a little faster
        // collapsing and a little slower expanding than the bar moves.
        UIView.animate(withDuration: collapsed ? 0.05 : 0.12, delay: 0, options: [
            .beginFromCurrentState, .allowUserInteraction,
        ]) {
            self.bar.setCollapseProgress(target)
        }
        UIView.animate(withDuration: collapsed ? 0.06 : 0.09, delay: 0, options: [
            .beginFromCurrentState, .allowUserInteraction, .curveEaseOut,
        ]) {
            self.layoutBar()
        }
    }

    @objc private func expandBar(_: UITapGestureRecognizer) {
        guard bar.isCollapsed else { return }
        barScrolling.letGo()
        setBarCollapsed(false, animated: true)
    }

    // MARK: Morphing panels

    private func openPagePanel(height: CGFloat) {
        guard let surface = makeSurface(height: height, dark: false, content: pagePanel) else { return }
        addSurfacePan(to: surface)
        UIView.performWithoutAnimation {
            pagePanel.takeCapsule(from: bar)
        }
        let target = CGRect(x: 0, y: view.bounds.height - height, width: view.bounds.width, height: height)
        let rise = UIViewPropertyAnimator(duration: 0.42, timingParameters: Self.pageMenuRise)
        rise.addAnimations {
            self.pagePanel.setAddressExpanded(true)
            BrowserMobileToast.rise(in: self.view, barTop: target.minY)
            surface.frame = target
            self.pagePanel.frame.origin.x = 0
            self.round(surface, 36)
        }
        rise.addCompletion { [weak self] _ in self?.squareLowerCorners(of: surface) }
        rise.isUserInteractionEnabled = true
        rise.startAnimation()
    }

    /// Puts a surface over the bar with the bar's frame and color, holding
    /// `content` laid out at `height`.
    /// `followsFinger`: the panel comes up under a finger, which fades the
    /// tab stack and the page menu button as it goes.
    private func makeSurface(
        height: CGFloat, dark: Bool, content: UIView, followsFinger: Bool = false,
    ) -> UIView? {
        guard surface == nil else { return nil }
        setBarCollapsed(false, animated: false)
        layoutBar()
        let catcher = UIControl(frame: view.bounds)
        catcher.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        catcher.accessibilityIdentifier = "browser.dismissPanel"
        catcher.accessibilityLabel = String(mobile: "Close")
        catcher.addAction(UIAction { [weak self] _ in self?.closePanel() }, for: .touchUpInside)
        view.insertSubview(catcher, belowSubview: bar)
        dismissCatcher = catcher
        if !dark {
            // The page dims under the page menu, status bar included.
            catcher.backgroundColor = .black
            catcher.alpha = 0
            UIView.animate(withDuration: 0.25, delay: 0, options: [.allowUserInteraction]) {
                catcher.alpha = 0.2
            }
        }
        // The material keeps one size, anchored to the bottom, and the
        // surface only uncovers more of it: a blur that is resized while it
        // moves lags behind its frame and shows a square of the page.
        let floats = bar.style.isFloating
        let resting = floats ? restingBarFrame : bar.frame
        let surface = BrowserMobilePanelSurface(frame: resting)
        var ownGlass: BrowserMobilePanelGlass?
        // The bar's own piece, grown. A plain blur of a light or dark panel is the material's alone.
        if floats, bar.glass.isLiquid || dark {
            let glass = BrowserMobilePanelGlass(isLiquid: bar.glass.isLiquid)
            glass.frame = surface.bounds
            glass.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            glass.overrideUserInterfaceStyle = bar.isDark ? .dark : .light
            surface.addSubview(glass)
            ownGlass = glass
        }
        let materialHeight = max(view.bounds.width, view.bounds.height) + 100
        let materialFrame = CGRect(
            x: 0, y: surface.bounds.height - materialHeight, width: surface.bounds.width, height: materialHeight,
        )
        if dark {
            // Starts as the bar it grows from and turns into the panel's glass.
            let tint = BrowserMobileBarMaterial()
            tint.frame = materialFrame
            tint.autoresizingMask = [.flexibleWidth, .flexibleTopMargin]
            if floats {
                // Out of the floating bar the surface widens too: the blur keeps its width as it does its height.
                tint.frame = CGRect(
                    x: -view.bounds.width, y: materialFrame.minY, width: view.bounds.width * 3, height: materialHeight,
                )
                tint.autoresizingMask = [.flexibleRightMargin, .flexibleTopMargin]
            }
            if let ownGlass, !ownGlass.isLiquid {
                ownGlass.frame = tint.frame
                ownGlass.autoresizingMask = tint.autoresizingMask
            }
            surface.addSubview(tint)
            surfaceTint = tint
            matchSurfaceTintToBar()
            if ownGlass != nil { tint.showsMaterial = false }
            setSurfaceTint(1)
        } else if let ownGlass {
            ownGlass.overrideUserInterfaceStyle = .unspecified
            surface.overrideUserInterfaceStyle = bar.isDark ? .dark : .light
            surfaceGlass = ownGlass
        } else {
            let glass = BrowserMobileBarMaterial()
            glass.frame = materialFrame
            glass.autoresizingMask = [.flexibleWidth, .flexibleTopMargin]
            // The menu over it takes the bar's light or dark look too.
            surface.overrideUserInterfaceStyle = bar.isDark ? .dark : .light
            surface.addSubview(glass)
            surfaceGlass = glass
        }
        surface.layer.cornerCurve = .continuous
        // Out of a floating bar all four corners are round; the lower two end under the screen's own.
        if !floats { surface.layer.maskedCorners = [.layerMinXMinYCorner, .layerMaxXMinYCorner] }
        round(surface, restingSurfaceRadius)
        surface.clipsToBounds = true
        // Laid out over the whole width from the start, so only the surface around it grows.
        content.frame = CGRect(x: -resting.minX, y: 0, width: view.bounds.width, height: height)
        content.autoresizingMask = floats ? [] : [.flexibleWidth]
        content.alpha = 1
        surface.addSubview(content)
        addSurfaceGhosts(to: surface)
        view.insertSubview(surface, aboveSubview: bar)
        if let leaving = leavingSurface, leaving.superview != nil, !followsFinger {
            // Out of the panel that was still closing, and not out of the bar.
            let shown = leaving.layer.presentation() ?? leaving.layer
            UIView.performWithoutAnimation {
                surface.frame = shown.frame
                content.frame.origin.x = -shown.frame.minX
                round(surface, shown.cornerRadius)
                leaving.removeFromSuperview()
                surface.layoutIfNeeded()
            }
        }
        leavingSurface = nil
        self.surface = surface
        bar.hideControls(duration: 0.1, followsFinger: followsFinger)
        if !followsFinger {
            let ghosts = surfaceGhosts
            UIView.animate(
                withDuration: 0.12,
                delay: 0,
                options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseOut],
            ) {
                ghosts.forEach { $0.alpha = 0 }
            }
        }
        return surface
    }

    /// The tab stack and the page menu button ride the docked bar's panel by its top edge and fade; they come back the
    /// same way when it closes.
    private func addSurfaceGhosts(to surface: UIView) {
        guard !bar.style.isFloating else { return }
        for control in bar.sideControls {
            // The pressed button opening the panel would be copied dimmed.
            control.isHighlighted = false
            guard let ghost = control.snapshotView(afterScreenUpdates: true) else { continue }
            ghost.isUserInteractionEnabled = false
            surface.addSubview(ghost)
            surfaceGhosts.append(ghost)
            ghostedControls.append(control)
        }
        placeSurfaceGhosts()
    }

    private func placeSurfaceGhosts() {
        guard !surfaceGhosts.isEmpty else { return }
        bar.layoutIfNeeded()
        for (ghost, control) in zip(surfaceGhosts, ghostedControls) { ghost.frame = control.frame }
    }

    private func dropSurfaceGhosts() {
        surfaceGhosts.forEach { $0.removeFromSuperview() }
        surfaceGhosts = []
        ghostedControls = []
    }

    /// An open panel ends at the screen's edge: round lower corners would show the page in them where the screen's
    /// own are smaller.
    private func squareLowerCorners(of surface: UIView) {
        guard self.surface === surface, mode == .search || mode == .pageMenu else { return }
        surface.layer.maskedCorners = [.layerMinXMinYCorner, .layerMaxXMinYCorner]
        panelGlass(of: surface)?.round(top: surface.layer.cornerRadius, bottom: 0)
    }

    /// The floating bar's glass under a panel grown out of it.
    private func panelGlass(of surface: UIView) -> BrowserMobilePanelGlass? {
        surface.subviews.first as? BrowserMobilePanelGlass
    }

    private func round(_ surface: UIView, _ radius: CGFloat) {
        surface.layer.cornerRadius = radius
        panelGlass(of: surface)?.round(top: radius, bottom: radius)
    }

    /// Shrinks the open panel back into the bar. A panel let go by a finger
    /// passes `velocity`, the finger's downward speed: it takes longer the
    /// farther it has to go and starts at the finger's speed.
    private func closePanel(velocity: CGFloat? = nil, completion: (() -> Void)? = nil) {
        guard let surface else {
            completion?()
            return
        }
        // Already on its way down.
        guard closingPanel == nil else {
            completion?()
            return
        }
        let closingMode = mode
        if closingMode == .search { dropTurnedMenu() }
        mode = closingMode == .search && searchOverSwitcher ? .switcher : .browsing
        searchOverSwitcher = false
        searchKeepsPage = false
        if closingMode == .pageMenu { pageMenuClosed() }
        if closingMode == .search {
            searchPanel.stopDictation()
            keepTypedSearchText()
            searchPanel.field.resignFirstResponder()
            // The page's address leaves the field at once, which goes into
            // the bar showing its placeholder.
            if searchReplacesPage { searchPanel.field.replaceText("") }
        }
        if let catcher = dismissCatcher {
            catcher.isUserInteractionEnabled = false
            UIView.animate(withDuration: 0.25, delay: 0, options: [.allowUserInteraction, .beginFromCurrentState]) {
                catcher.alpha = 0
            } completion: { _ in
                catcher.removeFromSuperview()
            }
        }
        dismissCatcher = nil
        surfacePan = nil
        bar.endPull()
        let ghosts = surfaceGhosts
        if bar.style.isFloating {
            surface.layer.maskedCorners = [
                .layerMinXMinYCorner, .layerMaxXMinYCorner, .layerMinXMaxYCorner, .layerMaxXMaxYCorner,
            ]
        }
        matchSurfaceTintToBar()
        let plusShift = searchPanel.collapsedPlusShift
        matchSearchFieldToBar()
        // A swipe has taken the plus to the middle: it comes back at its own place, and does not cross the name.
        let isPlusNew = searchPanel.returnPlus() || plusShift != searchPanel.collapsedPlusShift
        if isPlusNew { UIView.performWithoutAnimation { searchPanel.layoutIfNeeded() } }
        let resting = restingBarFrame
        let distance = max(resting.minY - surface.frame.minY, 1)
        // Let go slowly, the panel takes longer the farther it has to go;
        // flicked, it goes quicker the faster the finger was, down to 0.24 s
        // (most of the way in about 0.15 s) for 2500 points a second.
        let slowDuration = min(max(0.22 + Double(distance) / 1200, 0.3), 0.6)
        let flick = min(max((Double(velocity ?? 0) - 500) / 2000, 0), 1)
        let isPageMenu = closingMode == .pageMenu
        // Search let go by a finger folds into the bar at once and rides
        // down with the keyboard.
        let isFingerSearchClose = closingMode == .search && velocity != nil
        let duration = isFingerSearchClose
            ? 0.26
            : velocity.map { _ in slowDuration - (slowDuration - 0.24) * flick } ?? 0.3
        // A critically damped spring started faster than its own pace
        // overshoots, so a hard flick is capped there.
        let springVelocity = min(max(velocity ?? 0, 0) / distance, CGFloat(2 * Double.pi / duration))
        if bar.style.isFloating {
            // The bar's name and buttons come back on the panel's glass, not under it.
            view.insertSubview(surface, belowSubview: bar)
            let glyph = isPageMenu ? pagePanel.collapsedGlyph : searchPanel.collapsedGlyph
            // Where it shows now: the panel may still be on its way up.
            let root = view.layer.presentation() ?? view.layer
            let middle =
                if isPlusNew, let field = glyph.superview?.layer {
                    (field.presentation() ?? field).convert(glyph.center, to: root)
                } else {
                    (glyph.layer.presentation() ?? glyph.layer).convert(
                        CGPoint(x: glyph.bounds.midX, y: glyph.bounds.midY), to: root,
                    )
                }
            bar.ride(
                from: CGPoint(x: middle.x - bar.frame.minX, y: middle.y - bar.frame.minY),
                spread: isPageMenu ? nil : searchPanel.collapsedSpread,
            )
        }
        let floats = bar.style.isFloating
        let returnPage = {
            self.pageContainer.transform = .identity
            self.pageContainer.frame = self.view.bounds
            self.pageContainer.layer.cornerRadius = 0
            self.pageCardMask.frame = self.pageContainer.bounds
            self.pageCardMask.layer.cornerRadius = 0
            self.pageDim.alpha = 0
        }
        let shrink = {
            surface.frame = resting
            self.bar.land()
            self.round(surface, self.restingSurfaceRadius)
            if self.bar.style.isFloating {
                (isPageMenu ? self.pagePanel : self.searchPanel as UIView).frame.origin.x = -resting.minX
            }
            if !floats { self.setSurfaceTint(1) }
            if isPageMenu {
                self.pagePanel.setAddressExpanded(false)
            } else if closingMode == .search {
                self.searchPanel.setFieldExpanded(false)
                if !floats { returnPage() }
            }
        }
        closingPanel = (surface, isPageMenu, completion)
        (surface as? BrowserMobilePanelSurface)?.bar = bar
        let finish = {
            guard self.closingPanel?.surface === surface else { return }
            self.closingPanel = nil
            if self.surface === surface {
                self.removeSurface(surface, isPageMenu: isPageMenu)
                self.applyBarStyle()
            }
            completion?()
        }
        // A panel a finger already brought all the way down has nowhere to go, and still waits for the bar to show.
        var pending = floats ? 2 : 1
        let arrive = {
            pending -= 1
            if pending == 0 { finish() }
        }
        if isPageMenu, velocity == nil {
            // Tapped away, the page menu falls as it rose.
            let fall = UIViewPropertyAnimator(duration: 0.5, timingParameters: Self.pageMenuFall)
            fall.addAnimations(shrink)
            fall.addCompletion { _ in arrive() }
            fall.isUserInteractionEnabled = true
            fall.startAnimation()
        } else {
            // Settles into the bar without dipping below its height.
            UIView.browserSpring(
                springDuration: duration, bounce: 0, initialSpringVelocity: springVelocity, delay: 0,
                options: [.allowUserInteraction, .beginFromCurrentState],
                animations: shrink,
            ) { _ in arrive() }
        }
        if floats {
            // The small glass hides neither the page's edges nor a dark panel's own color: both are gone before it
            // lands.
            if closingMode == .search {
                UIView.browserSpring(
                    springDuration: duration * 0.6, bounce: 0, initialSpringVelocity: 0, delay: 0,
                    options: [.allowUserInteraction, .beginFromCurrentState], animations: returnPage,
                )
            }
            UIView.animate(withDuration: duration * 0.5, delay: 0, options: [
                .allowUserInteraction, .beginFromCurrentState, .curveEaseOut,
            ]) {
                self.setSurfaceTint(1)
            }
            // The panel gives way to the glass over the last of its way.
            let start = (isPageMenu && velocity == nil ? 0.5 : duration) * 0.6
            UIView.animate(
                withDuration: 0.16,
                delay: start * 0.6,
                options: [.allowUserInteraction, .beginFromCurrentState],
            ) {
                self.bar.restoreSides()
            }
            // One glass all the way: the bar takes over from it once it has landed.
            let content = isPageMenu ? pagePanel : searchPanel as UIView
            UIView.animate(withDuration: 0.14, delay: start, options: [.allowUserInteraction, .beginFromCurrentState]) {
                self.bar.restoreSource()
                // The menu has New Tab's own plus, all it still shows, and gives it back as it lands.
                if !isPageMenu || self.bar.showsAddress { content.alpha = 0 }
            } completion: { [surfaceTint] _ in
                if self.panelGlass(of: surface)?.isLiquid == true {
                    // Only the glass is left: nothing cuts its edge and shadow off any more.
                    surfaceTint?.isHidden = true
                    surface.clipsToBounds = false
                }
                arrive()
            }
        }
        if isPageMenu || isFingerSearchClose {
            UIView.animate(withDuration: 0.12, delay: 0.03, options: [.allowUserInteraction, .beginFromCurrentState]) {
                ghosts.forEach { $0.alpha = 1 }
            }
        } else {
            UIView.animate(withDuration: 0.25, delay: 0.04, options: [.allowUserInteraction, .beginFromCurrentState]) {
                ghosts.forEach { $0.alpha = 1 }
            }
        }
        setNeedsStatusBarAppearanceUpdate()
    }

    /// A finger comes down on the bar, or something is asked for, while a panel still closes: the bar is whole at once,
    /// and the panel fades on its way, or hands its place to the next one (`makeSurface`).
    private func letGoOfClosingPanel() {
        guard let closing = closingPanel, surface === closing.surface else { return }
        closingPanel = nil
        let surface = closing.surface
        UIView.performWithoutAnimation {
            removeSurface(surface, isPageMenu: closing.isPageMenu, keepsView: true)
            applyBarStyle()
        }
        leavingSurface = surface
        surface.isUserInteractionEnabled = false
        UIView.animate(withDuration: 0.12, delay: 0, options: [.allowUserInteraction, .beginFromCurrentState]) {
            surface.alpha = 0
        } completion: { _ in
            surface.removeFromSuperview()
        }
        closing.completion?()
    }

    /// The panel is the bar again.
    private func removeSurface(_ surface: UIView, isPageMenu: Bool, keepsView: Bool = false) {
        if isPageMenu { pagePanel.returnCapsule() }
        bar.restoreControls()
        if !keepsView { surface.removeFromSuperview() }
        self.surface = nil
        hasLightBase = false
        dropSurfaceGhosts()
        surfaceTint = nil
        surfaceGlass = nil
        if pageContainer.transform.isIdentity { pageContainer.mask = nil }
        layoutPage()
        layoutBar()
        sampleBackdrop()
    }

    /// Takes the page menu away without a move, where a sheet covers it.
    private func dropPageMenu() {
        guard mode == .pageMenu, let surface else { return }
        mode = .browsing
        surfacePan = nil
        dismissCatcher?.removeFromSuperview()
        dismissCatcher = nil
        UIView.performWithoutAnimation { removeSurface(surface, isPageMenu: true) }
        pageMenuClosed()
        setNeedsStatusBarAppearanceUpdate()
    }

    /// The search field, closed, looks like what it grows out of: New Tab, or the floating bar's address.
    private func matchSearchFieldToBar() {
        searchPanel.collapsedCapsule = bar.style.isFloating ? bar.panelCapsule(width: view.bounds.width) : nil
        // New Tab beside the address lifts all their capsule, unless a pull has pushed the name out of it.
        searchPanel.collapsedTitle = bar.showsAddress && bar.pushedName == 0
            ? Self.displayAddress(workspace.selectedTab?.urlString)
            : nil
        searchPanel.collapsedPlusShift = bar.plusShift
        searchPanel.collapsedBeside = bar.besidePanel
        searchPanel.isCollapsedTitleInsecure = bar.addressButton.isInsecure
        searchPanel.collapsedStyle = bar.isDark ? .dark : .light
    }

    /// The bar's piece of glass under an open search has search's look, or a dark one would show gray through a light
    /// panel; closed, it is the bar's again.
    private func matchPanelGlass() {
        guard let surface, let tint = surfaceTint, let glass = panelGlass(of: surface) else { return }
        glass.overrideUserInterfaceStyle = tint.glassShare == 1 ? tint.panelStyle : bar.isDark ? .dark : .light
    }

    /// An open search is light or dark with the system, and what shows around the page's card with it. Over the
    /// switcher
    /// and the home there is no card.
    private func matchSearchToSystem() {
        guard mode == .search, let surface, let tint = surfaceTint else { return }
        let style: UIUserInterfaceStyle = traitCollection.userInterfaceStyle == .dark ? .dark : .light
        tint.panelStyle = style
        // Leans the glass toward its own look, so its text reads over a page of the other. Over the floating bar's
        // glass
        // more so.
        let shade: CGFloat = panelGlass(of: surface) == nil ? 0.1 : 0.22
        tint.shadeColor = (style == .dark ? Self.darkBase : .white).withAlphaComponent(shade)
        matchPanelGlass()
        searchPanel.panelStyle = style
        hasLightBase = style == .light && !searchOverSwitcher && !showsHome
    }

    /// The page menu's address row opens search in the menu's place: the
    /// menu's panel becomes the search panel and its address row the field,
    /// where the page's name finds its place in the whole address.
    private func turnPageMenuIntoSearch() {
        guard mode == .pageMenu, let menu = surface else { return }
        let text = Self.editableAddress(workspace.selectedTab)
        let row = pagePanel.addressRow
        let menuFrame = menu.layer.presentation()?.frame ?? menu.frame
        menu.layer.removeAllAnimations()
        menu.frame = menuFrame
        menu.isUserInteractionEnabled = false
        surfacePan = nil
        surface = nil
        dropSurfaceGhosts()
        surfaceGlass = nil
        // The menu's dimming stays over the page and goes with search.
        let catcher = dismissCatcher
        dismissCatcher = nil
        mode = .browsing
        pageMenuClosed()
        // The bar under the menu is copied into the search panel's ghosts,
        // which close search the usual way.
        UIView.performWithoutAnimation {
            bar.restoreControls()
        }
        guard beginSearch(text: text, replacesPage: true), let search = surface else {
            pagePanel.returnCapsule()
            menu.removeFromSuperview()
            catcher?.removeFromSuperview()
            return
        }
        searchKeepsPage = true
        setNeedsStatusBarAppearanceUpdate()
        if let catcher {
            dismissCatcher?.removeFromSuperview()
            dismissCatcher = catcher
        }
        // One glass all the way: search's stands in for the menu's, looking as it did, and the menu's rows go over it.
        UIView.performWithoutAnimation {
            for ghost in surfaceGhosts {
                ghost.layer.removeAllAnimations()
                ghost.alpha = 0
            }
            search.frame = menuFrame
            round(search, 36)
            searchPanel.frame.origin.x = 0
            if panelGlass(of: search) == nil { surfaceTint?.showsMaterial = true }
            if let row { searchPanel.start(as: row) }
            pagePanel.overrideUserInterfaceStyle = menu.overrideUserInterfaceStyle
            pagePanel.isUserInteractionEnabled = false
            pagePanel.autoresizingMask = []
            search.insertSubview(pagePanel, belowSubview: searchPanel)
            menu.removeFromSuperview()
            search.layoutIfNeeded()
        }
        finishOpeningSearch(from: row)
    }

    /// The menu that turned into search is gone from under it, and its row is the bar's again.
    private func dropTurnedMenu() {
        guard mode != .pageMenu, pagePanel.superview === searchPanel.superview,
              pagePanel.superview != nil else { return }
        pagePanel.returnCapsule()
        pagePanel.removeFromSuperview()
    }

    // MARK: Page menu

    private func openPageMenu() {
        letGoOfClosingPanel()
        finishSettlingSwipe()
        guard mode == .browsing, surface == nil, workspace.isReady else { return }
        workspace.dismissFindInPage()
        bar.panelSource = .address
        mode = .pageMenu
        pagePanel.onBack = { [weak self] in self?.workspace.goBack() }
        pagePanel.onForward = { [weak self] in self?.workspace.goForward() }
        pagePanel.onReload = { [weak self] in self?.workspace.reloadOrStop() }
        pagePanel.onCopy = { [weak self] in self?.copyLink() }
        pagePanel.onAddress = { [weak self] in self?.turnPageMenuIntoSearch() }
        pagePanel.onZoomOut = { [weak self] in self?.changeZoom(larger: false) }
        pagePanel.onZoomIn = { [weak self] in self?.changeZoom(larger: true) }
        pagePanel.onToggleDesktop = { [weak self] in
            guard let self else { return }
            workspace.prefersDesktopSite.toggle()
            closePanel()
        }
        pagePanel.onSummarize = { [weak self] in
            self?.closePanel { [weak self] in
                guard let self, let tab = workspace.selectedTab else { return }
                let summary = BrowserMobileSummaryViewController(tab: tab, source: pageContainer)
                present(summary, animated: false)
                workspace.pageText { [weak self, weak summary] text in
                    guard let summary else { return }
                    let current = self?.workspace.selectedTab
                    summary.show(current?.id == tab.id && current?.urlString == tab.urlString ? text : nil)
                }
            }
        }
        pagePanel.onTranslate = { [weak self] in
            if #available(iOS 18,*) { self?.closePanel { self?.toggleTranslation() } }
        }
        // Settings, Extensions and Downloads open over the menu, which is still there when they close.
        pagePanel.onAppSettings = { [weak self] in self?.showSettings() }
        pagePanel.onManageExtensions = { [weak self] in self?.showExtensionsOverPageMenu() }
        pagePanel.onDownloads = { [weak self] in self?.showDownloadsOverPageMenu() }
        pagePanel.onContentHeightChange = { [weak self] layout in self?.resizePagePanel(layout) }
        NotificationCenter.default
            .publisher(for: UserDefaults.didChangeNotification)
            .debounce(for: .milliseconds(100), scheduler: DispatchQueue.main)
            .sink { [weak self] _ in self?.updatePagePanel() }
            .store(in: &pageMenuObservations)
        if #available(iOS 18.4, *) {
            BrowserMobileExtensions.shared
                .changes
                .receive(on: DispatchQueue.main)
                .sink { [weak self] in self?.updatePagePanel() }
                .store(in: &pageMenuObservations)
        }
        pagePanel.bottomInset = safeBottom
        pagePanel.collapse()
        updatePagePanel()
        let height = pageMenuHeight
        openPagePanel(height: height)
        setNeedsStatusBarAppearanceUpdate()
    }

    private func updatePagePanel() {
        let tab = workspace.selectedTab
        let isWebPage = shareURL != nil
        let isFile = tab?.fileName != nil
        let document = workspace.profileDocument
        let isPinned = tab.map {
            workspace.isTabPinned(id: $0.id) || workspace.pinnedSpaceTabID(urlString: $0.urlString) != nil
        } == true
        var tiles = [BrowserMobilePagePanel.Tile]()
        tiles.append(.init(
            title: String(mobile: "Find on Page"), symbol: "doc.text.magnifyingglass",
            identifier: "browser.findInPage", isEnabled: isWebPage || isFile,
        ) { [weak self] in
            // The find bar comes up with the keyboard while the menu goes down.
            self?.closePanel()
            self?.findInPage()
        })
        // Reader Mode tries any page; one it cannot read stays as it is.
        let isReading = tab?.state.isReading == true
        tiles.append(.init(
            title: isReading
                ? String(mobile: "Hide Reader Mode")
                : String(mobile: "Reader Mode"),
            symbol: isReading ? "doc.plaintext.fill" : "doc.plaintext", identifier: "browser.readerModeTile",
            isEnabled: isWebPage,
        ) { [weak self] in
            guard let self else { return }
            workspace.isReading.toggle()
            closePanel()
        })
        tiles.append(.init(
            title: isPinned ? String(mobile: "Pinned") : String(mobile: "Pin"),
            symbol: isPinned ? "pin.fill" : "pin", identifier: "browser.pin",
            isEnabled: document?.canEdit == true && tab?.isPrivate == false && isWebPage,
            menu: pinMenu(),
        ) {})
        tiles.append(.init(
            title: String(mobile: "Share"), symbol: "square.and.arrow.up",
            identifier: "browser.share", isEnabled: isWebPage || isFile,
        ) { [weak self] in
            // The sheet grows out of the tile and folds back into it: the menu stays under it.
            guard let self else { return }
            sharePage(from: pagePanel.tile(identifier: "browser.share"))
        })
        let zoom = workspace.pageZoom
        let components = (tab?.urlString).flatMap { URLComponents(string: $0) }
        let port = components?.host == nil ? nil : components?.port
        pagePanel.update(
            host: Self.displayAddress(tab?.urlString) + (port.map { ":\($0)" } ?? ""),
            isWebHost: ["http", "https"].contains(components?.scheme?.lowercased()),
            isInsecure: components?.scheme?.lowercased() == "http",
            canGoBack: tab?.state.canGoBack == true, canGoForward: tab?.state.canGoForward == true,
            isLoading: tab?.state.isLoading == true, canCopy: isWebPage,
            canReload: tab != nil && tab?.chatID == nil && tab?.urlString != "about:blank",
            tiles: tiles,
            display: isWebPage || isFile
                ? .init(
                    zoomPercent: Int((zoom * 100).rounded()), canZoomOut: zoom > Self.zoomSteps[0] + 0.001,
                    canZoomIn: zoom < Self.zoomSteps[Self.zoomSteps.count - 1] - 0.001,
                    prefersDesktop: workspace.prefersDesktopSite,
                    isTranslated: tab?.state.isTranslated == true || (tab != nil && translationRun?.tabID == tab?.id),
                    canRequestSite: isWebPage,
                )
                : nil,
            siteSettings: siteHost.map { host in
                BrowserMobileSiteSettings.switches(host: host) { [weak self] in
                    self?.staleBlockingTabID = self?.workspace.selectedTabID
                }
            },
            extensions: extensionActions(),
        )
    }

    /// The page menu went: a page whose blocking changed loads again.
    private func pageMenuClosed() {
        pageMenuObservations = []
        guard let id = staleBlockingTabID else { return }
        staleBlockingTabID = nil
        if id == workspace.selectedTabID { workspace.reload() }
    }

    /// The extensions' buttons for the page. A popup opens over the page menu; an action without one works on the page,
    /// so the menu closes for it.
    private func extensionActions() -> [BrowserMobilePagePanel.ExtensionAction] {
        guard #available(iOS 18.4, *), let engine = workspace.extensionEngine else { return [] }
        let size = CGSize(width: 28, height: 28)
        return BrowserMobileExtensions.shared.actions(in: engine).map { record, action in
            .init(
                title: action.label.isEmpty ? record.name : action.label,
                image: action.icon(for: size) ?? UIImage(systemName: "puzzlepiece.extension"),
                badge: action.badgeText, identifier: "browser.extensionAction.\(record.id)",
                isEnabled: action.isEnabled,
            ) { [weak self] in
                let run = {
                    BrowserMobileExtensions.shared.performAction(id: record.id, in: engine, from: engine.hostView)
                }
                if action.presentsPopup { run() } else { self?.closePanel(completion: run) }
            }
        }
    }

    /// A card opened or closed: the panel grows or shrinks upward.
    private func resizePagePanel(_ layout: @escaping () -> Void) {
        guard mode == .pageMenu, let surface else {
            layout()
            return
        }
        let height = pageMenuHeight
        setNeedsStatusBarAppearanceUpdate()
        UIView.browserSpring(springDuration: 0.25, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction, .beginFromCurrentState,
        ]) {
            surface.frame = CGRect(
                x: 0, y: self.view.bounds.height - height, width: self.view.bounds.width, height: height,
            )
            self.pagePanel.frame.size.height = height
            layout()
        }
    }

    private func changeZoom(larger: Bool) {
        setZoom(Self.nextZoom(from: workspace.pageZoom, larger: larger))
    }

    private func setZoom(_ zoom: CGFloat) {
        workspace.pageZoom = zoom
        updatePagePanel()
    }

    private func copyLink() {
        guard let url = shareURL else { return }
        UIPasteboard.general.url = url
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        closePanel()
        showToast(String(mobile: "Copied URL"))
    }

    /// Pins the tab on this device, or the page to a Space or a folder of one. The mobile tab stays.
    private func pinMenu() -> UIMenu? {
        guard let document = workspace.profileDocument, let tab = workspace.selectedTab else { return nil }
        return Self.pinMenu(
            isTabPinned: workspace.isTabPinned(id: tab.id),
            isInSpace: workspace.pinnedSpaceTabID(urlString: tab.urlString) != nil,
            spaces: workspace.spaces, folders: document.snapshot.pinnedTabFolders ?? [],
        ) { [weak self] choice in
            guard let self else { return }
            switch choice {
            case .tab(let isPinned): workspace.setTabPinned(isPinned, id: tab.id)
            case .space(let id, let folder): workspace.pinTab(id: tab.id, spaceID: id, pinnedFolderID: folder)
            case .leaveSpace:
                if let pinned = workspace.pinnedSpaceTabID(urlString: tab.urlString) { document.removeTab(id: pinned) }
            case .offerSpaces:
                closePanel()
                return offerSpaces()
            }
            updatePagePanel()
        }
    }

    /// With no Space to pin to, says what brings one and offers to do it.
    private func offerSpaces() {
        let session = workspace.syncSession
        let offer = BrowserMobileSpaceOffer(
            isSignedIn: session?.account.isAuthenticated == true,
            isSyncing: session?.account.bindingState == .enabled,
        )
        showToast(offer.message, action: .init(title: offer.actionTitle) { [weak self] in
            guard let self else { return }
            switch offer {
            case .signIn: showAccount()
            case .enableSync:
                switch session?.account.bindingState {
                case .paused: session?.resumeSync()
                case .differentAccount: showAccount()
                default: session?.enableSync()
                }
            case .newSpace: promptForNewSpace()
            }
        })
    }

    private func showAccount() {
        guard presentedViewController == nil, let session = workspace.syncSession else { return }
        let navigation = BrowserMobileNavigationController(
            rootViewController: BrowserMobileAccountViewController(session: session),
        )
        navigation.overrideUserInterfaceStyle = .dark
        navigation.sheetPresentationController?.preferredCornerRadius = 36
        present(navigation, animated: true)
    }

    private func promptForNewSpace() {
        guard presentedViewController == nil else { return }
        let title = String(mobile: "New Space")
        let alert = UIAlertController(title: title, message: nil, preferredStyle: .alert)
        alert.addTextField { field in
            field.accessibilityLabel = title
            field.accessibilityIdentifier = "browser.prompt.name"
            field.autocapitalizationType = .sentences
        }
        alert.addAction(UIAlertAction(title: String(mobile: "Cancel"), style: .cancel))
        alert.addAction(UIAlertAction(title: String(mobile: "Save"), style: .default) { [weak self, weak alert] _ in
            let name = alert?.textFields?.first?.text?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            guard !name.isEmpty, let id = self?.workspace.profileDocument?.createSpace(title: name) else { return }
            self?.workspace.selectSpace(id: id)
        })
        present(alert, animated: true)
    }

    /// A message above the bar, or above the search panel when it is open.
    @discardableResult private func showToast(
        _ text: String, action: BrowserMobileToast.Action? = nil,
    ) -> BrowserMobileToast {
        let barTop = mode == .search
            ? searchPanelTop(keyboardTop: searchKeyboardTop)
            : view.bounds.height - expandedBarHeight
        return BrowserMobileToast.show(text, action: action, in: view, barTop: barTop)
    }

    /// The offer to bring closed tabs back stays over the switcher, and over
    /// the empty window when none is left.
    private func endUndo() {
        guard let undoToast, mode != .switcher, let tab = workspace.selectedTab, tab.urlString != "about:blank"
        else { return }
        undoToast.hide()
        self.undoToast = nil
    }

    private func showOpenedLink() {
        presentedViewController?.dismiss(animated: true)
        switch mode {
        case .browsing: break
        case .switcher: closeSwitcherInstantly()
        case .pageMenu: closePanel()
        case .search: closeSearchForPage()
        }
    }

    // MARK: Search

    /// Opens the search panel. With `replacesPage` the typed address loads in
    /// the current tab; otherwise it opens a new one.
    private func openSearch(text: String, replacesPage: Bool) {
        guard beginSearch(text: text, replacesPage: replacesPage) else { return }
        finishOpeningSearch()
    }

    /// Puts the search panel over the bar, its field still the New Tab
    /// capsule; `finishOpeningSearch` raises it.
    /// `source`: the piece of the floating bar it grows out of; without one, the address for the page's own and New
    /// Tab for a new one.
    private func beginSearch(
        text: String, replacesPage: Bool, followsFinger: Bool = false,
        source: BrowserMobilePhoneBarView.PanelSource? = nil,
    ) -> Bool {
        guard workspace.isReady else { return false }
        takeOpeningSwitcher()
        letGoOfClosingPanel()
        let hasSwiped = finishSettlingSwipe()
        let overSwitcher = mode == .switcher && switcher != nil && !isAnimatingSwitcher
        if mode == .switcher, !overSwitcher {
            closeSwitcherInstantly()
        }
        guard mode == .browsing || overSwitcher else { return false }
        isSearchKeyboardDismissed = false
        // The page is still full screen: its picture is right for the switcher
        // only now, before it shrinks behind the panel.
        if !overSwitcher, !hasSwiped, let tab = workspace.selectedTab, !tab.state.isLoading {
            capturePageIfFullScreen(tab.id)
        }
        workspace.dismissFindInPage()
        searchOverSwitcher = overSwitcher
        searchKeepsPage = false
        mode = .search
        searchReplacesPage = replacesPage
        bar.panelSource = source ?? (replacesPage ? .address : .newTab)
        searchPanel.candidates = searchCandidates()
        searchPanel.onSubmit = { [weak self] text in self?.submitSearch(text) }
        searchPanel.onChat = { [weak self] query in
            self?.startChat(query)
        }
        searchPanel.onSelect = { [weak self] item in self?.selectSuggestion(item) }
        searchPanel.onPanelPull = { [weak self] offset in self?.pullSearchPanel(by: offset) }
        searchPanel.onRemove = { [weak self] item in
            guard let self, let page = item.iconPage else { return }
            BrowserMobileRemovedSuggestions.remove(page)
            searchPanel.candidates = searchCandidates()
        }
        // Editing a private tab's address stays private.
        searchPanel.isIncognito = workspace.isIncognito || (replacesPage && workspace.selectedTab?.isPrivate == true)
        searchPanel.onIncognitoChange = { [weak self] isOn in self?.workspace.isIncognito = isOn }
        searchPanel.onDictationError = { [weak self] reason in
            guard let self else { return }
            BrowserMobileToast.show(reason, in: view, barTop: searchPanel.convert(searchPanel.bounds, to: view).minY)
        }
        searchPanel.prepare(text: text.isEmpty && !replacesPage ? leftSearchText ?? "" : text)
        let top = searchPanelTop(keyboardTop: searchKeyboardTop)
        guard let surface = makeSurface(
            height: view.bounds.height - top, dark: true, content: searchPanel,
            followsFinger: followsFinger,
        ) else {
            mode = overSwitcher ? .switcher : .browsing
            searchOverSwitcher = false
            return false
        }
        matchSearchFieldToBar()
        matchSearchToSystem()
        searchPanel.setFieldExpanded(false)
        addSurfacePan(to: surface)
        pageContainer.layer.cornerRadius = 0
        setNeedsStatusBarAppearanceUpdate()
        return true
    }

    /// Raises the search panel above the keyboard: the capsule widens into the
    /// field and the page shrinks into a card.
    /// `row`: the page menu's address row it turns out of, with the rest of the menu.
    private func finishOpeningSearch(from row: BrowserMobileAddressRow? = nil) {
        guard mode == .search, let surface else { return }
        searchPanel.focus(selectsAfter: row == nil ? nil : 0.3)
        var place: (field: CGRect, nameMidX: CGFloat?, nameScale: CGFloat)?
        UIView.performWithoutAnimation { place = row.map(searchPanel.align(with:)) }
        let bottom = searchKeyboardTop
        let card = searchCardFrame()
        // Slower out of the menu, for the eye to follow the row into the field.
        UIView.browserSpring(
            springDuration: place == nil ? 0.3 : 0.4,
            bounce: 0,
            initialSpringVelocity: 0,
            delay: 0,
            options: [
                .allowUserInteraction, .beginFromCurrentState,
            ],
        ) {
            self.layoutSearchPanel(keyboardTop: bottom)
            self.round(surface, 36)
            self.setSurfaceTint(0)
            self.bar.coverSides(1)
            if let place {
                self.searchPanel.settle()
                self.pagePanel.turnIntoField(at: place.field, nameMidX: place.nameMidX, nameScale: place.nameScale)
            } else {
                self.searchPanel.setFieldExpanded(true)
            }
            self.surfaceGhosts.forEach { $0.alpha = 0 }
        } completion: { [weak self] _ in
            self?.dropTurnedMenu()
            self?.squareLowerCorners(of: surface)
        }
        if place != nil {
            pagePanel.fadeIntoField()
            searchPanel.fadeInAfterMenu()
        }
        UIView.browserSpring(springDuration: 0.3, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction, .beginFromCurrentState,
        ]) {
            self.applyPageCard(card)
        }
    }

    /// The page shrinks into a card above the search panel: the whole page's
    /// frame, scaled about the top of the safe area, so the page stays in
    /// place under the status bar's band, which the card cuts off.
    private func searchCardFrame() -> CGRect {
        let inset: CGFloat = 10.5
        let width = view.bounds.width - inset * 2
        let scale = width / view.bounds.width
        let height = view.bounds.height * scale
        let top = view.safeAreaInsets.top
        return CGRect(x: inset, y: top - top * scale, width: width, height: height)
    }

    /// The page behind search follows the panel's top edge at `y`: its search
    /// card with the panel in place, growing back to the full screen as the
    /// panel goes down into the bar, and shrinking further about its middle as
    /// a finger lifts the panel past its place.
    private func searchCardFrame(panelTop y: CGFloat) -> CGRect {
        let card = searchCardFrame()
        let rest = searchPanelTop(keyboardTop: searchKeyboardTop)
        guard y < rest else {
            let progress = (y - rest) / max(expandedBarFrame.minY - rest, 1)
            return interpolate(card, view.bounds, min(progress, 1))
        }
        let width = max(card.width - (rest - y) * 0.045, card.width * 0.85)
        let height = width * card.height / card.width
        return CGRect(x: card.midX - width / 2, y: card.midY - height / 2, width: width, height: height)
    }

    private func applyPageCard(_ frame: CGRect) {
        guard !searchKeepsPage else { return }
        let scale = frame.width / view.bounds.width
        pageContainer.bounds = view.bounds
        pageContainer.center = CGPoint(x: frame.midX, y: frame.midY)
        pageContainer.transform = CGAffineTransform(scaleX: scale, y: scale)
        pageContainer.layer.cornerRadius = 24 / scale
        pageDim.frame = pageContainer.bounds
        // The card darkens as it shrinks, to 0.2 at its search size, and
        // loses the status bar's band at the same pace.
        let cardScale = searchCardFrame().width / view.bounds.width
        let progress = min(max((1 - scale) / max(1 - cardScale, 0.01), 0), 1)
        pageDim.alpha = 0.2 * progress
        if pageContainer.mask == nil {
            UIView.performWithoutAnimation {
                pageCardMask.frame = pageContainer.bounds
                pageCardMask.layer.cornerRadius = 0
            }
            pageContainer.mask = pageCardMask
        }
        let cut = view.safeAreaInsets.top * progress
        pageCardMask.frame = CGRect(x: 0, y: cut, width: view.bounds.width, height: view.bounds.height - cut)
        pageCardMask.layer.cornerRadius = 24 / scale
    }

    /// 301 points above the keyboard; on a short screen (landscape) the
    /// panel goes up to the top of the safe area, over the page, so its
    /// suggestions still have room above the keyboard.
    private func searchPanelTop(keyboardTop: CGFloat) -> CGFloat {
        max(view.safeAreaInsets.top, keyboardTop - 301)
    }

    private func layoutSearchPanel(keyboardTop: CGFloat) {
        guard let surface else { return }
        let panelTop = searchPanelTop(keyboardTop: keyboardTop)
        surface.frame = CGRect(x: 0, y: panelTop, width: view.bounds.width, height: view.bounds.height - panelTop)
        searchPanel.frame = CGRect(x: 0, y: 0, width: view.bounds.width, height: keyboardTop - panelTop)
        BrowserMobileToast.rise(in: view, barTop: panelTop)
    }

    @objc private func keyboardChanged(_ notification: Notification) {
        guard let frame = notification.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
        let hides = notification.name == UIResponder.keyboardWillHideNotification
        guard let window = view.window else { return }
        let screen = window.windowScene?.screen
        if let sender = notification.object as? UIScreen, sender !== screen { return }
        let local = screen.map { view.convert(frame, from: $0.coordinateSpace) } ?? view.convert(frame, from: nil)
        let top = hides || local.maxY < view.bounds.maxY - 1 ? view.bounds.height : max(0, local.minY)
        keyboardTop = top < view.bounds.height ? top : nil
        updateBarHidden()
        guard mode == .search, surface != nil, keyboardTop != nil || searchPanel.isFieldExpanded else { return }
        // The keyboard pulled away under a finger takes search with it, so
        // the drag goes on into closing instead of leaving the panel at the bottom.
        if hides, searchPanel.isPullingKeyboard {
            // A keyboard pulled all the way off is announced inside the
            // keyboard's own animation, or with animations off; closing a
            // turn later keeps the panel's own animation.
            DispatchQueue.main.async { [weak self] in
                guard let self, mode == .search else { return }
                closePanel(velocity: searchPanel.suggestionsReleaseVelocity)
            }
            return
        }
        // Search stays open only while its field has focus: a keyboard that
        // goes with the focus, while the app is in front and nothing covers
        // search, closes it. A keyboard that goes while the field keeps focus
        // (a hardware keyboard took over) leaves the panel at the bottom.
        if hides, searchPanel.isFieldExpanded, presentedViewController == nil,
           view.window?.windowScene?.activationState == .foregroundActive
        {
            if !searchPanel.field.isFirstResponder {
                closePanel()
                return
            }
            DispatchQueue.main.async { [weak self] in
                guard let self, mode == .search, keyboardTop == nil, searchPanel.isFieldExpanded,
                      presentedViewController == nil, !searchPanel.field.isFirstResponder else { return }
                closePanel()
            }
        }
        isSearchKeyboardDismissed = keyboardTop == nil
        // A panel a finger holds stays under it; let go, it settles on the keyboard.
        guard !searchPanel.isPullingPanel else { return }
        let bottom = searchKeyboardTop
        let height = searchPanel.frame.height
        UIView.browserSpring(springDuration: 0.42, bounce: 0.1, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction, .beginFromCurrentState,
        ]) {
            self.layoutSearchPanel(keyboardTop: bottom)
            self.holdSearchPanelHeight(height)
            if self.searchPanel.isFieldExpanded {
                self.applyPageCard(self.searchCardFrame())
            }
        } completion: { _ in
            self.fitSearchPanelAfterHold()
        }
    }

    /// A drag down the suggestions pulls the keyboard, and the panel stays on top of it,
    /// unless the drag holds the panel itself.
    private func followKeyboardLayout() {
        guard mode == .search, surface != nil, searchPanel.isFieldExpanded,
              !searchPanel.isPullingPanel,
              surfacePan.map({ $0.state != .began && $0.state != .changed }) ?? true
        else { return }
        let top = keyboardTracker.frame.minY
        // A scene can open before the first keyboard notification has the window's final orientation.
        if !searchPanel.isDraggingSuggestions {
            guard searchPanel.field.isFirstResponder, top > 0,
                  top < view.bounds.height - view.safeAreaInsets.bottom - 1,
                  abs(top - searchKeyboardTop) > 0.5 else { return }
            keyboardTop = top
            isSearchKeyboardDismissed = false
            layoutSearchPanel(keyboardTop: top)
            applyPageCard(searchCardFrame())
            return
        }
        UIView.performWithoutAnimation {
            layoutSearchPanel(keyboardTop: top < view.bounds.height ? top : view.bounds.height)
            if let surface { applyPageCard(searchCardFrame(panelTop: surface.frame.minY)) }
        }
    }

    /// A drag on the suggestions past their top moves the panel with the
    /// finger: down it slides under the keyboard until the finger reaches the
    /// keyboard and takes it along, up it comes harder with each point. Let go, it goes
    /// back on top of the keyboard, unless the keyboard leaves and closes search.
    private func pullSearchPanel(by offset: CGFloat?) {
        guard mode == .search, let surface, searchPanel.isFieldExpanded else { return }
        let keyboardTop = searchKeyboardTop
        guard let offset else {
            // A keyboard the finger took along either leaves, and search
            // closes from here, or comes back, and the panel rides it up;
            // springing back now would jump the panel up before either.
            if keyboardTracker.frame.minY > keyboardTop + 1 {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) { [weak self] in
                    // A finger back on the list holds the panel again.
                    guard let self, !searchPanel.isDraggingSuggestions else { return }
                    settleSearchPanel()
                }
                return
            }
            settleSearchPanel()
            return
        }
        let restTop = searchPanelTop(keyboardTop: keyboardTop)
        let y = offset >= 0 ? restTop + offset : restTop - liftResistance(-offset, from: restTop)
        UIView.performWithoutAnimation {
            surface.frame = CGRect(x: 0, y: y, width: view.bounds.width, height: view.bounds.height - y)
            fitSearchPanel(top: y)
            applyPageCard(searchCardFrame(panelTop: y))
        }
    }

    /// An open search panel let go goes back on top of the keyboard.
    private func settleSearchPanel() {
        guard mode == .search, let surface, searchPanel.isFieldExpanded else { return }
        let keyboardTop = searchKeyboardTop
        guard surface.frame.minY != searchPanelTop(keyboardTop: keyboardTop) else { return }
        let height = searchPanel.frame.height
        UIView.browserSpring(springDuration: 0.32, bounce: 0.1, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction, .beginFromCurrentState,
        ]) {
            self.layoutSearchPanel(keyboardTop: keyboardTop)
            self.holdSearchPanelHeight(height)
            self.applyPageCard(self.searchCardFrame())
        } completion: { _ in
            self.fitSearchPanelAfterHold()
        }
    }

    /// A table cut shorter in an animation drops the rows below its new
    /// bottom at once, so a lifted list going back would lose its lower rows
    /// before the panel gets there. It keeps its height, the rest hidden by
    /// the keyboard, until the panel has settled.
    private func holdSearchPanelHeight(_ height: CGFloat) {
        if searchPanel.frame.height < height {
            searchPanel.frame.size.height = height
        }
    }

    private func fitSearchPanelAfterHold() {
        guard mode == .search, let surface, !searchPanel.isDraggingSuggestions,
              surfacePan.map({ $0.state != .began && $0.state != .changed }) ?? true
        else { return }
        UIView.performWithoutAnimation {
            fitSearchPanel(top: surface.frame.minY)
        }
    }

    /// The search panel's content reaches down to the keyboard from wherever
    /// the panel is lifted to, so a lifted list shows more rows instead of
    /// ending short; lowered, it keeps its size and slides under the keyboard.
    private func fitSearchPanel(top y: CGFloat) {
        let keyboardTop = searchKeyboardTop
        let restTop = searchPanelTop(keyboardTop: keyboardTop)
        searchPanel.frame = CGRect(x: 0, y: 0, width: view.bounds.width, height: keyboardTop - min(y, restTop))
    }

    private func searchCandidates() -> [BrowserMobileSearchSuggestions.Candidate] {
        // Private tabs are not suggested. The tab on screen comes first, then
        // the stack from its top: swiping along the bar keeps the stack's order.
        var tabs = workspace.switcherTabs.reversed().filter { !$0.isPrivate }
        if let current = tabs.firstIndex(where: { $0.id == workspace.selectedTabID }) {
            tabs.insert(tabs.remove(at: current), at: 0)
        }
        var result = tabs.map { tab in
            BrowserMobileSearchSuggestions.Candidate(
                tabID: tab.id, title: tab.userTitleOverride ?? tab.title, urlString: tab.urlString,
                location: location(of: tab),
            )
        }
        // Favorites and pinned tabs of the Spaces open as mobile tabs.
        let listedURLs = Set(result.map(\.urlString))
        for tab in workspace.spaceTabs where !listedURLs.contains(tab.urlString) && tab.placement != .temporary {
            result.append(.init(
                tabID: tab.id, title: tab.userTitleOverride ?? tab.title, urlString: tab.urlString,
                location: location(of: tab),
            ))
        }
        let removed = BrowserMobileRemovedSuggestions.pages()
        return result.filter { $0.urlString != "about:blank" && !removed.contains($0.urlString) }
    }

    private func location(of tab: BrowserMobileTab) -> String? {
        let space = workspace.spaces.first { $0.id == tab.spaceID }?.title
        let place =
            switch tab.placement {
            case .app: String(mobile: "Favorites")
            case .temporary where tab.spaceID == nil: String(mobile: "Tab")
            case .temporary: String(mobile: "Today")
            default: String(mobile: "Pinned")
            }
        return space.map { String(mobile: "\(place) in \($0)") } ?? place
    }

    private func submitSearch(_ text: String) {
        let isPrivate = searchPanel.isIncognito
        // A page loads in the current tab only when that keeps it as private
        // as the search asked; otherwise it gets a tab of its own.
        let replaces = searchReplacesPage && workspace.selectedTab?.isPrivate == isPrivate
        if !replaces, !searchOverSwitcher, let surface, view.window != nil {
            openFromSearchInNewTab(text, isPrivate: isPrivate, surface: surface)
            return
        }
        closeSearchForPage()
        if replaces {
            workspace.submit(text)
        } else if isPrivate {
            workspace.submitInNewPrivateTab(text)
        } else {
            workspace.submitInNewTab(text)
        }
    }

    /// A new tab from search: the keyboard goes at once and the field shows
    /// its placeholder; the panel flies up 400 points and fades as the
    /// screen darkens (0.24 s), then the new page slides up into place from 106 points
    /// below, its dimming clearing, and the bar comes up from the bottom
    /// edge after it.
    /// A page opening a tab of its own: the page flies into the tab stack,
    /// turning to the stack's angle as it shrinks (critically damped 0.25 s,
    /// downward faster at 0.18 s), over a black card that grows from 0.78 of
    /// the screen to all of it (0.42 s); the new page clears out of the black
    /// over 0.375 s, fast at first.
    private func flyPageIntoStack() {
        guard mode == .browsing, swipe == nil, view.window != nil,
              let picture = pageContainer.snapshotView(afterScreenUpdates: false) else { return }
        let bounds = view.bounds
        let card = UIView(frame: bounds)
        card.clipsToBounds = true
        card.layer.cornerCurve = .continuous
        picture.frame = bounds
        card.addSubview(picture)
        let mover = UIView(frame: bounds)
        mover.isUserInteractionEnabled = false
        mover.addSubview(card)
        view.insertSubview(mover, aboveSubview: bar)
        let backdrop = BrowserMobileAppBackdrop(frame: bounds)
        view.insertSubview(backdrop, belowSubview: pageContainer)
        bar.tabStack.front.isHidden = true
        pageDim.alpha = 1
        let target = bar.tabStack.convert(bar.tabStack.front.center, to: view)
        let scale = BrowserMobileTabStackButton.cardSize.width * bar.tabStack.cardScale / bounds.width
        UIView.browserSpring(
            springDuration: 0.25,
            bounce: 0,
            initialSpringVelocity: 0,
            delay: 0,
            options: [.allowUserInteraction],
        ) {
            mover.transform = CGAffineTransform(translationX: target.x - bounds.midX, y: 0)
            card.transform = CGAffineTransform(rotationAngle: BrowserMobileTabStackButton.frontAngle)
                .scaledBy(x: scale, y: scale)
            card.layer.cornerRadius = BrowserMobileTabStackButton.cardRadius / scale
        } completion: { _ in
            mover.removeFromSuperview()
            self.bar.tabStack.front.isHidden = false
        }
        UIView.browserSpring(
            springDuration: 0.18,
            bounce: 0,
            initialSpringVelocity: 0,
            delay: 0,
            options: [.allowUserInteraction],
        ) {
            card.center.y = target.y
        }
        // The new page clears out of the black, fast at first.
        let clearing = UIViewPropertyAnimator(
            duration: 0.375,
            timingParameters: UICubicTimingParameters(
                controlPoint1: CGPoint(x: 0.15, y: 0.75), controlPoint2: CGPoint(x: 0.45, y: 1),
            ),
        )
        clearing.addAnimations { self.pageDim.alpha = 0 }
        clearing.startAnimation()
        // The new tab's page is put in on this pass; it grows from the next.
        DispatchQueue.main.async { [weak self] in
            guard let self else { return backdrop.removeFromSuperview() }
            let start: CGFloat = 0.78
            UIView.performWithoutAnimation {
                self.pageContainer.transform = CGAffineTransform(scaleX: start, y: start)
                self.pageContainer.layer.cornerRadius = 40 / start
            }
            UIView.browserSpring(springDuration: 0.42, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
                .allowUserInteraction,
            ]) {
                self.pageContainer.transform = .identity
                self.pageContainer.layer.cornerRadius = 0
            } completion: { _ in
                backdrop.removeFromSuperview()
            }
        }
    }

    private func openFromSearchInNewTab(_ text: String, isPrivate: Bool, surface: UIView) {
        // Search ends first: the field gives up the keyboard while search is
        // no longer up, so nothing closes the panel the usual way.
        self.surface = nil
        surfacePan = nil
        surfaceGhosts = []
        ghostedControls = []
        surfaceTint = nil
        dismissCatcher?.removeFromSuperview()
        dismissCatcher = nil
        mode = .browsing
        searchKeepsPage = false
        keepTypedSearchText()
        searchPanel.stopDictation()
        searchPanel.field.replaceText("")
        UIView.performWithoutAnimation {
            searchPanel.field.resignFirstResponder()
        }
        // The panel leaves where it shows: the keyboard may already be taking it down.
        for moving in [surface, searchPanel] {
            let frame = moving.layer.presentation()?.frame ?? moving.frame
            moving.layer.removeAllAnimations()
            moving.frame = frame
        }
        let flight = UIView(frame: view.bounds)
        flight.isUserInteractionEnabled = false
        flight.backgroundColor = view.backgroundColor
        hasLightBase = false
        if let card = pageContainer.snapshotView(afterScreenUpdates: false) {
            card.frame = pageContainer.frame
            flight.addSubview(card)
        }
        flight.addSubview(surface)
        let dim = UIView(frame: view.bounds)
        dim.backgroundColor = .black
        dim.alpha = 0
        flight.addSubview(dim)
        view.addSubview(flight)
        UIView.performWithoutAnimation {
            bar.restoreControls()
            pageContainer.transform = .identity
            pageContainer.frame = view.bounds
            pageContainer.layer.cornerRadius = 0
            pageContainer.mask = nil
            pageDim.alpha = 0
            barEntryDrop = expandedBarHeight
            layoutBar()
        }
        setNeedsStatusBarAppearanceUpdate()
        if isPrivate {
            workspace.submitInNewPrivateTab(text)
        } else {
            workspace.submitInNewTab(text)
        }
        UIView.animate(withDuration: 0.24, delay: 0, options: [.allowUserInteraction, .curveEaseOut]) {
            surface.transform = CGAffineTransform(translationX: 0, y: -400)
        }
        UIView.animate(withDuration: 0.12, delay: 0.1, options: [.allowUserInteraction, .curveEaseIn]) {
            surface.alpha = 0
        }
        UIView.animate(withDuration: 0.17, delay: 0, options: [.allowUserInteraction, .curveEaseOut]) {
            dim.alpha = 0.7
        }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.17) { [weak self] in
            guard let self else { return flight.removeFromSuperview() }
            view.insertSubview(flight, belowSubview: pageContainer)
            pageContainer.transform = CGAffineTransform(translationX: 0, y: 106)
            pageDim.alpha = 0.55
            // Critically damped, started at 1200 points a second toward its place.
            UIView.browserSpring(springDuration: 0.7, bounce: 0, initialSpringVelocity: 1200 / 106, delay: 0, options: [
                .allowUserInteraction,
            ]) {
                self.pageContainer.transform = .identity
            } completion: { _ in
                flight.removeFromSuperview()
            }
            UIView.animate(withDuration: 0.35, delay: 0, options: [.curveEaseOut, .allowUserInteraction]) {
                self.pageDim.alpha = 0
            }
            UIView.animate(withDuration: 0.1, delay: 0.53, options: [.curveEaseOut, .allowUserInteraction]) {
                self.barEntryDrop = 0
                self.layoutBar()
            }
        }
    }

    /// Closes search for a page it chose; search over the switcher takes the
    /// switcher with it.
    private func startChat(_ question: String) {
        guard BrowserMobileSummaries.signedIn else {
            let account = BrowserMobileSummarySettings(style: .insetGrouped)
            account.accountOnly = true
            account.onSignedIn = { [weak self, weak account] in
                account?.dismiss(animated: true) { self?.startChat(question) }
            }
            present(BrowserMobileNavigationController(rootViewController: account), animated: true)
            return
        }
        closeSearchForPage()
        let id = UUID()
        pendingChat = (id, question)
        workspace.openChat(id: id)
    }

    private func layoutChat() {
        guard let currentChat else { return }
        currentChat.view.frame = pageContainer.bounds
        currentChat.additionalSafeAreaInsets.bottom = max(0, expandedBarHeight - safeBottom)
    }

    private func displayChat(for tab: BrowserMobileTab?) {
        let id = tab?.chatID
        if !chats.isEmpty || !chatTitles.isEmpty {
            let open = Set(workspace.tabs.compactMap(\.chatID))
            chatTitles = chatTitles.filter { open.contains($0.key) }
            for (key, chat) in chats where !open.contains(key) || (key != id && !chat.keepsState) {
                chat.prepareToClose()
                chats.removeValue(forKey: key)
            }
        }
        guard currentChat?.thread?.id != id else { return }
        if let currentChat, let previous = currentChat.thread?.id,
           chats[previous] != nil { chatTitles[previous] = currentChat.tabTitle }
        currentChat?.resignInput()
        currentChat?.willMove(toParent: nil)
        currentChat?.view.removeFromSuperview()
        currentChat?.removeFromParent()
        currentChat = nil
        guard let id else { return }
        let question = pendingChat?.id == id ? pendingChat?.question ?? "" : ""
        if pendingChat?.id == id { pendingChat = nil }
        let chat = chats[id] ?? BrowserMobileChatViewController(question: question, thread: .init(id: id))
        chat.onOpenLink = { [weak self] in self?.workspace.openLinkInNewTab($0, inBackground: false) }
        chat.onShowTabs = { [weak self] in self?.openSwitcher() }
        currentChat = chat
        chats[id] = chat
        addChild(chat)
        layoutChat()
        pageContainer.insertSubview(chat.view, belowSubview: pageDim)
        chat.didMove(toParent: self)
        chatTitles[id] = chat.tabTitle
    }

    private func closeSearchForPage() {
        if searchOverSwitcher { leaveSwitcherUnderSearch() }
        closePanel()
    }

    /// The page and its bar stand under search at once, so the panel goes into the address of the page it opened and
    /// not into the switcher's New Tab, which is gone by then.
    private func leaveSwitcherUnderSearch() {
        searchOverSwitcher = false
        bar.panelSource = .address
        closeSwitcherInstantly()
        mode = .search
        guard let surface, !surfaceGhosts.isEmpty else { return }
        // The docked bar's buttons that come back are the page's, not Spaces and Settings.
        UIView.performWithoutAnimation {
            dropSurfaceGhosts()
            bar.restoreControls()
            addSurfaceGhosts(to: surface)
            surfaceGhosts.forEach { $0.alpha = 0 }
            bar.hideControls(duration: 0)
        }
    }

    /// What was typed for a new tab comes back selected the next time search
    /// opens for one, whether or not it opened anything.
    private func keepTypedSearchText() {
        guard !searchReplacesPage else { return }
        let typed = searchPanel.field.typedText
        leftSearchText = typed.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? nil : typed
    }

    private func selectSuggestion(_ item: BrowserMobileSearchSuggestions.Item) {
        switch item.kind {
        case .address(let address): submitSearch(address)
        case .search(let query): submitSearch(query)
        case .tab(let id):
            closeSearchForPage()
            if id != workspace.selectedTabID {
                if let current = workspace.selectedTabID { capturePageIfFullScreen(current) }
                if workspace.tabs.contains(where: { $0.id == id }) {
                    workspace.selectTab(id: id)
                } else {
                    workspace.openSpaceTab(id: id)
                }
            }
        }
    }

    // MARK: Switcher

    /// Stands the bar the way Settings says, at once.
    private func applyBarStyle() {
        bar.blursPage = BrowserMobileBarBlur.isOn()
        if statusBand.blursPage != bar.blursPage {
            statusBand.blursPage = bar.blursPage
            updateStatusScroll()
        }
        let isLiquid = BrowserMobileGlass.isOn()
        guard bar.style != .current() || bar.glass.isLiquid != isLiquid else { return }
        // The docked bar shows no glass, and what is open over it stays.
        guard bar.style != .current() || bar.style.isFloating else {
            bar.glass.isLiquid = isLiquid
            return
        }
        // Settings opened from the page menu leaves it up under the sheet, grown out of the old bar.
        if mode == .pageMenu { dropPageMenu() }
        // Any other panel closes into the bar it came from; the new one follows.
        guard surface == nil else { return }
        setBarCollapsed(false, animated: false)
        closeTip()
        UIView.transition(with: bar, duration: 0.25, options: [.allowUserInteraction, .transitionCrossDissolve]) {
            self.bar.glass.isLiquid = isLiquid
            self.bar.style = .current()
            self.layoutBar()
            self.bar.layoutIfNeeded()
        }
        updateBarHidden()
    }

    @objc private func tabLayoutChanged() {
        applyBarStyle()
        refreshStatusCorner()
        setNeedsStatusBarAppearanceUpdate()
        updateObscuredInsets()
        switcher?.pageInsets = switcherInsets
        view.setNeedsLayout()
        updateTabStack()
        guard let switcher, !isAnimatingSwitcher else { return }
        refreshSwitcherEntries()
        switcher.setGrid(usesTabGrid, animated: true)
        bar.setShowsSwitcherControls(true, showsMaterial: usesTabGrid)
    }

    @objc private func tabPinched(_ pinch: UIPinchGestureRecognizer) {
        let point = pinch.location(in: view)
        if pinch.state == .began {
            takeOpeningSwitcher()
            guard !isAnimatingSwitcher, presentedViewController == nil else { return }
            if let switcher, mode == .switcher {
                tabPinch = .init(origin: .selector(grid: switcher.isGrid), start: point)
                rowSnapHaptic.prepare()
                switcher.beginLayoutPinch(at: point)
                isAnimatingSwitcher = true
            } else if mode == .browsing {
                openSwitcher(pinchCenter: point)
            }
        }
        guard var motion = tabPinch, !motion.isDrag, let switcher else { return }
        if pinch.state == .began || pinch.state == .changed {
            motion.update(scale: pinch.scale, center: point, width: view.bounds.width, height: view.bounds.height)
            tabPinch = motion
            switch motion.origin {
            case .page:
                switcher.trackPageZoom(motion)
            case .selector:
                switcher.updateLayoutPinch(motion.progress)
            }
            return
        }
        tabPinch = nil
        let cancelled = pinch.state != .ended
        switch motion.origin {
        case .selector(let grid):
            let commit = !cancelled && motion.progress >= 0.5
            isAnimatingSwitcher = false
            switcher.endLayoutPinch(commit: commit)
            if commit {
                rowSnapHaptic.impactOccurred(intensity: 0.55)
                (grid ? BrowserMobileTabLayout.cards : .grid).save()
            }
            refreshSwitcherEntries()
        case .page(let index, _):
            settlePageZoom(switcher, from: index, to: motion.pageDestination(cancelled: cancelled))
        }
    }

    private func settlePageZoom(_ switcher: BrowserMobileTabSwitcherView, from index: Int, to target: Int?) {
        switcherRun += 1
        let run = switcherRun
        isOpeningSwitcher = target == nil
        switcher.stopTrackingPageZoom()
        switcher.settleBackground(showingGrid: target == nil)
        if let target {
            let id = switcher.entries[target].id
            if workspace.selectedTabID != id {
                if index == target { workspace.selectTab(id: id) }
                else { workspace.selectTabInPlace(id: id) }
            }
            matchBackdrop(toPictureOf: id)
            isLeavingSwitcher = true
            setNeedsStatusBarAppearanceUpdate()
        }
        if target == nil { setBackdropDark(true, blendsColors: true) }
        if target == nil, bar.alpha == 0, (bar.layer.presentation()?.opacity ?? 0) < 0.01 {
            // Out of sight while the page followed the fingers, the bar comes back as the tabs' own.
            UIView.performWithoutAnimation {
                bar.setShowsSwitcherControls(true, showsMaterial: switcher.isGrid)
                bar.layoutIfNeeded()
            }
        }
        let reduced = UIAccessibility.isReduceMotionEnabled
        let animator =
            if target != nil, target != index {
                // The incoming page covers most of the distance in the first
                // 100 ms, then eases into place without bouncing past the edge.
                UIViewPropertyAnimator(
                    duration: reduced ? 0 : 0.54, controlPoint1: CGPoint(x: 0.16, y: 0.78),
                    controlPoint2: CGPoint(x: 0.29, y: 1),
                )
            } else {
                UIViewPropertyAnimator(duration: reduced ? 0 : 0.35, dampingRatio: 1)
            }
        animator.addAnimations {
            if let target {
                switcher.updatePageZoom(0, shift: CGFloat(index - target), neighbors: target == index ? 0 : 1)
            } else {
                switcher.placeZoomInSelector()
            }
            self.bar.alpha = 1
            self.bar.setShowsSwitcherControls(target == nil, showsMaterial: target != nil || switcher.isGrid)
        }
        animator.addCompletion { [weak self] _ in
            guard let self, self.switcher === switcher, switcherRun == run else { return }
            pageZoomAnimator = nil
            switcher.endPageZoom()
            if target != nil {
                finishSwitcher()
            } else {
                isOpeningSwitcher = false
                isAnimatingSwitcher = false
                refreshSwitcherEntries()
            }
        }
        pageZoomAnimator = animator
        animator.startAnimation()
    }

    /// Something wants the cards while they still fly in. They are the switcher's own from here on and go on to their
    /// places meanwhile: what moves them next adds to the motion they have.
    private func takeOpeningSwitcher() {
        guard isOpeningSwitcher, let switcher else { return }
        isOpeningSwitcher = false
        switcherRun += 1
        if let animator = pageZoomAnimator {
            pageZoomAnimator = nil
            animator.stopAnimation(true)
            switcher.landPageZoom()
            UIView.animate(withDuration: 0.1, delay: 0, options: [.allowUserInteraction]) {
                self.bar.alpha = 1
                self.bar.setShowsSwitcherControls(true, showsMaterial: switcher.isGrid)
            }
        } else {
            switcher.restoreLiftedCards()
            hideStackCards(under: [])
            removeSwitcherFlight()
        }
        isAnimatingSwitcher = false
        refreshSwitcherEntries()
    }

    /// The tabs were asked for again while a card still grows into its page: everything turns back from where it is.
    private func reopenSwitcher() {
        guard let switcher, mode == .switcher, isLeavingSwitcher else { return }
        switcherRun += 1
        isLeavingSwitcher = false
        setNeedsStatusBarAppearanceUpdate()
        if let animator = pageZoomAnimator {
            pageZoomAnimator = nil
            animator.stopAnimation(true)
            settlePageZoom(switcher, from: switcher.zoomIndex, to: nil)
            return
        }
        let entries = switcherEntries()
        let currentID = workspace.selectedTabID
        let index = entries.firstIndex { $0.id == currentID } ?? entries.count - 1
        switcher.setEntries(entries, focus: CGFloat(max(index - 1, 0)))
        flySwitcherOpen(
            switcher, entries: entries, currentID: currentID, page: currentID.flatMap { switcher.card(for: $0) },
            hole: switcherFlight == nil ? nil : flightHole,
        )
    }

    /// Runs a change of the tabs so that the switcher's cards move with it.
    private func changingSwitcher(_ change: () -> Void) {
        movesSwitcherCards = true
        change()
        if mode == .switcher, !isAnimatingSwitcher { refreshSwitcherEntries() }
        movesSwitcherCards = false
    }

    private func refreshSwitcherEntries() {
        guard let switcher, !switcher.isMovingTile else { return }
        let entries = switcherEntries()
        guard entries != switcher.entries else { return }
        let index = Int(switcher.position.rounded())
        let id = switcher.entries.indices.contains(index) ? switcher.entries[index].id : nil
        let focus = entries.firstIndex { $0.id == id }.map { CGFloat($0) + switcher.position - CGFloat(index) }
        switcher.setEntries(entries, focus: focus ?? switcher.position, animated: movesSwitcherCards)
        for entry in entries where switcher.card(for: entry.id)?.livePicture == nil {
            switcher.setPicture(thumbnails.image(for: entry.id), for: entry.id)
        }
    }

    private func switcherEntries() -> [BrowserMobileTabSwitcherView.Entry] {
        workspace.switcherTabs.filter { $0.id != switcher?.closingID }.map {
            // A page that failed to load keeps the title of the one before it.
            let name = $0.chatID.flatMap { chatTitles[$0] } ?? $0.title
            let title = $0.state.error == nil ? name : String(mobile: "Cannot Load Page")
            return .init(
                id: $0.id, title: $0.userTitleOverride ?? title, urlString: $0.urlString, isPrivate: $0.isPrivate,
                isPinned: workspace.isTabPinned(id: $0.id),
            )
        }
    }

    /// Shrinks the page into its card at the right while the other tabs grow
    /// out of the tab stack's cards into the row, centered on the previous tab.
    /// `pinchCenter`: where fingers took the page, which follows them; `isDrag`, one finger up out of the bar.
    private func openSwitcher(pinchCenter: CGPoint? = nil, isDrag: Bool = false) {
        letGoOfClosingPanel()
        let hasSwiped = finishSettlingSwipe()
        if pinchCenter == nil { reopenSwitcher() }
        guard mode == .browsing, workspace.isReady, switcher == nil else { return }
        workspace.dismissFindInPage()
        currentChat?.resignInput()
        let entries = switcherEntries()
        guard !entries.isEmpty else {
            openSearch(text: "", replacesPage: false)
            return
        }
        let pageInsets = switcherInsets
        setBarCollapsed(false, animated: false)
        mode = .switcher
        let currentID = workspace.selectedTabID
        if let currentID, !hasSwiped {
            capturePageIfFullScreen(currentID)
        }
        let switcher = BrowserMobileTabSwitcherView(frame: view.bounds)
        wireSwitcher(switcher)
        switcher.pageInsets = pageInsets
        switcher.setGrid(usesTabGrid, animated: false)
        let currentIndex = entries.firstIndex { $0.id == currentID } ?? entries.count - 1
        let focus = CGFloat(usesTabGrid || pinchCenter != nil ? currentIndex : max(currentIndex - 1, 0))
        switcher.setEntries(entries, focus: focus)
        for entry in entries {
            switcher.setPicture(thumbnails.image(for: entry.id), for: entry.id)
        }
        // A page a swipe has just landed on has not drawn yet: its picture shows.
        let live = hasSwiped ? nil : currentID.flatMap { _ in pageContainer.snapshotView(afterScreenUpdates: false) }
        if let currentID, let live {
            live.frame = view.bounds
            switcher.setLivePicture(live, for: currentID)
        }
        // The bar stays: its controls change over the switcher.
        view.insertSubview(switcher, belowSubview: bar.edgeBlur)
        self.switcher = switcher
        isAnimatingSwitcher = true
        setNeedsStatusBarAppearanceUpdate()
        if usesTabGrid || pinchCenter != nil {
            if pinchCenter == nil { setBackdropDark(true, blendsColors: true) }
            pageContainer.isHidden = true
            view.layoutIfNeeded()
            switcher.layoutIfNeeded()
            switcher.beginPageZoom(at: currentIndex, followsFinger: pinchCenter != nil)
            switcher.updatePageZoom(0)
            if let pinchCenter {
                // It leaves the way it looks, and takes the switcher's look out of sight. A quick pinch is over by
                // then, and the bar only changes its buttons.
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) { [weak self, weak switcher] in
                    guard let self, let switcher, self.switcher === switcher,
                          case .page = tabPinch?.origin else { return }
                    UIView.animate(
                        withDuration: 0.1,
                        delay: 0,
                        options: [.allowUserInteraction, .beginFromCurrentState],
                    ) {
                        self.bar.alpha = 0
                    } completion: { finished in
                        if finished, self.tabPinch != nil { self.setBackdropDark(true) }
                    }
                }
                tabPinch = .init(origin: .page(index: currentIndex, count: entries.count), start: pinchCenter)
                tabPinch?.isDrag = isDrag
            } else if UIAccessibility.isReduceMotionEnabled {
                settlePageZoom(switcher, from: currentIndex, to: nil)
            } else {
                switcher.afterFirstGridFrame { [weak self, weak switcher] in
                    guard let self, let switcher, self.switcher === switcher else { return }
                    settlePageZoom(switcher, from: currentIndex, to: nil)
                }
            }
            return
        }
        // The tabs' cards take the place of the stack's pictures, hidden
        // before the bar's crossfade pictures it; a blank card fades with the bar.
        let slots = stackSlots(around: currentID, in: entries.map(\.id))
        hideStackCards(under: Set(slots.values))

        // The page's card is the page from here on: no copy of it stays
        // behind to fade, and the switcher's backdrop shows around it at once.
        pageContainer.isHidden = true
        // Laid out now, so no layout pass before the flight starts puts the
        // cards where they land.
        view.layoutIfNeeded()
        switcher.layoutIfNeeded()
        var flying = [(card: BrowserMobileTabSwitcherView.Card, slot: Int, isOlder: Bool)]()
        for (index, entry) in entries.enumerated() {
            guard let card = switcher.card(for: entry.id) else { continue }
            let frame = switcher.cardFrame(index: index, position: focus)
            if entry.id == currentID {
                // The page itself shrinks from full screen into its card.
                card.bounds.size = view.bounds.size
                card.center = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
                card.titleAlpha = 0
                card.layoutIfNeeded()
            } else {
                // The stack's two cards are these cards, small; the rest come from behind them.
                let slot = slots[entry.id] ?? Self.hiddenStackSlot
                let pose = stackPose(slot: slot, width: frame.width)
                card.bounds.size = pose.size
                card.center = pose.center
                card.transform = pose.transform
                card.titleAlpha = 0
                // As bright as the stack's picture it stands in for, and as
                // flat.
                card.depthDim = 0
                card.setShadowShown(false)
                card.alpha = slot < Self.hiddenStackSlot ? 1 : 0
                card.layoutIfNeeded()
                flying.append((card, slot, index < currentIndex))
            }
        }
        let flight = makeSwitcherFlight()
        // Tabs before the page fly under it: the page stays under the bar,
        // so they are hidden where it covers them, through a hole that moves
        // with it in the same animation.
        let under = UIView(frame: flight.bounds)
        flight.addSubview(under)
        let over = UIView(frame: flight.bounds)
        flight.addSubview(over)
        let ordered = flying.sorted { $0.slot > $1.slot }
        switcher.lift(ordered.filter(\.isOlder).map(\.card), into: under)
        switcher.lift(ordered.filter { !$0.isOlder }.map(\.card), into: over)
        let page = currentID.flatMap { switcher.card(for: $0) }
        let hole = page.map { makeFlightHole(in: under, around: $0, showingBelow: stackFlightLine) }.map {
            (ring: $0, host: under)
        }
        flightHole = hole
        // The cards go on screen first, standing in for the stack's pictures
        // and the page, and move from the next pass on: started at once, the
        // first frames would pass while the new cards are drawn, and the
        // bar's crossfade would start from the stack's pictures over them.
        DispatchQueue.main.async { [weak self] in
            guard let self, self.switcher === switcher else { return }
            flySwitcherOpen(switcher, entries: entries, currentID: currentID, page: page, hole: hole)
        }
    }

    /// The bar turns dark, the page drops into its card and the other cards
    /// grow out of the stack.
    private func flySwitcherOpen(
        _ switcher: BrowserMobileTabSwitcherView, entries: [BrowserMobileTabSwitcherView.Entry], currentID: String?,
        page: BrowserMobileTabSwitcherView.Card?, hole: (ring: UIView, host: UIView)?,
    ) {
        switcherRun += 1
        let run = switcherRun
        isOpeningSwitcher = true
        setBackdropDark(true, blendsColors: true)
        // The bar's material fades out as its controls crossfade.
        UIView.browserSpring(springDuration: 0.2, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction,
        ]) {
            self.bar.setShowsSwitcherControls(true)
        }
        UIView.animate(withDuration: 0.15, delay: 0, options: [.allowUserInteraction]) {
            for card in entries.compactMap({ switcher.card(for: $0.id) }) where card.alpha == 0 {
                card.alpha = 1
            }
        }
        // The page drops into its card at once, slowing down as it lands;
        // the other cards take a little longer to grow out of the stack.
        UIView.browserSpring(springDuration: 0.18, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction,
        ]) {
            switcher.layoutCards { $0 == currentID }
            page?.layoutIfNeeded()
            if let hole, let page {
                self.placeFlightHole(hole.ring, in: hole.host, around: page)
            }
        }
        UIView.browserSpring(springDuration: 0.26, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction,
        ]) {
            let others = entries.filter { $0.id != currentID }.compactMap { switcher.card(for: $0.id) }
            for card in others {
                card.transform = .identity
                card.setShadowShown(true)
            }
            switcher.layoutCards { $0 != currentID }
            for card in others {
                card.layoutIfNeeded()
            }
        } completion: { _ in
            guard self.switcherRun == run else { return }
            self.isOpeningSwitcher = false
            switcher.restoreLiftedCards()
            self.hideStackCards(under: [])
            self.removeSwitcherFlight()
            self.isAnimatingSwitcher = false
            self.refreshSwitcherEntries()
        }
    }

    private func switcherMenu(id: String, source: UIView) -> UIMenu? {
        guard let tab = workspace.tabs.first(where: { $0.id == id }) else { return nil }
        let isPinned = workspace.isTabPinned(id: id)
        let pin = UIAction(
            title: isPinned ? String(mobile: "Unpin Tab") : String(mobile: "Pin Tab"),
            image: UIImage(systemName: isPinned ? "pin.slash" : "pin"),
        ) { [weak self] _ in
            self?.switcher?.afterMenu {
                self?.changingSwitcher { self?.workspace.setTabPinned(!isPinned, id: id) }
            }
        }
        var actions = [UIMenuElement]()
        if let url = BrowserMobileSession.tabURL(tab.urlString), url.scheme != "about" {
            if !tab.isPrivate, tab.fileName == nil, let document = workspace.profileDocument {
                let space = workspace.selectedSpaceID ?? workspace.spaces.first?.id
                let saved = document.snapshot
                    .tabs
                    .filter { $0.urlString == tab.urlString && $0.placement != .temporary }
                let pinned = saved.first { $0.spaceID == space && $0.placement == .spacePinned }?.id
                actions.append(UIAction(
                    title: pinned == nil ? String(mobile: "Pin to Space") : String(mobile: "Unpin from Space"),
                    image: UIImage(systemName: pinned == nil ? "square.stack" : "square.stack.fill"),
                ) { [weak self] _ in
                    if let pinned {
                        document.removeTab(id: pinned)
                    } else if self?.workspace.spaces.isEmpty == true {
                        self?.offerSpaces()
                    } else {
                        self?.workspace.pinTab(id: id, spaceID: space)
                    }
                })
            }
            if tab.chatID == nil {
                actions.append(
                    UIAction(
                        title: String(mobile: "Share"),
                        image: UIImage(systemName: "square.and.arrow.up"),
                    ) { [
                        weak self,
                        weak source,
                    ] _ in
                        self?.sharePage(from: source, tab: id)
                    },
                )
            }
            if tab.chatID == nil, tab.fileName == nil {
                actions.append(UIAction(title: String(mobile: "Copy Link"), image: UIImage(systemName: "link")) { _ in
                    UIPasteboard.general.url = url
                })
            }
        }
        actions.append(UIAction(
            title: BrowserStrings.menuDuplicateTab,
            image: UIImage(systemName: "plus.square.on.square"),
        ) { [weak self] _ in
            guard let self, let switcher else { return }
            let before = workspace.selectedTabID
            workspace.duplicateTab(id: id)
            guard let newID = workspace.selectedTabID, newID != before else { return }
            refreshSwitcherEntries()
            switcher.setPicture(thumbnails.image(for: id), for: newID)
            closeSwitcher(opening: newID)
        })
        var closing = [UIMenuElement]()
        closing.append(UIAction(
            title: String(mobile: "Close Tab"),
            image: UIImage(systemName: "xmark"),
            attributes: .destructive,
        ) { [weak self] _ in
            self?.switcher?.requestClose(id)
        })
        if !workspace.closableTabs(besides: id).isEmpty {
            closing.append(UIAction(
                title: String(mobile: "Close Other Tabs"),
                image: UIImage(systemName: "xmark.rectangle"),
                attributes: .destructive,
            ) { [weak self] _ in
                self?.switcher?.afterMenu { self?.closeOtherTabs(id: id) }
            })
            closing.append(UIAction(
                title: String(mobile: "Close All Tabs"),
                image: UIImage(systemName: "xmark.circle"),
                attributes: .destructive,
            ) { [weak self] _ in
                self?.switcher?.afterMenu { self?.closeAllTabs(from: id) }
            })
        }
        var groups: [UIMenuElement] = [UIMenu(options: .displayInline, children: [pin])]
        groups.append(UIMenu(options: .displayInline, children: actions))
        groups.append(UIMenu(options: .displayInline, children: closing))
        return UIMenu(children: groups)
    }

    private func wireSwitcher(_ switcher: BrowserMobileTabSwitcherView) {
        switcher.menuForTab = { [weak self] id, source in self?.switcherMenu(id: id, source: source) }
        switcher.onOpen = { [weak self] id in self?.closeSwitcher(opening: id) }
        switcher.onClose = { [weak self] id in
            guard let self else { return }
            reviewTask?.cancel()
            let isArchived = closeTabs([id]) { workspace.closeTabs(ids: [id]) }
            if isArchived, mode == .switcher { requestReviewAfterPause() }
        }
        switcher.pictureForTab = { [weak self] in self?.thumbnails.image(for: $0) }
        switcher.onMove = { [weak self] id, other, isPinned in
            self?.changingSwitcher { self?.workspace.moveTab(id: id, before: other, isPinned: isPinned) }
        }
        switcher.onMoveEnd = { [weak self] in
            guard let self, mode == .switcher, !isAnimatingSwitcher else { return }
            refreshSwitcherEntries()
        }
        switcher.onDismiss = { [weak self] in self?.returnFromSwitcher() }
        switcher.passesTouch = { [weak self] in self?.passTouchToPage(isSamePlace: $0) == true }
        switcher.onTake = { [weak self] in self?.takeOpeningSwitcher() }
    }

    private func closeOtherTabs(id: String) {
        reviewTask?.cancel()
        changingSwitcher {
            closeTabs(workspace.closableTabs(besides: id)) { workspace.closeOtherTabs(id: id) }
        }
    }

    private func closeAllTabs(from id: String) {
        reviewTask?.cancel()
        let ids = workspace.closableTabs(besides: id) + [id]
        let close = { @MainActor [weak self] in
            guard let self else { return }
            changingSwitcher { self.closeTabs(ids) { self.workspace.closeAllTabs(from: id) } }
        }
        guard let switcher, Set(ids).isSuperset(of: switcher.entries.map(\.id)) else { return close() }
        // Nothing stays: the cards fade before the switcher goes.
        switcher.fadeOutAll(completion: close)
    }

    /// Closes tabs with `close` and offers to bring back several that went to
    /// the Archive; one goes there quietly. Returns whether any did.
    @discardableResult private func closeTabs(_ ids: [String], close: () -> BrowserMobileClosedTabs?) -> Bool {
        let pictures = ids.reduce(into: [String: UIImage]()) { $0[$1] = thumbnails.image(for: $1) }
        let closed = close()
        if mode == .switcher, workspace.switcherTabs.isEmpty {
            closeSwitcherInstantly()
            openSearch(text: "", replacesPage: false)
        }
        guard let closed else { return false }
        guard closed.archived.count > 1 else { return true }
        undoToast = showToast(
            String(mobile: "Tabs Closed"),
            action: .init(title: BrowserStrings.contextUndo) { [weak self] in
                self?.reopen(closed, pictures: pictures)
            },
        )
        return true
    }

    /// Undo: the tabs come back in their places, and the page that showed
    /// before shows again.
    private func reopen(_ closed: BrowserMobileClosedTabs, pictures: [String: UIImage]) {
        reviewTask?.cancel()
        changingSwitcher {
            for (oldID, id) in workspace.restoreClosedTabs(closed) {
                if let picture = pictures[oldID] { thumbnails.store(picture, for: id) }
            }
        }
        // Closing every tab opened search over the empty window.
        if mode == .search, workspace.selectedTab?.urlString != "about:blank" { closePanel() }
    }

    /// Wait for a pause between closing regular tabs. Never interrupt a page or a search.
    private func requestReviewAfterPause() {
        reviewTask = Task { [weak self] in
            try? await Task.browserSleep(for: .seconds(2))
            guard !Task.isCancelled, let self, mode == .switcher, !isAnimatingSwitcher,
                  presentedViewController == nil, !workspace.isIncognito, workspace.selectedTab?.isPrivate == false,
                  let window = viewIfLoaded?.window, window.isKeyWindow,
                  let scene = window.windowScene, scene.activationState == .foregroundActive,
                  BrowserMobileReview().claimRequest() else { return }
            if #available(iOS 16,*) { AppStore.requestReview(in: scene) }
            else { SKStoreReviewController.requestReview(in: scene) }
        }
    }

    /// The chosen card grows to fill the screen, then the page takes its
    /// place. Choosing the open tab sends the other cards back into the tab
    /// stack, the way they came; choosing another zooms the row around it,
    /// so the others slide out past the sides.
    private func closeSwitcher(opening id: String) {
        takeOpeningSwitcher()
        guard let switcher, mode == .switcher, !isAnimatingSwitcher, let card = switcher.card(for: id) else { return }
        isAnimatingSwitcher = true
        switcherRun += 1
        let run = switcherRun
        if switcher.isGrid, let index = switcher.entries.firstIndex(where: { $0.id == id }) {
            switcher.beginPageZoom(at: index)
            switcher.placeZoomInSelector()
            settlePageZoom(switcher, from: index, to: index)
            return
        }
        let wasOpen = id == workspace.selectedTabID
        if !wasOpen {
            workspace.selectTab(id: id)
        }
        matchBackdrop(toPictureOf: id)
        isLeavingSwitcher = true
        setNeedsStatusBarAppearanceUpdate()
        card.superview?.bringSubviewToFront(card)
        card.titleAlpha = 0
        guard wasOpen else {
            zoomRow(of: switcher, into: card, keeping: id)
            return
        }
        let (others, hole) = liftIntoStackFlight(switcher, keeping: id)
        showPageControls(in: 0.1)
        UIView.browserSpring(springDuration: 0.26, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction,
        ]) {
            card.bounds.size = self.view.bounds.size
            card.center = CGPoint(x: self.view.bounds.midX, y: self.view.bounds.midY)
            card.depthDim = 0
            card.layoutIfNeeded()
            if let hole { self.placeFlightHole(hole.ring, in: hole.host, around: card) }
            self.flyIntoStack(others)
        } completion: { _ in
            self.landInStack(run)
        }
        fadeHiddenStackCards(others)
    }

    /// Grows `card` to fill the screen and the rest of the row with it, as
    /// if the camera moved in on it.
    private func zoomRow(
        of switcher: BrowserMobileTabSwitcherView, into card: BrowserMobileTabSwitcherView.Card, keeping id: String,
    ) {
        let scale = view.bounds.width / max(card.frame.width, 1)
        let from = card.center
        let to = CGPoint(x: view.bounds.midX, y: view.bounds.midY)
        let others = switcher.entries.compactMap { $0.id == id ? nil : switcher.card(for: $0.id) }
        let run = switcherRun
        updateTabStack()
        hideStackCards(under: [])
        showPageControls(in: 0.1)
        UIView.browserSpring(springDuration: 0.26, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
            .allowUserInteraction,
        ]) {
            card.bounds.size = self.view.bounds.size
            card.center = to
            card.depthDim = 0
            card.layoutIfNeeded()
            for other in others {
                other.titleAlpha = 0
                other.center = CGPoint(
                    x: to.x + (other.center.x - from.x) * scale, y: to.y + (other.center.y - from.y) * scale,
                )
                other.transform = other.transform.scaledBy(x: scale, y: scale)
            }
        } completion: { _ in
            self.landInStack(run)
        }
    }

    /// A tap between the cards: the open tab grows back to full screen while
    /// the others fly into the tab stack, the way they came.
    private func returnFromSwitcher() {
        takeOpeningSwitcher()
        // With the last card on its way out there is no page to go to: search comes up in a moment.
        guard let switcher, mode == .switcher, !isAnimatingSwitcher, switcher.closingID == nil else { return }
        let selected = workspace.selectedTabID.flatMap { switcher.card(for: $0) == nil ? nil : $0 }
        guard let id = selected ?? switcher.entries.last?.id, let card = switcher.card(for: id) else {
            finishSwitcher()
            return
        }
        if switcher.isGrid {
            closeSwitcher(opening: id)
            return
        }
        isAnimatingSwitcher = true
        switcherRun += 1
        let run = switcherRun
        if id != workspace.selectedTabID {
            workspace.selectTab(id: id)
        }
        matchBackdrop(toPictureOf: id)
        isLeavingSwitcher = true
        setNeedsStatusBarAppearanceUpdate()
        card.superview?.bringSubviewToFront(card)
        let (others, hole) = liftIntoStackFlight(switcher, keeping: id)
        view.layoutIfNeeded()
        // Lifting the cards and redrawing the stack make a heavy commit; the
        // flight starts on the next pass so it keeps its first frames.
        DispatchQueue.main.async { [self] in
            guard switcherRun == run else { return }
            UIView.browserSpring(springDuration: 0.26, bounce: 0, initialSpringVelocity: 0, delay: 0, options: [
                .allowUserInteraction,
            ]) {
                card.titleAlpha = 0
                card.bounds.size = self.view.bounds.size
                card.center = CGPoint(x: self.view.bounds.midX, y: self.view.bounds.midY)
                card.depthDim = 0
                card.layoutIfNeeded()
                if let hole { self.placeFlightHole(hole.ring, in: hole.host, around: card) }
                self.flyIntoStack(others)
            } completion: { _ in
                self.landInStack(run)
            }
            fadeHiddenStackCards(others)
            showPageControls(in: 0.15)
        }
    }

    /// The bar takes touches meanwhile, so the tabs can be asked for again at once.
    private func showPageControls(in duration: TimeInterval) {
        UIView.animate(withDuration: duration, delay: 0, options: [.allowUserInteraction]) {
            self.bar.setShowsSwitcherControls(false)
        }
    }

    /// Which of the tab stack's cards each tab is when `selectedID` is open:
    /// 0 the front, 1 the back, `hiddenStackSlot` behind them.
    private func stackSlots(around selectedID: String?, in ids: [String]) -> [String: Int] {
        var slots = [String: Int]()
        for (rank, id) in ids.filter({ $0 != selectedID }).reversed().enumerated() {
            slots[id] = min(rank, Self.hiddenStackSlot)
        }
        return slots
    }

    /// A switcher card `width` points wide placed as one of the tab stack's
    /// cards: its size before the transform and where it sits in the view.
    private func stackPose(slot: Int, width: CGFloat) -> (
        center: CGPoint, size: CGSize, transform: CGAffineTransform,
    ) {
        let stack = BrowserMobileTabStackButton.self
        let isFront = slot == 0
        // A press leaves the stack shrunk; its cards are where it shows them.
        let pressed = (bar.tabStack.layer.presentation() ?? bar.tabStack.layer).affineTransform().a
            * bar.tabStack.cardScale
        let offset = isFront ? stack.frontOffset : stack.backOffset
        let center = bar.convert(bar.middle(of: bar.tabStack), to: view)
        let scale = stack.cardSize.width * pressed / max(width, 1)
        return (
            CGPoint(x: center.x + offset.x * pressed, y: center.y + offset.y * pressed),
            CGSize(width: width, height: width * stack.cardSize.height / stack.cardSize.width),
            CGAffineTransform(rotationAngle: isFront ? stack.frontAngle : stack.backAngle).scaledBy(x: scale, y: scale),
        )
    }

    private func makeSwitcherFlight() -> UIView {
        removeSwitcherFlight()
        let flight = UIView(frame: view.bounds)
        flight.isUserInteractionEnabled = false
        view.insertSubview(flight, aboveSubview: bar)
        switcherFlight = flight
        return flight
    }

    private func removeSwitcherFlight() {
        switcherFlight?.removeFromSuperview()
        switcherFlight = nil
        flightHole = nil
    }

    /// Masks `host` with a hole the shape of `card`, so what flies in it is
    /// hidden where the card covers it, except below `line`, where it shows
    /// over the card. Move the hole with `placeFlightHole` in the card's own
    /// animation.
    private func makeFlightHole(in host: UIView, around card: UIView, showingBelow line: CGFloat) -> UIView {
        let mask = UIView(frame: host.bounds)
        let ring = UIView()
        ring.layer.borderColor = UIColor.black.cgColor
        ring.layer.cornerCurve = .continuous
        mask.addSubview(ring)
        let below = UIView(frame: CGRect(
            x: 0, y: line, width: host.bounds.width, height: max(host.bounds.height - line, 0),
        ))
        below.backgroundColor = .black
        mask.addSubview(below)
        host.mask = mask
        placeFlightHole(ring, in: host, around: card)
        return ring
    }

    /// The hole is the inside of a ring reaching past the screen: its inner
    /// edge is the card's rounded outline.
    private func placeFlightHole(_ ring: UIView, in host: UIView, around card: UIView) {
        guard let superview = card.superview else { return }
        let frame = superview.convert(card.frame, to: host)
        let reach = max(view.bounds.width, view.bounds.height) * 2
        ring.frame = frame.insetBy(dx: -reach, dy: -reach)
        ring.layer.borderWidth = reach
        ring.layer.cornerRadius = BrowserMobileTabSwitcherView.cornerRadius + reach
    }

    /// Lifts the cards other than `id`'s over the bar for their flight into
    /// the stack, which shows the tabs it will have, but not where they land.
    /// Tabs before `id`'s fly under its card, the way they came out, and come
    /// out over it at the bar: move the hole with `placeFlightHole` in the
    /// card's animation.
    private func liftIntoStackFlight(
        _ switcher: BrowserMobileTabSwitcherView, keeping id: String,
    ) -> (cards: [(card: BrowserMobileTabSwitcherView.Card, slot: Int)], hole: (ring: UIView, host: UIView)?) {
        let ids = switcher.entries.map(\.id)
        let slots = stackSlots(around: id, in: ids)
        updateTabStack()
        hideStackCards(under: Set(slots.values))
        let keptIndex = ids.firstIndex(of: id) ?? ids.count
        let others = ids.enumerated()
            .compactMap { index, entryID in
                slots[entryID].flatMap { slot in
                    switcher.card(for: entryID).map { (card: $0, slot: slot, isOlder: index < keptIndex) }
                }
            }
            .sorted { $0.slot > $1.slot }
        let flight = makeSwitcherFlight()
        let under = UIView(frame: flight.bounds)
        flight.addSubview(under)
        let over = UIView(frame: flight.bounds)
        flight.addSubview(over)
        switcher.lift(others.filter(\.isOlder).map(\.card), into: under)
        switcher.lift(others.filter { !$0.isOlder }.map(\.card), into: over)
        let hole = switcher.card(for: id).map {
            (ring: makeFlightHole(in: under, around: $0, showingBelow: stackFlightLine), host: under)
        }
        flightHole = hole
        return (others.map { ($0.card, $0.slot) }, hole)
    }

    /// Hides the stack's pictures that switcher cards stand in for.
    private func hideStackCards(under slots: Set<Int>) {
        bar.tabStack.front.alpha = slots.contains(0) ? 0 : 1
        bar.tabStack.back.alpha = slots.contains(1) ? 0 : 1
    }

    /// The flown cards have landed: the stack shows its pictures under them,
    /// and once it has drawn so, the switcher goes. A crossfade of the bar
    /// starting then pictures the stack whole.
    private func landInStack(_ run: Int) {
        guard switcherRun == run else { return }
        hideStackCards(under: [])
        DispatchQueue.main.async { [weak self] in
            guard let self, switcherRun == run else { return }
            finishSwitcher()
        }
    }

    /// Call inside an animation: each card shrinks onto its card of the stack.
    private func flyIntoStack(_ cards: [(card: BrowserMobileTabSwitcherView.Card, slot: Int)]) {
        for (card, slot) in cards {
            let pose = stackPose(slot: slot, width: card.bounds.width)
            card.titleAlpha = 0
            card.depthDim = 0
            card.setShadowShown(false)
            card.bounds.size = pose.size
            card.center = pose.center
            card.transform = pose.transform
            card.layoutIfNeeded()
        }
    }

    /// The cards the stack does not show fade as they go behind its back card.
    private func fadeHiddenStackCards(_ cards: [(card: BrowserMobileTabSwitcherView.Card, slot: Int)]) {
        UIView.animate(withDuration: 0.12, delay: 0.1, options: [.allowUserInteraction]) {
            for (card, slot) in cards where slot >= Self.hiddenStackSlot {
                card.alpha = 0
            }
        }
    }

    /// A finger comes down while the chosen card grows: the page gets it.
    private func passTouchToPage(isSamePlace: Bool) -> Bool {
        guard mode == .switcher, isLeavingSwitcher, !isSamePlace
            || CACurrentMediaTime() - leavingSwitcherSince > Self.cardPassesTouches else { return false }
        finishSwitcher(fades: true)
        return true
    }

    /// `fades`: the cards are not quite there, and go in a fade and not in one frame.
    private func finishSwitcher(fades: Bool = false) {
        let id = workspace.selectedTabID
        // The page that was live before the switcher opened needs no cover.
        let picture = id.flatMap { switcher?.card(for: $0)?.livePicture == nil ? pagePicture(for: $0) : nil }
        switcherRun += 1
        isOpeningSwitcher = false
        pageZoomAnimator?.stopAnimation(true)
        pageZoomAnimator = nil
        tabPinch = nil
        bar.alpha = 1
        if fades, let switcher {
            let leaving = [switcher, switcherFlight].compactMap(\.self)
            leaving.forEach { $0.isUserInteractionEnabled = false }
            UIView.animate(withDuration: 0.08, delay: 0, options: [.allowUserInteraction]) {
                leaving.forEach { $0.alpha = 0 }
            } completion: { _ in
                leaving.forEach { $0.removeFromSuperview() }
            }
            switcherFlight = nil
        } else { switcher?.removeFromSuperview() }
        switcher = nil
        isLeavingSwitcher = false
        removeSwitcherFlight()
        pageContainer.isHidden = showsHome
        hideStackCards(under: [])
        isAnimatingSwitcher = false
        mode = .browsing
        bar.setShowsSwitcherControls(false)
        // The picture covers the page before the page's colors are read.
        if let id, let picture {
            coverWhileLoading(id, with: picture)
        }
        setNeedsStatusBarAppearanceUpdate()
        render()
    }

    private func closeSwitcherInstantly() {
        guard switcher != nil else { return }
        finishSwitcher()
    }

    /// UIKit shows no sheet while the last one is still on its way out: one asked for then comes right after it.
    private func hasRoomForSheet(_ askAgain: @escaping @MainActor () -> Void) -> Bool {
        guard let presented = presentedViewController else { return true }
        guard presented.isBeingDismissed, let coordinator = presented.transitionCoordinator else { return false }
        coordinator.animate(alongsideTransition: nil) { [weak self] context in
            guard !context.isCancelled else { return }
            DispatchQueue.main.async {
                if self?.presentedViewController == nil { askAgain() }
            }
        }
        return false
    }

    private func showSpaces() {
        guard hasRoomForSheet({ [weak self] in self?.showSpaces() }) else { return }
        let controller = BrowserMobileTabsViewController(workspace: workspace)
        controller.didSelectTab = { [weak self, weak controller] in
            controller?.dismiss(animated: true)
            guard let self, let id = workspace.selectedTabID else { return }
            refreshSwitcherEntries()
            closeSwitcher(opening: id)
        }
        // The system Close item always draws a separate glass circle.
        // A regular bar item can share the actions button's background.
        let close = UIBarButtonItem(
            image: UIImage(systemName: "xmark"),
            primaryAction: UIAction { [weak controller] _ in controller?.dismiss(animated: true) },
        )
        close.accessibilityLabel = String(mobile: "Close")
        close.accessibilityIdentifier = "browser.spaces.close"
        if #available(iOS 27.1, *) { close.axisBehavior = .horizontalOnly }
        controller.navigationItem.rightBarButtonItem = close
        let navigation = BrowserMobileNavigationController(rootViewController: controller)
        navigation.overrideUserInterfaceStyle = .dark
        navigation.sheetPresentationController?.detents = [.large()]
        navigation.sheetPresentationController?.preferredCornerRadius = 40
        navigation.view.backgroundColor = BrowserMobileTabsViewController.phoneSheetColor
        presentedTabs = controller
        // The tab stack goes along with its circle, as the Spaces button's symbol does.
        bar.seat()
        grow(navigation, from: bar.glass.leading)
        present(navigation, animated: true)
    }

    /// Out of the floating bar a sheet grows from the glass circle that opened it, and folds back into it.
    private func grow(_ sheet: UIViewController, from source: UIView?) {
        guard #available(iOS 26, *), bar.style.isFloating, bar.glass.isLiquid, let source else { return }
        let options = UIViewController.Transition.ZoomOptions()
        // Its own way to put the sheet away, a swipe to the side too, would win over the swipe back on an inner page.
        options.interactiveDismissShouldBegin = { [weak sheet] context in
            guard context.willBegin else { return false }
            guard let stack = sheet as? UINavigationController else { return true }
            return stack.viewControllers.count < 2 && stack.transitionCoordinator == nil
                || abs(context.velocity.dy) > abs(context.velocity.dx)
        }
        sheet.preferredTransition = .zoom(options: options) { _ in source }
    }

    /// Settings over the switcher or the page menu.
    private func showSettings() {
        guard hasRoomForSheet({ [weak self] in self?.showSettings() }) else { return }
        presentSettings(opening: nil, from: self, source: mode == .pageMenu ? nil : bar.glass.trailing)
    }

    /// Opens Settings on an extension's page, over the extension's own page the link was in. Settings, or the list of
    /// extensions, that are open already with the extension's options over them come back to the front.
    private func showExtensionSettings(id: String?) {
        var presenter: UIViewController = self
        while let presented = presenter.presentedViewController, !presented.isBeingDismissed {
            presenter = presented
            guard let navigation = presented as? UINavigationController else { continue }
            if let settings = navigation.viewControllers.first as? BrowserMobilePhoneSettingsViewController {
                settings.show(.extensions(id: id), animated: false)
            } else if #available(iOS 18.4, *),
                      let list = navigation.viewControllers.first as? BrowserMobileExtensionsViewController
            {
                list.show(id: id, animated: false)
            } else {
                continue
            }
            if presented.presentedViewController != nil { presented.dismiss(animated: true) }
            return
        }
        presentSettings(opening: .extensions(id: id), from: presenter)
    }

    private func presentSettings(
        opening page: BrowserMobilePhoneSettingsViewController.Page?, from presenter: UIViewController,
        source: UIView? = nil,
    ) {
        let controller = BrowserMobilePhoneSettingsViewController(workspace: workspace)
        controller.didRestoreFromArchive = { [weak self] in self?.showTabOpenedOverPanel() }
        // A store link opens its tab over the switcher or the page menu Settings came from.
        controller.didOpenTab = controller.didRestoreFromArchive
        let navigation = BrowserMobileNavigationController(rootViewController: controller)
        navigation.overrideUserInterfaceStyle = .dark
        navigation.sheetPresentationController?.preferredCornerRadius = 36
        if let page { controller.show(page, animated: false) }
        grow(navigation, from: source)
        presenter.present(navigation, animated: true)
    }

    private func showDownloadsOverPageMenu() {
        guard let downloads = workspace.downloads else { return }
        let controller = BrowserMobileDownloadsViewController(downloads: downloads)
        controller.workspace = workspace
        controller.didOpenTab = { [weak self] in self?.showTabOpenedOverPanel() }
        presentOverPageMenu(controller)
    }

    private func showExtensionsOverPageMenu() {
        guard #available(iOS 18.4, *) else { return }
        let controller = BrowserMobileExtensionsViewController()
        controller.openURL = { [weak self] url in
            self?.dismiss(animated: true) { [weak self] in
                self?.workspace.openLinkInNewTab(url, inBackground: false)
                self?.showTabOpenedOverPanel()
            }
        }
        let done = UIBarButtonItem(systemItem: .done, primaryAction: UIAction { [weak self] _ in
            self?.dismiss(animated: true)
        })
        done.accessibilityLabel = String(mobile: "Done")
        done.accessibilityIdentifier = "browser.extensions.done"
        controller.navigationItem.rightBarButtonItem = done
        presentOverPageMenu(controller)
    }

    /// Opens a sheet of its own; closing it, or the back swipe, leads back to the menu.
    private func presentOverPageMenu(_ controller: UIViewController) {
        guard presentedViewController == nil else { return }
        let sheet = BrowserMobilePageMenuSheet(rootViewController: controller)
        // On iPad the second of two quick taps lands beside the sheet, and would close it as it comes up.
        sheet.isModalInPresentation = true
        present(sheet, animated: true) { [weak sheet] in sheet?.isModalInPresentation = false }
    }

    /// Shows the tab a sheet opened, over the switcher or the page menu the sheet came from.
    private func showTabOpenedOverPanel() {
        guard let id = workspace.selectedTabID else { return }
        if mode == .pageMenu { closePanel() }
        refreshSwitcherEntries()
        closeSwitcher(opening: id)
    }

    @objc private func moreHeld(_ gesture: UILongPressGestureRecognizer) {
        guard gesture.state == .began, mode == .browsing, presentedViewController == nil else { return }
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        bar.moreButton.cancelTracking(with: nil)
        sharePage(from: bar.moreButton)
    }

    @objc private func plusHeld(_ gesture: UILongPressGestureRecognizer) {
        guard gesture.state == .began, mode == .browsing else { return }
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        bar.plusButton.cancelTracking(with: nil)
        startVoiceAssistant()
    }

    /// The screen dims, the bar fades and the assistant listens; it knows
    /// the page on screen.
    private func startVoiceAssistant() {
        guard voiceAssistant == nil else { return }
        closeTip()
        let assistant = BrowserMobileVoiceAssistant()
        let isPrivate = workspace.selectedTab?.isPrivate == true
        let overlay = BrowserMobileVoiceAssistantView(frame: view.bounds)
        overlay.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(overlay)
        overlay.layoutIfNeeded()
        overlay.present()
        UIView.animate(withDuration: 0.2, delay: 0, options: [.allowUserInteraction]) { self.bar.alpha = 0 }
        voiceAssistant = assistant
        voiceAssistantView = overlay
        overlay.onDismiss = { [weak self] in self?.endVoiceAssistant() }
        assistant.onPhase = { [weak overlay] phase in overlay?.setPhase(phase) }
        assistant.onText = { [weak overlay] text in overlay?.setText(text) }
        assistant.onLevel = { [weak overlay] level in overlay?.setLevel(level) }
        assistant.onFinish = { [weak self] in self?.endVoiceAssistant() }
        assistant.onSearch = { [weak self] question in
            self?.endVoiceAssistant()
            if isPrivate {
                self?.workspace.submitInNewPrivateTab(question)
            } else {
                self?.workspace.submitInNewTab(question)
            }
        }
        let language = BrowserMobileVoiceSearchLanguages.language(keyboard: nil)
        guard let tab = workspace.selectedTab, tab.urlString != "about:blank" else {
            assistant.start(page: nil, language: language)
            return
        }
        workspace.pageText { [weak self, weak assistant] text in
            guard let self, let assistant, voiceAssistant === assistant else { return }
            assistant.start(
                page: .init(
                    title: tab.title, url: tab.urlString,
                    text: text?.texts.joined(separator: "\n") ?? "",
                ),
                language: language,
            )
        }
    }

    private func endVoiceAssistant() {
        guard let assistant = voiceAssistant else { return }
        voiceAssistant = nil
        assistant.stop()
        voiceAssistantView?.dismiss()
        voiceAssistantView = nil
        UIView.animate(withDuration: 0.2, delay: 0, options: [.allowUserInteraction]) { self.bar.alpha = 1 }
    }

    // MARK: Tips

    /// A loaded page may bring the next tip. It waits for another page while Add to OpenArc stands in its place.
    private func pageFinishedLoading(_ tab: BrowserMobileTab) {
        guard tipView == nil else { return }
        pagesSinceTip += 1
        let tips = BrowserMobileTips.all
        var index = BrowserMobileTips.nextTip(
            shown: BrowserMobileTips.shownCount(), pagesSinceTip: pagesSinceTip, count: tips.count,
        )
        var isForced = false
        #if DEBUG
            // Checks show one tip at once, OPENARC_TIP=3 the third, and
            // leave the row where it was.
            if let forced = ProcessInfo.processInfo.environment["OPENARC_TIP"].flatMap(Int.init),
               tips.indices.contains(forced - 1), !didForceTip
            {
                index = forced - 1
                isForced = true
            }
        #endif
        guard let index, mode == .browsing, voiceAssistant == nil, swipe == nil, presentedViewController == nil,
              barHidden == 0, !showsHome, !workspace.isFindInPageVisible,
              workspace.extensionEngine?.isOfferingExtension != true,
              ["http", "https"].contains(tab.state.url?.scheme?.lowercased() ?? "")
        else { return }
        #if DEBUG
            didForceTip = didForceTip || isForced
        #endif
        if !isForced { BrowserMobileTips.setShownCount(index + 1) }
        let tip = BrowserMobileTipView(tip: tips[index], index: index, count: tips.count)
        tip.onClose = { [weak self] in self?.closeTip() }
        tip.frame = view.bounds
        view.insertSubview(tip.glow, belowSubview: bar)
        // Over the material's wash, under the first control.
        bar.unseat()
        bar.background.contentView.insertSubview(tip.barGlow, belowSubview: bar.tabStack)
        view.insertSubview(tip, aboveSubview: bar)
        tipView = tip
        tipTarget = tips[index].target
        layoutTip()
        tip.layoutIfNeeded()
        tip.present()
    }

    private func layoutTip() {
        guard let tipView else { return }
        // A bar that starts to collapse takes the tip with it.
        guard barHidden == 0 else {
            closeTip()
            return
        }
        tipView.frame = view.bounds
        tipView.barFrame = bar.frame
        tipView.controlsMiddle = bar.convert(CGPoint(x: 0, y: bar.frame(of: bar.plusButton).midY), to: view).y
        // The floating bar's blur lets the glow under it through.
        tipView.barGlow.isHidden = bar.style.isFloating
        tipView.targetFrame =
            switch tipTarget {
            case .plus where bar.style.isFloating && !bar.showsAddress: bar.convert(bar.glass.address.frame, to: view)
            case .more where bar.style.isFloating: bar.convert(bar.glass.trailing.frame, to: view)
            case .tabStack where bar.style.isFloating: bar.convert(bar.glass.leading.frame, to: view)
            case .plus: bar.convert(bar.frame(of: bar.plusButton), to: view)
            case .more: bar.convert(bar.frame(of: bar.moreButton), to: view)
            case .tabStack:
                // A circle around the stack's cards.
                CGRect(origin: bar.convert(bar.middle(of: bar.tabStack), to: view), size: .zero)
                    .insetBy(dx: -Self.tipStackRingRadius, dy: -Self.tipStackRingRadius)
            case .leftEdge, nil: nil
            }
    }

    private func closeTip() {
        guard let tipView else { return }
        self.tipView = nil
        tipTarget = nil
        pagesSinceTip = 0
        tipView.dismiss()
    }

    @objc private func stackHeld(_ gesture: UILongPressGestureRecognizer) {
        guard gesture.state == .began, mode == .browsing else { return }
        UIImpactFeedbackGenerator(style: .medium).impactOccurred()
        bar.tabStack.cancelTracking(with: nil)
        showSpaces()
    }

    @objc private func findInPage() {
        guard mode == .browsing, workspace.canFindInPage else { return }
        workspace.presentFindInPage()
    }

    /// Translates the page in place, or puts its own text back.
    @available(iOS 18,*) private func toggleTranslation() {
        guard let tab = workspace.selectedTab else { return }
        if tab.state.isTranslated || translationRun?.tabID == tab.id {
            translationRun = nil
            workspace.restoreOriginalText()
            return
        }
        let tabID = tab.id
        let url = tab.state.url
        let run = UUID()
        translationRun = (run, tabID)
        // Translations arrive one by one; they stop when the page changes or
        // the original comes back.
        let isCurrent: @MainActor () -> Bool = { [weak self] in
            guard let self, translationRun?.id == run else { return false }
            guard workspace.tabs.first(where: { $0.id == tabID })?.state.url == url else {
                translationRun = nil
                return false
            }
            return true
        }
        workspace.pageText { [weak self] text in
            guard let self, isCurrent() else { return }
            guard let text else {
                translationRun = nil
                return
            }
            translator.translate(text) { [weak self] start, texts in
                guard isCurrent() else { return }
                self?.workspace.applyTranslatedText(tabID: tabID, start: start, texts: texts)
            } finish: { [weak self] error in
                guard let self, translationRun?.id == run else { return }
                translationRun = nil
                if let error {
                    showTranslationFailure(error)
                }
            }
        }
    }

    @available(iOS 18,*) private func showTranslationFailure(_ error: Error) {
        let message: String =
            switch error as? BrowserMobilePageTranslator.Failure {
            case .excluded:
                String(mobile: "You excluded this language in Translation settings.")
            case .sameLanguage(let language):
                String(mobile: "This page is already in \(language).")
            case .unsupported:
                String(mobile: "This page's language can't be translated on this device.")
            case nil:
                error.localizedDescription
            }
        // Closing the system's download sheet cancels; that needs no message.
        if (error as? CancellationError) != nil { return }
        let alert = UIAlertController(
            title: String(mobile: "Couldn't Translate"), message: message, preferredStyle: .alert,
        )
        alert.addAction(UIAlertAction(title: String(mobile: "OK"), style: .default))
        guard presentedViewController == nil else { return }
        present(alert, animated: true)
    }

    @objc private func editAddress() {
        guard mode == .browsing else { return }
        openSearch(text: Self.editableAddress(workspace.selectedTab), replacesPage: true)
    }

    private func performPendingAppLink() {
        guard let link = pendingAppLink, workspace.isReady, view.window != nil else { return }
        pendingAppLink = nil
        if presentedViewController != nil {
            dismiss(animated: false)
        }
        if link == .appIcon {
            if mode != .browsing { closePanel() }
            BrowserMobileAppIconViewController.present(from: self)
            return
        }
        if mode != .search {
            newTab()
        }
        if link == .voiceSearch {
            searchPanel.startDictation()
        }
    }

    @objc private func newTab() {
        if mode == .pageMenu { closePanel() }
        openSearch(text: "", replacesPage: false)
    }

    @objc private func closeCurrentTab() {
        guard mode == .browsing, let id = workspace.selectedTabID else { return }
        closeTabs([id]) { workspace.closeTabs(ids: [id]) }
    }

    @objc private func reload() { workspace.reload() }

    @objc private func escape() {
        switch mode {
        case .pageMenu,
             .search: closePanel()
        case .switcher:
            if let id = workspace.selectedTabID { closeSwitcher(opening: id) }
        case .browsing: workspace.dismissFindInPage()
        }
    }

    /// Search is open only with its field focused: a field that could not
    /// take focus while the app was starting or away takes it now.
    @objc private func sceneBecameActive(_ notification: Notification) {
        guard let scene = notification.object as? UIWindowScene, scene === view.window?.windowScene else { return }
        confirmingDownloads?.questions.bringToFront(ObjectIdentifier(self))
        guard mode == .search, surface != nil, searchPanel.isFieldExpanded, presentedViewController == nil,
              !searchPanel.field.isFirstResponder else { return }
        searchPanel.field.becomeFirstResponder()
    }

    @objc private func sceneEnteredBackground(_ notification: Notification) {
        guard let scene = notification.object as? UIWindowScene, scene === view.window?.windowScene else { return }
        leftSearchText = nil
        endVoiceAssistant()
    }

    @objc private func sceneBecameInactive(_ notification: Notification) {
        guard let scene = notification.object as? UIWindowScene, scene === view.window?.windowScene else { return }
        reviewTask?.cancel()
        workspace.dismissFindInPage()
        if notification.name == UIScene.didDisconnectNotification {
            confirmingDownloads?.questions.remove(ObjectIdentifier(self))
        }
        if let id = workspace.selectedTabID, mode == .browsing {
            thumbnails.capture(id, workspace: workspace, width: thumbnailWidth)
        }
    }

    // MARK: Downloads

    /// Asks before a download is written, and keeps the toasts in step with
    /// the downloads they show.
    private func updateDownloadToasts() {
        let downloads = workspace.downloads
        if confirmingDownloads !== downloads {
            confirmingDownloads?.questions.remove(ObjectIdentifier(self))
            confirmingDownloads = downloads
            toastDownloadIDs = []
            let addPasses: BrowserMobileDownloadQuestions.AddPasses = { [weak self] file in
                guard let self else { return false }
                return await BrowserMobileWallet.add(from: file, over: self)
            }
            downloads?.questions.add(
                ObjectIdentifier(self), addPasses: BrowserMobileWallet.isAvailable ? addPasses : nil,
            ) { [weak self] download, answer in
                guard let self else { return answer(false) }
                confirmDownload(download, answer: answer)
            }
        }
        let entries = downloads?.entries ?? []
        toastDownloadIDs.removeAll { id in !entries.contains { $0.id == id } }
        let shown = toastDownloadIDs.compactMap { id in entries.first { $0.id == id } }
        if isDroppingToast, shown.isEmpty { return }
        isDroppingToast = false
        guard shown != downloadToasts.downloads else { return }
        let grows = shown.count != downloadToasts.downloads.count
        let appears = downloadToasts.downloads.isEmpty && !shown.isEmpty
        downloadToasts.show(shown)
        guard grows else { return }
        downloadToasts.layer.removeAllAnimations()
        downloadToasts.transform = .identity
        downloadToasts.alpha = mode == .browsing ? 1 : 0
        layoutDownloadToasts()
        guard appears else { return }
        // The first toast rises out from under the bar once the alert has
        // gone; more stack above it at once.
        let toasts = downloadToasts
        toasts.transform = CGAffineTransform(translationX: 0, y: barFrame.maxY - toasts.frame.minY)
        UIView.browserSpring(springDuration: 0.16, bounce: 0, initialSpringVelocity: 0, delay: 0.1, options: [
            .allowUserInteraction, .beginFromCurrentState,
        ]) {
            toasts.transform = .identity
        }
    }

    /// Asks about `download` over whatever is open. Download starts it with a
    /// toast above the bar; Copy Link takes the address and drops the transfer.
    private func confirmDownload(_ download: BrowserMobileDownload, answer: @escaping @MainActor (Bool) -> Void) {
        var presenter: UIViewController = self
        while let presented = presenter.presentedViewController, !presented.isBeingDismissed {
            presenter = presented
        }
        presenter.present(Self.downloadAlert(for: download) { [weak self] choice in
            switch choice {
            case .download:
                self?.toastDownloadIDs.insert(download.id, at: 0)
                answer(true)
                self?.updateDownloadToasts()
            case .copyLink(let url):
                answer(false)
                self?.copyDownloadLink(url)
            case .cancel:
                answer(false)
            }
        }, animated: true)
    }

    private func copyDownloadLink(_ url: URL) {
        UIPasteboard.general.url = url
        UINotificationFeedbackGenerator().notificationOccurred(.success)
        BrowserMobileToast.show(
            String(mobile: "Copied URL"), in: view, barTop: view.bounds.height - expandedBarHeight,
        )
    }

    private func openDownload(_ id: UUID) {
        toastDownloadIDs.removeAll { $0 == id }
        updateDownloadToasts()
        showDownloads()
    }

    /// The cross cancels a transfer still running. The last toast slides
    /// down under the bar; with others left, it goes at once and they
    /// close the gap.
    private func closeDownloadToast(_ id: UUID) {
        let downloads = workspace.downloads
        if downloads?.entries.first(where: { $0.id == id })?.status == .downloading {
            downloads?.cancel(id: id)
        }
        guard toastDownloadIDs.count == 1, toastDownloadIDs.first == id else {
            toastDownloadIDs.removeAll { $0 == id }
            updateDownloadToasts()
            return
        }
        // Shows the cancelled state while it leaves.
        if let entry = downloads?.entries.first(where: { $0.id == id }) {
            downloadToasts.show([entry])
        }
        toastDownloadIDs = []
        isDroppingToast = true
        let toasts = downloadToasts
        let drop = barFrame.maxY - toasts.frame.minY
        UIView.animate(
            withDuration: 0.06,
            delay: 0,
            options: [.allowUserInteraction, .curveEaseIn, .beginFromCurrentState],
        ) {
            toasts.transform = CGAffineTransform(translationX: 0, y: drop)
        } completion: { [weak self] _ in
            guard let self, isDroppingToast else { return }
            isDroppingToast = false
            toasts.show([])
            toasts.transform = .identity
        }
    }

    private func showDownloads() {
        guard let downloads = workspace.downloads, presentedViewController == nil else { return }
        let controller = BrowserMobileDownloadsViewController(downloads: downloads)
        controller.workspace = workspace
        let navigation = BrowserMobileNavigationController(rootViewController: controller)
        navigation.modalPresentationStyle = .formSheet
        present(navigation, animated: true)
    }

    /// A page is shared by its address; a file goes itself.
    private func sharedItems(of tab: BrowserMobileTab) -> [Any]? {
        if let file = BrowserMobileOpenedFiles.url(tab.urlString)
            .flatMap({ BrowserMobileOpenedFiles.fileURL(for: $0) })
        {
            return [file]
        }
        guard let url = Self.webAddress(tab) else { return nil }
        return [url, workspace.sharedPage(tabID: tab.id, url: url)].compactMap(\.self)
    }

    /// The sheet grows out of `source`, the control that opened it: on an
    /// iPhone the sheet morphs from it, on an iPad its popover points at it.
    private func sharePage(from source: UIView?, tab id: String? = nil) {
        let tab = id.map { id in workspace.tabs.first { $0.id == id } } ?? workspace.selectedTab
        guard let tab, let items = sharedItems(of: tab), presentedViewController == nil else { return }
        let controller = UIActivityViewController(activityItems: items, applicationActivities: nil)
        let arrow = source == nil || source === bar.moreButton
        // The arrow alone on its circle of glass takes the whole circle along.
        let source = arrow && bar.style.isFloating ? bar.glass.trailing : source ?? bar.moreButton
        if #available(iOS 18,*) { controller.preferredTransition = .zoom { _ in source } }
        if traitCollection.horizontalSizeClass != .compact {
            if #available(iOS 16,*) { controller.popoverPresentationController?.sourceItem = source }
            else {
                controller.popoverPresentationController?.sourceView = source
                controller.popoverPresentationController?.sourceRect = source.bounds
            }
        }
        present(controller, animated: true)
    }
}

// MARK: UIGestureRecognizerDelegate

extension BrowserMobilePhoneViewController: UIGestureRecognizerDelegate {
    /// A drag from the bar to another tab. Sideways, the page turns into a
    /// card in a row with its neighbor, right to the previous tab out of the
    /// tab stack, left to the next one from the side; up from the tab stack,
    /// it pulls the previous tab out of the stack while the page shrinks
    /// into a card. Each picture rides in a card that clips and rounds it.
    fileprivate struct EdgeClosedTab {
        let archiveID: String
        /// Its place among the pinned tabs, if it was pinned.
        let pinIndex: Int?
        /// The tab that showed once it closed.
        let revealedID: String
        /// The tab it was opened from.
        let openerID: String?
    }

    @MainActor fileprivate final class BarSwipe {
        enum Kind {
            case sideways
            case up
        }

        /// What a swipe in from the screen's edge does as it lands, on a page
        /// with no history that way.
        enum EdgeAction {
            case close
            case reopen(EdgeClosedTab)
        }

        struct PulledCard {
            var center: CGPoint
            var scale: CGFloat
            var content: CGRect
            var angle: CGFloat
            var radius: CGFloat
        }

        let kind: Kind
        let fromID: String
        let toID: String?
        /// 1 when the row moves right, to the previous tab; -1 left, to the next.
        let direction: CGFloat
        let incoming: UIView
        let incomingCard: UIView
        let outgoing: UIView
        let outgoingCard: UIView
        let backdrop: UIView
        var edgeAction: EdgeAction?
        /// Past the last tab: New Tab comes out of the floating bar after the finger, and search opens out of it.
        var pullsNewTab = false
        /// Let go now, it opens search.
        var isArmed = false
        /// The page has turned into a card in the row.
        var isRow = false
        /// The finger has let go and the cards are on their way.
        var isSettling = false
        /// Ends the swipe once they are there, or at once when something else is asked for.
        var finish: (() -> Void)?
        /// The tab the swipe let go onto.
        var landedID: String?
        /// The page's card is its picture from the swipe before, which this one cut short.
        var isCarriedOn = false
        /// Where the finger is, and where it first touched.
        var finger = CGPoint.zero
        var fingerStart: CGPoint?
        /// The pulled-out card of an up swipe: where it heads and where it
        /// is, trailing the finger.
        var pullTarget: PulledCard?
        var pullNow: PulledCard?
        var pullLink: CADisplayLink?
        var pullLastTime: CFTimeInterval = 0
        /// A sideways swipe's page trails the finger: where the finger puts
        /// it, where it is and how fast it moves there, in points.
        var followTarget: CGFloat = 0
        var followNow: CGFloat = 0
        var followVelocity: CGFloat = 0
        var followLink: CADisplayLink?
        var followLastTime: CFTimeInterval = 0

        /// Whether letting go far enough lands somewhere: on the other tab,
        /// or for the only tab's close, on the home with no tab.
        var hasDestination: Bool {
            if toID != nil { return true }
            if case .close? = edgeAction { return true }
            return false
        }

        init(
            kind: Kind, fromID: String, toID: String?, direction: CGFloat,
            incoming: UIView, outgoing: UIView, outgoingCard: UIView? = nil, backdrop: UIView,
        ) {
            self.kind = kind
            self.fromID = fromID
            self.toID = toID
            self.direction = direction
            self.incoming = incoming
            self.outgoing = outgoing
            self.backdrop = backdrop
            self.incomingCard = Self.card(holding: incoming)
            self.outgoingCard = outgoingCard ?? Self.card(holding: outgoing)
        }

        private static func card(holding picture: UIView) -> UIView {
            let card = UIView(frame: picture.frame)
            card.clipsToBounds = true
            card.layer.cornerCurve = .continuous
            picture.frame.origin = .zero
            card.addSubview(picture)
            return card
        }
    }

    /// How far a sideways drag moves the page before it turns into a card.
    private static let rowThreshold: CGFloat = 52
    /// How far a swipe from the screen's edge goes before the page snaps
    /// into the row, and the share of it the page follows before that.
    private static let edgeRowThreshold: CGFloat = 76
    private static let edgeResistance: CGFloat = 0.11
    /// How far across the screen a swipe from its edge has to be let go to land.
    nonisolated static let edgeLandShare: CGFloat = 0.5
    /// On a wider screen (a tablet, a phone on its side or unfolded) half of it is too far for a finger. There the
    /// swipe lands as the system's own back swipe does on a page: `edgeLandTravel` points in, or flicked fast enough
    /// to cover them in the 0.35 s its motion takes.
    nonisolated static let edgeWideWidth: CGFloat = 500
    nonisolated static let edgeLandTravel: CGFloat = 187.5
    nonisolated static let edgeLandVelocity: CGFloat = edgeLandTravel / 0.35
    /// The row's cards: their top on the screen, their bottom's distance
    /// above the bar, the room between them and their corner radius.
    private static let rowCardTop: CGFloat = 62
    private static let rowCardBottomGap: CGFloat = 20
    private static let rowCardGap: CGFloat = 30
    private static let rowCardRadius: CGFloat = 34

    /// How far up the finger goes for the page to reach its smallest card.
    private static let upSwipeTravel: CGFloat = 380
    /// The page's card in an up swipe: its left edge and its bottom's
    /// distance above the bar.
    private static let pullCardLeft: CGFloat = 24
    private static let pullCardBottomGap: CGFloat = 23
    /// The pulled card at its full size, as a share of the screen's width;
    /// the point of it the finger holds; how long it takes to catch up.
    /// The tip's ring around the tab stack's cards.
    private static let tipStackRingRadius: CGFloat = 26
    private static let pullCardScale: CGFloat = 0.4
    private static let pullGrip = CGPoint(x: 0.65, y: 0.28)
    private static let pullLag: CFTimeInterval = 0.12
    /// How fast a sideways swipe's page catches up with the finger: a
    /// critically damped spring at this angular frequency, about 70 ms
    /// behind a steady finger.
    nonisolated static let followStiffness: CGFloat = 14

    func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        if let pinch = gesture as? UIPinchGestureRecognizer {
            guard !isAnimatingSwitcher || isOpeningSwitcher, presentedViewController == nil, !isPanelUp,
                  !isSwiping else { return false }
            if mode == .switcher { return usesTabGrid ? pinch.scale > 1 : pinch.scale < 1 }
            if mode == .browsing, currentChat != nil { return pinch.scale < 1 }
            // Leave zoomed pages and sites that handle their own pinches alone.
            guard mode == .browsing, pinch.scale < 1, !workspace.pageTakesPinch, let id = workspace.selectedTabID,
                  let scroll = workspace.scrollView(tabID: id) else { return false }
            return scroll.zoomScale <= scroll.minimumZoomScale + 0.01 && scroll.maximumZoomScale > scroll
                .minimumZoomScale
        }
        if let edgePan = gesture as? UIScreenEdgePanGestureRecognizer {
            return edgeAction(for: edgePan.edges) != nil
        }
        guard let pan = gesture as? UIPanGestureRecognizer else { return true }
        let velocity = pan.velocity(in: view)
        if pan === surfacePan {
            // The drag that puts a sheet away beside it is not the panel's.
            guard presentedViewController == nil, mode == .search || mode == .pageMenu,
                  abs(velocity.y) > abs(velocity.x) else { return false }
            // Where the finger came down: a flick is already some way off by now.
            func start(in panel: UIView) -> CGPoint {
                let point = pan.location(in: panel)
                let moved = pan.translation(in: panel)
                return CGPoint(x: point.x - moved.x, y: point.y - moved.y)
            }
            return mode == .pageMenu
                ? pagePanel.dragMovesPanel(at: start(in: pagePanel), downward: velocity.y > 0)
                : searchPanel.dragMovesPanel(at: start(in: searchPanel), downward: velocity.y > 0)
        }
        if mode == .switcher {
            return (!isAnimatingSwitcher || isOpeningSwitcher) && !isSwiping && !isPanelUp
                && velocity.y < -abs(velocity.x)
        }
        // The bar: sideways for tabs, up for search or the previous tab.
        guard mode == .browsing, !isSwiping, !isPanelUp else { return false }
        return abs(velocity.x) > abs(velocity.y) || velocity.y < 0
    }

    func gestureRecognizer(
        _ gesture: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer,
    ) -> Bool {
        // Let WebKit zoom only if this pinch stays on the page. Otherwise
        // spreading the fingers to cancel also zooms the hidden web view.
        if gesture is UIPinchGestureRecognizer, other is UIPinchGestureRecognizer,
           let id = workspace.selectedTabID
        {
            if let currentChat { return other.view?.isDescendant(of: currentChat.view) == true }
            return other === workspace.scrollView(tabID: id)?.pinchGestureRecognizer
        }
        // The suggestions scroll only when a drag does not move the panel;
        // their other gestures, such as a row's menu, do not wait for it.
        // A page scrolls only once a swipe from the screen's edge fails.
        return (gesture === surfacePan || gesture is UIScreenEdgePanGestureRecognizer && gesture.view === view)
            && other === (other.view as? UIScrollView)?.panGestureRecognizer
    }

    func gestureRecognizer(
        _ gesture: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer,
    ) -> Bool {
        guard gesture is UIPinchGestureRecognizer else { return false }
        // A sideways pinch can start scrolling WebKit before the distance
        // between the fingers has changed enough for the pinch to begin.
        return other is UIPanGestureRecognizer
    }

    private func configureBarSwipe() {
        let pan = UIPanGestureRecognizer(target: self, action: #selector(barSwiped(_:)))
        pan.delegate = self
        bar.addGestureRecognizer(pan)
        for edges in [UIRectEdge.left, .right] {
            let edgePan = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(edgeSwiped(_:)))
            edgePan.edges = edges
            edgePan.delegate = self
            view.addGestureRecognizer(edgePan)
        }
    }

    /// With no page to go back to, a swipe in from the left edge closes the
    /// tab as it moves to the previous one, or onto the home when it is the
    /// only tab; with none to go forward to, one from the right brings back
    /// the tab it closed, the same way reversed.
    private func edgeAction(for edges: UIRectEdge) -> BarSwipe.EdgeAction? {
        guard mode == .browsing, !isSwiping, !isPanelUp, voiceAssistant == nil,
              let tab = workspace.selectedTab
        else { return nil }
        if edges == .left {
            let tabs = workspace.switcherTabs
            let hasOpener = tabs.contains { $0.id == tab.openerID }
            guard !tab.state.canGoBack, let index = tabs.firstIndex(where: { $0.id == tab.id }),
                  hasOpener || Self.leftEdgeCloses(index: index, count: tabs.count)
            else { return nil }
            return .close
        }
        guard !tab.state.canGoForward, workspace.canRestoreArchivedTab, let closed = edgeClosedTabs.last,
              closed.revealedID == tab.id
        else { return nil }
        return .reopen(closed)
    }

    @objc private func edgeSwiped(_ gesture: UIScreenEdgePanGestureRecognizer) {
        switch gesture.state {
        case .began:
            guard let action = edgeAction(for: gesture.edges) else { return }
            rowSnapHaptic.prepare()
            beginTabSwipe(.sideways, toPrevious: gesture.edges == .left, edge: action)
        case .changed:
            if let swipe {
                // The finger's distance from the edge, not from where the
                // recognizer began, sets how far the swipe has gone.
                let x = gesture.location(in: view).x
                let travel = gesture.edges == .left ? x : x - view.bounds.width
                updateSwipe(progress: swipeProgress(swipe, translation: CGPoint(x: travel, y: 0)))
            }
        case .cancelled, .ended, .failed:
            if swipe?.edgeAction != nil {
                endTabSwipe(gesture)
            }
        default: break
        }
    }

    @objc private func barSwiped(_ gesture: UIPanGestureRecognizer) {
        switch gesture.state {
        case .began:
            let velocity = gesture.velocity(in: view)
            if draggedPage(gesture) {
                break
            } else if mode == .browsing, abs(velocity.x) > abs(velocity.y) {
                rowSnapHaptic.prepare()
                beginTabSwipe(.sideways, toPrevious: velocity.x > 0)
            } else if mode == .browsing,
                      bar.frame(of: bar.tabStack).insetBy(dx: -8, dy: -8).contains(gesture.location(in: bar)),
                      !bar.isCollapsed
            {
                beginTabSwipe(.up, toPrevious: true)
                let location = gesture.location(in: view)
                let translation = gesture.translation(in: view)
                swipe?.finger = location
                swipe?.fingerStart = CGPoint(x: location.x - translation.x, y: location.y - translation.y)
            } else if beginSearch(
                text: "", replacesPage: false, followsFinger: true, source: swipeSource(gesture),
            ), let surface {
                surfaceDragStartTop = surface.frame.minY
            }
        case .changed:
            let translation = gesture.translation(in: view)
            if var motion = tabPinch, motion.isDrag, let switcher {
                motion.drag(to: gesture.location(in: view), width: view.bounds.width, height: view.bounds.height)
                tabPinch = motion
                switcher.trackPageZoom(motion)
            } else if let swipe {
                swipe.finger = gesture.location(in: view)
                if swipe.kind == .sideways {
                    follow(swipe, to: swipeProgress(swipe, translation: translation))
                } else {
                    updateSwipe(progress: swipeProgress(swipe, translation: translation))
                }
            } else if mode == .search, let surface, surfacePan != nil {
                dragSearchUp(surface, by: translation.y)
            }
        case .cancelled, .ended, .failed:
            if let motion = tabPinch, motion.isDrag, case .page(let index, _) = motion.origin, let switcher {
                tabPinch = nil
                let opens = gesture.state == .ended && BrowserMobileTabPinch.dragOpensTabs(
                    travel: -gesture.translation(in: view).y, velocity: gesture.velocity(in: view).y,
                )
                settlePageZoom(switcher, from: index, to: opens ? nil : index)
            } else if swipe != nil {
                endTabSwipe(gesture)
            } else if mode == .search, let surface, searchPanel.isFieldExpanded == false {
                let travel = surfaceDragStartTop - surface.frame.minY
                if gesture.state == .ended,
                   Self.barLiftOpensSearch(travel: travel, velocity: gesture.velocity(in: view).y)
                {
                    finishOpeningSearch()
                } else {
                    closePanel()
                }
            }
        default: break
        }
    }

    /// Up from the address the page itself comes along with the finger, on its way to the tabs.
    private func draggedPage(_ gesture: UIPanGestureRecognizer) -> Bool {
        let velocity = gesture.velocity(in: view)
        guard mode == .browsing, bar.showsAddress, abs(velocity.y) >= abs(velocity.x),
              swipeSource(gesture) == .address,
              !bar.frame(of: bar.tabStack).insetBy(dx: -8, dy: -8).contains(gesture.location(in: bar))
        else { return false }
        let location = gesture.location(in: view)
        let translation = gesture.translation(in: view)
        openSwitcher(
            pinchCenter: CGPoint(x: location.x - translation.x, y: location.y - translation.y), isDrag: true,
        )
        return tabPinch != nil
    }

    /// The piece of the floating bar a swipe up lifts. By then the finger is already over the bar, so only the side
    /// it is at tells.
    private func swipeSource(_ gesture: UIPanGestureRecognizer) -> BrowserMobilePhoneBarView.PanelSource {
        guard bar.showsAddress else { return .newTab }
        return gesture.location(in: bar).x >= bar.frame(of: bar.plusButton).minX ? .newTab : .address
    }

    /// A lift out of the bar opens search unless the finger heads back down:
    /// a short lift still moving up is enough, a held one needs 50 points.
    nonisolated static func barLiftOpensSearch(travel: CGFloat, velocity: CGFloat) -> Bool {
        velocity < -400 || (travel > 12 && velocity < -100) || (travel > 50 && velocity < 100)
    }

    /// The search panel follows the finger up out of the bar, its field still
    /// the New Tab capsule.
    private func dragSearchUp(_ surface: UIView, by translation: CGFloat) {
        let lift = max(-translation, 0)
        // The panel keeps up with the finger until its top is just above
        // the keyboard's, and past that gives harder with each point.
        let reach = max(surfaceDragStartTop - searchKeyboardTop + 13, 1)
        let travel = lift <= reach ? lift : reach + rubberBand(lift - reach, limit: 300)
        let y = surfaceDragStartTop - travel
        let progress = min(travel / reach, 1)
        let widening = min(progress * 3, 1)
        // Out of the floating bar the panel widens to the screen's sides as it comes up.
        let resting = restingBarFrame
        let full = CGRect(x: 0, y: y, width: view.bounds.width, height: view.bounds.height - y)
        let side = resting.minX * (1 - widening)
        surface.frame = CGRect(
            x: side, y: y, width: full.width - (full.width - resting.width) * (1 - widening),
            height: full.height - (view.bounds.height - resting.maxY) * (1 - widening),
        )
        if bar.style.isFloating {
            searchPanel.frame.origin.x = -side
            searchPanel.setLift(seat: widening, glass: min(progress * 2, 1))
            bar.coverSides(travel / 60)
        }
        round(surface, restingSurfaceRadius + (36 - restingSurfaceRadius) * widening)
        setSurfaceTint(1 - min(progress * 2, 1), interactive: true)
        // The page recedes into its card over the same way, and a little
        // further about its middle past it.
        let card = searchCardFrame()
        if travel <= reach {
            applyPageCard(interpolate(view.bounds, card, progress))
        } else {
            let width = max(card.width - (travel - reach) * 0.045, card.width * 0.85)
            let height = width * card.height / card.width
            applyPageCard(CGRect(x: card.midX - width / 2, y: card.midY - height / 2, width: width, height: height))
        }
        // The page menu button goes within the first points, the tab stack
        // over a longer way.
        for (ghost, fadeDistance) in zip(surfaceGhosts, [CGFloat(100), 20]) {
            ghost.alpha = 1 - min(travel / fadeDistance, 1)
        }
    }

    private func addSurfacePan(to surface: UIView) {
        let pan = UIPanGestureRecognizer(target: self, action: #selector(surfaceDragged(_:)))
        pan.delegate = self
        surface.addGestureRecognizer(pan)
        surfacePan = pan
    }

    /// Drags an open panel: down follows the finger (and lets the page grow
    /// back from its search card), up gives only a little.
    @objc private func surfaceDragged(_ gesture: UIPanGestureRecognizer) {
        guard mode == .search || mode == .pageMenu, let surface else { return }
        let isSearch = mode == .search
        let card = searchCardFrame()
        switch gesture.state {
        case .began:
            surfaceDragStartTop = surface.frame.minY
            surfaceDragTurn = 0
            surfaceDragGoesUp = false
        case .changed:
            let dy = gesture.translation(in: view).y
            // A few points of jitter are not a turn.
            if surfaceDragGoesUp ? dy > surfaceDragTurn + 6 : dy < surfaceDragTurn - 6 {
                surfaceDragGoesUp.toggle()
            }
            surfaceDragTurn = surfaceDragGoesUp ? min(surfaceDragTurn, dy) : max(surfaceDragTurn, dy)
            let y = dy >= 0
                ? surfaceDragStartTop + dy
                : surfaceDragStartTop - liftResistance(-dy, from: surfaceDragStartTop)
            surface.frame = CGRect(x: 0, y: y, width: view.bounds.width, height: view.bounds.height - y)
            if isSearch {
                fitSearchPanel(top: y)
                applyPageCard(searchCardFrame(panelTop: y))
            }
        case .cancelled, .ended, .failed:
            let dy = gesture.translation(in: view).y
            let velocity = gesture.velocity(in: view).y
            // Search closes when the finger last moved down, however little
            // and even after it stopped; a last move up keeps it open.
            let closes = isSearch
                ? velocity > 500 || dy > 0 && !surfaceDragGoesUp && velocity > -100
                : velocity > 500 || dy > 80 && !surfaceDragGoesUp && velocity > -100
            if gesture.state == .ended, closes {
                closePanel(velocity: velocity)
                return
            }
            let top = surfaceDragStartTop
            let height = searchPanel.frame.height
            UIView.browserSpring(springDuration: 0.32, bounce: 0.1, initialSpringVelocity: 0, delay: 0, options: [
                .allowUserInteraction, .beginFromCurrentState,
            ]) {
                surface.frame = CGRect(
                    x: 0,
                    y: top,
                    width: self.view.bounds.width,
                    height: self.view.bounds.height - top,
                )
                if isSearch {
                    self.fitSearchPanel(top: top)
                    self.holdSearchPanelHeight(height)
                    self.applyPageCard(card)
                }
            } completion: { _ in
                if isSearch {
                    self.fitSearchPanelAfterHold()
                }
            }
        default: break
        }
    }

    private func interpolate(_ from: CGRect, _ to: CGRect, _ progress: CGFloat) -> CGRect {
        CGRect(
            x: from.minX + (to.minX - from.minX) * progress,
            y: from.minY + (to.minY - from.minY) * progress,
            width: from.width + (to.width - from.width) * progress,
            height: from.height + (to.height - from.height) * progress,
        )
    }

    private func beginTabSwipe(_ kind: BarSwipe.Kind, toPrevious: Bool, edge: BarSwipe.EdgeAction? = nil) {
        guard mode == .browsing, let current = workspace.selectedTabID else { return }
        letGoOfClosingPanel()
        let carried = takeSettlingSwipe()
        guard swipe == nil else { return }
        closeTip()
        let tabs = workspace.switcherTabs
        let index = tabs.firstIndex { $0.id == current }
        // Right and up go back in time, left forward; past either end the
        // page only rubber-bands. The tab coming back is its archived picture.
        let target: String? =
            if case .reopen(let closed)? = edge {
                closed.archiveID
            } else if case .close? = edge, let index,
                      let opener = tabs.first(where: { $0.id == tabs[index].openerID })
            {
                // A tab a page opened leads back to that page's.
                opener.id
            } else if kind == .up, workspace.isTabPinned(id: current) {
                // A pinned tab has the newest ones after it: the stack's front card is one of them.
                tabs.last { $0.id != current }?.id
            } else {
                index.flatMap { index in
                    let next = toPrevious ? index - 1 : index + 1
                    return tabs.indices.contains(next) ? tabs[next].id : nil
                }
            }
        if carried == nil { thumbnails.capture(current, workspace: workspace, width: thumbnailWidth) }
        // The app's backdrop shows behind the cards.
        let backdrop = BrowserMobileAppBackdrop(frame: view.bounds)
        view.insertSubview(backdrop, belowSubview: pageContainer)
        let outgoing = carried?.picture ?? pageContainer.snapshotView(afterScreenUpdates: false) ?? UIView()
        if carried == nil { outgoing.frame = view.bounds }
        let incoming = target.flatMap { pagePicture(for: $0) } ?? UIView(frame: view.bounds)
        incoming.backgroundColor = incoming.backgroundColor ?? .white
        let swipe = BarSwipe(
            kind: kind, fromID: current, toID: target, direction: toPrevious ? 1 : -1,
            incoming: incoming, outgoing: outgoing, outgoingCard: carried?.card, backdrop: backdrop,
        )
        swipe.edgeAction = edge
        swipe.isCarriedOn = carried != nil
        swipe.pullsNewTab = kind == .sideways && !toPrevious && target == nil && edge == nil && bar.style.isFloating
        if swipe.pullsNewTab { setBarCollapsed(false, animated: true) }
        swipe.incomingCard.isHidden = target == nil
        view.insertSubview(swipe.incomingCard, belowSubview: bar.edgeBlur)
        view.insertSubview(swipe.outgoingCard, belowSubview: bar.edgeBlur)
        if kind == .up, target != nil {
            // The stack's front card itself comes out, over the page and the bar.
            view.insertSubview(swipe.incomingCard, aboveSubview: bar)
            bar.tabStack.front.isHidden = true
        }
        pageContainer.isHidden = true
        self.swipe = swipe
        if kind == .sideways {
            placeIncomingAtItsSource(swipe)
        }
        updateSwipe(progress: 0)
    }

    /// The cards of a swipe are still on their way when the next one begins: it takes the card of the page that stays,
    /// and the finger adds to its motion; the other one goes on by itself.
    private func takeSettlingSwipe() -> (picture: UIView, card: UIView)? {
        guard let swipe, swipe.isSettling, swipe.finish != nil else { return nil }
        let lands = swipe.landedID != nil
        // The only tab closed: the home has no card.
        guard lands || workspace.selectedTabID == swipe.fromID else {
            finishSettlingSwipe()
            return nil
        }
        let stays = lands ? swipe.incomingCard : swipe.outgoingCard
        let other = lands ? swipe.outgoingCard : swipe.incomingCard
        swipe.finish = { [weak self, weak swipe] in
            swipe?.finish = nil
            other.removeFromSuperview()
            guard let self, self.swipe?.kind != .up else { return }
            bar.tabStack.front.isHidden = false
            bar.tabStack.back.isHidden = false
        }
        swipe.backdrop.removeFromSuperview()
        self.swipe = nil
        return (lands ? swipe.incoming : swipe.outgoing, stays)
    }

    /// Something other than a swipe is asked for while the last one's cards are on their way: they are there at once.
    /// Returns whether there were any: the page has not drawn then.
    @discardableResult private func finishSettlingSwipe() -> Bool {
        guard let swipe, swipe.isSettling, let finish = swipe.finish else { return false }
        finish()
        return true
    }

    private var isSwiping: Bool { swipe.map { !$0.isSettling } ?? false }

    private func swipeProgress(_ swipe: BarSwipe, translation: CGPoint) -> CGFloat {
        let width = view.bounds.width
        switch swipe.kind {
        case .sideways:
            // Toward the other tab the page follows the finger, and on the bar
            // also toward no tab; from the edge without one, or back past
            // where it started, it only gives a little.
            let along = translation.x * swipe.direction
            let travel = (!swipe.hasDestination && swipe.edgeAction != nil) || along < 0
                ? (along < 0 ? -rubberBand(-along, limit: width * 0.12) : rubberBand(along, limit: width * 0.12))
                : along
            return travel * swipe.direction / width
        case .up:
            let lift = max(-translation.y, 0)
            let travel = Self.upSwipeTravel
            return lift <= travel ? lift / travel : 1 + rubberBand(lift - travel, limit: 60) / travel
        }
    }

    /// Whether a swipe in from the left edge closes the tab at `index` of
    /// `count` in the switcher: one with a previous tab to move to, or the
    /// only one.
    nonisolated static func leftEdgeCloses(index: Int, count: Int) -> Bool {
        index > 0 || count == 1
    }

    /// Whether a swipe from the screen's edge, let go `travel` points in at
    /// `velocity` (positive toward the other tab), lands on that tab.
    nonisolated static func edgeSwipeLands(isRow: Bool, travel: CGFloat, width: CGFloat, velocity: CGFloat) -> Bool {
        guard isRow, velocity > -300 else { return false }
        guard width > edgeWideWidth else { return travel > width * edgeLandShare }
        return travel > edgeLandTravel || velocity > edgeLandVelocity
    }

    /// The finger's distance from the edge a swipe came in from.
    private func edgeTravel(_ gesture: UIPanGestureRecognizer) -> CGFloat {
        guard let edgePan = gesture as? UIScreenEdgePanGestureRecognizer else { return 0 }
        let x = edgePan.location(in: view).x
        return edgePan.edges == .left ? x : view.bounds.width - x
    }

    private func endTabSwipe(_ gesture: UIPanGestureRecognizer) {
        guard let swipe else { return }
        let width = view.bounds.width
        let translation = gesture.translation(in: view)
        let velocity = gesture.velocity(in: view)
        let completes: Bool =
            switch swipe.kind {
            // From the edge, the row lands once the finger is far enough in
            // and not flicking back (`edgeSwipeLands`).
            case .sideways where swipe.edgeAction != nil:
                gesture.state == .ended && swipe.hasDestination
                    && Self.edgeSwipeLands(
                        isRow: swipe.isRow, travel: edgeTravel(gesture), width: width,
                        velocity: velocity.x * swipe.direction,
                    )
            case .sideways:
                gesture.state == .ended && swipe.toID != nil
                    && translation.x * swipe.direction > 0
                    && (translation.x * swipe.direction > width * 0.3 || velocity.x * swipe.direction > 400)
            case .up:
                // Any real lift lands on the previous tab unless the finger
                // heads back down.
                gesture.state == .ended && swipe.toID != nil
                    && -translation.y > 40 && velocity.y < 300
            }
        swipe.isSettling = true
        swipe.pullLink?.invalidate()
        swipe.pullLink = nil
        swipe.followLink?.invalidate()
        swipe.followLink = nil
        if swipe.pullsNewTab, gesture.state == .ended,
           Self.pullOpensSearch(travel: -translation.x, width: width, velocity: -velocity.x)
        {
            openPulledSearch(swipe)
            return
        }
        let landedID = completes ? land(swipe) : nil
        if let landedID {
            matchBackdrop(toPictureOf: landedID)
            updateStatusBand()
        }
        swipe.landedID = landedID
        swipe.finish = { [weak self, weak swipe] in
            guard let self, let swipe else { return }
            swipe.finish = nil
            swipe.backdrop.removeFromSuperview()
            bar.tabStack.front.isHidden = false
            bar.tabStack.back.isHidden = false
            pageContainer.isHidden = showsHome
            // The picture keeps covering the page before the swipe lets go of it.
            if let landedID {
                coverWhileLoading(landedID, with: swipe.incomingCard)
                swipe.outgoingCard.removeFromSuperview()
            } else {
                swipe.incomingCard.removeFromSuperview()
                if swipe.isCarriedOn, !showsHome { coverWhileLoading(swipe.fromID, with: swipe.outgoingCard) }
                else { swipe.outgoingCard.removeFromSuperview() }
            }
            if self.swipe === swipe { self.swipe = nil }
            render()
        }
        UIView
            .animate(withDuration: 0.2, delay: 0, options: [.allowUserInteraction]) {
                self.setNeedsStatusBarAppearanceUpdate()
            }
        // A page with no tab behind it comes back a little faster and firmer.
        let backFromNothing = swipe.kind == .sideways && !swipe.hasDestination
        UIView.browserSpring(
            springDuration: swipe.kind == .sideways ? (completes ? 0.2 : backFromNothing ? 0.28 : 0.32) : 0.3,
            bounce: completes ? 0 : backFromNothing ? 0.1 : 0.15,
            initialSpringVelocity: 0,
            delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState],
        ) {
            self.bar.slideAddress(0)
            self.bar.pullPlus(0)
            if completes {
                self.landSwipe(swipe)
            } else if swipe.kind == .sideways {
                self.cancelSidewaysSwipe(swipe)
            } else {
                self.updateSwipe(progress: 0)
            }
        } completion: { _ in
            swipe.finish?()
        }
    }

    /// New Tab pulled far enough out, or flicked, opens search.
    nonisolated static func pullOpensSearch(travel: CGFloat, width: CGFloat, velocity: CGFloat) -> Bool {
        travel > 0 && velocity > -100 && (travel > pullReach(width: width) || velocity > 400)
    }

    /// How far a slow pull takes New Tab until letting go opens search.
    nonisolated static func pullReach(width: CGFloat) -> CGFloat { min(width * 0.3, 160) }

    /// The pulled-out New Tab goes on into the search panel, and the page from where the finger left it into its card.
    private func openPulledSearch(_ swipe: BarSwipe) {
        let shift = swipe.outgoingCard.center.x - view.bounds.midX
        let radius = swipe.outgoingCard.layer.cornerRadius
        self.swipe = nil
        pageContainer.isHidden = showsHome
        guard beginSearch(text: "", replacesPage: false, source: .newTab) else {
            swipe.outgoingCard.removeFromSuperview()
            swipe.incomingCard.removeFromSuperview()
            swipe.backdrop.removeFromSuperview()
            bar.endPull()
            render()
            return
        }
        UIView.performWithoutAnimation {
            applyPageCard(view.bounds.offsetBy(dx: shift, dy: 0))
            pageCardMask.layer.cornerRadius = radius
            swipe.outgoingCard.removeFromSuperview()
            swipe.incomingCard.removeFromSuperview()
        }
        finishOpeningSearch()
        UIView.animate(
            withDuration: 0.2,
            delay: 0,
            options: [.allowUserInteraction],
            animations: { swipe.backdrop.alpha = 0 },
        ) { _ in
            swipe.backdrop.removeFromSuperview()
        }
    }

    /// Selects the tab a finished swipe lands on and returns it: closing the
    /// page's tab or bringing back a closed one for a swipe from the edge.
    /// Closing the only tab lands on the home and returns nil.
    private func land(_ swipe: BarSwipe) -> String? {
        switch swipe.edgeAction {
        case .close:
            if let toID = swipe.toID {
                workspace.selectTabInPlace(id: toID)
            }
            let pinIndex = workspace.pinIndex(id: swipe.fromID)
            let openerID = workspace.tabs.first { $0.id == swipe.fromID }?.openerID
            // Closing the tab takes its picture.
            let picture = thumbnails.image(for: swipe.fromID)
            if let archiveID = workspace.closeTab(id: swipe.fromID) {
                if let image = picture {
                    thumbnails.store(image, for: archiveID, persist: false)
                }
                if let toID = swipe.toID {
                    edgeClosedTabs.append(EdgeClosedTab(
                        archiveID: archiveID, pinIndex: pinIndex, revealedID: toID, openerID: openerID,
                    ))
                }
            }
            return swipe.toID
        case .reopen(let closed):
            edgeClosedTabs.removeAll { $0.archiveID == closed.archiveID }
            guard let restoredID = workspace.restoreArchivedTab(
                id: closed.archiveID, pinIndex: closed.pinIndex, openerID: closed.openerID,
            )
            else { return nil }
            if let image = thumbnails.image(for: closed.archiveID) {
                thumbnails.store(image, for: restoredID)
            }
            return restoredID
        case nil:
            guard let toID = swipe.toID else { return nil }
            // A swipe moves along the row without reordering it.
            if swipe.kind == .sideways {
                workspace.selectTabInPlace(id: toID)
            } else {
                workspace.selectTab(id: toID)
            }
            return toID
        }
    }

    /// Keeps `cover` over the page until the tab finishes loading, at most a
    /// few seconds; a tab that is already loaded drops it at once.
    private func coverWhileLoading(_ tabID: String, with cover: UIView) {
        removeLoadingCover(animated: false)
        guard workspace.selectedTabID == tabID, workspace.selectedTab?.state.isLoading == true else {
            cover.removeFromSuperview()
            return
        }
        cover.transform = .identity
        cover.frame = view.bounds
        cover.layer.cornerRadius = 0
        cover.isUserInteractionEnabled = false
        view.insertSubview(cover, aboveSubview: pageContainer)
        loadingCover = (cover, tabID)
        DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [weak self, weak cover] in
            guard let self, let cover, loadingCover?.view === cover else { return }
            removeLoadingCover()
        }
    }

    private func removeLoadingCover(animated: Bool = true) {
        guard let cover = loadingCover?.view else { return }
        loadingCover = nil
        updateStatusBand()
        guard animated else {
            cover.removeFromSuperview()
            return
        }
        UIView.animate(withDuration: 0.15, delay: 0, options: [.allowUserInteraction]) {
            cover.alpha = 0
        } completion: { _ in
            cover.removeFromSuperview()
        }
    }

    /// Takes the tab's picture unless its page is shrunk into a card (or
    /// still growing back from one), where WebKit draws it without the
    /// status bar's band.
    private func capturePageIfFullScreen(_ tabID: String) {
        let layer = pageContainer.layer.presentation() ?? pageContainer.layer
        guard pageContainer.transform.isIdentity, layer.affineTransform().isIdentity else { return }
        if let chat = currentChat, chat.view.bounds.width > 0 {
            let format = UIGraphicsImageRendererFormat()
            format.scale = thumbnailWidth / chat.view.bounds.width
            let image = UIGraphicsImageRenderer(bounds: chat.view.bounds, format: format).image { _ in
                chat.view.drawHierarchy(in: chat.view.bounds, afterScreenUpdates: false)
            }
            thumbnails.store(image, for: tabID, persist: false)
        } else {
            thumbnails.capture(tabID, workspace: workspace, width: thumbnailWidth)
        }
    }

    /// The tab's last picture as the screen shows its page, from the top of
    /// the screen, on the page's color where the picture has none.
    private func pagePicture(for tabID: String) -> UIView? {
        guard let image = thumbnails.image(for: tabID), image.size.width > 0 else { return nil }
        let bounds = view.bounds
        let state = workspace.tabs.first { $0.id == tabID }?.state
        let cover = UIView(frame: bounds)
        cover.backgroundColor = state?.statusColor
            ?? (isPictureTopDark(tabID) == true ? .black : .white)
        let picture = UIImageView(image: image)
        picture.contentMode = .scaleToFill
        picture.frame = CGRect(
            x: 0, y: 0, width: bounds.width, height: bounds.width * image.size.height / image.size.width,
        )
        cover.addSubview(picture)
        return cover
    }

    /// How far an open panel at `top` rises for a finger that lifts it `value`
    /// points past its place: a scroll view's rubber band over most of the
    /// screen, about half the finger's way at first and harder with each
    /// point after that, and never past the safe area's top.
    private func liftResistance(_ value: CGFloat, from top: CGFloat) -> CGFloat {
        let reach = top - view.safeAreaInsets.top
        guard value > 0, reach > 0 else { return 0 }
        return min(rubberBand(value, limit: view.bounds.height * 0.8), reach)
    }

    private func rubberBand(_ value: CGFloat, limit: CGFloat) -> CGFloat {
        guard value > 0 else { return value }
        return CGFloat(coreOverscrollOffset(distance: Double(value), dimension: Double(limit), resistance: 0.55))
    }

    /// Lays out both pages for a swipe that is `progress` of the way done.
    private func updateSwipe(progress: CGFloat) {
        guard let swipe else { return }
        switch swipe.kind {
        case .sideways:
            // The page only gives a little to the pull: it stays, and comes back as search opens over it.
            layoutSidewaysSwipe(swipe, progress: swipe.pullsNewTab ? progress * 0.4 : progress)
            if swipe.pullsNewTab { pullNewTab(swipe, by: -progress * view.bounds.width) }
            if bar.showsAddress {
                let next = swipe.toID.flatMap { id in workspace.tabs.first { $0.id == id } }
                bar.slideAddress(
                    swipe.pullsNewTab ? bar.pushedName : progress, neighbor: Self.displayAddress(next?.urlString),
                )
            }
        case .up: layoutUpSwipe(swipe, progress: progress)
        }
    }

    /// New Tab's near side goes with the finger. A tap tells once letting go opens search.
    private func pullNewTab(_ swipe: BarSwipe, by travel: CGFloat) {
        bar.pullPlus(travel / max(bar.pullTravel, 1))
        let isArmed = Self.pullOpensSearch(travel: travel, width: view.bounds.width, velocity: 0)
        guard isArmed != swipe.isArmed else { return }
        swipe.isArmed = isArmed
        rowSnapHaptic.impactOccurred(intensity: isArmed ? 1 : 0.5)
    }

    /// Lays out `card` at `center` showing the part `content` of its
    /// picture, `scale` times its size, its corners rounded `radius` on the screen.
    private func place(
        _ card: UIView, content: CGRect, center: CGPoint, scale: CGFloat, angle: CGFloat = 0, radius: CGFloat,
    ) {
        card.bounds = content
        card.center = center
        card.transform = CGAffineTransform(rotationAngle: angle).scaledBy(x: scale, y: scale)
        card.layer.cornerRadius = radius / max(scale, 0.05)
    }

    /// The part of a page a tab stack card shows: the top below the status
    /// bar in the card's shape. A page wider than that shape, as in
    /// landscape, loses its sides evenly.
    private var stackCardContent: CGRect {
        let card = BrowserMobileTabStackButton.cardSize
        let page = rowCardContent
        let height = min(page.width * card.height / card.width, page.height)
        let width = height * card.width / card.height
        return CGRect(x: page.midX - width / 2, y: page.minY, width: width, height: height)
    }

    /// The part of a page a card in the row shows: all of it below the
    /// status bar.
    private var rowCardContent: CGRect {
        let top = view.safeAreaInsets.top
        return CGRect(x: 0, y: top, width: view.bounds.width, height: view.bounds.height - top)
    }

    private var rowCardScale: CGFloat {
        let bottom = expandedBarFrame.minY - Self.rowCardBottomGap
        return (bottom - Self.rowCardTop) / max(rowCardContent.height, 1)
    }

    /// Where the other tab's card waits before the row shows it: the
    /// previous tab in the tab stack, the next one past the side.
    private func placeIncomingAtItsSource(_ swipe: BarSwipe) {
        let bounds = view.bounds
        let card = swipe.incomingCard
        let content = rowCardContent
        if swipe.direction > 0 {
            let stack = bar.convert(bar.middle(of: bar.tabStack), to: view)
            let scale = BrowserMobileTabStackButton.cardSize.width * bar.tabStack.cardScale / bounds.width
            place(
                card, content: content, center: stack, scale: scale, angle: BrowserMobileTabStackButton.frontAngle,
                radius: BrowserMobileTabStackButton.cardRadius,
            )
            card.alpha = 0
        } else {
            let scale = rowCardScale
            place(
                card, content: content,
                center: CGPoint(x: bounds.maxX + content.width * scale / 2 + Self.rowCardGap, y: rowCardCenterY),
                scale: scale, radius: Self.rowCardRadius,
            )
            card.alpha = 1
        }
    }

    private var rowCardCenterY: CGFloat {
        (Self.rowCardTop + expandedBarFrame.minY - Self.rowCardBottomGap) / 2
    }

    /// Toward another tab the page holds until the finger is past a
    /// threshold: there it snaps, with a tap, into a card in a row with that
    /// tab's card, which the row then carries along with the finger; back
    /// short of the threshold it snaps back the same way. Along the bar the
    /// page follows the finger at full size, its corners rounding; from the
    /// screen's edge it gives only a little.
    private func layoutSidewaysSwipe(_ swipe: BarSwipe, progress: CGFloat) {
        let bounds = view.bounds
        let travel = progress * bounds.width
        let along = travel * swipe.direction
        let fromEdge = swipe.edgeAction != nil
        let threshold = fromEdge ? Self.edgeRowThreshold : Self.rowThreshold
        let isRow = swipe.hasDestination && along >= threshold
        let layout = {
            if isRow {
                self.layoutRow(swipe, travel: travel)
                return
            }
            let shift = fromEdge ? max(along, 0) * Self.edgeResistance * swipe.direction : travel
            let rounding = fromEdge ? max(along, 0) / 20 : abs(travel) / threshold
            self.place(
                swipe.outgoingCard, content: bounds, center: CGPoint(x: bounds.midX + shift, y: bounds.midY),
                scale: 1, radius: Self.rowCardRadius * min(rounding, 1),
            )
        }
        guard isRow != swipe.isRow else {
            layout()
            return
        }
        swipe.isRow = isRow
        rowSnapHaptic.impactOccurred()
        UIView
            .animate(withDuration: 0.2, delay: 0, options: [.allowUserInteraction]) {
                self.setNeedsStatusBarAppearanceUpdate()
            }
        swipe.incomingCard.alpha = 1
        UIView.browserSpring(
            springDuration: fromEdge ? 0.25 : 0.3, bounce: 0, initialSpringVelocity: 0, delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState],
        ) {
            layout()
            if !isRow {
                self.placeIncomingAtItsSource(swipe)
            }
        }
    }

    /// The page's card and the other tab's beside it, the row moved by
    /// `travel`: along the bar the card's near side stays where the page's
    /// was, from the edge it trails the finger a little.
    private func layoutRow(_ swipe: BarSwipe, travel: CGFloat) {
        let scale = rowCardScale
        let content = rowCardContent
        let bounds = view.bounds
        let trail: CGFloat = swipe.edgeAction != nil ? 10 : 0
        let center = CGPoint(
            x: bounds.midX + travel - swipe.direction * ((bounds.width - content.width * scale) / 2 + trail),
            y: rowCardCenterY,
        )
        place(swipe.outgoingCard, content: content, center: center, scale: scale, radius: Self.rowCardRadius)
        let step = content.width * scale + Self.rowCardGap
        place(
            swipe.incomingCard, content: content, center: CGPoint(x: center.x - swipe.direction * step, y: center.y),
            scale: scale, radius: Self.rowCardRadius,
        )
    }

    /// The page grows back to the screen while the other tab's card goes
    /// back where it came from.
    private func cancelSidewaysSwipe(_ swipe: BarSwipe) {
        let bounds = view.bounds
        place(
            swipe.outgoingCard, content: bounds, center: CGPoint(x: bounds.midX, y: bounds.midY), scale: 1,
            radius: 0,
        )
        if swipe.toID != nil {
            placeIncomingAtItsSource(swipe)
        }
    }

    /// The other tab's card grows to fill the screen. Going back, the row
    /// carries the page's card off to the right; otherwise it drops into the
    /// tab stack where the tab now sits, over the bar.
    private func landSwipe(_ swipe: BarSwipe) {
        let bounds = view.bounds
        let intoStack = swipe.kind == .up || swipe.direction < 0
        if intoStack {
            // The page's card drops over the bar, which stays over the tab
            // coming in.
            view.insertSubview(swipe.outgoingCard, aboveSubview: bar)
            view.insertSubview(swipe.incomingCard, belowSubview: bar.edgeBlur)
        } else {
            view.insertSubview(swipe.incomingCard, aboveSubview: swipe.outgoingCard)
        }
        swipe.incomingCard.alpha = 1
        place(
            swipe.incomingCard, content: bounds, center: CGPoint(x: bounds.midX, y: bounds.midY), scale: 1,
            radius: 0,
        )
        guard intoStack else {
            let scale = rowCardScale
            let content = rowCardContent
            // The page leaves within a couple of frames, so the tab coming in
            // grows over the backdrop rather than over the page it replaces.
            UIView.animate(withDuration: 0.05, delay: 0, options: [
                .allowUserInteraction,
                .curveEaseIn,
                .overrideInheritedDuration,
                .overrideInheritedCurve,
                .beginFromCurrentState,
            ]) {
                self.place(
                    swipe.outgoingCard, content: content,
                    center: CGPoint(
                        x: bounds.midX + content.width * scale + Self.rowCardGap,
                        y: self.rowCardCenterY,
                    ),
                    scale: scale, radius: Self.rowCardRadius,
                )
            }
            return
        }
        let others = workspace.switcherTabs.filter { $0.id != workspace.selectedTabID }.map(\.id)
        let isBack = others.last != swipe.fromID && others.dropLast().last == swipe.fromID
        let stackCard = isBack ? bar.tabStack.back : bar.tabStack.front
        let lands = others.suffix(2).contains(swipe.fromID)
        // The stack shows the tab already; its card waits for this one to land.
        stackCard.isHidden = lands
        let content = stackCardContent
        place(
            swipe.outgoingCard, content: content,
            center: bar.tabStack.convert(stackCard.center, to: view),
            scale: BrowserMobileTabStackButton.cardSize.width * bar.tabStack.cardScale / max(content.width, 1),
            angle: isBack ? BrowserMobileTabStackButton.backAngle : BrowserMobileTabStackButton.frontAngle,
            radius: BrowserMobileTabStackButton.cardRadius,
        )
        if !lands {
            swipe.outgoingCard.alpha = 0
        }
    }

    /// The page shrinks into a card that rests on the bar, its left edge in
    /// from the screen's, while the stack's front card, the previous tab,
    /// comes out over it and trails the finger.
    private func layoutUpSwipe(_ swipe: BarSwipe, progress: CGFloat) {
        let bounds = view.bounds
        let p = max(progress, 0)
        let early = min(1, p * 2)
        let scale = 1 - 0.29 * p
        let top = view.safeAreaInsets.top * early
        let content = CGRect(x: 0, y: top, width: bounds.width, height: bounds.height - top)
        let bottom = bounds.height - (bounds.height - expandedBarFrame.minY + Self.pullCardBottomGap) * early
        let left = Self.pullCardLeft * early
        place(
            swipe.outgoingCard, content: content,
            center: CGPoint(
                x: left + content.width * scale / 2,
                y: bottom - content.height * scale / 2,
            ),
            scale: scale, radius: Self.rowCardRadius * min(p * 4, 1),
        )
        guard swipe.toID != nil else { return }
        let target = pulledCard(for: swipe, progress: swipe.isSettling ? 0 : min(p, 1))
        swipe.pullTarget = target
        if swipe.isSettling || swipe.pullNow == nil {
            swipe.pullNow = target
            placePulledCard(swipe)
        } else if swipe.pullLink == nil {
            let link = CADisplayLink(target: self, selector: #selector(stepPulledCard(_:)))
            link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
            link.add(to: .main, forMode: .common)
            swipe.pullLink = link
            swipe.pullLastTime = CACurrentMediaTime()
        }
    }

    /// Where the pulled card heads for `q` of the way up: from the stack's
    /// front card to a card held by the finger near its upper right.
    private func pulledCard(for swipe: BarSwipe, progress q: CGFloat) -> BarSwipe.PulledCard {
        let stackContent = stackCardContent
        let front = bar.tabStack.convert(bar.tabStack.front.center, to: view)
        let stackScale = BrowserMobileTabStackButton.cardSize.width * bar.tabStack.cardScale / max(
            stackContent.width,
            1,
        )
        let scale = stackScale + (Self.pullCardScale - stackScale) * q
        // A stack card shows the top of the page; the pulled one grows to all of it.
        let content = interpolate(stackContent, rowCardContent, min(1, q * 1.5))
        let start = swipe.fingerStart ?? front
        let size = CGSize(width: content.width * scale, height: content.height * scale)
        let held = CGPoint(
            x: swipe.finger.x + (0.5 - Self.pullGrip.x) * size.width + (front.x - start.x) * (1 - q),
            y: swipe.finger.y + (0.5 - Self.pullGrip.y) * size.height + (front.y - start.y) * (1 - q),
        )
        return BarSwipe.PulledCard(
            center: q == 0 ? front : held, scale: scale, content: content,
            angle: BrowserMobileTabStackButton.frontAngle * (1 - q),
            radius: BrowserMobileTabStackButton.cardRadius + 12 * q,
        )
    }

    private func placePulledCard(_ swipe: BarSwipe) {
        guard let card = swipe.pullNow else { return }
        place(
            swipe.incomingCard, content: card.content,
            center: card.center, scale: card.scale, angle: card.angle, radius: card.radius,
        )
        swipe.incomingCard.alpha = 1
    }

    /// Sets where a sideways swipe's page heads; it gets there on a
    /// critically damped spring, one step per frame.
    private func follow(_ swipe: BarSwipe, to progress: CGFloat) {
        swipe.followTarget = progress * view.bounds.width
        guard swipe.followLink == nil else { return }
        let link = CADisplayLink(target: self, selector: #selector(stepFollow(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 80, maximum: 120, preferred: 120)
        link.add(to: .main, forMode: .common)
        swipe.followLink = link
        swipe.followLastTime = CACurrentMediaTime()
    }

    @objc private func stepFollow(_ link: CADisplayLink) {
        guard let swipe, swipe.followLink === link, !swipe.isSettling, view.bounds.width > 0 else {
            link.invalidate()
            return
        }
        let time = CACurrentMediaTime()
        let step = Self.followStep(
            position: swipe.followNow, velocity: swipe.followVelocity, target: swipe.followTarget,
            time: CGFloat(min(time - swipe.followLastTime, 1.0 / 30)),
        )
        swipe.followLastTime = time
        (swipe.followNow, swipe.followVelocity) = step
        updateSwipe(progress: swipe.followNow / view.bounds.width)
    }

    /// Where a critically damped spring at `followStiffness` that starts at
    /// `position` with `velocity` is, and how fast it moves, `time` later
    /// on its way to `target`.
    nonisolated static func followStep(
        position: CGFloat, velocity: CGFloat, target: CGFloat, time: CGFloat,
    ) -> (position: CGFloat, velocity: CGFloat) {
        let omega = followStiffness
        let offset = position - target
        let decay = exp(-omega * time)
        let lead = velocity + omega * offset
        return (target + (offset + lead * time) * decay, (velocity - omega * lead * time) * decay)
    }

    /// Moves the pulled card a step toward where it heads, so it trails the finger.
    @objc private func stepPulledCard(_ link: CADisplayLink) {
        guard let swipe, swipe.pullLink === link, let target = swipe.pullTarget, var now = swipe.pullNow else {
            link.invalidate()
            return
        }
        let time = CACurrentMediaTime()
        let k = 1 - exp(-(time - swipe.pullLastTime) / Self.pullLag)
        swipe.pullLastTime = time
        func step(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * k }
        now.center = CGPoint(x: step(now.center.x, target.center.x), y: step(now.center.y, target.center.y))
        now.scale = step(now.scale, target.scale)
        now.content = CGRect(
            x: step(now.content.minX, target.content.minX), y: step(now.content.minY, target.content.minY),
            width: step(now.content.width, target.content.width),
            height: step(now.content.height, target.content.height),
        )
        now.angle = step(now.angle, target.angle)
        now.radius = step(now.radius, target.radius)
        swipe.pullNow = now
        placePulledCard(swipe)
    }
}

// MARK: - BrowserMobileKeyboardTracker

/// Stretches from the keyboard's top to the screen's bottom and says when that changes.
private final class BrowserMobileKeyboardTracker: UIView {
    var onResize: () -> Void = {}

    override func layoutSubviews() {
        super.layoutSubviews()
        onResize()
    }
}

// MARK: - Download question

extension BrowserMobilePhoneViewController {
    /// What the Pin menu offers.
    enum PinChoice: Equatable {
        case tab(isPinned: Bool)
        case space(String, folder: String?)
        case leaveSpace
        case offerSpaces
    }

    enum DownloadChoice: Equatable { case download, copyLink(URL), cancel }

    /// The system alert naming the file and where it comes from. Download is
    /// the main button; a file the page made itself has no link to copy.
    static func downloadAlert(
        for download: BrowserMobileDownload, choose: @escaping @MainActor (DownloadChoice) -> Void,
    ) -> UIAlertController {
        let alert = UIAlertController(
            title: String(
                format: String(mobile: "downloads.confirm.title"), download.filename,
            ),
            message: download.sourceURL?.host.map {
                String(format: String(mobile: "downloads.confirm.source"), $0)
            },
            preferredStyle: .alert,
        )
        let confirm = UIAlertAction(title: String(mobile: "downloads.confirm.download"), style: .default) { _ in
            choose(.download)
        }
        alert.addAction(confirm)
        if let url = download.linkURL {
            alert.addAction(UIAlertAction(title: String(mobile: "Copy Link"), style: .default) { _ in
                choose(.copyLink(url))
            })
        }
        alert.addAction(UIAlertAction(title: String(mobile: "Cancel"), style: .cancel) { _ in
            choose(.cancel)
        })
        alert.preferredAction = confirm
        return alert
    }
}
