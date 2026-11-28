// BrowserMaxText.swift

import Foundation

// MARK: - BrowserPageContent

/// What a fetched page says about itself, read from its HTML.
struct BrowserPageContent: Equatable, Sendable {
    var title: String?
    var description: String?
    var siteName: String?
    var imageURL: URL?
    var text: String
}

// MARK: - BrowserMaxText

/// Text work around the model: reading pages, trimming prompts and checking
/// what the model wrote before the browser uses it.
enum BrowserMaxText {
    // MARK: Internal

    /// About 1,500 tokens of page: the model's window is 4,096 tokens for
    /// instructions, page and answer together.
    static let pageCharacterLimit = 5000

    /// Reads a page's title, description, picture and visible text. The text
    /// prefers the page's `article` or `main`, without scripts, styles,
    /// navigation and footers.
    static func pageContent(fromHTML html: String, baseURL: URL?) -> BrowserPageContent {
        let head = firstMatch(#"<head[^>]*>([\s\S]*?)</head>"#, in: html) ?? html
        let metaTitle = metaContent(in: head, names: ["og:title", "twitter:title"])
        let documentTitle = firstMatch(#"<title[^>]*>([\s\S]*?)</title>"#, in: head).map(decodedText)
        let description = metaContent(in: head, names: ["og:description", "twitter:description", "description"])
        let siteName = metaContent(in: head, names: ["og:site_name", "application-name"])
        let imageURL = metaContent(in: head, names: ["og:image", "og:image:url", "twitter:image"])
            .flatMap { URL(string: $0, relativeTo: baseURL)?.absoluteURL }
            .flatMap { ["http", "https"].contains($0.scheme?.lowercased()) ? $0 : nil }

        var body = firstMatch(#"<body[^>]*>([\s\S]*)</body>"#, in: html) ?? html
        for tag in ["script", "style", "noscript", "svg", "template", "iframe", "head"] {
            body = body.replacingOccurrences(
                of: "<\(tag)\\b[^>]*>[\\s\\S]*?</\(tag)>",
                with: " ",
                options: [.regularExpression, .caseInsensitive],
            )
        }
        body = body.replacingOccurrences(of: #"<!--[\s\S]*?-->"#, with: " ", options: .regularExpression)
        let main = firstMatch(#"<article\b[^>]*>([\s\S]*?)</article>"#, in: body)
            ?? firstMatch(#"<main\b[^>]*>([\s\S]*?)</main>"#, in: body)
        var content = main ?? body
        for tag in ["nav", "footer", "header", "aside", "form"] where main == nil {
            content = content.replacingOccurrences(
                of: "<\(tag)\\b[^>]*>[\\s\\S]*?</\(tag)>",
                with: " ",
                options: [.regularExpression, .caseInsensitive],
            )
        }
        return BrowserPageContent(
            title: (metaTitle ?? documentTitle).flatMap(nonEmpty),
            description: description.flatMap(nonEmpty),
            siteName: siteName.flatMap(nonEmpty),
            imageURL: imageURL,
            text: readableText(fromHTML: content),
        )
    }

    /// The page's prose: its headings and paragraphs when it has enough of
    /// them, which leaves out menus, language lists and link farms; otherwise
    /// all of its visible text.
    static func readableText(fromHTML html: String) -> String {
        var blocks = [String]()
        let pattern = #"<(p|h[1-3]|li|blockquote|dd)\b[^>]*>([\s\S]*?)</\1>"#
        if let expression = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) {
            let range = NSRange(html.startIndex ..< html.endIndex, in: html)
            for match in expression.matches(in: html, range: range) {
                guard let tagRange = Range(match.range(at: 1), in: html),
                      let bodyRange = Range(match.range(at: 2), in: html) else { continue }
                let tag = html[tagRange].lowercased()
                let text = plainText(fromHTML: String(html[bodyRange])).replacingOccurrences(of: "\n", with: " ")
                // List items are often menus: only sentences count.
                let minimum = tag == "li" ? 60 : (tag.hasPrefix("h") ? 3 : 20)
                if text.count >= minimum {
                    blocks.append(text)
                }
            }
        }
        let proseLength = blocks.filter { $0.count >= 80 }.reduce(0) { $0 + $1.count }
        if proseLength >= 400 {
            return blocks.joined(separator: "\n")
        }
        return plainText(fromHTML: html)
    }

    /// The visible text of an HTML fragment, one line per block.
    static func plainText(fromHTML html: String) -> String {
        var text = html.replacingOccurrences(
            of: #"<(br|/p|/div|/li|/h[1-6]|/tr|/section|/blockquote|/pre)\b[^>]*>"#,
            with: "\n",
            options: [.regularExpression, .caseInsensitive],
        )
        // Footnote marks go; inline tags join their words without a space.
        text = text.replacingOccurrences(
            of: #"<sup\b[^>]*>[\s\S]*?</sup>"#,
            with: "",
            options: [.regularExpression, .caseInsensitive],
        )
        text = text.replacingOccurrences(
            of: #"</?(a|span|b|i|em|strong|code|small|abbr|cite|mark|u|s|q|time|bdi|kbd)\b[^>]*>"#,
            with: "",
            options: [.regularExpression, .caseInsensitive],
        )
        text = text.replacingOccurrences(of: #"<[^>]+>"#, with: " ", options: .regularExpression)
        text = decodedText(text)
        let lines = text.components(separatedBy: .newlines)
            .map { $0.replacingOccurrences(of: #"[ \t\u{00A0}]+"#, with: " ", options: .regularExpression) }
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
        return lines.joined(separator: "\n")
    }

    /// Cuts text to a prompt's budget at a line or word end.
    static func trimmed(_ text: String, maximumCharacters: Int = pageCharacterLimit) -> String {
        guard text.count > maximumCharacters else { return text }
        let prefix = String(text.prefix(maximumCharacters))
        if let cut = prefix.lastIndex(of: "\n"), prefix.distance(from: prefix.startIndex, to: cut) > maximumCharacters / 2 {
            return String(prefix[..<cut])
        }
        if let cut = prefix.lastIndex(of: " ") {
            return String(prefix[..<cut])
        }
        return prefix
    }

    /// A model's short title, or nil when it wrote nothing usable: no
    /// quotes, emoji decoration or trailing period, at most 60 characters.
    static func cleanedTitle(_ title: String, original: String) -> String? {
        var cleaned = title.trimmingCharacters(in: .whitespacesAndNewlines)
        cleaned = cleaned.components(separatedBy: .newlines).first ?? cleaned
        cleaned = cleaned.trimmingCharacters(in: CharacterSet(charactersIn: "\"'“”‘’«»`*#").union(.whitespaces))
        if cleaned.hasSuffix("."), !cleaned.hasSuffix("..") {
            cleaned.removeLast()
        }
        cleaned = cleaned.replacingOccurrences(of: #"\s+"#, with: " ", options: .regularExpression)
        guard !cleaned.isEmpty, cleaned.count <= 60 else { return nil }
        guard cleaned.caseInsensitiveCompare(original.trimmingCharacters(in: .whitespaces)) != .orderedSame else {
            return nil
        }
        return cleaned
    }

    /// The new name for a downloaded file: the model's words with the
    /// original extension, safe for the file system, or nil to keep the old one.
    static func downloadFileName(suggested: String, original: String) -> String? {
        let originalURL = URL(fileURLWithPath: original)
        let pathExtension = originalURL.pathExtension
        var base = suggested.trimmingCharacters(in: .whitespacesAndNewlines)
        base = base.components(separatedBy: .newlines).first ?? base
        base = base.trimmingCharacters(in: CharacterSet(charactersIn: "\"'“”‘’`*").union(.whitespaces))
        if !pathExtension.isEmpty, base.lowercased().hasSuffix("." + pathExtension.lowercased()) {
            base = String(base.dropLast(pathExtension.count + 1))
        }
        base = base.replacingOccurrences(of: #"[/\\:*?"<>|\x00-\x1F]"#, with: " ", options: .regularExpression)
        base = base.replacingOccurrences(of: #"\s+"#, with: " ", options: .regularExpression)
        base = base.trimmingCharacters(in: CharacterSet(charactersIn: ". ").union(.whitespaces))
        if base.count > 80 {
            base = String(base.prefix(80)).trimmingCharacters(in: .whitespaces)
        }
        guard !base.isEmpty else { return nil }
        let name = pathExtension.isEmpty ? base : "\(base).\(pathExtension)"
        return name == originalURL.lastPathComponent ? nil : name
    }

    /// Result links of DuckDuckGo's HTML search page, in order, without its
    /// ads and own pages.
    static func searchResultURLs(fromDuckDuckGoHTML html: String) -> [URL] {
        var urls = [URL]()
        let pattern = #"<a[^>]*class="[^"]*result__a[^"]*"[^>]*href="([^"]+)""#
        let alternate = #"<a[^>]*href="([^"]+)"[^>]*class="[^"]*result__a[^"]*""#
        for match in allMatches(pattern, in: html) + allMatches(alternate, in: html) {
            var link = decodedText(match)
            if link.hasPrefix("//") {
                link = "https:" + link
            }
            guard var components = URLComponents(string: link) else { continue }
            if components.host?.hasSuffix("duckduckgo.com") == true {
                guard components.path == "/l/",
                      let target = components.queryItems?.first(where: { $0.name == "uddg" })?.value,
                      let targetComponents = URLComponents(string: target)
                else { continue }
                components = targetComponents
            }
            guard let url = components.url, ["http", "https"].contains(url.scheme?.lowercased()),
                  !urls.contains(url)
            else { continue }
            urls.append(url)
        }
        return urls
    }

    /// The model's tab groups made safe: names cleaned, unknown and repeated
    /// tabs dropped, groups of one tab left ungrouped, at most `maximumGroups`.
    static func tidyGroups(
        _ groups: [(name: String, tabs: [Int])],
        tabCount: Int,
        maximumGroups: Int = 6,
    ) -> [(name: String, tabs: [Int])] {
        var used = Set<Int>()
        var result = [(name: String, tabs: [Int])]()
        var namesSeen = Set<String>()
        for group in groups {
            guard let name = cleanedTitle(group.name, original: ""), name.count <= 32 else { continue }
            let key = name.lowercased()
            let tabs = group.tabs.filter { (0 ..< tabCount).contains($0) && used.insert($0).inserted }
            guard tabs.count >= 2 else {
                tabs.forEach { used.remove($0) }
                continue
            }
            if namesSeen.contains(key), let index = result.firstIndex(where: { $0.name.lowercased() == key }) {
                result[index].tabs += tabs
                continue
            }
            namesSeen.insert(key)
            result.append((name, tabs))
        }
        return Array(result.prefix(maximumGroups))
    }

    /// A summary without repeats: points that say the headline or an
    /// earlier point again are dropped.
    static func cleanedSummary(_ summary: BrowserLinkSummary) -> BrowserLinkSummary {
        func key(_ text: String) -> String {
            text.lowercased().filter { $0.isLetter || $0.isNumber }
        }
        var summary = summary
        summary.headline = summary.headline.trimmingCharacters(in: .whitespacesAndNewlines)
        var seen: Set<String> = [key(summary.headline)]
        summary.points = summary.points
            .map { $0.trimmingCharacters(in: CharacterSet(charactersIn: "•-–* ").union(.whitespacesAndNewlines)) }
            .filter { !$0.isEmpty && seen.insert(key($0)).inserted }
        return summary
    }

    /// The model's Instant Links plan, checked: queries without addresses or
    /// repeats, at most five pages in all, the typed text when nothing is left.
    static func normalizedInstantLinksPlan(_ plan: BrowserInstantLinksPlan, query: String) -> BrowserInstantLinksPlan {
        var plan = plan
        var seen = Set<String>()
        plan.searches = plan.searches
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty && !$0.contains("://") && seen.insert($0.lowercased()).inserted }
        if plan.searches.isEmpty {
            plan.searches = [query.trimmingCharacters(in: .whitespacesAndNewlines)]
        }
        plan.searches = Array(plan.searches.prefix(5))
        plan.resultsPerSearch = min(max(plan.resultsPerSearch, 1), max(5 / plan.searches.count, 1))
        plan.folderName = plan.folderName.trimmingCharacters(in: .whitespacesAndNewlines)
        if plan.layout == .split, plan.searches.count * plan.resultsPerSearch > 4 {
            plan.layout = .tabs
        }
        return plan
    }

    // MARK: Private

    private static func nonEmpty(_ text: String) -> String? {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: #"\s+"#, with: " ", options: .regularExpression)
        return trimmed.isEmpty ? nil : trimmed
    }

    private static func metaContent(in head: String, names: [String]) -> String? {
        for name in names {
            let escaped = NSRegularExpression.escapedPattern(for: name)
            let patterns = [
                #"<meta[^>]*(?:property|name)\s*=\s*["']"# + escaped + #"["'][^>]*content\s*=\s*"([^"]*)""#,
                #"<meta[^>]*(?:property|name)\s*=\s*["']"# + escaped + #"["'][^>]*content\s*=\s*'([^']*)'"#,
                #"<meta[^>]*content\s*=\s*"([^"]*)"[^>]*(?:property|name)\s*=\s*["']"# + escaped + #"["']"#,
            ]
            for pattern in patterns {
                if let value = firstMatch(pattern, in: head).map(decodedText), !value.isEmpty {
                    return value
                }
            }
        }
        return nil
    }

    private static func firstMatch(_ pattern: String, in text: String) -> String? {
        allMatches(pattern, in: text, limit: 1).first
    }

    private static func allMatches(_ pattern: String, in text: String, limit: Int = .max) -> [String] {
        guard let expression = try? NSRegularExpression(pattern: pattern, options: [.caseInsensitive]) else {
            return []
        }
        let range = NSRange(text.startIndex ..< text.endIndex, in: text)
        var values = [String]()
        for match in expression.matches(in: text, range: range) {
            guard match.numberOfRanges > 1, let captured = Range(match.range(at: 1), in: text) else { continue }
            values.append(String(text[captured]))
            if values.count >= limit {
                break
            }
        }
        return values
    }

    private static func decodedText(_ text: String) -> String {
        guard text.contains("&") else { return text }
        var result = ""
        var index = text.startIndex
        while index < text.endIndex {
            guard text[index] == "&", let semicolon = text[index...].prefix(10).firstIndex(of: ";") else {
                result.append(text[index])
                index = text.index(after: index)
                continue
            }
            let entity = String(text[text.index(after: index) ..< semicolon])
            if let decoded = decodedEntity(entity) {
                result.append(decoded)
                index = text.index(after: semicolon)
            } else {
                result.append(text[index])
                index = text.index(after: index)
            }
        }
        return result
    }

    private static func decodedEntity(_ entity: String) -> String? {
        switch entity.lowercased() {
        case "amp": return "&"
        case "lt": return "<"
        case "gt": return ">"
        case "quot": return "\""
        case "apos", "#39": return "'"
        case "nbsp": return " "
        case "mdash": return "—"
        case "ndash": return "–"
        case "hellip": return "…"
        case "rsquo": return "’"
        case "lsquo": return "‘"
        case "rdquo": return "”"
        case "ldquo": return "“"
        default: break
        }
        let lowered = entity.lowercased()
        guard lowered.hasPrefix("#") else { return nil }
        let digits = lowered.dropFirst()
        let value = digits.hasPrefix("x") ? UInt32(digits.dropFirst(), radix: 16) : UInt32(digits, radix: 10)
        return value.flatMap(Unicode.Scalar.init).map { String(Character($0)) }
    }
}
