// BrowserContentRuleListCompiler.swift

import Foundation

// MARK: - BrowserContentRule

/// One rule of a WebKit content rule list.
struct BrowserContentRule: Encodable, Equatable {
    struct Trigger: Encodable, Equatable {
        enum CodingKeys: String, CodingKey {
            case urlFilter = "url-filter"
            case isCaseSensitive = "url-filter-is-case-sensitive"
            case resourceType = "resource-type"
            case loadType = "load-type"
            case loadContext = "load-context"
            case ifDomain = "if-domain"
            case unlessDomain = "unless-domain"
            case ifTopURL = "if-top-url"
        }

        var urlFilter: String
        var isCaseSensitive: Bool?
        var resourceType: [String]?
        var loadType: [String]?
        var loadContext: [String]?
        var ifDomain: [String]?
        var unlessDomain: [String]?
        var ifTopURL: [String]?
    }

    struct Action: Encodable, Equatable {
        var type: String
        var selector: String?
    }

    var trigger: Trigger
    var action: Action
}

// MARK: - BrowserContentRuleListCompiler

/// Turns a filter list into WebKit content rules, in an order where later
/// rules override earlier ones: blocking, exceptions, important blocking,
/// then element hiding, which a page's own document never undoes. The Rust
/// core compiles (`Core/openarc-core/src/content_blocking/rules.rs`).
enum BrowserContentRuleListCompiler {
    static func rules(for list: BrowserParsedFilterList) -> [BrowserContentRule] {
        coreContentRules(list: list.core).map(BrowserContentRule.init)
    }

    static func encodedJSON(for list: BrowserParsedFilterList) -> String {
        coreContentRulesJson(list: list.core)
    }

    /// The rules of a list's text, without handing the parsed list across the bridge.
    static func encodedJSON(forListText text: String) -> String {
        coreContentRulesJsonForText(text: text)
    }

    /// WebKit's regular expressions for the filter's URL pattern. A `^` at the
    /// end stands for a separator or the URL's end, which WebKit cannot say in
    /// one expression, so that pattern gives two.
    static func urlFilters(for filter: BrowserNetworkFilter) -> [String] {
        coreContentRuleUrlFilters(filter: filter.core)
    }
}

extension BrowserContentRule {
    init(_ core: CoreContentRule) {
        self.init(
            trigger: Trigger(
                urlFilter: core.trigger.urlFilter,
                isCaseSensitive: core.trigger.isCaseSensitive,
                resourceType: core.trigger.resourceType,
                loadType: core.trigger.loadType,
                loadContext: core.trigger.loadContext,
                ifDomain: core.trigger.ifDomain,
                unlessDomain: core.trigger.unlessDomain,
                ifTopURL: core.trigger.ifTopUrl,
            ),
            action: Action(type: core.action.kind, selector: core.action.selector),
        )
    }
}
