//! Chrome can select a tab only once its profile has supplied the WebContents and GPUI has shown its view.

use super::PageId;

#[derive(Default)]
pub(super) struct ChromeTab {
    rendered: Option<PageId>,
}

impl ChromeTab {
    /// A profile can finish opening after the first frame. Its page now has contents.
    pub(super) fn loading(&mut self, page: PageId) {
        if self.rendered == Some(page) {
            self.rendered = None;
        }
    }

    /// Only the selected tab, once per change, even when several panes are visible.
    pub(super) fn render(&mut self, selected: Option<PageId>) -> Option<PageId> {
        let previous = std::mem::replace(&mut self.rendered, selected);
        selected.filter(|_| previous != selected)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_profile_that_opens_after_the_first_frame_retries_its_selected_tab() {
        let mut tab = ChromeTab::default();
        assert_eq!(tab.render(Some(1)), Some(1));
        assert_eq!(tab.render(Some(1)), None);
        tab.loading(2);
        assert_eq!(tab.render(Some(1)), None);
        tab.loading(1);
        assert_eq!(tab.render(Some(1)), Some(1));
        assert_eq!(tab.render(Some(1)), None);
    }

    #[test]
    fn a_private_page_loaded_before_layout_is_selected_after_its_first_frame() {
        let mut tab = ChromeTab::default();
        tab.loading(3);
        assert_eq!(tab.render(Some(3)), Some(3));
        tab.loading(3);
        assert_eq!(tab.render(Some(4)), Some(4));
        assert_eq!(tab.render(None), None);
        assert_eq!(tab.render(Some(4)), Some(4));
    }
}
