//! Rasterize the brush stamps and composite their mask with the map picture.

use super::{CLIP_SCALE, Grid, RADIUS};
use crate::math::Quat;
use crate::random::Randoms;

/// The mask's side in pixels (`GUIMap`'s builder, 0x0072F5D0).
const MASK: usize = 256;
/// The brush quad's half side in its own units (`GUI::GUIMap::CreateMaskResources` 0x0072F5D0: the floats -0.5 at
/// 0x00AE7100 and 0.5 at 0x00AE7104, from 0x0072F7B4). Its four vertices, a strip, are (x, y) = (-1/2, -1/2), (1/2,
/// -1/2), (-1/2, 1/2), (1/2, 1/2) with z 0, white, and texture (u, v) = (x + 1/2, y + 1/2): the brush's first row (v =
/// 0) along the quad's -y edge, its first column along -x.
const QUAD_HALF: f64 = 0.5;
/// The double 2.0 at 0x00AE7108 `ExploredAreaMap::RequestMaskRepaint` (0x007C9D70) doubles the brush scale by, twice
/// (loaded at 0x007C9DA1).
const BRUSH_DOUBLE: f64 = 2.0;
/// The double 1.25 at 0x00AFEBD0 `ExploredAreaMap::RequestMaskRepaint` (0x007C9D70) widens the brush scale by
/// (0x007C9DAB).
const BRUSH_SPREAD: f64 = 1.25;

