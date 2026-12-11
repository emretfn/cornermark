//! The keyboard focus in the panel (Swift `MenuFocus`).

use super::model::PanelItem;

/// An arrow key, already turned for a right-to-left layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Up,
    Down,
    Left,
    Right,
}

/// Moves the focus through the panel's rows. It holds no view: the panel draws a ring wherever
/// `current` points.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MenuFocus {
    rows: Vec<Vec<PanelItem>>,
    /// None until the first arrow key, so someone using the mouse never sees a ring.
    current: Option<PanelItem>,
}

impl MenuFocus {
    pub fn new(rows: Vec<Vec<PanelItem>>) -> MenuFocus {
        MenuFocus { rows, current: None }
    }

    pub fn with_current(rows: Vec<Vec<PanelItem>>, current: PanelItem) -> MenuFocus {
        MenuFocus { rows, current: Some(current) }
    }

    pub fn current(&self) -> Option<PanelItem> {
        self.current
    }

    pub fn rows(&self) -> &[Vec<PanelItem>] {
        &self.rows
    }

    /// The first arrow goes to the first item. Up and down wrap and keep the column where the
    /// next row has one; left and right stop at the ends of a row and do nothing in a row of one.
    pub fn move_by(&mut self, direction: Direction) {
        let Some((r, c)) = self.current.and_then(|item| self.position(item)) else {
            self.current = self.rows.first().and_then(|row| row.first().copied());
            return;
        };
        let row = &self.rows[r];
        match direction {
            Direction::Down | Direction::Up => {
                let n = self.rows.len();
                let next = (r + if direction == Direction::Down { 1 } else { n - 1 }) % n;
                let next_row = &self.rows[next];
                self.current = Some(next_row[c.min(next_row.len() - 1)]);
            }
            Direction::Left if c > 0 => self.current = Some(row[c - 1]),
            Direction::Right if c + 1 < row.len() => self.current = Some(row[c + 1]),
            Direction::Left | Direction::Right => {}
        }
    }

    /// Follows a rebuilt panel: the focus stays where it was if that item still exists.
    pub fn rebase(&mut self, rows: Vec<Vec<PanelItem>>) {
        self.rows = rows;
        if self.current.is_some_and(|item| self.position(item).is_none()) {
            self.current = None;
        }
    }

    fn position(&self, item: PanelItem) -> Option<(usize, usize)> {
        self.rows.iter().enumerate().find_map(|(r, row)| row.iter().position(|i| *i == item).map(|c| (r, c)))
    }
}
