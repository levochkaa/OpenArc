// compose.swift

import AppKit

@main enum Compose {
    struct Shot: Decodable {
        let file: String
        let title: String
        let detail: String
    }

    static func main() throws {
        let args = CommandLine.arguments
        let catalog = try JSONDecoder().decode(
            [String: [String: [Shot]]].self, from: Data(contentsOf: URL(fileURLWithPath: args[1])),
        )
        let raw = URL(fileURLWithPath: args[2])
        let output = URL(fileURLWithPath: args[3])
        for locale in args.dropFirst(4) {
            guard let sets = catalog[locale] else { throw CocoaError(.fileNoSuchFile) }
            let directory = output.appendingPathComponent(locale)
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            for (device, shots) in sets {
                for (index, shot) in shots.enumerated() {
                    // The Microsoft Store takes PNG only.
                    let type = device == "windows" ? "png" : "jpg"
                    let name = "\(device)-0\(index + 1)-\(shot.file).\(type)"
                    let source = raw.appendingPathComponent("\(locale)/\(device)/\(shot.file).png")
                    let common = raw.appendingPathComponent("\(device)/\(shot.file).png")
                    let shared = ["spaces-travel", "spaces", "switcher", "lisbon", "map", "dark-reader-page"]
                    let url = shared.contains(shot.file) && !FileManager.default.fileExists(atPath: source.path)
                        ? common
                        : source
                    try autoreleasepool {
                        try render(
                            shot,
                            device: device,
                            blue: index.isMultiple(of: 2),
                            source: url,
                            destination: directory.appendingPathComponent(name),
                        )
                    }
                }
            }
        }
    }

    static func color(_ rgb: Int) -> NSColor {
        NSColor(
            srgbRed: CGFloat(rgb >> 16) / 255,
            green: CGFloat((rgb >> 8) & 255) / 255,
            blue: CGFloat(rgb & 255) / 255,
            alpha: 1,
        )
    }

    static func widestWord(in string: NSAttributedString) -> CGFloat {
        let text = string.string
        var widest: CGFloat = 0
        text.enumerateSubstrings(in: text.startIndex..., options: [.byWords, .substringNotRequired]) { _, range, _, _ in
            widest = max(widest, string.attributedSubstring(from: NSRange(range, in: text)).size().width)
        }
        return widest
    }

    static func label(_ text: String, rect: CGRect, size: CGFloat, bold: Bool, color: NSColor) throws {
        let style = NSMutableParagraphStyle()
        style.alignment = .center
        style.lineBreakMode = .byWordWrapping
        style.lineBreakStrategy = .pushOut
        let flags: NSString.DrawingOptions = [.usesLineFragmentOrigin, .usesFontLeading]
        for pointSize in stride(from: size, through: 26, by: -2) {
            let font = NSFont.systemFont(ofSize: pointSize, weight: bold ? .heavy : .medium)
            let face = bold
                ? font.fontDescriptor.withDesign(.rounded).flatMap { NSFont(descriptor: $0, size: pointSize) }
                : nil
            let string = NSAttributedString(string: text, attributes: [
                .paragraphStyle: style, .font: face ?? font, .foregroundColor: color,
            ])
            let bounds = string.boundingRect(
                with: CGSize(width: rect.width, height: .greatestFiniteMagnitude),
                options: flags,
            )
            guard bounds.height <= rect.height, bounds.width <= rect.width + 1 else { continue }
            // A word wider than the line would be cut in two.
            guard widestWord(in: string) <= rect.width else { continue }
            let y = rect.midY - ceil(bounds.height) / 2
            string.draw(
                with: CGRect(x: rect.minX, y: y, width: rect.width, height: ceil(bounds.height) + 2),
                options: flags,
            )
            return
        }
        throw NSError(domain: "Caption does not fit: \(text)", code: 1)
    }

