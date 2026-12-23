// BrowserMobileMovesDemo.swift

import UIKit

// MARK: - BrowserMobileMove

/// The moves the welcome teaches.
enum BrowserMobileMove: CaseIterable {
    case switchTabs
    case search
    case tabs
    case back

    // MARK: Internal

    var title: String {
        switch self {
        case .switchTabs: String(mobile: "Swipe the bar to switch tabs")
        case .search: String(mobile: "Swipe up to search")
        case .tabs: String(mobile: "Tap the stack to see every tab")
        case .back: String(mobile: "Back from anywhere")
        }
    }

    var detail: String? {
        switch self {
        case .switchTabs:
            String(mobile: "Sideways to step through your tabs, up from the tab stack to go back to the previous one.")
        case .search: nil
        case .tabs: String(mobile: "Swipe a card away to close its tab.")
        case .back: String(mobile: "Swipe from the left edge of a page to go back.")
        }
    }

    var duration: TimeInterval {
        switch self {
        case .back, .switchTabs: 2.6
        case .search: 2.8
        case .tabs: 4.2
        }
    }

    /// The moment, of the whole move, that tells the most where nothing may move.
    var still: CGFloat {
        switch self {
        case .switchTabs: 0.42
        case .search: 0.5
        case .tabs: 0.66
        case .back: 0.42
        }
    }

    var next: Self {
        let all = Self.allCases
        return all[(all.firstIndex(of: self)! + 1) % all.count]
    }
}

// MARK: - BrowserMobileMovesDemo

/// A small iPhone where a finger makes the moves one after another, a picked
/// one over and over. Everything is drawn in hundredths of the phone's width.
final class BrowserMobileMovesDemo: UIView {
    // MARK: Private

    private typealias Palette = BrowserMobileOnboardingViewController.Palette

    // MARK: Internal

    /// The phone's height in its widths.
    static let aspect: CGFloat = 2.08

    private static let height = 100 * aspect
    /// The top of the bar's controls.
    private static let bar: CGFloat = 178
    private static let faint = Palette.ink.withAlphaComponent(0.14)
    private static let pages = [
        Palette.cream,
        UIColor(red: 0xE4 / 255, green: 0xE8 / 255, blue: 1, alpha: 1),
        UIColor(red: 1, green: 0xE3 / 255, blue: 0xDC / 255, alpha: 1),
    ]
    private static let inks = [
        Palette.brandBlue,
        Palette.actionRed,
        UIColor(red: 0xB4 / 255, green: 0x48 / 255, blue: 0x1F / 255, alpha: 1),
    ]

    private(set) var move = BrowserMobileMove.switchTabs

    private let onMove: (BrowserMobileMove) -> Void
    private var isPicked = false
    private var link: CADisplayLink?
    private var start: CFTimeInterval?
    /// How far the move is, from 0 to 1.
    private var time: CGFloat = 0

    init(onMove: @escaping (BrowserMobileMove) -> Void) {
        self.onMove = onMove
        super.init(frame: .zero)
        isOpaque = false
        contentMode = .redraw
        isUserInteractionEnabled = false
        isAccessibilityElement = false
        accessibilityElementsHidden = true
        NotificationCenter.default.addObserver(
            self, selector: #selector(motionChanged), name: UIAccessibility.reduceMotionStatusDidChangeNotification,
            object: nil,
        )
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        if window == nil {
            link?.invalidate()
            link = nil
        } else {
            play(move)
        }
    }

    override func draw(_: CGRect) {
        guard let context = UIGraphicsGetCurrentContext() else { return }
        let border: CGFloat = 2.5
        let phone = min(bounds.width, bounds.height / Self.aspect) - border
        guard phone > 0 else { return }
        context.translateBy(x: bounds.midX - phone / 2, y: border / 2)
        context.scaleBy(x: phone / 100, y: phone / 100)
        let outline = UIBezierPath(
            roundedRect: CGRect(x: 0, y: 0, width: 100, height: Self.height), cornerRadius: 17,
        )
        context.saveGState()
        outline.addClip()
        Palette.brandBlue.setFill()
        context.fill(CGRect(x: 0, y: 0, width: 100, height: Self.height))
        switch move {
        case .switchTabs: drawSwitch(context)
        case .search: drawSearch(context)
        case .tabs: drawTabs(context)
        case .back: drawBack(context)
        }
        // The Dynamic Island and the Home indicator, over whatever shows.
        shape(36, 5, 64, 13.5, radius: 4.25, Palette.ink)
        shape(33, Self.height - 5, 67, Self.height - 3, radius: 1, Palette.ink)
        context.restoreGState()
        Palette.ink.setStroke()
        outline.lineWidth = border * 100 / phone
        outline.stroke()
    }

