// BrowserMobileBackdrop.swift

import UIKit

// MARK: - BrowserMobileBackdrop

/// Whether the page under the phone's bar is dark, so the bar's material and
/// controls turn dark with it.
enum BrowserMobileBackdrop {
    /// Relative luminance under which a page counts as dark: where white and
    /// black text have the same contrast on it.
    static let darkBelow: CGFloat = 0.179

    static let buttonFill = UIColor {
        $0.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: 0.12) : UIColor(white: 0, alpha: 0.1)
    }

    static let buttonBorder = UIColor {
        $0.userInterfaceStyle == .dark ? UIColor(white: 1, alpha: 0.08) : UIColor(white: 0, alpha: 0.12)
    }

    /// Glyphs on the bar and the page menu.
    static let glyph = UIColor {
        $0.userInterfaceStyle == .dark ? .white : UIColor(white: 0.21, alpha: 1)
    }

    private static let sampleSide = 8

    /// Average relative luminance of an image's pixels, nil for one with nothing drawn in a part of it, as a page's
    /// picture has right after the screen turns.
    static func luminance(of image: CGImage) -> CGFloat? {
        guard let samples = luminanceSamples(image) else { return nil }
        return samples.reduce(0, +) / CGFloat(samples.count)
    }

    /// The color most of an image has, nil for one with nothing drawn in a part of it.
    static func mainColor(of image: CGImage) -> UIColor? {
        let width = 64, height = 4
        var pixels = [UInt32](repeating: 0, count: width * height)
        let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(
                data: buffer.baseAddress, width: width, height: height, bitsPerComponent: 8, bytesPerRow: width * 4,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue,
            ) else { return false }
            context.interpolationQuality = .none
            context.draw(image, in: CGRect(x: 0, y: 0, width: width, height: height))
            return true
        }
        // The alpha is the last byte.
        guard drawn, pixels.allSatisfy({ $0 >> 24 == 255 }) else { return nil }
        let counts = pixels.reduce(into: [UInt32: Int]()) { $0[$1, default: 0] += 1 }
        return counts.max { $0.value < $1.value }.map { pixel, _ in
            UIColor(
                red: CGFloat(pixel & 255) / 255, green: CGFloat(pixel >> 8 & 255) / 255,
                blue: CGFloat(pixel >> 16 & 255) / 255, alpha: 1,
            )
        }
    }

    /// Ignore the center of the screen and outliers such as a passing line of text.
    static func isDarkUnderStatusIcons(_ image: CGImage) -> Bool? {
        guard let samples = luminanceSamples(image) else { return nil }
        var darkCount = 0
        for (index, value) in samples.enumerated() {
            let column = index % sampleSide
            if column < sampleSide / 4 || column >= 3 * sampleSide / 4, isDark(luminance: value) { darkCount += 1 }
        }
        return darkCount > samples.count / 4
    }

    /// Relative luminance of an opaque color; nil for one that cannot be read
    /// or is mostly transparent.
    static func luminance(of color: UIColor) -> CGFloat? {
        var red: CGFloat = 0, green: CGFloat = 0, blue: CGFloat = 0, alpha: CGFloat = 0
        guard color.getRed(&red, green: &green, blue: &blue, alpha: &alpha), alpha > 0.5 else { return nil }
        return luminance(
            red: min(max(red, 0), 1), green: min(max(green, 0), 1), blue: min(max(blue, 0), 1),
        )
    }

    static func isDark(luminance: CGFloat) -> Bool {
        luminance < darkBelow
    }

    /// Whether the page moved between two looks at its offset. Reading its pixels then costs a frame, and that shows at
    /// any speed. A page that came or went meanwhile has not moved.
    static func isMoving(from start: CGFloat?, to end: CGFloat?) -> Bool {
        guard let start, let end else { return false }
        return abs(end - start) > 0.5
    }

    private static func luminanceSamples(_ image: CGImage) -> [CGFloat]? {
        let side = sampleSide
        var pixels = [UInt8](repeating: 0, count: side * side * 4)
        let drawn = pixels.withUnsafeMutableBytes { buffer -> Bool in
            guard let context = CGContext(
                data: buffer.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side * 4,
                space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue,
            ) else { return false }
            context.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
            return true
        }
        guard drawn else { return nil }
        var samples = [CGFloat]()
        samples.reserveCapacity(side * side)
        for index in stride(from: 0, to: pixels.count, by: 4) {
            guard pixels[index + 3] > 127 else { return nil }
            samples.append(luminance(
                red: CGFloat(pixels[index]) / 255, green: CGFloat(pixels[index + 1]) / 255,
                blue: CGFloat(pixels[index + 2]) / 255,
            ))
        }
        return samples
    }

    private static func luminance(red: CGFloat, green: CGFloat, blue: CGFloat) -> CGFloat {
        func linear(_ c: CGFloat) -> CGFloat {
            c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4)
        }
        return 0.2126 * linear(red) + 0.7152 * linear(green) + 0.0722 * linear(blue)
    }
}

