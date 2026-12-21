use gpui::Window;

/// Clip an overlay to the parts it draws when X11 has no compositor to blend its transparent pixels.
pub fn clip(window: &Window, controls: &[(gpui::Bounds<gpui::Pixels>, f32)]) -> bool {
    apply(window, controls.iter().map(|(bounds, radius)| (*bounds, [gpui::px(*radius); 4])))
}

/// Top left, top right, bottom left, bottom right in logical pixels.
pub fn clip_popup(window: &Window, bounds: gpui::Bounds<gpui::Pixels>, corners: [gpui::Pixels; 4]) {
    apply(window, [(bounds, corners)]);
}

fn apply(window: &Window, regions: impl IntoIterator<Item = (gpui::Bounds<gpui::Pixels>, [gpui::Pixels; 4])>) -> bool {
    let id = super::native_window(window);
    if id.is_null() {
        return false;
    }
    let physical = |n: gpui::Pixels| (f32::from(n) * window.scale_factor()).round() as i32;
    let mut rows = Vec::new();
    for (bounds, corners) in regions {
        let x = physical(bounds.left());
        let y = physical(bounds.top());
        rounded_rows(
            &mut rows,
            [x, y, physical(bounds.right()) - x, physical(bounds.bottom()) - y],
            corners.map(physical),
        );
    }
    openarc_native::overlay::clip(id as usize as u64, Some(&rows))
}

/// One rectangle for the middle and two spans per corner row, sampled at pixel centers.
fn rounded_rows(rows: &mut Vec<[i32; 4]>, [x, y, w, h]: [i32; 4], corners: [i32; 4]) {
    if w <= 0 || h <= 0 {
        return;
    }
    let [tl, tr, bl, br] = corners.map(|r| r.clamp(0, w.min(h) / 2));
    let radius = tl.max(tr).max(bl).max(br);
    for row in 0..radius {
        let inset = |r: i32| {
            let dy = (r - row) as f32 - 0.5;
            if dy <= 0. { 0 } else { (r as f32 - ((r * r) as f32 - dy * dy).sqrt()).round() as i32 }
        };
        for (top, left, right) in [(y + row, inset(tl), inset(tr)), (y + h - 1 - row, inset(bl), inset(br))] {
            rows.push([x + left, top, w - left - right, 1]);
        }
    }
    if h > 2 * radius {
        rows.push([x, y + radius, w, h - 2 * radius]);
    }
}

#[cfg(test)]
mod tests {
    use super::rounded_rows;

    #[test]
    fn a_tooltip_keeps_only_its_bubble_and_mirrors_its_leading_corner() {
        for (corners, first) in [([3, 14, 14, 14], 34), ([14, 3, 14, 14], 43)] {
            let mut rows = Vec::new();
            rounded_rows(&mut rows, [33, 33, 148, 30], corners);
            assert_eq!(rows[0][0], first);
            assert!(rows.iter().all(|&[x, y, w, h]| x >= 33 && y >= 33 && x + w <= 181 && y + h <= 63));
            assert!(rows.contains(&[33, 47, 148, 2]));
        }
    }

    #[test]
    fn extension_popup_keeps_four_clear_corners_before_and_after_fitting() {
        for scale in [1., 1.5, 2.] {
            let physical = |v: f32| (v * scale).round() as i32;
            let radius = physical(f32::from(crate::ui::theme::CONTENT_RADIUS));
            for (width, height) in [(320., 200.), (276., 56.)] {
                let (w, h) = (physical(width), physical(height));
                let mut rows = Vec::new();
                rounded_rows(&mut rows, [0, 0, w, h], [radius; 4]);
                for y in 0..h {
                    let spans: Vec<_> = rows.iter().filter(|&&[_, t, _, n]| (t..t + n).contains(&y)).collect();
                    assert_eq!(spans.len(), 1);
                    let [x, _, width, _] = *spans[0];
                    assert_eq!(2 * x + width, w);
                    if y == 0 || y == h - 1 {
                        assert!(x > 0 && x < radius);
                    } else if (radius..h - radius).contains(&y) {
                        assert_eq!(width, w);
                    }
                }
            }
        }
    }

    #[test]
    fn bare_x11_preserves_video_outside_the_controls() {
        let mut rows = Vec::new();
        rounded_rows(&mut rows, [154, 76, 48, 48], [24; 4]);
        let covers = |x, y| rows.iter().any(|&[l, t, w, h]| x >= l && x < l + w && y >= t && y < t + h);
        for y in 75..=124 {
            for x in 153..=202 {
                let dx = x as f32 + 0.5 - 178.;
                let dy = y as f32 + 0.5 - 100.;
                assert_eq!(covers(x, y), dx * dx + dy * dy <= 24. * 24.);
            }
        }
        rows.clear();
        rounded_rows(&mut rows, [8, 146, 340, 20], [5; 4]);
        assert!(rows.contains(&[8, 151, 340, 10]));
    }
}
