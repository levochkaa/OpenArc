//! The address shown and copied in Peek and small windows, how a long address is cut, and the links copied from tabs.

use gpui::{App, SharedString, div, prelude::*};

use super::window::page_tools::is_web;

pub(super) fn panel_address(url: &str) -> String {
    use openarc_core::web::display::{host_display_string, url_display_string, url_host};

    if url.is_empty() || url == "about:blank" {
        return String::new();
    }
    url_host(url).map(host_display_string).unwrap_or_else(|| url_display_string(url.to_owned()).unwrap_or_default())
}

/// The part of a shown address through its domain and port: all of it when no path follows.
fn domain_part(address: &str) -> &str {
    let start = address.find("://").map_or(0, |index| index + 3);
    let end = address[start..].find(['/', '?', '#']).map_or(address.len(), |index| start + index);
    &address[..end]
}

/// An address as it goes into a narrow place, and the end that stays when it is still too long.
#[derive(Debug, PartialEq)]
pub(super) struct FittedAddress {
    text: String,
    keeps_end: bool,
}

/// Fit the shown address of `url`. A domain's end names its owner, so a domain alone loses its start. A whole
/// address keeps its start while the domain fits there, else only the domain shows. An address without a site,
/// such as an extension's or a file's, keeps its start.
pub(super) fn fit_address(url: &str, address: String, fits: impl Fn(&str) -> bool) -> FittedAddress {
    if !is_web(url) {
        return FittedAddress { text: address, keeps_end: false };
    }
    let domain = domain_part(&address);
    if domain.len() == address.len() {
        return FittedAddress { text: address, keeps_end: true };
    }
    if fits(&address) || fits(&format!("{domain}…")) {
        return FittedAddress { text: address, keeps_end: false };
    }
    let text = openarc_core::web::display::url_display_string(url.to_owned()).unwrap_or(address);
    FittedAddress { text, keeps_end: true }
}

impl FittedAddress {
    /// A bare text node in a centered flex row can exceed its place and lose both ends, so the label can shrink.
    pub fn label(self) -> gpui::Div {
        let label = div().min_w_0().max_w_full().overflow_hidden().whitespace_nowrap();
        let label = if self.keeps_end { label.text_ellipsis_start() } else { label.text_ellipsis() };
        label.child(SharedString::from(self.text))
    }
}

/// The address of Peek and small windows, `panel_address`, in its place.
pub(super) fn panel_label(url: &str) -> gpui::Div {
    FittedAddress { text: panel_address(url), keeps_end: is_web(url) }.label()
}

pub(super) fn clean_address(url: &str) -> Option<String> {
    if url.is_empty() || url == "about:blank" {
        return None;
    }
    Some(openarc_core::web::tracking::remove_tracking_parameters(url.to_owned()))
}

fn text(url: &str, markdown_title: Option<&str>) -> Option<String> {
    let address = clean_address(url)?;
    Some(match markdown_title {
        Some(title) => openarc_core::web::links::markdown_link(title.to_owned(), address),
        None => address,
    })
}

/// The cleaned links as copied, and whether any address changed. Do not compare the
/// formatted Markdown with a raw URL to decide if tracking parameters were removed.
pub(super) fn link_list(
    links: impl IntoIterator<Item = openarc_core::web::links::CoreTitledLink>,
    markdown: bool,
) -> Option<(String, bool)> {
    let mut cleaned = false;
    let links: Vec<_> = links
        .into_iter()
        .filter_map(|mut link| {
            let address = clean_address(&link.url_string)?;
            cleaned |= address != link.url_string;
            link.url_string = address;
            Some(link)
        })
        .collect();
    if links.is_empty() {
        return None;
    }
    let text = if markdown {
        openarc_core::web::links::markdown_link_list(links)
    } else {
        links.into_iter().map(|link| link.url_string).collect::<Vec<_>>().join("\n")
    };
    Some((text, cleaned))
}

pub(super) fn copy(url: &str, markdown_title: Option<&str>, cx: &mut App) -> bool {
    let Some(link) = text(url, markdown_title) else { return false };
    copy_plain(link, cx);
    true
}

/// Keep a published link accessible even if the pasteboard refuses it.
pub(super) fn copy_shared_link(url: &str, cx: &mut App) -> bool {
    #[cfg(target_os = "macos")]
    {
        if !openarc_native::settings::copy_link(url) {
            use crate::ui::settings::t;
            super::dialogs::alert_then(
                cx,
                &t("browser.toast.link_copy_failed"),
                url,
                &[&t("browser.js_dialog.ok")],
                |_, _| {},
            );
            return false;
        }
    }
    #[cfg(not(target_os = "macos"))]
    copy_plain(url.to_owned(), cx);
    true
}

/// A link returned by the sharing service must be copied verbatim. On macOS BrowserMain
/// redirects the isolated test process to its own named pasteboard.
pub(super) fn copy_plain(link: String, cx: &mut App) {
    // A check's copy pastes from what it keeps. On the Mac it also has a pasteboard of its own, which checks read.
    if crate::ui::settings::passwords::set_check_clipboard(&link) && cfg!(not(target_os = "macos")) {
        return;
    }
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
}

