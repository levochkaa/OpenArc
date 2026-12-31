// BrowserMobileCheckTree.swift

#if DEBUG && targetEnvironment(simulator)
    import ObjectiveC
    import UIKit
    import WebKit

    // MARK: - BrowserMobileCheckTree

    /// The interface as `script/mobile_ui.sh` reads it: each window's controls with their roles, names, ids, values and
    /// states, where they are, and whether a finger there reaches them. It goes over the views themselves, so
    /// VoiceOver need not run, and takes what they say of themselves to VoiceOver first.
    @MainActor final class BrowserMobileCheckTree {
        // MARK: Private

        private struct Weak { weak var value: NSObject? }

        private struct Node {
            let element: NSObject
            var depth: Int
            let role: String
            var name = ""
            var id = ""
            var value: String?
            var states = [String]()
            var isActing = false
            let frame: CGRect
            let visible: CGRect
        }

        private struct BarItem {
            let id: String?
            let name: String?
        }

        private static let numberKey = malloc(1)!

        private static let shares: [CGPoint] = [
            .init(x: 0.5, y: 0.5), .init(x: 0.5, y: 0.2), .init(x: 0.5, y: 0.8), .init(x: 0.2, y: 0.5),
            .init(x: 0.8, y: 0.5), .init(x: 0.15, y: 0.15), .init(x: 0.85, y: 0.15), .init(x: 0.15, y: 0.85),
            .init(x: 0.85, y: 0.85),
        ]

        private var watch: (any NSObjectProtocol)?
        /// Where the on-screen keyboard is, or where it left to.
        private var keyboard = CGRect.zero
        private var next = 0
        /// By number, as the last read listed them.
        private var elements = [Int: Weak]()
        private var nodes = [Node]()
        /// Something is on its way: the views tell where they will be, and a finger may find them elsewhere.
        /// What is on its way somewhere, if anything is.
        private var moving: String?
        /// What the shown navigation bar's own views stand for.
        private var barItems = [ObjectIdentifier: BarItem]()

        init() {
            // The keyboard's views are another process's.
            self.watch = NotificationCenter.default.addObserver(
                forName: UIResponder.keyboardWillChangeFrameNotification, object: nil, queue: .main,
            ) { [weak self] note in
                let frame = (note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? NSValue)?.cgRectValue
                MainActor.assumeIsolated { self?.keyboard = frame ?? .zero }
            }
        }

        /// The views in `view` as a person reads them: a list keeps its rows in no order.
        private static func parts(of view: UIView) -> [UIView] {
            guard view.subviews.contains(where: { $0 is UITableViewCell || $0 is UICollectionViewCell }) else {
                return view.subviews
            }
            return view.subviews.sorted { ($0.frame.minY, $0.frame.minX) < ($1.frame.minY, $1.frame.minX) }
        }

        /// After a swipe back WebKit shows a picture of the page until the page has drawn, and takes no other swipe.
        private static func motion(of page: WKWebView) -> String? {
            let key = "_isShowingNavigationGestureSnapshot"
            let isPicture = page.responds(to: NSSelectorFromString(key)) && page.value(forKey: key) as? Bool == true
            return isPicture || isRolling(page.scrollView) ? "browser.page" : nil
        }

        /// The next finger on what rolls on only stops it.
        private static func isRolling(_ scroll: UIScrollView) -> Bool { scroll.isDecelerating || scroll.isDragging }

        private static func transition(of controller: UIViewController?) -> String? {
            guard let controller else { return nil }
            if controller.transitionCoordinator != nil || controller.isBeingPresented || controller.isBeingDismissed {
                return NSStringFromClass(type(of: controller))
            }
            return transition(of: controller.presentedViewController)
                ?? controller.children.lazy.compactMap(transition).first
        }

        /// Whether the layer is moving to a place. A spinner or a caret goes on for good and moves nothing.
        private static func isAnimated(_ layer: CALayer) -> Bool {
            (layer.animationKeys() ?? []).contains { key in
                guard let animation = layer.animation(forKey: key) else { return false }
                // Glass keeps animating its filters under a page that is still.
                if let path = (animation as? CAPropertyAnimation)?.keyPath,
                   !["position", "bounds", "transform", "opacity"].contains(where: path.hasPrefix)
                {
                    return false
                }
                return animation.repeatCount <= 1 && animation.repeatDuration == 0 && animation.duration < 5
            }
        }

        private static func isBack(_ view: UIView) -> Bool {
            var outer = view.superview
            while let container = outer {
                if let bar = container as? UINavigationBar {
                    guard bar.backItem != nil, bar.topItem?.leftBarButtonItems?.isEmpty ?? true else { return false }
                    let middle = view.convert(CGPoint(x: view.bounds.midX, y: 0), to: bar).x
                    let isRightToLeft = bar.effectiveUserInterfaceLayoutDirection == .rightToLeft
                    return (isRightToLeft ? bar.bounds.width - middle : middle) < bar.bounds.width / 4
                }
                outer = container.superview
            }
            return false
        }

        private static func isBarTitle(_ view: UIView) -> Bool {
            NSStringFromClass(type(of: view)) == "_UINavigationBarTitleControl"
        }

        private static func isKeyboard(_ view: UIView) -> Bool {
            let name = NSStringFromClass(type(of: view))
            return ["RemoteKeyboard", "InputSetContainer", "InputSetHost", "InputAssistant", "FormAccessory"]
                .contains(where: name.contains)
        }

        private static func isLeaf(_ view: UIView) -> Bool {
            view is UIButton || view is UISwitch || view is UITextField || view is UISlider || view is UILabel
                || view is UITextView || view is WKWebView || view is UIPageControl || isBarTitle(view)
        }

        private static func isMenuItem(_ view: UIView) -> Bool {
            NSStringFromClass(type(of: view)).contains("ContextMenuCell")
        }

        private static func isAlertAction(_ view: UIView) -> Bool {
            NSStringFromClass(type(of: view)).contains("InterfaceActionCustomViewRepresentation")
        }

        private static func isActing(_ view: UIView) -> Bool {
            switch view {
            case let cell as UITableViewCell: cell.selectionStyle != .none
            case is UICollectionViewCell: true
            case let text as UITextView: text.isEditable
            case is UIPageControl: false
            case is UIControl: !isBarTitle(view)
            default: isAlertAction(view) || NSStringFromClass(type(of: view)) == "UISegment"
            }
        }

        private static func actsByTraits(_ traits: UIAccessibilityTraits) -> Bool {
            [.button, .link, .adjustable, .searchField].contains { traits.contains($0) }
        }

        // MARK: What a control says

        private static func role(
            of view: UIView, traits: UIAccessibilityTraits, isActing: Bool, id: String,
        ) -> String? {
            switch view {
            case is UISearchTextField: return "searchbox"
            case is UITextField: return "textbox"
            case let text as UITextView: return text.isEditable ? "textbox" : "label"
            case is UISwitch: return "switch"
            case is UISlider: return "slider"
            case is UITableViewCell: return "row"
            case is UICollectionViewCell: return isMenuItem(view) ? "menuitem" : "row"
            case is UITableView: return "table"
            case is UINavigationBar, is UIToolbar: return "toolbar"
            case is UISegmentedControl: return "tablist"
            case is WKWebView: return "group"
            case let label as UILabel:
                if (label.text ?? "").isEmpty { return nil }
                return traits.contains(.header) ? "heading" : "label"
            default: break
            }
            if NSStringFromClass(type(of: view)) == "UISegment" { return "tab" }
            if isBarTitle(view) { return "heading" }
            if view.next is UIAlertController { return "dialog" }
            if view.isAccessibilityElement, let role = role(of: traits) { return role }
            if isActing { return "button" }
            if view.isAccessibilityElement { return "label" }
            if view is UIScrollView { return id.isEmpty ? nil : "scrollview" }
            return id.isEmpty ? nil : "group"
        }

        private static func role(of traits: UIAccessibilityTraits) -> String? {
            if traits.contains(.link) { return "link" }
            if traits.contains(.searchField) { return "searchbox" }
            if traits.contains(.adjustable) { return "slider" }
            if traits.contains(.button) { return "button" }
            if traits.contains(.header) { return "heading" }
            if traits.contains(.image) { return "image" }
            return nil
        }

        private static func name(of view: UIView, isActing: Bool) -> String {
            if let page = view as? WKWebView { return page.title ?? "" }
            if let alert = view.next as? UIAlertController {
                return [alert.title, alert.message].compactMap(\.self).joined(separator: ". ")
            }
            if let label = view.accessibilityLabel, !label.isEmpty { return label }
            switch view {
            case let button as UIButton:
                if let title = button.currentTitle ?? button.currentAttributedTitle?.string { return title }
                if let title = button.configuration?.title { return title }
            case let label as UILabel:
                return label.text ?? ""
            case let field as UITextField:
                return field.placeholder ?? field.attributedPlaceholder?.string ?? ""
            case let toggle as UISwitch:
                // A switch in a row is called as its row.
                var outer = toggle.superview
                while let container = outer {
                    if let cell = container as? UITableViewCell { return name(of: cell, isActing: true) }
                    outer = container.superview
                }
                return ""
            default:
                break
            }
            return isActing || view.isAccessibilityElement || isBarTitle(view)
                ? texts(in: view).joined(separator: ", ")
                : ""
        }

        /// The labels in a view that no control of its own holds.
        private static func texts(in view: UIView) -> [String] {
            view.subviews.flatMap { part -> [String] in
                guard !part.isHidden, part.alpha > 0.01 else { return [] }
                if let label = part as? UILabel { return [label.text ?? ""].filter { !$0.isEmpty } }
                return part is UIControl ? [] : texts(in: part)
            }
        }

        private static func value(of view: UIView) -> String? {
            switch view {
            case let page as WKWebView: page.url?.absoluteString ?? ""
            case let field as UITextField: field.isSecureTextEntry ? "••••" : field.text ?? ""
            case let text as UITextView: text.isEditable ? text.text : nil
            case let slider as UISlider: "\(slider.value)"
            case is UISwitch: nil
            // UIKit makes a row an element only once a screen reader asks.
            case let cell as UITableViewCell: cell.accessibilityValue.flatMap { $0.isEmpty ? nil : $0 }
            default: view.isAccessibilityElement ? view.accessibilityValue.flatMap { $0.isEmpty ? nil : $0 } : nil
            }
        }

        private static func states(of view: UIView, traits: UIAccessibilityTraits) -> [String] {
            var states = states(of: traits)
            func add(_ state: String, _ isSo: Bool) {
                if isSo, !states.contains(state) { states.append(state) }
            }
            if let toggle = view as? UISwitch { add("checked", toggle.isOn) }
            if let cell = view as? UITableViewCell { add("selected", cell.accessoryType == .checkmark) }
            if let control = view as? UIControl {
                add("selected", control.isSelected)
                add("disabled", !control.isEnabled)
            }
            if isMenuItem(view) { add("disabled", isDim(view)) }
            add("focused", view is any UITextInput && view.isFirstResponder)
            return states
        }

        /// The system draws an item of its menus that cannot be chosen in the second label color, from iOS 27 in the
        /// third, and tells no more. Of one that can, only the subtitle is dim.
        private static func isDim(_ item: UIView) -> Bool {
            let colors = labels(in: item).map(\.textColor)
            return !colors.isEmpty && colors.allSatisfy { $0 == .secondaryLabel || $0 == .tertiaryLabel }
        }

        private static func labels(in view: UIView) -> [UILabel] {
            ((view as? UILabel).map { [$0] } ?? []) + view.subviews.flatMap(labels)
        }

        private static func states(of traits: UIAccessibilityTraits) -> [String] {
            (traits.contains(.selected) ? ["selected"] : []) + (traits.contains(.notEnabled) ? ["disabled"] : [])
        }

        // MARK: Where it is

        private static func screenFrame(of view: UIView) -> CGRect {
            guard let window = view as? UIWindow ?? view.window else { return .zero }
            return window.convert(view.convert(view.bounds, to: window), to: window.screen.coordinateSpace)
        }

        private static func view(of element: NSObject) -> UIView? {
            if let view = element as? UIView { return view }
            var container = (element as? UIAccessibilityElement)?.accessibilityContainer as? NSObject
            while let outer = container {
                if let view = outer as? UIView { return view }
                container = (outer as? UIAccessibilityElement)?.accessibilityContainer as? NSObject
            }
            return nil
        }

        /// What a finger at a point of the screen reaches.
        private static func hit(_ point: CGPoint, in windows: [UIWindow]) -> UIView? {
            for window in windows where window.isUserInteractionEnabled {
                let place = window.convert(point, from: window.screen.coordinateSpace)
                if let view = window.hitTest(place, with: nil) { return view }
            }
            return nil
        }

        /// Whether `hit` is a clear layer that takes the fingers for the views under it, as the tab switcher's does for
        /// its cards, and `view` is the front one of them there.
        private static func hands(_ hit: UIView, _ point: CGPoint, to view: UIView) -> Bool {
            // UIKit puts views of its own in every scroll view.
            guard let scroll = hit as? UIScrollView,
                  scroll.subviews.allSatisfy({ NSStringFromClass(type(of: $0)).hasPrefix("_UI") }),
                  let owner = scroll.superview, view.isDescendant(of: owner), let siblings = view.superview?.subviews,
                  let window = view.window else { return false }
            let place = window.convert(point, from: window.screen.coordinateSpace)
            return siblings.last { $0.isAccessibilityElement && !$0.isHidden && $0.bounds.contains($0.convert(
                place,
                from: window,
            )) }
                === view
        }

        /// The nearest view around `view` that has a name or an id, for a refusal.
        private static func describe(_ view: UIView) -> String {
            var outer: UIView? = view
            while let candidate = outer {
                if isKeyboard(candidate) { return "the keyboard" }
                if let id = candidate.accessibilityIdentifier, !id.isEmpty { return id }
                if isActing(candidate) {
                    let name = name(of: candidate, isActing: true)
                    if !name.isEmpty { return "\"\(name)\"" }
                }
                outer = candidate.superview
            }
            return NSStringFromClass(type(of: view))
        }

        private static func numbers(_ rect: CGRect) -> [Double] {
            [rect.minX, rect.minY, rect.width, rect.height].map { Double(($0 * 10).rounded()) / 10 }
        }

        // MARK: Internal

        /// The front one first. The keyboard is reported apart.
        func windows() -> [UIWindow] {
            UIApplication.shared
.connectedScenes
                .compactMap { $0 as? UIWindowScene }
                .filter { $0.activationState != .background && $0.activationState != .unattached }
                .sorted { $0.activationState.rawValue < $1.activationState.rawValue }
                .flatMap { scene in
                    Array(scene.windows.enumerated())
                        .filter { !$0.element.isHidden && $0.element.alpha > 0.01 }
                        .sorted { ($0.element.windowLevel, $0.offset) > ($1.element.windowLevel, $1.offset) }
                        .map(\.element)
                }
        }

        /// The pages in sight, the largest first.
        func pages() -> [WKWebView] {
            var pages = [(WKWebView, CGFloat)]()
            func look(at view: UIView, clip: CGRect) {
                guard !view.isHidden, view.alpha > 0.01 else { return }
                let frame = Self.screenFrame(of: view)
                let shown = view.clipsToBounds ? clip.intersection(frame) : clip
                if let page = view as? WKWebView {
                    let part = clip.intersection(frame)
                    if !part.isEmpty { pages.append((page, part.width * part.height)) }
                    return
                }
                view.subviews.forEach { look(at: $0, clip: shown) }
            }
            windows().forEach { look(at: $0, clip: Self.screenFrame(of: $0)) }
            return pages.sorted { $0.1 > $1.1 }.map(\.0)
        }

        func read() -> [String: Any] {
            let windows = windows()
            elements.removeAll(keepingCapacity: true)
            moving = windows.lazy.compactMap { Self.transition(of: $0.rootViewController) }.first
            var described = [[String: Any]]()
            for window in windows where !Self.isKeyboard(window) {
                nodes = []
                barItems = [:]
                walk(window, depth: 0, clip: Self.screenFrame(of: window), control: nil)
                guard !nodes.isEmpty else { continue }
                let frame = Self.screenFrame(of: window)
                described.append([
                    "key": number(of: window), "title": window.windowScene?.title ?? "", "frame": Self.numbers(frame),
                    "controls": nodes.map { describe($0, in: windows) },
                ])
            }
            let screen = windows.first?.screen.bounds ?? .zero
            var answer: [String: Any] = [
                "windows": described, "width": screen.width, "height": screen.height,
                "active": UIApplication.shared.applicationState == .active,
            ]
            let page = pages().first
            if let moving = moving ?? (page.flatMap(Self.motion)) {
                answer["moving"] = moving
            }
            if let page {
                answer["page"] = Self
                    .numbers(Self.screenFrame(of: page).inset(by: page.scrollView.adjustedContentInset))
            }
            let shown = keyboard.intersection(screen)
            if shown.width >= 1, shown.height >= 1 { answer["keyboard"] = Self.numbers(shown) }
            return answer
        }

        /// The view of a control the last read listed.
        func view(_ number: Int) throws -> UIView {
            guard let view = elements[number]?.value.flatMap(Self.view(of:)), view.window != nil else {
                throw BrowserMobileCheckError("The control is gone.")
            }
            return view
        }

        /// Scrolls what holds the control until it is in view.
        func reveal(_ number: Int) throws {
            let view = try view(number)
            var outer = view.superview
            while let container = outer {
                if let scroll = container as? UIScrollView, scroll.isScrollEnabled {
                    scroll.scrollRectToVisible(view.convert(view.bounds, to: scroll), animated: false)
                }
                outer = container.superview
            }
        }

        // MARK: Views

        private func walk(_ view: UIView, depth: Int, clip: CGRect, control: Node?) {
            guard !view.isHidden, view.alpha > 0.01, !Self.isKeyboard(view) else { return }
            // A picture made of controls: neither VoiceOver nor a finger gets to them.
            guard !(view is BrowserMobileBarPreview) else { return }
            if let bar = view as? UINavigationBar { note(bar) }
            if moving == nil, Self.isAnimated(view.layer) || (view as? UIScrollView).map(Self.isRolling) == true {
                moving = Self.describe(view)
            }
            let frame = Self.screenFrame(of: view)
            let visible = clip.intersection(frame)
            let inner = view.clipsToBounds ? visible : clip
            var depth = depth
            var control = control
            if let node = node(for: view, depth: depth, frame: frame, visible: visible, in: control) {
                nodes.append(node)
                depth += 1
                if node.isActing { control = node }
                if Self.isLeaf(view) { return }
            }
            let before = nodes.count
            for part in Self.parts(of: view) { walk(part, depth: depth, clip: inner, control: control) }
            // UIKit wraps a bar's button in one that has nothing to say.
            if before > 0, nodes.count > before, nodes[before - 1].element === view, nodes[before - 1].isActing,
               nodes[before - 1].name.isEmpty, nodes[before - 1].id.isEmpty,
               nodes[before...].contains(where: { $0.isActing && !$0.name.isEmpty })
            {
                nodes.remove(at: before - 1)
                for index in (before - 1)..<nodes.count { nodes[index].depth -= 1 }
                return
            }
            // A view that draws its parts itself lists them for VoiceOver.
            guard nodes.count == before else { return }
            for element in view.accessibilityElements ?? [] where !(element is UIView) {
                guard let element = element as? NSObject else { continue }
                let frame = element.accessibilityFrame
                let traits = element.accessibilityTraits
                nodes.append(Node(
                    element: element, depth: depth, role: Self.role(of: traits) ?? "label",
                    name: element.accessibilityLabel ?? "",
                    id: (element as? UIAccessibilityIdentification)?.accessibilityIdentifier ?? "",
                    value: element.accessibilityValue, states: Self.states(of: traits),
                    isActing: traits.contains(.button) || traits.contains(.link), frame: frame,
                    visible: inner.intersection(frame),
                ))
            }
        }

        private func node(
            for view: UIView, depth: Int, frame: CGRect, visible: CGRect, in control: Node?,
        ) -> Node? {
            let item = barItems[ObjectIdentifier(view)]
            let id = view.accessibilityIdentifier ?? item?.id ?? (view is WKWebView ? "browser.page" : "")
            let traits = view.accessibilityTraits
            let isActing = Self.isActing(view)
                || view.isAccessibilityElement && Self.actsByTraits(traits) && !Self.isBarTitle(view)
            if control != nil, !isActing, id.isEmpty { return nil }
            guard let role = Self.role(of: view, traits: traits, isActing: isActing, id: id) else { return nil }
            var node = Node(
                element: view, depth: depth, role: role, id: id, isActing: isActing, frame: frame, visible: visible,
            )
            node.name = item?.name ?? Self.name(of: view, isActing: isActing)
            // UIKit names its Back only for VoiceOver.
            if role == "button", node.name.isEmpty, id.isEmpty, Self.isBack(view) {
                node.name = "Back"
                node.id = "browser.sheet.back"
            }
            // UIKit builds a control of others: a bar item's button in a button, the arrow of a row.
            if let control, node.id.isEmpty || node.id == control.id, role == "button",
               node.name.isEmpty || node.name == control.name { return nil }
            node.value = Self.value(of: view)
            node.states = Self.states(of: view, traits: traits)
            return node
        }

        private func note(_ bar: UINavigationBar) {
            guard let top = bar.topItem else { return }
            for item in (top.leftBarButtonItems ?? []) + (top.rightBarButtonItems ?? []) {
                guard item.responds(to: NSSelectorFromString("view")),
                      let view = item.value(forKey: "view") as? UIView else { continue }
                barItems[ObjectIdentifier(view)] = BarItem(
                    id: item.accessibilityIdentifier, name: item.accessibilityLabel ?? item.title,
                )
            }
        }

        private func describe(_ node: Node, in windows: [UIWindow]) -> [String: Any] {
            let key = number(of: node.element)
            elements[key] = Weak(value: node.element)
            var line: [String: Any] = [
                "key": key, "depth": node.depth, "role": node.role, "frame": Self.numbers(node.frame),
            ]
            if !node.name.isEmpty { line["name"] = node.name }
            if !node.id.isEmpty { line["id"] = node.id }
            if let value = node.value { line["value"] = value }
            if !node.states.isEmpty { line["states"] = node.states }
            if node.isActing { line["acts"] = true }
            guard node.visible.width >= 1, node.visible.height >= 1 else { return line }
            line["visible"] = Self.numbers(node.visible)
            guard let view = Self.view(of: node.element) else { return line }
            // The middle, else another place on it that nothing covers, as a person would find.
            for (index, share) in Self.shares.enumerated() {
                let point = CGPoint(
                    x: node.visible.minX + node.visible.width * share.x,
                    y: node.visible.minY + node.visible.height * share.y,
                )
                guard let hit = Self.hit(point, in: windows) else { continue }
                if hit.isDescendant(of: view) || view.isDescendant(of: hit) || Self.hands(hit, point, to: view) {
                    line["point"] = [Double(point.x), Double(point.y)]
                    break
                }
                if index == 0 { line["over"] = keyboard.contains(point) ? "the keyboard" : Self.describe(hit) }
                if !node.isActing { break }
            }
            return line
        }

        private func number(of element: NSObject) -> Int {
            if let number = objc_getAssociatedObject(element, Self.numberKey) as? Int { return number }
            next += 1
            objc_setAssociatedObject(element, Self.numberKey, next, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
            return next
        }
    }
#endif