impl Grid {
    /// The mask the movie is given (`GUIMap::Begin` 0x0072F110 to `End`, the stamps by 0x007C9C60): 256 by 256 RGBA
    /// cleared to zero, each set cell's brush added with the larger alpha, black. A brush is `width * height` alpha
    /// bytes, row by row from the top of its picture, which the quad lays at its -y edge (`QUAD_HALF`: v grows with y).
    /// The quad is `180 / (width of the rectangle)` clip units on a side (90 m) for both axes (the scale of
    /// 0x007C9D70), turned counter-clockwise by `rand() % 360` degrees (`stamp_turn`) after `srand` of the bits of `x *
    /// 10 + y` of its place in clip units (0x0072F040), centred on the cell's lower left corner (0x007C9700), north up.
    ///
    /// The cells are stamped in the refresh's order (`MinimapRefreshOperation::Execute` 0x007C9C60): column by column,
    /// x outer and y inner. Each stamp reseeds and draws the CRT stream of `random`, the world's (`stamp_angle`), which
    /// is left as the last stamp leaves it; a brush with no picture is still stamped, its quad drawing nothing. The exe
    /// runs the refresh in `IGraphicsInternal::EndFrame` (0x00528BB0, from `RenderFrame` 0x0052A600 on the main thread,
    /// after `UpdateGUI`), once a repaint is asked (`ExploredAreaMap::RequestMaskRepaint` 0x007C9D70: the map shown,
    /// its area made current, the device restored); the host paints as the map is up and its cells change.
    pub fn mask(&self, brush: &[u8], brush_w: usize, brush_h: usize, random: &mut Randoms) -> Vec<u8> {
        let mut rgba = vec![0u8; MASK * MASK * 4];
        if self.w == 0 || self.h == 0 {
            return rgba;
        }
        let pictured = brush.len() >= brush_w * brush_h && brush_w != 0 && brush_h != 0;
        // The brush scale, a float (`GUIMap+0xC4`): the radius over the rectangle's width, doubled twice and widened
        // (`BRUSH_DOUBLE`, `BRUSH_SPREAD`), 180 / width for the 36 m radius. A clip unit is half the mask's side.
        let scale = (f64::from(RADIUS) / self.world_width() * BRUSH_DOUBLE * BRUSH_DOUBLE * BRUSH_SPREAD) as f32;
        let clip_unit = MASK as f64 / CLIP_SCALE;
        let side = f64::from(scale) * clip_unit;
        let reach = (side * std::f64::consts::SQRT_2 / 2.0).ceil() as i64 + 1;
        let sample = |u: f64, v: f64| {
            // Bilinear, clamped at the edge, with the texel centres half a texel in.
            sample_bilinear(
                brush_w,
                brush_h,
                u * brush_w as f64 - 0.5,
                v * brush_h as f64 - 0.5,
                |x, y| f64::from(brush[y * brush_w + x]),
            )
        };
        // x over the width (+0x18) outer, 0x007C9C9E..0x007C9D06; y over the height (+0x1C) inner,
        // 0x007C9CAC..0x007C9CF3; the stamp at 0x007C9CE1.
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
                        // The pixel's offset from the centre in clip units (y up), taken back through the stamp's
                        // matrix into the quad's own units, then its texture coordinate: u = x + 1/2, v = y + 1/2
                        // (`QUAD_HALF`), so the brush's first row is the quad's -y edge. A pixel is sampled at its
                        // whole coordinates, as the Direct3D 9 draw of 0x0072F0F7 rasterises (the viewport's 0 to 256
                        // maps clip -1 to 1).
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

/// Clamped bilinear sample of a `w` by `h` grid at pixel coordinates `(fx, fy)`.
fn sample_bilinear(w: usize, h: usize, fx: f64, fy: f64, at: impl Fn(usize, usize) -> f64) -> f64 {
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let clamped = |x: f64, y: f64| {
        at(
            (x as i64).clamp(0, w as i64 - 1) as usize,
            (y as i64).clamp(0, h as i64 - 1) as usize,
        )
    };
    let top = clamped(x0, y0) * (1.0 - tx) + clamped(x0 + 1.0, y0) * tx;
    let bottom = clamped(x0, y0 + 1.0) * (1.0 - tx) + clamped(x0 + 1.0, y0 + 1.0) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The map's picture shown through the mask: the `cw` by `ch` top left corner of a `pw` by `ph` RGBA picture (the part
/// of its texture the map fills), each pixel's alpha times the mask's (256 by 256 RGBA, bilinear) there.
///
/// The movie composites the picture with the mask by the blend modes `alpha` and `erase` of three clips in layers,
/// which Ruffle does not carry out as the game's Scaleform does (the picture shows whole whatever the mask holds): the
/// host makes the result the game's picture shows (the explored ground, soft edged, the paper elsewhere) and gives it
/// as the one mask clip.
pub fn compose(mask: &[u8], picture: &[u8], pw: usize, ph: usize, cw: usize, ch: usize) -> Vec<u8> {
    let mut out = vec![0u8; cw * ch * 4];
    if pw == 0 || ph == 0 || picture.len() < pw * ph * 4 || mask.len() < MASK * MASK * 4 {
        return out;
    }
    let alpha = |x: f64, y: f64| {
        sample_bilinear(
            MASK,
            MASK,
            x * MASK as f64 / cw as f64 - 0.5,
            y * MASK as f64 / ch as f64 - 0.5,
            |mx, my| f64::from(mask[(my * MASK + mx) * 4 + 3]),
        )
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

/// The divisor of the stamp's draw, a whole turn in degrees (`MOV ECX, 0x168` at 0x0072F09F, before the `IDIV`).
const STAMP_TURN_DEGREES: u32 = 360;

/// The angle of a stamp in whole degrees (0x0072F040): the process's CRT stream reseeded with the raw bits of the float
/// `x * 10 + y` (`srand` at 0x0072F08B, [`Randoms::crt_srand`]), then `rand() % 360` (`rand` at 0x0072F099): the stream
/// is left after that one draw, where the next caller of `rand` takes it up.
fn stamp_angle(x: f32, y: f32, random: &mut Randoms) -> u32 {
    let seed = ((f64::from(x) * 10.0 + f64::from(y)) as f32).to_bits(); // 0x0072F077..0x0072F086
    random.crt_srand(seed); // 0x0072F08B
    random.crt_rand() % STAMP_TURN_DEGREES // 0x0072F099, 0x0072F0A4
}

/// The turn of a stamp (`GUI::GUIMap::StampBrush` 0x0072F040): `Quaternion::FromYawPitchRoll` (0x004EE200) of the
/// `stamp_angle` as the yaw in degrees (the remainder loaded as an int and stored as a float, 0x0072F0AB), pitch and
/// roll zero: counter-clockwise about +z in clip space, y up. `FromQuaternionTranslationScale` (0x004D3E30) puts it in
/// the brush quad's matrix as rotation times scale, the scale (s, s, 0) from `GUIMap+0xC4`, then the place as the
/// translation.
fn stamp_turn(x: f32, y: f32, random: &mut Randoms) -> Quat {
    Quat::from_yaw_pitch_roll(stamp_angle(x, y, random) as f32, 0.0, 0.0)
}

/// The double 2.0 at 0x00AE7108 `Math::Matrix4x4f::FromQuaternionTranslationScale` (0x004D3E30) doubles the
/// quaternion's products by (loaded at 0x004D3EA8).
const MATRIX_TWO: f64 = 2.0;

/// `GUI::GUIMap::StampBrush` (0x0072F040): the matrix the brush quad is drawn with into the mask, of a place in clip
/// units and the brush scale (the float at `GUIMap+0xC4`, read twice at 0x0072F05A and 0x0072F067 as the scale (s, s,
/// 0)). The turn is `stamp_turn` of the place, and `Math::Matrix4x4f::FromQuaternionTranslationScale` (0x004D3E30,
/// called at 0x0072F0D4) makes the matrix of it, the place and the scale: here its rows of x and y, each the turn's two
/// columns times the scale and then the place. The squares are rounded to floats (the stores at 0x004D3E60 to
/// 0x004D3E83), the doubled products are not, and each element is rounded to a float as it is stored.
///
/// Left out: the matrix's z row and column, which the scale's zero (0x0072F071) clears and a flat mask has no use for,
/// and the place's z. The draw itself (slot +0x8 of the brush material `GUIMap+0xD8`, called at 0x0072F0F7 with the
/// quad +0xD4 and the render context +0xE4 that holds the matrix at +0x80) is [`Grid::mask`]'s raster, and the test of
/// the flag at `GUIMap+0xC0` (0x0072F04C, nothing drawn outside `BeginMaskRender` to `EndMaskRender`) has no case here:
/// `Grid::mask` is that whole span.
fn stamp_brush(pos: [f32; 2], scale: f32, random: &mut Randoms) -> [[f32; 3]; 2] {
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
#[path = "mask_tests.rs"]
mod tests;
