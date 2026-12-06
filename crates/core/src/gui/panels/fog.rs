//! The area map's fog of war (issue #19): the explored grid, the mask picture the map movie erases the map with. Moved from the app's
//! ui/fog.rs (#392), whose head says what was taken from where; the app keeps the map notes on their objects.

use crate::math::Quat;
use crate::random::Randoms;

/// A cell's side in metres (the double at 0xB1B7C0).
const CELL: f64 = 6.0;
/// The double 0.5 at 0x00AE70F8 `MapExploredGrid::WorldToCell` (0x007C9740) adds to a place's cells before truncating them
/// (loaded at 0x007C977C).
const CELL_ROUND: f64 = 0.5;
/// The mask's side in pixels (`GUIMap`'s builder, 0x0072F5D0).
pub const MASK: usize = 256;
/// The brush quad's half side in its own units (`GUI::GUIMap::CreateMaskResources` 0x0072F5D0: the floats -0.5 at 0x00AE7100
/// and 0.5 at 0x00AE7104, from 0x0072F7B4). Its four vertices, a strip, are (x, y) = (-1/2, -1/2), (1/2, -1/2), (-1/2, 1/2),
/// (1/2, 1/2) with z 0, white, and texture (u, v) = (x + 1/2, y + 1/2): the brush's first row (v = 0) along the quad's -y
/// edge, its first column along -x.
const QUAD_HALF: f64 = 0.5;
/// The double 2.0 at 0x00AE7108 `CellToClip` (0x007C9700) doubles a cell's fraction of the rectangle by.
const CLIP_SCALE: f64 = 2.0;
/// The minimap's radius, 36 m (the global 0xC38DF0), and the distance from an explored cell within which an object shows on the
/// full map: 0.95 of it (0xC38DF4, 0x007C9A50).
pub const RADIUS: f32 = 36.0;
pub const SEEN: f32 = RADIUS * 0.95;
/// The double 2.0 at 0x00AE7108 `ExploredAreaMap::RequestMaskRepaint` (0x007C9D70) doubles the brush scale by, twice (loaded
/// at 0x007C9DA1).
const BRUSH_DOUBLE: f64 = 2.0;
/// The double 1.25 at 0x00AFEBD0 `ExploredAreaMap::RequestMaskRepaint` (0x007C9D70) widens the brush scale by (0x007C9DAB).
const BRUSH_SPREAD: f64 = 1.25;
/// The PlotAssist option (`g_ClientOptions + 0xA8`) above which every plot destination's map note is visible without the
/// explored test: the 1 of `CMP EAX, 0x1` / `SETG` at 0x007C9EE8 in `ExploredAreaMap::UpdateMapNoteVisibility` (0x007C9E30).
pub const PLOT_ASSIST_DESTINATIONS_SHOWN: i32 = 1;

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
    /// `W * H / 8 + 1` bytes, none set. Each side's `FSUBRP` and `FDIV` by [`CELL`] (0x007C95AA, 0x007C95B2, 0x007C95BB,
    /// 0x007C95C2) runs on the x87 at the game thread's single precision (the device made without D3DCREATE_FPU_PRESERVE:
    /// [`crate::math::quat`]'s `Mul` says where), so the side and its cells are each a float before the truncation.
    pub fn new(left: f32, bottom: f32, right: f32, top: f32) -> Self {
        let (min, max) = ((f64::from(left), f64::from(bottom)), (f64::from(right), f64::from(top)));
        let w = ((right - left) / CELL as f32).max(0.0) as usize;
        let h = ((top - bottom) / CELL as f32).max(0.0) as usize;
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

    /// `MapExploredGrid::WorldToCell` (0x007C9740), the cell of a place: on each axis the place's fraction of the rectangle
    /// (`FSUB`, `FSUB`, `FDIVP` at 0x007C974D-0x007C975C and 0x007C9765-0x007C976E, each a float at the game thread's single
    /// precision, as in [`Grid::new`]), times the cell count (`FILD`, `FMUL`) plus [`CELL_ROUND`] (`FADD`), each a float too,
    /// truncated by
    /// `_ftol2_sse` (0x008E34F0: the sum stored as a double, then `CVTTSD2SI`, so a NaN or a sum past the int range is the
    /// indefinite 0x80000000), then kept from 0 (the `SETLE`/`AND` at 0x007C978B and 0x007C97C5) to W and H (0x007C9797,
    /// 0x007C97D1): the cell at the top edge is outside the grid, and a place too far past it for an int is cell 0.
    fn cell(&self, x: f32, y: f32) -> (i64, i64) {
        let axis = |p: f32, min: f64, max: f64, n: usize| {
            // The rectangle's sides are the floats it was made with.
            let (min, max) = (min as f32, max as f32);
            let fraction = (p - min) / (max - min);
            // `FILD` loads the count whole; the product is rounded once to a float.
            let product = (n as f64 * f64::from(fraction)) as f32;
            let sum = f64::from(product + CELL_ROUND as f32);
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

    /// Whether a cell is in the grid (`IsCellInGrid`, 0x007C9690): both coordinates from 0 below the width and the height.
    fn inside(&self, (ix, iy): (i64, i64)) -> bool {
        (0..self.w as i64).contains(&ix) && (0..self.h as i64).contains(&iy)
    }

    /// The cell's bit: row by width plus column, its byte that over 8 and its bit that modulo 8 (`CellToBit`, 0x007C96C0).
    fn index(&self, (ix, iy): (i64, i64)) -> usize {
        iy as usize * self.w + ix as usize
    }

    /// `ExploredAreaMap::CellToClip` (0x007C9700): a cell's lower left corner in clip units, -1 to 1 across the rectangle. Each
    /// coordinate over the cell count is rounded to a float (0x007C970D, 0x007C9715), then doubled ([`CLIP_SCALE`]) less one
    /// (the FLD1 at 0x007C9722) and rounded to a float again: `(2 * f32(x / W) - 1) as f32`, which is not `2 * x / W - 1`
    /// rounded once.
    pub fn cell_to_clip(&self, (ix, iy): (i64, i64)) -> (f32, f32) {
        let clip = |i: i64, n: usize| {
            let fraction = (i as f64 / n as f64) as f32;
            (CLIP_SCALE * f64::from(fraction) - 1.0) as f32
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

    /// `MarkPosition` (0x007C9D20): the cell of a place is set when it is not the last one marked, by `ExploredAreaMap::MarkCell`
    /// (0x007C99C0: `bits[idx >> 3] |= 1 << (idx & 7)` for a cell inside the grid). True where a bit changed.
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

    /// `MapExploredGrid::CellToWorld` (0x007C9800): a cell's lower left corner in world metres. On each axis the cell over
    /// the cell count (`FIDIV` at 0x007C9808 and 0x007C9814) is rounded to a float (0x007C980B, 0x007C9817), then the
    /// rectangle's side times it plus its min, rounded to a float as it is stored (0x007C9828, 0x007C9836):
    /// `f32((max - min) * f32(i / n) + min)`. The cell is not limited to the grid: W (or H) is the far edge.
    pub fn cell_to_world(&self, (ix, iy): (i64, i64)) -> (f32, f32) {
        let world = |i: i64, n: usize, min: f64, max: f64| {
            let fraction = (i as f64 / n as f64) as f32;
            ((max - min) * f64::from(fraction) + min) as f32
        };
        (
            world(ix, self.w, self.min.0, self.max.0),
            world(iy, self.h, self.min.1, self.max.1),
        )
    }

    /// `ExploredAreaMap::NoExploredCellNear` (0x007C9A50): whether no explored cell's lower left corner is within [`SEEN`]
    /// (the float at 0xC38DF4) of a place. The cells searched run from the cell of (x - R, y - R) to that of (x + R, y + R),
    /// each corner a float (0x007C9A85-0x007C9AB8) taken to its cell by [`Grid::cell`] (0x007C9740, twice), the far one kept
    /// below W and H (0x007C9AEA-0x007C9B06). For each explored cell ([`Grid::is_set`], 0x007C9A00) its corner
    /// ([`Grid::cell_to_world`], 0x007C9800) less the place, by floats (`SUBPS` at 0x007C9B5F), gives dx² + dy², rounded to a
    /// float (0x007C9B89), and the cell is near when that is below R² rounded to a float (0x007C9B97): strictly below
    /// (`FCOMPP`, `TEST AH, 0x41` at 0x007C9BA3), so a corner at exactly R is not near. A grid with no cells has none near.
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

    /// `ExploredAreaMap::UpdateMapNoteVisible` (0x007C9BF0): an object's `MapNoteVisible`, which is true exactly when an
    /// explored cell is near its place (`!NoExploredCellNear` of its x and y, +0x120, at 0x007C9C0A-0x007C9C1A). An id that
    /// names no object gives none (`GetObjectById` 0x005D5BE0 null, the JZ at 0x007C9C08).
    pub fn update_map_note_visible(&self, world: &crate::world::World, id: u32) -> Option<bool> {
        let o = world.place(id)?;
        Some(!self.no_explored_cell_near(o.position.x, o.position.y))
    }

    /// `ExploredAreaMap::UpdateMapNoteVisibility` (0x007C9E30): the `MapNoteVisible` of every object the map pins, one flag
    /// per object. In order, each of the area's map notes (`MapNoteList::GetMapNotes` 0x007C4300, 0x007C9E57-0x007C9E94) and
    /// each of the journal's plot givers (0x007C9EC0-0x007C9ED5) takes [`Grid::update_map_note_visible`]; then each plot
    /// destination (0x007C9F00-0x007C9F40) takes it too, unless the PlotAssist option is above
    /// [`PLOT_ASSIST_DESTINATIONS_SHOWN`], when it is made visible without the test (`SetMapNoteVisible(1)` 0x00697970 on
    /// `GetObjectById` 0x005D5BE0, nothing for an id naming no object). An object on more than one list keeps the last word.
    pub fn update_map_note_visibility(
        &self,
        world: &crate::world::World,
        notes: &[u32],
        givers: &[u32],
        destinations: &[u32],
        plot_assist: i32,
    ) -> std::collections::HashMap<u32, bool> {
        let mut visible = std::collections::HashMap::new();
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

    /// Every cell set, or none (`SetAllExplored`, 0x007C9E00: the bytes all 0xFF or all 0, then the mask repainted, which the
    /// host does when it draws the map).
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

    /// The mask the movie is given (`GUIMap::Begin` 0x0072F110 to `End`, the stamps by 0x007C9C60): 256 by 256 RGBA cleared to
    /// zero, each set cell's brush added with the larger alpha, black. A brush is `width * height` alpha bytes, row by row from
    /// the top of its picture, which the quad lays at its -y edge ([`QUAD_HALF`]: v grows with y). The quad is `180 / (width of the rectangle)` clip units on a side (90 m) for both axes (the scale of
    /// 0x007C9D70), turned counter-clockwise by `rand() % 360` degrees ([`stamp_turn`]) after `srand` of the bits of `x * 10 + y` of its place in clip units
    /// (0x0072F040), centred on the cell's lower left corner (0x007C9700), north up.
    ///
    /// The cells are stamped in the refresh's order (`MinimapRefreshOperation::Execute` 0x007C9C60): column by column, x
    /// outer and y inner. Each stamp reseeds and draws the CRT stream of `random`, the world's ([`stamp_angle`]), which is
    /// left as the last stamp leaves it; a brush with no picture is still stamped, its quad drawing nothing. The exe runs the
    /// refresh in `IGraphicsInternal::EndFrame` (0x00528BB0, from `RenderFrame` 0x0052A600 on the main thread, after
    /// `UpdateGUI`), once a repaint is asked (`ExploredAreaMap::RequestMaskRepaint` 0x007C9D70: the map shown, its area made
    /// current, the device restored); the host paints as the map is up and its cells change.
    pub fn mask(&self, brush: &[u8], brush_w: usize, brush_h: usize, random: &mut Randoms) -> Vec<u8> {
        let mut rgba = vec![0u8; MASK * MASK * 4];
        if self.w == 0 || self.h == 0 {
            return rgba;
        }
        let pictured = brush.len() >= brush_w * brush_h && brush_w != 0 && brush_h != 0;
        // The brush scale, a float (`GUIMap+0xC4`): the radius over the rectangle's width, doubled twice and widened
        // ([`BRUSH_DOUBLE`], [`BRUSH_SPREAD`]), 180 / width for the 36 m radius. A clip unit is half the mask's side.
        let scale = (f64::from(RADIUS) / (self.max.0 - self.min.0) * BRUSH_DOUBLE * BRUSH_DOUBLE * BRUSH_SPREAD) as f32;
        let clip_unit = MASK as f64 / CLIP_SCALE;
        let side = f64::from(scale) * clip_unit;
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
        // x over the width (+0x18) outer, 0x007C9C9E..0x007C9D06; y over the height (+0x1C) inner, 0x007C9CAC..0x007C9CF3; the
        // stamp at 0x007C9CE1.
        for ix in 0..self.w as i64 {
            for iy in 0..self.h as i64 {
                if !self.is_set((ix, iy)) {
                    continue;
                }
                let (clip_x, clip_y) = self.cell_to_clip((ix, iy));
                // The quad's matrix (0x0072F040), which the pixels are taken back through to the brush.
                let [[m00, m01, clip_x], [m10, m11, clip_y]] =
                    stamp_brush([clip_x, clip_y], scale, random).map(|row| row.map(f64::from));
                if !pictured {
                    continue;
                }
                let det = m00 * m11 - m01 * m10;
                let (cx, cy) = ((clip_x + 1.0) / 2.0 * MASK as f64, (1.0 - clip_y) / 2.0 * MASK as f64);
                let (px, py) = (cx.round() as i64, cy.round() as i64);
                for y in (py - reach).max(0)..(py + reach + 1).min(MASK as i64) {
                    for x in (px - reach).max(0)..(px + reach + 1).min(MASK as i64) {
                        // The pixel's offset from the centre in clip units (y up), taken back through the stamp's matrix into
                        // the quad's own units, then its texture coordinate: u = x + 1/2, v = y + 1/2 ([`QUAD_HALF`]), so the
                        // brush's first row is the quad's -y edge. A pixel is sampled at its whole coordinates, as the
                        // Direct3D 9 draw of 0x0072F0F7 rasterises (the viewport's 0 to 256 maps clip -1 to 1).
                        let (dx, dy) = ((x as f64 - cx) / clip_unit, (cy - y as f64) / clip_unit);
                        let (bx, by) = (
                            (m11 * dx - m01 * dy) / det + QUAD_HALF,
                            (m00 * dy - m10 * dx) / det + QUAD_HALF,
                        );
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

/// Where `CCCreature::OnPositionChanged` (0x006B5EF0) marks the explored map of `area` (`MarkPosition` 0x007C9D20 on the
/// creature's own area's map, `GetArea()->exploredMap`): only the controlled creature's change marks, and only its own
/// area's map, so the place is the controlled creature's where it stands in `area`, none elsewhere.
pub fn marking_place(world: &crate::world::World, area: u32) -> Option<(f32, f32)> {
    let controlled = crate::game::party::selection::controlled(world.party_state());
    world
        .place(controlled)
        .filter(|p| p.area == area)
        .map(|p| (p.position.x, p.position.y))
}

/// The divisor of the stamp's draw, a whole turn in degrees (`MOV ECX, 0x168` at 0x0072F09F, before the `IDIV`).
const STAMP_TURN_DEGREES: u32 = 360;

/// The angle of a stamp in whole degrees (0x0072F040): the process's CRT stream reseeded with the raw bits of the float
/// `x * 10 + y` (`srand` at 0x0072F08B, [`Randoms::crt_srand`]), then `rand() % 360` (`rand` at 0x0072F099): the stream
/// is left after that one draw, where the next caller of `rand` takes it up.
pub fn stamp_angle(x: f32, y: f32, random: &mut Randoms) -> u32 {
    let seed = ((f64::from(x) * 10.0 + f64::from(y)) as f32).to_bits(); // 0x0072F077..0x0072F086
    random.crt_srand(seed); // 0x0072F08B
    random.crt_rand() % STAMP_TURN_DEGREES // 0x0072F099, 0x0072F0A4
}

/// The turn of a stamp (`GUI::GUIMap::StampBrush` 0x0072F040): `Quaternion::FromYawPitchRoll` (0x004EE200) of the
/// [`stamp_angle`] as the yaw in degrees (the remainder loaded as an int and stored as a float, 0x0072F0AB), pitch and roll
/// zero: counter-clockwise about +z in clip space, y up. `FromQuaternionTranslationScale` (0x004D3E30) puts it in the brush
/// quad's matrix as rotation times scale, the scale (s, s, 0) from `GUIMap+0xC4`, then the place as the translation.
pub fn stamp_turn(x: f32, y: f32, random: &mut Randoms) -> Quat {
    Quat::from_yaw_pitch_roll(stamp_angle(x, y, random) as f32, 0.0, 0.0)
}

/// The double 2.0 at 0x00AE7108 `Math::Matrix4x4f::FromQuaternionTranslationScale` (0x004D3E30) doubles the quaternion's
/// products by (loaded at 0x004D3EA8).
const MATRIX_TWO: f64 = 2.0;

/// `GUI::GUIMap::StampBrush` (0x0072F040): the matrix the brush quad is drawn with into the mask, of a place in clip units
/// and the brush scale (the float at `GUIMap+0xC4`, read twice at 0x0072F05A and 0x0072F067 as the scale (s, s, 0)). The turn
/// is [`stamp_turn`] of the place, and `Math::Matrix4x4f::FromQuaternionTranslationScale` (0x004D3E30, called at 0x0072F0D4)
/// makes the matrix of it, the place and the scale: here its rows of x and y, each the turn's two columns times the scale
/// and then the place. The squares are rounded to floats (the stores at 0x004D3E60 to 0x004D3E83), the doubled products are
/// not, and each element is rounded to a float as it is stored.
///
/// Left out: the matrix's z row and column, which the scale's zero (0x0072F071) clears and a flat mask has no use for, and
/// the place's z. The draw itself (slot +0x8 of the brush material `GUIMap+0xD8`, called at 0x0072F0F7 with the quad +0xD4
/// and the render context +0xE4 that holds the matrix at +0x80) is [`Grid::mask`]'s raster, and the test of the flag at
/// `GUIMap+0xC0` (0x0072F04C, nothing drawn outside `BeginMaskRender` to `EndMaskRender`) has no case here: `Grid::mask` is
/// that whole span.
pub fn stamp_brush(pos: [f32; 2], scale: f32, random: &mut Randoms) -> [[f32; 3]; 2] {
    let Quat { x, y, z, w } = stamp_turn(pos[0], pos[1], random);
    let scale = f64::from(scale);
    let [xx, yy, zz, ww] = [x * x, y * y, z * z, w * w].map(f64::from);
    let [x, y, z, w] = [x, y, z, w].map(f64::from);
    let w2 = w * MATRIX_TWO;
    let xy2 = x * MATRIX_TWO * y;
    [
        [
            ((xx + ww - yy - zz) * scale) as f32,
            ((xy2 - z * w2) * scale) as f32,
            pos[0],
        ],
        [
            ((z * w2 + xy2) * scale) as f32,
            ((ww - xx + yy - zz) * scale) as f32,
            pos[1],
        ],
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// `CCCreature::OnPositionChanged` (0x006B5EF0) marks only for the controlled creature, and only its own area's map: an
    /// area's map is marked at the controlled creature's place while it stands there, and at no place while it stands in
    /// another area.
    #[test]
    fn only_the_controlled_creature_marks_and_only_its_own_areas_map() {
        use crate::world::state::object::ObjectType;
        let mut w = crate::world::World::default();
        let (here, there) = (
            w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO),
            w.add(ObjectType::Area, "b", "b", w.module(), Vec3::ZERO),
        );
        let hero = w.hero();
        w.put_in_area(hero, here);
        w.place_mut(hero).unwrap().position = Vec3::new(10.0, 20.0, 0.0);
        w.party_state_mut().selection.put(&[hero]);
        w.add(ObjectType::Creature, "other", "other", here, Vec3::new(50.0, 50.0, 0.0));
        assert_eq!(marking_place(&w, here), Some((10.0, 20.0)), "the controlled creature's");
        assert_eq!(marking_place(&w, there), None, "not another area's map");
    }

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
        assert!(g.mark_position(100.0, 100.0));
        // The same cell again: nothing, whatever the bits.
        assert!(!g.mark_position(100.5, 100.5));
        assert!(g.mark_position(110.0, 100.0));
        // Back to the first: the bit is already set.
        assert!(!g.mark_position(100.0, 100.0));
        assert_eq!(g.bytes().iter().map(|b| b.count_ones()).sum::<u32>(), 2);
        // The top and right edges are outside the grid.
        assert!(!g.mark_position(255.8165, 249.1079));
        assert!(!g.mark_position(1000.0, 1000.0));
    }

    /// 0x007C9D3C then 0x007C9D60: the place's cell by WorldToCell is the one bit set.
    #[test]
    fn marking_a_place_sets_its_cells_bit_alone() {
        // 60 by 30 m: 10 by 5 cells. (30, 12) is the cell (5, 2).
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 12.0));
        assert!(g.is_set((5, 2)));
        assert_eq!(g.count(), 1);
    }

    /// 0x007C9D45-0x007C9D51: a place in the last cell marked is skipped, even when that cell's bit was cleared since.
    #[test]
    fn the_last_cell_is_not_marked_again_though_cleared() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 12.0));
        g.set_all(false);
        // (31, 13) is the cell (5, 2) too.
        assert!(!g.mark_position(31.0, 13.0));
        assert!(!g.is_set((5, 2)));
        assert_eq!(g.count(), 0);
    }

    /// 0x007C9D4C, 0x007C9D51: a cell is new when its column or its row differs.
    #[test]
    fn a_new_row_or_a_new_column_is_a_new_cell() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 12.0));
        // The same column, the next row: the cell (5, 3).
        assert!(g.mark_position(30.0, 18.0));
        assert!(g.is_set((5, 3)));
        // The same row, the next column: the cell (6, 3).
        assert!(g.mark_position(36.0, 18.0));
        assert!(g.is_set((6, 3)));
        assert_eq!(g.count(), 3);
    }

    /// 0x007C9D57, 0x007C9D5D: only the one last cell is kept, so coming back to a cell after another marks it again.
    #[test]
    fn only_the_last_cell_is_remembered() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 12.0));
        assert!(g.mark_position(42.0, 12.0));
        g.set_all(false);
        assert!(g.mark_position(30.0, 12.0));
        assert!(g.is_set((5, 2)));
        assert_eq!(g.count(), 1);
    }

    /// 0x007C9D57-0x007C9D60: a cell outside the grid sets nothing but becomes the last cell.
    #[test]
    fn a_cell_outside_the_grid_becomes_the_last_one() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 12.0));
        g.set_all(false);
        // (60, 12) is the cell (10, 2), past the last column: nothing set.
        assert!(!g.mark_position(60.0, 12.0));
        assert_eq!(g.count(), 0);
        // The cell (5, 2) is no longer the last: marked again.
        assert!(g.mark_position(30.0, 12.0));
        assert!(g.is_set((5, 2)));
        // A place in the outside cell after an inside one: still nothing set.
        assert!(!g.mark_position(1000.0, 12.0));
        assert_eq!(g.count(), 1);
    }

    /// 0x007C9589-0x007C959B: a fresh grid's last cell is (-1, -1), which no place reaches, so the cell (0, 0) is marked first.
    #[test]
    fn the_first_place_is_marked_even_at_cell_0() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(0.0, 0.0));
        assert!(g.is_set((0, 0)));
        // A place far before the rectangle, kept to the cell (0, 0) by WorldToCell: the same cell, skipped.
        let mut h = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(h.mark_position(-100.0, -100.0));
        assert!(h.is_set((0, 0)));
        h.set_all(false);
        assert!(!h.mark_position(0.0, 0.0));
        assert_eq!(h.count(), 0);
    }

    #[test]
    fn a_save_is_taken_only_at_its_size_and_linked_ones_are_or_ed() {
        let mut g = forest();
        let mut other = forest();
        other.mark_position(50.0, 60.0);
        assert!(!g.load(&[1, 2, 3]));
        assert!(g.load(other.bytes()));
        assert!(g.is_set(g.cell(50.0, 60.0)));
        let mut third = forest();
        third.mark_position(200.0, 200.0);
        assert!(g.merge(third.bytes()));
        assert!(g.is_set(g.cell(50.0, 60.0)) && g.is_set(g.cell(200.0, 200.0)));
        assert!(!g.merge(&[0]));
    }

    #[test]
    fn an_object_shows_within_34_m_of_an_explored_cell() {
        let mut g = forest();
        g.mark_position(100.0, 100.0);
        assert!(!g.no_explored_cell_near(100.0, 100.0));
        assert!(!g.no_explored_cell_near(120.0, 100.0));
        assert!(g.no_explored_cell_near(160.0, 100.0));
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

    /// 0x007C9E0D-0x007C9E1A: explored fills all W * H / 8 + 1 bytes with 0xFF, the last byte's spare bits too.
    #[test]
    fn filling_explored_sets_every_byte_and_cell() {
        // 60 by 30 m: 10 by 5 cells, 51 bits in 7 bytes.
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        g.set_all(true);
        assert_eq!(g.bytes(), &[0xFF; 7]);
        assert_eq!(g.count(), 7 * 8);
        assert!((0..10).all(|x| (0..5).all(|y| g.is_set((x, y)))));
    }

    /// 0x007C9E10: a zero flag fills every byte with 0.
    #[test]
    fn filling_unexplored_clears_every_byte() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        g.set_all(true);
        g.set_all(false);
        assert_eq!(g.bytes(), &[0; 7]);
        assert_eq!(g.count(), 0);
        assert!(!(0..10).any(|x| (0..5).any(|y| g.is_set((x, y)))));
    }

    /// 0x007C9E1A: a memset, so whatever the grid held is replaced, not OR-ed into.
    #[test]
    fn the_fill_replaces_the_bits() {
        let mixed = [0xA5, 0x01, 0, 0x80, 0x3C, 0, 0x04];
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.load(&mixed));
        g.set_all(false);
        assert_eq!(g.bytes(), &[0; 7]);
        assert!(g.load(&mixed));
        g.set_all(true);
        assert_eq!(g.bytes(), &[0xFF; 7]);
    }

    /// Only the bits (+0x10) are written: the last cell marked stays, so MarkPosition (0x007C9D20) still skips it after.
    #[test]
    fn the_fill_keeps_the_last_marked_cell() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 12.0));
        g.set_all(false);
        assert!(!g.mark_position(30.0, 12.0));
        assert!(!g.is_set((5, 2)));
        // Another cell is marked as ever.
        assert!(g.mark_position(36.0, 12.0));
        assert!(g.is_set((6, 2)));
    }

    /// 0x007C9E24: the mask is repainted from the filled bits: stamped all over after explored, clear after unexplored.
    #[test]
    fn the_mask_follows_the_fill() {
        // 1800 m: 300 by 300 cells under a 256 pixel mask, each stamp 12.8 pixels on a side.
        let mut g = Grid::new(0.0, 0.0, 1800.0, 1800.0);
        assert!(g.mark_position(900.0, 900.0));
        g.set_all(true);
        let mask = g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default());
        assert!(mask.chunks(4).all(|p| p[3] == 255));
        g.set_all(false);
        assert!(
            g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default())
                .iter()
                .all(|b| *b == 0)
        );
    }

    #[test]
    fn the_stamp_angle_is_the_crts() {
        // srand(0): the generator's first draw is 38, the CRT's known value after srand(0) (seed 0x269EC3 >> 16 = 38).
        assert_eq!(stamp_angle(0.0, 0.0, &mut crate::random::Randoms::default()), 38);
        // Whole degrees, 0 to 359, wherever the place.
        for i in -20..=20 {
            for j in -20..=20 {
                assert!(stamp_angle(i as f32 / 20.0, j as f32 / 20.0, &mut crate::random::Randoms::default()) < 360);
            }
        }
    }

    /// `MinimapRefreshOperation::Execute` (0x007C9C60) stamps the explored cells x outer and y inner (0x007C9C9E, 0x007C9CAC),
    /// and each stamp reseeds the process's CRT stream (`srand` at 0x0072F08B) and draws it once (`rand` at 0x0072F099): the
    /// world's stream after the mask is the last stamp's, the explored cell of the greatest x and of those the greatest y,
    /// whatever was drawn before, and a brush with no picture is stamped all the same.
    #[test]
    fn the_mask_leaves_the_crt_stream_at_its_last_stamps_draw() {
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        g.mark_position(15.0, 120.0);
        g.mark_position(60.0, 18.0);
        let (high_row, high_column) = (g.cell(15.0, 120.0), g.cell(60.0, 18.0));
        assert!(
            high_row.0 < high_column.0 && high_row.1 > high_column.1,
            "the later column has the lower row"
        );
        let mut random = Randoms::default();
        random.crt_rand();
        random.crt_rand();
        g.mask(&[255; 16], 4, 4, &mut random);
        let (x, y) = g.cell_to_clip(high_column);
        let mut want = Randoms::default();
        stamp_angle(x, y, &mut want);
        assert_eq!(
            random, want,
            "the last stamp is the later column's, not the higher row's"
        );
        let mut bare = Randoms::default();
        assert!(g.mask(&[], 0, 0, &mut bare).iter().all(|b| *b == 0));
        assert_eq!(bare, want, "stamped with no picture");
        let mut none = Randoms::default();
        none.crt_rand();
        let before = none;
        Grid::new(0.0, 0.0, 180.0, 180.0).mask(&[255; 16], 4, 4, &mut none);
        assert_eq!(none, before, "no explored cell, no stamp");
    }

    /// 0x0072F077-0x0072F08B: srand is given the float's bits, not the float truncated to an integer.
    #[test]
    fn the_seed_is_the_bits_of_x_times_10_plus_y() {
        // 0.25 * 10 - 0.5 = 2.0, bits 0x40000000: 0x40269EC3 >> 16 & 0x7FFF = 0x4026 = 16422, % 360 = 222; srand(2) would
        // draw 45.
        assert_eq!(stamp_angle(0.25, -0.5, &mut crate::random::Randoms::default()), 222);
        // 0.1 * 10 = 1.0, bits 0x3F800000: 0x41A69EC3 >> 16 = 16806, % 360 = 246; srand(1) would draw 41.
        assert_eq!(stamp_angle(0.1, 0.0, &mut crate::random::Randoms::default()), 246);
    }

    /// The seed is set on every call: a place's angle is always its own, and places whose x * 10 + y are the same float share it.
    #[test]
    fn a_place_always_gets_the_same_angle() {
        assert_eq!(
            stamp_angle(0.3, 0.7, &mut crate::random::Randoms::default()),
            stamp_angle(0.3, 0.7, &mut crate::random::Randoms::default())
        );
        assert_eq!(
            stamp_angle(0.1, 0.0, &mut crate::random::Randoms::default()),
            stamp_angle(0.0, 1.0, &mut crate::random::Randoms::default())
        );
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        g.mark_position(90.0, 90.0);
        g.mark_position(30.0, 120.0);
        assert_eq!(
            g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default()),
            g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default())
        );
    }

    /// 0x004EE200 called with (angle, 0, 0): a yaw about +z, degrees turned to radians by the exe's factor, no pitch or roll.
    #[test]
    fn the_turn_is_a_yaw_of_the_angle_in_the_exes_degrees() {
        let a = stamp_angle(0.25, -0.5, &mut crate::random::Randoms::default());
        let turn = stamp_turn(0.25, -0.5, &mut crate::random::Randoms::default());
        assert_eq!(turn, Quat::from_yaw_pitch_roll(a as f32, 0.0, 0.0));
        assert_eq!(
            turn,
            Quat::from_rotation_z(crate::math::angle::degrees_to_radians(a as f32))
        );
        let r = f64::from(crate::math::angle::degrees_to_radians(a as f32));
        let Vec3 { x, y, z } = turn.rotate(Vec3::new(1.0, 0.0, 0.0));
        assert!((f64::from(x) - r.cos()).abs() < 1e-6 && (f64::from(y) - r.sin()).abs() < 1e-6 && z.abs() < 1e-6);
    }

    fn close(a: f32, b: f64) -> bool {
        (f64::from(a) - b).abs() < 1e-6
    }

    /// 0x0072F0B7 then 0x0072F0D4: the matrix's x row is (cos, -sin) and its y row (sin, cos) of the place's angle.
    #[test]
    fn the_brush_matrix_turns_counter_clockwise_by_the_stamp_angle() {
        // The place (0, 0) turns by 38 degrees, the place (1, 0) (seed bits of 10.0, 0x41200000: the draw 15558) by 78.
        for (place, degrees) in [([0.0, 0.0], 38.0_f32), ([1.0, 0.0], 78.0)] {
            assert_eq!(
                stamp_angle(place[0], place[1], &mut crate::random::Randoms::default()) as f32,
                degrees
            );
            let (sin, cos) = f64::from(crate::math::angle::degrees_to_radians(degrees)).sin_cos();
            let [[m00, m01, _], [m10, m11, _]] = stamp_brush(place, 1.0, &mut crate::random::Randoms::default());
            assert!(close(m00, cos) && close(m01, -sin), "{m00} {m01}");
            assert!(close(m10, sin) && close(m11, cos), "{m10} {m11}");
        }
    }

    /// 0x0072F05A and 0x0072F067: the one float at GUIMap+0xC4 scales x and y alike, so each axis of the quad is that long.
    #[test]
    fn the_brush_matrix_is_scaled_alike_on_both_axes() {
        let one = stamp_brush([0.25, -0.5], 1.0, &mut crate::random::Randoms::default());
        let third = stamp_brush([0.25, -0.5], 0.3, &mut crate::random::Randoms::default());
        for row in 0..2 {
            for col in 0..2 {
                assert!(close(third[row][col], f64::from(one[row][col]) * f64::from(0.3_f32)));
            }
        }
        let [[m00, m01, _], [m10, m11, _]] = third;
        assert!(close(m00.hypot(m10), f64::from(0.3_f32)) && close(m01.hypot(m11), f64::from(0.3_f32)));
        // No turn is lost to the scale: the columns stay at right angles.
        assert!(close(m00 * m01 + m10 * m11, 0.0));
    }

    /// 0x0072F0C7: the place is the matrix's translation as it was given, whatever the scale and the turn.
    #[test]
    fn the_brush_matrix_is_centred_on_its_place() {
        let [[_, _, tx], [_, _, ty]] = stamp_brush([0.25, -0.5], 0.3, &mut crate::random::Randoms::default());
        assert_eq!((tx, ty), (0.25, -0.5));
        let place = [-1.0 / 3.0, 0.7];
        let [[_, _, tx], [_, _, ty]] = stamp_brush(place, 2.0, &mut crate::random::Randoms::default());
        assert_eq!([tx, ty], place);
    }

    /// The quad turns counter-clockwise in clip space (y up): the brush's right side lands at (cos a, sin a) from the centre,
    /// which on the mask (y down) is up and to the right for a = 38.
    #[test]
    fn the_stamp_turns_counter_clockwise_on_the_map() {
        // A 180 m wide map: the quad is 180 / 180 clip units, 128 pixels, on a side; the cell at (90, 90) is centred at clip
        // (0, 0), pixel (128, 128), and its angle is 38.
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        g.mark_position(90.0, 90.0);
        assert_eq!(stamp_angle(0.0, 0.0, &mut crate::random::Randoms::default()), 38);
        // Opaque only in the brush's two rightmost columns of 8.
        let brush: Vec<u8> = (0..64).map(|i| if i % 8 >= 6 { 255 } else { 0 }).collect();
        let mask = g.mask(&brush, 8, 8, &mut crate::random::Randoms::default());
        let a = f64::from(crate::math::angle::degrees_to_radians(38.0));
        let at = |angle: f64| {
            let (x, y) = (128.0 + 0.4 * 128.0 * angle.cos(), 128.0 - 0.4 * 128.0 * angle.sin());
            mask[(y.round() as usize * MASK + x.round() as usize) * 4 + 3]
        };
        assert_eq!(at(a), 255);
        // Turned the other way, or the far side: clear.
        assert_eq!(at(-a), 0);
        assert_eq!(at(a + std::f64::consts::PI), 0);
    }

    /// 0x004D3E30 with the scale (s, s, 0) and the place as the translation: the quad is square on the mask whatever the
    /// rectangle's height, side 180 / width clip units, centred on the place.
    #[test]
    fn the_stamp_is_square_and_centred_on_its_place() {
        // 180 by 90 m: the quad is 128 pixels on a side for both axes; its area stays 128 * 128 whatever its turn.
        let mut g = Grid::new(0.0, 0.0, 180.0, 90.0);
        g.mark_position(90.0, 45.0);
        let mask = g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default());
        let lit: Vec<(f64, f64)> = (0..MASK * MASK)
            .filter(|i| mask[i * 4 + 3] == 255)
            .map(|i| ((i % MASK) as f64, (i / MASK) as f64))
            .collect();
        let area = lit.len() as f64;
        assert!((area - 128.0 * 128.0).abs() < 128.0 * 128.0 * 0.03, "{area}");
        // The cell (15, 8) of 30 by 15: clip (0, 16 / 15 - 1), pixel (128, (1 - 1 / 15) / 2 * 256).
        let (cx, cy) = (
            lit.iter().map(|p| p.0).sum::<f64>() / area,
            lit.iter().map(|p| p.1).sum::<f64>() / area,
        );
        assert!(
            (cx - 128.0).abs() < 1.0 && (cy - (1.0 - 1.0 / 15.0) / 2.0 * 256.0).abs() < 1.0,
            "{cx} {cy}"
        );
    }

    /// 0x007C9700: a cell's lower left corner, 2 * (x / W) - 1 on each axis: (0, 0) is (-1, -1), half way is 0.
    #[test]
    fn a_cell_maps_to_its_lower_left_corner_in_clip_units() {
        // 60 by 60 m: 10 by 10 cells.
        let g = Grid::new(0.0, 0.0, 60.0, 60.0);
        assert_eq!(g.cell_to_clip((0, 0)), (-1.0, -1.0));
        assert_eq!(g.cell_to_clip((5, 5)), (0.0, 0.0));
        assert_eq!(g.cell_to_clip((5, 0)), (0.0, -1.0));
    }

    /// 0x007C970A, 0x007C9712: x over the width, y over the height.
    #[test]
    fn each_axis_is_over_its_own_cell_count() {
        // 60 by 30 m: 10 by 5 cells.
        let g = Grid::new(0.0, 0.0, 60.0, 30.0);
        let (x, y) = g.cell_to_clip((2, 2));
        assert!((x - -0.6).abs() < 1e-6, "{x}");
        assert!((y - -0.2).abs() < 1e-6, "{y}");
    }

    /// Clip y grows with the row: a cell high on the map is stamped high on the mask (y down), none of it low.
    #[test]
    fn a_higher_row_is_higher_on_the_mask() {
        // 1800 m wide: 300 by 300 cells, the quad 12.8 pixels on a side. (900, 1500) is the cell (150, 250): clip (0, 2/3),
        // pixel (128, 256 / 6).
        let mut g = Grid::new(0.0, 0.0, 1800.0, 1800.0);
        assert!(g.mark_position(900.0, 1500.0));
        assert!(g.cell_to_clip((150, 250)).1 > g.cell_to_clip((150, 249)).1);
        let mask = g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default());
        assert_eq!(mask[(42 * MASK + 128) * 4 + 3], 255);
        assert_eq!(mask[(213 * MASK + 128) * 4 + 3], 0);
    }

    /// 0x007C970D then 0x007C9728: the fraction is a float before it is doubled less one, and the result a float again. 1 of 3
    /// cells: f32(1/3) is 0x3EAAAAAB, so 2 * it - 1 is 0xBEAAAAAA, not -1/3 rounded once (0xBEAAAAAB). Its bits are the seed.
    #[test]
    fn the_fraction_is_rounded_to_a_float_before_it_is_doubled() {
        // 18 by 30 m: 3 by 5 cells.
        let g = Grid::new(0.0, 0.0, 18.0, 30.0);
        let (x, _) = g.cell_to_clip((1, 0));
        assert_eq!(x.to_bits(), 0xBEAA_AAAA);
        assert_ne!(x, (-1.0_f64 / 3.0) as f32);
    }

    /// 0x007C96C5-0x007C96CC: a cell's index is y * W + x, row 0 first; (0, 1) follows (W - 1, 0).
    #[test]
    fn cells_are_numbered_row_by_row_from_the_bottom() {
        // 60 by 30 m: 10 by 5 cells, 51 bits in 7 bytes.
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        // (0, 6) is the cell (0, 1): index 10, byte 1, bit 2.
        assert!(g.mark_position(0.0, 6.0));
        assert_eq!(g.bytes(), &[0, 0x04, 0, 0, 0, 0, 0]);
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        // Index 9, byte 1, bit 1: the cell (9, 0), the last of row 0.
        assert!(g.load(&[0, 0x02, 0, 0, 0, 0, 0]));
        assert!(g.is_set((9, 0)));
        assert!(!g.is_set((0, 1)) && !g.is_set((1, 0)));
    }

    /// 0x007C96D4-0x007C96DA: a cell's byte is its index over 8.
    #[test]
    fn eight_cells_share_a_byte() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.load(&[0xFF, 0, 0, 0, 0, 0, 0]));
        assert!((0..8).all(|x| g.is_set((x, 0))));
        assert!(!g.is_set((8, 0)));
        assert_eq!(g.count(), 8);
    }

    /// 0x007C96DD-0x007C96EB: a cell's bit is its index modulo 8, lowest first.
    #[test]
    fn the_lowest_bit_is_the_first_cell() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.load(&[0x01, 0, 0, 0, 0, 0, 0]));
        assert!(g.is_set((0, 0)) && !g.is_set((7, 0)));
        assert!(g.load(&[0x80, 0, 0, 0, 0, 0, 0]));
        assert!(g.is_set((7, 0)) && !g.is_set((0, 0)));
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        // (42, 0) is the cell (7, 0).
        assert!(g.mark_position(42.0, 0.0));
        assert_eq!(g.bytes()[0], 0x80);
    }

    /// 0x007C9698, 0x007C969F: a cell with a coordinate below zero is outside, even with every bit set.
    #[test]
    fn a_cell_below_zero_is_not_in_the_grid() {
        // 60 by 30 m: 10 by 5 cells.
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        g.set_all(true);
        assert!(!g.is_set((-1, 0)));
        assert!(!g.is_set((0, -1)));
        assert!(!g.is_set((-1, -1)));
    }

    /// 0x007C96A4, 0x007C96A9: a cell at or past the width or the height is outside, though its bit index lands on a bit of
    /// the grid's own bytes; a place on the right edge marks nothing.
    #[test]
    fn a_cell_at_the_width_or_height_is_not_in_the_grid() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert_eq!((g.w, g.h), (10, 5));
        // (60, 12) is the cell (10, 2): its index 30 is the cell (0, 3)'s.
        assert!(!g.mark_position(60.0, 12.0));
        assert_eq!(g.count(), 0);
        assert!(!g.is_set((0, 3)));
        g.set_all(true);
        assert!(!g.is_set((10, 0)));
        assert!(!g.is_set((0, 5)));
        assert!(!g.is_set((10, 5)));
    }

    /// 0x007C96AB: every cell from (0, 0) to (W - 1, H - 1) is inside; the corners mark and read as explored.
    #[test]
    fn the_corner_cells_are_in_the_grid() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(0.0, 0.0));
        assert!(g.mark_position(54.0, 24.0));
        assert!(g.is_set((0, 0)) && g.is_set((9, 4)));
        assert_eq!(g.count(), 2);
        g.set_all(true);
        assert!((0..10).all(|x| (0..5).all(|y| g.is_set((x, y)))));
    }

    /// 0x007C9747-0x007C9770: x is over the rectangle's width and W, y over its height and H, each on its own.
    #[test]
    fn each_axis_of_a_place_is_over_its_own_side_and_count() {
        // 60 by 30 m: 10 by 5 cells. Half way across is cell 5 of 10; half way up, 3 of 5 (2.5 rounded up).
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 0.0));
        assert!(g.is_set((5, 0)));
        assert!(g.mark_position(0.0, 15.0));
        assert!(g.is_set((0, 3)));
        // Both at once: the same cells' columns and rows.
        assert!(g.mark_position(30.0, 15.0));
        assert!(g.is_set((5, 3)));
        assert_eq!(g.count(), 3);
    }

    /// 0x007C9774-0x007C9786: the fraction times the count plus [`CELL_ROUND`], truncated: the nearest whole cell.
    #[test]
    fn a_place_goes_to_the_nearest_whole_cell() {
        // 60 by 30 m: 10 by 5 cells of 6 m. 2.9 m is 0.48 of a cell, cell 0; 3.5 m is 0.58, cell 1.
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(2.9, 0.0));
        assert!(g.is_set((0, 0)));
        assert!(g.mark_position(3.5, 0.0));
        assert!(g.is_set((1, 0)));
        // 8.9 m is 1.48 cells, still cell 1: nothing new.
        let mut h = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(h.mark_position(8.9, 0.0));
        assert!(h.is_set((1, 0)) && h.count() == 1);
    }

    /// 0x007C975E: the fraction is stored as a float before it is multiplied by the count. 201326592 m wide is 2^25 cells,
    /// where a float fraction near 0.75 steps by 2 cells: 150994960 m is 0.75 + 1/(3 * 2^22) of the width, 25165827.17 cells
    /// unrounded, but the float fraction is 0.75 + 2^-24, 25165826 cells.
    #[test]
    fn the_fraction_is_a_float_before_it_is_times_the_count() {
        let mut g = Grid::new(0.0, 0.0, 201_326_592.0, 6.0);
        assert_eq!((g.w, g.h), (1 << 25, 1));
        assert!(g.mark_position(150_994_960.0, 0.0));
        assert!(g.is_set((25_165_826, 0)));
        assert!(!g.is_set((25_165_827, 0)));
        assert_eq!(g.count(), 1);
    }

    /// 0x007C978B-0x007C9795, 0x007C97C5-0x007C97CF: a cell below 0 is 0, so a place left of or below the rectangle marks
    /// the first column or row.
    #[test]
    fn a_place_before_the_rectangle_is_cell_0() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(-100.0, 12.0));
        assert!(g.is_set((0, 2)));
        assert!(g.mark_position(12.0, -100.0));
        assert!(g.is_set((2, 0)));
        assert!(g.mark_position(-100.0, -100.0));
        assert!(g.is_set((0, 0)));
        assert_eq!(g.count(), 3);
    }

    /// 0x007C9797-0x007C97A9, 0x007C97D1-0x007C97EE: a cell is at most W (H), one past the last; a place in the last half
    /// cell or past the far edges marks nothing.
    #[test]
    fn a_place_at_or_past_the_far_edge_is_cell_w_or_h() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        // 56 m is 9.33 cells: the last column.
        assert!(g.mark_position(56.0, 0.0));
        assert!(g.is_set((9, 0)));
        // 57.5 m is 9.58 cells, cell 10; 1000 m is cell 10 too, kept there.
        assert!(!g.mark_position(57.5, 0.0));
        assert!(!g.mark_position(1000.0, 6.0));
        assert!(!g.mark_position(0.0, 1000.0));
        assert_eq!(g.count(), 1);
    }

    /// `_ftol2_sse` (0x008E3505, `CVTTSD2SI`): a sum past the int range is 0x80000000, which the lower limit makes 0, so a
    /// place that far past the right edge marks the first column, not nothing.
    #[test]
    fn a_place_too_far_for_an_int_is_cell_0() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        // 1e9 m is 1.7e8 cells, in range: cell 10, outside.
        assert!(!g.mark_position(1.0e9, 0.0));
        assert_eq!(g.count(), 0);
        // 3e10 m is 5e9 cells, past 2^31: cell 0.
        assert!(g.mark_position(3.0e10, 0.0));
        assert!(g.is_set((0, 0)));
        // The same on y: (12, 3e10) is the cell (2, 0).
        assert!(g.mark_position(12.0, 3.0e10));
        assert!(g.is_set((2, 0)));
        assert!(g.mark_position(3.0e10, 12.0));
        assert!(g.is_set((0, 2)));
        assert_eq!(g.count(), 3);
    }

    /// 0x007C981B-0x007C9836: a cell's place is its lower left corner, min + side * i / n.
    #[test]
    fn a_cells_place_is_its_lower_left_corner() {
        // 60 by 30 m from (10, 20): 10 by 5 cells of 6 m.
        let g = Grid::new(10.0, 20.0, 70.0, 50.0);
        assert_eq!(g.cell_to_world((0, 0)), (10.0, 20.0));
        assert_eq!(g.cell_to_world((3, 2)), (28.0, 32.0));
        assert_eq!(g.cell_to_world((9, 4)), (64.0, 44.0));
    }

    /// 0x007C9805-0x007C9817: x is over W and the width, y over H and the height.
    #[test]
    fn each_axis_of_a_cell_is_over_its_own_count_and_side() {
        // 60 by 30 m: 10 by 5 cells. Row 3 of 5 is 18 m up (3 of 10 would be 9).
        let g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert_eq!(g.cell_to_world((5, 0)), (30.0, 0.0));
        assert_eq!(g.cell_to_world((0, 3)), (0.0, 18.0));
        assert_eq!(g.cell_to_world((5, 3)), (30.0, 18.0));
    }

    /// 0x007C9817 then 0x007C9828: the cell over the count is a float before it is times the side, and the corner a float.
    /// 18 m from -3: 3 cells, and cell 1 is f32(1/3) * 18 - 3 = 3.00000018, stored as the float above 3 (0x40400001), not
    /// the 3 that 18 / 3 - 3 is.
    #[test]
    fn the_cells_fraction_is_a_float_before_it_is_times_the_side() {
        let g = Grid::new(-3.0, 0.0, 15.0, 6.0);
        assert_eq!((g.w, g.h), (3, 1));
        let (x, y) = g.cell_to_world((1, 0));
        assert_eq!(x.to_bits(), 0x4040_0001);
        assert_ne!(x, 3.0);
        assert_eq!(y, 0.0);
    }

    /// No limit between 0x007C9800 and 0x007C983A: cell W (H) is the far edge, and cells outside lie on the same line.
    #[test]
    fn a_cell_outside_the_grid_has_a_place_past_its_edges() {
        let g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert_eq!(g.cell_to_world((10, 5)), (60.0, 30.0));
        assert_eq!(g.cell_to_world((12, 0)), (72.0, 0.0));
        assert_eq!(g.cell_to_world((-1, -1)), (-6.0, -6.0));
    }

    /// 0x007C9A50 measures from each set cell's corner (0x007C9800), not its centre.
    #[test]
    fn nearness_is_measured_from_a_cells_corner() {
        // 60 by 30 m: (30, 12) marks the cell (5, 2), corner (30, 12), centre (33, 15).
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 12.0));
        assert!(g.is_set((5, 2)));
        // 34 m right of the corner (31.1 from the centre): near within SEEN, 34.2 m.
        assert!(!g.no_explored_cell_near(64.0, 12.0));
        // 34.5 m right of the corner, though 31.6 from the centre: not near.
        assert!(g.no_explored_cell_near(64.5, 12.0));
    }

    /// 0x007C99F6: a cell's bit is ORed into its byte; every other bit stays, and a cell already set changes nothing.
    #[test]
    fn marking_a_cell_keeps_every_other_bit() {
        // 60 by 30 m: 10 by 5 cells, 51 bits in 7 bytes.
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.load(&[0xFF, 0x01, 0xA0, 0, 0, 0, 0x04]));
        // (6, 6) is the cell (1, 1): index 11, byte 1, bit 3.
        assert!(g.mark_position(6.0, 6.0));
        assert_eq!(g.bytes(), &[0xFF, 0x09, 0xA0, 0, 0, 0, 0x04]);
        // (0, 0) is the cell (0, 0), already set: the bytes are as they were.
        assert!(!g.mark_position(0.0, 0.0));
        assert_eq!(g.bytes(), &[0xFF, 0x09, 0xA0, 0, 0, 0, 0x04]);
    }

    /// 0x007C9A2F-0x007C9A3D: a cell in the grid reads its own bit alone, whatever the rest of its byte holds.
    #[test]
    fn a_cell_reads_only_its_own_bit() {
        // 60 by 30 m: 10 by 5 cells. Byte 1 holds the indices 8 to 15: (8, 0), (9, 0), then (0, 1) to (5, 1).
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        // Every bit of byte 1 but bit 3, the index 11, the cell (1, 1).
        assert!(g.load(&[0, 0xF7, 0, 0, 0, 0, 0]));
        assert!(!g.is_set((1, 1)));
        assert!(g.is_set((0, 1)) && g.is_set((2, 1)) && g.is_set((9, 0)));
        // Only bit 3: the cell (1, 1) alone.
        assert!(g.load(&[0, 0x08, 0, 0, 0, 0, 0]));
        assert!(g.is_set((1, 1)));
        assert!(!g.is_set((0, 1)) && !g.is_set((2, 1)));
    }

    /// 0x007C9A8E, 0x007C9B44, 0x007C9BA8: true until an explored cell is found near; an unexplored one never counts.
    #[test]
    fn only_an_explored_cell_is_near() {
        // 60 by 30 m: 10 by 5 cells, none explored: no place has one near.
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.no_explored_cell_near(30.0, 12.0));
        assert!(g.no_explored_cell_near(0.0, 0.0));
        // The cell (5, 2), corner (30, 12): near at its corner, though every cell around is unexplored.
        assert!(g.mark_position(30.0, 12.0));
        assert!(!g.no_explored_cell_near(30.0, 12.0));
        assert!(!g.no_explored_cell_near(10.0, 12.0));
    }

    /// 0x007C9A6B, 0x007C9B6F: the radius is [`SEEN`], the float at 0xC38DF4, whoever asks.
    #[test]
    fn the_radius_is_seen() {
        // 120 by 60 m: 20 by 10 cells. (30, 12) is the cell (5, 2), corner (30, 12).
        let mut g = Grid::new(0.0, 0.0, 120.0, 60.0);
        assert!(g.mark_position(30.0, 12.0));
        assert_eq!(g.cell_to_world((5, 2)), (30.0, 12.0));
        assert!(!g.no_explored_cell_near(30.0 + SEEN - 0.1, 12.0));
        assert!(g.no_explored_cell_near(30.0 + SEEN + 0.1, 12.0));
        assert!(!g.no_explored_cell_near(30.0, 12.0 + SEEN - 0.1));
        assert!(g.no_explored_cell_near(30.0, 12.0 + SEEN + 0.1));
    }

    /// 0x007C9B9F-0x007C9BA6: near is strictly below R squared, so a corner exactly [`SEEN`] away is not near.
    #[test]
    fn a_corner_exactly_the_radius_away_is_not_near() {
        // 60 by 60 m: (0, 0) is the cell (0, 0), corner (0, 0).
        let mut g = Grid::new(0.0, 0.0, 60.0, 60.0);
        assert!(g.mark_position(0.0, 0.0));
        assert!(g.no_explored_cell_near(SEEN, 0.0));
        assert!(g.no_explored_cell_near(0.0, SEEN));
        // The float below the radius: near.
        let under = f32::from_bits(SEEN.to_bits() - 1);
        assert!(!g.no_explored_cell_near(under, 0.0));
        assert!(!g.no_explored_cell_near(0.0, under));
    }

    /// 0x007C9AD2-0x007C9B06: the cells searched are kept inside the grid, so a place outside the rectangle still finds the
    /// explored cells at its edge.
    #[test]
    fn a_place_outside_the_rectangle_finds_the_edge_cells() {
        // 60 by 30 m: 10 by 5 cells. (0, 0) and (0, 24) are the cells (0, 0) and (0, 4).
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(0.0, 0.0));
        // 11.2 m left of and below the corner (0, 0).
        assert!(!g.no_explored_cell_near(-10.0, -5.0));
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(0.0, 24.0));
        // 20 m above the rectangle, 26.5 m from the corner (0, 24).
        assert!(!g.no_explored_cell_near(5.0, 50.0));
        // Above the rectangle and farther than the radius from the corner: not near.
        assert!(g.no_explored_cell_near(0.0, 24.0 + SEEN + 0.1));
    }

    /// 0x007C9B67-0x007C9B85: the distance is the flat straight line, dx squared plus dy squared, not each axis alone.
    #[test]
    fn nearness_is_the_straight_line_in_x_and_y() {
        // 120 by 60 m: (30, 12) is the cell (5, 2), corner (30, 12).
        let mut g = Grid::new(0.0, 0.0, 120.0, 60.0);
        assert!(g.mark_position(30.0, 12.0));
        // 24 m along each axis is 33.9 m: near. 25 m along each is 35.4 m: not, though each axis is under the radius.
        assert!(!g.no_explored_cell_near(54.0, 36.0));
        assert!(g.no_explored_cell_near(55.0, 37.0));
        assert!(g.no_explored_cell_near(5.0, -13.0));
    }

    /// 0x007C9AF3, 0x007C9B03, 0x007C9B20: a grid with no columns or no rows has no explored cell near any place.
    #[test]
    fn a_grid_without_cells_has_none_near() {
        // 5 m wide: no column. 5 m high: no row.
        for g in [Grid::new(0.0, 0.0, 5.0, 30.0), Grid::new(0.0, 0.0, 60.0, 5.0)] {
            assert_eq!(g.w * g.h, 0);
            let mut g = g;
            g.set_all(true);
            assert!(g.no_explored_cell_near(0.0, 0.0));
            assert!(g.no_explored_cell_near(2.0, 2.0));
        }
    }

    /// The mask's alpha where a point of the brush quad (in its own units, y up) lands, for the one stamp of a 180 m wide map
    /// explored at (90, 90): clip (0, 0), pixel (128, 128), 128 pixels on a side, turned by 38 degrees.
    fn stamped(brush: &[u8], w: usize, h: usize, (qx, qy): (f64, f64)) -> u8 {
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        g.mark_position(90.0, 90.0);
        let mask = g.mask(brush, w, h, &mut crate::random::Randoms::default());
        let (sin, cos) = f64::from(crate::math::angle::degrees_to_radians(stamp_angle(
            0.0,
            0.0,
            &mut crate::random::Randoms::default(),
        ) as f32))
        .sin_cos();
        let (ox, oy) = (128.0 * (qx * cos - qy * sin), 128.0 * (qx * sin + qy * cos));
        let (x, y) = ((128.0 + ox).round() as usize, (128.0 - oy).round() as usize);
        mask[(y * MASK + x) * 4 + 3]
    }

    /// 0x0072F6E6-0x0072F710: the target is 256 by 256 and cleared as it is made.
    #[test]
    fn the_mask_is_256_square_and_starts_clear() {
        assert_eq!(MASK, 256);
        let g = Grid::new(0.0, 0.0, 180.0, 180.0);
        let mask = g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default());
        assert_eq!(mask.len(), 256 * 256 * 4);
        assert!(mask.iter().all(|b| *b == 0));
    }

    /// The quad's corners are at -0.5 and 0.5 (0x00AE7100, 0x00AE7104): a whole opaque brush covers the square and no more.
    #[test]
    fn the_quad_is_a_unit_square_about_its_place() {
        let full = [255; 64];
        assert_eq!(stamped(&full, 8, 8, (0.45, 0.45)), 255);
        assert_eq!(stamped(&full, 8, 8, (-0.45, -0.45)), 255);
        assert_eq!(stamped(&full, 8, 8, (0.55, 0.0)), 0);
        assert_eq!(stamped(&full, 8, 8, (0.0, -0.55)), 0);
    }

    /// v = y + 0.5: the brush's first rows lie along the quad's -y edge, its last along +y.
    #[test]
    fn the_brushs_first_row_is_the_quads_bottom_edge() {
        let top_rows: Vec<u8> = (0..64).map(|i| if i / 8 < 2 { 255 } else { 0 }).collect();
        assert_eq!(stamped(&top_rows, 8, 8, (0.0, -0.4)), 255);
        assert_eq!(stamped(&top_rows, 8, 8, (0.0, 0.4)), 0);
    }

    /// u = x + 0.5: the brush's first columns lie along the quad's -x edge, not mirrored.
    #[test]
    fn the_brushs_first_column_is_the_quads_left_edge() {
        let left_columns: Vec<u8> = (0..64).map(|i| if i % 8 < 2 { 255 } else { 0 }).collect();
        assert_eq!(stamped(&left_columns, 8, 8, (-0.4, 0.0)), 255);
        assert_eq!(stamped(&left_columns, 8, 8, (0.4, 0.0)), 0);
    }

    /// Texture (0.5, 0.5) is the quad's origin: the brush's middle lands on the stamp's place.
    #[test]
    fn the_brushs_middle_lands_on_the_place() {
        let middle: Vec<u8> = (0..64)
            .map(|i| {
                if (3..5).contains(&(i % 8)) && (3..5).contains(&(i / 8)) {
                    255
                } else {
                    0
                }
            })
            .collect();
        assert_eq!(stamped(&middle, 8, 8, (0.0, 0.0)), 255);
        assert_eq!(stamped(&middle, 8, 8, (0.3, 0.3)), 0);
        assert_eq!(stamped(&middle, 8, 8, (-0.3, -0.3)), 0);
    }

    /// The vertices are white (0xFFFFFFFF): a brush texel's alpha reaches the mask as it is.
    #[test]
    fn the_brushs_alpha_is_stamped_unscaled() {
        assert_eq!(stamped(&[77; 16], 4, 4, (0.0, 0.0)), 77);
        assert_eq!(stamped(&[200; 16], 4, 4, (0.2, -0.3)), 200);
    }

    /// No brush, no stamp: the mask stays clear whatever is explored.
    #[test]
    fn nothing_is_stamped_without_a_brush() {
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        g.mark_position(90.0, 90.0);
        assert!(
            g.mask(&[], 0, 0, &mut crate::random::Randoms::default())
                .iter()
                .all(|b| *b == 0)
        );
    }

    /// Each set cell is drawn once, overlapping stamps keeping the larger alpha: two half-alpha stamps that overlap stay half.
    #[test]
    fn overlapping_stamps_keep_the_larger_alpha() {
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        g.mark_position(90.0, 90.0);
        g.mark_position(96.0, 90.0);
        let mask = g.mask(&[128; 16], 4, 4, &mut crate::random::Randoms::default());
        assert!(mask.chunks(4).all(|p| p[3] == 0 || p[3] == 128));
        assert_eq!(mask[(128 * MASK + 130) * 4 + 3], 128);
    }

    /// The lit pixels of a mask, as (x, y).
    fn lit(mask: &[u8]) -> Vec<(f64, f64)> {
        (0..MASK * MASK)
            .filter(|i| mask[i * 4 + 3] != 0)
            .map(|i| ((i % MASK) as f64, (i / MASK) as f64))
            .collect()
    }

    /// 0x007C9CBF-0x007C9CC6: a cell is stamped only when IsCellExplored (0x007C9A00) says so; every lit pixel lies within the
    /// one explored cell's stamp.
    #[test]
    fn only_explored_cells_are_stamped() {
        // 360 m wide: 60 by 60 cells, the quad 64 pixels on a side. (180, 180) is the cell (30, 30), pixel (128, 128).
        let mut g = Grid::new(0.0, 0.0, 360.0, 360.0);
        assert!(g.mark_position(180.0, 180.0));
        let mask = g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default());
        let lit = lit(&mask);
        assert!(!lit.is_empty());
        let reach = 64.0 * std::f64::consts::SQRT_2 / 2.0 + 1.0;
        assert!(lit.iter().all(|(x, y)| (x - 128.0).hypot(y - 128.0) <= reach));
        // The unexplored cell (10, 10), pixel (42.7, 213.3), is not stamped.
        assert_eq!(mask[(213 * MASK + 43) * 4 + 3], 0);
    }

    /// 0x007C9C6D-0x007C9C78: the brush scale the operation holds (`ExploredAreaMap::RequestMaskRepaint` 0x007C9D70, stored
    /// at 0x007C9DB9: RADIUS over the width, doubled twice and widened) sizes every stamp: a quad of RADIUS / width * 2 * 2 *
    /// 1.25 clip units, half that of the mask's side.
    #[test]
    fn the_stamp_is_sized_by_the_brush_scale_of_the_width() {
        for width in [180.0_f32, 360.0] {
            let mut g = Grid::new(0.0, 0.0, width, width);
            assert!(g.mark_position(width / 2.0, width / 2.0));
            let side = f64::from(RADIUS) / f64::from(width)
                * BRUSH_DOUBLE
                * BRUSH_DOUBLE
                * BRUSH_SPREAD
                * (MASK as f64 / CLIP_SCALE);
            let area = lit(&g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default())).len() as f64;
            assert!(
                (area - side * side).abs() < side * side * 0.03,
                "{width}: {area} against {}",
                side * side
            );
        }
    }

    /// `ExploredAreaMap::RequestMaskRepaint` (0x007C9D70) takes the brush scale from the width alone (+8 less +0,
    /// 0x007C9D8E-0x007C9D91): rectangles 360 m wide give the same stamp whatever their height or place, one 180 m wide another.
    #[test]
    fn request_mask_repaint_0x007c9d70_the_scale_is_the_widths_alone() {
        // Each place below is the cell (30, k) whose corner is the rectangle's centre, clip (0, 0), so the turn is the same.
        let stamp = |left: f32, bottom: f32, right: f32, top: f32| {
            let mut g = Grid::new(left, bottom, right, top);
            assert!(g.mark_position((left + right) / 2.0, (bottom + top) / 2.0));
            assert_eq!(g.cell_to_clip((30, g.h as i64 / 2)), (0.0, 0.0));
            g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default())
        };
        let short = stamp(0.0, 0.0, 360.0, 180.0);
        assert!(short.chunks(4).any(|p| p[3] != 0));
        assert_eq!(stamp(0.0, 0.0, 360.0, 720.0), short);
        assert_eq!(stamp(-500.0, 40.0, -140.0, 400.0), short);
        // Half the width, twice the scale: a larger stamp at the same place.
        let narrow = {
            let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
            assert!(g.mark_position(90.0, 90.0));
            g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default())
        };
        let lit = |m: &[u8]| m.chunks(4).filter(|p| p[3] != 0).count();
        assert!(lit(&narrow) > 3 * lit(&short));
    }

    /// 0x007C9C9E-0x007C9D06: both indices run from 0 to below the grid's counts, so the first cell and the last are stamped.
    #[test]
    fn the_first_and_last_cells_are_stamped() {
        // 1800 m: 300 by 300 cells, the quad 12.8 pixels on a side. The cell (0, 0) is at pixel (0, 256), the cell (299, 299)
        // at (254.1, 0.9).
        let mut first = Grid::new(0.0, 0.0, 1800.0, 1800.0);
        assert!(first.mark_position(0.0, 0.0));
        let mut last = Grid::new(0.0, 0.0, 1800.0, 1800.0);
        assert!(last.mark_position(1794.0, 1794.0));
        assert!(last.is_set((299, 299)));
        let mut both = last.clone();
        assert!(both.mark_position(0.0, 0.0));
        let (low, high) = ((254 * MASK + 2) * 4 + 3, (MASK + 254) * 4 + 3);
        let (first, last, both) = (
            first.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default()),
            last.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default()),
            both.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default()),
        );
        assert_eq!((first[low], first[high]), (255, 0));
        assert_eq!((last[low], last[high]), (0, 255));
        assert_eq!((both[low], both[high]), (255, 255));
    }

    /// The MAX blend the stamps are drawn with: two stamps together are, pixel by pixel, the larger of each drawn alone,
    /// whichever cell is visited first.
    #[test]
    fn two_stamps_are_the_larger_of_each_alone() {
        let brush: Vec<u8> = (0..64).map(|i| (i * 4) as u8).collect();
        // 180 m wide: the cells (15, 15) and (16, 15) overlap by most of their 128 pixels.
        let one = |x: f32| {
            let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
            assert!(g.mark_position(x, 90.0));
            g.mask(&brush, 8, 8, &mut crate::random::Randoms::default())
        };
        let (a, b) = (one(90.0), one(96.0));
        let mut g = Grid::new(0.0, 0.0, 180.0, 180.0);
        assert!(g.mark_position(96.0, 90.0));
        assert!(g.mark_position(90.0, 90.0));
        let both = g.mask(&brush, 8, 8, &mut crate::random::Randoms::default());
        assert!(a.iter().zip(&b).any(|(x, y)| *x != 0 && *y != 0 && x != y));
        for i in 0..MASK * MASK {
            assert_eq!(both[i * 4 + 3], a[i * 4 + 3].max(b[i * 4 + 3]), "pixel {i}");
        }
    }

    /// `BeginMaskRender` (0x0072F110) with clear true, as the refresh passes (0x007C9C80): the target is cleared to colour
    /// (0, 0, 0, 0) (0x0072F168-0x0072F18E) before any stamp, so with nothing explored every byte of the mask is zero.
    #[test]
    fn begin_mask_render_0x0072f110_clears_the_mask_to_zero() {
        let g = Grid::new(0.0, 0.0, 180.0, 180.0);
        let mask = g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default());
        assert_eq!(mask.len(), MASK * MASK * 4);
        assert!(mask.iter().all(|b| *b == 0));
    }

    /// `BeginMaskRender` (0x0072F110) sets the viewport made by 0x0072F5D0, (0, 0, 256, 256) (0x0072F1A1): clip -1 to 1 spans
    /// the whole mask, so a stamp at clip (0, 0) is centred on pixel (128, 128) and one at clip (0.5, 0.5) on (192, 64).
    #[test]
    fn begin_mask_render_0x0072f110_the_viewport_spans_the_whole_mask() {
        // 360 m wide: the cell (30, 30) has its corner at (180, 180), clip (0, 0); the cell (45, 45) at (270, 270), clip (0.5, 0.5).
        let at = |x: f32| {
            let mut g = Grid::new(0.0, 0.0, 360.0, 360.0);
            assert!(g.mark_position(x, x));
            g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default())
        };
        let (middle, quarter) = (at(180.0), at(270.0));
        assert_eq!(middle[(128 * MASK + 128) * 4 + 3], 255);
        assert_eq!(quarter[(64 * MASK + 192) * 4 + 3], 255);
        assert_eq!(middle[(64 * MASK + 192) * 4 + 3], 0);
        assert_eq!(quarter[(128 * MASK + 128) * 4 + 3], 0);
    }

    /// `BeginMaskRender` (0x0072F110) with clear false, as 0x007C9840 passes to add one stamp, skips the clear (0x0072F166):
    /// what was drawn stays, so one more explored cell only raises the mask, never lowers a pixel.
    #[test]
    fn begin_mask_render_0x0072f110_without_clear_keeps_what_was_drawn() {
        let brush: Vec<u8> = (0..64).map(|i| (i * 4) as u8).collect();
        let mut g = Grid::new(0.0, 0.0, 360.0, 360.0);
        assert!(g.mark_position(180.0, 180.0));
        let before = g.mask(&brush, 8, 8, &mut crate::random::Randoms::default());
        assert!(g.mark_position(270.0, 270.0));
        let after = g.mask(&brush, 8, 8, &mut crate::random::Randoms::default());
        for i in 0..MASK * MASK {
            assert!(after[i * 4 + 3] >= before[i * 4 + 3], "pixel {i}");
        }
        assert!((0..MASK * MASK).any(|i| before[i * 4 + 3] != 0 && after[i * 4 + 3] == before[i * 4 + 3]));
        assert!((0..MASK * MASK).any(|i| after[i * 4 + 3] > before[i * 4 + 3]));
    }

    #[test]
    fn the_mask_is_clear_where_nothing_was_explored_and_filled_at_a_cell() {
        let mut g = forest();
        assert!(
            g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default())
                .iter()
                .all(|b| *b == 0)
        );
        g.mark_position(100.0, 100.0);
        let mask = g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default());
        assert!(mask.chunks(4).any(|p| p[3] == 255));
        assert!(mask.chunks(4).all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0));
        // The corner of the world, far from the one cell, stays clear.
        assert_eq!(mask[3], 0);
    }

    /// A world with one waypoint at `at` and a 60 by 30 m grid whose cell (5, 2), corner (30, 12), is explored.
    fn noted(at: Vec3) -> (crate::world::World, u32, Grid) {
        let mut w = crate::world::World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let note = w.add(crate::world::state::object::ObjectType::Waypoint, "n", "n", area, at);
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(30.0, 12.0));
        (w, note, g)
    }

    /// 0x007C9C1A: `SETZ` on `NoExploredCellNear`, so an object near an explored cell's corner is visible.
    #[test]
    fn an_object_near_an_explored_cell_is_visible() {
        // 34 m right of the corner, within SEEN.
        let (w, note, g) = noted(Vec3::new(64.0, 12.0, 0.0));
        assert_eq!(g.update_map_note_visible(&w, note), Some(true));
    }

    /// 0x007C9C1A: with no explored cell near, the flag written is false, not left as it was.
    #[test]
    fn an_object_with_no_explored_cell_near_is_not_visible() {
        // 34.5 m right of the corner, past SEEN.
        let (w, note, g) = noted(Vec3::new(64.5, 12.0, 0.0));
        assert_eq!(g.update_map_note_visible(&w, note), Some(false));
        // A grid with nothing explored has no cell near anything.
        let (w, note, _) = noted(Vec3::new(30.0, 12.0, 0.0));
        let empty = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert_eq!(empty.update_map_note_visible(&w, note), Some(false));
    }

    /// 0x007C9C0A: the place tested is the object's own (+0x120), as it is now.
    #[test]
    fn an_object_is_tested_where_it_stands() {
        let (mut w, note, g) = noted(Vec3::new(30.0, 12.0, 0.0));
        assert_eq!(g.update_map_note_visible(&w, note), Some(true));
        w.place_mut(note).unwrap().position = Vec3::new(30.0, 50.0, 0.0);
        assert_eq!(g.update_map_note_visible(&w, note), Some(false));
        w.place_mut(note).unwrap().position = Vec3::new(31.0, 13.0, 0.0);
        assert_eq!(g.update_map_note_visible(&w, note), Some(true));
    }

    /// 0x007C9A50 reads only x and y of the place 0x007C9C0A passes: the height plays no part.
    #[test]
    fn an_objects_height_does_not_hide_it() {
        let (w, note, g) = noted(Vec3::new(30.0, 12.0, 500.0));
        assert_eq!(g.update_map_note_visible(&w, note), Some(true));
    }

    /// 0x007C9C08: an id naming no object sets nothing.
    #[test]
    fn an_id_naming_no_object_gives_nothing() {
        let (w, _, g) = noted(Vec3::new(30.0, 12.0, 0.0));
        assert_eq!(
            g.update_map_note_visible(&w, crate::scripting::value::OBJECT_INVALID),
            None
        );
    }

    /// The world of [`noted`] with a second object, far (40 m above the explored corner, past SEEN): (world, near, far, grid).
    fn near_and_far() -> (crate::world::World, u32, u32, Grid) {
        let (mut w, near, g) = noted(Vec3::new(31.0, 13.0, 0.0));
        let area = w.place(near).unwrap().area;
        let far = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "f",
            "f",
            area,
            Vec3::new(30.0, 52.0, 0.0),
        );
        (w, near, far, g)
    }

    /// 0x007C9E57-0x007C9E94: each map note takes `UpdateMapNoteVisible`, near visible and far fogged.
    #[test]
    fn map_notes_take_the_explored_test() {
        let (w, near, far, g) = near_and_far();
        let v = g.update_map_note_visibility(&w, &[near, far], &[], &[], 0);
        assert_eq!(v.get(&near), Some(&true));
        assert_eq!(v.get(&far), Some(&false));
    }

    /// 0x007C9EC0-0x007C9ED5: each plot giver takes `UpdateMapNoteVisible` too, whatever the PlotAssist option.
    #[test]
    fn plot_givers_take_the_explored_test() {
        let (w, near, far, g) = near_and_far();
        let v = g.update_map_note_visibility(&w, &[], &[near, far], &[], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
        assert_eq!(v.get(&near), Some(&true));
        assert_eq!(v.get(&far), Some(&false));
    }

    /// 0x007C9EE8 `SETG` on 1, then 0x007C9F2C: at the option 1 or below a plot destination takes the test.
    #[test]
    fn plot_destinations_take_the_test_at_plot_assist_one_or_below() {
        let (w, near, far, g) = near_and_far();
        for level in [0, PLOT_ASSIST_DESTINATIONS_SHOWN] {
            let v = g.update_map_note_visibility(&w, &[], &[], &[near, far], level);
            assert_eq!(v.get(&near), Some(&true));
            assert_eq!(v.get(&far), Some(&false), "PlotAssist {level}");
        }
    }

    /// 0x007C9F21: above 1, every plot destination is set visible without the test, a far one too.
    #[test]
    fn plot_destinations_are_visible_above_plot_assist_one() {
        let (w, near, far, g) = near_and_far();
        let v = g.update_map_note_visibility(&w, &[], &[], &[near, far], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
        assert_eq!(v.get(&near), Some(&true));
        assert_eq!(v.get(&far), Some(&true));
        // Nothing explored at all: still visible.
        let empty = Grid::new(0.0, 0.0, 60.0, 30.0);
        let v = empty.update_map_note_visibility(&w, &[], &[], &[far], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
        assert_eq!(v.get(&far), Some(&true));
    }

    /// The flag is the object's (+0x25C), laid notes, givers, destinations in turn: the last list's verdict stands.
    #[test]
    fn an_object_on_several_lists_keeps_the_last_verdict() {
        let (w, _, far, g) = near_and_far();
        // A fogged note and giver that is a destination with PlotAssist above 1 ends visible.
        let v = g.update_map_note_visibility(&w, &[far], &[far], &[far], PLOT_ASSIST_DESTINATIONS_SHOWN + 1);
        assert_eq!(v.get(&far), Some(&true));
        // At PlotAssist 1 the destination's own test agrees with the others: fogged.
        let v = g.update_map_note_visibility(&w, &[far], &[far], &[far], PLOT_ASSIST_DESTINATIONS_SHOWN);
        assert_eq!(v.get(&far), Some(&false));
    }

    /// 0x007C9F1D and 0x007C9C08: an id naming no object gets no flag, on any list, at any PlotAssist.
    #[test]
    fn ids_naming_no_object_get_no_flag() {
        let (w, near, _, g) = near_and_far();
        let none = crate::scripting::value::OBJECT_INVALID;
        for level in [0, PLOT_ASSIST_DESTINATIONS_SHOWN + 1] {
            let v = g.update_map_note_visibility(&w, &[none], &[none], &[none, near], level);
            assert_eq!(v.get(&none), None);
            assert_eq!(v.len(), 1);
        }
    }

    /// `ExploredAreaMap::ExploredAreaMap` (0x007C9890) leaves the bits null (0x007C989D, 0x007C98A3), and `CCArea::Load`'s
    /// `Init` (0x007C9580) then gives the map W * H / 8 + 1 zero bytes: no cell of a new map is explored.
    #[test]
    fn a_new_explored_map_has_no_explored_cells() {
        // 60 by 30 m: 10 by 5 cells, 7 bytes.
        let g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert_eq!(g.bytes(), &[0; 7]);
        assert_eq!(g.count(), 0);
        assert!(!g.any());
        assert!((0..10).all(|x| (0..5).all(|y| !g.is_set((x, y)))));
        // No object shows near any place of it on the full map.
        assert!(g.no_explored_cell_near(30.0, 15.0));
    }

    /// `MapExploredGrid::Init` (0x007C9580): the width is (right - left) / CELL and the height (top - bottom) / CELL, each
    /// truncated by `_ftol2` (0x007C95AA-0x007C95C9), wherever the rectangle lies.
    #[test]
    fn map_explored_grid_init_0x007c9580_counts_whole_cells_truncated() {
        // 63 by 47 m: 10.5 and 7.83 cells.
        let g = Grid::new(0.0, 0.0, 63.0, 47.0);
        assert_eq!((g.w, g.h), (10, 7));
        let moved = Grid::new(-20.0, 5.0, 43.0, 52.0);
        assert_eq!((moved.w, moved.h), (10, 7));
        // Exactly 10 cells across stays 10.
        let whole = Grid::new(0.0, 0.0, 10.0 * CELL as f32, 3.0 * CELL as f32);
        assert_eq!((whole.w, whole.h), (10, 3));
    }

    /// When a side of the rectangle is a hair under a whole number of cells in double precision but not in single, the
    /// grid shall count the whole number: the side and its cells are floats on the game thread's x87.
    /// [`MapExploredGrid::Init` 0x007C9580: `FSUBRP` 0x007C95AA, `FDIV` 0x007C95B2 by the double 6.0 at 0xB1B7C0, at single
    /// precision]
    #[test]
    fn map_explored_grid_init_0x007c9580_counts_cells_in_single_precision() {
        // 0.1 to 6.1 m: 6.0 m and 1 cell as floats (6.1f32 - 0.1f32 rounds to 6.0), 5.99999998 m and 0 cells in doubles.
        let (left, right) = (0.1f32, 6.1f32);
        assert!(
            (f64::from(right) - f64::from(left)) / CELL < 1.0,
            "the doubles' count is 0"
        );
        let g = Grid::new(left, 0.0, right, 6.0);
        assert_eq!((g.w, g.h), (1, 1));
    }

    /// `MapExploredGrid::Init` (0x007C9580): the bits are W * H / 8 + 1 bytes (0x007C95CC-0x007C95D8), all zero (the memset at
    /// 0x007C9608): a grid of 64 cells still has a ninth byte.
    #[test]
    fn map_explored_grid_init_0x007c9580_gives_w_times_h_over_8_plus_one_zero_bytes() {
        // 10 by 7 cells: 70 / 8 + 1 = 9 bytes.
        assert_eq!(Grid::new(0.0, 0.0, 63.0, 47.0).bytes(), &[0; 9]);
        // 8 by 8 cells: 64 / 8 + 1 = 9 bytes, not 8.
        let g = Grid::new(0.0, 0.0, 48.0, 48.0);
        assert_eq!(g.bytes(), &[0; 9]);
        assert_eq!(g.count(), 0);
        // A save of 8 bytes is not the grid's size; one of 9 is.
        let mut kept = g.clone();
        assert!(!kept.load(&[0xFF; 8]));
        assert!(kept.load(&[0; 9]));
    }

    /// `MapExploredGrid::SetBits` (0x007C9620): bytes as many as the grid's own (+0x14, 0x007C9624) are copied over its bits
    /// (0x007C9633), so every cell is as the save has it.
    #[test]
    fn set_bits_0x007c9620_takes_bytes_of_the_grids_size() {
        // 60 by 30 m: 10 by 5 cells, 7 bytes.
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        let saved = [0x01, 0x02, 0, 0, 0, 0, 0x04];
        assert!(g.load(&saved));
        assert_eq!(g.bytes(), &saved);
        // Index 0 is (0, 0) and index 9 (byte 1, bit 1) is (9, 0); byte 6's bit 2, index 50, is past the last row but kept.
        assert!(g.is_set((0, 0)) && g.is_set((9, 0)));
        assert_eq!(g.count(), 3);
    }

    /// `MapExploredGrid::SetBits` (0x007C9620) is a memcpy (0x007C9633), not an OR: a cell set before the load and clear in
    /// the save is clear afterwards.
    #[test]
    fn set_bits_0x007c9620_replaces_what_was_set() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        // (6, 6) is the cell (1, 1).
        assert!(g.mark_position(6.0, 6.0));
        assert!(g.is_set((1, 1)));
        assert!(g.load(&[0x01, 0, 0, 0, 0, 0, 0]));
        assert!(!g.is_set((1, 1)));
        assert_eq!(g.bytes(), &[0x01, 0, 0, 0, 0, 0, 0]);
        assert!(g.load(&[0; 7]));
        assert!(!g.any());
    }

    /// `MapExploredGrid::SetBits` (0x007C9620): bytes of any other count, fewer, more or none, leave the grid as it was (the
    /// JNZ at 0x007C9627 past the copy).
    #[test]
    fn set_bits_0x007c9620_another_size_changes_nothing() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(6.0, 6.0));
        let before = g.bytes().to_vec();
        for wrong in [&[][..], &[0xFF; 6][..], &[0xFF; 8][..]] {
            assert!(!g.load(wrong));
            assert_eq!(g.bytes(), &before[..], "{} bytes", wrong.len());
        }
    }

    /// `MapExploredGrid::OrBits` (0x007C9640): bytes as many as the grid's own (+0x14, 0x007C9648) are OR-ed in byte by byte at
    /// the same index (0x007C9660-0x007C9670): a cell explored in either is explored after.
    #[test]
    fn or_bits_0x007c9640_ors_bytes_of_the_grids_size() {
        // 60 by 30 m: 10 by 5 cells, 7 bytes.
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.load(&[0x01, 0, 0x10, 0, 0, 0, 0]));
        assert!(g.merge(&[0x02, 0x08, 0x10, 0, 0, 0, 0x01]));
        assert_eq!(g.bytes(), &[0x03, 0x08, 0x10, 0, 0, 0, 0x01]);
        // (0, 0) from the grid, (1, 0) and (1, 1) (index 11, byte 1 bit 3) from the bytes.
        assert!(g.is_set((0, 0)) && g.is_set((1, 0)) && g.is_set((1, 1)));
    }

    /// `MapExploredGrid::OrBits` (0x007C9640) ORs (0x007C9669), never clears: a cell set in the grid and clear in the bytes
    /// stays set, so OR-ing all zeros changes nothing.
    #[test]
    fn or_bits_0x007c9640_keeps_what_was_set() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        // (6, 6) is the cell (1, 1).
        assert!(g.mark_position(6.0, 6.0));
        let before = g.bytes().to_vec();
        assert!(g.merge(&[0; 7]));
        assert_eq!(g.bytes(), &before[..]);
        assert!(g.is_set((1, 1)));
    }

    /// `MapExploredGrid::OrBits` (0x007C9640): bytes of any other count, fewer, more or none, leave the grid as it was (the JNZ
    /// at 0x007C964B).
    #[test]
    fn or_bits_0x007c9640_another_size_changes_nothing() {
        let mut g = Grid::new(0.0, 0.0, 60.0, 30.0);
        assert!(g.mark_position(6.0, 6.0));
        let before = g.bytes().to_vec();
        for wrong in [&[][..], &[0xFF; 6][..], &[0xFF; 8][..]] {
            assert!(!g.merge(wrong));
            assert_eq!(g.bytes(), &before[..], "{} bytes", wrong.len());
        }
    }

    /// `MapExploredGrid::Init` (0x007C9580) sets the last cell marked to (-1, -1) (0x007C9594, 0x007C959B), no cell of the
    /// grid: the first place marked always sets its cell, even the cell (0, 0).
    #[test]
    fn map_explored_grid_init_0x007c9580_has_no_last_cell_marked() {
        let mut g = Grid::new(100.0, 200.0, 160.0, 230.0);
        assert!(g.mark_position(101.0, 201.0));
        assert!(g.is_set((0, 0)));
        assert_eq!(g.count(), 1);
        // Marking it again is the last cell: no change.
        assert!(!g.mark_position(101.0, 201.0));
    }

    /// `MapExploredGrid::Init` (0x007C9580) is called with (left, top, right, bottom) (`CCArea::Load` 0x0068BB48) and keeps
    /// left at +0, bottom at +4, right at +8 and top at +0xC (0x007C9587-0x007C95A5): the minimum is (left, bottom), so the
    /// cell (0, 0) has its corner at (left, bottom), clip (-1, -1), and the cell (W, H) at (right, top).
    #[test]
    fn map_explored_grid_init_0x007c9580_measures_from_left_and_bottom() {
        let g = Grid::new(100.0, 200.0, 160.0, 230.0);
        assert_eq!((g.w, g.h), (10, 5));
        assert_eq!(g.cell_to_world((0, 0)), (100.0, 200.0));
        assert_eq!(g.cell_to_clip((0, 0)), (-1.0, -1.0));
        assert_eq!(g.cell_to_world((10, 5)), (160.0, 230.0));
        assert_eq!(g.cell_to_clip((10, 5)), (1.0, 1.0));
    }

    /// The render and refresh operations 0x007C9890 registers with the graphics device (slot +0xE8, 0x007C991F and 0x007C9933)
    /// stamp each set cell: a new map has none, so its mask is the cleared 256 by 256, whatever the brush.
    #[test]
    fn a_new_explored_maps_mask_is_clear() {
        let g = Grid::new(0.0, 0.0, 180.0, 180.0);
        let mask = g.mask(&[255; 16], 4, 4, &mut crate::random::Randoms::default());
        assert_eq!(mask.len(), MASK * MASK * 4);
        assert!(mask.iter().all(|b| *b == 0));
    }
}
