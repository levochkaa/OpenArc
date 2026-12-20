// BrowserMobileSpaceBar.swift

import UIKit

@MainActor final class BrowserMobileSpaceBar: UIView {
    final class SpaceButton: UIButton {
        private let icon = UIImageView()
        private let caption = UILabel()

        init(_ space: BrowserSpaceSessionSnapshot, color: UIColor) {
            super.init(frame: .zero)
            accessibilityLabel = space.title
            tintColor = color
            icon.image = UIImage(
                systemName: space.systemImageName,
                withConfiguration: UIImage.SymbolConfiguration(pointSize: 19, weight: .medium),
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

        func place(in rect: CGRect, expanded: Bool) {
            frame = rect
            icon.bounds.size = CGSize(width: 28, height: 28)
            icon.center = CGPoint(x: bounds.midX, y: bounds.midY - (expanded ? 8 : 0))
            icon.transform = expanded ? CGAffineTransform(scaleX: 1.1, y: 1.1) : .identity
            caption.frame = CGRect(x: 3, y: bounds.midY + 6, width: bounds.width - 6, height: 14)
            caption.textColor = tintColor
            caption.alpha = expanded ? 1 : 0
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
            self.pitch = slot
            self.length = count == 0 ? 0 : CGFloat(count) * slot + 12
        }
    }

    private(set) var buttons = [SpaceButton]()
    let more = UIButton(configuration: .plain())
    var onSelect: ((String) -> Void)?

    private var colored = [SpaceButton]()

    private let group: UIVisualEffectView = {
        let effect = UIGlassContainerEffect()
        // The separate More button sits 12 points beyond the strip.
        effect.spacing = 30
        return UIVisualEffectView(effect: effect)
    }()

    private let moreGlass = UIVisualEffectView()
    private let glass = UIVisualEffectView(effect: UIGlassEffect())
    private let normal = UIView()
    private let selected = UIView()
    private let fallback = UIView()
    private var lens: BrowserMobileSpaceLens?
    private var spaces = [BrowserSpaceSessionSnapshot]()
    private var selectedID: String?
    private var layout: Layout?
    private var tracking: (start: CGFloat, index: Int, time: CFTimeInterval)?
    private var position: CGFloat?
    private var expanded = false
    private var lifted = false
    private var hold: Task<Void, Never>?
    private let feedback = UISelectionFeedbackGenerator()

    var usesSystemLens: Bool { lens != nil }

    override init(frame: CGRect) {
        super.init(frame: frame)
        addSubview(group)
        group.contentView.addSubview(glass)
        glass.clipsToBounds = true
        glass.cornerConfiguration = .capsule()
        let strip = glass.contentView
        strip.addSubview(selected)
        selected.isUserInteractionEnabled = false
        selected.accessibilityElementsHidden = true
        strip.addSubview(normal)
        self.lens = BrowserMobileSpaceLens(host: self, normal: normal, selected: selected)
        if lens == nil {
            selected.isHidden = true
            fallback.backgroundColor = UIColor.white.withAlphaComponent(0.16)
            fallback.cornerConfiguration = .capsule()
            strip.insertSubview(fallback, belowSubview: normal)
        }
        let press = UILongPressGestureRecognizer(target: self, action: #selector(track(_:)))
        press.minimumPressDuration = 0
        press.allowableMovement = .greatestFiniteMagnitude
        glass.addGestureRecognizer(press)
        group.contentView.addSubview(moreGlass)
        moreGlass.cornerConfiguration = .capsule()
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
        group.frame = bounds
        let vertical = bounds.height > bounds.width
        let available = vertical ? bounds.height : bounds.width
        let model = Layout(spaces: spaces.count, available: available, vertical: vertical)
        if model != layout {
            layout = model
            rebuild(model)
        }
        let extra: CGFloat = model.overflow ? 60 : 0
        let length = expanded ? min(available - extra, CGFloat(model.count) * 55 + 37) : model.length
        let width: CGFloat = expanded ? 75 : 48
        let start = vertical ? available - extra - length : (available - length - extra) / 2
        glass.frame = vertical
            ? CGRect(x: bounds.midX - width / 2, y: start, width: width, height: length)
            : CGRect(x: start, y: bounds.midY - 26, width: length, height: 52)
        glass.isHidden = model.count == 0
        moreGlass.frame = CGRect(
            x: vertical ? bounds.midX - 24 : start + length + 12,
            y: vertical ? available - 48 : bounds.midY - 24,
            width: 48,
            height: 48,
        )
        normal.frame = glass.bounds
        selected.frame = glass.bounds
        let step = min(expanded ? 55 : model.pitch, (length - 12) / CGFloat(max(model.count, 1)))
        let inset = (length - CGFloat(model.count) * step) / 2
        let active = spaces.prefix(model.count).firstIndex { $0.id == selectedID }
        for (i, button) in buttons.enumerated() {
            button.accessibilityTraits = i == active ? [.selected, .button] : [.button]
            if lens == nil { button.tintColor = i == active ? .systemBlue : .label }
            let offset = inset + CGFloat(i) * step
            let rect = vertical
                ? CGRect(x: 0, y: offset, width: width, height: step)
                : CGRect(x: offset, y: 0, width: step, height: 52)
            button.place(in: rect, expanded: expanded)
            colored[i].place(in: rect, expanded: expanded)
        }
        let marker = lens?.view ?? fallback
        let focus = position ?? active.map { CGFloat($0) }
        marker.alpha = focus == nil ? 0 : 1
        lens?.setLifted(lifted && focus != nil)
        guard let focus else { return }
        let center = inset + (focus + 0.5) * step
        // In the expanded rail the previous caption sits just above this
        // slot. Grow the lens across the rail without refracting that text.
        let size = vertical
            ? CGSize(width: width - 4, height: step + (expanded ? -6 : 8))
            : CGSize(width: step, height: 44)
        let growth: CGFloat = lifted ? 12 : 0
        marker.bounds.size = CGSize(width: size.width + growth, height: size.height + growth)
        marker.center = vertical ? CGPoint(x: width / 2, y: center) : CGPoint(x: center, y: 26)
    }

    override func point(inside point: CGPoint, with _: UIEvent?) -> Bool {
        glass.frame.contains(point) || (!more.isHidden && moreGlass.frame.contains(point))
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
            let index = min(layout.count - 1, max(0, Int((axis - start - 6) / layout.pitch)))
            tracking = (axis, index, CACurrentMediaTime())
            position = CGFloat(index)
            lifted = true
            feedback.prepare()
            animateLayout(duration: 0.25)
            if layout.vertical {
                hold = Task { [weak self] in
                    try? await Task.sleep(for: .milliseconds(200))
                    guard !Task.isCancelled, let self, tracking != nil else { return }
                    expanded = true
                    animateLayout()
                }
            }
        case .changed:
            guard let tracking else { return }
            let delta = axis - tracking.start
            let next = min(CGFloat(layout.count - 1), max(0, CGFloat(tracking.index) + delta / layout.pitch))
            if next.rounded() != position?.rounded() { feedback.selectionChanged() }
            position = next
            expanded = expanded || (layout.vertical && abs(delta) > 4)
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
                try? await Task.sleep(for: .seconds(remaining))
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
        let effect = UIGlassEffect()
        effect.isInteractive = true
        effect.tintColor = current == nil ? nil : .systemBlue
        moreGlass.effect = effect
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
        UIView.animate(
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
