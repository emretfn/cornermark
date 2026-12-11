//! A cell of a 3×3 grid laid over the picture: where a camera bubble or a keystroke badge sits (Swift `GridPosition.swift`).

use crate::document::raw_enum;
use crate::geometry::{Point, Rect, Size};

raw_enum!(
    /// Cases run row by row from the top left, the order a position picker lays them out.
    GridPosition {
        TopLeft = "topLeft",
        TopCenter = "topCenter",
        TopRight = "topRight",
        MiddleLeft = "middleLeft",
        Center = "center",
        MiddleRight = "middleRight",
        BottomLeft = "bottomLeft",
        BottomCenter = "bottomCenter",
        BottomRight = "bottomRight",
    }
);

impl GridPosition {
    pub const CORNERS: [GridPosition; 4] =
        [GridPosition::TopLeft, GridPosition::TopRight, GridPosition::BottomLeft, GridPosition::BottomRight];

    fn index(self) -> usize {
        GridPosition::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    /// 0 on the left, 2 on the right.
    pub fn column(self) -> i64 {
        (self.index() % 3) as i64
    }

    /// 0 at the top, 2 at the bottom.
    pub fn row(self) -> i64 {
        (self.index() / 3) as i64
    }

    /// The cell at (`column`, `row`), each clamped into 0...2.
    pub fn at(column: i64, row: i64) -> GridPosition {
        GridPosition::ALL[(row.clamp(0, 2) * 3 + column.clamp(0, 2)) as usize]
    }

    /// The English name the Swift app shows (`GridPosition.title`).
    pub fn title(self) -> &'static str {
        match self {
            GridPosition::TopLeft => "Top left",
            GridPosition::TopCenter => "Top center",
            GridPosition::TopRight => "Top right",
            GridPosition::MiddleLeft => "Middle left",
            GridPosition::Center => "Center",
            GridPosition::MiddleRight => "Middle right",
            GridPosition::BottomLeft => "Bottom left",
            GridPosition::BottomCenter => "Bottom center",
            GridPosition::BottomRight => "Bottom right",
        }
    }

    /// A box of `size` in this cell of `area`, `margin` in from each edge it sits against and centred on the axes it
    /// does not. Points with the origin at the area's top-left corner, y down.
    pub fn place(self, size: Size, area: Size, margin: f64) -> Rect {
        let offset = |index: i64, length: f64, room: f64| match index {
            0 => margin,
            1 => ((room - length) / 2.0).round(),
            _ => room - margin - length,
        };
        Rect::new(offset(self.column(), size.width, area.width), offset(self.row(), size.height, area.height), size.width, size.height)
    }

    /// The corner nearest `point`, in the area's points with y down.
    pub fn corner_nearest(point: Point, area: Size) -> GridPosition {
        GridPosition::at(if point.x < area.width / 2.0 { 0 } else { 2 }, if point.y < area.height / 2.0 { 0 } else { 2 })
    }
}
