//! A page the assistant shows with `show_html` (`BrowserChatHTMLDocument`): a policy first in its head, so it has
//! no network but scripts, styles and fonts from a few CDNs and images over https, and the file it is kept in.

/// Where its scripts, styles and fonts may come from.
pub const ALLOWED_SOURCES: [&str; 3] =
    ["https://cdn.jsdelivr.net", "https://unpkg.com", "https://cdnjs.cloudflare.com"];

pub fn content_security_policy() -> String {
    let sources = ALLOWED_SOURCES.join(" ");
    [
        "default-src 'none'".to_owned(),
        format!("script-src 'unsafe-inline' 'unsafe-eval' {sources}"),
        format!("style-src 'unsafe-inline' {sources} https://fonts.googleapis.com"),
        format!("font-src data: {sources} https://fonts.gstatic.com"),
        "img-src data: blob: https:".to_owned(),
        "media-src data: blob:".to_owned(),
        "connect-src 'none'".to_owned(),
        "frame-src 'none'".to_owned(),
        "form-action 'none'".to_owned(),
        "base-uri 'none'".to_owned(),
    ]
    .join("; ")
}

/// The end of the first `<tag …>` in `html`, case aside.
fn after_tag(html: &str, tag: &str) -> Option<usize> {
    let lower = html.to_ascii_lowercase();
    let mut from = 0;
    while let Some(found) = lower[from..].find(&format!("<{tag}")) {
        let start = from + found;
        let next = lower[start + tag.len() + 1..].chars().next();
        // `<head>` or `<head …>`, not `<header>`.
        if matches!(next, Some('>' | ' ' | '\t' | '\n' | '\r')) {
            return lower[start..].find('>').map(|end| start + end + 1);
        }
        from = start + 1;
    }
    None
}

/// `html` with the policy and base styles first in its head; a fragment becomes the body of a whole document.
pub fn prepared(html: &str) -> String {
    let head = format!(
        "<meta charset=\"utf-8\">\n<meta http-equiv=\"Content-Security-Policy\" content=\"{}\">\n<meta name=\"color-scheme\" \
         content=\"light dark\">\n<style>html,body{{margin:0;background:transparent;font:13px -apple-system,system-ui,\
         sans-serif;color:CanvasText}}body{{padding:4px 12px 12px}}</style>\n",
        content_security_policy()
    );
    // The policy goes before anything of the page's own, so no script or meta of its runs first.
    if let Some(at) = after_tag(html, "head") {
        return format!("{}{head}{}", &html[..at], &html[at..]);
    }
    if let Some(at) = after_tag(html, "html") {
        return format!("{}<head>{head}</head>{}", &html[..at], &html[at..]);
    }
    format!("<!doctype html><html><head>{head}</head><body>{html}</body></html>")
}

/// A file name for the page, from its title: "Chat.html" without one.
pub fn file_name(title: &str) -> String {
    let cleaned: String =
        title.chars().filter(|char| char.is_alphanumeric() || matches!(char, ' ' | '-' | '_')).collect();
    let cleaned = cleaned.trim();
    let name = if cleaned.is_empty() { "Chat".to_owned() } else { cleaned.chars().take(60).collect() };
    format!("{name}.html")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_policy_comes_first() {
        let page = prepared("<!doctype html><HTML><Head class=x><script>1</script></head><body>hi</body></html>");
        let policy = page.find("Content-Security-Policy").unwrap();
        assert!(policy < page.find("<script>").unwrap());
        assert!(page.starts_with("<!doctype html><HTML><Head class=x><meta charset"));
        let headless = prepared("<html><body><header>x</header></body></html>");
        assert!(headless.starts_with("<html><head><meta charset"), "{headless}");
        let fragment = prepared("<p>x</p>");
        assert!(
            fragment.starts_with("<!doctype html><html><head>") && fragment.ends_with("<body><p>x</p></body></html>")
        );
        assert!(content_security_policy().contains("connect-src 'none'"));
    }

    #[test]
    fn files_are_named_by_the_title() {
        assert_eq!(file_name("Sales / 2026: chart"), "Sales  2026 chart.html");
        assert_eq!(file_name("  "), "Chat.html");
    }
}
