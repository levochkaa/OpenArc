// BrowserLibrarySectionIcon.swift

import AppKit

// MARK: - BrowserLibrarySectionIcon

/// The Library's section icons, drawn as parts on a 128-unit square: outlines in the
/// section's text color over fills that show only while the section is chosen. A section
/// that becomes the shown one plays its icon's motion: each part dips, leaps and settles
/// on its own keyframes.
enum BrowserLibrarySectionIcon {
    // MARK: Colors

    struct Colors {
        /// Outlines and solid marks.
        let outline: CGColor
        /// What fills the outlines while the section is chosen.
        let fill: CGColor
    }

    /// The drawing's square in points, inside a canvas with room for parts that leave it.
    static let drawingSize: CGFloat = 28
    static let canvas = NSSize(width: 40, height: 40)

    /// The motion runs from its first frame to its last at this many frames a second,
    /// and is drawn at this many pictures a second.
    static let framesPerSecond: CGFloat = 102
    static let picturesPerSecond: CGFloat = 120

    // MARK: Private

    private static let units: CGFloat = 128
    /// Space a part that stands in front leaves around itself in what it covers.
    private static let gap: CGFloat = 6
    private static let stroke: CGFloat = 7.7

    static func duration(for section: BrowserLibrarySection) -> CFTimeInterval {
        let icon = icon(for: section)
        return CFTimeInterval((icon.lastFrame - icon.firstFrame) / framesPerSecond)
    }

    /// The icon at rest.
    static func image(
        for section: BrowserLibrarySection,
        selected: Bool,
        colors: Colors,
        scale: CGFloat,
    ) -> CGImage? {
        let icon = icon(for: section)
        return draw(icon, frame: icon.lastFrame, selected: selected, colors: colors, scale: scale)
    }

    /// The pictures of the icon's motion, evenly spaced over `duration(for:)`; the last one
    /// is the icon at rest.
    static func motion(
        for section: BrowserLibrarySection,
        selected: Bool,
        colors: Colors,
        scale: CGFloat,
    ) -> [CGImage] {
        let icon = icon(for: section)
        let count = max(Int((CGFloat(duration(for: section)) * picturesPerSecond).rounded()), 1)
        return (0...count).compactMap { index in
            let frame = icon.firstFrame + (icon.lastFrame - icon.firstFrame) * CGFloat(index) / CGFloat(count)
            return draw(icon, frame: frame, selected: selected, colors: colors, scale: scale)
        }
    }

    private static func icon(for section: BrowserLibrarySection) -> Icon {
        switch section {
        case .media: media
        case .downloads: downloads
        case .easels: easels
        case .spaces: spaces
        case .boosts: boosts
        case .archive: archive
        case .mobile: mobile(mobileMotion)
        }
    }

    private static func draw(_ icon: Icon, frame: CGFloat, selected: Bool, colors: Colors, scale: CGFloat) -> CGImage? {
        let pixels = CGSize(width: canvas.width * scale, height: canvas.height * scale)
        guard let context = CGContext(
            data: nil,
            width: Int(pixels.width),
            height: Int(pixels.height),
            bitsPerComponent: 8,
            bytesPerRow: 0,
            space: CGColorSpace(name: CGColorSpace.sRGB)!,
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue,
        ) else { return nil }
        // Units count from the top left, as the drawing does.
        context.translateBy(x: 0, y: pixels.height)
        context.scaleBy(x: scale, y: -scale)
        let inset = (canvas.width - drawingSize) / 2
        context.translateBy(x: inset, y: (canvas.height - drawingSize) / 2)
        context.scaleBy(x: drawingSize / units, y: drawingSize / units)
        context.setLineCap(.round)
        context.setLineJoin(.round)
        var transforms = [CGAffineTransform]()
        for part in icon.parts {
            let local = part.transform(at: frame)
            let transform = part.parent.map { local.concatenating(transforms[$0]) } ?? local
            transforms.append(transform)
            let opacity = part.opacity.value(at: frame)
            guard opacity > 0.001 else { continue }
            let marks = part.marks(frame)
            context.saveGState()
            context.concatenate(transform)
            if part.standsInFront {
                // What lies under the part and a little around it is cleared first.
                context.setBlendMode(.clear)
                for mark in marks {
                    let outline = mark.path.copy(
                        strokingWithWidth: (mark.width ?? 0) + gap * 2,
                        lineCap: .round,
                        lineJoin: .round,
                        miterLimit: 10,
                    )
                    context.addPath(outline)
                    context.fillPath()
                    context.addPath(mark.path)
                    context.fillPath()
                }
                context.setBlendMode(.normal)
            }
            context.setAlpha(opacity)
            context.beginTransparencyLayer(auxiliaryInfo: nil)
            for mark in marks where mark.ink == .fill && selected {
                context.setFillColor(colors.fill)
                context.addPath(mark.path)
                context.fillPath()
            }
            for mark in marks where mark.ink == .outline {
                context.addPath(mark.path)
                if let width = mark.width {
                    context.setStrokeColor(colors.outline)
                    context.setLineWidth(width)
                    context.strokePath()
                } else {
                    context.setFillColor(colors.outline)
                    context.fillPath(using: mark.evenOdd ? .evenOdd : .winding)
                }
            }
            context.endTransparencyLayer()
            context.restoreGState()
        }
        return context.makeImage()
    }
}