// MARK: - BrowserMobileStatusBand

/// The page's chosen color at the top, giving way to the page itself as it
/// scrolls under the clock. Over a header the page pins to its top edge the
/// color stays solid, as Safari keeps it.
final class BrowserMobileStatusBand: UIView {
    private final class Fade: UIView {
        override static var layerClass: AnyClass { CAGradientLayer.self }

        override init(frame: CGRect) {
            super.init(frame: frame)
            guard let gradient = layer as? CAGradientLayer else { return }
            gradient.colors = [UIColor.black.cgColor, UIColor.black.cgColor, UIColor.clear.cgColor]
            gradient.locations = [0, 0.35, 0.9]
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }
    }

    /// The page pins a header right under the band.
    var isPinned = false {
        didSet { if isPinned != oldValue { update() } }
    }

    /// Off, the color stays solid over every page.
    var blursPage = BrowserMobileBarBlur.isOn() {
        didSet { if blursPage != oldValue { update() } }
    }

    private(set) var animator: UIViewPropertyAnimator?

    private let gap = UIView()
    private let blur = UIVisualEffectView()
    private var scrollDistance: CGFloat = 0

    var pageUnderClock: Bool { bounds.height > 0 && gap.frame.maxY < bounds.midY }

    override init(frame: CGRect) {
        super.init(frame: frame)
        isUserInteractionEnabled = false
        gap.backgroundColor = .white
        blur.isHidden = true
        addSubview(gap)
        addSubview(blur)
        for name in [UIScene.didEnterBackgroundNotification, UIScene.willEnterForegroundNotification] {
            NotificationCenter.default.addObserver(self, selector: #selector(restoreBlur), name: name, object: nil)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        guard blur.bounds.size != bounds.size else { return }
        blur.frame = bounds
        blur.mask = Fade(frame: bounds)
    }

    override func didMoveToWindow() {
        super.didMoveToWindow()
        // A paused animator must not outlive its run.
        if window == nil { releaseBlur() } else { restoreBlur() }
    }

    func setColor(_ color: UIColor) {
        gap.backgroundColor = color
    }

    /// Only fill the exposed inset. Once the page reaches the clock its own
    /// pixels supply the color, even on a site with a contrasting theme-color.
    func setScrollDistance(_ distance: CGFloat) {
        scrollDistance = distance
        update()
    }

    private func update() {
        let height = isPinned || !blursPage ? bounds.height : max(0, bounds.height - max(0, scrollDistance))
        let frame = CGRect(x: 0, y: 0, width: bounds.width, height: height)
        if gap.frame != frame { gap.frame = frame }
        let covered = height == bounds.height
        guard blur.isHidden != covered else { return }
        blur.isHidden = covered
        if covered { releaseBlur() } else { restoreBlur() }
    }

    /// Holds a small fraction of the light blur in both appearances, without a
    /// tint layer: the dark material dims even saturated colors.
    private func holdBlur() {
        releaseBlur()
        let animator = UIViewPropertyAnimator(duration: 1, curve: .linear) { [blur] in
            blur.effect = UIBlurEffect(style: .systemUltraThinMaterialLight)
        }
        animator.pausesOnCompletion = true
        animator.fractionComplete = 0.12
        self.animator = animator
    }

    private func releaseBlur() {
        animator?.stopAnimation(true)
        animator = nil
        blur.effect = nil
    }

    /// The system runs a held animation to its end when the app leaves the
    /// screen, which leaves the whole light material over the page.
    @objc private func restoreBlur() {
        if !blur.isHidden, window != nil { holdBlur() }
    }
}

// MARK: - BrowserMobileBarMaterial

/// The bar's surface: the page blurred under a thin light or thin dark
/// material, following the view's interface style, with a wash over it that
/// is strongest along the top edge and lets more of the page through toward
/// the bottom edge of the screen.
final class BrowserMobileBarMaterial: UIVisualEffectView {
    /// The wash over the material: its white and its opacity at the top and
    /// at the bottom, the bottom one reached at the view's bottom edge.
    struct Wash: Equatable {
        static let light = Wash(white: 0.973, top: 0.38, bottom: 0.2)
        /// None: the thin dark material alone keeps a colored page's color.
        static let dark = Wash(white: 0.067, top: 0, bottom: 0)

        var white: CGFloat
        var top: CGFloat
        var bottom: CGFloat

        static func forStyle(_ style: UIUserInterfaceStyle) -> Wash {
            style == .dark ? dark : light
        }
    }

    /// The wash: one opacity down to `span` above the bottom edge, then a
    /// linear ramp to the bottom opacity.
    private final class WashView: UIView {
        override static var layerClass: AnyClass { CAGradientLayer.self }

        override var frame: CGRect {
            didSet { if frame.height != oldValue.height { updateGradient() } }
        }

        var wash = Wash.light {
            didSet { if wash != oldValue { updateGradient() } }
        }

        var span: CGFloat = 0 {
            didSet { if span != oldValue { updateGradient() } }
        }

        override init(frame: CGRect) {
            super.init(frame: frame)
            updateGradient()
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        private func updateGradient() {
            guard let gradient = layer as? CAGradientLayer else { return }
            let top = UIColor(white: wash.white, alpha: wash.top).cgColor
            let bottom = UIColor(white: wash.white, alpha: wash.bottom).cgColor
            let start = bounds.height > span ? 1 - span / bounds.height : 0
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            gradient.colors = [top, top, bottom]
            gradient.locations = [0, NSNumber(value: Double(start)), 1]
            CATransaction.commit()
        }
    }

    /// Height over which the wash thins, up from the bottom edge: the
    /// expanded bar's height, so a taller panel keeps the top opacity above it.
    static let washSpan: CGFloat = 76
    /// Opacity of the top hairline: black on the light material, white on
    /// the dark one.
    static let hairlineAlpha: CGFloat = 0.1

    /// Transparent over the card stack. The grid scrolls behind the material.
    var showsMaterial = true {
        didSet { updateEffect() }
    }

    /// Off while a panel grown out of the bar stands in for it, so the two
    /// materials do not stack.
    var isCovered = false {
        didSet {
            if isCovered != oldValue { updateEffect() }
        }
    }

    /// A hairline along the top edge, as the bar has and panels do not.
    var showsTopHairline = false {
        didSet { updateEffect() }
    }

    /// A solid color in place of the blur, until the material turns into a panel's.
    var isSolid = false {
        didSet { if isSolid != oldValue { updateEffect() } }
    }

    /// How far the material has turned into the panel glass, from 0 (the
    /// bar's material) to 1.
    private(set) var glassShare: CGFloat = 0

    /// The look of the search panel this material turns into as the panel
    /// rises out of the bar, which can be the opposite of the bar's.
    var panelStyle = UIUserInterfaceStyle.dark {
        didSet { if panelStyle != oldValue { updateEffect() } }
    }

    private let solid = UIView()
    private let wash = WashView()
    private let hairline = UIView()
    private let shade = UIView()
    /// Holds the blur partway between the bar's and the glass's while a
    /// finger moves the panel; one effect view keeps the page blurred all the
    /// way, where fading two would let it show through.
    private var glassAnimator: UIViewPropertyAnimator?

    /// The panel glass's shade over the blur.
    var shadeColor: UIColor? {
        get { shade.backgroundColor }
        set { shade.backgroundColor = newValue }
    }

    private var panelGlass: UIBlurEffect {
        UIBlurEffect(style: panelStyle == .dark ? .systemUltraThinMaterialDark : .systemUltraThinMaterialLight)
    }

    /// The bar's own effect, or none where the bar shows what is behind it.
    private var restingEffect: UIVisualEffect? {
        guard showsMaterial, !isCovered, !isSolid else { return nil }
        let dark = traitCollection.userInterfaceStyle == .dark
        return UIBlurEffect(style: dark ? .systemThinMaterialDark : .systemThinMaterialLight)
    }

    init() {
        super.init(effect: nil)
        wash.isUserInteractionEnabled = false
        hairline.isUserInteractionEnabled = false
        shade.isUserInteractionEnabled = false
        shade.alpha = 0
        solid.isUserInteractionEnabled = false
        solid.backgroundColor = UIColor { UIColor(white: $0.userInterfaceStyle == .dark ? 0.11 : 0.965, alpha: 1) }
        contentView.insertSubview(solid, at: 0)
        contentView.insertSubview(wash, aboveSubview: solid)
        contentView.insertSubview(shade, aboveSubview: wash)
        contentView.insertSubview(hairline, aboveSubview: shade)
        updateEffect()
        if #available(iOS 17,*) {
            registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitDisplayScale.self]) {
                (view: BrowserMobileBarMaterial, _) in
                view.updateEffect()
                view.setNeedsLayout()
            }
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

    override func layoutSubviews() {
        super.layoutSubviews()
        solid.frame = contentView.bounds
        wash.frame = contentView.bounds
        wash.span = Self.washSpan
        shade.frame = contentView.bounds
        let scale = traitCollection.displayScale > 0 ? traitCollection.displayScale : 1
        hairline.frame = CGRect(x: 0, y: 0, width: contentView.bounds.width, height: 1 / scale)
    }

    override func willMove(toWindow newWindow: UIWindow?) {
        super.willMove(toWindow: newWindow)
        // A paused animator must not outlive its run.
        if newWindow == nil { endGlassAnimator() }
    }

    @available(iOS, deprecated: 17.0)
    override func traitCollectionDidChange(_ previousTraitCollection: UITraitCollection?) {
        super.traitCollectionDidChange(previousTraitCollection)
        if #available(iOS 17, *) { return }
        updateEffect()
        setNeedsLayout()
    }

    /// Turns the material toward the panel glass. Inside an animation block
    /// the change animates; `interactive` holds it partway, as a finger
    /// moving the panel does.
    func setGlassShare(_ share: CGFloat, interactive: Bool = false) {
        glassShare = share
        wash.alpha = showsMaterial ? 1 - share : 0
        solid.alpha = showsMaterial && isSolid ? 1 - share : 0
        shade.alpha = share
        if interactive {
            if glassAnimator == nil {
                UIView.performWithoutAnimation { effect = restingEffect }
                let animator = UIViewPropertyAnimator(duration: 1, curve: .linear) { [weak self, panelGlass] in
                    self?.effect = panelGlass
                }
                animator.pausesOnCompletion = true
                glassAnimator = animator
            }
            glassAnimator?.fractionComplete = share
        } else {
            endGlassAnimator()
            effect = share > 0 ? panelGlass : restingEffect
        }
    }

    private func endGlassAnimator() {
        guard let animator = glassAnimator else { return }
        glassAnimator = nil
        animator.stopAnimation(true)
    }

    private func updateEffect() {
        let shows = showsMaterial && !isCovered
        // Faded rather than hidden, so the material can fade out with its blur.
        wash.alpha = shows ? 1 : 0
        solid.alpha = shows && isSolid ? 1 - glassShare : 0
        hairline.alpha = shows && showsTopHairline ? 1 : 0
        let dark = traitCollection.userInterfaceStyle == .dark
        wash.wash = Wash.forStyle(traitCollection.userInterfaceStyle)
        hairline.backgroundColor = UIColor(white: dark ? 1 : 0, alpha: Self.hairlineAlpha)
        if glassAnimator != nil {
            // Starts the held blur again from the new resting effect.
            endGlassAnimator()
            setGlassShare(glassShare, interactive: true)
        } else {
            effect = glassShare > 0 ? panelGlass : restingEffect
        }
    }
}
