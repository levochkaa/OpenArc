// BrowserAdaptiveDarkModeTests.swift

import Foundation
import Testing
import WebKit

// MARK: - BrowserAdaptiveDarkModeTests

/// `OpenArcAdaptiveDarkMode.js` in a WebKit page, run in its own world as WebKit tabs run it.
@MainActor struct BrowserAdaptiveDarkModeTests {
    // MARK: Private

    /// Relative luminance and contrast, as the checks below read them.
    private static let measure = """
    const channel = (c) => { c /= 255; return c <= 0.04045 ? c / 12.92 : Math.pow((c + 0.055) / 1.055, 2.4); };
    const parse = (text) => {
      const canvas = document.createElement("canvas"); canvas.width = canvas.height = 1;
      const context = canvas.getContext("2d"); context.fillStyle = text; context.fillRect(0, 0, 1, 1);
      const d = context.getImageData(0, 0, 1, 1).data; return { r: d[0], g: d[1], b: d[2], a: d[3] / 255 };
    };
    const luminance = (text) => { const c = parse(text); return 0.2126 * channel(c.r) + 0.7152 * channel(c.g) + 0.0722 * channel(c.b); };
    const contrast = (a, b) => { const x = luminance(a), y = luminance(b); return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05); };
    const style = (selector) => getComputedStyle(document.querySelector(selector));
    """

    private let world = WKContentWorld.world(name: "OpenArcAdaptiveDarkModeTests")

    // MARK: Internal

    @Test func lightPageTurnsDarkWithReadableText() async throws {
        let webView = try await page(
            """
            <header id="header">Header</header>
            <section class="card"><p id="text">Body text</p><a id="link" href="#">Link</a></section>
            <p id="inline" style="background: #fff; color: #000">Inline</p>
            <div class="vars" id="vars">Variables</div>
            <p id="pale">Pale</p>
            """,
            head: """
            <style>
            :root { --surface: #ffffff; }
            body { color: #333; }
            header { background: #202124; color: #fff; }
            .card { background: #f5f5f5; border: 1px solid #ddd; }
            a { color: #1a0dab; }
            .card:hover { background: #eeeeee; }
            .vars { background: var(--surface); }
            #pale { color: #e0e0e0; background: #fff; }
            </style>
            """,
        )
        #expect(try await set(true, in: webView) == "on")
        let values = try await numbers(
            """
            [
              luminance(style(".card").backgroundColor),
              contrast(style("#text").color, style(".card").backgroundColor),
              contrast(style("#link").color, style(".card").backgroundColor),
              luminance(style("#header").backgroundColor),
              luminance(style("#inline").backgroundColor),
              contrast(style("#inline").color, style("#inline").backgroundColor),
              luminance(style("#vars").backgroundColor),
              luminance(style(".card").borderTopColor),
              contrast(style("#pale").color, style("#pale").backgroundColor),
            ]
            """,
            in: webView,
        )
        #expect(values[0] < 0.05, "The light card turns dark")
        #expect(values[1] >= 4.5, "Text reads on it")
        #expect(values[2] >= 4.5, "So do links")
        #expect(abs(values[3] - 0.0151) < 0.01, "The dark header keeps its color")
        #expect(values[4] < 0.05, "An inline white background turns dark")
        #expect(values[5] >= 4.5)
        #expect(values[6] < 0.05, "A color in a custom property turns dark where it is used")
        #expect(values[7] < 0.2 && values[7] > values[0], "The border turns dark, lighter than the card")
        #expect(values[8] >= 4.5, "Pale text on white gets enough contrast")

        // The copy keeps the page's selectors, :hover included.
        let hover = try await read(
            """
            document.adoptedStyleSheets.flatMap((sheet) => [...sheet.cssRules]).some((rule) =>
              rule.selectorText === ".card:hover")
            """,
            in: webView,
        )
        #expect(hover == "true")

        #expect(try await set(false, in: webView) == "off")
        let restored = try await read(
            """
            [style(".card").backgroundColor, document.querySelectorAll("[data-oa-adm]").length,
             document.adoptedStyleSheets.length]
            """,
            in: webView,
        )
        #expect(restored == #"["rgb(245, 245, 245)",0,0]"#)
    }

