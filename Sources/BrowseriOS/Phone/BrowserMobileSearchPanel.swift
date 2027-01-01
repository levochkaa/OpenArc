// BrowserMobileSearchPanel.swift

import UIKit

// MARK: - BrowserMobileSearchPanel

/// The search sheet that grows out of the bar for New Tab: a field over a
/// dark glass panel, with suggestions under it. The field starts as the
/// bar's New Tab capsule and widens once the panel is up. At the field's end,
/// the microphone dictates into it and the eyes turn Incognito on; once
/// there is text, a clear button takes their place.
final class BrowserMobileSearchPanel: UIView, UITextFieldDelegate, UITableViewDataSource, UITableViewDelegate,
                                      UIGestureRecognizerDelegate
{
    // MARK: Private

    /// The panel's colors over its glass, light or dark with the system, and dark in Incognito.
    private enum Ink {
        static let text = ink(dark: .white, light: UIColor(white: 0.11, alpha: 1))
        static let secondary = ink(dark: UIColor(white: 1, alpha: 0.5), light: gray(0.6))
        static let placeholder = ink(dark: UIColor(white: 1, alpha: 0.45), light: gray(0.5))
        static let pill = ink(dark: UIColor(white: 1, alpha: 0.12), light: UIColor(white: 0, alpha: 0.08))
        static let pillText = ink(dark: UIColor(white: 1, alpha: 0.8), light: UIColor(white: 0.11, alpha: 0.8))
        static let pressed = ink(dark: UIColor(white: 1, alpha: 0.11), light: UIColor(white: 0, alpha: 0.07))
        /// The field's buttons.
        static let idle = ink(dark: UIColor(white: 1, alpha: 0.55), light: gray(0.6))
        static let active = ink(dark: UIColor(white: 1, alpha: 0.9), light: UIColor(white: 0.11, alpha: 0.9))
        static let clear = ink(dark: UIColor(white: 1, alpha: 0.75), light: gray(0.6))
        static let field = ink(dark: UIColor(white: 1, alpha: 0.1), light: UIColor(white: 0, alpha: 0.08))
        static let border = ink(dark: UIColor(white: 1, alpha: 0.12), light: UIColor(white: 0, alpha: 0.12))
        /// The field while it is still a piece of the floating bar on its way.
        static let seat = ink(dark: UIColor(white: 1, alpha: 0.18), light: UIColor(white: 0, alpha: 0.14))

        private static func gray(_ alpha: CGFloat) -> UIColor {
            UIColor(red: 60 / 255, green: 60 / 255, blue: 67 / 255, alpha: alpha)
        }

        private static func ink(dark: UIColor, light: UIColor) -> UIColor {
            UIColor { $0.userInterfaceStyle == .dark ? dark : light }
        }
    }

    /// A pressed row lights a rounded plate inset from the panel's edges,
    /// about as wide as the field, not the whole row.
    private final class PressedBackground: UIView {
        // MARK: Private

        private let plate = UIView()

        // MARK: Internal

        override init(frame: CGRect) {
            super.init(frame: frame)
            plate.backgroundColor = Ink.pressed
            plate.layer.cornerRadius = 12
            plate.layer.cornerCurve = .continuous
            addSubview(plate)
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        override func layoutSubviews() {
            super.layoutSubviews()
            plate.frame = bounds.insetBy(dx: 10, dy: 2)
        }
    }

    /// Lays the buttons over the field's end; a touch between them reaches the field.
    private final class PassThroughView: UIView {
        override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
            let hit = super.hitTest(point, with: event)
            return hit === self ? nil : hit
        }
    }

    private final class Cell: UITableViewCell {
        /// The panel's look; a cell's own traits may come only after its icon.
        var isDark = true

        // MARK: Private

        private let icon = UIImageView()
        private let title = UILabel()
        private let subtitle = UILabel()
        private let ask = UILabel()
        private var item: BrowserMobileSearchSuggestions.Item?

        private var showsAI = false

        // MARK: Internal

        override init(style: UITableViewCell.CellStyle, reuseIdentifier: String?) {
            super.init(style: style, reuseIdentifier: reuseIdentifier)
            backgroundColor = .clear
            selectedBackgroundView = PressedBackground()
            icon.contentMode = .scaleAspectFit
            icon.tintColor = Ink.text
            icon.layer.cornerRadius = 4
            icon.layer.cornerCurve = .continuous
            icon.clipsToBounds = true
            title.font = .systemFont(ofSize: 17)
            title.textColor = Ink.text
            subtitle.font = .systemFont(ofSize: 13)
            subtitle.textColor = Ink.secondary
            ask.font = .systemFont(ofSize: 13, weight: .medium)
            ask.adjustsFontSizeToFitWidth = true
            ask.minimumScaleFactor = 0.8
            ask.textColor = Ink.pillText
            ask.backgroundColor = Ink.pill
            ask.textAlignment = .center
            ask.layer.cornerRadius = 12
            ask.clipsToBounds = true
            isAccessibilityElement = true
            accessibilityTraits = .button
            for view in [icon, title, subtitle, ask] as [UIView] {
                contentView.addSubview(view)
            }
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        override func layoutSubviews() {
            super.layoutSubviews()
            let height = contentView.bounds.height
            icon.frame = CGRect(x: 19, y: (height - 20) / 2, width: 20, height: 20)
            let x: CGFloat = 49
            let available = max(0, contentView.bounds.width - x - 16)
            let askWidth = ask.isHidden ? 0 : min(available * 0.6, ask.intrinsicContentSize.width + 20)
            ask.frame = CGRect(x: x + available - askWidth, y: (height - 24) / 2, width: askWidth, height: 24)
            let width = max(0, available - askWidth - (ask.isHidden ? 0 : 8))
            if subtitle.isHidden {
                title.frame = CGRect(x: x, y: 0, width: width, height: height)
            } else {
                title.frame = CGRect(x: x, y: height / 2 - 20, width: width, height: 21)
                subtitle.frame = CGRect(x: x, y: height / 2 + 2, width: width, height: 17)
            }
        }

        /// A suggested search that goes on from the typed text shows that
        /// text dimmed.
        func show(_ item: BrowserMobileSearchSuggestions.Item, typed: String, assistant: BrowserMobileAISearch?) {
            ask.isHidden = assistant == nil
            ask.text = assistant.map { BrowserStrings.commandBarAskAI($0.title) }
            accessibilityValue = ask.text
            self.item = item
            showsAI = false
            if case .search = item.kind, !typed.isEmpty, item.title.count > typed.count,
               item.title.lowercased().hasPrefix(typed.lowercased())
            {
                let text = NSMutableAttributedString(string: item.title)
                let end = item.title.index(item.title.startIndex, offsetBy: typed.count)
                text.addAttribute(
                    .foregroundColor, value: Ink.secondary,
                    range: NSRange(item.title.startIndex..<end, in: item.title),
                )
                title.attributedText = text
            } else {
                title.text = item.title
            }
            subtitle.text = item.subtitle
            subtitle.isHidden = item.subtitle == nil
            accessibilityLabel = [item.title, item.subtitle].compactMap(\.self).joined(separator: ", ")
            reloadIcon()
            setNeedsLayout()
        }

        func showWebAlternative() {
            showsAI = true
            ask.text = BrowserMobileSearchEngineSetting.current().title
            accessibilityValue = ask.text
            reloadIcon()
        }

        func reloadIcon() {
            guard let item else { return }
            if case .search = item.kind {
                if showsAI {
                    let engine = BrowserMobileSearchEngineSetting.current()
                    icon.image = engine == .google
                        ? UIImage(named: "GoogleLogo")
                        :
                        (favicon(forPage: engine.searchURLString(for: "")) ?? UIImage(systemName: "magnifyingglass"))
                } else { icon.image = UIImage(systemName: ask.isHidden ? "magnifyingglass" : "sparkles") }
                icon.layer.cornerRadius = 0
            } else if let image = favicon(forPage: item.iconPage) {
                icon.image = image
                icon.layer.cornerRadius = 4
            } else {
                icon.image = UIImage(systemName: "globe")
                icon.layer.cornerRadius = 0
            }
        }

        private func favicon(forPage page: String?) -> UIImage? {
            isDark
                ? BrowserMobileFavicons.shared.iconOnDark(forPage: page)
                : BrowserMobileFavicons.shared.icon(forPage: page)
        }
    }

    // MARK: Internal

    static let margin: CGFloat = 16
    /// The widest the field gets: on a wide screen (landscape, an open
    /// iPhone Duo) it and its suggestions stay a centered column.
    static let maxFieldWidth: CGFloat = 492
    static let fieldTop: CGFloat = 17
    static let fieldHeight: CGFloat = 46
    static let rowHeight: CGFloat = 56
    /// Rows on a short screen (landscape), so more of them fit above the keyboard.
    static let compactRowHeight: CGFloat = 44
    /// The room above the first suggestion, inside the list.
    static let suggestionsTopInset: CGFloat = 6
    /// The eyes' center, from the field's trailing edge.
    static let eyesInset: CGFloat = 29
    /// The distance between the microphone's and the eyes' centers.
    static let accessorySpacing: CGFloat = 44

    private static let caretColor = UIColor(red: 114 / 255, green: 135 / 255, blue: 242 / 255, alpha: 1)

    private static let plusSwapPoint: CGFloat = 0.35

    override var keyCommands: [UIKeyCommand]? {
        guard offered != nil else { return nil }
        let tab = UIKeyCommand(input: "\t", modifierFlags: [], action: #selector(acceptSite))
        tab.wantsPriorityOverSystemBehavior = true
        return [tab]
    }

    let field = BrowserMobileCompletingField()
    var candidates = [BrowserMobileSearchSuggestions.Candidate]() {
        didSet { refresh(complete: false) }
    }

    var onSubmit: ((String) -> Void)?
    var onChat: ((String) -> Void)?
    var onSelect: ((BrowserMobileSearchSuggestions.Item) -> Void)?
    /// A tab's row was asked to leave the suggestions.
    var onRemove: ((BrowserMobileSearchSuggestions.Item) -> Void)?
    /// The eyes were tapped; the new value is already shown.
    var onIncognitoChange: ((Bool) -> Void)?
    /// Dictation could not turn speech into words; the reason, short.
    var onDictationError: ((String) -> Void)?

    /// Pages open in private tabs; the suggestions give way to a note.
    var isIncognito = false {
        didSet {
            guard isIncognito != oldValue else { return }
            if isIncognito { dictation.stop() }
            if window == nil { matchStyle() }
            updateAccessories(animated: window != nil)
            refresh(complete: false)
        }
    }

    /// Whether the field is full width, or still the bar's New Tab capsule.
    private(set) var isFieldExpanded = true

    /// The bar's look under the panel: as the New Tab capsule the field takes
    /// the bar's button fill and glyph, so it turns into the bar's own button
    /// with no jump when the panel closes.
    var collapsedStyle = UIUserInterfaceStyle.light {
        didSet { applyFieldLook() }
    }

    /// The open panel's look, the system's whatever the page's is.
    var panelStyle = UIUserInterfaceStyle.light {
        didSet {
            matchStyle()
            applyFieldLook()
        }
    }

    /// Where the closed field stands when it is not the docked bar's New Tab capsule.
    var collapsedCapsule: CGRect? {
        didSet { if collapsedCapsule != oldValue { setNeedsLayout() } }
    }

    /// What the closed field shows in place of the plus.
    var collapsedTitle: String? {
        didSet {
            titleGlyph.title = collapsedTitle ?? ""
            plusGlyph.isHidden = collapsedTitle != nil && collapsedPlusShift == 0
        }
    }

    /// How far the plus stands from the middle of the closed field: beside a title it is at the end, and shows too.
    var collapsedPlusShift: CGFloat = 0 {
        didSet {
            guard collapsedPlusShift != oldValue else { return }
            plusGlyph.isHidden = collapsedTitle != nil && collapsedPlusShift == 0
            setNeedsLayout()
        }
    }

    /// What else the bar's capsule holds: Reload, and New Tab where the field grows out of the address. It goes and
    /// comes back with the title.
    var collapsedBeside = [BrowserMobileCapsuleGlyph]() {
        didSet {
            guard collapsedBeside != oldValue else { return }
            besideGlyphs.forEach { $0.removeFromSuperview() }
            besideGlyphs = collapsedBeside.map {
                let view = UIImageView(image: $0.image)
                view.tintColor = titleGlyph.color
                view.alpha = titleGlyph.alpha
                fieldBackground.addSubview(view)
                return view
            }
            UIView.performWithoutAnimation { placeBesideGlyphs() }
        }
    }

    /// Moves the panel while a drag on the suggestions holds it: how far below
    /// its place, negative above; nil when the finger lets go.
    var onPanelPull: ((CGFloat?) -> Void)?

    /// How fast, in points a second and down positive, that finger was going.
    private(set) var suggestionsReleaseVelocity: CGFloat = 0

    /// Whether the bar has a lock beside it.
    var isCollapsedTitleInsecure = false {
        didSet { titleGlyph.isInsecure = isCollapsedTitleInsecure }
    }

    /// How far a finger has lifted the closed field out of a floating bar: 0 on the bar's glass, 1 in its place in
    /// the panel, with the field's own margins and look.
    private var lift: CGFloat = 0
    /// A finger has put the plus in the middle of the capsule, in place of the title and the plus beside it.
    private var isPlusInMiddle = false
    /// The plus that fades in the middle as the one beside the title comes back.
    private let plusEcho = UIImageView()
    private var besideGlyphs = [UIImageView]()

    /// The page menu's address row, which the field starts as, and how far its text is from its place then.
    private var origin: CGRect?
    private var originShift: CGFloat = 0

    /// The bar's own, so the two are the same as one takes over from the other.
    private let titleGlyph = BrowserMobileAddressButton()

    private let fieldBackground = UIView()
    private let plusGlyph = UIImageView(image: UIImage(
        systemName: "plus", withConfiguration: UIImage.SymbolConfiguration(pointSize: 20, weight: .semibold),
    ))
    private let table = UITableView(frame: .zero, style: .plain)
    /// Holds the suggestions from the field's middle down, so they scroll up
    /// behind the field; the field's capsule is cut out of it, so rows show
    /// around the capsule and never through it.
    private let suggestionsClip = UIView()
    private let capsuleCutout = CAShapeLayer()
    private let holdGesture = UILongPressGestureRecognizer()
    private var suggestions = BrowserMobileSearchSuggestions(query: "", candidates: [])
    /// The microphone and the eyes, which fade in with the field.
    private let scope = UIButton(type: .system)
    private var selectedSite: CoreSiteSearch?
    private var sites = [CoreSiteSearch]()
    private var offered: CoreSiteSearch?
    private let accessories = PassThroughView()
    private let micButton = UIButton(type: .system)
    private let eyesButton = UIButton(type: .system)
    private let clearButton = UIButton(type: .system)
    /// Clips the Incognito label, which slides out from under the eyes.
    private let incognitoClip = UIView()
    private let incognitoLabel = UILabel()
    private let incognitoNote = UILabel()
    /// Darkens the panel while Incognito is on.
    private let incognitoShade = UIView()
    private let webSuggestions = BrowserMobileWebSuggestions()
    /// What the accessories show now, to animate only what changes.
    private var shownIncognito: Bool?
    private var shownText: Bool?
    private let dictation = BrowserMobileDictation()
    /// The text before dictation started; what is heard goes after it.
    private var dictationPrefix = ""
    /// The suggestions scroll up through the field like a picker's wheel:
    /// slot 0 is the typed text, slot n the n-th suggestion, whose row sits
    /// behind the field. The field holds the text of the slot it rests on.
    private var slot = 0
    /// The typed text the suggestions are listed for while another slot
    /// fills the field.
    private var slotQuery: String?
    /// The slots' texts, in the field's font, scrolling through the field
    /// with the list while it moves.
    private let slotStrip = UIView()
    private var slotLabels = [UILabel]()
    private let slotHaptics = UISelectionFeedbackGenerator()

    /// When a finger last let go of the suggestions.
    private var suggestionsReleaseTime = -CFTimeInterval.infinity
    /// Where the finger was, in the pan's translation, when the list reached
    /// its top and the drag went on to move the panel; nil while it scrolls.
    private var panelPullStart: CGFloat?

    /// How many times wider than in the bar the field shows now.
    var collapsedSpread: CGFloat {
        guard let width = collapsedCapsule?.width, width > 0 else { return 1 }
        return (fieldBackground.layer.presentation() ?? fieldBackground.layer).bounds.width / width
    }

    /// The plus or the name that closes with the field.
    var collapsedGlyph: UIView { plusGlyph.isHidden ? titleGlyph : plusGlyph }

    /// A drag on the suggestions moves the panel instead of scrolling them.
    var isPullingPanel: Bool { panelPullStart != nil && table.isTracking }

    /// A finger is on the suggestions, so the keyboard may be following it.
    var isDraggingSuggestions: Bool { table.isTracking }

    /// A finger on the suggestions is pulling the keyboard down, or has just
    /// let it go: the keyboard leaves a moment after the release.
    var isPullingKeyboard: Bool {
        table.isTracking || CACurrentMediaTime() - suggestionsReleaseTime < 0.5
    }

    private var aiFirst: Bool {
        suggestions.assistant != nil && UserDefaults.standard.bool(forKey: BrowserMobileAISearch.firstKey)
    }

    /// The text the suggestions are for.
    private var query: String { slotQuery ?? field.typedText }

    /// Typed text has suggestions to scroll through the field.
    private var hasSlots: Bool {
        !isIncognito && !suggestions.items.isEmpty && !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    }

    private var hasText: Bool { field.text?.isEmpty == false }

    /// Compact on a short screen, where the keyboard leaves little room.
    private var rowHeight: CGFloat {
        traitCollection.verticalSizeClass == .compact ? Self.compactRowHeight : Self.rowHeight
    }

    /// The panel's own look at once: its traits follow only on the next pass.
    private var look: UITraitCollection { UITraitCollection(userInterfaceStyle: overrideUserInterfaceStyle) }

    override init(frame: CGRect) {
        super.init(frame: frame)
        accessibilityIdentifier = "browser.searchPanel"
        incognitoShade.backgroundColor = UIColor(white: 0, alpha: 0.57)
        incognitoShade.alpha = 0
        incognitoShade.isUserInteractionEnabled = false
        addSubview(incognitoShade)
        fieldBackground.layer.cornerRadius = Self.fieldHeight / 2
        fieldBackground.layer.cornerCurve = .continuous
        fieldBackground.layer.borderWidth = 1 / 3
        addSubview(fieldBackground)
        field.accessibilityIdentifier = "browser.searchField"
        field.accessibilityLabel = String(mobile: "Address")
        field.attributedPlaceholder = NSAttributedString(
            string: String(mobile: "Search…"),
            attributes: [
                .foregroundColor: Ink.placeholder,
                .font: UIFont.systemFont(ofSize: 19, weight: .semibold),
            ],
        )
        field.font = .systemFont(ofSize: 19)
        field.textColor = Ink.text
        // A blue caret, as on the system's own fields over dark glass.
        field.tintColor = Self.caretColor
        field.keyboardType = .webSearch
        field.returnKeyType = .go
        field.enablesReturnKeyAutomatically = true
        field.autocorrectionType = .no
        field.autocapitalizationType = .none
        field.smartQuotesType = .no
        field.smartDashesType = .no
        field.spellCheckingType = .no
        field.clearButtonMode = .never
        field.delegate = self
        field.addTarget(self, action: #selector(textChanged), for: .editingChanged)
        fieldBackground.addSubview(field)
        plusGlyph.contentMode = .center
        plusGlyph.alpha = 0
        fieldBackground.addSubview(plusGlyph)
        titleGlyph.alpha = 0
        titleGlyph.isAccessibilityElement = false
        titleGlyph.accessibilityIdentifier = nil
        titleGlyph.isUserInteractionEnabled = false
        fieldBackground.addSubview(titleGlyph)
        configureAccessories()
        table.backgroundColor = .clear
        table.separatorStyle = .none
        table.insetsContentViewsToSafeArea = false
        table.contentInsetAdjustmentBehavior = .never
        table.rowHeight = rowHeight
        table.dataSource = self
        table.delegate = self
        // Once the list is at its top, a drag down moves the panel and then
        // takes the keyboard with it as the finger reaches it; search closes
        // after the keyboard. See scrollViewDidScroll.
        table.keyboardDismissMode = .interactive
        // The first row starts under the field; scrolled up, rows pass behind it.
        table.contentInset.top = Self.fieldHeight / 2 + Self.suggestionsTopInset
        table.contentOffset.y = -table.contentInset.top
        table.alwaysBounceVertical = true
        table.showsVerticalScrollIndicator = false
        table.register(Cell.self, forCellReuseIdentifier: "Suggestion")
        table.accessibilityIdentifier = "browser.searchSuggestions"
        suggestionsClip.addSubview(table)
        capsuleCutout.fillRule = .evenOdd
        suggestionsClip.layer.mask = capsuleCutout
        insertSubview(suggestionsClip, belowSubview: fieldBackground)
        slotStrip.clipsToBounds = true
        slotStrip.isUserInteractionEnabled = false
        slotStrip.isHidden = true
        addSubview(slotStrip)
        // Holding a suggested search puts it in the field to go on typing.
        holdGesture.addTarget(self, action: #selector(heldSuggestion(_:)))
        holdGesture.delegate = self
        table.addGestureRecognizer(holdGesture)
        incognitoNote.text = String(mobile: "You’re browsing Incognito")
        incognitoNote.font = .systemFont(ofSize: 20, weight: .medium)
        incognitoNote.textColor = UIColor(white: 1, alpha: 0.5)
        incognitoNote.textAlignment = .center
        incognitoNote.accessibilityIdentifier = "browser.searchIncognitoNote"
        addSubview(incognitoNote)
        updateAccessories(animated: false)
        applyFieldLook()
        webSuggestions.onChange = { [weak self] in
            // A suggestion in the field keeps the list it came from.
            guard let self, slot == 0 else { return }
            refresh(complete: false, asks: false)
        }
        NotificationCenter.default.addObserver(
            self, selector: #selector(stopDictation), name: UIApplication.didEnterBackgroundNotification, object: nil,
        )
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        if table.rowHeight != rowHeight {
            table.rowHeight = rowHeight
            table.reloadData()
        }
        let fieldWidth = min(bounds.width - Self.margin * 2, Self.maxFieldWidth)
        let full = CGRect(
            x: ((bounds.width - fieldWidth) / 2).rounded(), y: Self.fieldTop, width: fieldWidth,
            height: Self.fieldHeight,
        )
        // The suggestions keep the field's margins on either side of it.
        let column = full.insetBy(dx: -Self.margin, dy: 0)
        let capsule = collapsedCapsule ?? BrowserMobilePhoneBarView.capsuleFrame(width: bounds.width)
        let frame = origin ?? (isFieldExpanded ? full : liftedCapsule(capsule, field: full))
        fieldBackground.frame = frame
        fieldBackground.layer.cornerRadius = frame.height / 2
        // The text and the icons at its end keep the full width, so they do
        // not reflow while the capsule widens; the capsule clips them.
        // Out of a floating bar the field widens away from the plus, and the icons wait at its end.
        accessories.frame = CGRect(
            x: collapsedCapsule == nil ? 0 : frame.width - full.width, y: 0, width: full.width, height: frame.height,
        )
        let eyesX = full.width - Self.eyesInset
        eyesButton.frame = CGRect(x: eyesX - 22, y: (frame.height - 44) / 2, width: 44, height: 44)
        micButton.frame = eyesButton.frame.offsetBy(dx: -Self.accessorySpacing, dy: 0)
        clearButton.frame = eyesButton.frame
        // The label hides under the eyes' left edge and slides out of it.
        let clipEnd = eyesX - 12
        incognitoClip.frame = CGRect(x: 0, y: 0, width: max(clipEnd, 0), height: frame.height)
        incognitoLabel.sizeToFit()
        let labelSize = incognitoLabel.bounds.size
        let labelShownX = clipEnd - 8 - labelSize.width
        incognitoLabel.frame = CGRect(
            x: isIncognito ? labelShownX : clipEnd, y: (frame.height - labelSize.height) / 2,
            width: labelSize.width, height: labelSize.height,
        )
        let fieldEnd = hasText
            ? clearButton.frame.minX + 4
            : isIncognito ? labelShownX - 6 : micButton.frame.minX + 4
        let chip = min(max(0, fieldEnd * 0.46), scope.intrinsicContentSize.width + 20)
        scope.frame = CGRect(x: 10, y: (frame.height - 30) / 2, width: chip, height: 30)
        let start: CGFloat = selectedSite == nil ? 24 : chip + 18
        field.frame = CGRect(x: start + originShift, y: 0, width: max(fieldEnd - start, 0), height: frame.height)
        let glyphSide = BrowserMobilePhoneBarView.controlHeight
        // The title's own middle is the capsule's, and the plus keeps its place in the capsule as that widens.
        let shift = (isPlusInMiddle ? 0 : collapsedPlusShift) * frame.width / max(capsule.width, 1)
        let glyphX = isFieldExpanded && collapsedPlusShift == 0 ? 4 : (frame.width - glyphSide) / 2 + shift
        plusGlyph.frame = CGRect(
            x: glyphX, y: (frame.height - glyphSide) / 2, width: glyphSide, height: glyphSide,
        )
        titleGlyph.openWidth = capsule.width
        titleGlyph.bounds = CGRect(origin: .zero, size: capsule.size)
        titleGlyph.center = CGPoint(x: frame.width / 2, y: frame.height / 2)
        placeBesideGlyphs()
        // From the field's middle down: nothing shows above the field, only
        // around the lower half of its rounded ends.
        suggestionsClip.frame = CGRect(
            x: column.minX, y: full.midY, width: column.width, height: max(bounds.height - full.midY, 0),
        )
        table.frame = suggestionsClip.bounds
        // The list clips itself at its animated bottom; the mask only cuts
        // the field out at the top, and reaches the window's bottom so a
        // panel changing height in an animation is never cut short early.
        var maskBounds = suggestionsClip.bounds
        maskBounds.size.height = max(maskBounds.height, window?.bounds.height ?? 0)
        let cutout = UIBezierPath(rect: maskBounds)
        cutout.append(UIBezierPath(
            roundedRect: full.offsetBy(dx: -column.minX, dy: -full.midY), cornerRadius: full.height / 2,
        ))
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        capsuleCutout.frame = maskBounds
        capsuleCutout.path = cutout.cgPath
        CATransaction.commit()
        // Room under the last row, so it too can scroll up behind the field.
        let bottomInset = hasSlots ? max(table.bounds.height - rowHeight / 2, 0) : 0
        if table.contentInset.bottom != bottomInset { table.contentInset.bottom = bottomInset }
        layoutSlots()
        let listTop = full.maxY + Self.suggestionsTopInset
        incognitoNote.frame = CGRect(
            x: full.minX, y: listTop, width: full.width, height: max(bounds.height - listTop, 0),
        )
        incognitoShade.frame = bounds
    }

    override func gestureRecognizerShouldBegin(_ gesture: UIGestureRecognizer) -> Bool {
        // Only on a suggested search, so the tabs' rows keep their menu.
        guard gesture === holdGesture else { return super.gestureRecognizerShouldBegin(gesture) }
        return fillableSearch(at: gesture.location(in: table)) != nil
    }

    /// What a suggestion puts in the field: its search or address, or a
    /// tab's page address.
    static func slotText(_ item: BrowserMobileSearchSuggestions.Item) -> String {
        if item.isScoped { return item.title }
        switch item.kind {
        case .address(let text), .search(let text): return text
        case .tab:
            guard var page = item.iconPage else { return item.title }
            for scheme in ["https://", "http://"] where page.hasPrefix(scheme) {
                page.removeFirst(scheme.count)
            }
            return page
        }
    }

    /// As a finger lifts the field, nothing in it travels: the title and the plus beside it are gone by `plusSwapPoint`
    /// of the way, and only then the plus in the middle comes in.
    private static func plusSwap(_ way: CGFloat) -> (beside: CGFloat, middle: CGFloat) {
        (max(1 - way / plusSwapPoint, 0), min(max((way - plusSwapPoint) / 0.4, 0), 1))
    }

    /// Lays the field out as the full-width field or as the New Tab capsule;
    /// call it inside an animation to morph between them.
    func setFieldExpanded(_ expanded: Bool) {
        isFieldExpanded = expanded
        lift = 0
        // Let go in the middle, the plus fades there as the field opens.
        if !expanded { isPlusInMiddle = false }
        fieldBackground.clipsToBounds = true
        setNeedsLayout()
        layoutIfNeeded()
        applyFieldLook()
        // The plus fades as the capsule starts to widen and the placeholder
        // comes in after it, so the two do not overlap.
        let inAnimation = UIView.inheritedAnimationDuration > 0
        // A panel out of a floating bar starts narrower than its rows, which wait until they fit.
        let showsSuggestions = expanded || collapsedCapsule == nil
        guard inAnimation else {
            field.alpha = expanded ? 1 : 0
            accessories.alpha = field.alpha
            suggestionsClip.alpha = showsSuggestions ? 1 : 0
            plusGlyph.alpha = expanded ? 0 : 1
            showTitle(plusGlyph.alpha)
            return
        }
        UIView.animate(withDuration: expanded ? 0.12 : 0.2, delay: expanded ? 0 : 0.08, options: [
            .allowUserInteraction,
            .beginFromCurrentState,
            .overrideInheritedDuration,
            .overrideInheritedCurve,
        ]) {
            self.plusGlyph.alpha = expanded ? 0 : 1
            self.showTitle(self.plusGlyph.alpha)
        }
        UIView.animate(withDuration: expanded ? 0.2 : 0.1, delay: expanded ? 0.08 : 0, options: [
            .allowUserInteraction,
            .beginFromCurrentState,
            .overrideInheritedDuration,
            .overrideInheritedCurve,
        ]) {
            self.field.alpha = expanded ? 1 : 0
            self.accessories.alpha = self.field.alpha
        }
        UIView.animate(
            withDuration: showsSuggestions ? 0.2 : 0.08,
            delay: showsSuggestions ? 0.16 : 0,
            options: [
                .allowUserInteraction,
                .beginFromCurrentState,
                .overrideInheritedDuration,
                .overrideInheritedCurve,
            ],
        ) {
            self.suggestionsClip.alpha = showsSuggestions ? 1 : 0
        }
    }

    /// Stands the field in the page menu's address row, with nothing of its own showing yet; `settle()` turns
    /// it into the field.
    func start(as row: BrowserMobileAddressRow) {
        origin = row.frame
        setFieldExpanded(true)
        for view in [field, accessories, suggestionsClip] { view.alpha = 0 }
        fieldBackground.backgroundColor = .clear
        fieldBackground.layer.borderColor = UIColor.clear.cgColor
    }

    /// Puts the name inside the field's address over the row's own, once the field has the keyboard and shows the
    /// part of a long address it will. Returns where the field stands and where the name does in it; nil when the name
    /// is not in sight there.
    func align(with row: BrowserMobileAddressRow) -> (field: CGRect, nameMidX: CGFloat?, nameScale: CGFloat) {
        let width = min(bounds.width - Self.margin * 2, Self.maxFieldWidth)
        let full = CGRect(
            x: ((bounds.width - width) / 2).rounded(), y: Self.fieldTop, width: width, height: Self.fieldHeight,
        )
        let scale = (field.font?.pointSize ?? 17) / BrowserMobileSiteName.font.pointSize
        guard !row.name.isEmpty, let found = field.text?.range(of: row.name), let text = field.text,
              let from = field.position(
                  from: field.beginningOfDocument, offset: text.utf16.distance(
                      from: text.startIndex,
                      to: found.lowerBound,
                  ),
              ),
              let to = field.position(from: from, offset: row.name.utf16.count)
        else { return (full, nil, scale) }
        let middle = (field.caretRect(for: from).midX + field.caretRect(for: to).midX) / 2
        guard field.bounds.contains(CGPoint(x: middle, y: field.bounds.midY)) else { return (full, nil, scale) }
        let place = field.frame.minX - originShift + middle
        originShift = row.nameMidX - row.frame.minX - place
        setNeedsLayout()
        layoutIfNeeded()
        return (full, full.minX + place, scale)
    }

    /// Out of the row and into the field: call it inside an animation.
    func settle() {
        origin = nil
        originShift = 0
        setNeedsLayout()
        layoutIfNeeded()
        applyFieldLook()
    }

    /// What the menu had no place for comes in as its rows leave.
    func fadeInAfterMenu() {
        UIView.animate(
            withDuration: 0.12,
            delay: 0.04,
            options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseInOut],
        ) {
            self.field.alpha = 1
        }
        UIView.animate(
            withDuration: 0.18,
            delay: 0.1,
            options: [.allowUserInteraction, .beginFromCurrentState, .curveEaseOut],
        ) {
            self.accessories.alpha = 1
            self.suggestionsClip.alpha = 1
        }
    }

    /// The field closes with the plus beside the title again: that one comes in at its place as the one in the middle
    /// fades. False if it is there.
    func returnPlus() -> Bool {
        guard isPlusInMiddle else { return false }
        isPlusInMiddle = false
        plusEcho.image = plusGlyph.image
        plusEcho.tintColor = plusGlyph.tintColor
        plusEcho.contentMode = .center
        plusEcho.autoresizingMask = [
            .flexibleLeftMargin, .flexibleRightMargin, .flexibleTopMargin, .flexibleBottomMargin,
        ]
        plusEcho.frame = plusGlyph.frame
        plusEcho.alpha = plusGlyph.alpha
        fieldBackground.addSubview(plusEcho)
        UIView.animate(withDuration: 0.1, delay: 0, options: [.allowUserInteraction]) { self.plusEcho.alpha = 0 }
        setNeedsLayout()
        // Out of the open field it comes in as the field closes. Here it still shows, and the layer's own fade starts
        // it from nothing.
        guard !isFieldExpanded else { return true }
        plusGlyph.alpha = 1
        let fade = CABasicAnimation(keyPath: "opacity")
        fade.fromValue = 0
        fade.toValue = 1
        fade.duration = 0.16
        fade.beginTime = plusGlyph.layer.convertTime(CACurrentMediaTime(), from: nil) + 0.1
        fade.fillMode = .backwards
        plusGlyph.layer.add(fade, forKey: "return")
        return true
    }

    /// A finger lifts the panel out of a floating bar: its rows show as it gets as wide as they are, and what it grew
    /// out of turns white as the glass turns into the panel's own. The plus or the name stays in its capsule, which
    /// widens into the field once the finger lets go. A title and the plus beside it leave, and a plus
    /// comes in in the middle.
    func setLift(seat: CGFloat, glass: CGFloat) {
        lift = seat
        let swap = Self.plusSwap(seat)
        for glyph in besideGlyphs { glyph.alpha = swap.beside }
        if collapsedPlusShift != 0 {
            titleGlyph.alpha = swap.beside
            isPlusInMiddle = seat > Self.plusSwapPoint
            plusGlyph.alpha = isPlusInMiddle ? swap.middle : swap.beside
        }
        setNeedsLayout()
        layoutIfNeeded()
        suggestionsClip.alpha = max(seat * 2 - 1, 0)
        let bar = UITraitCollection(userInterfaceStyle: collapsedStyle)
        // Quickly, while the glass is still light enough for the one and dark enough for the other.
        let turn = min(max((glass - 0.3) / 0.15, 0), 1)
        let text = Ink.text.resolvedColor(with: look)
        plusGlyph.tintColor = BrowserMobileBackdrop.glyph.resolvedColor(with: bar).mixed(with: text, by: turn)
        colorTitle(UIColor.label.resolvedColor(with: bar).mixed(with: text, by: turn))
        fieldBackground.backgroundColor = faded(Ink.seat, seat)
        fieldBackground.layer.borderColor = faded(Ink.border, seat).cgColor
    }

    /// Whether a downward drag at `point` should move the panel rather than
    /// scroll the suggestions.
    func dragMovesPanel(at point: CGPoint, downward: Bool) -> Bool {
        guard suggestionsClip.frame.contains(point), point.y >= fieldBackground.frame.maxY else { return true }
        // With the keyboard up the suggestions take the drag, so it can pull the keyboard down.
        guard !field.isFirstResponder else { return false }
        return downward && table.contentOffset.y <= -table.adjustedContentInset.top + 1
    }

    /// Fills the field and the suggestions without focusing it.
    func prepare(text: String) {
        sites = BrowserMobileSiteSearch.enabled()
        selectedSite = nil
        scope.alpha = 0
        resetSlots()
        field.replaceText(text)
        refresh(complete: false)
        updateAccessories(animated: false)
    }

    /// Stops dictation, leaving what was heard in the field.
    @objc func stopDictation() {
        dictation.stop()
    }

    func focus(selectsAfter delay: TimeInterval? = nil) {
        field.becomeFirstResponder()
        guard let text = field.text, !text.isEmpty else { return }
        // The selection's handles show whatever the field's opacity, so out of a floating bar they wait for the field.
        DispatchQueue.main
            .asyncAfter(deadline: .now() + (delay ?? (collapsedCapsule == nil ? 0 : 0.2))) { [weak self] in
                guard let self, field.isFirstResponder, field.text == text else { return }
                field.selectAll(nil)
            }
    }

    func textFieldShouldClear(_: UITextField) -> Bool {
        field.replaceText(field.text ?? "")
        return true
    }

    func textFieldDidChangeSelection(_: UITextField) {
        field.noteSelectionChange()
    }

    func textFieldShouldReturn(_ textField: UITextField) -> Bool {
        guard textField.markedTextRange == nil else { return false }
        field.keepCompletion()
        let text = (textField.text ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return false }
        dictation.stop()
        if slot > 0, suggestions.items.indices.contains(slot - 1),
           textField.text == Self.slotText(suggestions.items[slot - 1])
        {
            choose(slot - 1)
            return true
        }
        if let site = selectedSite {
            guard let url = coreSiteSearchUrl(urlTemplate: site.urlTemplate, query: text) else { return false }
            onSubmit?(url)
        } else if aiFirst, BrowserNavigationResolver().resolve(text)?.kind == .search,
                  let assistant = suggestions.assistant
        {
            askAssistant(assistant, query: text)
        } else {
            onSubmit?(text)
        }
        return true
    }

    func scrollViewWillBeginDragging(_: UIScrollView) {
        panelPullStart = nil
        if hasSlots { slotHaptics.prepare() }
    }

    /// With the keyboard up, a drag scrolls the suggestions until they reach
    /// their top; from there on it moves the panel, down and back up past its
    /// place, while the list holds still.
    func scrollViewDidScroll(_ scrollView: UIScrollView) {
        let top = -scrollView.adjustedContentInset.top
        if hasSlots, panelPullStart == nil {
            setSlot(nearestSlot(to: scrollView.contentOffset.y))
        }
        layoutSlots()
        guard scrollView.isTracking, field.isFirstResponder else {
            // The list stays put through the release of a drag that moved the panel.
            if panelPullStart != nil, scrollView.contentOffset.y < top { scrollView.contentOffset.y = top }
            return
        }
        // In the window, as the panel itself moves under the finger.
        let translation = scrollView.panGestureRecognizer.translation(in: nil).y
        if panelPullStart == nil {
            guard scrollView.contentOffset.y < top else { return }
            panelPullStart = translation - (top - scrollView.contentOffset.y)
        }
        if scrollView.contentOffset.y != top {
            scrollView.contentOffset.y = top
        }
        onPanelPull?(translation - (panelPullStart ?? translation))
    }

    func scrollViewWillEndDragging(
        _ scrollView: UIScrollView, withVelocity _: CGPoint, targetContentOffset: UnsafeMutablePointer<CGPoint>,
    ) {
        suggestionsReleaseVelocity = scrollView.panGestureRecognizer.velocity(in: nil).y
        guard panelPullStart == nil else {
            targetContentOffset.pointee.y = -scrollView.adjustedContentInset.top
            return
        }
        // The list comes to rest with a slot's text centered in the field.
        let target = targetContentOffset.pointee.y
        if hasSlots, target > -scrollView.adjustedContentInset.top {
            targetContentOffset.pointee.y = slotOffset(nearestSlot(to: target))
        }
    }

    func scrollViewDidEndDragging(_: UIScrollView, willDecelerate _: Bool) {
        suggestionsReleaseTime = CACurrentMediaTime()
        if panelPullStart != nil {
            onPanelPull?(nil)
        }
    }

    func tableView(_: UITableView, numberOfRowsInSection _: Int) -> Int { suggestions.items.count }

    func tableView(_ tableView: UITableView, cellForRowAt indexPath: IndexPath) -> UITableViewCell {
        let cell = tableView.dequeueReusableCell(withIdentifier: "Suggestion", for: indexPath) as! Cell
        let assistant = indexPath.row == (offered == nil ? 0 : 1) ? suggestions.assistant : nil
        cell.isDark = overrideUserInterfaceStyle != .light
        cell.show(
            suggestions.items[indexPath.row],
            typed: query.trimmingCharacters(in: .whitespacesAndNewlines),
            assistant: assistant,
        )
        if assistant != nil, aiFirst { cell.showWebAlternative() }
        return cell
    }

    func tableView(_ tableView: UITableView, didSelectRowAt indexPath: IndexPath) {
        tableView.deselectRow(at: indexPath, animated: false)
        choose(indexPath.row)
    }

    func tableView(
        _: UITableView, contextMenuConfigurationForRowAt indexPath: IndexPath, point _: CGPoint,
    ) -> UIContextMenuConfiguration? {
        guard suggestions.items.indices.contains(indexPath.row) else { return nil }
        let item = suggestions.items[indexPath.row]
        guard case .tab = item.kind else { return nil }
        return UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { [weak self] _ in
            let page = item.iconPage.flatMap(URL.init(string:))
            return UIMenu(title: page.map(BrowserWebKitEngine.menuTitle) ?? "", children: [
                UIAction(
                    title: String(mobile: "Remove Suggestion"), image: UIImage(systemName: "trash"),
                ) { _ in
                    self?.onRemove?(item)
                },
            ])
        }
    }

    func gestureRecognizer(_: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith _: UIGestureRecognizer) -> Bool {
        true
    }

    func reloadIcons() {
        for cell in table.visibleCells.compactMap({ $0 as? Cell }) {
            cell.reloadIcon()
        }
    }

    /// Starts listening, as the microphone button does.
    func startDictation() {
        guard !dictation.isListening else { return }
        toggleDictation()
    }

    private func liftedCapsule(_ capsule: CGRect, field: CGRect) -> CGRect {
        guard lift > 0 else { return capsule }
        let width = min(capsule.width, field.width)
        let seat = CGRect(x: field.midX - width / 2, y: field.minY, width: width, height: field.height)
        return BrowserMobileFloatingBarLayout.mix(capsule, seat, lift)
    }

    private func configureAccessories() {
        accessories.alpha = 0
        fieldBackground.addSubview(accessories)
        scope.titleLabel?.font = .systemFont(ofSize: 14, weight: .semibold)
        scope.titleLabel?.lineBreakMode = .byTruncatingTail
        scope.tintColor = .white
        scope.layer.cornerRadius = 15
        scope.layer.cornerCurve = .continuous
        scope.accessibilityIdentifier = "browser.search.site"
        scope.alpha = 0
        scope.addAction(UIAction { [weak self] _ in self?.changeSite(nil) }, for: .touchUpInside)
        accessories.addSubview(scope)
        field.onDeleteEmpty = { [weak self] in
            if self?.selectedSite != nil { self?.changeSite(nil) }
        }
        for button in [micButton, eyesButton] {
            button.tintColor = Ink.idle
            accessories.addSubview(button)
        }
        micButton.accessibilityIdentifier = "browser.searchDictation"
        micButton.addAction(UIAction { [weak self] _ in self?.toggleDictation() }, for: .touchUpInside)
        eyesButton.accessibilityIdentifier = "browser.searchIncognito"
        eyesButton.accessibilityLabel = String(mobile: "Incognito")
        eyesButton.addAction(UIAction { [weak self] _ in self?.toggleIncognito() }, for: .touchUpInside)
        incognitoLabel.text = String(mobile: "Incognito")
        incognitoLabel.font = .systemFont(ofSize: 13)
        incognitoLabel.textColor = Ink.idle
        incognitoLabel.isAccessibilityElement = false
        incognitoClip.clipsToBounds = true
        incognitoClip.isUserInteractionEnabled = false
        incognitoClip.addSubview(incognitoLabel)
        accessories.addSubview(incognitoClip)
        clearButton.setImage(UIImage(
            systemName: "xmark.circle.fill",
            withConfiguration: UIImage.SymbolConfiguration(pointSize: 17, weight: .regular),
        ), for: .normal)
        clearButton.tintColor = Ink.clear
        clearButton.accessibilityIdentifier = "browser.searchClear"
        clearButton.accessibilityLabel = String(mobile: "Clear text")
        clearButton.addAction(UIAction { [weak self] _ in self?.clearText() }, for: .touchUpInside)
        accessories.addSubview(clearButton)
        dictation.onListeningChange = { [weak self] _ in self?.updateAccessories(animated: false) }
        dictation.onError = { [weak self] reason in self?.onDictationError?(reason) }
        dictation.onText = { [weak self] text in
            guard let self else { return }
            resetSlots()
            field.replaceText(dictationPrefix + text)
            refresh(complete: false)
            updateAccessories(animated: true)
        }
    }

    /// Shows the microphone and the eyes, or the clear button once there is
    /// text; with Incognito on, the eyes fill, the label slides out from under
    /// them, the microphone goes and the panel darkens.
    private func updateAccessories(animated: Bool) {
        let symbol = { (name: String) in
            UIImage(systemName: name, withConfiguration: UIImage.SymbolConfiguration(pointSize: 17, weight: .regular))
        }
        let listening = dictation.isListening
        micButton.setImage(symbol(listening ? "mic.fill" : "mic"), for: .normal)
        micButton.tintColor = listening ? .systemRed : Ink.idle
        micButton.accessibilityLabel = listening
            ? String(mobile: "Stop Dictation")
            : String(mobile: "Dictate")
        eyesButton.accessibilityTraits = isIncognito ? [.button, .selected] : .button
        let incognito = isIncognito
        let text = hasText
        let incognitoChanged = shownIncognito != nil && shownIncognito != incognito
        let textChanged = shownText != nil && shownText != text
        let eyes = symbol(incognito ? "eyes" : "eyes.inverse")
        if animated, incognitoChanged {
            UIView.transition(
                with: eyesButton,
                duration: 0.12,
                options: [.transitionCrossDissolve, .allowUserInteraction],
            ) {
                self.eyesButton.setImage(eyes, for: .normal)
                self.eyesButton.tintColor = incognito ? Ink.active : Ink.idle
            }
        } else {
            eyesButton.setImage(eyes, for: .normal)
            eyesButton.tintColor = incognito ? Ink.active : Ink.idle
        }
        shownIncognito = incognito
        shownText = text
        let controls = {
            self.micButton.alpha = incognito || text ? 0 : 1
            self.eyesButton.alpha = text ? 0 : 1
            self.incognitoClip.alpha = text ? 0 : 1
            self.clearButton.alpha = text ? 1 : 0
        }
        let mood = {
            self.incognitoShade.alpha = incognito ? 1 : 0
            self.matchStyle()
            self.applyFieldLook()
            self.table.alpha = incognito ? 0 : 1
            self.incognitoNote.alpha = incognito ? 1 : 0
        }
        micButton.isUserInteractionEnabled = !incognito && !text
        eyesButton.isUserInteractionEnabled = !text
        clearButton.isUserInteractionEnabled = text
        table.isUserInteractionEnabled = !incognito
        incognitoNote.isHidden = false
        setNeedsLayout()
        guard animated, incognitoChanged || textChanged else {
            controls()
            mood()
            layoutIfNeeded()
            return
        }
        let options: UIView.AnimationOptions = [.beginFromCurrentState, .allowUserInteraction]
        if incognitoChanged, incognito {
            // The microphone goes at once while the label slides out and the
            // panel darkens.
            UIView.animate(withDuration: 0.1, delay: 0, options: options.union(.curveLinear), animations: controls)
            UIView
                .browserSpring(springDuration: 0.35, bounce: 0, initialSpringVelocity: 0, delay: 0, options: options) {
                    self.layoutIfNeeded()
                }
            UIView.animate(withDuration: 0.2, delay: 0, options: options.union(.curveEaseOut), animations: mood)
        } else if incognitoChanged {
            // The label slides back under the eyes before the microphone returns.
            UIView.animate(withDuration: 0.2, delay: 0, options: options.union(.curveEaseInOut)) {
                self.layoutIfNeeded()
            }
            UIView.animate(withDuration: 0.1, delay: 0.18, options: options.union(.curveLinear), animations: controls)
            UIView.animate(withDuration: 0.22, delay: 0, options: options.union(.curveEaseOut), animations: mood)
        } else {
            UIView.animate(withDuration: 0.15, delay: 0, options: options.union(.curveEaseOut)) {
                controls()
                self.layoutIfNeeded()
            }
        }
    }

    /// The list's offset with `slot` resting in the field: its row's middle
    /// at the list's top edge, which runs through the field's middle.
    private func slotOffset(_ slot: Int) -> CGFloat {
        guard slot > 0 else { return -table.adjustedContentInset.top }
        return CGFloat(slot - 1) * rowHeight + rowHeight / 2
    }

    private func nearestSlot(to offset: CGFloat) -> Int {
        let first = slotOffset(1)
        guard offset > (slotOffset(0) + first) / 2 else { return 0 }
        let row = ((offset - first) / rowHeight).rounded()
        return min(max(Int(row) + 1, 1), suggestions.items.count)
    }

    /// Puts the slot's text in the field, with a tick as it arrives.
    private func setSlot(_ newSlot: Int) {
        guard newSlot != slot, newSlot <= suggestions.items.count else { return }
        if slot == 0 { slotQuery = field.typedText }
        slot = newSlot
        slotHaptics.selectionChanged()
        slotHaptics.prepare()
        if newSlot == 0 {
            field.replaceText(slotQuery ?? "")
            slotQuery = nil
        } else {
            field.replaceText(Self.slotText(suggestions.items[newSlot - 1]))
        }
    }

    /// Back to the typed text, as when it is edited.
    private func resetSlots() {
        guard slot > 0 else { return }
        field.replaceText(slotQuery ?? field.typedText)
        slot = 0
        slotQuery = nil
        scrollToFirstSlot()
    }

    private func scrollToFirstSlot() {
        let top = -table.adjustedContentInset.top
        if table.contentOffset.y > top { table.setContentOffset(CGPoint(x: 0, y: top), animated: false) }
    }

    private func rebuildSlotLabels() {
        let count = hasSlots ? suggestions.items.count + 1 : 0
        while slotLabels.count < count {
            let label = UILabel()
            label.font = field.font
            label.textColor = Ink.text
            label.lineBreakMode = .byClipping
            slotStrip.addSubview(label)
            slotLabels.append(label)
        }
        while slotLabels.count > count {
            slotLabels.removeLast().removeFromSuperview()
        }
        for (index, label) in slotLabels.enumerated() {
            label.text = index == 0 ? query : Self.slotText(suggestions.items[index - 1])
        }
    }

    /// While the list moves off a resting slot, the field's own text gives
    /// way to the slots' texts, which ride the rows through the field and
    /// show only inside it.
    private func layoutSlots() {
        let offset = table.contentOffset.y
        let moving = hasSlots && panelPullStart == nil && slotLabels.count == suggestions.items.count + 1
            && abs(offset - slotOffset(slot)) > 0.5
        if slotStrip.isHidden == moving {
            slotStrip.isHidden = !moving
            field.textColor = moving ? .clear : Ink.text
            field.tintColor = moving ? .clear : Self.caretColor
        }
        guard moving else { return }
        let box = fieldBackground.frame
        slotStrip.frame = CGRect(
            x: box.minX + field.frame.minX,
            y: box.minY,
            width: field.frame.width,
            height: box.height,
        )
        for (index, label) in slotLabels.enumerated() {
            label.frame = CGRect(
                x: 0, y: slotOffset(index) - offset, width: slotStrip.bounds.width, height: box.height,
            )
        }
    }

    /// Incognito darkens the panel in either look.
    private func matchStyle() {
        let style = isIncognito ? .dark : panelStyle
        // A keyboard that is up keeps its look, since changing it takes the keyboard down and up again; the next one
        // has
        // the panel's.
        if !field.isFirstResponder { field.keyboardAppearance = style == .dark ? .dark : .light }
        guard overrideUserInterfaceStyle != style else { return }
        overrideUserInterfaceStyle = style
        // An icon too dark for the dark panel has a plate there.
        table.reloadData()
    }

    /// They keep their places in the capsule as it widens, as the plus does.
    private func placeBesideGlyphs() {
        let size = fieldBackground.bounds.size
        let spread = size.width / max(collapsedCapsule?.width ?? size.width, 1)
        for (glyph, view) in zip(collapsedBeside, besideGlyphs) {
            view.center = CGPoint(x: size.width / 2 + glyph.shift * spread, y: size.height / 2)
        }
    }

    private func showTitle(_ alpha: CGFloat) {
        titleGlyph.alpha = alpha
        for glyph in besideGlyphs { glyph.alpha = alpha }
    }

    private func colorTitle(_ color: UIColor) {
        titleGlyph.color = color
        for glyph in besideGlyphs { glyph.tintColor = color }
    }

    private func faded(_ color: UIColor, _ share: CGFloat) -> UIColor {
        let color = color.resolvedColor(with: look)
        return color.withAlphaComponent(color.cgColor.alpha * share)
    }

    /// The field's fill over the panel, or the bar's New Tab button.
    private func applyFieldLook() {
        let bar = UITraitCollection(userInterfaceStyle: collapsedStyle)
        if !isFieldExpanded {
            plusGlyph.tintColor = BrowserMobileBackdrop.glyph.resolvedColor(with: bar)
            colorTitle(UIColor.label.resolvedColor(with: bar))
        }
        if isFieldExpanded {
            fieldBackground.backgroundColor = isIncognito ? UIColor(white: 1, alpha: 0.13) : Ink.field
            fieldBackground.layer.borderColor = Ink.border.resolvedColor(with: look).cgColor
        } else {
            // Over the floating bar's glass the closed field is the glass itself.
            fieldBackground.backgroundColor = collapsedCapsule == nil
                ? BrowserMobileBackdrop.buttonFill.resolvedColor(with: bar)
                : .clear
            fieldBackground.layer.borderColor = collapsedCapsule == nil
                ? BrowserMobileBackdrop.buttonBorder.resolvedColor(with: bar).cgColor
                : UIColor.clear.cgColor
        }
    }

    /// The suggested search, other than the typed text, in the row at `point`.
    private func fillableSearch(at point: CGPoint) -> String? {
        guard let indexPath = table.indexPathForRow(at: point), suggestions.items.indices.contains(indexPath.row),
              case .search(let text) = suggestions.items[indexPath.row].kind,
              text != query.trimmingCharacters(in: .whitespacesAndNewlines)
        else { return nil }
        return text
    }

    @objc private func heldSuggestion(_ gesture: UILongPressGestureRecognizer) {
        guard gesture.state == .began, let text = fillableSearch(at: gesture.location(in: table)) else { return }
        UIImpactFeedbackGenerator(style: .light).impactOccurred()
        dictation.stop()
        resetSlots()
        field.replaceText(text)
        refresh(complete: false)
        updateAccessories(animated: true)
    }

    private func askAssistant(_ assistant: BrowserMobileAISearch, query: String) {
        guard !isIncognito else { return }
        if assistant == .openArcChat { onChat?(query) }
        else if let url = assistant.address(for: query) { onSubmit?(url) }
    }

    private func choose(_ index: Int) {
        if index == 0, let offered { changeSite(offered)
            return
        }
        let item = suggestions.items[index]
        if case .search(let query) = item.kind, let assistant = suggestions.assistant,
           !isIncognito, aiFirst != (index == (offered == nil ? 0 : 1))
        {
            askAssistant(assistant, query: query)
        } else {
            onSelect?(item)
        }
    }

    @objc private func acceptSite() {
        if let offered { changeSite(offered) }
    }

    private func changeSite(_ site: CoreSiteSearch?) {
        resetSlots()
        selectedSite = site
        if let site {
            field.replaceText("")
            scope.setTitle(site.name + "  ×", for: .normal)
            scope.accessibilityLabel = BrowserStrings.commandBarSiteSearchScope(site.name)
            let rgb = UInt32(site.colorHex ?? "", radix: 16) ?? 0x395EBA
            scope.backgroundColor = UIColor(
                displayP3Red: CGFloat(rgb >> 16) / 255,
                green: CGFloat(rgb >> 8 & 255) / 255,
                blue: CGFloat(rgb & 255) / 255,
                alpha: 1,
            )
            scope.setTitleColor((rgb >> 8 & 255) > 165 ? .black : .white, for: .normal)
        }
        refresh(complete: false)
        updateAccessories(animated: false)
        scope.transform = .identity
        if site != nil, !UIAccessibility.isReduceMotionEnabled {
            scope.transform = CGAffineTransform(translationX: 0, y: 22).scaledBy(x: 0.86, y: 0.86)
        }
        UIView.browserSpring(
            springDuration: UIAccessibility.isReduceMotionEnabled ? 0 : 0.32,
            bounce: 0.15,
            delay: 0,
            options: [.allowUserInteraction],
        ) {
            self.scope.alpha = site == nil ? 0 : 1
            self.scope.transform = .identity
            self.layoutIfNeeded()
        }
        field.becomeFirstResponder()
    }

    private func clearText() {
        dictation.stop()
        resetSlots()
        field.replaceText("")
        refresh(complete: false)
        updateAccessories(animated: true)
    }

    private func toggleDictation() {
        resetSlots()
        if dictation.isListening {
            // Done speaking: Whisper hears the recording and fills the field.
            dictation.finish()
            return
        }
        field.keepCompletion()
        let typed = field.text ?? ""
        dictationPrefix = typed.isEmpty || typed.hasSuffix(" ") ? typed : typed + " "
        dictation
            .start(language: BrowserMobileVoiceSearchLanguages.language(keyboard: field.textInputMode?.primaryLanguage))
    }

    private func toggleIncognito() {
        isIncognito.toggle()
        onIncognitoChange?(isIncognito)
    }

    @objc private func textChanged() {
        // Edited, the text in the field is what is typed now.
        if slot > 0 {
            slot = 0
            slotQuery = nil
            scrollToFirstSlot()
        }
        field.noteEdit()
        if field.markedTextRange == nil, field.isTypingAtEnd, let offered,
           query.hasSuffix("  ") || query.hasSuffix(". "),
           BrowserMobileSiteSearch.match(String(query.dropLast(2)), sites: sites)?.id == offered.id
        {
            changeSite(offered)
            return
        }
        refresh(complete: !field.lastEditDeleted)
        updateAccessories(animated: true)
    }

    /// Lists suggestions for the typed text; while typing forward at the end
    /// it also fills in the rest of a known host, which the next keystroke
    /// replaces. An edit in the middle fills nothing in, so the caret stays.
    private func refresh(complete: Bool, asks: Bool = true) {
        let typed = query
        // Private browsing and other search engines send nothing out.
        offered = !isIncognito && selectedSite == nil ? BrowserMobileSiteSearch.match(typed, sites: sites) : nil
        let ai: BrowserMobileAISearch = isIncognito || selectedSite != nil ? .off : .current()
        let asksWeb = !isIncognito && selectedSite == nil && BrowserMobileSearchEngineSetting.current() == .google
            && !(ai != .off && UserDefaults.standard.bool(forKey: BrowserMobileAISearch.firstKey))
        if asks { webSuggestions.request(asksWeb ? typed : nil) }
        suggestions = BrowserMobileSearchSuggestions(
            query: typed, candidates: candidates,
            searches: asksWeb
                ? webSuggestions.suggestions(for: typed.trimmingCharacters(in: .whitespacesAndNewlines))
                : [],
            ai: ai, offer: offered, scope: selectedSite,
        )
        table.reloadData()
        rebuildSlotLabels()
        setNeedsLayout()
        let fill = suggestions.completion.flatMap { completion in
            completion.hasPrefix(typed.lowercased()) && !typed.isEmpty && field.markedTextRange == nil
                ? String(completion.dropFirst(typed.count))
                : nil
        }
        if complete, field.isTypingAtEnd, let fill {
            field.showCompletion(fill, after: typed)
        } else if field.completion != nil, field.completion != fill {
            // What shows no longer completes the typed text.
            field.dropCompletion()
        }
    }
}

private extension UIColor {
    /// `share` of the way to `other`.
    func mixed(with other: UIColor, by share: CGFloat) -> UIColor {
        var from: (CGFloat, CGFloat, CGFloat, CGFloat) = (0, 0, 0, 0)
        var to = from
        guard getRed(&from.0, green: &from.1, blue: &from.2, alpha: &from.3),
              other.getRed(&to.0, green: &to.1, blue: &to.2, alpha: &to.3) else { return self }
        func mix(_ a: CGFloat, _ b: CGFloat) -> CGFloat { a + (b - a) * share }
        return UIColor(
            red: mix(from.0, to.0), green: mix(from.1, to.1), blue: mix(from.2, to.2), alpha: mix(from.3, to.3),
        )
    }
}
