//! Explored cells, saved bits, and map coordinates.

use super::CLIP_SCALE;
use crate::gui::panels::map::AreaMap;
use std::borrow::Cow;

/// A cell's side in metres (the double at 0xB1B7C0).
const CELL: f32 = 6.0;
/// The double 0.5 at 0x00AE70F8 `MapExploredGrid::WorldToCell` (0x007C9740) adds to a place's cells before truncating
/// them (loaded at 0x007C977C).
const CELL_ROUND: f32 = 0.5;

/// The explored cells of an area.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// The map rectangle: left, bottom, right, top (`Area.MinimapLeft`, `Bottom`, `Right`, `Top`), floats in the exe.
    min: (f32, f32),
    max: (f32, f32),
    pub w: usize,
    pub h: usize,
    bits: Vec<u8>,
    /// The last cell marked (the grid's +0x20 and +0x24), none before the first.
    last: Option<(i64, i64)>,
}

impl Grid {
    /// The grid over a rectangle (left, bottom, right, top): its width and height in cells truncated (0x007C9580), the
    /// bits `W * H / 8 + 1` bytes, none set. Each side's `FSUBRP` and `FDIV` by `CELL` (0x007C95AA, 0x007C95B2,
    /// 0x007C95BB, 0x007C95C2) runs on the x87 at the game thread's single precision (the device made without
    /// D3DCREATE_FPU_PRESERVE: [`crate::math::Quat`]'s `Mul` says where), so the side and its cells are each a float
    /// before the truncation.
    pub fn new(left: f32, bottom: f32, right: f32, top: f32) -> Self {
        let w = ((right - left) / CELL).max(0.0) as usize;
        let h = ((top - bottom) / CELL).max(0.0) as usize;
        Self {
            min: (left, bottom),
            max: (right, top),
            w,
            h,
            bits: vec![0; w * h / 8 + 1],
            last: None,
        }
    }

    /// The grid of the area tagged `tag`, made as the exe's area load makes it (0x0068BB75 to 0x0068BDC0) over the
    /// area's map: the bits the area kept (this session's, the interface's `explored`, else `saved`'s, the save
    /// tree's) taken where they are as many as the grid's own ([`Self::load`]), and those of each area
    /// `LinkAreaMiniMaps` joined to it OR-ed in ([`Self::merge`]; the pairs keep the script's case, the tags are
    /// matched without it, as an area's name is everywhere else). None where the map's rectangle is empty.
    pub fn of_area(
        world: &crate::world::World,
        saved: impl Fn(&str) -> Option<Vec<u8>>,
        tag: &str,
        map: &AreaMap,
    ) -> Option<Self> {
        if !(map.right > map.left && map.top > map.bottom) {
            return None;
        }
        let mut grid = Self::new(map.left, map.bottom, map.right, map.top);
        let explored = &world.interface().explored;
        let kept = |tag: &str| {
            explored
                .get(tag)
                .or_else(|| explored.get(&tag.to_ascii_lowercase()))
                .or_else(|| {
                    explored
                        .iter()
                        .find(|(k, _)| k.eq_ignore_ascii_case(tag))
                        .map(|(_, v)| v)
                })
                .map(|bytes| Cow::Borrowed(bytes.as_slice()))
                .or_else(|| saved(tag).map(Cow::Owned))
                .unwrap_or_default()
        };
        grid.load(&kept(tag));
        for (a, b) in &world.interface().minimap_links {
            let other = if a.eq_ignore_ascii_case(tag) {
                b
            } else if b.eq_ignore_ascii_case(tag) {
                a
            } else {
                continue;
            };
            grid.merge(&kept(other));
        }
        Some(grid)
    }

    /// The bits, as SavegameAreaMap keeps them.
    pub fn bytes(&self) -> &[u8] {
        &self.bits
    }

    /// Bits taken from a save: only if they are as many as the grid's own (0x007C9620).
    pub fn load(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() != self.bits.len() {
            return false;
        }
        self.bits.copy_from_slice(bytes);
        true
    }

    /// Bits OR-ed in, those of a linked area (0x007C9640), only if they are as many as the grid's own.
    pub fn merge(&mut self, bytes: &[u8]) -> bool {
        if bytes.len() != self.bits.len() {
            return false;
        }
        for (b, o) in self.bits.iter_mut().zip(bytes) {
            *b |= o;
        }
        true
    }

