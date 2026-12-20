// BrowserMobileSpaceLens.swift

import UIKit

/// Keep the private UIKit surface here. A missing class or changed signature
/// leaves the Space bar with its ordinary sliding selection.
@MainActor final class BrowserMobileSpaceLens {
    private struct Name {
        /// _UILiquidLensView
        static let type = Name([248, 242, 238, 235, 206, 214, 210, 206, 195, 235, 194, 201, 212, 241, 206, 194, 208])
        /// initWithRestingBackground:
        static let create = Name([
            206,
            201,
            206,
            211,
            240,
            206,
            211,
            207,
            245,
            194,
            212,
            211,
            206,
            201,
            192,
            229,
            198,
            196,
            204,
            192,
            213,
            200,
            210,
            201,
            195,
            157,
        ])
        /// setLiftedContainerView:
        static let container = Name([
            212,
            194,
            211,
            235,
            206,
            193,
            211,
            194,
            195,
            228,
            200,
            201,
            211,
            198,
            206,
            201,
            194,
            213,
            241,
            206,
            194,
            208,
            157,
        ])
        /// setLiftedContentView:
        static let content = Name([
            212,
            194,
            211,
            235,
            206,
            193,
            211,
            194,
            195,
            228,
            200,
            201,
            211,
            194,
            201,
            211,
            241,
            206,
            194,
            208,
            157,
        ])
        /// setLiftedContentMode:
        static let mode = Name([
            212,
            194,
            211,
            235,
            206,
            193,
            211,
            194,
            195,
            228,
            200,
            201,
            211,
            194,
            201,
            211,
            234,
            200,
            195,
            194,
            157,
        ])
        /// setStyle:
        static let style = Name([212, 194, 211, 244, 211, 222, 203, 194, 157])
        /// setWarpsContentBelow:
        static let warp = Name([
            212,
            194,
            211,
            240,
            198,
            213,
            215,
            212,
            228,
            200,
            201,
            211,
            194,
            201,
            211,
            229,
            194,
            203,
            200,
            208,
            157,
        ])
        // setLifted:animated:alongsideAnimations:completion:
        static let lift = Name([
            212,
            194,
            211,
            235,
            206,
            193,
            211,
            194,
            195,
            157,
            198,
            201,
            206,
            202,
            198,
            211,
            194,
            195,
            157,
            198,
            203,
            200,
            201,
            192,
            212,
            206,
            195,
            194,
            230,
            201,
            206,
            202,
            198,
            211,
            206,
            200,
            201,
            212,
            157,
            196,
            200,
            202,
            215,
            203,
            194,
            211,
            206,
            200,
            201,
            157,
        ])

        let string: String

        var selector: Selector { NSSelectorFromString(string) }

        @inline(never) init(_ bytes: [UInt8]) {
            self.string = String(decoding: bytes.map { $0 ^ 0xA7 }, as: UTF8.self)
        }

        func matches(_ type: AnyClass, _ signature: String) -> Bool {
            guard let method = class_getInstanceMethod(type, selector),
                  let encoding = method_getTypeEncoding(method) else { return false }
            return String(cString: encoding).filter { !$0.isNumber } == signature
        }
    }

    let view: UIView

    private let tint = UIView()
    private let cutout = UIView()
    private let mask = UIView()
    private var lifted = false

    init?(host: UIView, normal: UIView, selected: UIView) {
        guard let type = NSClassFromString(Name.type.string) as? UIView.Type,
              Name.create.matches(type, "@@:@"), Name.container.matches(type, "v@:@"),
              Name.content.matches(type, "v@:@"), Name.mode.matches(type, "v@:q"),
              Name.style.matches(type, "v@:q"), Name.warp.matches(type, "v@:B"),
              Name.lift.matches(type, "v@:BB@?@?"),
              let object = (type as AnyObject).perform(NSSelectorFromString("alloc"))?.takeUnretainedValue()
        else { return nil }
        typealias Create = @convention(c) (AnyObject, Selector, UIView) -> Unmanaged<UIView>?
        let create = unsafeBitCast(type.instanceMethod(for: Name.create.selector), to: Create.self)
        guard let lens = create(object, Name.create.selector, UIView())?.takeRetainedValue() else { return nil }
        self.view = lens
        lens.isUserInteractionEnabled = false
        lens.layer.zPosition = 10
        normal.superview?.insertSubview(lens, belowSubview: normal)
        // Only the blue copy should be visible through the glass. Cut the
        // same moving capsule out of the ordinary labels, including at rest.
        mask.backgroundColor = .black
        cutout.backgroundColor = .black
        cutout.layer.compositingFilter = "destOut"
        mask.addSubview(cutout)
        normal.mask = mask
        tint.backgroundColor = UIColor.white.withAlphaComponent(0.14)
        tint.frame = selected.bounds
        tint.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        selected.insertSubview(tint, at: 0)
        lens.perform(Name.container.selector, with: host)
        lens.perform(Name.content.selector, with: selected)
        typealias IntegerSetter = @convention(c) (AnyObject, Selector, Int) -> Void
        for name in [Name.mode, .style] {
            unsafeBitCast(lens.method(for: name.selector), to: IntegerSetter.self)(lens, name.selector, 1)
        }
        typealias BoolSetter = @convention(c) (AnyObject, Selector, Bool) -> Void
        let warp = Name.warp.selector
        unsafeBitCast(lens.method(for: warp), to: BoolSetter.self)(lens, warp, true)
    }

    func syncMask(in bounds: CGRect) {
        mask.frame = bounds
        cutout.bounds = view.bounds
        cutout.center = view.center
        cutout.layer.cornerRadius = min(view.bounds.width, view.bounds.height) / 2
        cutout.alpha = view.alpha
    }

    func setLifted(_ value: Bool) {
        guard lifted != value else { return }
        lifted = value
        typealias Block = @convention(block) () -> Void
        typealias Lift = @convention(c) (AnyObject, Selector, Bool, Bool, @escaping Block, Block?) -> Void
        let selector = Name.lift.selector
        let lift = unsafeBitCast(view.method(for: selector), to: Lift.self)
        lift(view, selector, value, !UIAccessibility.isReduceMotionEnabled, {}, {})
        tint.alpha = value ? 0 : 1
    }
}
