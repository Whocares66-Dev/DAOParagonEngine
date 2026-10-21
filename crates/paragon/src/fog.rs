//! The area map's fog of war (issue #19): the explored grid, the mask picture the map movie erases the map with, and the
//! map notes the waypoints carry.
//!
//! As the game keeps it (lib-agent-2's reading, 2026-10-20; `%TEMP%\lib-agent-2-map-fog.md`, GOG's exe, base 0x400000):
//! each area holds a bit grid of 6 m cells over the rectangle of its `_mmi` (the one the map's picture is laid on): `CCArea+0x4F8`,
//! built by 0x007C9890 and 0x007C9580. The cell the main controlled creature stands in is set as it changes
//! (`MarkPosition` 0x007C9D20, from the creature's position update 0x006B5EF0 and as the area becomes the current one
//! 0x0068819A). While the full map is open, every update clears a 256x256 texture named `mapmask` and stamps each set
//! cell into it with `mapvisbrush.dds` (black, MAX blend; 0x007C9C60, `GUIMap::Stamp` 0x0072F040): the movie asks for it as
//! `img://mapmask.dds` and blends the map's picture with it. The grid is saved as SavegameAreaMap (16016), taken on a load only
//! when its size is the grid's own (0x007C9620), and the grids of the areas `LinkAreaMiniMaps` joined are OR-ed in (0x007C9640).

use paragon_script::Object;

/// A cell's side in metres (the double at 0xB1B7C0).
const CELL: f64 = 6.0;
/// The mask's side in pixels (`GUIMap`'s builder, 0x0072F5D0).
pub const MASK: usize = 256;
/// The minimap's radius, 36 m (the global 0xC38DF0), and the distance from an explored cell within which an object shows on the
/// full map: 0.95 of it (0xC38DF4, 0x007C9A50).
pub const RADIUS: f32 = 36.0;
pub const SEEN: f32 = RADIUS * 0.95;

/// The explored cells of an area.
#[derive(Clone, Debug, PartialEq)]
pub struct Grid {
    /// The map rectangle: left, bottom, right, top (`Area.MinimapLeft`, `Bottom`, `Right`, `Top`).
    min: (f64, f64),
    max: (f64, f64),
    pub w: usize,
    pub h: usize,
    bits: Vec<u8>,
    /// The last cell marked (the grid's +0x20 and +0x24), none before the first.
    last: Option<(i64, i64)>,
}

