//! Editing a layout in the floating window: what pressing, dragging and the
//! menu's choices do to it. Points are in the picture's layout units.

use crate::layout::{self, Board, Kind, Placed, Preset, Widget};
use crate::screens::{EditView, Hover};

/// How close to a widget's corner handle a press takes hold of it.
const HANDLE_REACH: f32 = 24.0;
/// How close to a widget's close button a press hits it.
const CLOSE_REACH: f32 = 16.0;

/// Where a widget's close button is: in its top-right corner, as the resize
/// handle is in the bottom-right one.
pub fn close_button(r: crate::render::Rect) -> (f32, f32) {
    (r.max_x() - 13.0, r.y + 13.0)
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Grab {
    /// Moving a widget, held by one of its cells; `to` is where it would land.
    Move { index: usize, held: [u8; 2], to: [u8; 2] },
    /// Resizing it by its bottom-right corner.
    Resize { index: usize, size: [u8; 2] },
    /// Pressing its close button; it goes if the mouse comes up still `over` it.
    Close { index: usize, over: bool },
}

/// What a right-click is on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Widget(usize),
    Cell([u8; 2]),
}

pub struct Editor {
    pub board: Board,
    /// The desktop whose layout this is, by its place in the list.
    pub desktop: usize,
    pub items: Vec<Placed>,
    selected: Option<usize>,
    hover: Option<Hover>,
    grab: Option<Grab>,
}

impl Editor {
    /// Edits `items`, leaving out widgets that are outside the grid or overlap others.
    pub fn new(board: Board, desktop: usize, items: Vec<Placed>) -> Self {
        let items = layout::arrange(board, &items).into_iter().map(|(p, _)| p.clone()).collect();
        Self { board, desktop, items, selected: None, hover: None, grab: None }
    }

    pub fn view(&self) -> EditView {
        let ghost = match self.grab {
            Some(Grab::Move { index, to, .. }) => {
                let p = &self.items[index];
                (to != p.at).then(|| (index, to, p.size, layout::fits(self.board, &self.items, Some(index), to, p.size)))
            }
            Some(Grab::Resize { index, size }) => (size != self.items[index].size).then(|| (index, self.items[index].at, size, true)),
            Some(Grab::Close { .. }) | None => None,
        };
        let hover = match self.grab {
            None => self.hover,
            // The close button stays lit while pressed, as long as the mouse is on it.
            Some(Grab::Close { index, over }) => over.then_some(Hover::Close(index)),
            Some(_) => None,
        };
        EditView { board: self.board, desktop: self.desktop, items: self.items.clone(), selected: self.selected, hover, ghost }
    }

    /// The mouse moved over the picture, or left it (None). Returns true if
    /// what it is over changed.
    pub fn hover(&mut self, point: Option<(f32, f32)>) -> bool {
        let next = point.map(|(x, y)| match (self.close_at(x, y), self.handle_at(x, y)) {
            (Some(i), _) => Hover::Close(i),
            (None, Some(i)) => Hover::Handle(i),
            (None, None) => match self.target(x, y) {
                Target::Widget(i) => Hover::Widget(i),
                Target::Cell(cell) => Hover::Cell(cell),
            },
        });
        let changed = next != self.hover;
        self.hover = next;
        changed
    }

    /// The widget whose corner handle is at (x, y).
    fn handle_at(&self, x: f32, y: f32) -> Option<usize> {
        self.items.iter().position(|p| {
            let r = self.board.rect(p.at, p.size);
            let (dx, dy) = (x - (r.max_x() - 13.0), y - (r.max_y() - 13.0));
            dx * dx + dy * dy <= HANDLE_REACH * HANDLE_REACH
        })
    }

    /// The widget whose close button is at (x, y).
    fn close_at(&self, x: f32, y: f32) -> Option<usize> {
        self.items.iter().position(|p| {
            let (cx, cy) = close_button(self.board.rect(p.at, p.size));
            let (dx, dy) = (x - cx, y - cy);
            dx * dx + dy * dy <= CLOSE_REACH * CLOSE_REACH
        })
    }

