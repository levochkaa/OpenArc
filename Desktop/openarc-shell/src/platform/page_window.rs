//! A page's own window on Windows and X11. It stays as large as the browser window, and the holder around it cuts it to
//! the page's frame, so while one edge of the frame moves the window does not: what the page drew stands still, and
//! the engine shows the page at its new size only once the page has drawn it (`page_set_frame` in `openarc_embed.h`).

/// A rectangle in device pixels: left, top, width, height.
pub type Rect = (i32, i32, i32, i32);

/// Where the page lies in its own window, and that window's size.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageWindow {
    frame: Rect,
    /// The page's left and top in its window.
    pub inset: (i32, i32),
    /// The window's size.
    pub size: (i32, i32),
}

impl PageWindow {
    /// The page laid out at `frame` in a browser window of `window`'s size, after `before`.
    pub fn next(before: Option<Self>, frame: Rect, window: (i32, i32)) -> Self {
        let (left, top, width, height) = frame;
        let size = (window.0.max(width), window.1.max(height));
        let before = before.filter(|before| before.size == size);
        let axis = |start: i32, length: i32, room: i32, before: Option<(i32, i32, i32)>| {
            let kept = before.map(|(old_start, old_length, inset)| {
                let end_moved = (start + length - old_start - old_length).abs() > 1;
                // A page that only travels takes its window along, and one whose far edge moves keeps its place in it.
                if length == old_length || end_moved { inset } else { inset + start - old_start }
            });
            kept.filter(|inset| (0..=room - length).contains(inset)).unwrap_or(start.clamp(0, room - length))
        };
        let inset = (
            axis(left, width, size.0, before.map(|before| (before.frame.0, before.frame.2, before.inset.0))),
            axis(top, height, size.1, before.map(|before| (before.frame.1, before.frame.3, before.inset.1))),
        );
        Self { frame, inset, size }
    }

    /// The page in its window, for the engine.
    pub fn page(&self) -> Rect {
        (self.inset.0, self.inset.1, self.frame.2, self.frame.3)
    }

    /// The window in the page's holder.
    pub fn in_holder(&self) -> Rect {
        (-self.inset.0, -self.inset.1, self.size.0, self.size.1)
    }

    /// Lays `page` out at `frame`, after `now`, which takes the new place: where its window goes in the holder. `None`
    /// for an engine whose pages fill their window.
    #[cfg(not(target_os = "macos"))]
    pub fn lay_out(
        now: &std::cell::Cell<Option<Self>>,
        (page, engine): &(crate::engine::PageId, std::rc::Rc<dyn crate::engine::PageEngine>),
        frame: Rect,
        window: &gpui::Window,
    ) -> Option<Rect> {
        let size = window.viewport_size();
        let device = |length: gpui::Pixels| (f32::from(length) * window.scale_factor()).round() as i32;
        let before = now.get();
        let next = Self::next(before, frame, (device(size.width), device(size.height)));
        let same = before.is_some_and(|before| before.page() == next.page() && before.size == next.size);
        let placed = same || engine.set_frame(*page, next.page());
        now.set(placed.then_some(next));
        placed.then(|| next.in_holder())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WINDOW: (i32, i32) = (1360, 860);

    /// Where the page's window stands in the browser window.
    fn origin(page: PageWindow) -> (i32, i32) {
        let (left, top, ..) = page.in_holder();
        (page.frame.0 + left, page.frame.1 + top)
    }

    #[test]
    fn a_moving_edge_leaves_the_pages_window_where_it_is() {
        let mut page = PageWindow::next(None, (228, 50, 1122, 800), WINDOW);
        assert_eq!((origin(page), page.size), ((0, 0), WINDOW));
        // The sidebar slides out: the left edge moves, by odd steps too.
        for left in [201, 117, 34, 10] {
            page = PageWindow::next(Some(page), (left, 50, 1350 - left, 800), WINDOW);
            assert_eq!((origin(page), page.page()), ((0, 0), (left, 50, 1350 - left, 800)));
        }
        // The chat opens at the right, and a bar over the page.
        for (top, right) in [(50, 1300), (50, 952), (90, 952)] {
            page = PageWindow::next(Some(page), (10, top, right - 10, 850 - top), WINDOW);
            assert_eq!(origin(page), (0, 0));
        }
    }

    #[test]
    fn a_page_that_travels_takes_its_window_along() {
        let start = PageWindow::next(None, (228, 50, 1122, 800), WINDOW);
        let away = PageWindow::next(Some(start), (-700, 50, 1122, 800), WINDOW);
        assert_eq!((away.inset, origin(away)), ((228, 50), (-928, 0)));
        let back = PageWindow::next(Some(away), (228, 50, 1122, 800), WINDOW);
        assert_eq!(back, start);
    }

    #[test]
    fn the_page_never_leaves_its_window() {
        // Off the window's edge from the start, then wider to the left than its window has room.
        let away = PageWindow::next(None, (-700, 50, 1122, 800), WINDOW);
        assert_eq!(away.inset, (0, 50));
        let wider = PageWindow::next(Some(away), (-720, 50, 1142, 800), WINDOW);
        assert_eq!(wider.inset, (0, 50));
        // A larger browser window begins anew, and a page larger than it has a window of its own size.
        let resized = PageWindow::next(Some(wider), (228, 50, 1300, 800), (1538, 860));
        assert_eq!(origin(resized), (0, 0));
        assert_eq!(PageWindow::next(None, (0, 0, 2000, 900), WINDOW).size, (2000, 900));
    }
}