// MARK: - Drawing parts

private extension BrowserLibrarySectionIcon {
    struct Icon {
        let parts: [Part]
        var firstFrame: CGFloat = 1
        var lastFrame: CGFloat = 35
    }

    enum Ink {
        case outline
        case fill
    }

    struct Mark {
        let path: CGPath
        var ink = Ink.outline
        /// Stroked this wide; filled when nil.
        var width: CGFloat?
        var evenOdd = false
    }

    struct Part {
        /// The part it moves with, earlier in the list.
        var parent: Int?
        var anchor: CGPoint
        var x: Track
        var y: Track
        var rotation = Track(0)
        var scale = Track(1)
        var scaleX = Track(1)
        var opacity = Track(1)
        /// Clears what it covers, so a part behind it shows only around it.
        var standsInFront = false
        var marks: (CGFloat) -> [Mark]

        func transform(at frame: CGFloat) -> CGAffineTransform {
            let scale = scale.value(at: frame)
            return CGAffineTransform(translationX: -anchor.x, y: -anchor.y)
                .concatenating(CGAffineTransform(scaleX: scale * scaleX.value(at: frame), y: scale))
                .concatenating(CGAffineTransform(rotationAngle: rotation.value(at: frame) * .pi / 180))
                .concatenating(CGAffineTransform(translationX: x.value(at: frame), y: y.value(at: frame)))
        }
    }

    /// A value over the motion's frames. Each key eases into the next along a cubic curve
    /// through (0, 0), its two handles and (1, 1); before the first key and after the last
    /// the value holds.
    struct Track {
        struct Key {
            let frame: CGFloat
            let value: CGFloat
            /// The curve's handles toward the next key.
            var handles: (CGFloat, CGFloat, CGFloat, CGFloat) = (0.33, 0, 0.67, 1)
        }

        let keys: [Key]

        init(_ value: CGFloat) {
            self.keys = [Key(frame: 0, value: value)]
        }

        init(_ keys: [Key]) {
            self.keys = keys
        }

        private static func ease(_ x: CGFloat, _ x1: CGFloat, _ y1: CGFloat, _ x2: CGFloat, _ y2: CGFloat) -> CGFloat {
            func bezier(_ t: CGFloat, _ a: CGFloat, _ b: CGFloat) -> CGFloat {
                let u = 1 - t
                return 3 * u * u * t * a + 3 * u * t * t * b + t * t * t
            }
            // The curve's time for `x`, by bisection: x grows with t for handles inside 0...1.
            var low: CGFloat = 0
            var high: CGFloat = 1
            for _ in 0..<32 {
                let middle = (low + high) / 2
                if bezier(middle, x1, x2) < x { low = middle } else { high = middle }
            }
            return bezier((low + high) / 2, y1, y2)
        }

        func value(at frame: CGFloat) -> CGFloat {
            guard let first = keys.first, let last = keys.last else { return 0 }
            if frame <= first.frame { return first.value }
            if frame >= last.frame { return last.value }
            let index = keys.lastIndex { $0.frame <= frame } ?? 0
            let from = keys[index]
            let to = keys[index + 1]
            let progress = (frame - from.frame) / (to.frame - from.frame)
            let (x1, y1, x2, y2) = from.handles
            return from.value + (to.value - from.value) * Self.ease(progress, x1, y1, x2, y2)
        }
    }