    pub fn target(&self, x: f32, y: f32) -> Target {
        let cell = self.board.cell_at(x, y);
        match layout::widget_at(&self.items, cell) {
            Some(i) => Target::Widget(i),
            None => Target::Cell(cell),
        }
    }

    /// The mouse went down: on a widget's close button, takes hold of a
    /// widget, or of its corner.
    pub fn press(&mut self, x: f32, y: f32) {
        if let Some(index) = self.close_at(x, y) {
            self.grab = Some(Grab::Close { index, over: true });
            return;
        }
        if let Some(index) = self.handle_at(x, y) {
            self.grab = Some(Grab::Resize { index, size: self.items[index].size });
            self.selected = Some(index);
            return;
        }
        let cell = self.board.cell_at(x, y);
        self.grab = layout::widget_at(&self.items, cell).map(|index| {
            let at = self.items[index].at;
            Grab::Move { index, held: [cell[0] - at[0], cell[1] - at[1]], to: at }
        });
        self.selected = layout::widget_at(&self.items, cell);
    }

    /// The mouse moved with the button down. Returns true if what is shown changed.
    pub fn drag(&mut self, x: f32, y: f32) -> bool {
        let cell = self.board.cell_at(x, y);
        let (cols, rows) = self.board.grid();
        let next = match self.grab {
            Some(Grab::Move { index, held, .. }) => {
                let size = self.items[index].size;
                let to = [
                    cell[0].saturating_sub(held[0]).min(cols.saturating_sub(size[0])),
                    cell[1].saturating_sub(held[1]).min(rows.saturating_sub(size[1])),
                ];
                Some(Grab::Move { index, held, to })
            }
            Some(Grab::Resize { index, size }) => {
                let at = self.items[index].at;
                // The cell under the mouse becomes the bottom-right one, as near as the widget's sizes allow.
                let wanted = [cell[0].saturating_sub(at[0]) + 1, cell[1].saturating_sub(at[1]) + 1];
                let size = layout::nearest_size(self.board, &self.items, index, wanted).unwrap_or(size);
                Some(Grab::Resize { index, size })
            }
            Some(Grab::Close { index, .. }) => Some(Grab::Close { index, over: self.close_at(x, y) == Some(index) }),
            None => None,
        };
        let changed = next != self.grab;
        self.grab = next;
        changed
    }

    /// The mouse came up: the widget lands where it was dragged, if it fits
    /// there, or goes if its close button was clicked. Returns true if the
    /// layout changed.
    pub fn release(&mut self) -> bool {
        match self.grab.take() {
            Some(Grab::Close { index, over: true }) => return self.remove(index),
            Some(Grab::Move { index, to, .. }) => {
                let p = &self.items[index];
                if to != p.at && layout::fits(self.board, &self.items, Some(index), to, p.size) {
                    self.items[index].at = to;
                    return true;
                }
            }
            Some(Grab::Resize { index, size }) if size != self.items[index].size => {
                self.items[index].size = size;
                return true;
            }
            _ => {}
        }
        false
    }

    /// Whether a widget of `kind` can be added at `cell`.
    pub fn can_add(&self, kind: Kind, cell: [u8; 2]) -> bool {
        layout::place_new(self.board, &self.items, kind, cell).is_some()
    }

    /// Adds a widget of `kind` at `cell`, in the smallest size that fits there.
    pub fn add(&mut self, kind: Kind, cell: [u8; 2]) -> bool {
        let Some((at, size)) = layout::place_new(self.board, &self.items, kind, cell) else { return false };
        self.items.push(Placed::new(kind.widget(), at, size));
        self.selected = Some(self.items.len() - 1);
        true
    }

