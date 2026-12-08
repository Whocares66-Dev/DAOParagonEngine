//! Map-pin visibility and the player position that marks the explored grid.

use super::{Grid, RADIUS};
use std::collections::HashMap;

pub const SEEN: f32 = RADIUS * 0.95;

/// The PlotAssist option (`g_ClientOptions + 0xA8`) above which every plot destination's map note is visible without
/// the explored test: the 1 of `CMP EAX, 0x1` / `SETG` at 0x007C9EE8 in `ExploredAreaMap::UpdateMapNoteVisibility`
/// (0x007C9E30).
pub const PLOT_ASSIST_DESTINATIONS_SHOWN: i32 = 1;

impl Grid {
    /// `ExploredAreaMap::NoExploredCellNear` (0x007C9A50): whether no explored cell's lower left corner is within
    /// [`SEEN`] (the float at 0xC38DF4) of a place. The cells searched run from the cell of (x - R, y - R) to that of
    /// (x + R, y + R), each corner a float (0x007C9A85-0x007C9AB8) taken to its cell by `Grid::cell` (0x007C9740,
    /// twice), the far one kept below W and H (0x007C9AEA-0x007C9B06). For each explored cell ([`Grid::is_set`],
    /// 0x007C9A00) its corner ([`Grid::cell_to_world`], 0x007C9800) less the place, by floats (`SUBPS` at 0x007C9B5F),
    /// gives dx² + dy², rounded to a float (0x007C9B89), and the cell is near when that is below R² rounded to a float
    /// (0x007C9B97): strictly below (`FCOMPP`, `TEST AH, 0x41` at 0x007C9BA3), so a corner at exactly R is not near. A
    /// grid with no cells has none near.
    pub fn no_explored_cell_near(&self, x: f32, y: f32) -> bool {
        let (lo, hi) = (self.cell(x - SEEN, y - SEEN), self.cell(x + SEEN, SEEN + y));
        let hi = (hi.0.min(self.w as i64 - 1), hi.1.min(self.h as i64 - 1));
        let reach = SEEN * SEEN;
        !(lo.0.max(0)..=hi.0).any(|ix| {
            (lo.1.max(0)..=hi.1).any(|iy| {
                self.is_set((ix, iy)) && {
                    let (cx, cy) = self.cell_to_world((ix, iy));
                    let (dx, dy) = (f64::from(cx - x), f64::from(cy - y));
                    ((dx * dx + dy * dy) as f32) < reach
                }
            })
        })
    }

    /// `ExploredAreaMap::UpdateMapNoteVisible` (0x007C9BF0): an object's `MapNoteVisible`, which is true exactly when
    /// an explored cell is near its place (`!NoExploredCellNear` of its x and y, +0x120, at 0x007C9C0A-0x007C9C1A). An
    /// id that names no object gives none (`GetObjectById` 0x005D5BE0 null, the JZ at 0x007C9C08).
    fn update_map_note_visible(&self, world: &crate::world::World, id: u32) -> Option<bool> {
        let o = world.place(id)?;
        Some(!self.no_explored_cell_near(o.position.x, o.position.y))
    }

    /// `ExploredAreaMap::UpdateMapNoteVisibility` (0x007C9E30): the `MapNoteVisible` of every object the map pins, one
    /// flag per object. In order, each of the area's map notes (`MapNoteList::GetMapNotes` 0x007C4300,
    /// 0x007C9E57-0x007C9E94) and each of the journal's plot givers (0x007C9EC0-0x007C9ED5) takes
    /// `Grid::update_map_note_visible`; then each plot destination (0x007C9F00-0x007C9F40) takes it too, unless the
    /// PlotAssist option is above [`PLOT_ASSIST_DESTINATIONS_SHOWN`], when it is made visible without the test
    /// (`SetMapNoteVisible(1)` 0x00697970 on `GetObjectById` 0x005D5BE0, nothing for an id naming no object). An object
    /// on more than one list keeps the last word.
    pub fn update_map_note_visibility(
        &self,
        world: &crate::world::World,
        notes: &[u32],
        givers: &[u32],
        destinations: &[u32],
        plot_assist: i32,
    ) -> HashMap<u32, bool> {
        let mut visible = HashMap::new();
        for &id in notes.iter().chain(givers) {
            if let Some(v) = self.update_map_note_visible(world, id) {
                visible.insert(id, v);
            }
        }
        for &id in destinations {
            let v = if plot_assist > PLOT_ASSIST_DESTINATIONS_SHOWN {
                world.get(id).map(|_| true)
            } else {
                self.update_map_note_visible(world, id)
            };
            if let Some(v) = v {
                visible.insert(id, v);
            }
        }
        visible
    }
}

/// Where `CCCreature::OnPositionChanged` (0x006B5EF0) marks the explored map of `area` (`MarkPosition` 0x007C9D20 on
/// the creature's own area's map, `GetArea()->exploredMap`): only the controlled creature's change marks, and only its
/// own area's map, so the place is the controlled creature's where it stands in `area`, none elsewhere.
pub fn marking_place(world: &crate::world::World, area: u32) -> Option<(f32, f32)> {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    world
        .place(controlled)
        .filter(|p| p.area == area)
        .map(|p| (p.position.x, p.position.y))
}

#[cfg(test)]
#[path = "visibility_tests.rs"]
mod tests;
