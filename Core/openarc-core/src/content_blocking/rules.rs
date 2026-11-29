//! A filter list as WebKit content rules, in an order where later rules override earlier ones: blocking,
//! exceptions, important blocking, then element hiding, which a page's own document never undoes. The JSON is
//! what `JSONEncoder` with `.withoutEscapingSlashes` wrote for the Swift rules.

use crate::fasthash::{FastMap, FastSet};
use crate::sync::json::{Format, Json, Object};
use crate::sync::text::{canonical, same};

use super::engine::SELECTORS_PER_RULE;
use super::filters::{
    CoreCosmeticFilter, CoreDocumentOption, CoreFilterAnchor, CoreNetworkFilter, CoreParsedFilterList, types,
};

/// When a WebKit content rule applies.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct CoreContentRuleTrigger {
    pub url_filter: String,
    pub is_case_sensitive: Option<bool>,
    pub resource_type: Option<Vec<String>>,
    pub load_type: Option<Vec<String>>,
    pub load_context: Option<Vec<String>>,
    pub if_domain: Option<Vec<String>>,
    pub unless_domain: Option<Vec<String>>,
    pub if_top_url: Option<Vec<String>>,
}

/// What a WebKit content rule does.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreContentRuleAction {
    pub kind: String,
    pub selector: Option<String>,
}

/// One rule of a WebKit content rule list.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreContentRule {
    pub trigger: CoreContentRuleTrigger,
    pub action: CoreContentRuleAction,
}

fn rule(trigger: CoreContentRuleTrigger, kind: &str, selector: Option<String>) -> CoreContentRule {
    CoreContentRule { trigger, action: CoreContentRuleAction { kind: kind.to_owned(), selector } }
}

fn any_url() -> CoreContentRuleTrigger {
    CoreContentRuleTrigger { url_filter: ".*".to_owned(), ..CoreContentRuleTrigger::default() }
}

const SEPARATOR_CLASS: &str = "[^a-zA-Z0-9_.%-]";

/// WebKit's regular expressions for the filter's URL pattern. A `^` at the end stands for a separator or the
/// URL's end, which WebKit cannot say in one expression, so that pattern gives two.
pub fn url_filters(filter: &CoreNetworkFilter) -> Vec<String> {
    if !filter.pattern.is_ascii() {
        return Vec::new();
    }
    let prefix = match filter.anchor {
        CoreFilterAnchor::Host => "^[^:]+://+([^:/]+\\.)?",
        CoreFilterAnchor::Start => "^",
        CoreFilterAnchor::None => "",
    };
    let mut pattern = filter.pattern.as_str();
    let mut ends_with_separator = false;
    if !filter.end_anchor && pattern.ends_with('^') {
        pattern = &pattern[..pattern.len() - 1];
        ends_with_separator = true;
    }
    let mut body = String::new();
    for character in pattern.chars() {
        match character {
            '*' => body += ".*",
            '^' => body += SEPARATOR_CLASS,
            '.' | '+' | '?' | '$' | '{' | '}' | '(' | ')' | '[' | ']' | '\\' | '|' => {
                body.push('\\');
                body.push(character);
            }
            _ => body.push(character),
        }
    }
    let regex = format!("{prefix}{body}");
    if filter.end_anchor {
        return vec![format!("{regex}$")];
    }
    if !ends_with_separator {
        return vec![if regex.is_empty() { ".*".to_owned() } else { regex }];
    }
    // A host is always followed by a port or a path.
    if filter.host_only_pattern().is_some() {
        return vec![format!("{regex}{SEPARATOR_CLASS}")];
    }
    vec![format!("{regex}{SEPARATOR_CLASS}"), format!("{regex}$")]
}

fn network_rules(filter: &CoreNetworkFilter) -> Vec<CoreContentRule> {
    let mut trigger = CoreContentRuleTrigger::default();
    if filter.match_case {
        trigger.is_case_sensitive = Some(true);
    }
    if filter.types != types::ALL {
        let names = [
            (types::SCRIPT, "script"),
            (types::IMAGE, "image"),
            (types::STYLESHEET, "style-sheet"),
            (types::FONT, "font"),
            (types::MEDIA, "media"),
            (types::SUBDOCUMENT, "document"),
            (types::XML_HTTP_REQUEST, "fetch"),
            (types::PING, "ping"),
            (types::WEBSOCKET, "websocket"),
            (types::OBJECT, "other"),
            (types::OTHER, "other"),
        ];
        let mut kinds: Vec<String> = Vec::new();
        for (kind, name) in names {
            if filter.types & kind == kind && !kinds.iter().any(|known| known == name) {
                kinds.push(name.to_owned());
            }
        }
        trigger.resource_type = Some(kinds);
    }
    if let Some(third_party) = filter.third_party {
        trigger.load_type = Some(vec![if third_party { "third-party" } else { "first-party" }.to_owned()]);
    }
    if !filter.included_domains.is_empty() {
        trigger.if_domain = Some(filter.included_domains.iter().map(|domain| format!("*{domain}")).collect());
    } else if !filter.excluded_domains.is_empty() {
        trigger.unless_domain = Some(filter.excluded_domains.iter().map(|domain| format!("*{domain}")).collect());
    }
    let kind = if filter.is_exception { "ignore-previous-rules" } else { "block" };
    url_filters(filter)
        .into_iter()
        .map(|url_filter| rule(CoreContentRuleTrigger { url_filter, ..trigger.clone() }, kind, None))
        .collect()
}

