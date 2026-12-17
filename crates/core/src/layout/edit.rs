//! Operations of the editor on the selection: what lies under the mouse,
//! moving, resizing, centring, copying, adding. No widget here: the interface
//! only passes on clicks and keys, and shows the result.

use super::{Layout, MIN_ELEMENT_WIDTH, Panel, Placed, element_height};
use crate::blocks::Block;
use crate::tr;

/// Snapping grid step, in pixels.
const SNAP: f64 = 5.0;
/// Space between an element and the one added below it.
const GAP: f64 = 8.0;

/// Selection: a block, or an element of a block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sel {
    Panel(usize),
    Element(usize, usize),
}

impl Sel {
    /// The block, or the block of the element.
    pub fn panel(self) -> usize {
        match self {
            Sel::Panel(p) | Sel::Element(p, _) => p,
        }
    }
}

/// What the mouse changes, with the values at the start of the drag.
#[derive(Debug, Clone)]
pub enum Drag {
    Move {
        x: i32,
        y: i32,
    },
    ResizePanel {
        width: u32,
        height: u32,
    },
    ResizeElement {
        width: u32,
    },
    /// Corner handle: the element grows or shrinks keeping its proportions.
    ScaleElement {
        from: Box<Placed>,
        height: f64,
    },
}

/// What "copy" keeps, for "paste".
#[derive(Debug, Clone)]
pub enum Clip {
    Element(Placed),
    Panel(Panel),
}

/// Result of [`Layout::scale`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scaled {
    Done,
    /// The selection does not exist.
    Nothing,
    /// The block already takes all the room.
    FrameFull,
}

/// Centre line of the frame or of a block.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Guide {
    pub from: (f64, f64),
    pub to: (f64, f64),
    /// The selection sits exactly on it.
    pub centred: bool,
}

fn snap(v: f64) -> f64 {
    (v / SNAP).round() * SNAP
}

/// Start of a span of length `size` dragged to `start` in `extent`: pulled to
/// the centre within `magnet`, otherwise on the grid; always inside.
fn place(start: f64, size: f64, extent: f64, magnet: Option<f64>) -> i32 {
    let centred = ((extent - size) / 2.0).round();
    let near = start != centred && magnet.is_some_and(|m| (start - centred).abs() <= m);
    let v = if near { centred } else { snap(start) };
    v.clamp(0.0, (extent - size).max(0.0)) as i32
}

fn middle(outer: f64, inner: f64) -> i32 {
    ((outer - inner) / 2.0).round().max(0.0) as i32
}

/// Bottom of the lowest element of a block.
fn bottom(panel: &Panel, catalog: &[Block]) -> f64 {
    panel
        .elements
        .iter()
        .map(|e| f64::from(e.y) + element_height(e, catalog))
        .fold(0.0, f64::max)
}

impl Panel {
    fn area(&self) -> (f64, f64, f64, f64) {
        (
            f64::from(self.x),
            f64::from(self.y),
            f64::from(self.width),
            f64::from(self.height),
        )
    }
}

impl Layout {
    pub fn element(&self, pi: usize, ei: usize) -> Option<&Placed> {
        self.panels.get(pi)?.elements.get(ei)
    }

    pub fn exists(&self, sel: Sel) -> bool {
        match sel {
            Sel::Panel(pi) => pi < self.panels.len(),
            Sel::Element(pi, ei) => self.element(pi, ei).is_some(),
        }
    }

    /// Locked, itself or with its block?
    pub fn is_locked(&self, sel: Sel) -> bool {
        let Some(p) = self.panels.get(sel.panel()) else {
            return false;
        };
        p.locked || matches!(sel, Sel::Element(_, ei) if p.elements.get(ei).is_some_and(|e| e.locked))
    }

