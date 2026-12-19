//! Date groups shared by the Library's Archived Tabs and Downloads, and where a Space's card dragged along the
//! Library's strip of cards lands.

/// Full weeks since the item, for the four weekly headings. Count local calendar
/// days, not elapsed hours: a day at a daylight saving transition can be shorter or longer.
#[uniffi::export(name = "core_library_weeks_ago")]
pub fn weeks_ago(days_ago: i64) -> Option<u8> {
    match days_ago {
        7..=34 => Some((days_ago / 7) as u8),
        _ => None,
    }
}

/// The Library's strip of Space cards: the first starts `leading` in, each is `card_width` wide and `gap` from the
/// next.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreSpaceStrip {
    pub leading: f64,
    pub card_width: f64,
    pub gap: f64,
    pub count: u32,
}

/// How far past a place's edge the pointer goes before a held card leaves that place.
pub const SPACE_DROP_HYSTERESIS: f64 = 3.;

/// The place among the Spaces that a card held with the pointer at `x` along the strip would take: the one whose
/// card, with half the gap on either side, lies under the pointer; the first before the cards and the last after
/// them. The card keeps `previous` until the pointer is 3 pt past that place's edge, so a pointer resting on an edge
/// does not flip between two places. None without Spaces.
#[uniffi::export(name = "core_library_space_drop_place")]
pub fn space_drop_place(strip: CoreSpaceStrip, x: f64, previous: Option<u32>) -> Option<u32> {
    let last = strip.count.checked_sub(1)?;
    let step = strip.card_width + strip.gap;
    if step <= 0. {
        return Some(0);
    }
    let start = strip.leading - strip.gap / 2.;
    if let Some(previous) = previous.filter(|previous| *previous <= last) {
        let left = start + f64::from(previous) * step;
        if x >= left - SPACE_DROP_HYSTERESIS && x < left + step + SPACE_DROP_HYSTERESIS {
            return Some(previous);
        }
    }
    Some(((x - start) / step).floor().clamp(0., f64::from(last)) as u32)
}

/// The place each Space shows at while the card at `from` is held over the place `to`, for the Spaces in their order
/// before the drag: the held card's is `to`, and the cards between the two places each move one place toward where
/// it came from.
#[uniffi::export(name = "core_library_space_places")]
pub fn space_places(count: u32, from: u32, to: u32) -> Vec<u32> {
    if from >= count {
        return (0..count).collect();
    }
    let to = to.min(count - 1);
    (0..count)
        .map(|index| {
            if index == from {
                to
            } else if index > from && index <= to {
                index - 1
            } else if index >= to && index < from {
                index + 1
            } else {
                index
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_week_has_seven_local_dates() {
        for (week, days) in [(1, 7..=13), (2, 14..=20), (3, 21..=27), (4, 28..=34)] {
            for day in days {
                assert_eq!(weeks_ago(day), Some(week), "day {day}");
            }
        }
    }

    #[test]
    fn keep_daily_headings_outside_the_four_weeks() {
        for day in [i64::MIN, -1, 0, 1, 2, 6, 35, 365, i64::MAX] {
            assert_eq!(weeks_ago(day), None, "day {day}");
        }
    }

    const STRIP: CoreSpaceStrip = CoreSpaceStrip { leading: 28., card_width: 240., gap: 24., count: 4 };

    #[test]
    fn the_pointer_picks_the_place_under_it() {
        // A place is its card and half the gap on either side: 16…280, 280…544, 544…808, 808…1072.
        for (x, place) in [(16., 0), (148., 0), (279., 0), (280., 1), (543., 1), (544., 2), (900., 3)] {
            assert_eq!(space_drop_place(STRIP, x, None), Some(place), "x {x}");
        }
    }

    #[test]
    fn before_the_first_card_and_after_the_last_are_the_end_places() {
        for x in [f64::MIN, -500., 0., 15.9] {
            assert_eq!(space_drop_place(STRIP, x, None), Some(0), "x {x}");
        }
        for x in [1072., 1200., f64::MAX] {
            assert_eq!(space_drop_place(STRIP, x, None), Some(3), "x {x}");
        }
        assert_eq!(space_drop_place(STRIP, f64::NAN, None), Some(0));
    }

    #[test]
    fn a_held_card_keeps_its_place_three_points_past_the_edge() {
        // The edge between the first two places is at 280.
        assert_eq!(space_drop_place(STRIP, 282.9, Some(0)), Some(0));
        assert_eq!(space_drop_place(STRIP, 283., Some(0)), Some(1));
        assert_eq!(space_drop_place(STRIP, 277., Some(1)), Some(1));
        assert_eq!(space_drop_place(STRIP, 276.9, Some(1)), Some(0));
        // A place that no longer exists holds nothing.
        assert_eq!(space_drop_place(STRIP, 282., Some(9)), Some(1));
    }

    #[test]
    fn no_spaces_have_no_place() {
        let empty = CoreSpaceStrip { count: 0, ..STRIP };
        assert_eq!(space_drop_place(empty, 100., None), None);
        assert_eq!(space_places(0, 0, 0), Vec::<u32>::new());
    }

    #[test]
    fn the_cards_between_make_room_for_the_held_one() {
        assert_eq!(space_places(4, 0, 0), [0, 1, 2, 3]);
        assert_eq!(space_places(4, 0, 2), [2, 0, 1, 3]);
        assert_eq!(space_places(4, 3, 1), [0, 2, 3, 1]);
        assert_eq!(space_places(4, 1, 3), [0, 3, 1, 2]);
        // Past the last place is the last place; a card that is not there moves nothing.
        assert_eq!(space_places(4, 1, 9), [0, 3, 1, 2]);
        assert_eq!(space_places(4, 7, 1), [0, 1, 2, 3]);
    }

    #[test]
    fn the_places_are_the_order_after_the_move() {
        for count in 1..6u32 {
            for from in 0..count {
                for to in 0..count {
                    let places = space_places(count, from, to);
                    let mut order: Vec<u32> = (0..count).collect();
                    let moved = order.remove(from as usize);
                    order.insert(to as usize, moved);
                    for (place, space) in order.iter().enumerate() {
                        assert_eq!(places[*space as usize], place as u32, "{count} {from} {to}");
                    }
                }
            }
        }
    }
}