/// `css-display-none` rules: generic selectors a few to a rule, and each site's own. A selector a site
/// unhides is kept off that site.
fn hiding_rules(filters: &[CoreCosmeticFilter]) -> Vec<CoreContentRule> {
    let mut global_exceptions = FastSet::default();
    let mut exception_domains: FastMap<String, Vec<String>> = FastMap::default();
    for filter in filters.iter().filter(|filter| filter.is_exception) {
        if filter.included_domains.is_empty() {
            global_exceptions.insert(canonical(&filter.selector).into_owned());
        }
        for domain in &filter.included_domains {
            exception_domains.entry(canonical(&filter.selector).into_owned()).or_default().push(domain.clone());
        }
    }
    let mut generic: Vec<&str> = Vec::new();
    let mut seen = FastSet::default();
    let mut rules = Vec::new();
    let mut specific: Vec<(Vec<String>, Vec<&str>)> = Vec::new();
    for filter in filters
        .iter()
        .filter(|filter| !filter.is_exception && !global_exceptions.contains(canonical(&filter.selector).as_ref()))
    {
        let unhidden =
            exception_domains.get(canonical(&filter.selector).as_ref()).map(Vec::as_slice).unwrap_or_default();
        if !filter.included_domains.is_empty() {
            let domains: Vec<String> = filter
                .included_domains
                .iter()
                .filter(|domain| !unhidden.iter().any(|other| same(other, domain)))
                .map(|domain| format!("*{domain}"))
                .collect();
            if domains.is_empty() {
                continue;
            }
            match specific.iter_mut().find(|(known, _)| {
                known.len() == domains.len() && known.iter().zip(&domains).all(|(left, right)| same(left, right))
            }) {
                Some((_, selectors)) => selectors.push(&filter.selector),
                None => specific.push((domains, vec![&filter.selector])),
            }
        } else if !filter.excluded_domains.is_empty() || !unhidden.is_empty() {
            let unless = filter.excluded_domains.iter().chain(unhidden).map(|domain| format!("*{domain}")).collect();
            rules.push(rule(
                CoreContentRuleTrigger { unless_domain: Some(unless), ..any_url() },
                "css-display-none",
                Some(filter.selector.clone()),
            ));
        } else if seen.insert(canonical(&filter.selector).into_owned()) {
            generic.push(&filter.selector);
        }
    }
    for chunk in generic.chunks(SELECTORS_PER_RULE) {
        rules.push(rule(any_url(), "css-display-none", Some(chunk.join(","))));
    }
    for (domains, selectors) in specific {
        for chunk in selectors.chunks(SELECTORS_PER_RULE) {
            rules.push(rule(
                CoreContentRuleTrigger { if_domain: Some(domains.clone()), ..any_url() },
                "css-display-none",
                Some(chunk.join(",")),
            ));
        }
    }
    rules
}

pub fn rules(list: &CoreParsedFilterList) -> Vec<CoreContentRule> {
    let mut blocking = Vec::new();
    let mut exceptions = Vec::new();
    let mut important = Vec::new();
    let mut document_exceptions = Vec::new();
    for filter in &list.network_filters {
        if filter.is_exception && filter.document_options.contains(&CoreDocumentOption::Document) {
            for url_filter in url_filters(filter) {
                document_exceptions.push(rule(
                    CoreContentRuleTrigger { if_top_url: Some(vec![url_filter]), ..any_url() },
                    "ignore-previous-rules",
                    None,
                ));
            }
        }
        if filter.types == 0 {
            continue;
        }
        let rules = network_rules(filter);
        if filter.is_exception {
            exceptions.extend(rules);
        } else if filter.is_important {
            important.extend(rules);
        } else {
            blocking.extend(rules);
        }
    }
    // A tab's own page always loads; a blocked one would show only an error.
    let page_document = rule(
        CoreContentRuleTrigger {
            resource_type: Some(vec!["document".to_owned()]),
            load_context: Some(vec!["top-frame".to_owned()]),
            ..any_url()
        },
        "ignore-previous-rules",
        None,
    );
    let mut all = blocking;
    all.extend(exceptions);
    all.extend(important);
    all.push(page_document);
    all.extend(hiding_rules(&list.cosmetic_filters));
    all.extend(document_exceptions);
    all
}

fn strings(values: &[String]) -> Json {
    Json::Array(values.iter().map(|value| Json::String(value.clone())).collect())
}

fn rule_json(rule: &CoreContentRule) -> Json {
    let trigger = &rule.trigger;
    let trigger = Object::new()
        .put("url-filter", Json::String(trigger.url_filter.clone()))
        .put_some("url-filter-is-case-sensitive", trigger.is_case_sensitive.map(Json::Bool))
        .put_some("resource-type", trigger.resource_type.as_deref().map(strings))
        .put_some("load-type", trigger.load_type.as_deref().map(strings))
        .put_some("load-context", trigger.load_context.as_deref().map(strings))
        .put_some("if-domain", trigger.if_domain.as_deref().map(strings))
        .put_some("unless-domain", trigger.unless_domain.as_deref().map(strings))
        .put_some("if-top-url", trigger.if_top_url.as_deref().map(strings))
        .build();
    let action = Object::new()
        .put("type", Json::String(rule.action.kind.clone()))
        .put_some("selector", rule.action.selector.clone().map(Json::String))
        .build();
    Object::new().put("trigger", trigger).put("action", action).build()
}

/// The rules as JSON for `WKContentRuleListStore`.
pub fn encoded_json(list: &CoreParsedFilterList) -> String {
    let json = Json::Array(rules(list).iter().map(rule_json).collect());
    json.write(Format { sorted_keys: false, escapes_slashes: false })
        .map_or_else(|_| "[]".to_owned(), |bytes| String::from_utf8(bytes).unwrap_or_else(|_| "[]".to_owned()))
}