    /// What lies under a point of the frame: the handles of the selection, then
    /// the elements and blocks, the top one first. `zoom` is the scale of the
    /// preview (the handles keep their size on screen). Hidden and locked layers
    /// let the click through.
    pub fn hit(
        &self,
        (fx, fy): (f64, f64),
        zoom: f64,
        selected: Option<Sel>,
        catalog: &[Block],
    ) -> Option<(Sel, Drag)> {
        let near = |a: f64, b: f64, tol: f64| (a - b).abs() <= tol / zoom;
        match selected.filter(|s| !self.is_locked(*s)) {
            Some(sel @ Sel::Element(pi, ei)) => {
                if let Some(p) = self.panels.get(pi)
                    && let Some(e) = p.elements.get(ei)
                {
                    let (ex, ey) = (f64::from(p.x + e.x), f64::from(p.y + e.y));
                    let (ew, eh) = (f64::from(e.width), element_height(e, catalog));
                    if near(fx, ex + ew + 2.0, 8.0) && near(fy, ey + eh + 2.0, 8.0) {
                        let from = Box::new(e.clone());
                        return Some((sel, Drag::ScaleElement { from, height: eh }));
                    }
                    if near(fx, ex + ew, 8.0) && fy >= ey && fy <= ey + eh {
                        return Some((sel, Drag::ResizeElement { width: e.width }));
                    }
                }
            }
            Some(sel @ Sel::Panel(pi)) => {
                if let Some(p) = self.panels.get(pi) {
                    let (x, y, w, h) = p.area();
                    if near(fx, x + w, 10.0) && near(fy, y + h, 10.0) {
                        let (width, height) = (p.width, p.height);
                        return Some((sel, Drag::ResizePanel { width, height }));
                    }
                }
            }
            None => {}
        }
        let inside =
            |x: f64, y: f64, w: f64, h: f64| fx >= x - 2.0 && fx <= x + w + 2.0 && fy >= y - 2.0 && fy <= y + h + 2.0;
        for (pi, p) in self.panels.iter().enumerate().rev() {
            if p.hidden || p.locked {
                continue;
            }
            for (ei, e) in p.elements.iter().enumerate().rev() {
                if e.hidden || e.locked {
                    continue;
                }
                let (ex, ey) = (f64::from(p.x + e.x), f64::from(p.y + e.y));
                if inside(ex, ey, f64::from(e.width), element_height(e, catalog)) {
                    return Some((Sel::Element(pi, ei), Drag::Move { x: e.x, y: e.y }));
                }
            }
            let (x, y, w, h) = p.area();
            if inside(x, y, w, h) {
                return Some((Sel::Panel(pi), Drag::Move { x: p.x, y: p.y }));
            }
        }
        None
    }

    /// Applies a drag of (`dx`, `dy`) pixels of the frame since its start. A
    /// moved item sticks to the centre within `magnet` pixels.
    pub fn drag(
        &mut self,
        sel: Sel,
        drag: &Drag,
        (dx, dy): (f64, f64),
        magnet: Option<f64>,
        catalog: &[Block],
    ) -> bool {
        let (fw, fh) = (f64::from(self.width), f64::from(self.height));
        let Some(p) = self.panels.get_mut(sel.panel()) else {
            return false;
        };
        let (px, py, pw, ph) = p.area();
        match (sel, drag) {
            (Sel::Panel(_), Drag::Move { x, y }) => {
                p.x = place(f64::from(*x) + dx, pw, fw, magnet);
                p.y = place(f64::from(*y) + dy, ph, fh, magnet);
            }
            (Sel::Panel(_), Drag::ResizePanel { width, height }) => {
                p.width = snap(f64::from(*width) + dx).clamp(40.0, (fw - px).max(40.0)) as u32;
                p.height = snap(f64::from(*height) + dy).clamp(30.0, (fh - py).max(30.0)) as u32;
            }
            (Sel::Panel(_), _) => return false,
            (Sel::Element(pi, ei), drag) => {
                let Some(e) = p.elements.get_mut(ei) else {
                    return false;
                };
                match drag {
                    Drag::Move { x, y } => {
                        let height = element_height(e, catalog);
                        e.x = place(f64::from(*x) + dx, f64::from(e.width), pw, magnet);
                        e.y = place(f64::from(*y) + dy, height, ph, magnet);
                    }
                    Drag::ResizeElement { width } => {
                        e.width = snap(f64::from(*width) + dx).clamp(40.0, (pw - f64::from(e.x)).max(40.0)) as u32;
                    }
                    Drag::ScaleElement { from, height } => {
                        let Some(block) = catalog.iter().find(|b| b.id == from.kind) else {
                            return false;
                        };
                        // Drag projected on the diagonal of the element, width on the grid.
                        let (w, h) = (f64::from(from.width), height.max(1.0));
                        let factor = 1.0 + (dx * w + dy * h) / (w * w + h * h);
                        *e = from.scaled(block, snap(w * factor).max(MIN_ELEMENT_WIDTH) / w);
                    }
                    Drag::ResizePanel { .. } => {}
                }
                self.fit_block_to_element(pi, ei, catalog);
            }
        }
        true
    }

