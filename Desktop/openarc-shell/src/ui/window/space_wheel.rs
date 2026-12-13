//! Discrete mouse wheels on Windows and Linux. The dock accepts either axis. Over the list, vertical
//! scrolling stays with the rows unless Shift is down. Windows already rotates Shift-wheel deltas.
pub(super) fn axis(x: f32, y: f32, shift: bool, dock: bool) -> Option<f32> {
    if x.abs() > y.abs() {
        Some(x)
    } else if (dock || shift) && y != 0. {
        Some(y)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_keeps_the_wheel_distance_on_either_axis() {
        assert_eq!(axis(0., -3., false, true), Some(-3.));
        assert_eq!(axis(0., 5., false, true), Some(5.));
        assert_eq!(axis(0., 0., false, true), None);
    }

    #[test]
    fn vertical_wheels_scroll_tabs_and_shift_works_on_either_axis() {
        assert_eq!(axis(0., -3., false, false), None);
        assert_eq!(axis(0., -3., true, false), Some(-3.));
        assert_eq!(axis(-3., 0., true, false), Some(-3.));
        assert_eq!(axis(1., 0., false, false), Some(1.));
        assert_eq!(axis(0.1, -3., false, false), None);
    }
}
