//! The rubber band of anything pulled past its end: a page or a list past its top or bottom, Spaces past the first
//! or last, a panel past its place. Every app moves overscroll along one hyperbola,
//! `(1 − 1 / (c·x / d + 1)) · d`, with `x` how far the finger has gone past the end, `d` the farthest it can ever show
//! and `c` the share of a short pull that shows. Each point of pull shows less than the one before, and nothing ever
//! goes a whole `d` past the end. The system scroll view on iOS uses `c` = 0.55 and `d` its own height.

/// How far past its end a thing shows for a pull `distance` past it, at most `dimension`, showing `resistance` of a
/// short pull. A pull back (negative) shows nothing.
#[uniffi::export(name = "core_overscroll_offset")]
pub fn offset(distance: f64, dimension: f64, resistance: f64) -> f64 {
    if distance <= 0. || dimension <= 0. || resistance <= 0. {
        return 0.;
    }
    (1. - 1. / (resistance * distance / dimension + 1.)) * dimension
}

/// The pull that shows `offset` past the end, for a finger that takes hold of something already out there.
/// Past 99 % of `dimension` it answers for 99 %.
#[uniffi::export(name = "core_overscroll_distance")]
pub fn distance(offset: f64, dimension: f64, resistance: f64) -> f64 {
    if offset <= 0. || dimension <= 0. || resistance <= 0. {
        return 0.;
    }
    let share = (offset / dimension).min(0.99);
    (1. / (1. - share) - 1.) * dimension / resistance
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_pull_shows_its_resistance_and_a_long_one_never_a_whole_dimension() {
        assert!((offset(1., 800., 0.55) - 0.55).abs() < 0.001);
        assert!((offset(800., 800., 0.55) - 800. * (1. - 1. / 1.55)).abs() < 0.001);
        assert!(offset(1_000_000., 800., 0.55) < 800.);
        assert!(offset(400., 800., 0.55) - offset(200., 800., 0.55) < offset(200., 800., 0.55));
    }

    #[test]
    fn nothing_shows_for_a_pull_back_or_an_empty_area() {
        assert_eq!(offset(-10., 800., 0.55), 0.);
        assert_eq!(offset(10., 0., 0.55), 0.);
        assert_eq!(distance(-10., 800., 0.55), 0.);
    }

    #[test]
    fn distance_undoes_offset() {
        for pull in [1., 50., 300., 900.] {
            assert!((distance(offset(pull, 150., 0.105), 150., 0.105) - pull).abs() < 0.01);
            assert!((distance(offset(pull, 850., 1.), 850., 1.) - pull).abs() < 0.001);
        }
    }
}
