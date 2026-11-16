//! The scene's light manager, as far as the direction of its shadows goes (`Renderer::LightManagerDefault`, vtable
//! 0x00AE7BF0; dev readings render-05 and render-30, and the exe read again for the focus object).
//!
//! The shadow maps take their way from the manager's +0xC0 each frame (`GetShadowDirection` 0x00462290). The
//! manager's `PrepareFrame` (slot 1, 0x00462360) sets it:
//! - a terrain layout (kind 1): the layout's own sun direction (EnvAreaSunlightDirection);
//! - a room layout (kind 2): the scene's *focus object* (`ISceneInstance::SetFocusObject` 0x00537F70, which
//!   `CCArea::SetFocusObject` gives the room of the controlled creature, from `CCCreature::SetLocation` and
//!   `CCObject::UpdateControlledRoom` 0x00697961, and the cutscene mode, `GameModeCutscene::Update`): that room's
//!   EnvRoomDynShadowEnabled (the byte at its +0x6C) and vector (DynamicShadowVectorGame, 3107, at its +0x40). A room
//!   without the flag leaves the last direction as it was. A vector whose w is 1 is a *point* (a lamp): the way is from
//!   it to the player's position (`ISceneInstance::SetPlayerPosition` 0x005387B0, set from the controlled creature's
//!   position by `CCCreature::OnPositionChanged` 0x006B6040); any other w gives the vector over its w;
//! - no layout: the last direction, which starts straight down (0, 0, -1).

use crate::math::Vec3;
/// A four-lane vector as the engine keeps it (x, y, z, w).
pub type Vec4 = [f32; 4];

/// A room's dynamic shadow: EnvRoomDynShadowEnabled (3055, the room's byte +0x6C) and DynamicShadowVectorGame (3107, its
/// vec4 +0x40).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynShadow {
    pub enabled: bool,
    pub vector: Vec4,
}

/// The kind of layout the scene has (`layout +0x7C`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SceneLayout {
    /// None (the scene has no layout, or one of another kind): the direction is left as it was.
    None,
    /// Kind 1, a terrain level: its sun direction (layout +0xE0).
    Terrain { sun_direction: Vec4 },
    /// Kind 2, a room level: the focus room's dynamic shadow, if the scene has a focus room.
    Rooms { focus: Option<DynShadow> },
}

/// `Math::Vector4f::NormalizeW` (0x004D4650): the vector over its w, unless w is 0 (the constant the compare reads, at
/// 0x00B190A4, is 0 in the database). 0x004D4668 compares -|w| with it and 0x004D4673 takes w when below or unordered, so
/// only a w of ±0 is replaced by 1 (0x004D4675 `FLD1`); any other, a NaN too, is divided by. All four lanes are multiplied
/// by the float reciprocal (0x004D468B `FDIVRP`, stored as a float at 0x004D468D, then `MULPS` at 0x004D46AA), not divided.
pub fn normalize_w(v: Vec4) -> Vec4 {
    let w = if v[3] != 0.0 { v[3] } else { 1.0 };
    let f = 1.0 / w;
    [v[0] * f, v[1] * f, v[2] * f, v[3] * f]
}

/// `Math::Vector4f::SubHomogeneous` (0x004D4750): both made w = 1 (`NormalizeW`) and subtracted, the result's w the
/// larger of the two. The `FCOM` at 0x004D47AA sets b's w against a's and the `JP` at 0x004D47B3 keeps b's unless it is
/// below a's (0x004D47B7 loads a's), so on a tie (+0 and -0) or a NaN on either side the w is b's.
pub fn sub_homogeneous(a: Vec4, b: Vec4) -> Vec4 {
    let (a, b) = (normalize_w(a), normalize_w(b));
    let w = if b[3] < a[3] { a[3] } else { b[3] };
    [a[0] - b[0], a[1] - b[1], a[2] - b[2], w]
}

/// `Vector4::NormalizedXYZ` (0x00462060): made w = 1, then, if its four-lane dot is above 1e-6 (0x00AE7BD4), x, y and z
/// over the root of that dot with w kept, else (1, 0, 0, 0). The dot counts w, so a vector comes out unit only if its
/// w is 0.
pub fn normalized_xyz(v: Vec4) -> Vec4 {
    let v = normalize_w(v);
    let dot = v.iter().map(|c| c * c).sum::<f32>();
    if dot <= 1e-6 {
        return [1.0, 0.0, 0.0, 0.0];
    }
    let f = 1.0 / dot.sqrt();
    [v[0] * f, v[1] * f, v[2] * f, v[3]]
}

/// How far apart on an axis, strictly, a mesh's centre and the lamp must be for the low-detail sun to point from one to the
/// other: the float at 0x00AE7110, compared at 0x00464809, 0x0046482C and 0x0046484D.
pub const LOW_DETAIL_SUN_APART: f32 = 0.001;

/// The low-detail sun of a figure's mesh (`ChooseForMoving` 0x00464560, 0x0046471D to 0x004648BD): at graphics detail 0
/// (`g_graphicsDetailLevel` 0x00BF22C8, 0x0046471D), where the figures' static list has more than one lamp (0x00464743)
/// and the figure sun colour (manager +0x110) is exactly black (0x00464758, 0x00464766, 0x00464774), the mesh is lit as by a
/// sun that is the list's second lamp: its colour (not scaled by the sun's share) and a direction from the
/// lamp to the mesh's bounding-sphere `centre`, the normalised difference (`Vector3::Normalized` 0x00451A30) where any
/// component differs by more than [`LOW_DETAIL_SUN_APART`], else (0, 1, 0). `lamps` are the static list's lamps as
/// (position, colour), a lamp's colour being `ObjectNodeLight::Color` (0x0053CD90), in the order the list has at
/// 0x0046477A: the one `LightList::ChooseFor` (0x00463E40) sorted it into for this mesh at 0x004646A8
/// ([`crate::rendering::light_group::light_before_order`]), so the second lamp is the mesh's second by `LightBefore`, the one
/// after the lamp the group holds at this detail, whether or not it scores. `None` when the sun is not overridden. The
/// pair is what `LightState::SetSun` (0x0046BB80) is given, each with a w of 1 (0x004648AA, Color's own).
///
/// Left: the once-a-frame gate (0x004645B0, the state's +0x218 against the manager's +0xD8) is the app's system running
/// once a frame over each mesh; the ambient group (0x004646D7) and the stamp it reads (+0x210, 0x004648CD) are for a
/// caller that passes the flag, and the only one (`ChooseLightsOf` 0x00465587) passes 0; the sun is not kept in a state
/// (0x004648C4) but worked again each frame from the same inputs. The exe's list keeps its order from one mesh's sort to
/// the next, so lamps that tie under `LightBefore` stand as the last mesh's sort left them; here they stand in the
/// level's order.
pub fn low_detail_sun(
    detail_level: i32,
    sun_colour: [f32; 3],
    lamps: &[(Vec3, [f32; 3])],
    centre: Vec3,
) -> Option<(Vec3, [f32; 3])> {
    if detail_level != 0 || lamps.len() <= 1 || sun_colour != [0.0; 3] {
        return None;
    }
    let (Vec3 { x: lx, y: ly, z: lz }, colour) = lamps[1];
    let Vec3 { x: cx, y: cy, z: cz } = centre;
    let (x, y, z) = (cx - lx, cy - ly, cz - lz);
    let direction = if [x, y, z].iter().any(|c| c.abs() > LOW_DETAIL_SUN_APART) {
        // CALL 0x00451A30 at 0x00464888. Its (1, 0, 0) is not reached: a component is above the epsilon.
        Vec3::new(x, y, z).normalized()
    } else {
        Vec3::Y
    };
    Some((direction, colour))
}