impl Grid {
    /// The grid over a rectangle (left, bottom, right, top): its width and height in cells truncated (0x007C9580), the bits
    /// `W * H / 8 + 1` bytes, none set.
    pub fn new(left: f32, bottom: f32, right: f32, top: f32) -> Self {
        let (min, max) = ((f64::from(left), f64::from(bottom)), (f64::from(right), f64::from(top)));
        let w = ((max.0 - min.0) / CELL).max(0.0) as usize;
        let h = ((max.1 - min.1) / CELL).max(0.0) as usize;
        Self {
            min,
            max,
            w,
            h,
            bits: vec![0; w * h / 8 + 1],
            last: None,
        }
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

    /// The cell of a place (0x007C9740): the fraction of the rectangle times the cell count, rounded to the nearest, kept from
    /// 0 to W (and H): the cell at the top edge is outside the grid.
    fn cell(&self, x: f32, y: f32) -> (i64, i64) {
        let fx = (f64::from(x) - self.min.0) / (self.max.0 - self.min.0);
        let fy = (f64::from(y) - self.min.1) / (self.max.1 - self.min.1);
        let ix = ((fx * self.w as f64 + 0.5) as i64).clamp(0, self.w as i64);
        let iy = ((fy * self.h as f64 + 0.5) as i64).clamp(0, self.h as i64);
        (ix, iy)
    }

    fn inside(&self, (ix, iy): (i64, i64)) -> bool {
        (0..self.w as i64).contains(&ix) && (0..self.h as i64).contains(&iy)
    }

    fn index(&self, (ix, iy): (i64, i64)) -> usize {
        iy as usize * self.w + ix as usize
    }

    /// Whether a cell is set (0x007C9A00).
    pub fn is_set(&self, cell: (i64, i64)) -> bool {
        self.inside(cell) && {
            let i = self.index(cell);
            self.bits.get(i >> 3).is_some_and(|b| b & (1 << (i & 7)) != 0)
        }
    }

    /// `MarkPosition` (0x007C9D20): the cell of a place is set when it is not the last one marked. True where a bit changed.
    pub fn mark(&mut self, x: f32, y: f32) -> bool {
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

    /// Whether any set cell is within `radius` metres of a place (0x007C9A50): a cell's place is its lower left corner
    /// (0x007C9800).
    pub fn near(&self, x: f32, y: f32, radius: f32) -> bool {
        if self.w == 0 || self.h == 0 {
            return false;
        }
        let (sx, sy) = (
            (self.max.0 - self.min.0) / self.w as f64,
            (self.max.1 - self.min.1) / self.h as f64,
        );
        let (x, y, r) = (f64::from(x), f64::from(y), f64::from(radius));
        let from = |p: f64, min: f64, step: f64, n: usize, reach: f64| -> (i64, i64) {
            (
                (((p - reach - min) / step).floor() as i64).max(0),
                (((p + reach - min) / step).ceil() as i64).min(n as i64 - 1),
            )
        };
        let (x0, x1) = from(x, self.min.0, sx, self.w, r);
        let (y0, y1) = from(y, self.min.1, sy, self.h, r);
        (x0..=x1).any(|ix| {
            (y0..=y1).any(|iy| {
                let (cx, cy) = (self.min.0 + ix as f64 * sx, self.min.1 + iy as f64 * sy);
                self.is_set((ix, iy)) && (cx - x).powi(2) + (cy - y).powi(2) <= r * r
            })
        })
    }

    /// How many cells are set.
    pub fn count(&self) -> u32 {
        self.bits.iter().map(|b| b.count_ones()).sum()
    }

    /// Whether anything is set.
    pub fn any(&self) -> bool {
        self.bits.iter().any(|b| *b != 0)
    }

    /// The mask the movie is given (`GUIMap::Begin` 0x0072F110 to `End`, the stamps by 0x007C9C60): 256 by 256 RGBA cleared to
    /// zero, each set cell's brush added with the larger alpha, black. A brush is `width * height` alpha bytes, row by row from
    /// the top. The quad is `180 / (width of the rectangle)` clip units on a side (90 m) for both axes (the scale of
    /// 0x007C9D70), rotated by `rand() % 360` degrees after `srand` of the bits of `x * 10 + y` of its place in clip units
    /// (0x0072F040), centred on the cell's lower left corner (0x007C9700), north up.
    pub fn mask(&self, brush: &[u8], brush_w: usize, brush_h: usize) -> Vec<u8> {
        let mut rgba = vec![0u8; MASK * MASK * 4];
        if self.w == 0 || self.h == 0 || brush.len() < brush_w * brush_h || brush_w == 0 || brush_h == 0 {
            return rgba;
        }
        let side = 180.0 / (self.max.0 - self.min.0) * MASK as f64 / 2.0;
        let reach = (side * std::f64::consts::SQRT_2 / 2.0).ceil() as i64 + 1;
        let sample = |u: f64, v: f64| -> f64 {
            // Bilinear, clamped at the edge, with the texel centres half a texel in.
            let (fx, fy) = (u * brush_w as f64 - 0.5, v * brush_h as f64 - 0.5);
            let (x0, y0) = (fx.floor(), fy.floor());
            let (tx, ty) = (fx - x0, fy - y0);
            let at = |x: f64, y: f64| {
                let (x, y) = (
                    (x as i64).clamp(0, brush_w as i64 - 1),
                    (y as i64).clamp(0, brush_h as i64 - 1),
                );
                f64::from(brush[y as usize * brush_w + x as usize])
            };
            let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1.0, y0) * tx;
            let bottom = at(x0, y0 + 1.0) * (1.0 - tx) + at(x0 + 1.0, y0 + 1.0) * tx;
            top * (1.0 - ty) + bottom * ty
        };
        for iy in 0..self.h as i64 {
            for ix in 0..self.w as i64 {
                if !self.is_set((ix, iy)) {
                    continue;
                }
                let (u, v) = (ix as f64 / self.w as f64, iy as f64 / self.h as f64);
                let (clip_x, clip_y) = (2.0 * u - 1.0, 2.0 * v - 1.0);
                let angle = f64::from(stamp_angle(clip_x as f32, clip_y as f32)).to_radians();
                let (sin, cos) = angle.sin_cos();
                let (cx, cy) = ((clip_x + 1.0) / 2.0 * MASK as f64, (1.0 - clip_y) / 2.0 * MASK as f64);
                let (px, py) = (cx.round() as i64, cy.round() as i64);
                for y in (py - reach).max(0)..(py + reach + 1).min(MASK as i64) {
                    for x in (px - reach).max(0)..(px + reach + 1).min(MASK as i64) {
                        // The pixel's offset from the centre, turned back by the stamp's angle, in brush units.
                        let (dx, dy) = (x as f64 + 0.5 - cx, y as f64 + 0.5 - cy);
                        let (bx, by) = ((dx * cos + dy * sin) / side + 0.5, (-dx * sin + dy * cos) / side + 0.5);
                        if !(0.0..1.0).contains(&bx) || !(0.0..1.0).contains(&by) {
                            continue;
                        }
                        let alpha = sample(bx, by).round() as u8;
                        let a = &mut rgba[(y as usize * MASK + x as usize) * 4 + 3];
                        *a = (*a).max(alpha);
                    }
                }
            }
        }
        rgba
    }
}

/// The map's picture shown through the mask: the `cw` by `ch` top left corner of a `pw` by `ph` RGBA picture (the part of its
/// texture the map fills), each pixel's alpha times the mask's (256 by 256 RGBA, bilinear) there.
///
/// The movie composites the picture with the mask by the blend modes `alpha` and `erase` of three clips in layers, which
/// Ruffle does not carry out as the game's Scaleform does (the picture shows whole whatever the mask holds): the host makes the
/// result the game's picture shows (the explored ground, soft edged, the paper elsewhere) and gives it as the one mask clip.
pub fn compose(mask: &[u8], picture: &[u8], pw: usize, ph: usize, cw: usize, ch: usize) -> Vec<u8> {
    let mut out = vec![0u8; cw * ch * 4];
    if pw == 0 || ph == 0 || picture.len() < pw * ph * 4 || mask.len() < MASK * MASK * 4 {
        return out;
    }
    let alpha = |x: f64, y: f64| -> f64 {
        let (fx, fy) = (x * MASK as f64 / cw as f64 - 0.5, y * MASK as f64 / ch as f64 - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let at = |x: f64, y: f64| {
            let (x, y) = (
                (x as i64).clamp(0, MASK as i64 - 1),
                (y as i64).clamp(0, MASK as i64 - 1),
            );
            f64::from(mask[(y as usize * MASK + x as usize) * 4 + 3])
        };
        let top = at(x0, y0) * (1.0 - tx) + at(x0 + 1.0, y0) * tx;
        let bottom = at(x0, y0 + 1.0) * (1.0 - tx) + at(x0 + 1.0, y0 + 1.0) * tx;
        top * (1.0 - ty) + bottom * ty
    };
    for y in 0..ch {
        for x in 0..cw {
            let from = (y.min(ph - 1) * pw + x.min(pw - 1)) * 4;
            let to = (y * cw + x) * 4;
            out[to..to + 3].copy_from_slice(&picture[from..from + 3]);
            let a = f64::from(picture[from + 3]) * alpha(x as f64 + 0.5, y as f64 + 0.5) / 255.0;
            out[to + 3] = a.round() as u8;
        }
    }
    out
}

/// The angle of a stamp in whole degrees (0x0072F040): the CRT's `srand` of the raw bits of the float `x * 10 + y`, then
/// `rand() % 360` by the Microsoft generator (`seed * 0x343FD + 0x269EC3`, bits 16 to 30).
pub fn stamp_angle(x: f32, y: f32) -> u32 {
    let seed = ((f64::from(x) * 10.0 + f64::from(y)) as f32).to_bits();
    let next = seed.wrapping_mul(0x0003_43FD).wrapping_add(0x0026_9EC3);
    ((next >> 16) & 0x7FFF) % 360
}

/// A waypoint's map note set on its object, as the load does (CCWayPoint 0x007C4522: HasMapNote zero leaves the rest unread).
pub fn set_map_note(o: &mut Object, note: Option<daolib_sys::MapNote>) {
    match note {
        Some(n) => {
            o.state.insert("has_map_note", 1);
            o.state.insert("map_note_enabled", n.enabled.into());
            o.state.insert("map_note_type", n.kind);
            o.state.insert("map_note_text", n.text as i32);
        }
        None => {
            for key in ["has_map_note", "map_note_enabled", "map_note_type", "map_note_text"] {
                o.state.remove(key);
            }
        }
    }
}

/// A waypoint's map note as its object holds it (SetMapPinState having changed the enabled state).
pub fn map_note_of(o: &Object) -> Option<daolib_sys::MapNote> {
    (o.state.get("has_map_note").copied().unwrap_or(0) != 0).then(|| daolib_sys::MapNote {
        enabled: o.state.get("map_note_enabled").copied().unwrap_or(0) != 0,
        kind: o.state.get("map_note_type").copied().unwrap_or(0),
        text: o.state.get("map_note_text").copied().map_or(u32::MAX, |t| t as u32),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// West Brecilian Forest's rectangle (dev/FEASIBILITY.md): 264 by 217 m, 44 by 36 cells.
    fn forest() -> Grid {
        Grid::new(-8.2475, 32.0926, 255.8165, 249.1079)
    }

    #[test]
    fn the_grid_is_in_whole_cells_of_6_m() {
        let g = forest();
        assert_eq!((g.w, g.h), (44, 36));
        assert_eq!(g.bytes().len(), 44 * 36 / 8 + 1);
    }

    #[test]
    fn a_cell_is_marked_once_as_it_changes() {
        let mut g = forest();
        assert!(g.mark(100.0, 100.0));
        // The same cell again: nothing, whatever the bits.
        assert!(!g.mark(100.5, 100.5));
        assert!(g.mark(110.0, 100.0));
        // Back to the first: the bit is already set.
        assert!(!g.mark(100.0, 100.0));
        assert_eq!(g.bytes().iter().map(|b| b.count_ones()).sum::<u32>(), 2);
        // The top and right edges are outside the grid.
        assert!(!g.mark(255.8165, 249.1079));
        assert!(!g.mark(1000.0, 1000.0));
    }

    #[test]
    fn a_save_is_taken_only_at_its_size_and_linked_ones_are_or_ed() {
        let mut g = forest();
        let mut other = forest();
        other.mark(50.0, 60.0);
        assert!(!g.load(&[1, 2, 3]));
        assert!(g.load(other.bytes()));
        assert!(g.is_set(g.cell(50.0, 60.0)));
        let mut third = forest();
        third.mark(200.0, 200.0);
        assert!(g.merge(third.bytes()));
        assert!(g.is_set(g.cell(50.0, 60.0)) && g.is_set(g.cell(200.0, 200.0)));
        assert!(!g.merge(&[0]));
    }

    #[test]
    fn an_object_shows_within_34_m_of_an_explored_cell() {
        let mut g = forest();
        g.mark(100.0, 100.0);
        assert!(g.near(100.0, 100.0, SEEN));
        assert!(g.near(120.0, 100.0, SEEN));
        assert!(!g.near(160.0, 100.0, SEEN));
    }

    #[test]
    fn the_picture_shows_where_the_mask_is() {
        let mut mask = vec![0u8; MASK * MASK * 4];
        for px in mask.chunks_mut(4).take(MASK * MASK / 2) {
            px[3] = 255;
        }
        // A 2 by 2 opaque white picture: the mask's upper half keeps its upper row.
        let out = compose(&mask, &[255; 16], 2, 2, 2, 2);
        assert_eq!([out[3], out[7], out[11], out[15]], [255, 255, 0, 0]);
    }

    #[test]
    fn the_stamp_angle_is_the_crts() {
        // srand(0): the generator's first draw is 38, the CRT's known value after srand(0) (seed 0x269EC3 >> 16 = 38).
        assert_eq!(stamp_angle(0.0, 0.0), 38);
        assert!(stamp_angle(0.25, -0.5) < 360);
    }

    #[test]
    fn the_mask_is_clear_where_nothing_was_explored_and_filled_at_a_cell() {
        let mut g = forest();
        assert!(g.mask(&[255; 16], 4, 4).iter().all(|b| *b == 0));
        g.mark(100.0, 100.0);
        let mask = g.mask(&[255; 16], 4, 4);
        assert!(mask.chunks(4).any(|p| p[3] == 255));
        assert!(mask.chunks(4).all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0));
        // The corner of the world, far from the one cell, stays clear.
        assert_eq!(mask[3], 0);
    }
}
