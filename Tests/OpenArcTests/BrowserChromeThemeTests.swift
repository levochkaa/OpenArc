// BrowserChromeThemeTests.swift

import AppKit
import Testing

/// The active theme is global, and other suites read the layout in parallel, so these read snapshots only.
struct BrowserChromeThemeTests {
    @Test func snapshotCarriesWhatTheThemeSets() throws {
        let theme = try coreChromeThemeParse(name: "test", json: """
        {"dark": {"primaryText": "#ff0000"}, "light": {"primaryText": "#00ff00"},
         "metrics": {"rowHeight": 44, "rowRadius": 3}, "type": {"rowSize": 16, "scale": 1.25, "family": "Menlo"},
         "layout": {"hide": ["profile"]}, "icons": {"plus": "plus.circle"}}
        """)
        let snapshot = BrowserChromeTheme.Snapshot(theme)
        #expect(snapshot.name == "test")
        #expect(snapshot.rowHeight == 44)
        #expect(snapshot.rowRadius == 3)
        #expect(snapshot.rowFontSize == 16)
        #expect(snapshot.fontScale == 1.25)
        #expect(snapshot.fontFamily == "Menlo")
        #expect(snapshot.hiddenParts == ["profile"])
        #expect(snapshot.icons == ["plus": "plus.circle"])
        #expect(snapshot.darkColors["primaryText"]?.redComponent == 1)
        #expect(snapshot.lightColors["primaryText"]?.greenComponent == 1)
        #expect(BrowserChromeTheme.Snapshot().rowHeight == nil)
    }
}
