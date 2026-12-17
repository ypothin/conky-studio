//! Undo and redo of a layout being edited.

use super::Layout;

/// Steps kept.
const MAX: usize = 100;

/// Previous and undone states, and the last recorded one (the one shown when
/// nothing is in progress).
pub struct History {
    undo: Vec<Layout>,
    redo: Vec<Layout>,
    last: Layout,
}

impl History {
    /// Empty history, starting from `layout`.
    pub fn new(layout: Layout) -> History {
        History {
            undo: Vec::new(),
            redo: Vec::new(),
            last: layout,
        }
    }

    /// Records `current` as a step, if it changed.
    pub fn commit(&mut self, current: &Layout) {
        if *current == self.last {
            return;
        }
        let previous = std::mem::replace(&mut self.last, current.clone());
        self.undo.push(previous);
        if self.undo.len() > MAX {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// State before `current`, which can then be redone.
    pub fn undo(&mut self, current: &Layout) -> Option<Layout> {
        self.commit(current);
        let previous = self.undo.pop()?;
        self.redo.push(std::mem::replace(&mut self.last, previous.clone()));
        Some(previous)
    }

    /// State undone last, unless `current` was changed since.
    pub fn redo(&mut self, current: &Layout) -> Option<Layout> {
        self.commit(current);
        let next = self.redo.pop()?;
        self.undo.push(std::mem::replace(&mut self.last, next.clone()));
        Some(next)
    }

    /// Is there something to undo, to redo?
    pub fn available(&self, current: &Layout) -> (bool, bool) {
        let pending = *current != self.last;
        (pending || !self.undo.is_empty(), !pending && !self.redo.is_empty())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(width: u32) -> Layout {
        let mut l = Layout::default();
        l.width = width;
        l
    }

    #[test]
    fn steps_are_undone_and_redone() {
        let mut h = History::new(wide(1));
        assert_eq!(h.available(&wide(1)), (false, false));
        assert!(h.undo(&wide(1)).is_none() && h.redo(&wide(1)).is_none());
        h.commit(&wide(2));
        h.commit(&wide(2));
        // A change not recorded yet is a step too.
        assert_eq!(h.available(&wide(3)), (true, false));
        assert_eq!(h.undo(&wide(3)), Some(wide(2)));
        assert_eq!(h.undo(&wide(2)), Some(wide(1)), "the same state twice is one step");
        assert_eq!(h.available(&wide(1)), (false, true));
        assert_eq!(h.redo(&wide(1)), Some(wide(2)));
        // A new change forgets what was undone.
        assert_eq!(h.available(&wide(9)), (true, false));
        assert!(h.redo(&wide(9)).is_none());
        assert_eq!(h.undo(&wide(9)), Some(wide(2)));
    }

    #[test]
    fn old_steps_are_forgotten() {
        let mut h = History::new(wide(0));
        for w in 1..=150 {
            h.commit(&wide(w));
        }
        let (mut current, mut steps) = (wide(150), 0);
        while let Some(l) = h.undo(&current) {
            (current, steps) = (l, steps + 1);
        }
        assert_eq!((steps, current.width), (MAX, 50));
    }
}
