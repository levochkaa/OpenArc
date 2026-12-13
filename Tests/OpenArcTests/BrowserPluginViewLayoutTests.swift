// BrowserPluginViewLayoutTests.swift

import AppKit
import Testing

@MainActor struct BrowserPluginViewLayoutTests {
    @Test func longItemLabelsKeepTheirFullValuesWhenCompressed() {
        for (text, size) in [
            ("A Long Article Title That Does Not Fit", CGFloat(13)),
            ("https://docs.example.test/articles/one", CGFloat(11)),
        ] {
            let field = BrowserPluginViewPanel.itemLabel(text, size: size)
            field.setFrameSize(NSSize(width: 110, height: field.intrinsicContentSize.height))
            #expect(field.frame.width < field.intrinsicContentSize.width)
            #expect(field.maximumNumberOfLines == 1)
            #expect(field.lineBreakMode == .byTruncatingTail)
            #expect(field.stringValue == text)
        }
    }
}