    /// The sizes the menu offers for a widget that the picture can hold, and
    /// whether each fits where the widget is.
    pub fn sizes(&self, index: usize) -> Vec<([u8; 2], bool)> {
        let Some(p) = self.items.get(index) else { return Vec::new() };
        let (cols, rows) = self.board.grid();
        let mut sizes: Vec<[u8; 2]> = p.widget.kind().sizes().offered().iter().copied().filter(|s| s[0] <= cols && s[1] <= rows).collect();
        if !sizes.contains(&p.size) {
            sizes.push(p.size);
            sizes.sort_by_key(|s| (s[1] as u16 * s[0] as u16, s[0]));
        }
        sizes.into_iter().map(|s| (s, layout::fits(self.board, &self.items, Some(index), p.at, s))).collect()
    }

    pub fn resize(&mut self, index: usize, size: [u8; 2]) -> bool {
        let Some(p) = self.items.get(index) else { return false };
        if p.size == size || !layout::fits(self.board, &self.items, Some(index), p.at, size) {
            return false;
        }
        self.items[index].size = size;
        true
    }

    pub fn remove(&mut self, index: usize) -> bool {
        if index >= self.items.len() {
            return false;
        }
        self.items.remove(index);
        self.selected = None;
        self.hover = None;
        true
    }

    /// Changes a widget's options, such as the machine it shows.
    pub fn set_widget(&mut self, index: usize, widget: Widget) -> bool {
        match self.items.get_mut(index) {
            Some(p) if p.widget != widget && p.widget.kind() == widget.kind() => {
                p.widget = widget;
                true
            }
            _ => false,
        }
    }

    pub fn select(&mut self, index: Option<usize>) {
        self.selected = index.filter(|&i| i < self.items.len());
    }

    /// Back to a built-in layout, or empty (None).
    pub fn reset(&mut self, to: Option<Preset>) {
        self.items = to.map(|p| layout::default_layout(self.board, p)).unwrap_or_default();
        self.selected = None;
        self.hover = None;
        self.grab = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        let items = vec![Placed::new(Widget::Clock, [0, 0], [2, 2]), Placed::new(Widget::Cpu, [4, 0], [2, 2])];
        Editor::new(Board::Strip, 0, items)
    }

    fn middle(e: &Editor, cell: [u8; 2]) -> (f32, f32) {
        let r = e.board.rect(cell, [1, 1]);
        (r.mid_x(), r.mid_y())
    }

    #[test]
    fn a_widget_dragged_to_free_cells_lands_there() {
        let mut e = editor();
        let (x, y) = middle(&e, [1, 1]);
        e.press(x, y);
        // Held by its bottom-right cell, dropped with that cell at [9, 2].
        let (x, y) = middle(&e, [9, 2]);
        assert!(e.drag(x, y));
        assert_eq!(e.view().ghost, Some((0, [8, 1], [2, 2], true)));
        assert!(e.release());
        assert_eq!(e.items[0].at, [8, 1]);
        assert_eq!(e.view().ghost, None);
    }

    #[test]
    fn a_widget_dropped_on_another_goes_back() {
        let mut e = editor();
        let (x, y) = middle(&e, [0, 0]);
        e.press(x, y);
        let (x, y) = middle(&e, [3, 0]);
        e.drag(x, y);
        assert_eq!(e.view().ghost, Some((0, [3, 0], [2, 2], false)));
        assert!(!e.release());
        assert_eq!(e.items[0].at, [0, 0]);
    }

    #[test]
    fn the_corner_resizes_to_a_size_the_widget_has() {
        let mut e = editor();
        let r = e.board.rect([0, 0], [2, 2]);
        e.press(r.max_x() - 12.0, r.max_y() - 12.0);
        // Pulled to the fourth row: the clock has no 2 x 4, and of 2 x 2 and
        // 4 x 4, as near as each other, the smaller wins, so it stays.
        let (x, y) = middle(&e, [1, 3]);
        e.drag(x, y);
        assert!(!e.release());
        // Pulled right and down where there is room after the CPU moves away.
        e.items[1].at = [10, 0];
        e.press(r.max_x() - 12.0, r.max_y() - 12.0);
        let (x, y) = middle(&e, [3, 3]);
        e.drag(x, y);
        assert!(e.release());
        assert_eq!(e.items[0].size, [4, 4]);
    }

