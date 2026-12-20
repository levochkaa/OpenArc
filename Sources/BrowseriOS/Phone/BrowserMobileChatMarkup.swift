// BrowserMobileChatMarkup.swift

import Foundation

/// Preserve the block hierarchy from Foundation's Markdown parser. WebKit filters
/// the resulting fragment (including literal HTML) before adding it to the page.
enum BrowserMobileChatMarkup {
    static func render(_ source: String) -> String {
        guard let text = try? AttributedString(markdown: source) else { return escape(source) }
        var html = ""
        var path = [PresentationIntent.IntentType]()
        for run in text.runs {
            let next = Array((run.presentationIntent?.components ?? []).reversed())
            let common = zip(path, next).prefix { $0.identity == $1.identity }.count
            for block in path[common...].reversed() {
                html += tags(block.kind).end
            }
            for block in next[common...] {
                html += tags(block.kind).start
            }
            path = next

            let value = String(text[run.range].characters)
            let style = run.inlinePresentationIntent ?? []
            if style.contains(.inlineHTML) || style.contains(.blockHTML) {
                html += value
                continue
            }
            var segment = escape(value)
            if style.contains(.lineBreak) { segment = "<br>" }
            if style.contains(.softBreak) { segment = " " }
            if style.contains(.code) { segment = "<code>\(segment)</code>" }
            if style.contains(.stronglyEmphasized) { segment = "<strong>\(segment)</strong>" }
            if style.contains(.emphasized) { segment = "<em>\(segment)</em>" }
            if style.contains(.strikethrough) { segment = "<del>\(segment)</del>" }
            if let url = run.link, ["http", "https"].contains(url.scheme?.lowercased()) {
                segment = "<a href=\"\(escape(url.absoluteString))\">\(segment)</a>"
            }
            html += segment
        }
        for block in path.reversed() {
            html += tags(block.kind).end
        }
        return html
    }

    private static func tags(_ kind: PresentationIntent.Kind) -> (start: String, end: String) {
        switch kind {
        case .paragraph: ("<p>", "</p>")
        case .header(let level): ("<h\(level)>", "</h\(level)>")
        case .unorderedList: ("<ul>", "</ul>")
        case .orderedList: ("<ol>", "</ol>")
        case .listItem: ("<li>", "</li>")
        case .blockQuote: ("<blockquote>", "</blockquote>")
        case .codeBlock(let language):
            ("<pre><code data-language=\"\(escape(language ?? ""))\">", "</code></pre>")
        case .thematicBreak: ("<hr>", "")
        case .table: ("<table>", "</table>")
        case .tableHeaderRow: ("<thead><tr>", "</tr></thead>")
        case .tableRow: ("<tr>", "</tr>")
        case .tableCell: ("<td>", "</td>")
        @unknown default: ("", "")
        }
    }

    private static func escape(_ value: String) -> String {
        value.replacingOccurrences(of: "&", with: "&amp;")
            .replacingOccurrences(of: "<", with: "&lt;")
            .replacingOccurrences(of: ">", with: "&gt;")
            .replacingOccurrences(of: "\"", with: "&quot;")
    }
}
