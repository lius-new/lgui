use super::*;

#[test]
fn scale_round_trip_preserves_fractional_logical_points() {
    for factor in [1.0, 1.25, 1.5, 1.75, 2.0] {
        let scale = UiScale::new(factor);
        let logical = Point::new(317.25, 241.5);
        let round_trip = scale.logical_point(scale.physical_point(logical));
        assert!((round_trip.x - logical.x).abs() <= 1.0 / factor);
        assert!((round_trip.y - logical.y).abs() <= 1.0 / factor);
    }
}

#[test]
fn dirty_rect_projection_never_shrinks_the_covered_area() {
    let scale = UiScale::new(1.25);
    assert_eq!(
        scale.physical_rect_outward(UiRect::new(1.0, 1.0, 3.0, 3.0)),
        PhysicalRect::new(1, 1, 4, 4)
    );
}

#[test]
fn physical_rect_keeps_downscaled_hairlines_visible() {
    let scale = UiScale::new(0.5);
    assert_eq!(
        scale.physical_rect(UiRect::new(0.0, 75.0, 100.0, 76.0)),
        PhysicalRect::new(0, 37, 50, 38)
    );
}

#[test]
fn invalid_logical_geometry_normalizes_before_use() {
    assert_eq!(
        UiRect::new(f32::NAN, 20.0, f32::INFINITY, 10.0).normalized(),
        UiRect::new(0.0, 10.0, 0.0, 20.0)
    );
}

#[test]
fn signed_lengths_preserve_win32_font_height_semantics() {
    let scale = UiScale::new(1.5);
    assert_eq!(scale.physical_signed_length(-11.0), -17);
    assert_eq!(scale.physical_signed_length(11.0), 17);
    assert_eq!(scale.physical_signed_length(0.0), 0);
}

#[test]
fn rects_that_share_an_edge_share_it_after_snapping() {
    for factor in [0.8_f32, 0.9, 1.1, 1.25, 1.5, 1.75] {
        let scale = UiScale::new(factor);
        for top in [0.0_f32, 7.0, 32.0, 37.5] {
            let upper = scale.snapped_ui_rect(UiRect::new(0.0, top, 100.0, top + 20.0));
            let lower = scale.snapped_ui_rect(UiRect::new(0.0, top + 20.0, 100.0, top + 40.0));
            assert_eq!(upper.bottom, lower.top, "scale {factor}, top {top}");
            for edge in [upper.top, upper.bottom, lower.bottom] {
                assert_eq!(edge.fract(), 0.0, "scale {factor}, top {top}");
            }
        }
    }
}

#[test]
fn a_half_goes_up_and_a_hairline_keeps_one_pixel() {
    let scale = UiScale::new(1.5);
    assert_eq!(
        scale.snapped_ui_rect(UiRect::new(1.0, 1.0, 3.0, 3.0)),
        UiRect::new(2.0, 2.0, 5.0, 5.0)
    );
    // A one-pixel line is neither lost nor doubled, wherever it falls.
    let scale = UiScale::new(0.8);
    for start in [0.0_f32, 0.3, 0.6, 1.0, 1.9, 7.25, 10.5] {
        let line = scale.snapped_ui_rect(UiRect::new(start, 0.0, start + 1.25, 10.0));
        assert_eq!(line.right - line.left, 1.0, "start {start}");
    }
    // An empty rect stays empty.
    let empty = UiScale::new(0.8).snapped_ui_rect(UiRect::new(5.0, 5.0, 5.0, 5.0));
    assert_eq!(empty.right - empty.left, 0.0);
}