/// The manager's shadow-casting direction (+0xC0) and what feeds it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShadowDirection {
    direction: Vec4,
    /// The scene's player position (+0x70, `SetPlayerPosition` 0x005387B0 and `GetPlayerPosition` 0x005387D0); the zero
    /// vector from the scene's constructor (0x00539FE0).
    player: Vec4,
}

impl Default for ShadowDirection {
    /// Straight down (0x00464CF8..0x00464D14: (0, 0, -1, 0)), and the player at the zero vector.
    fn default() -> Self {
        Self {
            direction: [0.0, 0.0, -1.0, 0.0],
            player: [0.0; 4],
        }
    }
}

impl ShadowDirection {
    /// `ISceneInstance::SetPlayerPosition` (0x005387B0), which `CCCreature::OnPositionChanged` calls for the controlled
    /// creature alone, with its position.
    pub fn set_player_position(&mut self, position: Vec4) {
        self.player = position;
    }

    /// `ISceneInstance::GetPlayerPosition` (0x005387D0).
    pub fn player_position(&self) -> Vec4 {
        self.player
    }

    /// `LightManagerDefault::PrepareFrame` (0x00462360)'s direction: what it writes at +0xC0 for this layout.
    pub fn prepare_frame(&mut self, layout: SceneLayout) {
        match layout {
            SceneLayout::None => {}
            SceneLayout::Terrain { sun_direction } => self.direction = sun_direction,
            SceneLayout::Rooms { focus } => {
                let Some(DynShadow { enabled: true, vector }) = focus else {
                    return;
                };
                self.direction = if vector[3] == 1.0 {
                    // A point: the way from it to the player, NormalizedXYZ of (player - point), then the
                    // NormalizedW of the store (0x00452EF0).
                    let player = [self.player[0], self.player[1], self.player[2], 1.0];
                    normalize_w(normalized_xyz(sub_homogeneous(player, vector)))
                } else {
                    normalize_w(vector)
                };
            }
        }
    }

    /// `LightManagerDefault::GetShadowDirection` (0x00462290): the stored way with w 1.
    pub fn get_shadow_direction(&self) -> Vec4 {
        [self.direction[0], self.direction[1], self.direction[2], 1.0]
    }

    /// `LightManagerDefault::GetSun` (0x004625D0), which `BeginUpdate` (0x00462800) runs each frame into the manager's
    /// sun (+0xF0 the way, +0x100 the level meshes' colour, +0x110 the figures', +0x120 the occludable byte):
    /// - a terrain layout (kind 1, 0x004625E4): its own sun as stored, the way with w 1 (`FLD1` at 0x004625F3);
    /// - a room layout (kind 2, 0x00462670): the manager's shadow way (+0xC0..+0xC8) with w 1, both colours
    ///   [`ORIGIN`] and not occludable;
    /// - no layout, or one of another kind (0x004626E3): the way [`UNIT_W`], both colours [`ORIGIN`], not occludable,
    ///   and false returned where the other two return true.
    pub fn get_sun(&self, layout: &SunLayout) -> (bool, Sun) {
        match *layout {
            SunLayout::Terrain(LayoutSun {
                direction: [x, y, z],
                level_colour,
                figure_colour,
                occludable,
            }) => (
                true,
                Sun {
                    direction: [x, y, z, 1.0],
                    level_colour,
                    figure_colour,
                    occludable,
                },
            ),
            SunLayout::Rooms => (
                true,
                Sun {
                    direction: self.get_shadow_direction(),
                    level_colour: ORIGIN,
                    figure_colour: ORIGIN,
                    occludable: false,
                },
            ),
            SunLayout::None => (
                false,
                Sun {
                    direction: UNIT_W,
                    level_colour: ORIGIN,
                    figure_colour: ORIGIN,
                    occludable: false,
                },
            ),
        }
    }
}

/// `Math::Vector4f::GetOrigin` (0x00456320): the point at the origin, (0, 0, 0, 1).
pub const ORIGIN: Vec4 = [0.0, 0.0, 0.0, 1.0];

/// `Math::Vector4f::UnitW` (its static at 0x00C1EEF0, filled at 0x004626EC..0x00462709): (0, 0, 0, 1).
pub const UNIT_W: Vec4 = [0.0, 0.0, 0.0, 1.0];

/// What a terrain layout (kind 1) holds of its sun, as `IAreaLayout::Load` (0x005D1290) leaves it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutSun {
    /// EnvAreaSunlightDirection, the way the light travels (+0xE0..+0xE8).
    pub direction: [f32; 3],
    /// EnvAreaSunlightColor, on level meshes (+0xB4).
    pub level_colour: Vec4,
    /// EnvAreaSunlightColorChar, on figures (+0xC4; `rooms::area_layout_load_sunlight_color_char`).
    pub figure_colour: Vec4,
    /// EnvAreaSunlightCanBeOccludedChar (the byte +0xF0).
    pub occludable: bool,
}

/// The scene's layout as `GetSun` (0x004625D0) reads it: none (the scene's +0x64 null, 0x004625DB), or its kind
/// (`layout +0x7C`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SunLayout {
    /// No layout, or one of a kind neither 1 nor 2.
    None,
    /// Kind 1, a terrain level, with its sun.
    Terrain(LayoutSun),
    /// Kind 2, a room level.
    Rooms,
}

