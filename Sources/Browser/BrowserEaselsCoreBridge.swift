// BrowserEaselsCoreBridge.swift

import Foundation

// Easel documents and their stored format live in the Rust core (`easels`, docs/rust-core.md). The app keeps
// its own types for the canvas; these conversions carry them across.

extension CGRect {
    init(_ core: CoreEaselRect) {
        self.init(x: core.x, y: core.y, width: core.width, height: core.height)
    }

    var easelCore: CoreEaselRect {
        .init(x: origin.x, y: origin.y, width: size.width, height: size.height)
    }
}

extension CGPoint {
    init(_ core: CoreEaselPoint) {
        self.init(x: core.x, y: core.y)
    }

    var easelCore: CoreEaselPoint { .init(x: x, y: y) }
}

extension BrowserEaselColor {
    init(_ core: CoreEaselColor) {
        self =
            switch core {
            case .black: .black
            case .yellow: .yellow
            case .pink: .pink
            case .red: .red
            case .lightGreen: .lightGreen
            case .darkGreen: .darkGreen
            case .white: .white
            case .gray: .gray
            case .purple: .purple
            case .lightBlue: .lightBlue
            case .darkBlue: .darkBlue
            }
    }

    var core: CoreEaselColor {
        switch self {
        case .black: .black
        case .yellow: .yellow
        case .pink: .pink
        case .red: .red
        case .lightGreen: .lightGreen
        case .darkGreen: .darkGreen
        case .white: .white
        case .gray: .gray
        case .purple: .purple
        case .lightBlue: .lightBlue
        case .darkBlue: .darkBlue
        }
    }
}

extension BrowserEaselTextStyle {
    init(_ core: CoreEaselTextStyle) {
        self =
            switch core {
            case .ultra: .ultra
            case .h0: .h0
            case .h1: .h1
            case .h2: .h2
            case .body: .body
            }
    }

    var core: CoreEaselTextStyle {
        switch self {
        case .ultra: .ultra
        case .h0: .h0
        case .h1: .h1
        case .h2: .h2
        case .body: .body
        }
    }
}

extension BrowserEaselFont {
    init(_ core: CoreEaselFont) {
        self =
            switch core {
            case .clean: .clean
            case .hip: .hip
            case .fancy: .fancy
            case .mono: .mono
            }
    }

    var core: CoreEaselFont {
        switch self {
        case .clean: .clean
        case .hip: .hip
        case .fancy: .fancy
        case .mono: .mono
        }
    }
}

extension BrowserEaselShapeKind {
    init(_ core: CoreEaselShapeKind) {
        self =
            switch core {
            case .rectangle: .rectangle
            case .circle: .circle
            case .arrow: .arrow
            case .freehand: .freehand
            }
    }

    var core: CoreEaselShapeKind {
        switch self {
        case .rectangle: .rectangle
        case .circle: .circle
        case .arrow: .arrow
        case .freehand: .freehand
        }
    }
}

extension BrowserEaselPalette {
    var core: CoreEaselPalette {
        self == .chill ? .chill : .vibrant
    }
}

extension BrowserEaselHandle {
    var core: CoreEaselHandle {
        switch self {
        case .topLeft: .topLeft
        case .topRight: .topRight
        case .bottomLeft: .bottomLeft
        case .bottomRight: .bottomRight
        case .arrowStart: .arrowStart
        case .arrowEnd: .arrowEnd
        }
    }
}

extension BrowserEaselShape {
    init(_ core: CoreEaselShape) {
        self.init(
            kind: .init(core.kind), color: .init(core.color), points: core.points.map(CGPoint.init),
            arrowStart: CGPoint(core.arrowStart), arrowEnd: CGPoint(core.arrowEnd),
        )
    }

    var core: CoreEaselShape {
        .init(
            kind: kind.core, color: color.core, points: points.map(\.easelCore),
            arrowStart: arrowStart.easelCore, arrowEnd: arrowEnd.easelCore,
        )
    }
}

extension BrowserEaselContent {
    init(_ core: CoreEaselContent) {
        self =
            switch core {
            case .text(let text):
                .text(BrowserEaselText(
                    string: text.string, style: .init(text.style), font: .init(text.font), isTitle: text.isTitle,
                    formats: text.formats.isEmpty
                        ? nil
                        : text.formats.map {
                            BrowserEaselTextFormat(
                                location: Int($0.location), length: Int($0.length), bold: $0.bold, italic: $0.italic,
                                underline: $0.underline, strikethrough: $0.strikethrough, link: $0.link,
                            )
                        },
                ))
            case .shape(let shape):
                .shape(BrowserEaselShape(shape))
            case .image(let image):
                .image(BrowserEaselImage(fileName: image.fileName, altText: image.altText))
            case .capture(let capture):
                .capture(BrowserEaselCapture(
                    fileName: capture.fileName, urlString: capture.urlString, title: capture.title,
                    region: CGRect(capture.region), isLive: capture.isLive,
                    capturedAt: Date(timeIntervalSinceReferenceDate: capture.capturedAt),
                ))
            case .link(let link):
                .link(BrowserEaselLink(
                    urlString: link.urlString, title: link.title, summary: link.summary, fileName: link.fileName,
                    videoURLString: link.videoUrlString, isLive: link.isLive,
                ))
            }
    }

    var core: CoreEaselContent {
        switch self {
        case .text(let text):
            .text(text: .init(
                string: text.string, style: text.style.core, font: text.font.core, isTitle: text.isTitle,
                formats: (text.formats ?? []).map {
                    CoreEaselTextFormat(
                        location: UInt32(clamping: $0.location), length: UInt32(clamping: $0.length), bold: $0.bold,
                        italic: $0.italic, underline: $0.underline, strikethrough: $0.strikethrough, link: $0.link,
                    )
                },
            ))
        case .shape(let shape):
            .shape(shape: shape.core)
        case .image(let image):
            .image(image: .init(fileName: image.fileName, altText: image.altText))
        case .capture(let capture):
            .capture(capture: .init(
                fileName: capture.fileName, urlString: capture.urlString, title: capture.title,
                region: capture.region.easelCore, isLive: capture.isLive,
                capturedAt: capture.capturedAt.timeIntervalSinceReferenceDate,
            ))
        case .link(let link):
            .link(link: .init(
                urlString: link.urlString, title: link.title, summary: link.summary, fileName: link.fileName,
                videoUrlString: link.videoURLString, isLive: link.isLive,
            ))
        }
    }
}

extension BrowserEaselDocument {
    init(_ core: CoreEaselDocument) {
        self.init(
            id: core.id,
            palette: core.palette == .chill ? .chill : .vibrant,
            usesAlignmentGuides: core.usesAlignmentGuides,
            createdAt: Date(timeIntervalSinceReferenceDate: core.createdAt),
            modifiedAt: Date(timeIntervalSinceReferenceDate: core.modifiedAt),
            objects: core.objects.map {
                BrowserEaselObject(id: $0.id, frame: CGRect($0.frame), content: BrowserEaselContent($0.content))
            },
        )
    }

    var core: CoreEaselDocument {
        .init(
            id: id, palette: palette.core, usesAlignmentGuides: usesAlignmentGuides,
            createdAt: createdAt.timeIntervalSinceReferenceDate, modifiedAt: modifiedAt.timeIntervalSinceReferenceDate,
            objects: objects.map { CoreEaselObject(id: $0.id, frame: $0.frame.easelCore, content: $0.content.core) },
        )
    }
}
