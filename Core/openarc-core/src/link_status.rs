//! The pill with the address of the link under the pointer, at the page's bottom leading corner: it moves to the
//! bottom trailing corner while the pointer comes near it, so it never hides what the pointer is over, and comes back
//! once the pointer goes.

/// How near the pointer comes, in points around the pill, before it moves away.
pub const NEAR: f64 = 20.;

/// Where the pill sits, in the window's points with y growing down.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreLinkStatusPlace {
    /// The page area's leading and trailing edges and its bottom.
    pub page_left: f64,
    pub page_right: f64,
    pub page_bottom: f64,
    pub width: f64,
    pub height: f64,
    /// From the page's corner.
    pub inset: f64,
}

fn near(left: f64, top: f64, place: &CoreLinkStatusPlace, x: f64, y: f64) -> bool {
    x >= left - NEAR && x <= left + place.width + NEAR && y >= top - NEAR && y <= top + place.height + NEAR
}

/// Whether the pill sits at the trailing corner, for the pointer at (`x`, `y`): near its leading place and not near
/// the trailing one. A page too narrow for the two to be apart keeps it leading.
#[uniffi::export(name = "core_link_status_on_trailing_side")]
pub fn on_trailing_side(place: CoreLinkStatusPlace, x: f64, y: f64) -> bool {
    let top = place.page_bottom - place.inset - place.height;
    let leading = place.page_left + place.inset;
    let trailing = place.page_right - place.inset - place.width;
    near(leading, top, &place, x, y) && !near(trailing, top, &place, x, y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const PLACE: CoreLinkStatusPlace = CoreLinkStatusPlace {
        page_left: 100.,
        page_right: 1100.,
        page_bottom: 800.,
        width: 200.,
        height: 22.,
        inset: 6.,
    };

    #[test]
    fn the_pill_moves_away_from_the_pointer() {
        // Over the pill, and a little above it.
        assert!(on_trailing_side(PLACE, 150., 780.));
        assert!(on_trailing_side(PLACE, 150., 760.));
        // Far above it, or across the page.
        assert!(!on_trailing_side(PLACE, 150., 700.));
        assert!(!on_trailing_side(PLACE, 900., 780.));
    }

    #[test]
    fn a_narrow_page_keeps_it_leading() {
        let narrow = CoreLinkStatusPlace { page_right: 330., ..PLACE };
        assert!(!on_trailing_side(narrow, 150., 780.));
    }
}