#[cfg(test)]
mod tests {
    use super::{FittedAddress, fit_address, panel_address, panel_label, text};
    use gpui::Styled as _;

    #[test]
    fn narrow_panels_keep_the_end_of_a_domain_and_the_start_of_other_addresses() {
        let overflow = |url: &str| {
            let mut label = panel_label(url);
            let style = label.text_style();
            assert_eq!(style.white_space, Some(gpui::WhiteSpace::Nowrap));
            style.text_overflow.clone()
        };
        assert!(matches!(
            overflow("https://openarc-parity.localhost/blue.html"),
            Some(gpui::TextOverflow::TruncateStart(mark)) if mark.as_ref() == "…"
        ));
        for url in ["file:///tmp/A.html", "chrome-extension://abcdef/options.html"] {
            assert!(matches!(overflow(url), Some(gpui::TextOverflow::Truncate(mark)) if mark.as_ref() == "…"));
        }
    }

    #[test]
    fn a_long_address_keeps_what_names_its_page() {
        let fit = |url: &str, address: &str, room: usize| {
            fit_address(url, address.to_owned(), |text| text.chars().count() <= room)
        };
        let fitted = |text: &str, keeps_end| FittedAddress { text: text.to_owned(), keeps_end };
        // The domain alone, with its port.
        assert_eq!(fit("https://a.example.com/x", "a.example.com", 5), fitted("a.example.com", true));
        assert_eq!(fit("http://localhost:3000/x", "localhost:3000", 5), fitted("localhost:3000", true));
        // The whole address: its start while the domain and the mark fit, else the domain.
        let full = "https://a.example.com/x/y?z";
        assert_eq!(fit(full, full, 27), fitted(full, false));
        assert_eq!(fit(full, full, 22), fitted(full, false));
        assert_eq!(fit(full, full, 21), fitted("a.example.com", true));
        assert_eq!(fit("HTTPS://a.example.com?z", "HTTPS://a.example.com?z", 5), fitted("a.example.com", true));
        // A name before the domain cannot pass for it.
        let posing = "https://bank.example@evil.test/login";
        assert_eq!(fit(posing, posing, 24), fitted("evil.test", true));
        // No site.
        for url in ["chrome-extension://abcdef/pages/options.html", "file:///tmp/A.html", "about:blank", ""] {
            assert_eq!(fit(url, url, 5), fitted(url, false));
        }
    }

    #[test]
    fn panel_titles_use_the_host_or_the_address_of_a_hostless_page() {
        assert_eq!(panel_address("http://[::1]:47731/A.html"), "::1");
        assert_eq!(panel_address("https://www.example.test:8443/path"), "example.test");
        assert_eq!(panel_address("file:///tmp/A.html"), "file:///tmp/A.html");
        assert_eq!(panel_address("about:blank"), "");
    }

    #[test]
    fn both_formats_keep_the_query_and_fragment_but_drop_tracking() {
        let url = "https://child.test/(one)?utm_source=test&keep=2#ok";
        assert_eq!(text(url, None).as_deref(), Some("https://child.test/(one)?keep=2#ok"));
        assert_eq!(
            text(url, Some("Page [one]")).as_deref(),
            Some(r"[Page \[one\]](https://child.test/%28one%29?keep=2#ok)")
        );
        assert_eq!(
            text("https://child.test/?gclid=a", Some("")).as_deref(),
            Some("[https://child.test/](https://child.test/)")
        );
    }

    #[test]
    fn markdown_uses_the_requested_pane_even_when_it_is_not_selected() {
        let mut session = crate::session::Session::new(None);
        let source = session.open_page_tab("https://b.example/(x)?utm_source=test", true);
        let shown = session.open_page_tab("https://c.example/", true);
        session.open_in_split(&shown, &source).unwrap();
        session.set_user_title(&source, "A [link]");
        let pane = session.tab(&source).unwrap();
        assert_eq!(
            text(pane.url(), Some(&pane.display_title())).as_deref(),
            Some(r"[A \[link\]](https://b.example/%28x%29)")
        );
        assert_eq!(session.shown_tab().unwrap().id(), shown);
    }

    #[test]
    fn copying_a_folder_distinguishes_cleaned_links_from_markdown_formatting() {
        use openarc_core::web::links::CoreTitledLink;
        let link = |url: &str| CoreTitledLink { title: "Title".into(), url_string: url.into() };
        let links = [link("https://a.test/"), link("about:blank"), link("https://b.test/?utm_source=test")];
        assert_eq!(super::link_list(links, false), Some(("https://a.test/\nhttps://b.test/".into(), true)));
        assert_eq!(
            super::link_list([link("https://a.test/")], true),
            Some(("- [Title](https://a.test/)".into(), false))
        );
        assert_eq!(super::link_list([link("")], true), None);
    }

    #[test]
    fn blank_panels_leave_the_clipboard_alone() {
        for url in ["", "about:blank"] {
            assert_eq!(text(url, None), None);
            assert_eq!(text(url, Some("Previous")), None);
        }
    }
}
