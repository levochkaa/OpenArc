// BrowserPullToRefresh.swift

import UIKit
import WebKit

// MARK: - BrowserPullToRefresh

/// Pull to refresh for a page's scroll view: a ring over the top of the page
/// that fills as the page is pulled down past its top, and a reload when the
/// finger lets go past the full ring. The scroll view keeps its own rubber
/// band: nothing holds the page down, and the reload starts once the page is
/// back at its top, so a quick reload never cuts the page's return short.
@MainActor final class BrowserPullToRefresh: NSObject {
    // MARK: Internal

    /// How far past its top the page is pulled when the ring starts to show.
    static let ringStart: CGFloat = 70
    /// How far past its top the page is pulled when the ring is whole, the
    /// least a release needs to reload.
    static let threshold: CGFloat = 95
    static let ringDiameter: CGFloat = 26

    // MARK: Private

    private weak var scrollView: UIScrollView?
    private weak var host: UIView?
    private let onRefresh: () -> Void
    private let ring = Ring()
    private var observation: NSKeyValueObservation?
    /// Let go past the threshold: the ring fades out and stays hidden until
    /// the page is back at its top.
    private var isReleased = false

    private var pull: CGFloat {
        guard let scrollView else { return 0 }
        return -(scrollView.contentOffset.y + scrollView.adjustedContentInset.top)
    }

    init(scrollView: UIScrollView, host: UIView, onRefresh: @escaping () -> Void) {
        self.scrollView = scrollView
        self.host = host
        self.onRefresh = onRefresh
        super.init()
        ring.alpha = 0
        ring.isUserInteractionEnabled = false
        host.addSubview(ring)
        scrollView.panGestureRecognizer.addTarget(self, action: #selector(panned(_:)))
        self.observation = scrollView.observe(\.contentOffset) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.update() }
        }
    }

    /// The share of the ring drawn at a pull of `pull` points.
    static func progress(pull: CGFloat) -> CGFloat {
        min(max((pull - ringStart) / (threshold - ringStart), 0), 1)
    }

    private func update() {
        guard let host else { return }
        let pull = pull
        if pull <= 0.5, isReleased {
            isReleased = false
            onRefresh()
        }
        ring.bounds = CGRect(x: 0, y: 0, width: Self.ringDiameter, height: Self.ringDiameter)
        ring.center = CGPoint(x: host.bounds.midX, y: host.safeAreaInsets.top + 21)
        host.bringSubviewToFront(ring)
        guard !isReleased else { return }
        let progress = Self.progress(pull: pull)
        ring.progress = progress
        ring.alpha = progress > 0 ? min(progress * 3, 1) : 0
        ring.color = ringColor()
    }

    /// White over a dark or colored page, gray over a light one.
    private func ringColor() -> UIColor {
        var white: CGFloat = 1
        let background = (host as? WKWebView)?.underPageBackgroundColor ?? scrollView?.backgroundColor ?? .black
        background.resolvedColor(with: host?.traitCollection ?? .current).getWhite(&white, alpha: nil)
        return white > 0.75 ? UIColor(white: 0.45, alpha: 1) : UIColor(white: 1, alpha: 0.9)
    }

    @objc private func panned(_ gesture: UIPanGestureRecognizer) {
        guard gesture.state == .ended || gesture.state == .cancelled, pull >= Self.threshold,
              gesture.state == .ended else { return }
        isReleased = true
        UIView.animate(withDuration: 0.12, delay: 0, options: [.beginFromCurrentState]) {
            self.ring.alpha = 0
        }
    }
}

// MARK: BrowserPullToRefresh.Ring

extension BrowserPullToRefresh {
    /// A spinning ring with a fading tail, drawn up to `progress`.
    final class Ring: UIView {
        // MARK: Internal

        var progress: CGFloat = 0 {
            didSet {
                CATransaction.begin()
                CATransaction.setDisableActions(true)
                shape.strokeEnd = 0.85 * progress
                CATransaction.commit()
            }
        }

        var color = UIColor.white {
            didSet {
                guard color != oldValue || gradient.colors == nil else { return }
                gradient.colors = [color.withAlphaComponent(0).cgColor, color.cgColor]
            }
        }

        // MARK: Private

        private let gradient = CAGradientLayer()
        private let shape = CAShapeLayer()

        override init(frame: CGRect) {
            super.init(frame: frame)
            gradient.type = .conic
            gradient.startPoint = CGPoint(x: 0.5, y: 0.5)
            gradient.endPoint = CGPoint(x: 0.5, y: 0)
            shape.fillColor = nil
            shape.strokeColor = UIColor.black.cgColor
            shape.lineWidth = 2.5
            shape.lineCap = .round
            gradient.mask = shape
            layer.addSublayer(gradient)
            self.color = .white
            let spin = CABasicAnimation(keyPath: "transform.rotation.z")
            spin.fromValue = 0
            spin.toValue = 2 * Double.pi
            spin.duration = 0.9
            spin.repeatCount = .infinity
            spin.isRemovedOnCompletion = false
            gradient.add(spin, forKey: "spin")
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        override func layoutSubviews() {
            super.layoutSubviews()
            CATransaction.begin()
            CATransaction.setDisableActions(true)
            gradient.frame = bounds
            shape.frame = bounds
            let inset = shape.lineWidth / 2
            // From the top, the way the gradient's tail runs.
            shape.path = UIBezierPath(
                arcCenter: CGPoint(x: bounds.midX, y: bounds.midY), radius: bounds.width / 2 - inset,
                startAngle: -.pi / 2, endAngle: 1.5 * .pi, clockwise: true,
            ).cgPath
            CATransaction.commit()
        }
    }
}