    /// Moves the selection by a few pixels (arrow keys).
    pub fn nudge(&mut self, sel: Sel, dx: i32, dy: i32, catalog: &[Block]) {
        match sel {
            Sel::Panel(pi) => {
                if let Some(p) = self.panels.get_mut(pi) {
                    p.x = (p.x + dx).max(0);
                    p.y = (p.y + dy).max(0);
                }
            }
            Sel::Element(pi, ei) => {
                if let Some(e) = self.panels.get_mut(pi).and_then(|p| p.elements.get_mut(ei)) {
                    e.x = (e.x + dx).max(0);
                    e.y = (e.y + dy).max(0);
                }
                self.fit_block_to_element(pi, ei, catalog);
            }
        }
    }

    /// Enlarges (`factor` > 1) or shrinks the selection keeping its proportions:
    /// an element (its block grows with it), a block with its elements within
    /// the frame.
    pub fn scale(&mut self, sel: Sel, factor: f64, catalog: &[Block]) -> Scaled {
        let (fw, fh) = (f64::from(self.width), f64::from(self.height));
        let Some(p) = self.panels.get_mut(sel.panel()) else {
            return Scaled::Nothing;
        };
        match sel {
            Sel::Element(pi, ei) => {
                let Some(e) = p.elements.get_mut(ei) else {
                    return Scaled::Nothing;
                };
                let Some(block) = catalog.iter().find(|b| b.id == e.kind) else {
                    return Scaled::Nothing;
                };
                *e = e.scaled(block, factor);
                self.fit_block_to_element(pi, ei, catalog);
            }
            Sel::Panel(_) => {
                let (x, y, w, h) = p.area();
                let fit = ((fw - x) / w).min((fh - y) / h);
                let f = if factor > 1.0 { factor.min(fit.max(1.0)) } else { factor };
                if (f - 1.0).abs() < 1e-3 {
                    return Scaled::FrameFull;
                }
                *p = p.scaled(catalog, f);
            }
        }
        Scaled::Done
    }

    /// Centres the selection horizontally and / or vertically: an element in
    /// its block, a block in the frame.
    pub fn center(&mut self, sel: Sel, h: bool, v: bool, catalog: &[Block]) {
        let (fw, fh) = (f64::from(self.width), f64::from(self.height));
        let Some(p) = self.panels.get_mut(sel.panel()) else {
            return;
        };
        let (_, _, pw, ph) = p.area();
        match sel {
            Sel::Panel(_) => {
                if h {
                    p.x = middle(fw, pw);
                }
                if v {
                    p.y = middle(fh, ph);
                }
            }
            Sel::Element(pi, ei) => {
                let Some(e) = p.elements.get_mut(ei) else { return };
                if h {
                    e.x = middle(pw, f64::from(e.width));
                }
                if v {
                    e.y = middle(ph, element_height(e, catalog));
                }
                self.fit_block_to_element(pi, ei, catalog);
            }
        }
    }

