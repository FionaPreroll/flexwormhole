// SPDX-License-Identifier: GPL-3.0-only
//! D-pad focus navigation.
//!
//! Slint has no built-in arrow-key navigation between elements, so the app
//! keeps keyboard focus on one root `FocusScope` and tracks a *virtual* focus
//! here. The screen is split into regions (a sidebar, a list, a button row).
//! Arrow keys move within a region along its axis; at the region's edge, or
//! across its axis, they jump to the linked neighbour region. Each region
//! remembers its last index, like Android's Leanback focus regions.

/// A direction pressed on the remote's D-pad.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    fn slot(self) -> usize {
        match self {
            Dir::Up => 0,
            Dir::Down => 1,
            Dir::Left => 2,
            Dir::Right => 3,
        }
    }

    pub fn opposite(self) -> Dir {
        match self {
            Dir::Up => Dir::Down,
            Dir::Down => Dir::Up,
            Dir::Left => Dir::Right,
            Dir::Right => Dir::Left,
        }
    }
}

/// The direction in which a region's items are laid out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Vertical,
    Horizontal,
    /// Rows of this many items, filled left to right, e.g. a keyboard.
    Grid(usize),
    /// The owner moves the focus inside the region itself; arrow keys
    /// that reach move_focus() leave it.
    Custom,
}

pub type RegionId = usize;

#[derive(Debug)]
struct Region {
    len: usize,
    axis: Axis,
    index: usize,
    neighbours: [Option<RegionId>; 4],
}

/// Virtual focus over a set of linked regions.
#[derive(Debug, Default)]
pub struct FocusNav {
    regions: Vec<Region>,
    current: RegionId,
}

impl FocusNav {
    pub fn new() -> Self {
        Self::default()
    }

    /// Adds a region with `len` focusable items. The first region added
    /// starts out focused.
    pub fn add_region(&mut self, len: usize, axis: Axis) -> RegionId {
        self.regions.push(Region {
            len,
            axis,
            index: 0,
            neighbours: [None; 4],
        });
        self.regions.len() - 1
    }

    /// Makes `dir` from `from` lead to `to`, and the opposite way back.
    pub fn link(&mut self, from: RegionId, dir: Dir, to: RegionId) {
        self.regions[from].neighbours[dir.slot()] = Some(to);
        self.regions[to].neighbours[dir.opposite().slot()] = Some(from);
    }

    /// Makes `dir` from `from` lead to `to` without a way back.
    pub fn link_one_way(&mut self, from: RegionId, dir: Dir, to: RegionId) {
        self.regions[from].neighbours[dir.slot()] = Some(to);
    }

    /// Changes the direction in which a region's items are laid out, e.g.
    /// when the screen turns from landscape to portrait.
    pub fn set_axis(&mut self, region: RegionId, axis: Axis) {
        self.regions[region].axis = axis;
    }

    /// Removes all links between regions, before linking them anew.
    pub fn clear_links(&mut self) {
        for r in &mut self.regions {
            r.neighbours = [None; 4];
        }
    }

    /// Updates a region's item count, e.g. after a folder was opened.
    pub fn set_len(&mut self, region: RegionId, len: usize) {
        let r = &mut self.regions[region];
        r.len = len;
        r.index = r.index.min(len.saturating_sub(1));
    }

    /// Number of items in a region.
    pub fn len(&self, region: RegionId) -> usize {
        self.regions[region].len
    }

    /// The focused region and the index of the focused item in it.
    pub fn focused(&self) -> (RegionId, usize) {
        (self.current, self.regions[self.current].index)
    }

    /// Focuses an item directly, e.g. after a touch or a mouse click.
    /// Returns false if the item does not exist.
    pub fn focus(&mut self, region: RegionId, index: usize) -> bool {
        match self.regions.get_mut(region) {
            Some(r) if index < r.len => {
                r.index = index;
                self.current = region;
                true
            }
            _ => false,
        }
    }

    /// Focuses a region at its remembered index. Returns false if it is empty.
    pub fn focus_region(&mut self, region: RegionId) -> bool {
        if self.regions[region].len == 0 {
            return false;
        }
        self.current = region;
        true
    }

