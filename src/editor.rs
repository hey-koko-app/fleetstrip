//! Editing a layout in the floating window: what pressing, dragging and the
//! menu's choices do to it. Points are in the picture's layout units.

use crate::layout::{self, Board, Kind, Placed, Preset, Widget};
use crate::screens::{EditView, Hover};
use std::time::{Duration, Instant};

/// Whether layouts can be edited on this platform: it takes the gallery of
/// widgets and dialogs, besides the floating window.
pub const SUPPORTED: bool = cfg!(any(target_os = "macos", windows));

/// How close to a widget's corner handle a press takes hold of it.
const HANDLE_REACH: f32 = 24.0;
/// How close to a widget's close button a press hits it.
const CLOSE_REACH: f32 = 16.0;
/// How long a widget dragged over others stays there before they make way.
pub const DWELL: Duration = Duration::from_millis(500);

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
    /// Carrying a new widget in from the gallery; `to` is where it would land, None while it is off the picture.
    New { kind: Kind, size: [u8; 2], to: Option<[u8; 2]> },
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
    /// Widgets moved out of the way of the one being dragged, and where to:
    /// shown so, and kept so if it is dropped where it is.
    aside: Vec<(usize, [u8; 2])>,
    /// When the widgets in the way of the one being dragged make way, if it
    /// stays over them till then.
    due: Option<Instant>,
}

impl Editor {
    /// Edits `items`, leaving out widgets that are outside the grid or overlap others.
    pub fn new(board: Board, desktop: usize, items: Vec<Placed>) -> Self {
        let items = layout::arrange(board, &items).into_iter().map(|(p, _)| p.clone()).collect();
        Self { board, desktop, items, selected: None, hover: None, grab: None, aside: Vec::new(), due: None }
    }

    /// The layout with the widgets moved aside where they went.
    fn with_aside(&self) -> Vec<Placed> {
        let mut items = self.items.clone();
        for &(i, at) in &self.aside {
            items[i].at = at;
        }
        items
    }

    /// Whether a widget of `size`, the one at `index` or a new one, can be
    /// dropped at `to`, with the widgets moved aside.
    fn lands(&self, index: Option<usize>, size: [u8; 2], to: [u8; 2]) -> bool {
        layout::fits(self.board, &self.with_aside(), index, to, size)
    }

    pub fn view(&self) -> EditView {
        let mut items = self.with_aside();
        let ghost = match self.grab {
            Some(Grab::Move { index, to, .. }) => {
                // Once others made way, it shows where it goes, as it will be.
                if !self.aside.is_empty() {
                    items[index].at = to;
                }
                let p = &self.items[index];
                (to != p.at).then(|| (Some(index), to, p.size, self.lands(Some(index), p.size, to)))
            }
            Some(Grab::New { size, to, .. }) => to.map(|to| (None, to, size, self.lands(None, size, to))),
            Some(Grab::Resize { index, size }) => (size != self.items[index].size).then(|| (Some(index), self.items[index].at, size, true)),
            Some(Grab::Close { .. }) | None => None,
        };
        let hover = match self.grab {
            None => self.hover,
            // The close button stays lit while pressed, as long as the mouse is on it.
            Some(Grab::Close { index, over }) => over.then_some(Hover::Close(index)),
            Some(_) => None,
        };
        EditView { board: self.board, desktop: self.desktop, items, selected: self.selected, hover, ghost }
    }