    static func render(_ shot: Shot, device: String, blue: Bool, source: URL, destination: URL) throws {
        let phone = device == "iphone"
        let pad = device == "ipad"
        let desktop = device == "windows"
        let width: CGFloat = phone ? 1320 : pad ? 2752 : desktop ? 2880 : 2853
        let height: CGFloat = phone ? 2868 : pad ? 2064 : desktop ? 1620 : 2007
        let canvas = CGRect(x: 0, y: 0, width: width, height: height)
        guard let buffer = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: Int(width),
            pixelsHigh: Int(height),
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: 0,
            bitsPerPixel: 0,
        ),
              let context = NSGraphicsContext(bitmapImageRep: buffer) else { throw CocoaError(.fileWriteUnknown) }
        NSGraphicsContext.saveGraphicsState()
        defer { NSGraphicsContext.restoreGraphicsState() }
        NSGraphicsContext.current = context
        let ink = color(blue ? 0xFFFADD : 0x3139FB)
        color(blue ? 0x3139FB : 0xFFFCEC).setFill()
        canvas.fill()
        let arch = NSBezierPath()
        let y = height - (phone ? 135 : desktop ? 62 : 98)
        arch.move(to: CGPoint(x: width / 2 - 46, y: y - 68))
        arch.line(to: CGPoint(x: width / 2 - 10, y: y + 2))
        arch.curve(
            to: CGPoint(x: width / 2 + 10, y: y + 2),
            controlPoint1: CGPoint(x: width / 2 - 4, y: y + 14),
            controlPoint2: CGPoint(x: width / 2 + 4, y: y + 14),
        )
        arch.line(to: CGPoint(x: width / 2 + 46, y: y - 68))
        arch.lineWidth = 22
        arch.lineCapStyle = .round
        ink.setStroke()
        arch.stroke()
        let title = phone
            ? CGRect(x: 96, y: height - 548, width: width - 192, height: 309)
            : desktop
                ? CGRect(x: 150, y: height - 262, width: width - 300, height: 120)
                : CGRect(x: 150, y: height - 361, width: width - 300, height: 166)
        let detail = phone
            ? CGRect(x: 106, y: height - 700, width: width - 212, height: 139)
            : desktop
                ? CGRect(x: 150, y: height - 336, width: width - 300, height: 70)
                : CGRect(x: 150, y: height - 476, width: width - 300, height: 105)
        try label(shot.title, rect: title, size: phone ? 122 : desktop ? 96 : 124, bold: true, color: ink)
        try label(
            shot.detail,
            rect: detail,
            size: phone ? 53 : desktop ? 46 : 57,
            bold: false,
            color: blue
                ? ink
                : color(0x5B5B6B),
        )
        let screenHeight = height - (phone ? 855 : desktop ? 418 : 650)
        guard let image = BrowserImageThumbnailer.image(contentsOf: source, maximumPixelSize: max(width, height)),
              let screen = image.cgImage(forProposedRect: nil, context: nil, hints: nil)
        else {
            throw NSError(domain: source.path, code: 2)
        }
        let ratio = CGFloat(screen.width) / CGFloat(screen.height)
        guard desktop || abs(ratio - width / height) < 0.002 else { throw NSError(domain: source.path, code: 3) }
        let frame = CGRect(
            x: (width - ratio * screenHeight) / 2,
            y: desktop ? 54 : 84,
            width: screenHeight * ratio,
            height: screenHeight,
        )
        let radius: CGFloat = phone ? 119 : pad ? 50 : desktop ? 14 : 74
        let bezel: CGFloat = phone ? 23 : desktop ? 0 : 35
        func outline(_ extra: CGFloat) -> NSBezierPath {
            NSBezierPath(
                roundedRect: frame.insetBy(dx: -extra, dy: -extra),
                xRadius: radius + extra,
                yRadius: radius + extra,
            )
        }
        context.cgContext.saveGState()
        context.cgContext.setShadow(
            offset: CGSize(width: 0, height: -13),
            blur: 47,
            color: color(0x0B0B34).withAlphaComponent(0.4).cgColor,
        )
        color(0x40404D).setFill()
        outline(desktop ? 0 : bezel + 4).fill()
        context.cgContext.restoreGState()
        color(0x09090B).setFill()
        outline(bezel).fill()
        outline(0).addClip()
        context.cgContext.interpolationQuality = .high
        context.cgContext.draw(screen, in: frame)
        if phone {
            NSColor.black.setFill()
            NSBezierPath(
                roundedRect: CGRect(x: width / 2 - 131, y: frame.maxY - 103, width: 262, height: 78),
                xRadius: 39,
                yRadius: 39,
            ).fill()
        }
        context.flushGraphics()
        guard let data = desktop
            ? buffer.representation(using: .png, properties: [:])
            : buffer.representation(using: .jpeg, properties: [.compressionFactor: 0.94])
        else {
            throw CocoaError(.fileWriteUnknown)
        }
        try data.write(to: destination, options: .atomic)
    }
}
