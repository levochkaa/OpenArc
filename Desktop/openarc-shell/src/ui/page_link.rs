//! The address shown and copied in Peek and small windows, and the links copied from tabs.

use gpui::App;

pub(super) fn panel_address(url: &str) -> String {
    use openarc_core::web::display::{host_display_string, url_display_string, url_host};

    if url.is_empty() || url == "about:blank" {
        return String::new();
    }
    url_host(url).map(host_display_string).unwrap_or_else(|| url_display_string(url.to_owned()).unwrap_or_default())
}

fn text(url: &str, markdown_title: Option<&str>) -> Option<String> {
    if url.is_empty() || url == "about:blank" {
        return None;
    }
    let address = openarc_core::web::tracking::remove_tracking_parameters(url.to_owned());
    Some(match markdown_title {
        Some(title) => openarc_core::web::links::markdown_link(title.to_owned(), address),
        None => address,
    })
}

pub(super) fn copy(url: &str, markdown_title: Option<&str>, cx: &mut App) -> bool {
    let Some(link) = text(url, markdown_title) else { return false };
    #[cfg(not(target_os = "macos"))]
    if crate::ui::settings::passwords::set_check_clipboard(&link) {
        return true;
    }
    cx.write_to_clipboard(gpui::ClipboardItem::new_string(link));
    true
}

#[cfg(test)]
mod tests {
    use super::{panel_address, text};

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
    fn blank_panels_leave_the_clipboard_alone() {
        for url in ["", "about:blank"] {
            assert_eq!(text(url, None), None);
            assert_eq!(text(url, Some("Previous")), None);
        }
    }
}