    static func key(_ frame: CGFloat, _ value: CGFloat, _ handles: [CGFloat] = [0.33, 0, 0.67, 1]) -> Track.Key {
        Track.Key(frame: frame, value: value, handles: (handles[0], handles[1], handles[2], handles[3]))
    }

    static func roundedRect(_ rect: CGRect, _ radius: CGFloat) -> CGPath {
        CGPath(roundedRect: rect, cornerWidth: radius, cornerHeight: radius, transform: nil)
    }

    /// A rounded rectangle's outline: its stroke runs half a stroke inside `rect`.
    static func frame(_ rect: CGRect, _ radius: CGFloat) -> Mark {
        Mark(path: roundedRect(rect.insetBy(dx: stroke / 2, dy: stroke / 2), radius - stroke / 2), width: stroke)
    }

    static func fill(_ rect: CGRect, _ radius: CGFloat) -> Mark {
        Mark(path: roundedRect(rect, radius), ink: .fill)
    }

    /// A four-pointed star with curved sides.
    static func sparkle(size: CGFloat) -> CGPath {
        let path = CGMutablePath()
        let center = CGPoint(x: size / 2, y: size / 2)
        let radius = size / 2
        let pinch = radius * 0.22
        path.move(to: CGPoint(x: center.x, y: center.y - radius))
        for index in 1...4 {
            let angle = CGFloat(index) * .pi / 2 - .pi / 2
            let tip = CGPoint(x: center.x + cos(angle) * radius, y: center.y + sin(angle) * radius)
            let middle = angle - .pi / 4
            let control = CGPoint(x: center.x + cos(middle) * pinch, y: center.y + sin(middle) * pinch)
            path.addQuadCurve(to: tip, control: control)
        }
        path.closeSubpath()
        return path
    }
}

// MARK: - Icons

private extension BrowserLibrarySectionIcon {
    /// A ring that dips and leaps, with an arrow that is pressed short and springs back.
    static var downloads: Icon {
        Icon(parts: [
            Part(
                anchor: CGPoint(x: 47.8, y: 47.8),
                x: Track(63.8),
                y: Track([
                    key(1, 63.81, [0.333, 0, 0.713, 2.314]),
                    key(11, 66.31, [0.227, 0.149, 0.359, 0.965]),
                    key(19, 52.35, [0.481, -0.04, 0.833, 0.893]),
                    key(30, 64.66, [0.167, -0.703, 0.833, 0.833]),
                    key(35, 63.81),
                ]),
            ) { _ in
                let circle = CGRect(x: 0, y: 0, width: 95.6, height: 95.6)
                return [
                    Mark(path: CGPath(ellipseIn: circle.insetBy(dx: 6, dy: 6), transform: nil), ink: .fill),
                    Mark(path: CGPath(ellipseIn: circle.insetBy(dx: 4, dy: 4), transform: nil), width: 8),
                ]
            },
            Part(
                anchor: CGPoint(x: 19.3, y: 23.65),
                x: Track(63.86),
                y: Track([
                    key(1, 63.6, [0.333, 0, 0.7, 1.28]),
                    key(11, 73.6, [0.44, 0.2, 0.44, 0.97]),
                    key(21, 52.77, [0.45, -0.03, 0.83, 0.9]),
                    key(30, 64.26, [0.17, -0.98, 0.83, 0.83]),
                    key(35, 63.6),
                ]),
            ) { frame in
                let linear: [CGFloat] = [0.17, 0.17, 0.83, 0.83]
                let top = Track([key(1, 4, linear), key(11, 16, linear), key(21, 5.9, linear), key(35, 4)])
                    .value(at: frame)
                let reach = Track([key(1, 15.3, linear), key(11, 14.1, linear), key(21, 15.3)]).value(at: frame)
                let tip = CGPoint(x: 19.3, y: 43.3)
                let path = CGMutablePath()
                path.move(to: CGPoint(x: tip.x, y: top))
                path.addLine(to: tip)
                path.move(to: CGPoint(x: tip.x - reach, y: tip.y - reach))
                path.addLine(to: tip)
                path.addLine(to: CGPoint(x: tip.x + reach, y: tip.y - reach))
                return [Mark(path: path, width: 8)]
            },
        ])
    }

