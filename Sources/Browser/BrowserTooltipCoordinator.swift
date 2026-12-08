// BrowserTooltipCoordinator.swift

import Combine
import Foundation

// MARK: - BrowserTooltipPlacement

enum BrowserTooltipPlacement {
    case belowLeading
    /// What `belowLeading` turns into where it would pass the trailing edge: the bubble hangs to the leading side,
    /// its sharp corner top trailing, at the mirrored anchor.
    case belowTrailing
    case aboveCapsule
    /// A capsule beside the source's trailing edge, centered on it, for buttons with
    /// something above them that the tooltip must not cover.
    case trailingCapsule
}

// MARK: - BrowserTooltipPlacementResolver

enum BrowserTooltipPlacementResolver {
    // MARK: Internal

    static let defaultViewportPadding: CGFloat = 8

    static func topLeft(
        sourceFrame: CGRect,
        tooltipSize: CGSize,
        containerSize: CGSize,
        placement: BrowserTooltipPlacement,
        verticalGap: CGFloat = 8,
        anchorXFraction: CGFloat = 0.75,
        anchorYFraction: CGFloat = 0.75,
        viewportPadding: CGFloat = defaultViewportPadding,
    ) -> CGPoint {
        let proposedTopLeft = proposedTopLeft(
            sourceFrame: sourceFrame,
            tooltipSize: tooltipSize,
            placement: resolvedPlacement(
                placement,
                sourceFrame: sourceFrame,
                tooltipSize: tooltipSize,
                containerSize: containerSize,
                anchorXFraction: anchorXFraction,
                viewportPadding: viewportPadding,
            ),
            verticalGap: verticalGap,
            anchorXFraction: anchorXFraction,
            anchorYFraction: anchorYFraction,
        )

        return CGPoint(
            x: clamped(
                proposedTopLeft.x,
                minimum: viewportPadding,
                maximum: max(viewportPadding, containerSize.width - tooltipSize.width - viewportPadding),
            ),
            y: clamped(
                proposedTopLeft.y,
                minimum: viewportPadding,
                maximum: max(viewportPadding, containerSize.height - tooltipSize.height - viewportPadding),
            ),
        )
    }

    /// `belowLeading` flips to `belowTrailing` when the bubble would pass the container's trailing edge, so its
    /// sharp corner still points at the source instead of the bubble sliding away from it.
    static func resolvedPlacement(
        _ placement: BrowserTooltipPlacement,
        sourceFrame: CGRect,
        tooltipSize: CGSize,
        containerSize: CGSize,
        anchorXFraction: CGFloat = 0.75,
        viewportPadding: CGFloat = defaultViewportPadding,
    ) -> BrowserTooltipPlacement {
        guard placement == .belowLeading else { return placement }
        let trailing = sourceFrame.minX + sourceFrame.width * anchorXFraction + tooltipSize.width
        let flippedLeading = sourceFrame.minX + sourceFrame.width * (1 - anchorXFraction) - tooltipSize.width
        return trailing > containerSize.width - viewportPadding && flippedLeading >= viewportPadding
            ? .belowTrailing
            : .belowLeading
    }

    // MARK: Private

    private static func proposedTopLeft(
        sourceFrame: CGRect,
        tooltipSize: CGSize,
        placement: BrowserTooltipPlacement,
        verticalGap: CGFloat,
        anchorXFraction: CGFloat,
        anchorYFraction: CGFloat,
    ) -> CGPoint {
        switch placement {
        case .belowLeading:
            CGPoint(
                x: sourceFrame.minX + sourceFrame.width * anchorXFraction,
                y: sourceFrame.minY + sourceFrame.height * anchorYFraction,
            )
        case .belowTrailing:
            CGPoint(
                x: sourceFrame.minX + sourceFrame.width * (1 - anchorXFraction) - tooltipSize.width,
                y: sourceFrame.minY + sourceFrame.height * anchorYFraction,
            )
        case .aboveCapsule:
            CGPoint(
                x: sourceFrame.midX - tooltipSize.width / 2,
                y: sourceFrame.minY - verticalGap - tooltipSize.height,
            )
        case .trailingCapsule:
            CGPoint(
                x: sourceFrame.maxX + verticalGap,
                y: sourceFrame.midY - tooltipSize.height / 2,
            )
        }
    }

    private static func clamped(_ value: CGFloat, minimum: CGFloat, maximum: CGFloat) -> CGFloat {
        min(max(value, minimum), maximum)
    }
}

// MARK: - BrowserTooltipOverlayViewport

