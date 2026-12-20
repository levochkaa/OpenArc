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

        func place(in rect: CGRect, expanded: Bool, pressed: Bool, emphasis: CGFloat) {
            frame = rect
            icon.bounds.size = CGSize(width: 28, height: 28)
            icon.center = CGPoint(x: bounds.midX, y: bounds.midY - (expanded ? 7 + 1.7 * emphasis : 0))
            let scale: CGFloat = expanded ? 1.04 + 0.22 * emphasis : (pressed ? 1.16 : 1)
            icon.transform = CGAffineTransform(scaleX: scale, y: scale)
            caption.bounds.size = CGSize(width: 58, height: 14)
            let titleOffset: CGFloat = expanded ? 14 + 3.75 * emphasis : 22
            caption.center = CGPoint(x: bounds.midX, y: bounds.midY + titleOffset)
            let titleScale = 1 + 0.16 * emphasis
            caption.transform = CGAffineTransform(scaleX: titleScale, y: titleScale)
            caption.textColor = tintColor
            let opacity: CGFloat = expanded ? 1 : 0
            guard caption.alpha != opacity else { return }
            // Give the neighboring icons time to clear the lens before revealing their labels.
            let animated = UIView.inheritedAnimationDuration > 0 && !UIAccessibility.isReduceMotionEnabled
            UIView.animate(
                withDuration: animated ? 0.1 : 0, delay: animated && expanded ? 0.1 : 0,
                options: [.beginFromCurrentState, .overrideInheritedDuration, .overrideInheritedCurve, .curveEaseOut],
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
            self.pitch = slot
            self.length = count == 0 ? 0 : CGFloat(count) * slot + 12
        }
    }

    private(set) var buttons = [SpaceButton]()
    let more = UIButton(configuration: .plain())
    var onSelect: ((String) -> Void)?

    private var colored = [SpaceButton]()

    private let lensHost = UIView()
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
        addSubview(lensHost)
        lensHost.addSubview(group)
        group.contentView.addSubview(glass)
        glass.clipsToBounds = false
        glass.cornerConfiguration = .capsule()
        let strip = glass.contentView
        strip.addSubview(selected)
        selected.isUserInteractionEnabled = false
        selected.accessibilityElementsHidden = true
        strip.addSubview(normal)
        self.lens = BrowserMobileSpaceLens(host: lensHost, normal: normal, selected: selected)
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
        // Reserve room on either side of the lens. On a full rail the
        // neighboring title would otherwise be magnified along with ours.
        let gaps = CGFloat(max(1, model.count - 1))
        let step = expanded ? max(44, (length - 112) / gaps) : model.pitch * scale
        let clearance = expanded ? max(0, min(72 - step, (length - gaps * step) / 2 - 28)) : 0
        let inset = (length - CGFloat(model.count) * step) / 2
        let active = spaces.prefix(model.count).firstIndex { $0.id == selectedID }
        for (i, button) in buttons.enumerated() {
            button.accessibilityTraits = i == active ? [.selected, .button] : [.button]
            if lens == nil { button.tintColor = i == active ? .systemBlue : .label }
            let distance = CGFloat(i) - (position ?? 0)
            let space = clearance * min(1, max(-1, distance))
            let emphasis = expanded ? max(0, 1 - abs(distance)) : 0
            let offset = inset + CGFloat(i) * step + space
            let rect = vertical
                ? CGRect(x: 0, y: offset, width: width, height: step)
                : CGRect(x: offset, y: 0, width: step, height: 52)
            button.place(in: rect, expanded: expanded, pressed: pressed, emphasis: emphasis)
            colored[i].place(in: rect, expanded: expanded, pressed: pressed, emphasis: emphasis)
        }
        let marker = lens?.view ?? fallback
        let focus = position ?? active.map { CGFloat($0) }
        marker.alpha = focus == nil ? 0 : 1
        lens?.setLifted(lifted && focus != nil)
        defer { lens?.syncMask(in: normal.bounds) }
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
            let growth: CGFloat = lifted ? 12 : 0
            marker.bounds.size = CGSize(width: step + growth, height: 44 + growth)
            marker.center = CGPoint(x: center, y: 26)
        }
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
            let travel = abs(delta) > 4 ? delta / layout.pitch : 0
            let next = min(CGFloat(layout.count - 1), max(0, CGFloat(tracking.index) + travel))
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