    /// Shows `move`, and stays with it.
    func pick(_ move: BrowserMobileMove) {
        isPicked = true
        play(move)
    }

    /// The move that follows `move` once it ends.
    func following(_ move: BrowserMobileMove) -> BrowserMobileMove {
        isPicked ? move : move.next
    }

    private func play(_ move: BrowserMobileMove) {
        self.move = move
        onMove(move)
        start = nil
        setNeedsDisplay()
        guard !UIAccessibility.isReduceMotionEnabled else {
            link?.invalidate()
            link = nil
            time = move.still
            return
        }
        time = 0
        guard link == nil, window != nil else { return }
        let link = CADisplayLink(target: self, selector: #selector(step(_:)))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: 30, maximum: 60, preferred: 60)
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    @objc private func step(_ link: CADisplayLink) {
        let start = start ?? link.timestamp
        self.start = start
        let time = (link.timestamp - start) / move.duration
        guard time < 1 else {
            play(following(move))
            return
        }
        self.time = time
        setNeedsDisplay()
    }

    @objc private func motionChanged() {
        if window != nil { play(move) }
    }

    // MARK: The moves

    private func drawSwitch(_ context: CGContext) {
        let way = part(0.2, 0.62) * 106
        page(context, 0, left: -way)
        page(context, 1, left: 106 - way)
        drawBar()
        finger(78 - 58 * part(0.2, 0.56), Self.bar + 8, comes: 0.06, down: 0.16, up: 0.6, gone: 0.7)
    }

    private func drawSearch(_ context: CGContext) {
        page(context, 0, left: 0)
        drawBar()
        let up = part(0.24, 0.58) - part(0.88, 1)
        if up > 0 {
            let top = Self.height - 144 * up
            shape(0, top, 100, Self.height + 20, radius: 10, Palette.paper)
            shape(8, top + 9, 92, top + 24, radius: 7.5, Palette.tile)
            circle(17, top + 16, 2.8, stroke: Palette.muted)
            line([(19.2, top + 18.2), (21.4, top + 20.4)], Palette.muted)
            for row in 0..<4 {
                let y = top + 38 + CGFloat(row) * 15
                circle(14, y, 4, fill: Palette.tile)
                shape(23, y - 2, 78 - CGFloat(row % 2) * 16, y + 2, radius: 2, Self.faint)
            }
        }
        finger(50, Self.bar + 8 - 88 * part(0.24, 0.56), comes: 0.08, down: 0.18, up: 0.6, gone: 0.7)
    }

    private func drawTabs(_ context: CGContext) {
        let open = part(0.2, 0.36)
        let close = part(0.56, 0.72)
        // The cards lie over each other in a row; the front one goes up and the others follow it.
        for index in 0..<3 where index == 2 || open > 0 {
            let place = CGFloat(index - 2) + (index < 2 ? close : 0)
            let scale = 1 - 0.36 * open
            context.saveGState()
            context.translateBy(
                x: (100 - 100 * scale) / 2 + place * 32 * open,
                y: 30 * open - (index == 2 ? close * 190 : 0),
            )
            context.scaleBy(x: scale, y: scale)
            card(2 - index, radius: 10 * open)
            context.restoreGState()
        }
        drawBar(stackPress: sin(min(max((time - 0.13) / 0.11, 0), 1) * .pi))
        if time < 0.4 {
            finger(17, Self.bar + 8, comes: 0.03, down: 0.12, up: 0.2, gone: 0.28)
        } else {
            finger(52, 116 - 74 * part(0.54, 0.68), comes: 0.42, down: 0.5, up: 0.68, gone: 0.76)
        }
    }

    private func drawBack(_ context: CGContext) {
        // The page follows the finger, then goes off on its own.
        let way = 66 * part(0.2, 0.52) + 40 * part(0.56, 0.72)
        page(context, 0, left: -30 * (1 - min(way / 100, 1)))
        shape(0, 0, 100, Self.height, radius: 0, Palette.ink.withAlphaComponent(0.12 * (1 - min(way / 100, 1))))
        page(context, 1, left: way)
        drawBar()
        finger(3 + 66 * part(0.2, 0.52), 104, comes: 0.06, down: 0.16, up: 0.54, gone: 0.64)
    }

    // MARK: What the phone shows

    private func page(_ context: CGContext, _ index: Int, left: CGFloat) {
        context.saveGState()
        context.translateBy(x: left, y: 0)
        card(index, radius: 0)
        context.restoreGState()
    }

    /// A page of its own color: a heading, a picture and some lines.
    private func card(_ index: Int, radius: CGFloat) {
        shape(0, 0, 100, Self.height, radius: radius, Self.pages[index])
        let ink = Self.inks[index]
        shape(10, 25, 62, 33, radius: 3, ink)
        shape(10, 41, 90, 92, radius: 6, ink.withAlphaComponent(0.25))
        for row in 0..<4 {
            let y = 103 + CGFloat(row) * 12
            shape(10, y, row == 3 ? 56 : 90, y + 4, radius: 2, ink.withAlphaComponent(0.18))
        }
    }

    private func drawBar(stackPress: CGFloat = 0) {
        let y = Self.bar
        shape(0, y - 7, 100, Self.height, radius: 0, UIColor.white.withAlphaComponent(0.95))
        shape(37, y, 63, y + 16, radius: 8, Self.faint)
        line([(46, y + 8), (54, y + 8)], Palette.ink)
        line([(50, y + 4), (50, y + 12)], Palette.ink)
        let grow = 1.5 * stackPress
        shape(16 - grow, y + 1 - grow, 26 + grow, y + 13 + grow, radius: 2.6, Self.inks[1])
        shape(12 - grow, y + 3 - grow, 22 + grow, y + 15 + grow, radius: 2.6, Self.inks[0])
        circle(82, y + 8, 7, fill: Self.faint)
        line([(79, y + 9.5), (82, y + 6.5), (85, y + 9.5)], Palette.ink)
    }

    /// Comes down between the first two moments and lifts between the last two.
    private func finger(_ x: CGFloat, _ y: CGFloat, comes: CGFloat, down: CGFloat, up: CGFloat, gone: CGFloat) {
        let share = part(comes, down) * (1 - part(up, gone))
        guard share > 0 else { return }
        let radius = 9 + 4 * (1 - share)
        circle(x, y, radius, fill: Palette.actionRed.withAlphaComponent(0.8 * share))
        circle(x, y, radius, stroke: Palette.cream.withAlphaComponent(share))
    }

    private func shape(
        _ left: CGFloat, _ top: CGFloat, _ right: CGFloat, _ bottom: CGFloat, radius: CGFloat, _ color: UIColor,
    ) {
        color.setFill()
        UIBezierPath(
            roundedRect: CGRect(x: left, y: top, width: right - left, height: bottom - top), cornerRadius: radius,
        ).fill()
    }

    private func circle(
        _ x: CGFloat, _ y: CGFloat, _ radius: CGFloat, fill: UIColor? = nil, stroke: UIColor? = nil,
    ) {
        let path = UIBezierPath(ovalIn: CGRect(x: x - radius, y: y - radius, width: 2 * radius, height: 2 * radius))
        path.lineWidth = 1.6
        if let fill {
            fill.setFill()
            path.fill()
        }
        if let stroke {
            stroke.setStroke()
            path.stroke()
        }
    }

    private func line(_ points: [(CGFloat, CGFloat)], _ color: UIColor) {
        let path = UIBezierPath()
        path.lineWidth = 1.6
        path.lineCapStyle = .round
        path.lineJoinStyle = .round
        path.move(to: CGPoint(x: points[0].0, y: points[0].1))
        for point in points.dropFirst() {
            path.addLine(to: CGPoint(x: point.0, y: point.1))
        }
        color.setStroke()
        path.stroke()
    }

    /// How far a part of the move between two moments is, eased at both ends.
    private func part(_ from: CGFloat, _ to: CGFloat) -> CGFloat {
        let share = min(max((time - from) / (to - from), 0), 1)
        return share * share * (3 - 2 * share)
    }
}

// MARK: - BrowserMobileMovesView

/// The moves by name beside the phone that shows them; a tap on one plays it.
final class BrowserMobileMovesView: UIView {
    // MARK: Internal

    private(set) var rows = [Row]()

    // MARK: Private

    private lazy var demo = BrowserMobileMovesDemo { [weak self] in self?.show($0) }
    private lazy var demoLimit = demo.widthAnchor.constraint(lessThanOrEqualToConstant: 150)
    private let list = UIStackView()
    private lazy var listFills = list.widthAnchor.constraint(equalTo: widthAnchor)
    private let stack = UIStackView()

    init(label: (_ text: String, _ isTitle: Bool) -> UILabel) {
        super.init(frame: .zero)
        self.rows = BrowserMobileMove.allCases.map { move in
            Row(move, title: label(move.title, true), detail: move.detail.map { label($0, false) })
        }
        for row in rows {
            row.addAction(UIAction { [weak self] _ in
                UISelectionFeedbackGenerator().selectionChanged()
                self?.demo.pick(row.move)
            }, for: .touchUpInside)
        }
        for row in rows {
            list.addArrangedSubview(row)
        }
        list.axis = .vertical
        stack.addArrangedSubview(demo)
        stack.addArrangedSubview(list)
        stack.spacing = 12
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        let share = demo.widthAnchor.constraint(equalTo: widthAnchor, multiplier: 0.4)
        share.priority = .init(999)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
            demo.heightAnchor.constraint(equalTo: demo.widthAnchor, multiplier: BrowserMobileMovesDemo.aspect),
            share, demoLimit,
        ])
        if #available(iOS 17, *) {
            registerForTraitChanges(
                [UITraitPreferredContentSizeCategory.self, UITraitVerticalSizeClass.self],
            ) { (view: Self, _) in view.arrange() }
        }
        arrange()
        show(demo.move)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    @available(iOS, deprecated: 17.0) override func traitCollectionDidChange(_ previous: UITraitCollection?) {
        super.traitCollectionDidChange(previous)
        if #available(iOS 17, *) { return }
        arrange()
    }