    /// A picture in front of another: the back one tips and swings, the front one rocks,
    /// and the sun rises out of the front one.
    static var media: Icon {
        let photo = CGRect(x: 0, y: 0, width: 92.5, height: 72.9)
        let fill = CGRect(x: 7.7, y: 7.6, width: 77.2, height: 57.6)
        return Icon(parts: [
            Part(
                anchor: CGPoint(x: 46.27, y: 36.45),
                x: Track([
                    key(1, 54.8, [0.2, 0, 0.83, 1]),
                    key(11, 57.3, [0.3, 0, 0.7, 1]),
                    key(13, 57.3, [0.32, 0, 0.83, 1]),
                    key(35, 54.8),
                ]),
                y: Track([
                    key(1, 57.74, [0.21, 0, 0.83, 1]),
                    key(11, 65.24, [0.3, 0, 0.7, 1]),
                    key(13, 65.24, [0.34, 0, 0.79, 0.8]),
                    key(22, 47.8, [0.3, -0.73, 0.7, 1.4]),
                    key(35, 57.74),
                ]),
                rotation: Track([
                    key(1, -7),
                    key(11, 3),
                    key(22, -18.58, [0.3, 0, 0.81, 1]),
                    key(28, -3.21, [0.16, 0, 0.79, 1]),
                    key(35, -7),
                ]),
            ) { _ in [Self.fill(fill, 8), frame(photo, 16)] },
            Part(
                anchor: CGPoint(x: 46.27, y: 36.45),
                x: Track([
                    key(11, 78.83, [0.2, 0.96, 0.66, 1]),
                    key(20, 75.83, [0.43, 0, 0.64, 1]),
                    key(31, 78.83),
                ]),
                y: Track([
                    key(1, 77.74, [0.23, 0, 0.7, 1]),
                    key(11, 80.74, [0.25, 0, 0.67, 1]),
                    key(20, 62.61, [0.4, 0, 0.66, 1]),
                    key(22, 62.61, [0.28, 0, 0.72, 1]),
                    key(31, 77.74),
                ]),
                rotation: Track([
                    key(1, 0),
                    key(11, 0, [0.26, 0, 0.76, 1.43]),
                    key(20, 9.32, [0.29, 0.63, 0.38, 1]),
                    key(31, 0),
                ]),
                standsInFront: true,
            ) { _ in
                // Hills along the picture's bottom edge.
                let hills = CGMutablePath()
                hills.move(to: CGPoint(x: 4, y: 69))
                hills.addLine(to: CGPoint(x: 4, y: 60))
                hills.addQuadCurve(to: CGPoint(x: 31, y: 44), control: CGPoint(x: 27, y: 42))
                hills.addLine(to: CGPoint(x: 44, y: 55))
                hills.addQuadCurve(to: CGPoint(x: 67, y: 42), control: CGPoint(x: 63, y: 39))
                hills.addLine(to: CGPoint(x: 88.5, y: 60))
                hills.addLine(to: CGPoint(x: 88.5, y: 69))
                hills.closeSubpath()
                return [Self.fill(fill, 8), frame(photo, 16), Mark(path: hills)]
            },
            Part(
                anchor: CGPoint(x: 9.9, y: 10),
                x: Track([
                    key(13, 64.76, [0.14, 0.36, 0.61, 0.92]),
                    key(20, 61.74, [0.14, -0.06, 0.35, 1]),
                    key(35, 64.76),
                ]),
                y: Track([
                    key(1, 67.89, [0.32, 0, 0.67, 1]),
                    key(11, 73.61, [0.32, 0, 0.66, 1]),
                    key(13, 73.61, [0.09, 0.35, 0.76, 0.72]),
                    key(20, 51.97, [0.21, -0.71, 0.45, 1]),
                    key(35, 67.89),
                ]),
            ) { _ in [Mark(path: CGPath(ellipseIn: CGRect(x: 0, y: 0, width: 19.8, height: 20), transform: nil))] },
        ])
    }