    /// The mouse moved over the picture, or left it (None). Returns true if
    /// what it is over changed.
    pub fn hover(&mut self, point: Option<(f32, f32)>) -> bool {
        let next = point.and_then(|(x, y)| match (self.close_at(x, y), self.handle_at(x, y), self.card_at(x, y)) {
            (Some(i), _, _) => Some(Hover::Close(i)),
            (None, Some(i), _) => Some(Hover::Handle(i)),
            (None, None, Some(i)) => Some(Hover::Widget(i)),
            // Off the cards, where a press moves the window: a free cell
            // lights, the space round a card does not.
            (None, None, None) => match self.target(x, y) {
                Target::Cell(cell) => Some(Hover::Cell(cell)),
                Target::Widget(_) => None,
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

    /// The widget whose card is at (x, y), not the space round it.
    fn card_at(&self, x: f32, y: f32) -> Option<usize> {
        self.items.iter().position(|p| self.board.rect(p.at, p.size).contains(x, y))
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
    /// widget, or of its corner. Returns false if it went down on none of
    /// them: on a free cell, or between or round the cards, where the mouse
    /// moves the window instead.
    pub fn press(&mut self, x: f32, y: f32) -> bool {
        self.aside.clear();
        self.due = None;
        if let Some(index) = self.close_at(x, y) {
            self.grab = Some(Grab::Close { index, over: true });
            return true;
        }
        if let Some(index) = self.handle_at(x, y) {
            self.grab = Some(Grab::Resize { index, size: self.items[index].size });
            self.selected = Some(index);
            return true;
        }
        let cell = self.board.cell_at(x, y);
        let index = self.card_at(x, y);
        self.grab = index.map(|index| {
            let at = self.items[index].at;
            Grab::Move { index, held: [cell[0].saturating_sub(at[0]), cell[1].saturating_sub(at[1])], to: at }
        });
        self.selected = index;
        index.is_some()
    }

    /// The mouse moved with the button down. Returns true if what is shown changed.
    pub fn drag(&mut self, x: f32, y: f32) -> bool {
        let cell = self.board.cell_at(x, y);
        let (cols, rows) = self.board.grid();
        let aside = self.aside.len();
        let next = match self.grab {
            Some(Grab::Move { index, held, to: was }) => {
                let size = self.items[index].size;
                let to = [
                    cell[0].saturating_sub(held[0]).min(cols.saturating_sub(size[0])),
                    cell[1].saturating_sub(held[1]).min(rows.saturating_sub(size[1])),
                ];
                if to != was {
                    self.moved_over(Some(index), size, to, Instant::now());
                }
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
            Some(Grab::New { .. }) | None => self.grab,
        };
        let changed = next != self.grab || self.aside.len() != aside;
        self.grab = next;
        changed
    }

    /// A new widget is carried in from the gallery, its middle now at `middle`,
    /// or off the picture (None). Returns true if what is shown changed.
    pub fn carry(&mut self, kind: Kind, size: [u8; 2], middle: Option<(f32, f32)>) -> bool {
        let to = middle.and_then(|(x, y)| self.board.nearest(x, y, size));
        let was = match self.grab {
            Some(Grab::New { to, .. }) => to,
            _ => {
                self.aside.clear();
                self.due = None;
                self.hover = None;
                None
            }
        };
        self.grab = Some(Grab::New { kind, size, to });
        if to == was {
            return false;
        }
        match to {
            Some(to) => self.moved_over(None, size, to, Instant::now()),
            None => {
                self.aside.clear();
                self.due = None;
            }
        }
        true
    }

    /// The widget being dragged, the one at `index` or a new one, of `size`, is
    /// over somewhere else now. Widgets moved aside stay so while it fits there
    /// only with them aside, and go back otherwise; if it is over others, they
    /// make way once it stays a while.
    fn moved_over(&mut self, index: Option<usize>, size: [u8; 2], to: [u8; 2], now: Instant) {
        let alone = layout::fits(self.board, &self.items, index, to, size);
        if alone || !self.lands(index, size, to) {
            self.aside.clear();
        }
        self.due = (!alone && self.aside.is_empty()).then(|| now + DWELL);
    }

    /// When the widgets in the way of the one being dragged make way, if it stays put.
    pub fn due(&self) -> Option<Instant> {
        self.due
    }

    /// Time passed: the widgets in the way of the one being dragged make way
    /// for it, if it stayed over them long enough and there is room. Returns
    /// true if what is shown changed.
    pub fn tick(&mut self, now: Instant) -> bool {
        if self.due.is_none_or(|due| now < due) {
            return false;
        }
        self.due = None;
        let way = match self.grab {
            Some(Grab::Move { index, to, .. }) => layout::make_way(self.board, &self.items, index, to),
            // As if it were the layout's last, there already.
            Some(Grab::New { kind, size, to: Some(to) }) => {
                let mut items = self.items.clone();
                items.push(Placed::new(kind.widget(), to, size));
                layout::make_way(self.board, &items, self.items.len(), to)
            }
            _ => None,
        };
        match way {
            Some(aside) => {
                self.aside = aside;
                true
            }
            None => false,
        }
    }

    /// The mouse came up: the widget lands where it was dragged, if it fits
    /// there, with the widgets that made way for it where they went, a new one
    /// as the layout's last; or the widget goes if its close button was
    /// clicked. Returns true if the layout changed.
    pub fn release(&mut self) -> bool {
        let items = self.with_aside();
        self.aside.clear();
        self.due = None;
        match self.grab.take() {
            Some(Grab::Close { index, over: true }) => return self.remove(index),
            Some(Grab::Move { index, to, .. }) => {
                let p = &self.items[index];
                if to != p.at && layout::fits(self.board, &items, Some(index), to, p.size) {
                    self.items = items;
                    self.items[index].at = to;
                    return true;
                }
            }
            Some(Grab::Resize { index, size }) if size != self.items[index].size => {
                self.items[index].size = size;
                return true;
            }
            Some(Grab::New { kind, size, to: Some(to) }) if layout::fits(self.board, &items, None, to, size) => {
                self.items = items;
                self.push(kind, size, to);
                return true;
            }
            _ => {}
        }
        false
    }

    /// Adds a widget of `kind` in `size` where there is room, nearest the cell
    /// `near`, as the layout's last. Returns false if there is none.
    pub fn add(&mut self, kind: Kind, size: [u8; 2], near: [u8; 2]) -> bool {
        let Some(at) = layout::free_place(self.board, &self.items, size, near) else { return false };
        self.push(kind, size, at);
        true
    }

    fn push(&mut self, kind: Kind, size: [u8; 2], at: [u8; 2]) {
        self.items.push(Placed::new(kind.widget(), at, size));
        self.selected = Some(self.items.len() - 1);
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
        self.aside.clear();
        self.due = None;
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
        assert_eq!(e.view().ghost, Some((Some(0), [8, 1], [2, 2], true)));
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
        assert_eq!(e.view().ghost, Some((Some(0), [3, 0], [2, 2], false)));
        assert!(!e.release());
        assert_eq!(e.items[0].at, [0, 0]);
    }

    #[test]
    fn widgets_in_the_way_make_room_once_the_dragged_one_stays() {
        let mut e = editor();
        let (x, y) = middle(&e, [0, 0]);
        e.press(x, y);
        let (x, y) = middle(&e, [4, 0]);
        e.drag(x, y);
        assert_eq!(e.view().ghost, Some((Some(0), [4, 0], [2, 2], false)));
        // Not at once, but once it stayed: the CPU moves the least way, next
        // to where the clock was, and the clock shows where it goes.
        assert!(!e.tick(Instant::now()));
        assert!(e.tick(Instant::now() + DWELL));
        let v = e.view();
        assert_eq!(v.ghost, Some((Some(0), [4, 0], [2, 2], true)));
        assert_eq!((v.items[0].at, v.items[1].at), ([4, 0], [2, 0]));
        // Nudged where it fits only with the CPU aside, the CPU stays aside.
        let (x, y) = middle(&e, [5, 0]);
        e.drag(x, y);
        assert_eq!(e.view().items[1].at, [2, 0]);
        assert_eq!(e.due(), None);
        // Taken where it fits anyway, the CPU goes back.
        let (x, y) = middle(&e, [10, 0]);
        assert!(e.drag(x, y));
        assert_eq!(e.view().items[1].at, [4, 0]);
        assert_eq!(e.due(), None);
        // Dropped over the CPU once it made way, both stay so.
        let (x, y) = middle(&e, [4, 0]);
        e.drag(x, y);
        assert!(e.due().is_some());
        e.tick(Instant::now() + DWELL);
        assert!(e.release());
        assert_eq!((e.items[0].at, e.items[1].at), ([4, 0], [2, 0]));
        assert_eq!((e.view().ghost, e.due()), (None, None));
    }

    #[test]
    fn a_widget_carried_in_from_the_gallery_lands_where_it_is_dropped() {
        let mut e = editor();
        let over = |e: &Editor, at: [u8; 2], size: [u8; 2]| {
            let r = e.board.rect(at, size);
            Some((r.mid_x(), r.mid_y()))
        };
        // Off the picture there is nothing to see, over it where it would land.
        assert!(!e.carry(Kind::Weather, [4, 2], None));
        assert_eq!(e.view().ghost, None);
        let middle = over(&e, [8, 1], [4, 2]);
        assert!(e.carry(Kind::Weather, [4, 2], middle));
        assert_eq!(e.view().ghost, Some((None, [8, 1], [4, 2], true)));
        // A little further it is still the same place; past the edge, the last one inside.
        assert!(!e.carry(Kind::Weather, [4, 2], middle.map(|(x, y)| (x + 20.0, y + 20.0))));
        assert!(e.carry(Kind::Weather, [4, 2], Some((1919.0, 399.0))));
        assert_eq!(e.view().ghost, Some((None, [16, 2], [4, 2], true)));
        // Taken off the picture and let go there, nothing is added.
        assert!(e.carry(Kind::Weather, [4, 2], None));
        assert!(!e.release());
        assert_eq!(e.items, editor().items);
        // Dropped, it is the last and selected.
        e.carry(Kind::Weather, [4, 2], middle);
        assert!(e.release());
        assert_eq!(e.items[2], Placed::new(Kind::Weather.widget(), [8, 1], [4, 2]));
        assert_eq!((e.items.len(), e.view().selected, e.view().ghost), (3, Some(2), None));
    }

    #[test]
    fn widgets_make_room_for_one_from_the_gallery() {
        let mut e = editor();
        let r = e.board.rect([4, 0], [2, 2]);
        let middle = Some((r.mid_x(), r.mid_y()));
        e.carry(Kind::Disk, [2, 2], middle);
        assert_eq!(e.view().ghost, Some((None, [4, 0], [2, 2], false)));
        // Let go at once, over the CPU: not added.
        assert!(!e.release());
        assert_eq!(e.items, editor().items);
        // Held there, the CPU makes way.
        e.carry(Kind::Disk, [2, 2], middle);
        assert!(e.tick(Instant::now() + DWELL));
        assert_eq!(e.view().ghost, Some((None, [4, 0], [2, 2], true)));
        // Taken off the picture, the CPU goes back; held again and dropped, both stay.
        assert!(e.carry(Kind::Disk, [2, 2], None));
        assert_eq!((e.view().items[1].at, e.due()), ([4, 0], None));
        e.carry(Kind::Disk, [2, 2], middle);
        e.tick(Instant::now() + DWELL);
        assert!(e.release());
        assert_eq!((e.items[2].widget.kind(), e.items[2].at), (Kind::Disk, [4, 0]));
        assert!(layout::fits(e.board, &e.items, Some(1), e.items[1].at, e.items[1].size));
        assert_ne!(e.items[1].at, [4, 0]);
    }

    #[test]
    fn a_widget_added_by_a_click_goes_where_there_is_room() {
        let mut e = editor();
        // From the top left, the first place free; near a cell, the place covering it.
        assert!(e.add(Kind::Memory, [2, 2], [0, 0]));
        assert_eq!(e.items[2].at, [2, 0]);
        assert!(e.add(Kind::Weather, [4, 2], [12, 3]));
        assert_eq!(e.items[3].at, [12, 2]);
        assert_eq!(e.view().selected, Some(3));
        // No room for one as wide as the strip.
        assert!(!e.add(Kind::Media, [20, 4], [0, 0]));
        assert_eq!(e.items.len(), 4);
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
    fn off_the_cards_the_mouse_holds_nothing() {
        let mut e = editor();
        let r = e.board.rect([4, 0], [2, 2]);
        // In the gap left of the CPU, and in the margin above it: nothing
        // lights, and a press there holds nothing, for the window to move.
        for (x, y) in [(r.x - 3.0, r.mid_y()), (r.mid_x(), r.y - 3.0)] {
            e.hover(Some((x, y)));
            assert_eq!(e.view().hover, None);
            assert!(!e.press(x, y));
            assert_eq!(e.view().selected, None);
            assert!(!e.drag(x + 200.0, y + 100.0));
            assert!(!e.release());
        }
        // A free cell lights, but a press on it holds nothing either.
        let (x, y) = middle(&e, [9, 3]);
        e.hover(Some((x, y)));
        assert_eq!(e.view().hover, Some(Hover::Cell([9, 3])));
        assert!(!e.press(x, y));
        // On the card, it holds the widget.
        assert!(e.press(r.x + 3.0, r.mid_y()));
        assert_eq!(e.view().selected, Some(1));
        assert_eq!(e.items, editor().items);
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
        assert!(e.add(Kind::Weather, [2, 2], [2, 2]));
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
