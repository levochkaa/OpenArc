//! Discrete mouse wheels on Windows and Linux. The dock accepts either axis. Over the list, vertical
//! scrolling stays with the rows unless Shift is down. Windows already rotates Shift-wheel deltas.
pub(super) fn offset(x: f32, y: f32, shift: bool, dock: bool) -> Option<i64> {
    let delta = if x.abs() > y.abs() {
        x
    } else if dock || shift {
        y
    } else {
        return None;
    };
    if delta > 0. {
        Some(-1)
    } else if delta < 0. {
        Some(1)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_notch_switches_one_space_even_when_the_system_scrolls_several_lines() {
        assert_eq!(offset(0., -3., false, true), Some(1));
        assert_eq!(offset(0., 5., false, true), Some(-1));
        assert_eq!(offset(0., 0., false, true), None);
    }

    #[test]
    fn vertical_wheels_scroll_tabs_and_shift_works_on_either_axis() {
        assert_eq!(offset(0., -3., false, false), None);
        assert_eq!(offset(0., -3., true, false), Some(1));
        assert_eq!(offset(-3., 0., true, false), Some(1));
        assert_eq!(offset(1., 0., false, false), Some(-1));
        assert_eq!(offset(0.1, -3., false, false), None);
    }
}