    /// A board that sinks and tips, with its stroke drawn tight and let go.
    static var easels: Icon {
        Icon(parts: [
            Part(
                anchor: CGPoint(x: 46.71, y: 43.15),
                x: Track(63.98),
                y: Track([key(1, 66.23), key(11, 71.23), key(18, 60.27), key(35, 66.23)]),
                rotation: Track([key(1, 0), key(11, 6.07), key(18, -3.46), key(35, 0)]),
            ) { _ in
                let board = CGRect(x: 0, y: 0, width: 93.4, height: 86.3)
                let window = CGRect(x: 7.5, y: 21.4, width: 78.4, height: 57.4)
                let outline = CGMutablePath()
                outline.addPath(roundedRect(board, 16))
                outline.addPath(roundedRect(window, 9))
                return [Self.fill(window, 9), Mark(path: outline, evenOdd: true)]
            },
            Part(
                parent: 0,
                anchor: CGPoint(x: 22, y: 22),
                x: Track(44.73),
                y: Track(50.92),
                scale: Track([
                    key(1, 0.9, [0.37, 1.25, 0.67, 1]),
                    key(11, 0.7, [0.28, 0.27, 0.67, 1]),
                    key(18, 0.9),
                ]),
            ) { _ in
                // A scribble that doubles back on itself twice, rising to the right.
                let path = CGMutablePath()
                path.addLines(between: [
                    CGPoint(x: 26.5, y: 36.5),
                    CGPoint(x: 8.5, y: 14),
                    CGPoint(x: 33.5, y: 27),
                    CGPoint(x: 26, y: 7),
                    CGPoint(x: 34, y: 11),
                    CGPoint(x: 37.5, y: 6),
                ])
                return [Mark(path: path, width: 7.5)]
            },
        ])
    }

    /// Two cards: the front one tips back and over, the one behind swings the other way.
    static var spaces: Icon {
        let card = CGRect(x: 0, y: 0, width: 73.3, height: 93.5)
        let fill = card.insetBy(dx: 3.5, dy: 3.5)
        // The card behind is a little larger.
        let back = CGRect(x: 0, y: 0, width: 78, height: 98)
        return Icon(parts: [
            Part(
                anchor: CGPoint(x: 41.76, y: 50.08),
                x: Track([key(1, 51.59), key(13, 56.59), key(23, 51.59), key(35, 51.59)]),
                y: Track([key(1, 61.39), key(13, 71.89), key(23, 55.22), key(35, 61.39)]),
                rotation: Track([key(1, -9.5), key(13, 14), key(23, -19.83), key(35, -9.5)]),
            ) { _ in
                // Drawn tipped a little more than the part turns.
                var tilt = CGAffineTransform(translationX: 40.4, y: 48.8)
                    .rotated(by: -8 * .pi / 180)
                    .translatedBy(x: -back.midX, y: -back.midY)
                return [
                    Mark(path: roundedRect(back.insetBy(dx: 3.5, dy: 3.5), 11).copy(using: &tilt)!, ink: .fill),
                    Mark(
                        path: roundedRect(back.insetBy(dx: stroke / 2, dy: stroke / 2), 11).copy(using: &tilt)!,
                        width: stroke,
                    ),
                ]
            },
            Part(
                anchor: CGPoint(x: 36.63, y: 46.73),
                x: Track(76.91),
                y: Track([key(1, 75.98), key(11, 78.23), key(19, 55.76), key(35, 75.98)]),
                rotation: Track([key(1, 0), key(11, -5), key(19, 28.96), key(35, 0)]),
                standsInFront: true,
            ) { _ in [Self.fill(fill, 11), frame(card, 15)] },
        ])
    }

