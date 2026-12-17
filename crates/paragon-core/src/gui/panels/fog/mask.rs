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
const BRUSH_DOUBLE: f32 = 2.0;
/// The double 1.25 at 0x00AFEBD0 `ExploredAreaMap::RequestMaskRepaint` (0x007C9D70) widens the brush scale by
/// (0x007C9DAB).
const BRUSH_SPREAD: f32 = 1.25;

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
        // (`BRUSH_DOUBLE`, `BRUSH_SPREAD`), each step a float's at the game thread's single precision (0x007C9D70), 180
        // / width for the 36 m radius. A clip unit is half the mask's side.
        let scale = RADIUS / self.world_width() * BRUSH_DOUBLE * BRUSH_DOUBLE * BRUSH_SPREAD;
        let clip_unit = MASK as f64 / CLIP_SCALE;
        let inv_clip_unit = 1.0 / clip_unit;
        let side = f64::from(scale) * clip_unit;
        let reach = (side * std::f64::consts::SQRT_2 / 2.0).ceil() as i64 + 1;
        let mut alpha_buf = [0u8; MASK * MASK];
        let mut opaque_count = 0usize;
        let bw_f = brush_w as f64;
        let bh_f = brush_h as f64;
        let bw_max = brush_w.saturating_sub(1);
        let bh_max = brush_h.saturating_sub(1);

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
                if !pictured || opaque_count == MASK * MASK {
                    continue;
                }
                let inv_det = 1.0 / (m00 * m11 - m01 * m10);
                let (cx, cy) = (
                    (clip_x + 1.0) * (MASK as f64 * 0.5),
                    (1.0 - clip_y) * (MASK as f64 * 0.5),
                );
                let (px, py) = (cx.round() as i64, cy.round() as i64);
                let y_min = (py - reach).max(0) as usize;
                let y_max = (py + reach + 1).min(MASK as i64).max(0) as usize;
                let x_min = (px - reach).max(0) as usize;
                let x_max = (px + reach + 1).min(MASK as i64).max(0) as usize;
                if x_min >= x_max || y_min >= y_max {
                    continue;
                }
                let du_dx = m11 * inv_det * inv_clip_unit;
                let dv_dx = -m10 * inv_det * inv_clip_unit;
                let du_dy = -m01 * inv_det;
                let dv_dy = m00 * inv_det;
                let dx0 = (x_min as f64 - cx) * inv_clip_unit;
                let bx_x0 = m11 * dx0 * inv_det + QUAD_HALF;
                let by_x0 = -m10 * dx0 * inv_det + QUAD_HALF;

                for y in y_min..y_max {
                    let dy = (cy - y as f64) * inv_clip_unit;
                    let mut bx = bx_x0 + du_dy * dy;
                    let mut by = by_x0 + dv_dy * dy;
                    let row = &mut alpha_buf[y * MASK..y * MASK + MASK];
                    for pixel in &mut row[x_min..x_max] {
                        if *pixel != 255 && (0.0..1.0).contains(&bx) && (0.0..1.0).contains(&by) {
                            let fx = bx * bw_f - 0.5;
                            let fy = by * bh_f - 0.5;
                            let x0_f = fx.floor();
                            let y0_f = fy.floor();
                            let tx = fx - x0_f;
                            let ty = fy - y0_f;
                            let ix0 = (x0_f as i64).clamp(0, bw_max as i64) as usize;
                            let ix1 = (x0_f as i64 + 1).clamp(0, bw_max as i64) as usize;
                            let iy0 = (y0_f as i64).clamp(0, bh_max as i64) as usize * brush_w;
                            let iy1 = (y0_f as i64 + 1).clamp(0, bh_max as i64) as usize * brush_w;
                            let top = f64::from(brush[iy0 + ix0]) * (1.0 - tx) + f64::from(brush[iy0 + ix1]) * tx;
                            let bottom = f64::from(brush[iy1 + ix0]) * (1.0 - tx) + f64::from(brush[iy1 + ix1]) * tx;
                            let alpha = (top * (1.0 - ty) + bottom * ty).round() as u8;
                            if alpha > *pixel {
                                *pixel = alpha;
                                if alpha == 255 {
                                    opaque_count += 1;
                                }
                            }
                        }
                        bx += du_dx;
                        by += dv_dx;
                    }
                }
            }
        }
        for (dst, &a) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(alpha_buf.iter()) {
            dst[3] = a;
        }
        rgba
    }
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
    if pw == 0 || ph == 0 || cw == 0 || ch == 0 || picture.len() < pw * ph * 4 || mask.len() < MASK * MASK * 4 {
        return out;
    }
    let scale_x = MASK as f64 / cw as f64;
    let scale_y = MASK as f64 / ch as f64;
    let mask_max = (MASK - 1) as i64;
    let x_lut: Vec<(usize, usize, usize, f64)> = (0..cw)
        .map(|x| {
            let fx = (x as f64 + 0.5) * scale_x - 0.5;
            let x0_f = fx.floor();
            let tx = fx - x0_f;
            let mx0 = (x0_f as i64).clamp(0, mask_max) as usize * 4 + 3;
            let mx1 = (x0_f as i64 + 1).clamp(0, mask_max) as usize * 4 + 3;
            (x.min(pw - 1) * 4, mx0, mx1, tx)
        })
        .collect();
    for y in 0..ch {
        let fy = (y as f64 + 0.5) * scale_y - 0.5;
        let y0_f = fy.floor();
        let ty = fy - y0_f;
        let my0 = (y0_f as i64).clamp(0, mask_max) as usize * MASK * 4;
        let my1 = (y0_f as i64 + 1).clamp(0, mask_max) as usize * MASK * 4;
        let mask_row0 = &mask[my0..my0 + MASK * 4];
        let mask_row1 = &mask[my1..my1 + MASK * 4];
        let src_row = &picture[y.min(ph - 1) * pw * 4..];
        let dst_row = &mut out[y * cw * 4..(y + 1) * cw * 4];
        let one_minus_ty = 1.0 - ty;
        for (dst_px, &(src_off, mx0, mx1, tx)) in dst_row.as_chunks_mut::<4>().0.iter_mut().zip(x_lut.iter()) {
            dst_px[..3].copy_from_slice(&src_row[src_off..src_off + 3]);
            let one_minus_tx = 1.0 - tx;
            let top = f64::from(mask_row0[mx0]) * one_minus_tx + f64::from(mask_row0[mx1]) * tx;
            let bottom = f64::from(mask_row1[mx0]) * one_minus_tx + f64::from(mask_row1[mx1]) * tx;
            let mask_alpha = top * one_minus_ty + bottom * ty;
            let a = f64::from(src_row[src_off + 3]) * mask_alpha / 255.0;
            dst_px[3] = a.round() as u8;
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