    /// Centre lines of the frame, then of the block in use.
    pub fn guides(&self, selected: Option<Sel>, catalog: &[Block]) -> Vec<Guide> {
        let panel = selected.and_then(|s| self.panels.get(s.panel()));
        // Centre of the selection, to know which line it sits on.
        let centre = panel.and_then(|p| {
            let (x, y, w, h) = p.area();
            match selected? {
                Sel::Panel(_) => Some((x + w / 2.0, y + h / 2.0)),
                Sel::Element(_, ei) => {
                    let e = p.elements.get(ei)?;
                    Some((
                        x + f64::from(e.x) + f64::from(e.width) / 2.0,
                        y + f64::from(e.y) + element_height(e, catalog) / 2.0,
                    ))
                }
            }
        });
        let mut lines = Vec::new();
        // `mine`: the area the selection moves in.
        let mut cross = |(x, y, w, h): (f64, f64, f64, f64), mine: bool| {
            let (mx, my) = (x + w / 2.0, y + h / 2.0);
            let centre = centre.filter(|_| mine);
            lines.push(Guide {
                from: (mx, y),
                to: (mx, y + h),
                centred: centre.is_some_and(|c| (c.0 - mx).abs() <= 0.5),
            });
            lines.push(Guide {
                from: (x, my),
                to: (x + w, my),
                centred: centre.is_some_and(|c| (c.1 - my).abs() <= 0.5),
            });
        };
        let frame = (0.0, 0.0, f64::from(self.width), f64::from(self.height));
        cross(frame, matches!(selected, Some(Sel::Panel(_))));
        if let Some(p) = panel {
            cross(p.area(), matches!(selected, Some(Sel::Element(..))));
        }
        lines
    }

    /// Removes a block or an element. Returns what to select next.
    pub fn remove(&mut self, sel: Sel) -> Option<Sel> {
        match sel {
            Sel::Panel(pi) => {
                if pi < self.panels.len() {
                    self.panels.remove(pi);
                }
                None
            }
            Sel::Element(pi, ei) => {
                if let Some(p) = self.panels.get_mut(pi)
                    && ei < p.elements.len()
                {
                    p.elements.remove(ei);
                }
                Some(Sel::Panel(pi))
            }
        }
    }

    pub fn copy(&self, sel: Sel) -> Option<Clip> {
        match sel {
            Sel::Panel(pi) => self.panels.get(pi).cloned().map(Clip::Panel),
            Sel::Element(pi, ei) => self.element(pi, ei).cloned().map(Clip::Element),
        }
    }

    /// Pastes a copy: an element right below the selected one (so pasting again
    /// stacks them) or at the bottom of the selected block; a block below the
    /// others. Blocks and frame grow to fit. Returns the new item.
    pub fn paste(&mut self, clip: Clip, selected: Option<Sel>, catalog: &[Block]) -> Option<Sel> {
        match clip {
            Clip::Panel(mut panel) => {
                panel.locked = false;
                panel.y = self.next_row();
                Some(Sel::Panel(self.push_panel(panel)))
            }
            Clip::Element(mut e) => {
                let pi = self.target(selected);
                let panel = self.panels.get_mut(pi)?;
                let under = match selected {
                    Some(Sel::Element(_, ei)) => panel.elements.get(ei),
                    _ => None,
                };
                let (x, y) = match under {
                    Some(u) => (u.x, f64::from(u.y) + element_height(u, catalog) + GAP),
                    None if panel.elements.is_empty() => (10, 10.0),
                    None => (10, bottom(panel, catalog) + GAP),
                };
                e.locked = false;
                e.x = x;
                e.y = snap(y) as i32;
                panel.elements.push(e);
                let ei = panel.elements.len() - 1;
                self.fit_block_to_element(pi, ei, catalog);
                Some(Sel::Element(pi, ei))
            }
        }
    }