    /// A lid pressed onto its box that flies up and drops back, the box hopping after it.
    static var archive: Icon {
        let box = CGRect(x: 0, y: 0, width: 79.7, height: 60.7)
        func body() -> CGPath {
            let inset = stroke / 2
            let radius: CGFloat = 12
            let path = CGMutablePath()
            path.move(to: CGPoint(x: inset, y: 0))
            path.addLine(to: CGPoint(x: inset, y: box.maxY - inset - radius))
            path.addArc(
                tangent1End: CGPoint(x: inset, y: box.maxY - inset),
                tangent2End: CGPoint(x: inset + radius, y: box.maxY - inset),
                radius: radius,
            )
            path.addLine(to: CGPoint(x: box.maxX - inset - radius, y: box.maxY - inset))
            path.addArc(
                tangent1End: CGPoint(x: box.maxX - inset, y: box.maxY - inset),
                tangent2End: CGPoint(x: box.maxX - inset, y: box.maxY - inset - radius),
                radius: radius,
            )
            path.addLine(to: CGPoint(x: box.maxX - inset, y: 0))
            return path
        }
        let lid = CGRect(x: 0, y: 0, width: 93.7, height: 25.6)
        return Icon(parts: [
            Part(
                anchor: CGPoint(x: 46.85, y: 12.82),
                x: Track(63.98),
                y: Track([
                    key(1, 37.15, [0.21, 0, 0.56, 1]),
                    key(11, 45.44, [0.38, 0, 0.55, 1]),
                    key(22, 17.08, [0.73, 0, 0.63, 1]),
                    key(35, 37.15),
                ]),
                rotation: Track([
                    key(11, 0, [0.6, 0, 0.65, 1.27]),
                    key(22, -5.57, [0.43, 0.14, 0.38, 1]),
                    key(29, 3, [0.41, 0, 0.49, 1]),
                    key(35, 0),
                ]),
            ) { _ in [Self.fill(CGRect(x: 7.55, y: 5.83, width: 78.6, height: 11.6), 4), frame(lid, 8)] },
            Part(
                anchor: CGPoint(x: 39.87, y: 30.33),
                x: Track(63.98),
                y: Track([
                    key(11, 79.05, [0.15, 0.41, 0.34, 1]),
                    key(21, 63.25, [0.33, 0, 0.62, 0.55]),
                    key(27, 79.05),
                ]),
            ) { _ in
                [
                    Mark(path: roundedRect(CGRect(x: 7.55, y: 0, width: 64.6, height: 54.3), 6), ink: .fill),
                    Mark(path: body(), width: stroke),
                ]
            },
            // The box's back rim, seen while the lid is up.
            Part(
                parent: 1,
                anchor: CGPoint(x: 39.87, y: 30.33),
                x: Track(39.87),
                y: Track(24.7),
                rotation: Track(180),
                opacity: Track([
                    key(14, 0.07, [0.17, 0.17, 0.83, 0.83]),
                    key(17, 1, [0.17, 0.17, 0.83, 0.83]),
                    key(33, 1, [0.17, 0.17, 0.83, 0.83]),
                    key(35, 0),
                ]),
            ) { _ in [Mark(path: body(), width: stroke)] },
            Part(
                anchor: .zero,
                x: Track(64),
                y: Track([
                    key(1, 65, [0.38, 0, 0.44, 1]),
                    key(11, 74.04, [0.43, 0, 0.73, -0.57]),
                    key(16, 72.42, [0.34, 0.28, 0.7, 0.79]),
                    key(21, 61.03, [0.22, -1.27, 0.34, 1.22]),
                    key(35, 65),
                ]),
                scaleX: Track(0.9),
            ) { frame in
                // The handle bends into a smile while the lid presses down.
                let bend = Track([key(1, 0), key(11, 2.5), key(21, 0)]).value(at: frame)
                let path = CGMutablePath()
                path.move(to: CGPoint(x: -16.4, y: -0.2))
                path.addQuadCurve(to: CGPoint(x: 15.9, y: -0.2), control: CGPoint(x: -0.25, y: -0.2 + bend * 2))
                return [Mark(path: path, width: 8)]
            },
        ])
    }

    /// The ways the phone can move; one of them is shown.
    enum MobileMotion: CaseIterable {
        /// It buzzes, shaking side to side between two pairs of ripples.
        case buzz
        /// It tips onto its side and comes back upright.
        case turn
        /// It leaps while its island swells and a notice drops onto the screen.
        case island
    }

    static let mobileMotion = MobileMotion.buzz