    private func show(_ move: BrowserMobileMove) {
        for row in rows {
            row.isSelected = row.move == move
        }
    }

    /// Large text takes the whole width under the phone; on its side a phone shows a smaller one, whole.
    private func arrange() {
        let isLarge = traitCollection.preferredContentSizeCategory.isAccessibilityCategory
        stack.axis = isLarge ? .vertical : .horizontal
        let isLow = traitCollection.verticalSizeClass == .compact
        stack.alignment = isLow && !isLarge ? .top : .center
        listFills.isActive = isLarge
        demoLimit.constant = isLow ? 72 : 150
    }
}

// MARK: BrowserMobileMovesView.Row

extension BrowserMobileMovesView {
    final class Row: UIControl {
        override var isSelected: Bool {
            didSet { tint() }
        }

        override var isHighlighted: Bool {
            didSet { tint() }
        }

        override var accessibilityTraits: UIAccessibilityTraits {
            get { isSelected ? [.button, .selected] : .button }
            set { super.accessibilityTraits = newValue }
        }

        // MARK: Internal

        let move: BrowserMobileMove

        init(_ move: BrowserMobileMove, title: UILabel, detail: UILabel?) {
            self.move = move
            super.init(frame: .zero)
            layer.cornerRadius = 12
            layer.cornerCurve = .continuous
            let stack = UIStackView(arrangedSubviews: [title, detail].compactMap(\.self))
            stack.axis = .vertical
            stack.spacing = 2
            stack.isUserInteractionEnabled = false
            stack.translatesAutoresizingMaskIntoConstraints = false
            addSubview(stack)
            NSLayoutConstraint.activate([
                heightAnchor.constraint(greaterThanOrEqualToConstant: 46),
                stack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
                stack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -12),
                stack.centerYAnchor.constraint(equalTo: centerYAnchor),
                stack.topAnchor.constraint(greaterThanOrEqualTo: topAnchor, constant: 9),
            ])
            isAccessibilityElement = true
            accessibilityLabel = [title.text, detail?.text].compactMap(\.self).joined(separator: ". ")
            accessibilityIdentifier = "browser.onboarding.move.\(move)"
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        // MARK: Private

        private func tint() {
            backgroundColor = isSelected || isHighlighted
                ? BrowserMobileOnboardingViewController.Palette.tile
                : .clear
        }
    }
}