    /// `MapExploredGrid::WorldToCell` (0x007C9740), the cell of a place: on each axis the place's fraction of the
    /// rectangle (`FSUB`, `FSUB`, `FDIVP` at 0x007C974D-0x007C975C and 0x007C9765-0x007C976E, each a float at the game
    /// thread's single precision, as in [`Grid::new`]), times the cell count (`FILD`, `FMUL`) plus `CELL_ROUND`
    /// (`FADD`), each a float too, truncated by `_ftol2_sse` (0x008E34F0: the sum stored as a double, then `CVTTSD2SI`,
    /// so a NaN or a sum past the int range is the indefinite 0x80000000), then kept from 0 (the `SETLE`/`AND` at
    /// 0x007C978B and 0x007C97C5) to W and H (0x007C9797, 0x007C97D1): the cell at the top edge is outside the grid,
    /// and a place too far past it for an int is cell 0.
    pub(super) fn cell(&self, x: f32, y: f32) -> (i64, i64) {
        let axis = |p: f32, min: f32, max: f32, n: usize| {
            let fraction = (p - min) / (max - min);
            // `FILD` loads the count whole; the product is rounded once to a float.
            let sum = n as f32 * fraction + CELL_ROUND;
            let truncated = if (-2_147_483_648.0..2_147_483_648.0).contains(&sum) {
                sum as i32
            } else {
                i32::MIN
            };
            i64::from(truncated.max(0).min(n as i32))
        };
        (
            axis(x, self.min.0, self.max.0, self.w),
            axis(y, self.min.1, self.max.1, self.h),
        )
    }

    /// Whether a cell is in the grid (`IsCellInGrid`, 0x007C9690): both coordinates from 0 below the width and the
    /// height.
    fn inside(&self, (ix, iy): (i64, i64)) -> bool {
        (0..self.w as i64).contains(&ix) && (0..self.h as i64).contains(&iy)
    }

    /// The cell's bit: row by width plus column, its byte that over 8 and its bit that modulo 8 (`CellToBit`,
    /// 0x007C96C0).
    fn index(&self, (ix, iy): (i64, i64)) -> usize {
        iy as usize * self.w + ix as usize
    }

    /// `ExploredAreaMap::CellToClip` (0x007C9700): a cell's lower left corner in clip units, -1 to 1 across the
    /// rectangle. Each coordinate over the cell count is rounded to a float (0x007C970D, 0x007C9715), then doubled
    /// (`CLIP_SCALE`) less one (the FLD1 at 0x007C9722) and rounded to a float again: `(2 * f32(x / W) - 1) as f32`,
    /// which is not `2 * x / W - 1` rounded once.
    pub fn cell_to_clip(&self, (ix, iy): (i64, i64)) -> (f32, f32) {
        let clip = |i: i64, n: usize| {
            let fraction = i as f32 / n as f32;
            CLIP_SCALE * fraction - 1.0
        };
        (clip(ix, self.w), clip(iy, self.h))
    }

    /// Whether a cell is set (0x007C9A00).
    pub fn is_set(&self, cell: (i64, i64)) -> bool {
        self.inside(cell) && {
            let i = self.index(cell);
            self.bits.get(i >> 3).is_some_and(|b| b & (1 << (i & 7)) != 0)
        }
    }

    /// `MarkPosition` (0x007C9D20): the cell of a place is set when it is not the last one marked, by
    /// `ExploredAreaMap::MarkCell` (0x007C99C0: `bits[idx >> 3] |= 1 << (idx & 7)` for a cell inside the grid). True
    /// where a bit changed.
    pub fn mark_position(&mut self, x: f32, y: f32) -> bool {
        let cell = self.cell(x, y);
        if self.last == Some(cell) {
            return false;
        }
        self.last = Some(cell);
        if !self.inside(cell) || self.is_set(cell) {
            return false;
        }
        let i = self.index(cell);
        self.bits[i >> 3] |= 1 << (i & 7);
        true
    }

    /// `MapExploredGrid::CellToWorld` (0x007C9800): a cell's lower left corner in world metres. On each axis the cell
    /// over the cell count (`FIDIV` at 0x007C9808 and 0x007C9814), the rectangle's side, the side times that (`FMUL` at
    /// 0x007C9824) and the min added (`FADD` at 0x007C9826) are each rounded to a float, the game thread's x87 running
    /// at single precision (the device made without D3DCREATE_FPU_PRESERVE, `D3DDriver::ChooseBehaviorFlags`
    /// 0x00865610): `(max - min) * (i / n) + min` in floats. The cell is not limited to the grid: W (or H) is the far
    /// edge.
    pub fn cell_to_world(&self, (ix, iy): (i64, i64)) -> (f32, f32) {
        let world = |i: i64, n: usize, min: f32, max: f32| {
            let fraction = i as f32 / n as f32;
            (max - min) * fraction + min
        };
        (
            world(ix, self.w, self.min.0, self.max.0),
            world(iy, self.h, self.min.1, self.max.1),
        )
    }

    /// Every cell set, or none (`SetAllExplored`, 0x007C9E00: the bytes all 0xFF or all 0, then the mask repainted,
    /// which the host does when it draws the map).
    pub fn set_all(&mut self, explored: bool) {
        self.bits.fill(if explored { 0xFF } else { 0 });
    }

    /// How many cells are set.
    pub fn count(&self) -> u32 {
        self.bits.iter().map(|b| b.count_ones()).sum()
    }

    /// Whether anything is set.
    pub fn any(&self) -> bool {
        self.bits.iter().any(|b| *b != 0)
    }

    pub(super) fn world_width(&self) -> f32 {
        self.max.0 - self.min.0
    }
}

#[cfg(test)]
#[path = "grid_tests.rs"]
pub(super) mod tests;