    /// Handles a D-pad press. Returns true if the focus moved.
    pub fn move_focus(&mut self, dir: Dir) -> bool {
        let r = &mut self.regions[self.current];
        let forward = matches!(dir, Dir::Down | Dir::Right);
        if let Axis::Grid(cols) = r.axis {
            let cols = cols.max(1);
            let (row, col) = (r.index / cols, r.index % cols);
            let target = match dir {
                Dir::Left if col > 0 => Some(r.index - 1),
                Dir::Right if col + 1 < cols && r.index + 1 < r.len => Some(r.index + 1),
                Dir::Up if row > 0 => Some(r.index - cols),
                // From the last full row into a shorter one: its last item.
                Dir::Down if (row + 1) * cols < r.len => Some((r.index + cols).min(r.len - 1)),
                _ => None,
            };
            if let Some(index) = target {
                r.index = index;
                return true;
            }
        }
        let along = matches!(
            (r.axis, dir),
            (Axis::Vertical, Dir::Up | Dir::Down) | (Axis::Horizontal, Dir::Left | Dir::Right)
        );
        if along {
            if forward && r.index + 1 < r.len {
                r.index += 1;
                return true;
            }
            if !forward && r.index > 0 {
                r.index -= 1;
                return true;
            }
        }
        // Leave the region. Skip empty neighbours in the same direction,
        // and stop if the links loop back.
        let mut next = r.neighbours[dir.slot()];
        for _ in 0..self.regions.len() {
            match next {
                Some(id) if self.regions[id].len > 0 => {
                    self.current = id;
                    return true;
                }
                Some(id) => next = self.regions[id].neighbours[dir.slot()],
                None => return false,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sidebar (3) | list (5), with a button row (2) under the list.
    fn layout() -> (FocusNav, RegionId, RegionId, RegionId) {
        let mut nav = FocusNav::new();
        let side = nav.add_region(3, Axis::Vertical);
        let list = nav.add_region(5, Axis::Vertical);
        let row = nav.add_region(2, Axis::Horizontal);
        nav.link(side, Dir::Right, list);
        nav.link(list, Dir::Down, row);
        nav.link_one_way(row, Dir::Left, side);
        (nav, side, list, row)
    }

    #[test]
    fn moves_along_axis_and_stops_at_edge() {
        let (mut nav, side, ..) = layout();
        assert!(!nav.move_focus(Dir::Up));
        assert!(nav.move_focus(Dir::Down));
        assert!(nav.move_focus(Dir::Down));
        assert_eq!(nav.focused(), (side, 2));
        assert!(!nav.move_focus(Dir::Down));
        assert_eq!(nav.focused(), (side, 2));
    }

    #[test]
    fn jumps_between_regions_and_remembers_index() {
        let (mut nav, side, list, row) = layout();
        nav.move_focus(Dir::Down);
        assert!(nav.move_focus(Dir::Right));
        assert_eq!(nav.focused(), (list, 0));
        for _ in 0..4 {
            nav.move_focus(Dir::Down);
        }
        assert_eq!(nav.focused(), (list, 4));
        assert!(nav.move_focus(Dir::Down));
        assert_eq!(nav.focused(), (row, 0));
        assert!(nav.move_focus(Dir::Up));
        assert_eq!(nav.focused(), (list, 4));
        assert!(nav.move_focus(Dir::Left));
        assert_eq!(nav.focused(), (side, 1));
    }

    #[test]
    fn horizontal_row_leaves_at_left_edge() {
        let (mut nav, side, _, row) = layout();
        assert!(nav.focus(row, 1));
        assert!(nav.move_focus(Dir::Left));
        assert_eq!(nav.focused(), (row, 0));
        assert!(nav.move_focus(Dir::Left));
        assert_eq!(nav.focused(), (side, 0));
    }

    #[test]
    fn skips_empty_regions() {
        let (mut nav, side, list, row) = layout();
        nav.set_len(list, 0);
        assert!(!nav.focus_region(list));
        nav.link_one_way(side, Dir::Right, list);
        nav.link_one_way(list, Dir::Right, row);
        assert!(nav.move_focus(Dir::Right));
        assert_eq!(nav.focused(), (row, 0));
    }

    #[test]
    fn set_len_clamps_index() {
        let (mut nav, _, list, _) = layout();
        assert!(nav.focus(list, 4));
        nav.set_len(list, 2);
        assert_eq!(nav.focused(), (list, 1));
        assert!(!nav.focus(list, 2));
    }

    #[test]
    fn relinking_changes_directions() {
        let (mut nav, side, list, _) = layout();
        nav.clear_links();
        nav.set_axis(side, Axis::Horizontal);
        nav.link(side, Dir::Down, list);
        assert!(nav.move_focus(Dir::Right));
        assert_eq!(nav.focused(), (side, 1));
        assert!(nav.move_focus(Dir::Down));
        assert_eq!(nav.focused(), (list, 0));
        assert!(nav.move_focus(Dir::Up));
        assert_eq!(nav.focused(), (side, 1));
        // The old link to the right is gone.
        assert!(nav.move_focus(Dir::Right));
        assert_eq!(nav.focused(), (side, 2));
        assert!(!nav.move_focus(Dir::Right));
    }

    #[test]
    fn grid_moves_in_rows_and_columns() {
        let mut nav = FocusNav::new();
        // 3 columns, 7 items: rows 0-2, 3-5, 6.
        let grid = nav.add_region(7, Axis::Grid(3));
        let below = nav.add_region(1, Axis::Horizontal);
        nav.link(grid, Dir::Down, below);
        assert!(nav.move_focus(Dir::Right));
        assert!(nav.move_focus(Dir::Right));
        assert_eq!(nav.focused(), (grid, 2));
        assert!(!nav.move_focus(Dir::Right));
        assert!(nav.move_focus(Dir::Down));
        assert_eq!(nav.focused(), (grid, 5));
        assert!(nav.move_focus(Dir::Down));
        assert_eq!(nav.focused(), (grid, 6));
        assert!(nav.move_focus(Dir::Down));
        assert_eq!(nav.focused(), (below, 0));
        assert!(nav.move_focus(Dir::Up));
        assert_eq!(nav.focused(), (grid, 6));
        assert!(nav.move_focus(Dir::Up));
        assert_eq!(nav.focused(), (grid, 3));
        assert!(!nav.move_focus(Dir::Left));
    }

    #[test]
    fn looping_empty_links_terminate() {
        let mut nav = FocusNav::new();
        let a = nav.add_region(1, Axis::Vertical);
        let b = nav.add_region(0, Axis::Vertical);
        let c = nav.add_region(0, Axis::Vertical);
        nav.link_one_way(a, Dir::Right, b);
        nav.link_one_way(b, Dir::Right, c);
        nav.link_one_way(c, Dir::Right, b);
        assert!(!nav.move_focus(Dir::Right));
        assert_eq!(nav.focused(), (a, 0));
    }
}