    /// Copy of a block or of an element, slightly lower. Returns it.
    pub fn duplicate(&mut self, sel: Sel) -> Option<Sel> {
        match sel {
            Sel::Panel(pi) => {
                let mut copy = self.panels.get(pi)?.clone();
                copy.locked = false;
                copy.x += 20;
                copy.y += 20;
                self.panels.push(copy);
                Some(Sel::Panel(self.panels.len() - 1))
            }
            Sel::Element(pi, ei) => {
                let p = self.panels.get_mut(pi)?;
                let mut copy = p.elements.get(ei)?.clone();
                copy.locked = false;
                copy.y += 20;
                p.elements.push(copy);
                Some(Sel::Element(pi, p.elements.len() - 1))
            }
        }
    }

    /// Adds an empty block below the others. Returns its position.
    pub fn add_panel(&mut self) -> usize {
        let name = tr!("Block {}", self.panels.len() + 1);
        let mut panel = Panel::new(name, 10, self.next_row());
        panel.width = panel.width.min(self.width.saturating_sub(20).max(40));
        self.push_panel(panel)
    }

    /// Adds an element. `at` (from a drop): in the block under that point,
    /// there; outside any block, in a new block there. Otherwise: below the
    /// others in the selected block (or the last one, or a new one).
    pub fn add_element(
        &mut self,
        block: &Block,
        at: Option<(f64, f64)>,
        selected: Option<Sel>,
        catalog: &[Block],
    ) -> Option<Sel> {
        let (pi, spot) = match at {
            Some((fx, fy)) => {
                let under = self.panels.iter().rposition(|p| {
                    let (x, y, w, h) = p.area();
                    fx >= x && fy >= y && fx < x + w && fy < y + h
                });
                match under {
                    Some(pi) => {
                        let (x, y, ..) = self.panels[pi].area();
                        (pi, Some((fx - x, fy - y)))
                    }
                    None => {
                        let pi = self.add_panel();
                        self.panels[pi].x = snap(fx.max(0.0)) as i32;
                        self.panels[pi].y = snap(fy.max(0.0)) as i32;
                        (pi, Some((10.0, 10.0)))
                    }
                }
            }
            None => (self.target(selected), None),
        };
        let panel = self.panels.get_mut(pi)?;
        let mut e = Placed::new(block, 10, 10);
        e.width = e.width.min(panel.width.saturating_sub(20).max(40));
        if let Some((x, y)) = spot {
            e.x = snap(x).clamp(0.0, f64::from(panel.width.saturating_sub(e.width))) as i32;
            e.y = snap(y.max(0.0)) as i32;
        } else if !panel.elements.is_empty() {
            e.y = snap(bottom(panel, catalog) + GAP) as i32;
        }
        panel.elements.push(e);
        let ei = panel.elements.len() - 1;
        self.fit_block_to_element(pi, ei, catalog);
        Some(Sel::Element(pi, ei))
    }

    /// Frame fitted to the blocks (with a 10 px margin).
    pub fn fit_frame(&mut self) -> bool {
        if self.panels.is_empty() {
            return false;
        }
        let (w, h) = self.extent();
        self.width = w + 10;
        self.height = h + 10;
        true
    }

    /// Moves layer `from` onto layer `target`: into its block, right after it
    /// in the drawing order (on top), or right before. Returns its new place.
    pub fn drop_layer(&mut self, from: Sel, target: Sel, above: bool, catalog: &[Block]) -> Sel {
        let slot = match (from, target) {
            (Sel::Panel(_), Sel::Panel(p)) => p + usize::from(above),
            (Sel::Panel(_), Sel::Element(p, _)) => p,
            (Sel::Element(..), Sel::Element(_, e)) => e + usize::from(above),
            // On a block: on top of its elements.
            (Sel::Element(..), Sel::Panel(_)) => usize::MAX,
        };
        self.move_layer(from, target.panel(), slot, catalog)
    }

