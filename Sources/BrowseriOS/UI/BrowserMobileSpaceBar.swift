// BrowserMobileSpaceBar.swift

import UIKit

@MainActor final class BrowserMobileSpaceBar: UIView {
    final class SpaceButton: UIButton {
        let caption = UILabel()

        private let icon = UIImageView()

        init(_ space: BrowserSpaceSessionSnapshot, color: UIColor) {
            super.init(frame: .zero)
            accessibilityLabel = space.title
            tintColor = color
            icon.image = UIImage(
                systemName: space.systemImageName,
                withConfiguration: UIImage.SymbolConfiguration(pointSize: 22, weight: .medium),
            )
            icon.contentMode = .center
            addSubview(icon)
            caption.text = space.title
            caption.font = .systemFont(ofSize: 10, weight: .medium)
            caption.textAlignment = .center
            caption.adjustsFontSizeToFitWidth = true
            caption.minimumScaleFactor = 0.8
            addSubview(caption)
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

        func place(in rect: CGRect, expanded: Bool, pressed: Bool) {
            frame = rect
            icon.bounds.size = CGSize(width: 28, height: 28)
            icon.center = CGPoint(x: bounds.midX, y: bounds.midY - (expanded ? 7 : 0))
            let scale: CGFloat = expanded ? 1.04 : (pressed ? 1.16 : 1)
            icon.transform = CGAffineTransform(scaleX: scale, y: scale)
            caption.bounds.size = CGSize(width: max(0, bounds.width - 8), height: 14)
            let titleOffset: CGFloat = expanded ? 14 : 22
            caption.center = CGPoint(x: bounds.midX, y: bounds.midY + titleOffset)
            caption.textColor = tintColor
            let opacity: CGFloat = expanded ? 1 : 0
            guard caption.alpha != opacity else { return }
            // Reveal the labels once the rail has widened.
            let animated = UIView.inheritedAnimationDuration > 0 && !UIAccessibility.isReduceMotionEnabled
            UIView.animate(
                withDuration: animated ? 0.1 : 0, delay: animated && expanded ? 0.1 : 0,
                options: [
                    .allowUserInteraction,
                    .beginFromCurrentState,
                    .overrideInheritedDuration,
                    .overrideInheritedCurve,
                    .curveEaseOut,
                ],
            ) { self.caption.alpha = opacity }
        }
    }

    private struct Layout: Equatable {
        let vertical: Bool
        let count: Int
        let overflow: Bool
        let length: CGFloat
        let pitch: CGFloat

        init(spaces: Int, available: CGFloat, vertical: Bool) {
            self.vertical = vertical
            let slot: CGFloat = vertical ? 50 : 54
            self.overflow = CGFloat(spaces) * slot + 12 > available
            let room = max(0, available - 12 - (overflow ? 60 : 0))
            self.count = min(spaces, max(0, Int(room / slot)))
            // Spread the labels across the available width up to the tablet spacing.
            let padding: CGFloat = vertical ? 12 : min(22, 12 + room - CGFloat(count) * slot)
            self.pitch = vertical ? slot : min(78, (room + 12 - padding) / CGFloat(max(1, count)))
            self.length = count == 0 ? 0 : CGFloat(count) * pitch + padding
        }
    }

    static let horizontalHeight: CGFloat = 62

    private(set) var buttons = [SpaceButton]()
    let more = UIButton(configuration: .plain())
    /// Marks the chosen Space where there is no lens.
    let plainMark = UIView()
    var onSelect: ((String) -> Void)?

    private var colored = [SpaceButton]()

    private let lensHost = UIView()
    private let group: UIVisualEffectView = {
        guard #available(iOS 26,*), BrowserMobileGlass.isOn() else { return UIVisualEffectView() }
        let effect = UIGlassContainerEffect()
        // Keep the strip and More separate even as a held vertical strip grows toward the button.
        effect.spacing = 0
        return UIVisualEffectView(effect: effect)
    }()

    private let isLiquid = BrowserMobileGlass.isOn()
    private let moreGlass = UIVisualEffectView()
    private let glass = UIVisualEffectView(effect: barEffect())