    static func mobile(_ motion: MobileMotion) -> Icon {
        let phone = CGRect(x: 0, y: 0, width: 56, height: 92)
        let body = { (y: Track, rotation: Track) in
            Part(anchor: CGPoint(x: 28, y: 46), x: Track(64), y: y, rotation: rotation) { _ in
                [Self.fill(phone.insetBy(dx: 3.5, dy: 3.5), 12), frame(phone, 15)]
            }
        }
        let island = { (scale: Track, scaleX: Track) in
            Part(
                parent: 0,
                anchor: CGPoint(x: 8, y: 2.6),
                x: Track(28),
                y: Track(13),
                scale: scale,
                scaleX: scaleX,
            ) { _ in
                [Mark(path: roundedRect(CGRect(x: 0, y: 0, width: 16, height: 5.2), 2.6))]
            }
        }
        switch motion {
        case .buzz:
            let ripple = { (side: CGFloat) in
                Part(
                    anchor: .zero,
                    x: Track(64 + side * 42),
                    y: Track([key(1, 66), key(8, 69), key(14, 60), key(26, 62), key(35, 64)]),
                    scale: Track([key(8, 0.6), key(14, 1.1), key(28, 1)]),
                    opacity: Track([key(8, 0), key(11, 1), key(25, 1), key(32, 0)]),
                ) { _ in
                    let path = CGMutablePath()
                    for radius: CGFloat in [9, 17] {
                        let start: CGFloat = side > 0 ? -0.75 : .pi - 0.75
                        path.move(to: CGPoint(x: cos(start) * radius - side * 14, y: sin(start) * radius))
                        path.addArc(
                            center: CGPoint(x: -side * 14, y: 0),
                            radius: radius,
                            startAngle: start,
                            endAngle: start + 1.5,
                            clockwise: false,
                        )
                    }
                    return [Mark(path: path, width: 6.5)]
                }
            }
            return Icon(parts: [
                body(
                    Track([key(1, 64), key(8, 69), key(14, 58), key(24, 62), key(35, 64)]),
                    Track([
                        key(1, 0),
                        key(8, 0, [0.3, 0, 0.7, 1]),
                        key(11, -12),
                        key(14, 11),
                        key(17, -9),
                        key(20, 7),
                        key(23, -4),
                        key(26, 2),
                        key(30, 0),
                    ]),
                ),
                island(Track(1), Track(1)),
                ripple(1),
                ripple(-1),
            ])
        case .turn:
            return Icon(parts: [
                body(
                    Track([key(1, 64), key(8, 69), key(17, 60), key(31, 62), key(38, 64)]),
                    Track([
                        key(1, 0),
                        key(8, 6),
                        key(17, -100),
                        key(21, -88),
                        key(24, -90),
                        key(31, 5),
                        key(35, -2),
                        key(38, 0),
                    ]),
                ),
                island(Track(1), Track(1)),
            ], lastFrame: 38)
        case .island:
            return Icon(parts: [
                body(
                    Track([
                        key(1, 64, [0.333, 0, 0.713, 2.314]),
                        key(11, 66.5, [0.227, 0.149, 0.359, 0.965]),
                        key(19, 52.5, [0.481, -0.04, 0.833, 0.893]),
                        key(30, 64.85, [0.167, -0.703, 0.833, 0.833]),
                        key(35, 64),
                    ]),
                    Track(0),
                ),
                island(
                    Track([key(11, 1), key(19, 1.35, [0.2, 0, 0.3, 1.3]), key(27, 1.25), key(35, 1)]),
                    Track([key(1, 1), key(11, 0.8), key(19, 2.6, [0.2, 0, 0.3, 1.3]), key(27, 2.4), key(35, 1)]),
                ),
                // A notice drops from the island onto the screen and fades.
                Part(
                    parent: 0,
                    anchor: CGPoint(x: 18, y: 6),
                    x: Track(28),
                    y: Track([key(15, 16), key(21, 36, [0.2, 0, 0.3, 1.4]), key(35, 34)]),
                    opacity: Track([key(15, 0), key(19, 1), key(29, 1), key(34, 0)]),
                ) { _ in [Mark(path: roundedRect(CGRect(x: 0, y: 0, width: 36, height: 12), 5))] },
            ])
        }
    }

