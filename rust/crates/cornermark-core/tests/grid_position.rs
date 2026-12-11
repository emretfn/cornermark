//! The GridPosition cases of `AfterRecordingEditsTests.swift` and `CameraBubbleTests.swift`, ported.

use cornermark_core::geometry::{Point, Rect, Size};
use cornermark_core::grid_position::GridPosition;

const AREA: Size = Size::new(1280.0, 720.0);

#[test]
fn the_grid_runs_row_by_row_and_places_on_the_margin_or_the_centre() {
    let cells: Vec<String> = GridPosition::ALL.iter().map(|p| format!("{}{}", p.column(), p.row())).collect();
    assert_eq!(cells, ["00", "10", "20", "01", "11", "21", "02", "12", "22"]);
    let bx = Size::new(100.0, 40.0);
    assert_eq!(GridPosition::TopLeft.place(bx, AREA, 10.0), Rect::new(10.0, 10.0, 100.0, 40.0));
    assert_eq!(GridPosition::Center.place(bx, AREA, 10.0), Rect::new(590.0, 340.0, 100.0, 40.0));
    assert_eq!(GridPosition::BottomRight.place(bx, AREA, 10.0), Rect::new(1170.0, 670.0, 100.0, 40.0));
    for &p in GridPosition::ALL {
        assert_eq!(GridPosition::at(p.column(), p.row()), p);
    }
    assert_eq!(GridPosition::at(-3, 9), GridPosition::BottomLeft, "out-of-range cells clamp into the grid");
}

#[test]
fn the_nearest_corner_follows_the_quarter_the_centre_is_in() {
    assert_eq!(GridPosition::corner_nearest(Point::new(100.0, 100.0), AREA), GridPosition::TopLeft);
    assert_eq!(GridPosition::corner_nearest(Point::new(1000.0, 100.0), AREA), GridPosition::TopRight);
    assert_eq!(GridPosition::corner_nearest(Point::new(100.0, 600.0), AREA), GridPosition::BottomLeft);
    assert_eq!(GridPosition::corner_nearest(Point::new(1000.0, 600.0), AREA), GridPosition::BottomRight);
}

#[test]
fn positions_keep_their_swift_raw_values() {
    assert_eq!(GridPosition::from_raw("middleRight"), Some(GridPosition::MiddleRight));
    assert_eq!(GridPosition::BottomCenter.raw(), "bottomCenter");
    assert_eq!(GridPosition::from_raw("nowhere"), None);
}