    /// Moves a layer one step up or down: an element in its block, a block among
    /// the others. `None`: it is already at the bottom.
    pub fn raise(&mut self, sel: Sel, up: bool, catalog: &[Block]) -> Option<Sel> {
        let i = match sel {
            Sel::Panel(i) | Sel::Element(_, i) => i,
        };
        // Slots are counted with the layer still in place.
        let slot = if up { i + 2 } else { i.checked_sub(1)? };
        Some(self.move_layer(sel, sel.panel(), slot, catalog))
    }

    fn move_layer(&mut self, from: Sel, pi: usize, slot: usize, catalog: &[Block]) -> Sel {
        match from {
            Sel::Panel(p) => Sel::Panel(self.move_panel(p, slot)),
            Sel::Element(p, e) => {
                let (p, e) = self.move_element((p, e), (pi, slot), catalog);
                Sel::Element(p, e)
            }
        }
    }

    /// Block an element is added to: the selected one, else the last, else a
    /// new one.
    fn target(&mut self, selected: Option<Sel>) -> usize {
        match selected {
            Some(sel) => sel.panel(),
            None if self.panels.is_empty() => self.add_panel(),
            None => self.panels.len() - 1,
        }
    }

    /// Vertical position of a block put below all the others.
    fn next_row(&self) -> i32 {
        let bottom = self.panels.iter().map(|p| p.y + p.height as i32).max();
        bottom.map_or(10, |b| b + 10)
    }

    /// Adds a block on top; the frame grows to contain it.
    fn push_panel(&mut self, panel: Panel) -> usize {
        self.width = self.width.max(panel.x.max(0) as u32 + panel.width);
        self.height = self.height.max(panel.y.max(0) as u32 + panel.height);
        self.panels.push(panel);
        self.panels.len() - 1
    }

    /// Right and bottom edges of the blocks.
    fn extent(&self) -> (u32, u32) {
        let right = self.panels.iter().map(|p| p.x.max(0) as u32 + p.width).max();
        let bottom = self.panels.iter().map(|p| p.y.max(0) as u32 + p.height).max();
        (right.unwrap_or(0), bottom.unwrap_or(0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks;

    fn find<'a>(catalog: &'a [Block], id: &str) -> &'a Block {
        catalog.iter().find(|b| b.id == id).unwrap()
    }

    /// Two blocks of 200 × 100 in a frame of 400 × 300: A at (0, 0) with an
    /// element at (10, 10), B at (0, 150), empty.
    fn sample(catalog: &[Block]) -> Layout {
        let mut l = Layout::default();
        (l.width, l.height) = (400, 300);
        for (name, y) in [("A", 0), ("B", 150)] {
            let mut p = Panel::new(name.into(), 0, y);
            (p.width, p.height) = (200, 100);
            l.panels.push(p);
        }
        let mut e = Placed::new(find(catalog, "rule"), 10, 10);
        e.width = 100;
        l.panels[0].elements.push(e);
        l
    }

    const A: Sel = Sel::Panel(0);
    const B: Sel = Sel::Panel(1);
    const E: Sel = Sel::Element(0, 0);

    #[test]
    fn the_mouse_finds_the_top_layer_and_the_handles() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        let at = |l: &Layout, x, y, sel| l.hit((x, y), 1.0, sel, &c).map(|(s, _)| s);
        assert_eq!(at(&l, 15.0, 12.0, None), Some(E));
        assert_eq!(at(&l, 190.0, 90.0, None), Some(A));
        assert_eq!(at(&l, 50.0, 200.0, None), Some(B));
        assert_eq!(at(&l, 300.0, 50.0, None), None);

        // The handles only exist on the selection.
        let height = element_height(&l.panels[0].elements[0], &c);
        let corner = (112.0, 12.0 + height);
        let drag = |l: &Layout, p, zoom, sel| l.hit(p, zoom, sel, &c).map(|(_, d)| d);
        assert!(matches!(
            drag(&l, corner, 1.0, Some(E)),
            Some(Drag::ScaleElement { .. })
        ));
        assert!(matches!(drag(&l, corner, 1.0, None), Some(Drag::Move { .. })));
        let far = (205.0, 105.0);
        assert!(matches!(drag(&l, far, 1.0, Some(A)), Some(Drag::ResizePanel { .. })));
        assert!(drag(&l, far, 4.0, Some(A)).is_none(), "same size on screen when zoomed");

        l.panels[0].elements[0].locked = true;
        assert_eq!(at(&l, 15.0, 12.0, None), Some(A), "locked: through it");
        l.panels[0].hidden = true;
        assert_eq!(at(&l, 15.0, 12.0, None), None);
        l.panels[1].locked = true;
        assert!(l.is_locked(B) && l.is_locked(E) && !l.is_locked(A));
    }