    /// A brush over a tilted card: the card sways, the brush swings a stroke, and the two
    /// sparkles blink out and back one after the other.
    static var boosts: Icon {
        let card = CGRect(x: 0, y: 0, width: 88, height: 88)
        // The brush along its own axis, handle end at the anchor, bristles toward +x.
        let axis = CGAffineTransform(translationX: 15, y: 70).rotated(by: -50 * .pi / 180)
        func brush() -> (solid: CGPath, head: CGPath, stroke: CGPath) {
            // A handle with a hole near its end and a band where the bristles start.
            let solid = CGMutablePath()
            solid.addPath(roundedRect(CGRect(x: -13, y: -10.5, width: 39, height: 21), 10.5), transform: axis)
            solid.addEllipse(in: CGRect(x: -7.5, y: -4, width: 8, height: 8), transform: axis)
            solid.addPath(roundedRect(CGRect(x: 23, y: -16, width: 9, height: 32), 3), transform: axis)
            // The bristles fan out to a flat end.
            let head = CGMutablePath()
            head.move(to: CGPoint(x: 32, y: -14))
            head.addLine(to: CGPoint(x: 58, y: -20))
            head.addQuadCurve(to: CGPoint(x: 64, y: -14), control: CGPoint(x: 64, y: -21))
            head.addLine(to: CGPoint(x: 64, y: 14))
            head.addQuadCurve(to: CGPoint(x: 58, y: 20), control: CGPoint(x: 64, y: 21))
            head.addLine(to: CGPoint(x: 32, y: 14))
            head.closeSubpath()
            let paint = CGMutablePath()
            paint.move(to: CGPoint(x: 43, y: -7))
            paint.addQuadCurve(to: CGPoint(x: 52, y: 7), control: CGPoint(x: 51, y: -4))
            var transform = axis
            return (solid, head.copy(using: &transform)!, paint.copy(using: &transform)!)
        }
        let shape = brush()
        let starEase: [CGFloat] = [0.29, 0, 0.83, 1.11]
        let blink: [CGFloat] = [0.17, 0.17, 0.83, 0.83]
        return Icon(parts: [
            Part(
                anchor: CGPoint(x: 44, y: 44),
                x: Track(61.89),
                y: Track([
                    key(6, 63.14, [0.35, 0, 0.69, 1]),
                    key(17, 68.14, [0.32, 0, 0.59, 1]),
                    key(29.37, 55.14, [0.4, 0, 0.54, 1]),
                    key(39.37, 63.14),
                ]),
                rotation: Track([
                    key(6, -15, [0.46, 0, 0.74, 1]),
                    key(17, -23, [0.23, 0, 0.83, 0.96]),
                    key(29, -5.4, [0.17, -0.06, 0.83, 0.83]),
                    key(39, -15),
                ]),
                scale: Track(1.1),
            ) { _ in [Self.fill(card, 22), frame(card, 22)] },
            Part(
                anchor: CGPoint(x: 15, y: 70),
                x: Track(18.25),
                y: Track([
                    key(1, 109.5, [0.6, 0.94, 0.83, 1.29]),
                    key(15, 112, [0.33, 0.05, 0.67, 1]),
                    key(22, 97.96, [0.33, 0, 0.48, 1]),
                    key(34, 109.5),
                ]),
                rotation: Track([
                    key(1, 0, [0.66, 0, 0.73, 1.17]),
                    key(14, 11.95, [0.29, 0.06, 0.69, 0.91]),
                    key(25, -16.56, [0.44, -0.27, 0.53, 1]),
                    key(39, 0),
                ]),
                scale: Track(1.1),
                standsInFront: true,
            ) { _ in
                [
                    Mark(path: shape.head, ink: .fill),
                    Mark(path: shape.head, width: 6.5),
                    Mark(path: shape.stroke, width: 6),
                    Mark(path: shape.solid, evenOdd: true),
                ]
            },
            Part(
                anchor: CGPoint(x: 12, y: 12),
                x: Track(85),
                y: Track([
                    key(9, 50.17, starEase),
                    key(17.19, 61.23, [0.17, 0.06, 0.64, 1]),
                    key(28, 33.34, [0.45, 0, 0.63, 1]),
                    key(40, 50.17),
                ]),
                scale: Track([key(15, 0.943, blink), key(19, 0, blink), key(24, 0, blink), key(28, 0.943)]),
            ) { _ in [Mark(path: sparkle(size: 24))] },
            Part(
                anchor: CGPoint(x: 8, y: 8),
                x: Track(68),
                y: Track([
                    key(12, 37.08, [0.29, 0, 0.83, 1.16]),
                    key(20.19, 44.63, [0.17, 0.07, 0.64, 1]),
                    key(31, 20.25, [0.45, 0, 0.63, 1]),
                    key(42, 37.08),
                ]),
                scale: Track([key(25, 0.943, blink), key(29, 0, blink), key(34, 0, blink), key(38, 0.943)]),
            ) { _ in [Mark(path: sparkle(size: 16))] },
        ], lastFrame: 45)
    }
}
