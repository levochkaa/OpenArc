//! Fast static HTML content extraction for `openarc read <url...>`.
//! Produces the same structured outline as `agent_page_read.js` without opening a browser tab or fetching media,
//! and signals `needs_browser` when a page appears to require JavaScript rendering.

use std::collections::HashSet;

use url::Url;

/// The extracted text of a fetched HTML document.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAgentHtmlExtract {
    pub title: String,
    pub text: String,
    /// True when the page looks like a JS-rendered shell or meta-refresh and should be loaded in a browser tab.
    pub needs_browser: bool,
}

const SKIPPED_TAGS: [&str; 9] =
    ["script", "style", "noscript", "template", "svg", "canvas", "iframe", "head", "select"];
const VOID_TAGS: [&str; 14] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source", "track", "wbr"];
const BLOCK_TAGS: [&str; 22] = [
    "p",
    "div",
    "section",
    "article",
    "main",
    "header",
    "footer",
    "aside",
    "nav",
    "form",
    "fieldset",
    "figure",
    "figcaption",
    "blockquote",
    "pre",
    "dl",
    "dt",
    "dd",
    "address",
    "details",
    "summary",
    "ul",
];
const RAW_TEXT_TAGS: [&str; 4] = ["script", "style", "title", "textarea"];

#[derive(Debug)]
pub(crate) enum HtmlNode {
    Element { tag: String, attrs: Vec<(String, String)>, children: Vec<HtmlNode> },
    Text(String),
}