    #[test]
    fn the_mouse_lights_what_it_is_over() {
        let mut e = editor();
        let (x, y) = middle(&e, [5, 1]);
        assert!(e.hover(Some((x, y))));
        assert_eq!(e.view().hover, Some(Hover::Widget(1)));
        // Within the same widget nothing changes.
        let (x, y) = middle(&e, [4, 0]);
        assert!(!e.hover(Some((x, y))));
        let r = e.board.rect([4, 0], [2, 2]);
        assert!(e.hover(Some((r.max_x() - 10.0, r.max_y() - 10.0))));
        assert_eq!(e.view().hover, Some(Hover::Handle(1)));
        let (x, y) = middle(&e, [9, 3]);
        e.hover(Some((x, y)));
        assert_eq!(e.view().hover, Some(Hover::Cell([9, 3])));
        // Not while dragging, and gone when the mouse leaves.
        let (x, y) = middle(&e, [0, 0]);
        e.press(x, y);
        assert_eq!(e.view().hover, None);
        e.release();
        assert!(e.hover(None));
        assert_eq!(e.view().hover, None);
    }

    #[test]
    fn the_close_button_removes_a_widget_when_clicked() {
        let mut e = editor();
        let (x, y) = close_button(e.board.rect([4, 0], [2, 2]));
        assert!(e.hover(Some((x, y))));
        assert_eq!(e.view().hover, Some(Hover::Close(1)));
        // Pressed, then let go somewhere else: it stays.
        e.press(x, y);
        assert_eq!(e.view().hover, Some(Hover::Close(1)));
        let (fx, fy) = middle(&e, [9, 3]);
        assert!(e.drag(fx, fy));
        assert_eq!(e.view().hover, None);
        assert!(!e.release());
        assert_eq!(e.items.len(), 2);
        // Pressed and let go on it: it goes.
        e.press(x, y);
        assert!(!e.drag(x + 2.0, y + 2.0));
        assert!(e.release());
        assert_eq!(e.items, vec![Placed::new(Widget::Clock, [0, 0], [2, 2])]);
        // The rest of the widget still moves it.
        let (mx, my) = middle(&e, [0, 1]);
        e.press(mx, my);
        assert_eq!(e.view().selected, Some(0));
    }

    #[test]
    fn menus_add_resize_and_remove() {
        let mut e = editor();
        assert_eq!(e.target(middle(&e, [5, 1]).0, middle(&e, [5, 1]).1), Target::Widget(1));
        assert_eq!(e.target(middle(&e, [2, 3]).0, middle(&e, [2, 3]).1), Target::Cell([2, 3]));
        assert!(!e.can_add(Kind::ThisMac, [2, 0]));
        assert!(e.add(Kind::Weather, [2, 2]));
        assert_eq!(e.items[2], Placed::new(Widget::Weather { city: String::new(), unit: crate::config::TemperatureUnit::Auto }, [2, 2], [2, 2]));
        let sizes = e.sizes(1);
        assert!(sizes.contains(&([4, 2], true)));
        assert!(sizes.contains(&([4, 4], true)));
        assert!(!sizes.iter().any(|(s, _)| s[1] > 4));
        assert!(e.resize(1, [4, 4]));
        assert!(!e.resize(0, [4, 4]));
        assert!(e.set_widget(2, Widget::Weather { city: "Paris".into(), unit: crate::config::TemperatureUnit::Celsius }));
        assert!(!e.set_widget(2, Widget::Clock));
        assert!(e.remove(0));
        assert_eq!(e.items.len(), 2);
        e.reset(Some(Preset::Alone));
        assert_eq!(e.items, layout::default_layout(Board::Strip, Preset::Alone));
        e.reset(None);
        assert!(e.items.is_empty());
    }
}