    #[test]
    fn dragging_snaps_sticks_to_the_centre_and_stays_inside() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        let start = Drag::Move { x: 0, y: 0 };
        let mut to = |dx, dy, magnet| {
            assert!(l.drag(A, &start, (dx, dy), magnet, &c));
            (l.panels[0].x, l.panels[0].y)
        };
        assert_eq!(to(13.0, 41.0, None), (15, 40), "on the grid");
        assert_eq!(to(96.0, 0.0, Some(6.0)), (100, 0), "centred in the frame");
        assert_eq!(to(93.0, 0.0, Some(6.0)), (95, 0), "too far from the centre");
        assert_eq!(to(-50.0, 900.0, None), (0, 200), "inside the frame");

        let (width, height) = (200, 100);
        l.drag(A, &Drag::ResizePanel { width, height }, (-500.0, 500.0), None, &c);
        assert_eq!((l.panels[0].width, l.panels[0].height), (40, 100));
        assert!(!l.drag(Sel::Panel(9), &start, (1.0, 1.0), None, &c));
        assert!(!l.drag(Sel::Element(0, 9), &start, (1.0, 1.0), None, &c));
    }

    #[test]
    fn scaling_from_the_corner_starts_from_the_original() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        let from = Box::new(l.panels[0].elements[0].clone());
        let height = element_height(&from, &c);
        let drag = Drag::ScaleElement { from, height };
        l.drag(E, &drag, (150.0, 0.0), None, &c);
        assert!(l.panels[0].elements[0].width > 200);
        assert!(l.panels[0].width > 200, "the block follows");
        l.drag(E, &drag, (0.0, 0.0), None, &c);
        assert_eq!(l.panels[0].elements[0].width, 100, "back to the start");
        l.drag(E, &drag, (-900.0, 0.0), None, &c);
        assert_eq!(f64::from(l.panels[0].elements[0].width), MIN_ELEMENT_WIDTH);
    }

    #[test]
    fn scaling_a_block_stops_at_the_frame() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        assert_eq!(l.scale(A, 10.0, &c), Scaled::Done);
        assert!(l.panels[0].width <= 400 && l.panels[0].height <= 300);
        assert_eq!(l.scale(A, 1.1, &c), Scaled::FrameFull);
        assert_eq!(l.scale(A, 0.5, &c), Scaled::Done);
        assert_eq!(l.scale(Sel::Panel(9), 1.1, &c), Scaled::Nothing);
        assert_eq!(l.scale(E, 1.1, &c), Scaled::Done);
    }

    #[test]
    fn centring_matches_the_guides() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        let on = |l: &Layout, sel| l.guides(sel, &c).iter().map(|g| g.centred).collect::<Vec<_>>();
        assert_eq!(on(&l, None), [false, false], "the frame only");
        assert_eq!(on(&l, Some(A)), [false; 4]);
        l.center(A, true, false, &c);
        assert_eq!((l.panels[0].x, l.panels[0].y), (100, 0));
        assert_eq!(on(&l, Some(A)), [true, false, false, false]);
        l.center(E, true, true, &c);
        assert_eq!(l.panels[0].elements[0].x, 50);
        assert_eq!(on(&l, Some(E)), [false, false, true, true]);
        l.nudge(E, -1, 0, &c);
        assert_eq!(on(&l, Some(E)), [false, false, false, true]);
        l.nudge(E, -500, 0, &c);
        assert_eq!(l.panels[0].elements[0].x, 0);
    }

    #[test]
    fn pasting_stacks_and_grows() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        l.panels[0].elements[0].locked = true;
        let element = l.copy(E).unwrap();
        let mut sel = E;
        for n in 1..=6 {
            let previous = l.element(0, n - 1).unwrap().y;
            sel = l.paste(element.clone(), Some(sel), &c).unwrap();
            assert_eq!(sel, Sel::Element(0, n));
            let e = l.element(0, n).unwrap();
            assert!(e.y > previous && !e.locked);
        }
        assert!(l.panels[0].height > 100 && l.panels[1].y > 150, "B moved down");

        let panel = l.copy(B).unwrap();
        assert_eq!(l.paste(panel, None, &c), Some(Sel::Panel(2)));
        let (p, q) = (&l.panels[1], &l.panels[2]);
        assert_eq!(q.y, p.y + p.height as i32 + 10);
        assert!(l.height >= q.y as u32 + q.height);
        assert!(l.copy(Sel::Panel(9)).is_none());

        // In an empty theme: a new block.
        let mut l = Layout::default();
        assert_eq!(l.paste(element, None, &c), Some(E));
        assert_eq!((l.panels[0].elements[0].x, l.panels[0].elements[0].y), (10, 10));
    }

    #[test]
    fn elements_go_where_they_are_dropped() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        let block = find(&c, "rule");
        // In the block under the pointer.
        assert_eq!(
            l.add_element(block, Some((3.0, 182.0)), Some(A), &c),
            Some(Sel::Element(1, 0))
        );
        let e = l.element(1, 0).unwrap();
        assert_eq!((e.x, e.y), (5, 30));
        // Outside: a new block there.
        assert_eq!(
            l.add_element(block, Some((252.0, 20.0)), None, &c),
            Some(Sel::Element(2, 0))
        );
        assert_eq!((l.panels[2].x, l.panels[2].y), (250, 20));
        // From the palette: below the others in the selected block.
        assert_eq!(l.add_element(block, None, Some(A), &c), Some(Sel::Element(0, 1)));
        assert!(l.element(0, 1).unwrap().y > l.element(0, 0).unwrap().y);
        assert_eq!(
            l.add_element(block, None, None, &c),
            Some(Sel::Element(2, 1)),
            "the last one"
        );
    }

    #[test]
    fn removing_and_duplicating() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        assert_eq!(l.duplicate(E), Some(Sel::Element(0, 1)));
        assert_eq!(l.duplicate(A), Some(Sel::Panel(2)));
        assert_eq!((l.panels[2].x, l.panels[2].elements.len()), (20, 2));
        assert_eq!(l.remove(E), Some(A));
        assert_eq!(l.remove(A), None);
        assert_eq!(l.panels.len(), 2);
        assert!(l.exists(B) && !l.exists(Sel::Panel(2)) && !l.exists(Sel::Element(0, 0)));
        assert!(l.duplicate(Sel::Element(0, 5)).is_none());

        assert!(l.fit_frame());
        assert_eq!((l.width, l.height), (230, 260));
        assert!(!Layout::default().fit_frame());
    }

    #[test]
    fn layers_are_reordered() {
        let c = blocks::catalog();
        let mut l = sample(&c);
        assert_eq!(l.raise(A, true, &c), Some(B));
        assert_eq!(l.raise(B, true, &c), Some(B), "already on top");
        assert_eq!(l.raise(A, false, &c), None, "already at the bottom");
        assert_eq!(l.drop_layer(B, A, false, &c), A);
        assert_eq!(l.panels[0].name, "A");
        assert_eq!(l.drop_layer(E, B, true, &c), Sel::Element(1, 0));
        assert!(l.panels[0].elements.is_empty());
    }
}