impl HtmlNode {
    pub(crate) fn attr(&self, name: &str) -> Option<&str> {
        let Self::Element { attrs, .. } = self else { return None };
        attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    fn has_attr(&self, name: &str) -> bool {
        let Self::Element { attrs, .. } = self else { return false };
        attrs.iter().any(|(k, _)| k.eq_ignore_ascii_case(name))
    }

    pub(crate) fn is_hidden(&self) -> bool {
        let Self::Element { .. } = self else { return false };
        if self.has_attr("hidden") {
            return true;
        }
        if self.attr("aria-hidden").is_some_and(|v| v.eq_ignore_ascii_case("true")) {
            return true;
        }
        if let Some(style) = self.attr("style") {
            let compact: String =
                style.chars().filter(|c| !c.is_ascii_whitespace()).map(|c| c.to_ascii_lowercase()).collect();
            if compact.contains("display:none")
                || compact.contains("visibility:hidden")
                || compact.contains("opacity:0;")
                || compact.ends_with("opacity:0")
            {
                return true;
            }
        }
        false
    }
}

fn decode_entities(input: &str) -> String {
    if !input.contains('&') {
        return input.to_owned();
    }
    let mut out = String::with_capacity(input.len());
    let bytes = input.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&'
            && let Some(semi) = input[i + 1..].find(';')
            && semi > 0
            && semi <= 12
        {
            let entity = &input[i + 1..i + 1 + semi];
            let decoded = match entity {
                "amp" => Some("&".to_owned()),
                "lt" => Some("<".to_owned()),
                "gt" => Some(">".to_owned()),
                "quot" => Some("\"".to_owned()),
                "apos" => Some("'".to_owned()),
                "nbsp" => Some(" ".to_owned()),
                "ndash" => Some("–".to_owned()),
                "mdash" => Some("—".to_owned()),
                "hellip" => Some("…".to_owned()),
                "copy" => Some("©".to_owned()),
                "reg" => Some("®".to_owned()),
                "trade" => Some("™".to_owned()),
                "euro" => Some("€".to_owned()),
                "pound" => Some("£".to_owned()),
                "yen" => Some("¥".to_owned()),
                "middot" => Some("·".to_owned()),
                "bull" => Some("•".to_owned()),
                "laquo" => Some("«".to_owned()),
                "raquo" => Some("»".to_owned()),
                "lsquo" => Some("‘".to_owned()),
                "rsquo" => Some("’".to_owned()),
                "ldquo" => Some("“".to_owned()),
                "rdquo" => Some("”".to_owned()),
                _ if entity.starts_with("#x") || entity.starts_with("#X") => {
                    u32::from_str_radix(&entity[2..], 16).ok().and_then(char::from_u32).map(|c| c.to_string())
                }
                _ if entity.starts_with('#') => {
                    entity[1..].parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push_str(&ch);
                i += semi + 2;
                continue;
            }
        }
        let ch = input[i..].chars().next().unwrap_or('\0');
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = true;
    for ch in text.chars() {
        if ch.is_whitespace() {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(ch);
            in_space = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

struct ParseMeta {
    has_script: bool,
    has_meta_refresh: bool,
    has_spa_mount: bool,
}

pub(crate) fn fragment(html: &str) -> Vec<HtmlNode> {
    parse_html(html).0
}

fn parse_html(html: &str) -> (Vec<HtmlNode>, ParseMeta) {
    let mut stack: Vec<(String, Vec<(String, String)>, Vec<HtmlNode>)> = vec![(String::new(), Vec::new(), Vec::new())];
    let mut meta = ParseMeta { has_script: false, has_meta_refresh: false, has_spa_mount: false };
    let bytes = html.as_bytes();
    let len = bytes.len();
    let mut i = 0;

    while i < len {
        if bytes[i] != b'<' {
            let start = i;
            while i < len && bytes[i] != b'<' {
                i += 1;
            }
            let text = decode_entities(&html[start..i]);
            if let Some(top) = stack.last_mut() {
                top.2.push(HtmlNode::Text(text));
            }
            continue;
        }

        // Comment
        if html[i..].starts_with("<!--") {
            if let Some(end) = html[i + 4..].find("-->") {
                i = i + 4 + end + 3;
            } else {
                break;
            }
            continue;
        }
        // Doctype / processing instruction
        if html[i..].starts_with("<!") || html[i..].starts_with("<?") {
            if let Some(end) = html[i + 2..].find('>') {
                i = i + 2 + end + 1;
            } else {
                break;
            }
            continue;
        }

        // Closing tag
        if i + 1 < len && bytes[i + 1] == b'/' {
            let start = i + 2;
            let mut end = start;
            while end < len && bytes[end] != b'>' {
                end += 1;
            }
            let tag = html[start..end].trim().to_ascii_lowercase();
            i = (end + 1).min(len);
            // Pop matching open tag if it's on the stack (not root).
            if let Some(pos) = stack.iter().rposition(|(t, _, _)| *t == tag)
                && pos > 0
            {
                while stack.len() > pos {
                    let (open_tag, attrs, children) = stack.pop().unwrap();
                    if let Some(parent) = stack.last_mut() {
                        parent.2.push(HtmlNode::Element { tag: open_tag, attrs, children });
                    }
                }
            }
            continue;
        }

        // Opening tag
        let tag_start = i + 1;
        let mut cursor = tag_start;
        while cursor < len && (bytes[cursor].is_ascii_alphanumeric() || bytes[cursor] == b'-' || bytes[cursor] == b':')
        {
            cursor += 1;
        }
        if cursor == tag_start {
            if let Some(top) = stack.last_mut() {
                top.2.push(HtmlNode::Text("<".to_owned()));
            }
            i += 1;
            continue;
        }
        let tag = html[tag_start..cursor].to_ascii_lowercase();
        let mut attrs = Vec::new();
        let mut self_closing = false;

        while cursor < len {
            while cursor < len && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            if cursor >= len {
                break;
            }
            if bytes[cursor] == b'>' {
                cursor += 1;
                break;
            }
            if bytes[cursor] == b'/' && cursor + 1 < len && bytes[cursor + 1] == b'>' {
                self_closing = true;
                cursor += 2;
                break;
            }
            let name_start = cursor;
            while cursor < len
                && !bytes[cursor].is_ascii_whitespace()
                && bytes[cursor] != b'='
                && bytes[cursor] != b'>'
                && bytes[cursor] != b'/'
            {
                cursor += 1;
            }
            let name = html[name_start..cursor].to_ascii_lowercase();
            while cursor < len && bytes[cursor].is_ascii_whitespace() {
                cursor += 1;
            }
            let value = if cursor < len && bytes[cursor] == b'=' {
                cursor += 1;
                while cursor < len && bytes[cursor].is_ascii_whitespace() {
                    cursor += 1;
                }
                if cursor < len && (bytes[cursor] == b'"' || bytes[cursor] == b'\'') {
                    let quote = bytes[cursor];
                    cursor += 1;
                    let val_start = cursor;
                    while cursor < len && bytes[cursor] != quote {
                        cursor += 1;
                    }
                    let val = decode_entities(&html[val_start..cursor]);
                    if cursor < len {
                        cursor += 1;
                    }
                    val
                } else {
                    let val_start = cursor;
                    while cursor < len && !bytes[cursor].is_ascii_whitespace() && bytes[cursor] != b'>' {
                        cursor += 1;
                    }
                    decode_entities(&html[val_start..cursor])
                }
            } else {
                String::new()
            };
            if !name.is_empty() {
                attrs.push((name, value));
            }
        }
        i = cursor;

        if tag == "script" {
            meta.has_script = true;
        }
        if tag == "meta" && attrs.iter().any(|(k, v)| k == "http-equiv" && v.eq_ignore_ascii_case("refresh")) {
            meta.has_meta_refresh = true;
        }
        if tag == "div"
            && attrs
                .iter()
                .any(|(k, v)| k == "id" && matches!(v.as_str(), "root" | "app" | "__next" | "__nuxt" | "svelte"))
        {
            meta.has_spa_mount = true;
        }

        let is_void = self_closing || VOID_TAGS.contains(&tag.as_str());
        if !is_void && RAW_TEXT_TAGS.contains(&tag.as_str()) {
            let close_needle = format!("</{tag}");
            let rest_lower = html[i..].to_ascii_lowercase();
            let (raw_text, next_i) = if let Some(pos) = rest_lower.find(&close_needle) {
                let raw = &html[i..i + pos];
                let after = i + pos + close_needle.len();
                let end = html[after..].find('>').map_or(len, |gt| after + gt + 1);
                (raw, end)
            } else {
                (&html[i..], len)
            };
            let children = if tag == "title" { vec![HtmlNode::Text(decode_entities(raw_text))] } else { Vec::new() };
            if let Some(parent) = stack.last_mut() {
                parent.2.push(HtmlNode::Element { tag, attrs, children });
            }
            i = next_i;
            continue;
        }

        if is_void {
            if let Some(parent) = stack.last_mut() {
                parent.2.push(HtmlNode::Element { tag, attrs, children: Vec::new() });
            }
        } else {
            // Auto-close unclosed <li>, <p>, <tr>, <td>, <th> when sibling starts
            if matches!(tag.as_str(), "li" | "tr" | "td" | "th")
                && stack.last().is_some_and(|(top_tag, _, _)| top_tag == &tag)
            {
                let (open_tag, open_attrs, children) = stack.pop().unwrap();
                if let Some(parent) = stack.last_mut() {
                    parent.2.push(HtmlNode::Element { tag: open_tag, attrs: open_attrs, children });
                }
            }
            stack.push((tag, attrs, Vec::new()));
        }
    }

    while stack.len() > 1 {
        let (open_tag, attrs, children) = stack.pop().unwrap();
        if let Some(parent) = stack.last_mut() {
            parent.2.push(HtmlNode::Element { tag: open_tag, attrs, children });
        }
    }
    (stack.pop().map(|(_, _, c)| c).unwrap_or_default(), meta)
}

fn visible_text(node: &HtmlNode, out: &mut String) {
    match node {
        HtmlNode::Text(t) => {
            out.push_str(t);
            out.push(' ');
        }
        HtmlNode::Element { tag, children, .. } => {
            if SKIPPED_TAGS.contains(&tag.as_str()) || node.is_hidden() {
                return;
            }
            for child in children {
                visible_text(child, out);
            }
        }
    }
}

fn plain_text(node: &HtmlNode) -> String {
    let mut buf = String::new();
    visible_text(node, &mut buf);
    clean(&buf)
}

fn find_title(nodes: &[HtmlNode]) -> Option<String> {
    for node in nodes {
        if let HtmlNode::Element { tag, children, .. } = node {
            if tag == "title" {
                let mut raw = String::new();
                for child in children {
                    if let HtmlNode::Text(t) = child {
                        raw.push_str(t);
                    }
                }
                let t = clean(&raw);
                if !t.is_empty() {
                    return Some(t);
                }
            }
            if let Some(found) = find_title(children) {
                return Some(found);
            }
        }
    }
    None
}

fn find_body(nodes: &[HtmlNode]) -> Option<&HtmlNode> {
    for node in nodes {
        if let HtmlNode::Element { tag, children, .. } = node {
            if tag == "body" {
                return Some(node);
            }
            if let Some(found) = find_body(children) {
                return Some(found);
            }
        }
    }
    None
}

fn collect_main_candidates<'a>(node: &'a HtmlNode, out: &mut Vec<&'a HtmlNode>) {
    let HtmlNode::Element { tag, children, .. } = node else { return };
    if SKIPPED_TAGS.contains(&tag.as_str()) || node.is_hidden() {
        return;
    }
    if matches!(tag.as_str(), "main" | "article") || node.attr("role").is_some_and(|r| r.eq_ignore_ascii_case("main")) {
        out.push(node);
    }
    for child in children {
        collect_main_candidates(child, out);
    }
}

fn count_links_and_text(node: &HtmlNode) -> (usize, usize) {
    match node {
        HtmlNode::Text(_) => (0, 0),
        HtmlNode::Element { tag, children, .. } => {
            if SKIPPED_TAGS.contains(&tag.as_str()) || node.is_hidden() {
                return (0, 0);
            }
            if tag == "a" && node.has_attr("href") {
                return (1, plain_text(node).chars().count());
            }
            let mut count = 0;
            let mut len = 0;
            for child in children {
                let (c, l) = count_links_and_text(child);
                count += c;
                len += l;
            }
            (count, len)
        }
    }
}

fn is_menu(node: &HtmlNode) -> bool {
    let HtmlNode::Element { tag, .. } = node else { return false };
    if !matches!(tag.as_str(), "nav" | "header" | "footer" | "aside")
        && !node.attr("role").is_some_and(|r| r.eq_ignore_ascii_case("navigation"))
    {
        return false;
    }
    let (links, linked_len) = count_links_and_text(node);
    let total_len = plain_text(node).chars().count();
    links >= 5 && linked_len * 10 >= total_len * 6
}

fn collect_table_rows<'a>(node: &'a HtmlNode, rows: &mut Vec<&'a HtmlNode>) {
    let HtmlNode::Element { tag, children, .. } = node else { return };
    if node.is_hidden() {
        return;
    }
    if tag == "tr" {
        rows.push(node);
        return;
    }
    for child in children {
        collect_table_rows(child, rows);
    }
}

fn find_pagination_scope(body_text: &str) -> Option<String> {
    // Match patterns like "1–20 of 340" or "1-20 of 340" or "1–20 из 340"
    let tokens: Vec<&str> = body_text.split_whitespace().collect();
    let is_num = |s: &str| {
        let s = s.trim_end_matches(['.', ',', ';', ')']);
        !s.is_empty()
            && s.chars().all(|c| c.is_ascii_digit() || c == ',' || c == '.')
            && s.chars().any(|c| c.is_ascii_digit())
    };
    for idx in 0..tokens.len() {
        let token = tokens[idx];
        // Case 1: "1–20" "of" "340"
        if let Some((left, right)) = token.split_once('–').or_else(|| token.split_once('-'))
            && is_num(left)
            && is_num(right)
            && idx + 2 < tokens.len()
            && matches!(tokens[idx + 1].to_lowercase().as_str(), "of" | "из")
            && is_num(tokens[idx + 2])
        {
            let total = tokens[idx + 2].trim_end_matches(['.', ',', ';', ')']);
            return Some(format!("{token} {} {total}", tokens[idx + 1]));
        }
        // Case 2: "1" "–" "20" "of" "340"
        if is_num(token)
            && idx + 4 < tokens.len()
            && matches!(tokens[idx + 1], "–" | "-")
            && is_num(tokens[idx + 2])
            && matches!(tokens[idx + 3].to_lowercase().as_str(), "of" | "из")
            && is_num(tokens[idx + 4])
        {
            let total = tokens[idx + 4].trim_end_matches(['.', ',', ';', ')']);
            return Some(format!("{token} {} {} {} {total}", tokens[idx + 1], tokens[idx + 2], tokens[idx + 3]));
        }
    }
    None
}

struct Writer {
    base: Option<Url>,
    with_links: bool,
    maximum: usize,
    lines: Vec<String>,
    line: String,
    length: usize,
    block_set: HashSet<&'static str>,
    root_ptr: *const HtmlNode,
}

impl Writer {
    fn flush(&mut self) {
        let text = clean(&self.line);
        if !text.is_empty() {
            self.length += text.chars().count() + 1;
            self.lines.push(text);
        }
        self.line.clear();
    }

    fn resolve_href(&self, href: &str) -> String {
        if let Some(base) = &self.base
            && let Ok(joined) = base.join(href)
        {
            return joined.to_string();
        }
        href.to_owned()
    }

    fn visit_children(&mut self, children: &[HtmlNode]) {
        for child in children {
            if self.length >= self.maximum {
                return;
            }
            match child {
                HtmlNode::Text(t) => self.line.push_str(t),
                HtmlNode::Element { tag, children: grand, .. } => {
                    if SKIPPED_TAGS.contains(&tag.as_str()) || child.is_hidden() {
                        continue;
                    }
                    if !std::ptr::eq(child, self.root_ptr) && is_menu(child) {
                        self.flush();
                        let name = child
                            .attr("aria-label")
                            .map(clean)
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| tag.clone());
                        let (links, _) = count_links_and_text(child);
                        let note = format!("[{name}: {links} links hidden]");
                        self.length += note.chars().count() + 1;
                        self.lines.push(note);
                        continue;
                    }
                    if tag.len() == 2 && tag.starts_with('h') && matches!(tag.as_bytes()[1], b'1'..=b'6') {
                        let level = (tag.as_bytes()[1] - b'0') as usize;
                        self.flush();
                        let heading = plain_text(child);
                        if !heading.is_empty() {
                            self.line.push_str(&"#".repeat(level));
                            self.line.push(' ');
                            self.line.push_str(&heading);
                            self.flush();
                        }
                        continue;
                    }
                    if tag == "table" {
                        self.flush();
                        let mut rows = Vec::new();
                        collect_table_rows(child, &mut rows);
                        for row in rows {
                            if self.length >= self.maximum {
                                return;
                            }
                            let HtmlNode::Element { children: cells, .. } = row else { continue };
                            let vals: Vec<String> = cells
                                .iter()
                                .filter(|c| matches!(c, HtmlNode::Element { tag, .. } if tag == "td" || tag == "th"))
                                .map(|c| plain_text(c).replace('|', "/"))
                                .collect();
                            if vals.iter().any(|v| !v.is_empty()) {
                                let row_line = format!("| {} |", vals.join(" | "));
                                self.length += row_line.chars().count() + 1;
                                self.lines.push(row_line);
                            }
                        }
                        continue;
                    }
                    if tag == "a" {
                        let text = {
                            let inner = plain_text(child);
                            if !inner.is_empty() {
                                inner
                            } else {
                                child.attr("aria-label").or_else(|| child.attr("title")).map(clean).unwrap_or_default()
                            }
                        };
                        let href = child.attr("href");
                        if self.with_links
                            && let Some(href) = href
                            && !href.trim().to_ascii_lowercase().starts_with("javascript:")
                            && !text.is_empty()
                        {
                            let resolved = self.resolve_href(href);
                            self.line.push(' ');
                            self.line.push_str(&format!("[{text}]({resolved})"));
                            self.line.push(' ');
                        } else if !text.is_empty() {
                            self.line.push(' ');
                            self.line.push_str(&text);
                            self.line.push(' ');
                        }
                        continue;
                    }
                    if tag == "img" {
                        if let Some(alt) = child.attr("alt").map(clean).filter(|s| !s.is_empty()) {
                            self.line.push_str(&format!(" [image: {alt}] "));
                        }
                        continue;
                    }
                    if tag == "br" {
                        self.flush();
                        continue;
                    }
                    if tag == "li" {
                        self.flush();
                        self.line.push_str("- ");
                        self.visit_children(grand);
                        self.flush();
                        continue;
                    }
                    if matches!(tag.as_str(), "input" | "textarea" | "button") {
                        let label = child
                            .attr("aria-label")
                            .or_else(|| child.attr("placeholder"))
                            .map(clean)
                            .filter(|s| !s.is_empty())
                            .or_else(|| {
                                if tag == "button" { Some(plain_text(child)).filter(|s| !s.is_empty()) } else { None }
                            });
                        if let Some(label) = label {
                            let kind = if tag == "button" { "button" } else { "field" };
                            self.line.push_str(&format!(" [{kind}: {label}] "));
                        }
                        continue;
                    }
                    let block = self.block_set.contains(tag.as_str()) || tag == "ol";
                    if block {
                        self.flush();
                    }
                    self.visit_children(grand);
                    if block {
                        self.flush();
                    }
                }
            }
        }
    }
}

/// Extracts main readable text from raw HTML without opening a browser tab.
#[uniffi::export(name = "core_agent_extract_html")]
pub fn extract_html(html: String, base_url: String, with_links: bool, maximum: u32) -> CoreAgentHtmlExtract {
    let (nodes, meta) = parse_html(&html);
    let title = find_title(&nodes).unwrap_or_default();
    let root_wrapper = HtmlNode::Element { tag: "body".into(), attrs: Vec::new(), children: nodes };
    let body = find_body(match &root_wrapper {
        HtmlNode::Element { children, .. } => children,
        _ => &[],
    })
    .unwrap_or(&root_wrapper);

    let body_text = plain_text(body);
    let body_len = body_text.chars().count();

    let mut candidates = Vec::new();
    collect_main_candidates(body, &mut candidates);
    let best_main = candidates.into_iter().max_by_key(|node| plain_text(node).chars().count());
    let root = match best_main {
        Some(main) if plain_text(main).chars().count() * 10 > body_len * 3 => main,
        _ => body,
    };

    let limit = maximum as usize;
    let mut writer = Writer {
        base: Url::parse(&base_url).ok(),
        with_links,
        maximum: limit,
        lines: Vec::new(),
        line: String::new(),
        length: 0,
        block_set: BLOCK_TAGS.into_iter().collect(),
        root_ptr: root as *const HtmlNode,
    };
    if let HtmlNode::Element { children, .. } = root {
        writer.visit_children(children);
    }
    writer.flush();

    let joined = writer.lines.join("\n");
    let char_count = joined.chars().count();
    let cut = if char_count > limit {
        let prefix: String = joined.chars().take(limit).collect();
        format!("{prefix}\n… the page goes on; `read --full` prints more.")
    } else {
        joined
    };
    let text = match find_pagination_scope(&body_text) {
        Some(scope) => format!("scope: the page shows {scope}\n{cut}"),
        None => cut,
    };

    let lower = text.to_ascii_lowercase();
    let js_warning = lower.contains("enable javascript")
        || lower.contains("javascript is required")
        || lower.contains("turn on javascript");
    let needs_browser = meta.has_meta_refresh
        || js_warning
        || (meta.has_script && char_count < 20)
        || (meta.has_spa_mount && meta.has_script && char_count < 120);

    CoreAgentHtmlExtract { title, text, needs_browser }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_smoke_read_fixture() {
        let html = r#"<!doctype html>
<html lang="en">
<head><meta charset="utf-8"><title>Smoke Read</title></head>
<body>
<nav aria-label="Site">
  <a href="/a">Home</a> <a href="/b">Shop</a> <a href="/c">Deals</a> <a href="/d">Help</a> <a href="/e">Blog</a>
  <a href="/f">Account</a>
</nav>
<main>
  <h1>Results</h1>
  <p>Showing 1–20 of 340 lamps.</p>
  <ul><li>Brass desk lamp</li><li>Paper floor lamp</li></ul>
  <table>
    <tr><th>Name</th><th>Price</th></tr>
    <tr><td>Brass desk lamp</td><td>$40</td></tr>
  </table>
  <p>Read the <a href="/guide">buying guide</a> first.</p>
  <p style="display:none">Hidden text</p>
</main>
</body>
</html>"#;
        let out = extract_html(html.into(), "http://127.0.0.1:8080/read.html".into(), true, 40_000);
        assert_eq!(out.title, "Smoke Read");
        assert!(!out.needs_browser);
        assert!(out.text.contains("scope: the page shows 1–20 of 340"), "{}", out.text);
        assert!(out.text.contains("# Results"), "{}", out.text);
        assert!(out.text.contains("- Brass desk lamp"), "{}", out.text);
        assert!(out.text.contains("| Name | Price |"), "{}", out.text);
        assert!(out.text.contains("| Brass desk lamp | $40 |"), "{}", out.text);
        assert!(out.text.contains("[buying guide](http://127.0.0.1:8080/guide)"), "{}", out.text);
        assert!(!out.text.contains("Hidden text"), "{}", out.text);
        assert!(!out.text.contains("Shop"), "{}", out.text);
    }

    #[test]
    fn flags_empty_spa_shell_for_browser_fallback() {
        let html = r#"<!doctype html><html><head><title>App</title></head><body><div id="root"></div><script src="/bundle.js"></script></body></html>"#;
        let out = extract_html(html.into(), "https://app.example.com/".into(), false, 40_000);
        assert!(out.needs_browser);
    }
}