    @Test func filledBorderGradientDarkensBehindText() async throws {
        let webView = try await page(
            #"<div id="summary">Order</div><div id="edge"></div>"#,
            head: """
            <style>
            div { --surface: #f6faff; color: #222d41; border-image: conic-gradient(var(--surface) 0 0) fill 0 / 0 / 0 0 100vh; }
            #edge { border-image-slice: 1; }
            </style>
            """,
        )
        let sources = ##"[style("#summary").borderImageSource, style("#edge").borderImageSource]"##
        let original = try await read(sources, in: webView)
        #expect(try await set(true, in: webView) == "on")
        let values = try await numbers(
            #"""
            (() => {
              const stop = id => style(id).borderImageSource.match(/rgb\([^)]+\)/)[0];
              return [luminance(stop("#summary")), contrast(style("#summary").color, stop("#summary")), luminance(stop("#edge"))];
            })()
            """#,
            in: webView,
        )
        #expect(values[0] < 0.05)
        #expect(values[1] >= 4.5)
        #expect(values[2] > 0.9)
        try await set(false, in: webView)
        #expect(try await read(sources, in: webView) == original)
    }

    @Test func pagesThatDeclareTheirSchemeOrAreDarkStay() async throws {
        let ownTheme = try await page("<p>Text</p>", head: #"<meta name="color-scheme" content="light dark">"#)
        #expect(try await set(true, in: ownTheme) == "supports-dark")
        let lightOnly = try await page("<p>Text</p>", head: "<style>:root { color-scheme: light only; }</style>")
        #expect(try await set(true, in: lightOnly) == "light-only")
        let dark = try await page(
            "<main>Text</main>",
            head: "<style>body { background: #111; color: #eee; } main { height: 100vh; }</style>",
        )
        #expect(try await set(true, in: dark) == "dark-already")
        #expect(try await read("document.adoptedStyleSheets.length", in: dark) == "0")
    }

    @Test func anElementWithItsOwnSchemeKeepsItsColors() async throws {
        let webView = try await page(
            #"<div class="own" id="own"><p id="inside">Inside</p></div><p class="plain" id="plain">Plain</p>"#,
            head: """
            <style>
            .own { color-scheme: light dark; background: #fafafa; }
            .own p, .plain { background: #fff; color: #222; }
            </style>
            """,
        )
        #expect(try await set(true, in: webView) == "on")
        let values = try await numbers(
            """
            [luminance(style("#inside").backgroundColor), luminance(style("#plain").backgroundColor),
             document.getElementById("own").hasAttribute("data-oa-adm-own") ? 1 : 0]
            """,
            in: webView,
        )
        #expect(values[0] > 0.9, "The page's own colors stay inside")
        #expect(values[1] < 0.05)
        #expect(values[2] == 1)
    }

    @Test func picturesStayButGlyphsAndIconsTurn() async throws {
        let webView = try await page(
            """
            <img id="glyph" width="60" height="30"><img id="photo" width="60" height="30">
            <svg id="icon" width="20" height="20" viewBox="0 0 10 10"><path id="shape" d="M0 0h10v10z"/></svg>
            <svg width="20" height="20"><rect id="colored" width="10" height="10" fill="#e53935"/></svg>
            <div id="blend" style="mix-blend-mode: multiply">Blend</div>
            <canvas id="canvas" width="10" height="10"></canvas>
            <script>
            const draw = (id, paint) => { const c = document.createElement("canvas"); c.width = 60; c.height = 30;
              paint(c.getContext("2d")); document.getElementById(id).src = c.toDataURL(); };
            draw("glyph", (x) => { x.fillStyle = "#111"; x.font = "bold 24px sans-serif"; x.fillText("LOGO", 0, 24); });
            draw("photo", (x) => { const g = x.createLinearGradient(0, 0, 60, 30); g.addColorStop(0, "#f80");
              g.addColorStop(1, "#36f"); x.fillStyle = g; x.fillRect(0, 0, 60, 30); });
            </script>
            """,
        )
        try await waitUntil("[...document.images].every((image) => image.complete && image.naturalWidth)", in: webView)
        #expect(try await set(true, in: webView) == "on")
        let values = try await numbers(
            """
            [
              document.getElementById("glyph").hasAttribute("data-oa-adm-img") ? 1 : 0,
              document.getElementById("photo").hasAttribute("data-oa-adm-img") ? 1 : 0,
              luminance(style("#shape").fill),
              luminance(style("#colored").fill),
              style("#blend").mixBlendMode === "normal" ? 1 : 0,
              document.getElementById("canvas").hasAttribute("data-oa-adm") ? 1 : 0,
            ]
            """,
            in: webView,
        )
        #expect(values[0] == 1, "A dark glyph on transparency is inverted")
        #expect(values[1] == 0, "A colorful picture is not")
        #expect(values[2] > 0.6, "A black icon turns light")
        #expect(abs(values[3] - 0.2) < 0.05, "A colored fill keeps its color")
        #expect(values[4] == 1, "Blend modes turn off")
        #expect(values[5] == 0, "Canvas is left alone")
    }

    // The cases below come from WebKit's own tests for its mode.

    @Test func quirksModeTablesTakeTheLightText() async throws {
        let webView = try await page(
            ##"<table><tr><td id="cell">Cell</td><td id="shaded" bgcolor="#eeeeee">Shaded</td></tr></table>"##,
            head: "<style>body { background: #fff; color: #222; }</style>",
            doctype: false,
        )
        #expect(try await read("document.compatMode", in: webView) == #""BackCompat""#)
        #expect(try await set(true, in: webView) == "on")
        let values = try await numbers(
            """
            [luminance(style("#cell").color), luminance(style("#shaded").backgroundColor),
             contrast(style("#shaded").color, style("#shaded").backgroundColor)]
            """,
            in: webView,
        )
        #expect(values[0] > 0.4, "Text in a quirks-mode table turns light with the body's")
        #expect(values[1] < 0.05, "A bgcolor attribute turns dark")
        #expect(values[2] >= 4.5)
    }

    @Test func formControlsStayReadable() async throws {
        let webView = try await page(
            """
            <input id="text" value="Text"><button id="button">Button</button>
            <input id="bare" value="Bare" style="appearance: none">
            <button id="styled" class="styled">Styled</button>
            """,
            head: "<style>body { background: #fff; color: #111; } .styled { background: #eee; color: #222; }</style>",
        )
        #expect(try await set(true, in: webView) == "on")
        let values = try await numbers(
            """
            ["#text", "#button", "#bare", "#styled"].map((id) => {
              const background = style(id).backgroundColor;
              return contrast(style(id).color, parse(background).a ? background : style("body").backgroundColor);
            })
            """,
            in: webView,
        )
        #expect(values.allSatisfy { $0 >= 4.5 }, "\(values)")
    }

    @Test func tiledBackgroundsAreNeverInverted() async throws {
        let webView = try await page(
            """
            <div id="tiled"></div><div id="sprite"></div><div id="covering"></div>
            <script>
            const picture = (size, paint) => { const c = document.createElement("canvas"); c.width = c.height = size;
              paint(c.getContext("2d")); return `url(${c.toDataURL()})`; };
            const ring = picture(32, (x) => { x.strokeStyle = "#141414"; x.lineWidth = 5; x.strokeRect(6, 6, 20, 20); });
            const dot = picture(8, (x) => { x.fillStyle = "#fff"; x.fillRect(0, 0, 8, 8); x.fillStyle = "#000";
              x.fillRect(0, 0, 2, 2); });
            tiled.style.background = dot;
            sprite.style.background = `${ring} no-repeat center`;
            covering.style.background = ring;
            covering.style.backgroundSize = "64px 64px";
            </script>
            """,
            head: "<style>body { background: #fff; } div { width: 64px; height: 64px; display: inline-block; }</style>",
        )
        #expect(try await set(true, in: webView) == "on")
        let inverted = try await read(
            #"["tiled", "sprite", "covering"].map((id) => document.getElementById(id).hasAttribute("data-oa-adm-img"))"#,
            in: webView,
        )
        #expect(inverted == "[false,true,true]", "Only a picture drawn once is classified")
    }

    @Test func aPictureOpenedByItselfStays() async throws {
        let file = FileManager.default.temporaryDirectory.appending(path: "adaptive-dark-mode-\(UUID().uuidString).png")
        let picture = NSImage(size: NSSize(width: 32, height: 32), flipped: false) { rect in
            NSColor.black.setFill()
            rect.insetBy(dx: 8, dy: 8).fill()
            return true
        }
        let bitmap = try #require(picture.tiffRepresentation.flatMap(NSBitmapImageRep.init(data:)))
        try #require(bitmap.representation(using: .png, properties: [:])).write(to: file)
        defer { try? FileManager.default.removeItem(at: file) }
        let webView = WKWebView(frame: CGRect(x: 0, y: 0, width: 800, height: 600))
        webView.appearance = NSAppearance(named: .darkAqua)
        webView.loadFileURL(file, allowingReadAccessTo: file.deletingLastPathComponent())
        try await waitUntil("document.contentType === 'image/png' && document.readyState === 'complete'", in: webView)
        #expect(try await set(true, in: webView) == "media-document")
        #expect(try await read("document.adoptedStyleSheets.length", in: webView) == "0")
    }

    @Test func printingKeepsThePageColors() async throws {
        let webView = try await page("<p>Text</p>", head: "<style>body { background: #fff; color: #222; }</style>")
        #expect(try await set(true, in: webView) == "on")
        let media = try await read(
            "[...new Set(document.adoptedStyleSheets.map((sheet) => sheet.media.mediaText))]",
            in: webView,
        )
        #expect(media == #"["screen"]"#, "Every sheet of the mode is for the screen only")
    }

    /// From the start of the document the page stays hidden until its late sheet is recolored, then shows dark.
    @Test func bootHidesAPageUntilItsColorsAreDark() async throws {
        let light = "body { background: #fff; color: #222; } header { background: #fafafa; }"
        let looks = try await looks(of: LateSheetPage(css: light))
        #expect(looks.first == "hidden", "The page waits for its sheet")
        #expect(looks.count == 2, "Then it shows once, in its final colors: \(looks)")
        #expect(!looks.contains("rgb(250, 250, 250)"))
        #expect(looks.last != "hidden")
    }

    /// A page whose late sheet brings a dark theme shows with its own colors.
    @Test func bootShowsAPageThatTurnsOutDarkAsItIs() async throws {
        let dark = "html { color-scheme: dark; } body { background: #101418; color: #eee; } header { background: #1a2633; }"
        #expect(try await looks(of: LateSheetPage(css: dark)) == ["hidden", "rgb(26, 38, 51)"])
    }

    /// A sheet that never loads does not keep the page hidden.
    @Test func bootShowsAPageWhoseSheetFails() async throws {
        let looks = try await looks(of: LateSheetPage(css: nil))
        #expect(looks.last != "hidden")
    }

    @Test func bootStartsOnlyForSitesItIsOnFor() throws {
        let defaults = UserDefaults(suiteName: "BrowserAdaptiveDarkModeTests.\(UUID().uuidString)") ?? .standard
        let darkMode = BrowserSiteDarkMode(defaults: defaults)
        darkMode.isAppearanceDark = { true }
        darkMode.toggle(forURLString: "https://example.com/")
        darkMode.toggle(forURLString: "https://www.example.com/")
        let configuration = try #require(
            try JSONSerialization.jsonObject(with: Data(darkMode.bootConfiguration().utf8)) as? [String: Any],
        )
        #expect(configuration["enabled"] as? Bool == true)
        #expect(configuration["dark"] as? Bool == true)
        #expect(configuration["excludedHosts"] as? [String] == ["example.com"])
    }

    /// What a person sees of the page's header while it loads, each look once: "hidden" or its color.
    private func looks(of source: LateSheetPage) async throws -> [String] {
        let configuration = WKWebViewConfiguration()
        configuration.setURLSchemeHandler(source, forURLScheme: LateSheetPage.scheme)
        configuration.userContentController.addUserScript(WKUserScript(
            source: BrowserPageToolsScript.adaptiveDarkMode + """
            ;
            window.__openArcAdaptiveDarkMode.boot({ enabled: true, dark: true, excludedHosts: [] });
            window.looks = [];
            (function look() {
              const header = document.querySelector("header");
              if (header) {
                const hidden = getComputedStyle(document.body).opacity === "0";
                const seen = hidden ? "hidden" : getComputedStyle(header).backgroundColor;
                if (window.looks.at(-1) !== seen) window.looks.push(seen);
              }
              setTimeout(look, 4);
            })();
            """,
            injectionTime: .atDocumentStart, forMainFrameOnly: true, in: world,
        ))
        let webView = WKWebView(frame: CGRect(x: 0, y: 0, width: 800, height: 600), configuration: configuration)
        webView.appearance = NSAppearance(named: .darkAqua)
        try webView.load(URLRequest(url: #require(URL(string: "\(LateSheetPage.scheme)://late.example/"))))
        try await waitUntil(
            "document.readyState === 'complete' && window.looks?.length && window.looks.at(-1) !== 'hidden'",
            in: webView,
        )
        try await waitUntil("window.__openArcAdaptiveDarkMode.isSettled()", in: webView)
        try await Task.sleep(for: .milliseconds(200))
        let text = try #require(try await read("window.looks", in: webView))
        return try #require(try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [String])
    }

    private func page(_ body: String, head: String = "", doctype: Bool = true) async throws -> WKWebView {
        let webView = WKWebView(frame: CGRect(x: 0, y: 0, width: 800, height: 600))
        webView.appearance = NSAppearance(named: .darkAqua)
        webView.loadHTMLString(
            "\(doctype ? "<!doctype html>" : "")<html><head><meta charset=utf-8>\(head)</head><body>\(body)</body></html>",
            baseURL: URL(string: "https://dark.example/page"),
        )
        // The initial empty document reads complete too: wait for this one.
        for _ in 0..<100 {
            let state = try await webView.evaluateJavaScript(
                "document.querySelector('meta[charset]') ? document.readyState : 'loading'",
            ) as? String
            if state == "complete" {
                break
            }
            try await Task.sleep(for: .milliseconds(50))
        }
        return webView
    }

    @discardableResult private func set(_ on: Bool, in webView: WKWebView) async throws -> String? {
        let verdict = try await webView.evaluateJavaScript(
            BrowserPageToolsScript.setAdaptiveDarkMode(on),
            in: nil,
            contentWorld: world,
        ) as? String
        // The elements are fixed in slices after the call, on timers a page outside a window runs late.
        try await waitUntil("window.__openArcAdaptiveDarkMode.isSettled()", in: webView)
        return verdict
    }

    /// Waits up to five seconds for `condition` to hold in the page.
    private func waitUntil(_ condition: String, in webView: WKWebView) async throws {
        for _ in 0..<50 {
            if try await webView.evaluateJavaScript("!!(\(condition))", in: nil, contentWorld: world) as? Bool == true {
                return
            }
            try await Task.sleep(for: .milliseconds(100))
        }
    }

    private func read(_ expression: String, in webView: WKWebView) async throws -> String? {
        try await webView.evaluateJavaScript(
            "(() => { \(Self.measure) return JSON.stringify(\(expression)); })()",
            in: nil,
            contentWorld: world,
        ) as? String
    }

    private func numbers(_ expression: String, in webView: WKWebView) async throws -> [Double] {
        let text = try #require(try await read(expression, in: webView))
        return try #require(try JSONSerialization.jsonObject(with: Data(text.utf8)) as? [Double])
    }
}

// MARK: - LateSheetPage

/// A page with a header whose style sheet arrives 0.3 s after the document, or fails when it has none.
@MainActor private final class LateSheetPage: NSObject, WKURLSchemeHandler {
    static let scheme = "late-sheet"

    // MARK: Private

    private let css: String?

    init(css: String?) {
        self.css = css
    }

    // MARK: Internal

    func webView(_: WKWebView, start task: any WKURLSchemeTask) {
        guard let url = task.request.url else { return }
        guard url.path == "/late.css" else {
            let html = """
            <!doctype html><html><head><link rel="stylesheet" href="/late.css"></head>
            <body><header>Header</header><p>Text</p></body></html>
            """
            return answer(task, url: url, type: "text/html", body: html)
        }
        Task { @MainActor in
            try? await Task.sleep(for: .milliseconds(300))
            guard let css else { return task.didFailWithError(URLError(.cannotConnectToHost)) }
            answer(task, url: url, type: "text/css", body: css)
        }
    }

    func webView(_: WKWebView, stop _: any WKURLSchemeTask) {}

    // MARK: Private

    private func answer(_ task: any WKURLSchemeTask, url: URL, type: String, body: String) {
        let data = Data(body.utf8)
        task.didReceive(URLResponse(
            url: url, mimeType: type, expectedContentLength: data.count, textEncodingName: "utf-8",
        ))
        task.didReceive(data)
        task.didFinish()
    }
}