    /// The icons and the mark of the chosen Space. The plain blur has to be clipped to its shape and the lifted mark
    /// goes past it, so there they lie over the blur and not in it.
    private lazy var strip: UIView = isLiquid ? glass.contentView : UIView()
    private let normal = UIView()
    private let selected = UIView()
    private var lens: BrowserMobileSpaceLens?
    private var spaces = [BrowserSpaceSessionSnapshot]()
    private var selectedID: String?
    private var layout: Layout?
    private var tracking: (start: CGFloat, index: Int, time: CFTimeInterval)?
    private var position: CGFloat?
    private var expanded = false
    private var lifted = false
    private var hold: Task<Void, Never>?

    var usesSystemLens: Bool { lens != nil }

    override init(frame: CGRect) {
        super.init(frame: frame)
        addSubview(lensHost)
        lensHost.addSubview(group)
        group.contentView.addSubview(glass)
        glass.clipsToBounds = !isLiquid
        if #available(iOS 26,*) { glass.cornerConfiguration = .capsule() }
        if !isLiquid { group.contentView.addSubview(strip) }
        strip.addSubview(selected)
        selected.isUserInteractionEnabled = false
        selected.accessibilityElementsHidden = true
        strip.addSubview(normal)
        // Only glass has the lens over the chosen Space.
        if isLiquid {
            self.lens = BrowserMobileSpaceLens(host: lensHost, normal: normal, selected: selected)
        }
        if lens == nil {
            selected.isHidden = true
            plainMark.layer.borderColor = UIColor.white.withAlphaComponent(0.4).cgColor
            strip.insertSubview(plainMark, belowSubview: normal)
        }
        let press = UILongPressGestureRecognizer(target: self, action: #selector(track(_:)))
        press.minimumPressDuration = 0
        press.allowableMovement = .greatestFiniteMagnitude
        (isLiquid ? glass : strip).addGestureRecognizer(press)
        group.contentView.addSubview(moreGlass)
        moreGlass.clipsToBounds = !isLiquid
        if #available(iOS 26,*) { moreGlass.cornerConfiguration = .capsule() }
        if !isLiquid {
            // The blur alone has the sheet's own color.
            for pane in [glass, moreGlass] {
                pane.contentView.backgroundColor = UIColor.white.withAlphaComponent(0.07)
                pane.layer.borderWidth = 1 / 3
                pane.layer.borderColor = UIColor(white: 0.5, alpha: 0.4).cgColor
            }
        }
        moreGlass.contentView.addSubview(more)
        more.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        more.frame = moreGlass.bounds
        more.showsMenuAsPrimaryAction = true
        more.accessibilityIdentifier = "browser.spaces.more"
        more.accessibilityLabel = String(mobile: "Spaces")
        more.configuration?.cornerStyle = .capsule
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func layoutSubviews() {
        super.layoutSubviews()
        // The lifted lens extends beyond both ends and sides of the bar.
        lensHost.frame = bounds.insetBy(dx: -100, dy: -100)
        group.frame = lensHost.bounds.insetBy(dx: 100, dy: 100)
        let vertical = bounds.height > bounds.width
        let available = vertical ? bounds.height : bounds.width
        let model = Layout(spaces: spaces.count, available: available, vertical: vertical)
        if model != layout {
            layout = model
            rebuild(model)
        }
        let extra: CGFloat = model.overflow ? 60 : 0
        let pressed = vertical && tracking != nil
        let bottomGrowth: CGFloat = pressed ? (model.overflow ? 6 : (expanded ? 10.5 : 8.4)) : 0
        let length = expanded
            ? min(available - extra + bottomGrowth, CGFloat(model.count) * 55 + 37)
            : model.length + (pressed ? 16.8 : 0)
        let scale = length / max(1, model.length)
        let width: CGFloat = expanded ? min(79, max(75, 80 - CGFloat(model.count))) : 48 * scale
        let start = vertical ? available - extra + bottomGrowth - length : (available - length - extra) / 2
        glass.frame = vertical
            ? CGRect(x: bounds.midX - width / 2, y: start, width: width, height: length)
            : CGRect(x: start, y: bounds.midY - Self.horizontalHeight / 2, width: length, height: Self.horizontalHeight)
        glass.isHidden = model.count == 0
        moreGlass.frame = CGRect(
            x: vertical ? bounds.midX - 24 : start + length + 12,
            y: vertical ? available - 48 : bounds.midY - 24,
            width: 48,
            height: 48,
        )
        if #unavailable(iOS 26) { glass.layer.cornerRadius = min(glass.bounds.width, glass.bounds.height) / 2
            moreGlass.layer.cornerRadius = moreGlass.bounds.height / 2
        }
        if !isLiquid {
            strip.frame = glass.frame
            strip.isHidden = glass.isHidden
        }
        normal.frame = glass.bounds
        selected.frame = glass.bounds
        // Keep the expanded slots fixed while the lens travels over them.
        let step = expanded ? (length - 24) / CGFloat(max(1, model.count)) : model.pitch * scale
        let inset = (length - CGFloat(model.count) * step) / 2
        let active = spaces.prefix(model.count).firstIndex { $0.id == selectedID }
        let marked = position.map { Int($0.rounded()) } ?? active
        for (i, button) in buttons.enumerated() {
            button.accessibilityTraits = i == active ? [.selected, .button] : [.button]
            // Without the lens over a blue copy, the Space under the finger is the blue one.
            if lens == nil { button.tintColor = i == marked ? .systemBlue : .label }
            let offset = inset + CGFloat(i) * step
            let rect = vertical
                ? CGRect(x: 0, y: offset, width: width, height: step)
                : CGRect(x: offset, y: 0, width: step, height: Self.horizontalHeight)
            button.place(in: rect, expanded: !vertical || expanded, pressed: pressed)
            colored[i].place(in: rect, expanded: !vertical || expanded, pressed: pressed)
        }
        let marker = lens?.view ?? plainMark
        let focus = position ?? active.map { CGFloat($0) }
        marker.alpha = focus == nil ? 0 : 1
        lens?.setLifted(lifted && focus != nil)
        defer {
            lens?.syncMask(in: normal.bounds)
            // Lifted, the plate is a clear bubble with a bright edge.
            plainMark.layer.cornerRadius = min(plainMark.bounds.width, plainMark.bounds.height) / 2
            plainMark.layer.borderWidth = lifted ? 1 : 0
            plainMark.backgroundColor = UIColor.white.withAlphaComponent(lifted ? 0.1 : 0.16)
        }
        guard let focus else { return }
        let center = inset + (focus + 0.5) * step
        if vertical {
            if expanded {
                marker.bounds.size = CGSize(width: width + 13, height: 93)
            } else if pressed {
                marker.bounds.size = CGSize(width: width + 12, height: 92)
            } else {
                marker.bounds.size = CGSize(width: 44, height: 58)
            }
            marker.center = CGPoint(x: width / 2, y: center)
        } else {
            // The system's lens grows by itself too.
            let growth: CGFloat = lifted ? (lens == nil ? 24 : 12) : 0
            let overhang = min(16, max(0, 2 * inset - 8))
            marker.bounds.size = CGSize(width: step + overhang + growth, height: Self.horizontalHeight - 8 + growth)
            marker.center = CGPoint(x: center, y: Self.horizontalHeight / 2)
        }
    }

    override func point(inside point: CGPoint, with _: UIEvent?) -> Bool {
        glass.frame.contains(point) || (!more.isHidden && moreGlass.frame.contains(point))
    }

    private static func barEffect(tint: UIColor? = nil) -> UIVisualEffect {
        guard #available(iOS 26, *), BrowserMobileGlass.isOn() else { return UIBlurEffect(style: .systemMaterial) }
        let effect = UIGlassEffect()
        effect.isInteractive = true
        effect.tintColor = tint
        return effect
    }

    func update(_ spaces: [BrowserSpaceSessionSnapshot], selectedID: String?) {
        isHidden = spaces.count < 2
        if self.spaces != spaces {
            self.spaces = spaces
            layout = nil
            setNeedsLayout()
        }
        select(selectedID)
    }

    func select(_ id: String?) {
        guard selectedID != id else { return }
        selectedID = id
        if let layout { updateMenu(layout) }
        if tracking == nil { animateLayout() }
    }

    func trackTouch(_ state: UIGestureRecognizer.State, at point: CGPoint) {
        guard let layout, !buttons.isEmpty else { return }
        let axis = layout.vertical ? point.y : point.x
        switch state {
        case .began:
            hold?.cancel()
            let start = layout.vertical ? glass.frame.minY : glass.frame.minX
            let inset = (layout.length - CGFloat(layout.count) * layout.pitch) / 2
            let index = min(layout.count - 1, max(0, Int((axis - start - inset) / layout.pitch)))
            tracking = (axis, index, CACurrentMediaTime())
            position = CGFloat(index)
            lifted = true
            animateLayout(duration: 0.25)
            if layout.vertical {
                hold = Task { [weak self] in
                    try? await Task.browserSleep(for: .milliseconds(200))
                    guard !Task.isCancelled, let self, tracking != nil else { return }
                    expanded = true
                    animateLayout()
                }
            }
        case .changed:
            guard let tracking else { return }
            let delta = axis - tracking.start
            let travel = abs(delta) > 4 ? delta / layout.pitch : 0
            position = min(CGFloat(layout.count - 1), max(0, CGFloat(tracking.index) + travel))
            animateLayout(duration: 0.17)
        default:
            guard let tracking, let position else { return }
            hold?.cancel()
            self.tracking = nil
            self.position = nil
            expanded = false
            if state == .ended { onSelect?(spaces[Int(position.rounded())].id) }
            animateLayout()
            let remaining = max(0, tracking.time + 0.22 - CACurrentMediaTime())
            hold = Task { [weak self] in
                try? await Task.browserSleep(for: .seconds(remaining))
                guard !Task.isCancelled, let self else { return }
                lifted = false
                animateLayout(duration: 0.25)
            }
        }
    }

    private func updateMenu(_ layout: Layout) {
        moreGlass.isHidden = !layout.overflow
        more.isHidden = !layout.overflow
        guard layout.overflow else {
            more.menu = nil
            return
        }
        let extra = spaces.dropFirst(layout.count)
        let current = extra.first { $0.id == selectedID }
        moreGlass.effect = Self.barEffect(tint: current == nil ? nil : .systemBlue)
        more.configuration?.image = UIImage(systemName: current?.systemImageName ?? "ellipsis")
        more.configuration?.baseForegroundColor = current == nil ? .label : .white
        more.accessibilityValue = current?.title
        more.menu = UIMenu(children: extra.map { space in
            UIAction(
                title: space.title,
                image: UIImage(systemName: space.systemImageName),
                state: space.id == selectedID ? .on : .off,
            ) { [weak self] _ in
                self?.onSelect?(space.id)
            }
        })
    }

    private func rebuild(_ layout: Layout) {
        hold?.cancel()
        tracking = nil
        lifted = false
        expanded = false
        position = nil
        for button in buttons + colored {
            button.removeFromSuperview()
        }
        colored = spaces.prefix(layout.count).map { space in
            let item = SpaceButton(space, color: .systemBlue)
            selected.addSubview(item)
            return item
        }
        buttons = spaces.prefix(layout.count).map { space in
            let item = SpaceButton(space, color: .label)
            normal.addSubview(item)
            item.accessibilityIdentifier = "browser.space.\(space.id)"
            item.addAction(UIAction { [weak self] _ in self?.onSelect?(space.id) }, for: .primaryActionTriggered)
            return item
        }
        updateMenu(layout)
    }

    private func animateLayout(duration: TimeInterval = 0.35) {
        setNeedsLayout()
        UIView.browserSpring(
            springDuration: UIAccessibility.isReduceMotionEnabled ? 0 : duration,
            bounce: 0.14,
            initialSpringVelocity: 0,
            delay: 0,
            options: [.allowUserInteraction, .beginFromCurrentState],
        ) { self.layoutIfNeeded() }
    }

    @objc private func track(_ gesture: UILongPressGestureRecognizer) {
        trackTouch(gesture.state, at: gesture.location(in: self))
    }
}