/// The sun the light manager gives (`GetSun` 0x004625D0's four outputs).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// The way the light travels, w 1 (UnitW where there is no layout).
    pub direction: Vec4,
    /// The colour on level meshes.
    pub level_colour: Vec4,
    /// The colour on figures.
    pub figure_colour: Vec4,
    /// Whether a figure's share of the sun follows the light subset under it (`SetSunOf` 0x00462470).
    pub occludable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `NormalizeW` (0x004D4650): a w that is not 0 is loaded (0x004D4679) and all four lanes, w too, are multiplied
    /// by its reciprocal, so w comes out 1.
    #[test]
    fn normalize_w_0x004d4650_puts_all_four_lanes_over_w() {
        assert_eq!(normalize_w([2.0, 4.0, -6.0, 2.0]), [1.0, 2.0, -3.0, 1.0]);
        assert_eq!(normalize_w([1.0, -2.0, 3.0, -0.5]), [-2.0, 4.0, -6.0, 1.0]);
    }

    /// `NormalizeW` (0x004D4650): -|w| < 0.0 (0x004D4668, the 0.0 at 0x00B190A4) fails for +0 and -0, so 1 is
    /// loaded (0x004D4675 `FLD1`) and the vector is left as it is, its w still 0.
    #[test]
    fn normalize_w_0x004d4650_leaves_a_zero_w_vector_as_it_is() {
        assert_eq!(normalize_w([2.0, 4.0, 6.0, 0.0]), [2.0, 4.0, 6.0, 0.0]);
        let out = normalize_w([2.0, 4.0, 6.0, -0.0]);
        assert_eq!(out, [2.0, 4.0, 6.0, 0.0]);
        assert!(out[3].is_sign_negative());
    }

    /// `NormalizeW` (0x004D4650): a NaN w compares unordered (0x004D4668), the `JNZ` at 0x004D4673 is taken and the
    /// NaN is the divisor, so every lane comes out NaN; it is not taken as 1.
    #[test]
    fn normalize_w_0x004d4650_divides_by_a_nan_w() {
        assert!(normalize_w([2.0, 4.0, 6.0, f32::NAN]).iter().all(|v| v.is_nan()));
    }

    /// `NormalizeW` (0x004D4650): the reciprocal is stored as a float (0x004D468D) and multiplied in (`MULPS`,
    /// 0x004D46AA); the lanes are not divided by w, which for some values differs in the last bit.
    #[test]
    fn normalize_w_0x004d4650_multiplies_by_the_float_reciprocal() {
        let w = 49.0f32;
        let k = 1.0 / w;
        let mut differs = false;
        for i in 1..2000 {
            let x = i as f32 * 0.37;
            let out = normalize_w([x, -x, x * 3.0, w]);
            assert_eq!(out, [x * k, -x * k, x * 3.0 * k, w * k]);
            differs |= x * k != x / w;
        }
        assert!(differs, "some lane must tell the product from the quotient");
    }

    /// `SubHomogeneous` (0x004D4750): both are put over their w (`NormalizeW` at 0x004D4795 and 0x004D479E) before the
    /// subtraction, so the xyz is a.xyz/a.w - b.xyz/b.w.
    #[test]
    fn sub_homogeneous_0x004d4750_puts_both_over_their_w_before_subtracting() {
        let out = sub_homogeneous([2.0, 4.0, 6.0, 2.0], [1.0, 1.0, 1.0, 1.0]);
        assert_eq!(out[..3], [0.0, 1.0, 2.0]);
        let out = sub_homogeneous([3.0, 3.0, 3.0, 1.0], [4.0, -2.0, 8.0, 4.0]);
        assert_eq!(out[..3], [2.0, 3.5, 1.0]);
    }

    /// `SubHomogeneous` (0x004D4750): a w of 0 is not divided by (`NormalizeW` takes it as 1), so a direction is
    /// subtracted as it is.
    #[test]
    fn sub_homogeneous_0x004d4750_subtracts_a_zero_w_input_unscaled() {
        assert_eq!(
            sub_homogeneous([1.0, 2.0, 3.0, 0.0], [2.0, 2.0, 2.0, 2.0]),
            [0.0, 1.0, 2.0, 1.0]
        );
        assert_eq!(
            sub_homogeneous([2.0, 2.0, 2.0, 2.0], [1.0, 2.0, 3.0, 0.0]),
            [0.0, -1.0, -2.0, 1.0]
        );
    }

    /// `SubHomogeneous` (0x004D4750): the w is the larger of the two after `NormalizeW` (the `FCOM` at 0x004D47AA,
    /// stored over the subtracted lane at 0x004D47D0), not their difference.
    #[test]
    fn sub_homogeneous_0x004d4750_keeps_the_larger_w() {
        assert_eq!(
            sub_homogeneous([5.0, 5.0, 5.0, 1.0], [1.0, 2.0, 3.0, 1.0]),
            [4.0, 3.0, 2.0, 1.0]
        );
        assert_eq!(sub_homogeneous([5.0, 5.0, 5.0, 1.0], [1.0, 2.0, 3.0, 0.0])[3], 1.0);
        assert_eq!(sub_homogeneous([5.0, 5.0, 5.0, 0.0], [1.0, 2.0, 3.0, 1.0])[3], 1.0);
        assert_eq!(
            sub_homogeneous([5.0, 5.0, 5.0, 0.0], [1.0, 2.0, 3.0, 0.0]),
            [4.0, 3.0, 2.0, 0.0]
        );
    }

    /// `SubHomogeneous` (0x004D4750): b's w is kept unless it is below a's (the `JP` at 0x004D47B3 skips the reload of
    /// a's at 0x004D47B7), so on a tie of +0 and -0 the sign is b's, and a NaN on either side gives b's w.
    #[test]
    fn sub_homogeneous_0x004d4750_takes_bs_w_on_a_tie_or_a_nan() {
        let w = sub_homogeneous([1.0, 1.0, 1.0, 0.0], [0.0, 0.0, 0.0, -0.0])[3];
        assert!(w == 0.0 && w.is_sign_negative());
        let w = sub_homogeneous([1.0, 1.0, 1.0, -0.0], [0.0, 0.0, 0.0, 0.0])[3];
        assert!(w == 0.0 && w.is_sign_positive());
        // An infinite w comes out of `NormalizeW` as NaN (inf times its reciprocal 0).
        assert_eq!(
            sub_homogeneous([1.0, 1.0, 1.0, f32::INFINITY], [0.0, 0.0, 0.0, 1.0])[3],
            1.0
        );
        assert!(sub_homogeneous([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, f32::INFINITY])[3].is_nan());
        assert!(sub_homogeneous([1.0, 1.0, 1.0, 1.0], [0.0, 0.0, 0.0, f32::NAN])[3].is_nan());
    }

    /// `Vector4f::NormalizedW` (0x00452EF0) → `NormalizeW` (0x004D4650): every lane times 1/w, w coming back 1.
    #[test]
    fn normalized_w_divides_every_lane_by_w() {
        assert_eq!(normalize_w([2.0, 4.0, 6.0, 2.0]), [1.0, 2.0, 3.0, 1.0]);
        assert_eq!(normalize_w([-3.0, 1.5, 0.75, -0.5]), [6.0, -3.0, -1.5, 1.0]);
    }

    /// `NormalizeW` (0x004D4650): a w of 0 (the 0.0 at 0x00B190A4) is taken as 1, so the vector comes back as it was, w 0.
    #[test]
    fn normalized_w_leaves_a_w_of_zero_as_it_is() {
        assert_eq!(normalize_w([2.0, 4.0, 6.0, 0.0]), [2.0, 4.0, 6.0, 0.0]);
        assert_eq!(normalize_w([2.0, 4.0, 6.0, -0.0]), [2.0, 4.0, 6.0, -0.0]);
    }

    /// A w of 1 divides by 1: the vector comes back unchanged.
    #[test]
    fn normalized_w_leaves_a_w_of_one_unchanged() {
        assert_eq!(normalize_w([0.3, -0.4, 7.0, 1.0]), [0.3, -0.4, 7.0, 1.0]);
    }

    /// 0x00452EFC..0x00452F1A: the source is copied, and only the copy is normalized; the source keeps its w.
    #[test]
    fn normalized_w_leaves_its_source_untouched() {
        let source = [2.0, 4.0, 6.0, 2.0];
        let out = normalize_w(source);
        assert_eq!(source, [2.0, 4.0, 6.0, 2.0]);
        assert_eq!(out, [1.0, 2.0, 3.0, 1.0]);
    }

    fn terrain(level_colour: Vec4, figure_colour: Vec4, occludable: bool) -> SunLayout {
        SunLayout::Terrain(LayoutSun {
            direction: [0.3, -0.4, -0.5],
            level_colour,
            figure_colour,
            occludable,
        })
    }

    /// `GetSun` (0x004625D0, 0x004625ED-0x0046260D): a terrain level's way as stored with w 1, and true returned.
    #[test]
    fn get_sun_gives_a_terrain_level_its_stored_way_with_w_one() {
        let (found, sun) = ShadowDirection::default().get_sun(&terrain([1.0; 4], [1.0; 4], false));
        assert!(found);
        assert_eq!(sun.direction, [0.3, -0.4, -0.5, 1.0]);
    }

    /// `GetSun` (0x00462610-0x0046265B): both colours as stored, all four lanes, black ones too.
    #[test]
    fn get_sun_gives_a_terrain_level_its_colours_as_stored_even_black() {
        let s = ShadowDirection::default();
        let (_, sun) = s.get_sun(&terrain([0.1, 0.2, 0.3, 0.4], [0.5, 0.6, 0.7, 0.8], false));
        assert_eq!(sun.level_colour, [0.1, 0.2, 0.3, 0.4]);
        assert_eq!(sun.figure_colour, [0.5, 0.6, 0.7, 0.8]);
        let (found, sun) = s.get_sun(&terrain([0.0; 4], [0.0; 4], false));
        assert!(found);
        assert_eq!(sun.level_colour, [0.0; 4]);
        assert_eq!(sun.figure_colour, [0.0; 4]);
        assert_eq!(sun.direction, [0.3, -0.4, -0.5, 1.0]);
    }

    /// `GetSun` (0x0046265E-0x00462668): the occludable byte as stored.
    #[test]
    fn get_sun_gives_a_terrain_level_its_occludable_byte() {
        let s = ShadowDirection::default();
        assert!(s.get_sun(&terrain([1.0; 4], [1.0; 4], true)).1.occludable);
        assert!(!s.get_sun(&terrain([1.0; 4], [1.0; 4], false)).1.occludable);
    }

    /// `GetSun` (0x00462675-0x00462695): a room level's way is the manager's shadow way (+0xC0, as `PrepareFrame`
    /// 0x00462360 steered it) with w 1, and true is returned.
    #[test]
    fn get_sun_gives_a_room_level_the_shadow_way() {
        let mut s = ShadowDirection::default();
        assert_eq!(s.get_sun(&SunLayout::Rooms).1.direction, [0.0, 0.0, -1.0, 1.0]);
        s.prepare_frame(rooms([0.0, 0.6, -0.8, 0.0], true));
        let (found, sun) = s.get_sun(&SunLayout::Rooms);
        assert!(found);
        assert_eq!(sun.direction, [0.0, 0.6, -0.8, 1.0]);
        assert_eq!(sun.direction, s.get_shadow_direction());
    }

    /// `GetSun` (0x00462698-0x004626DA): a room level's colours are GetOrigin's and it is not occludable.
    #[test]
    fn get_sun_gives_a_room_level_origin_colours_and_no_occlusion() {
        let (_, sun) = ShadowDirection::default().get_sun(&SunLayout::Rooms);
        assert_eq!(sun.level_colour, ORIGIN);
        assert_eq!(sun.figure_colour, ORIGIN);
        assert_eq!(ORIGIN, [0.0, 0.0, 0.0, 1.0]);
        assert!(!sun.occludable);
    }

    /// `GetSun` (0x004626E3-0x00462780): no layout gives UnitW, origin colours, not occludable, and false; the
    /// shadow way does not reach it.
    #[test]
    fn get_sun_with_no_layout_gives_unit_w_origin_colours_and_false() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(rooms([0.0, 0.6, -0.8, 0.0], true));
        let (found, sun) = s.get_sun(&SunLayout::None);
        assert!(!found);
        assert_eq!(sun.direction, UNIT_W);
        assert_eq!(UNIT_W, [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(sun.level_colour, ORIGIN);
        assert_eq!(sun.figure_colour, ORIGIN);
        assert!(!sun.occludable);
    }

    fn rooms(vector: Vec4, enabled: bool) -> SceneLayout {
        SceneLayout::Rooms {
            focus: Some(DynShadow { enabled, vector }),
        }
    }

    #[test]
    fn a_room_level_with_no_shadow_room_casts_straight_down() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(SceneLayout::Rooms { focus: None });
        s.prepare_frame(rooms([1.0, 0.0, 0.0, 0.0], false));
        assert_eq!(s.get_shadow_direction(), [0.0, 0.0, -1.0, 1.0]);
    }

    #[test]
    fn a_point_shadow_light_casts_away_from_itself_toward_the_player() {
        // The lamp at (0, 0, 10), the player on the floor under it: the shadows fall straight down, and a player to
        // the east of the lamp gets a shadow cast east of it.
        let mut s = ShadowDirection::default();
        s.set_player_position([0.0, 0.0, 0.0, 1.0]);
        s.prepare_frame(rooms([0.0, 0.0, 10.0, 1.0], true));
        let d = s.get_shadow_direction();
        assert!(d[0].abs() < 1e-6 && d[1].abs() < 1e-6 && d[2] < -0.9);
        s.set_player_position([5.0, 0.0, 0.0, 1.0]);
        s.prepare_frame(rooms([0.0, 0.0, 10.0, 1.0], true));
        let d = s.get_shadow_direction();
        assert!(d[0] > 0.0 && d[2] < 0.0);
    }

    #[test]
    fn a_point_light_moves_its_shadows_as_the_player_moves_and_a_directional_one_does_not() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(rooms([0.0, 0.6, -0.8, 0.0], true));
        let fixed = s.get_shadow_direction();
        s.set_player_position([9.0, 9.0, 9.0, 1.0]);
        s.prepare_frame(rooms([0.0, 0.6, -0.8, 0.0], true));
        assert_eq!(s.get_shadow_direction(), fixed);
    }

    #[test]
    fn a_room_that_does_not_cast_leaves_the_last_direction() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(rooms([0.0, 0.6, -0.8, 0.0], true));
        let before = s.get_shadow_direction();
        s.prepare_frame(rooms([1.0, 0.0, 0.0, 0.0], false));
        s.prepare_frame(SceneLayout::None);
        assert_eq!(s.get_shadow_direction(), before);
    }

    #[test]
    fn a_terrain_level_takes_its_suns_direction() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(SceneLayout::Terrain {
            sun_direction: [0.3, 0.4, -0.5, 0.0],
        });
        assert_eq!(s.get_shadow_direction(), [0.3, 0.4, -0.5, 1.0]);
    }

    #[test]
    fn the_player_position_reads_back_all_four_components_as_set() {
        let mut s = ShadowDirection::default();
        let p = [-0.0, 3.25, -7.5, 0.5];
        s.set_player_position(p);
        let got = s.player_position();
        assert_eq!(got.map(f32::to_bits), p.map(f32::to_bits));
    }

    #[test]
    fn a_new_scene_has_its_player_at_the_zero_vector() {
        // The constructor writes x, y and z (+0x70..+0x78) from the zero vector; it never writes w.
        let p = ShadowDirection::default().player_position();
        assert_eq!([p[0], p[1], p[2]], [0.0, 0.0, 0.0]);
    }

    #[test]
    fn the_new_scenes_zero_player_gives_way_to_the_first_set_position() {
        let mut s = ShadowDirection::default();
        s.set_player_position([4.0, -2.0, 1.5, 1.0]);
        assert_eq!(s.player_position(), [4.0, -2.0, 1.5, 1.0]);
    }

    #[test]
    fn a_new_scenes_point_light_measures_from_the_player_at_the_origin() {
        // No SetPlayerPosition yet: the lamp above the origin casts straight down.
        let mut s = ShadowDirection::default();
        s.prepare_frame(rooms([0.0, 0.0, 10.0, 1.0], true));
        let d = s.get_shadow_direction();
        assert!(d[0].abs() < 1e-6 && d[1].abs() < 1e-6 && d[2] < -0.9);
    }

    #[test]
    fn reading_the_player_position_leaves_it_as_it_was() {
        let mut s = ShadowDirection::default();
        s.set_player_position([1.0, 2.0, 3.0, 4.0]);
        assert_eq!(s.player_position(), [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(s.player_position(), [1.0, 2.0, 3.0, 4.0]);
    }

    #[test]
    fn preparing_a_frame_does_not_change_the_player_position() {
        // PrepareFrame uses the player with w 1 for a point light, but the stored position keeps its own w.
        let mut s = ShadowDirection::default();
        s.set_player_position([5.0, 0.0, 0.0, 0.0]);
        s.prepare_frame(rooms([0.0, 0.0, 10.0, 1.0], true));
        assert_eq!(s.player_position(), [5.0, 0.0, 0.0, 0.0]);
    }

    /// `ISceneInstance::SetFocusObject` 0x00537F70: the store at 0x00537F74 replaces the scene's focus (+0x68) whole, so
    /// the next `PrepareFrame` (0x00462360) steers by the latest focus room's shadow and nothing of the one before.
    #[test]
    fn set_focus_object_0x00537f70_the_latest_focus_steers_the_shadows() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(rooms([0.0, 0.6, -0.8, 0.0], true));
        assert_eq!(s.get_shadow_direction(), [0.0, 0.6, -0.8, 1.0]);
        s.prepare_frame(rooms([0.6, 0.0, -0.8, 0.0], true));
        assert_eq!(s.get_shadow_direction(), [0.6, 0.0, -0.8, 1.0]);
        // A directional vector with a w other than 0 or 1 is taken over its w.
        s.prepare_frame(rooms([0.0, 0.0, -4.0, 2.0], true));
        assert_eq!(s.get_shadow_direction(), [0.0, 0.0, -2.0, 1.0]);
    }

    /// 0x00537F70: the store writes the focus alone (0x00537F74), so a focus room that casts no shadow, or no focus room at
    /// all (null), leaves the direction the last casting focus gave.
    #[test]
    fn set_focus_object_0x00537f70_a_focus_without_a_shadow_keeps_the_last_direction() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(rooms([0.6, 0.0, -0.8, 0.0], true));
        s.prepare_frame(rooms([0.0, 1.0, 0.0, 0.0], false));
        assert_eq!(s.get_shadow_direction(), [0.6, 0.0, -0.8, 1.0]);
        s.prepare_frame(SceneLayout::Rooms { focus: None });
        assert_eq!(s.get_shadow_direction(), [0.6, 0.0, -0.8, 1.0]);
    }

    /// GetShadowDirection 0x00462290: x, y and z are moved as dwords from +0xC0..+0xC8 (0x00462290..0x004622B0), bit for
    /// bit, whatever the stored w.
    #[test]
    fn get_shadow_direction_0x00462290_copies_xyz_bit_for_bit() {
        let mut s = ShadowDirection::default();
        let stored = [-0.0, 1.0e-40, 3.25, 7.0];
        s.prepare_frame(SceneLayout::Terrain { sun_direction: stored });
        let d = s.get_shadow_direction();
        assert_eq!(
            [d[0].to_bits(), d[1].to_bits(), d[2].to_bits()],
            [stored[0].to_bits(), stored[1].to_bits(), stored[2].to_bits()]
        );
    }

    /// 0x00462290: w is always 1.0 (FLD1 0x00462296, FSTP [out+0xC] 0x004622AD), never the stored w.
    #[test]
    fn get_shadow_direction_0x00462290_w_is_always_one() {
        for w in [0.0, 2.0, -1.0, 0.5] {
            let mut s = ShadowDirection::default();
            s.prepare_frame(SceneLayout::Terrain {
                sun_direction: [0.1, 0.2, 0.3, w],
            });
            assert_eq!(s.get_shadow_direction()[3].to_bits(), 1.0f32.to_bits());
        }
    }

    /// 0x00462290 after the constructor's (0, 0, -1, 0) (0x00464CF8..0x00464D14): straight down with w 1.
    #[test]
    fn get_shadow_direction_0x00462290_starts_straight_down() {
        assert_eq!(ShadowDirection::default().get_shadow_direction(), [0.0, 0.0, -1.0, 1.0]);
    }

    /// 0x00462290 only reads the manager: two reads in a row give the same value, and the stored direction keeps its own
    /// w (a later read still has the stored x, y and z).
    #[test]
    fn get_shadow_direction_0x00462290_reading_changes_nothing() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(SceneLayout::Terrain {
            sun_direction: [0.3, -0.4, 0.5, 4.0],
        });
        let before = s;
        let first = s.get_shadow_direction();
        assert_eq!(s.get_shadow_direction(), first);
        assert_eq!(s, before);
        assert_eq!(first, [0.3, -0.4, 0.5, 1.0]);
    }

    /// PrepareFrame 0x00462360, kind 1 (0x00462388): the layout's sun direction is copied whole (MOVAPS 0x0046238D), its w
    /// not divided through.
    #[test]
    fn prepare_frame_0x00462360_a_terrain_layout_copies_its_sun_unnormalised() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(SceneLayout::Terrain {
            sun_direction: [2.0, 4.0, 6.0, 2.0],
        });
        assert_eq!(s.get_shadow_direction(), [2.0, 4.0, 6.0, 1.0]);
    }

    /// 0x00462360, kind 2 with a casting focus room and a vector whose w is not 1: NormalizedW (0x00452EF0 at 0x0046245B)
    /// divides it by its w, and a w of 0 leaves it (NormalizeW 0x004D4650 against the 0.0 at 0x00B190A4).
    #[test]
    fn prepare_frame_0x00462360_a_directional_vector_is_divided_by_its_w() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(rooms([2.0, 4.0, 6.0, 2.0], true));
        assert_eq!(s.get_shadow_direction(), [1.0, 2.0, 3.0, 1.0]);
        s.prepare_frame(rooms([2.0, 4.0, 6.0, 0.0], true));
        assert_eq!(s.get_shadow_direction(), [2.0, 4.0, 6.0, 1.0]);
        s.prepare_frame(rooms([2.0, 4.0, 6.0, -2.0], true));
        assert_eq!(s.get_shadow_direction(), [-1.0, -2.0, -3.0, 1.0]);
    }

    /// 0x00462360, a vector with w exactly 1 (0x004623E8..0x004623F3) is a point: NormalizedXYZ (0x00462060) of
    /// SubHomogeneous(player, point) (0x004D4750), whose four-lane length counts the w of 1, so the way is not unit.
    #[test]
    fn prepare_frame_0x00462360_a_point_gives_player_minus_point_over_its_four_lane_length() {
        let mut s = ShadowDirection::default();
        s.set_player_position([3.0, 0.0, 0.0, 1.0]);
        s.prepare_frame(rooms([0.0, 0.0, 4.0, 1.0], true));
        let d = s.get_shadow_direction();
        let n = 26.0f32.sqrt();
        assert!((d[0] - 3.0 / n).abs() < 1e-6, "{d:?}");
        assert_eq!(d[1], 0.0);
        assert!((d[2] + 4.0 / n).abs() < 1e-6, "{d:?}");
        assert_eq!(d[3], 1.0);
    }

    /// 0x00462360 gives the player w 1 (FLD1/FSTP 0x00462425..0x00462428) whatever its stored w, and leaves the stored
    /// position as it was.
    #[test]
    fn prepare_frame_0x00462360_a_point_takes_the_player_with_w_one() {
        let mut one = ShadowDirection::default();
        one.set_player_position([3.0, 0.0, 0.0, 1.0]);
        one.prepare_frame(rooms([0.0, 0.0, 4.0, 1.0], true));
        let mut five = ShadowDirection::default();
        five.set_player_position([3.0, 0.0, 0.0, 5.0]);
        five.prepare_frame(rooms([0.0, 0.0, 4.0, 1.0], true));
        assert_eq!(five.get_shadow_direction(), one.get_shadow_direction());
        assert_eq!(five.player_position(), [3.0, 0.0, 0.0, 5.0]);
    }

    /// 0x00462360: no focus room (0x004623AE) or one whose byte +0x6C is 0 (0x004623B8) leaves the direction.
    #[test]
    fn prepare_frame_0x00462360_a_room_layout_without_a_casting_focus_keeps_the_direction() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(rooms([0.0, 0.6, -0.8, 0.0], true));
        s.prepare_frame(SceneLayout::Rooms { focus: None });
        assert_eq!(s.get_shadow_direction(), [0.0, 0.6, -0.8, 1.0]);
        s.prepare_frame(rooms([0.0, 0.0, 4.0, 1.0], false));
        assert_eq!(s.get_shadow_direction(), [0.0, 0.6, -0.8, 1.0]);
    }

    /// 0x00462360: no layout (0x0046237F) or one of another kind (0x004623A3) leaves the direction.
    #[test]
    fn prepare_frame_0x00462360_no_layout_keeps_the_direction() {
        let mut s = ShadowDirection::default();
        s.prepare_frame(SceneLayout::None);
        assert_eq!(s.get_shadow_direction(), [0.0, 0.0, -1.0, 1.0]);
        s.prepare_frame(SceneLayout::Terrain {
            sun_direction: [0.3, 0.4, -0.5, 0.0],
        });
        s.prepare_frame(SceneLayout::None);
        assert_eq!(s.get_shadow_direction(), [0.3, 0.4, -0.5, 1.0]);
    }

    /// 0x00462360 with the player on the point: the difference (0, 0, 0, 1) has a four-lane dot of 1, above the 1e-6 of
    /// NormalizedXYZ (0x00462060, 0x00AE7BD4), so the way is (0, 0, 0) and not the (1, 0, 0) fallback.
    #[test]
    fn prepare_frame_0x00462360_a_player_on_the_point_gives_no_way() {
        let mut s = ShadowDirection::default();
        s.set_player_position([1.0, 2.0, 3.0, 1.0]);
        s.prepare_frame(rooms([1.0, 2.0, 3.0, 1.0], true));
        assert_eq!(s.get_shadow_direction(), [0.0, 0.0, 0.0, 1.0]);
    }

    /// SetPlayerPosition 0x005387B0: the four lanes are stored whole (MOVAPS 0x005387B9..0x005387BC), and GetPlayerPosition
    /// (0x005387D0) reads them back bit for bit, a -0.0 and a NaN included.
    #[test]
    fn set_player_position_0x005387b0_stores_all_four_lanes_bit_for_bit() {
        let mut s = ShadowDirection::default();
        let p = [-0.0, f32::NAN, 1.0e-40, -3.5];
        s.set_player_position(p);
        assert_eq!(s.player_position().map(f32::to_bits), p.map(f32::to_bits));
    }

    /// 0x005387B0: each call replaces the whole position, the latest wins.
    #[test]
    fn set_player_position_0x005387b0_the_latest_call_wins() {
        let mut s = ShadowDirection::default();
        s.set_player_position([1.0, 2.0, 3.0, 4.0]);
        s.set_player_position([-5.0, 0.0, 6.0, 0.0]);
        assert_eq!(s.player_position(), [-5.0, 0.0, 6.0, 0.0]);
    }

    /// 0x005387B0 writes the scene's +0x70 alone: the shadow direction waits for the next PrepareFrame (0x00462360).
    #[test]
    fn set_player_position_0x005387b0_leaves_the_shadow_direction() {
        let mut s = ShadowDirection::default();
        s.set_player_position([0.0, 0.0, 0.0, 1.0]);
        s.prepare_frame(rooms([0.0, 0.0, 10.0, 1.0], true));
        let before = s.get_shadow_direction();
        s.set_player_position([5.0, 0.0, 0.0, 1.0]);
        assert_eq!(s.get_shadow_direction(), before);
        s.prepare_frame(rooms([0.0, 0.0, 10.0, 1.0], true));
        assert_ne!(s.get_shadow_direction(), before);
    }

    fn two_lamps() -> [(Vec3, [f32; 3]); 2] {
        [
            (Vec3::new(5.0, 5.0, 5.0), [9.0, 9.0, 9.0]),
            (Vec3::ZERO, [0.25, 0.5, 1.0]),
        ]
    }

    /// ChooseForMoving 0x00464560: any graphics detail but 0 (0x00BF22C8, JNZ 0x00464724) leaves the sun.
    #[test]
    fn choose_for_moving_0x00464560_only_detail_zero_overrides() {
        let lamps = two_lamps();
        for detail in [1, 2, 3, -1] {
            assert!(low_detail_sun(detail, [0.0; 3], &lamps, Vec3::new(1.0, 0.0, 0.0)).is_none());
        }
        assert!(low_detail_sun(0, [0.0; 3], &lamps, Vec3::new(1.0, 0.0, 0.0)).is_some());
    }

    /// 0x00464560: an empty static list (0x00464732) or one of a single light ((end - begin) >> 3 <= 1, 0x00464743) leaves
    /// the sun; two or more override it.
    #[test]
    fn choose_for_moving_0x00464560_needs_two_lights_in_the_list() {
        let lamps = two_lamps();
        assert!(low_detail_sun(0, [0.0; 3], &[], Vec3::X).is_none());
        assert!(low_detail_sun(0, [0.0; 3], &lamps[..1], Vec3::X).is_none());
        assert!(low_detail_sun(0, [0.0; 3], &lamps, Vec3::X).is_some());
    }

    /// 0x00464560: the sun colour's r, g and b must each equal 0 (0x00464758, 0x00464766, 0x00464774); -0.0 equals 0, a
    /// NaN is unordered and takes the JP away.
    #[test]
    fn choose_for_moving_0x00464560_only_an_exactly_black_sun_is_overridden() {
        let lamps = two_lamps();
        assert!(low_detail_sun(0, [-0.0, -0.0, 0.0], &lamps, Vec3::X).is_some());
        for sun in [[1e-30, 0.0, 0.0], [0.0, -1e-30, 0.0], [0.0, 0.0, 2.0]] {
            assert!(low_detail_sun(0, sun, &lamps, Vec3::X).is_none(), "{sun:?}");
        }
        for sun in [[f32::NAN, 0.0, 0.0], [0.0, f32::NAN, 0.0], [0.0, 0.0, f32::NAN]] {
            assert!(low_detail_sun(0, sun, &lamps, Vec3::X).is_none(), "{sun:?}");
        }
    }

    /// 0x00464560: the sun's colour is the second light's own (index 1, 0x0046477A; Color 0x0053CD90), whatever the
    /// first's.
    #[test]
    fn choose_for_moving_0x00464560_the_colour_is_the_second_lights() {
        let mut lamps = two_lamps();
        let (_, colour) = low_detail_sun(0, [0.0; 3], &lamps, Vec3::X).expect("a sun");
        assert_eq!(colour, [0.25, 0.5, 1.0]);
        lamps[0].1 = [0.0, 0.0, 0.0];
        lamps[0].0 = Vec3::new(-3.0, 7.0, 1.0);
        let (_, again) = low_detail_sun(0, [0.0; 3], &lamps, Vec3::X).expect("a sun");
        assert_eq!(again, [0.25, 0.5, 1.0]);
    }

    /// The lamps of `list`, each at its id along x with its id as its red, in the order ChooseFor (0x00463E40) leaves the
    /// static list for the mesh.
    fn as_chosen(list: &[crate::rendering::light_group::Candidate]) -> Vec<(Vec3, [f32; 3])> {
        crate::rendering::light_group::light_before_order(list)
            .iter()
            .map(|c| (Vec3::new(c.id as f32, 0.0, 0.0), [c.id as f32, 0.0, 0.0]))
            .collect()
    }

    fn candidate(id: usize, version: u8, score: f32) -> crate::rendering::light_group::Candidate {
        crate::rendering::light_group::Candidate {
            id,
            version,
            score,
            marked: false,
        }
    }

    /// 0x00464560: index 1 (0x0046477A) is read from the list ChooseFor sorted in place for this mesh (0x004646A8, the
    /// sort at 0x00463FCC), so the sun is the mesh's second lamp by LightBefore (0x00461EB0), not the second of the list
    /// as it was built.
    #[test]
    fn choose_for_moving_0x00464560_the_lamp_is_the_second_as_choose_for_sorted_the_list() {
        // By score: lamp 2 is best, lamp 3 second.
        let by_score = [
            candidate(0, 0, 1.0),
            candidate(1, 0, 2.0),
            candidate(2, 0, 9.0),
            candidate(3, 0, 5.0),
        ];
        let (_, colour) = low_detail_sun(0, [0.0; 3], &as_chosen(&by_score), Vec3::ZERO).expect("a sun");
        assert_eq!(colour, [3.0, 0.0, 0.0]);
        // The lower version is before the higher score: lamps 1 and 3 (version 0) lead, 3 scoring more.
        let by_version = [
            candidate(0, 1, 9.0),
            candidate(1, 0, 2.0),
            candidate(2, 1, 8.0),
            candidate(3, 0, 5.0),
        ];
        let (way, colour) =
            low_detail_sun(0, [0.0; 3], &as_chosen(&by_version), Vec3::new(1.0, 0.0, 4.0)).expect("a sun");
        assert_eq!(colour, [1.0, 0.0, 0.0]);
        assert_eq!(way, Vec3::new(0.0, 0.0, 1.0));
    }

    /// 0x00464560: nothing between the sort and 0x0046477A reads the second light's score (+0x184), so a lamp that scores
    /// nothing for the mesh (out of reach, or failing the room test) is the sun all the same.
    #[test]
    fn choose_for_moving_0x00464560_the_second_lamp_is_taken_though_it_scores_nothing() {
        let one_in_reach = [candidate(0, 0, 0.0), candidate(1, 0, 4.0), candidate(2, 0, 0.0)];
        let (_, colour) = low_detail_sun(0, [0.0; 3], &as_chosen(&one_in_reach), Vec3::ZERO).expect("a sun");
        assert_eq!(
            colour,
            [0.0, 0.0, 0.0],
            "lamp 0, the first of the two that score nothing"
        );
        let none_in_reach = [candidate(0, 0, 0.0), candidate(1, 0, 0.0)];
        let (way, _) =
            low_detail_sun(0, [0.0; 3], &as_chosen(&none_in_reach), Vec3::new(-3.0, 0.0, 0.0)).expect("a sun");
        assert_eq!(way, Vec3::new(-1.0, 0.0, 0.0));
    }

    /// 0x00464560 with a component above 0.001: `Vector3::Normalized` (0x00451A30) of centre minus light, each component
    /// times one over the length (0x00451AC2..0x00451AE0).
    #[test]
    fn choose_for_moving_0x00464560_the_way_is_centre_minus_light_normalised() {
        let light = Vec3::new(1.0, 2.0, 3.0);
        let lamps = [(Vec3::ZERO, [1.0; 3]), (light, [1.0; 3])];
        let centre = Vec3::new(8.0, -1.0, 3.5);
        let (d, _) = low_detail_sun(0, [0.0; 3], &lamps, centre).expect("a sun");
        let (x, y, z) = (7.0f32, -3.0f32, 0.5f32);
        let f = 1.0 / (x * x + y * y + z * z).sqrt();
        assert_eq!(
            [d.x, d.y, d.z].map(f32::to_bits),
            [x * f, y * f, z * f].map(f32::to_bits)
        );
        // From the light toward the mesh: a light straight above casts down.
        let (down, _) = low_detail_sun(0, [0.0; 3], &lamps, Vec3::new(1.0, 2.0, -7.0)).expect("a sun");
        assert_eq!(down, Vec3::new(0.0, 0.0, -1.0));
    }

    /// 0x00464560: the tests against 0.001 (0x00AE7110) are strict, so a centre 0.001 off on every axis is lit along +y
    /// (0x0046484F..0x00464859), and one a float above it on one axis is normalised.
    #[test]
    fn choose_for_moving_0x00464560_within_a_thousandth_is_lit_along_y() {
        let lamps = [(Vec3::ZERO, [1.0; 3]), (Vec3::ZERO, [1.0; 3])];
        let e = LOW_DETAIL_SUN_APART;
        assert_eq!(e, 0.001);
        let (at, _) = low_detail_sun(0, [0.0; 3], &lamps, Vec3::new(e, -e, e)).expect("a sun");
        assert_eq!(at, Vec3::new(0.0, 1.0, 0.0));
        let above = f32::from_bits(e.to_bits() + 1);
        for centre in [
            Vec3::new(above, 0.0, 0.0),
            Vec3::new(0.0, -above, 0.0),
            Vec3::new(0.0, 0.0, above),
        ] {
            let (d, _) = low_detail_sun(0, [0.0; 3], &lamps, centre).expect("a sun");
            assert!((d.x.abs() + d.y.abs() + d.z.abs() - 1.0).abs() < 1e-6, "{d:?}");
            assert_ne!(d, Vec3::new(0.0, 1.0, 0.0));
        }
    }

    /// 0x00464560: a NaN difference fails every compare with 0.001 (unordered, none of 0x00464809, 0x0046482C, 0x0046484D
    /// jumps), so the way is +y.
    #[test]
    fn choose_for_moving_0x00464560_a_nan_difference_is_lit_along_y() {
        let lamps = [(Vec3::ZERO, [1.0; 3]), (Vec3::ZERO, [1.0; 3])];
        let (at, _) = low_detail_sun(0, [0.0; 3], &lamps, Vec3::new(f32::NAN, 0.0, 0.0)).expect("a sun");
        assert_eq!(at, Vec3::new(0.0, 1.0, 0.0));
    }

    #[test]
    fn a_vector_with_no_length_normalises_to_the_x_axis() {
        assert_eq!(normalized_xyz([0.0, 0.0, 0.0, 0.0]), [1.0, 0.0, 0.0, 0.0]);
    }

    /// ChooseForMoving 0x00464560 at graphics detail 0 (0x0046471D) with a black figure sun (0x00464758, 0x00464766,
    /// 0x00464774) and more than one static lamp (0x00464743): the second lamp's colour is the sun and its direction runs from
    /// the lamp to the mesh's centre. The colour is the lamp's own (`ObjectNodeLight::Color` 0x0053CD90 multiplies by an effect's tint
    /// only for a node that uses one, 0x0053CD97; a layout lamp has none).
    #[test]
    fn choose_for_moving_0x00464560_at_detail_zero_the_second_lamp_is_the_sun() {
        let lamps = [
            (Vec3::ZERO, [9.0, 9.0, 9.0]),
            (Vec3::new(0.0, 0.0, 10.0), [1.0, 0.5, 0.25]),
        ];
        let (direction, colour) = low_detail_sun(0, [0.0; 3], &lamps, Vec3::new(0.0, 0.0, 0.0)).expect("a sun");
        assert_eq!(colour, [1.0, 0.5, 0.25]);
        assert_eq!(direction, Vec3::new(0.0, 0.0, -1.0));
    }

    /// 0x00464560: any other detail (0x00464724), a list of one or none (0x00464732, 0x00464743) and a sun that is not black
    /// (0x00464758, 0x00464766, 0x00464774) leave the sun alone.
    #[test]
    fn choose_for_moving_0x00464560_leaves_the_sun_unless_all_three_hold() {
        let lamps = [
            (Vec3::ZERO, [9.0, 9.0, 9.0]),
            (Vec3::new(0.0, 0.0, 10.0), [1.0, 1.0, 1.0]),
        ];
        assert!(low_detail_sun(1, [0.0; 3], &lamps, Vec3::ZERO).is_none());
        assert!(low_detail_sun(0, [0.0; 3], &lamps[..1], Vec3::ZERO).is_none());
        assert!(low_detail_sun(0, [0.0; 3], &[], Vec3::ZERO).is_none());
        for sun in [[0.1, 0.0, 0.0], [0.0, 0.1, 0.0], [0.0, 0.0, 0.1]] {
            assert!(low_detail_sun(0, sun, &lamps, Vec3::ZERO).is_none());
        }
    }

    /// 0x00464560 a mesh within 0.001 of the lamp on every axis (0x00464809, 0x0046482C, 0x0046484D) is lit from straight along
    /// +y; one that differs by more on any axis takes the normalised difference.
    #[test]
    fn choose_for_moving_0x00464560_a_mesh_at_the_lamp_is_lit_along_y() {
        let lamps = [
            (Vec3::ZERO, [1.0, 1.0, 1.0]),
            (Vec3::new(1.0, 2.0, 3.0), [1.0, 1.0, 1.0]),
        ];
        let (at, _) = low_detail_sun(0, [0.0; 3], &lamps, Vec3::new(1.0005, 2.0, 3.0005)).expect("a sun");
        assert_eq!(at, Vec3::new(0.0, 1.0, 0.0));
        let (off, _) = low_detail_sun(0, [0.0; 3], &lamps, Vec3::new(1.0 + 0.002, 2.0, 3.0)).expect("a sun");
        assert!((off.x - 1.0).abs() < 1e-6 && off.y == 0.0 && off.z == 0.0);
    }
}