struct BrowserTooltipOverlayViewport: Equatable {
    let size: CGSize
    let sourceFrameOffset: CGPoint
}

// MARK: - BrowserTooltipOverlayViewportResolver

enum BrowserTooltipOverlayViewportResolver {
    static func viewport(
        windowSize: CGSize,
        windowScreenFrame: CGRect?,
        screenVisibleFrame: CGRect?,
        isWindowFullscreen: Bool,
    ) -> BrowserTooltipOverlayViewport {
        guard !isWindowFullscreen,
              let windowScreenFrame,
              let screenVisibleFrame,
              !screenVisibleFrame.isEmpty
        else {
            return BrowserTooltipOverlayViewport(size: windowSize, sourceFrameOffset: .zero)
        }

        return BrowserTooltipOverlayViewport(
            size: screenVisibleFrame.size,
            sourceFrameOffset: CGPoint(
                x: windowScreenFrame.minX - screenVisibleFrame.minX,
                y: screenVisibleFrame.maxY - windowScreenFrame.maxY,
            ),
        )
    }
}

// MARK: - BrowserTooltipMeasuredSizeResolver

enum BrowserTooltipMeasuredSizeResolver {
    static func resolvedSize(
        idealSize: CGSize,
        constrainedSize: CGSize,
        maximumWidth: CGFloat,
    ) -> CGSize {
        guard maximumWidth > 0 else {
            return .zero
        }

        guard idealSize.width > maximumWidth else {
            return idealSize
        }

        return CGSize(
            width: min(constrainedSize.width, maximumWidth),
            height: constrainedSize.height,
        )
    }
}

// MARK: - BrowserTooltipCoordinator

@MainActor final class BrowserTooltipCoordinator: ObservableObject {
    /// What the tooltip belongs to: a button's shows sooner, and after a row's tooltip
    /// the next rows stay quiet until the pointer has been away from rows for a moment.
    enum Target { case button, row }

    // MARK: Internal

    @Published private(set) var activeTooltipID: UUID?

    // MARK: Private

    private let activationDelayNanoseconds: UInt64
    private let rowActivationDelayNanoseconds: UInt64
    private let cooldownDelayNanoseconds: UInt64

    private var hoveredTooltipID: UUID?
    private var hasShownRowTooltip = false
    private var activationTask: Task<Void, Never>?
    private var cooldownTask: Task<Void, Never>?

    init(
        activationDelayNanoseconds: UInt64 = 430_000_000,
        rowActivationDelayNanoseconds: UInt64 = 1_480_000_000,
        cooldownDelayNanoseconds: UInt64 = 300_000_000,
    ) {
        self.activationDelayNanoseconds = activationDelayNanoseconds
        self.rowActivationDelayNanoseconds = rowActivationDelayNanoseconds
        self.cooldownDelayNanoseconds = cooldownDelayNanoseconds
    }

    deinit {
        activationTask?.cancel()
        cooldownTask?.cancel()
    }

    func setHovering(_ isHovering: Bool, for tooltipID: UUID, target: Target = .button) {
        if isHovering {
            beginHover(for: tooltipID, target: target)
        } else {
            endHover(for: tooltipID)
        }
    }

    private func beginHover(for tooltipID: UUID, target: Target) {
        hoveredTooltipID = tooltipID
        if target == .button {
            cooldownTask?.cancel()
            cooldownTask = nil
        }

        guard activeTooltipID != tooltipID else {
            return
        }

        activationTask?.cancel()
        activationTask = nil
        guard target == .button || !hasShownRowTooltip else {
            cooldownTask?.cancel()
            cooldownTask = nil
            return
        }
        let delay = target == .row ? rowActivationDelayNanoseconds : activationDelayNanoseconds
        activationTask = Task { [weak self] in
            guard let self else {
                return
            }

            do {
                try await Task.sleep(nanoseconds: delay)
            } catch {
                return
            }

            guard hoveredTooltipID == tooltipID else {
                return
            }
            activeTooltipID = tooltipID
            hasShownRowTooltip = hasShownRowTooltip || target == .row
        }
    }

    private func endHover(for tooltipID: UUID) {
        guard hoveredTooltipID == tooltipID else { return }
        hoveredTooltipID = nil

        activationTask?.cancel()
        activationTask = nil
        activeTooltipID = nil

        cooldownTask?.cancel()
        cooldownTask = Task { [weak self] in
            guard let self else {
                return
            }

            do {
                try await Task.sleep(nanoseconds: cooldownDelayNanoseconds)
            } catch {
                return
            }

            hasShownRowTooltip = false
        }
    }
}
