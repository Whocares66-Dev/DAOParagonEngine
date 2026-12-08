//! The sun: which way it shines and its colours, and which way the shadows fall.
//!
//! The scene's layout says what sun there is (`LightManagerDefault::GetSun` 0x004625D0, each frame from `BeginUpdate`
//! 0x00462800):
//! - a terrain level has its own: a direction, a colour on the level, a colour on figures, and whether a figure's share
//!   of it follows the light subset under it (`IAreaLayout::Load` 0x005D1290 reads them);
//! - a room level has none: both colours are black, and its direction is the way the shadows fall;
//! - a scene with no layout has none either.
//!
//! The way the shadows fall (the manager's +0xC0, set each frame by `PrepareFrame` 0x00462360):
//! - in a terrain level, the sun's direction;
//! - in a room level, the focus room's (the controlled creature's room, `CCObject::UpdateControlledRoom` 0x00697930; a
//!   cutscene's camera's while one plays) dynamic shadow, when that room enables it: a vector of w 1 is a place, and
//!   the shadows fall from it toward the player; any other vector is the direction itself;
//! - otherwise as they last fell: straight down at the start.

use paragon_math::math::Vec3;
use paragon_math::math::vec4::{Vec4, normalize_w};

/// What a terrain layout holds of its sun (`IAreaLayout` +0xB4 to +0xF0).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayoutSun {
    /// `EnvAreaSunlightDirection`, the way the light travels (+0xE0).
    pub direction: Vec3,
    /// `EnvAreaSunlightColor`, on the level (+0xB4).
    pub level_colour: [f32; 4],
    /// `EnvAreaSunlightColorChar`, on figures (+0xC4).
    pub figure_colour: [f32; 4],
    /// `EnvAreaSunlightCanBeOccludedChar` (+0xF0): a figure's share of the sun follows its light subset.
    pub occludable: bool,
}

/// The scene's layout, as the sun and the shadows read it (the layout's kind, +0x7C).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum SceneLayout {
    /// No layout, or one of a kind neither 1 nor 2.
    #[default]
    None,
    /// Kind 1, a terrain level, with its sun.
    Terrain(LayoutSun),
    /// Kind 2, a room level.
    Rooms,
}

/// A room's dynamic shadow: `EnvRoomDynShadowEnabled` (field 3055, the room's +0x6C) and `DynamicShadowVectorGame`
/// (field 3107, its +0x40).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DynShadow {
    pub enabled: bool,
    pub vector: Vec4,
}

/// The sun of a frame (`GetSun` 0x004625D0's four outputs, the manager's +0xF0 to +0x120).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sun {
    /// The way the light travels.
    pub direction: Vec3,
    /// The colour on the level.
    pub level_colour: [f32; 4],
    /// The colour on figures.
    pub figure_colour: [f32; 4],
    /// Whether a figure's share of the sun follows the light subset under it (`SetSunOf` 0x00462470).
    pub occludable: bool,
}

/// `Math::Vector4f::GetOrigin` (0x00456320): black with alpha 1, a room level's sun colour.
pub const NO_SUN_COLOUR: [f32; 4] = [0.0, 0.0, 0.0, 1.0];

/// The way the shadows fall before anything sets it: straight down (the manager's constructor, 0x00464CF8).
pub const STRAIGHT_DOWN: Vec3 = Vec3::new(0.0, 0.0, -1.0);

/// The w that makes a room's dynamic shadow vector a place (`CMP` against 1.0 at 0x004623E8).
const PLACE_W: f32 = 1.0;

/// `GetSun` (0x004625D0): the sun the layout gives, a room level's falling along `shadow`.
pub fn sun_of(layout: &SceneLayout, shadow: Vec3) -> Sun {
    match *layout {
        SceneLayout::Terrain(sun) => Sun {
            direction: sun.direction,
            level_colour: sun.level_colour,
            figure_colour: sun.figure_colour,
            occludable: sun.occludable,
        },
        SceneLayout::Rooms => Sun {
            direction: shadow,
            level_colour: NO_SUN_COLOUR,
            figure_colour: NO_SUN_COLOUR,
            occludable: false,
        },
        SceneLayout::None => Sun {
            direction: Vec3::ZERO,
            level_colour: NO_SUN_COLOUR,
            figure_colour: NO_SUN_COLOUR,
            occludable: false,
        },
    }
}

/// `PrepareFrame` (0x00462360), its direction: the way the shadows fall this frame, from the last (`was`), the layout,
/// the focus room's dynamic shadow and the player's position.
pub fn shadow_direction(was: Vec3, layout: &SceneLayout, focus: Option<DynShadow>, player: Vec3) -> Vec3 {
    match (layout, focus) {
        (SceneLayout::Terrain(sun), _) => sun.direction,
        (SceneLayout::Rooms, Some(DynShadow { enabled: true, vector })) if vector[3] == PLACE_W => {
            // `NormalizedXYZ` (0x00462060) of the player less the place, both w 1: the four-lane length counts the w,
            // so the way is not unit (the shadow maps make it so, `SetLightDirection` 0x00452A90).
            let way = player - Vec3::new(vector[0], vector[1], vector[2]);
            way * (1.0 / (way.length_squared() + 1.0).sqrt())
        }
        (SceneLayout::Rooms, Some(DynShadow { enabled: true, vector })) => {
            let [x, y, z, _] = normalize_w(vector);
            Vec3::new(x, y, z)
        }
        _ => was,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `GetSun` (0x004625D0) with no layout: no direction and black colours, not occludable.
    #[test]
    fn a_scene_with_no_layout_has_no_sun() {
        let sun = sun_of(&SceneLayout::None, STRAIGHT_DOWN);
        assert_eq!(sun.direction, Vec3::ZERO);
        assert_eq!((sun.level_colour, sun.figure_colour), (NO_SUN_COLOUR, NO_SUN_COLOUR));
        assert!(!sun.occludable);
    }

    /// `PrepareFrame` (0x00462360): a room's directional vector is put over its w; a place on the player gives no way
    /// at all (its four-lane length counts the w of 1).
    #[test]
    fn a_rooms_vector_is_put_over_its_w_and_a_place_on_the_player_gives_no_way() {
        let vector = |vector| Some(DynShadow { enabled: true, vector });
        let rooms = SceneLayout::Rooms;
        assert_eq!(
            shadow_direction(STRAIGHT_DOWN, &rooms, vector([0.0, 0.0, -4.0, 2.0]), Vec3::ZERO),
            Vec3::new(0.0, 0.0, -2.0)
        );
        assert_eq!(
            shadow_direction(
                STRAIGHT_DOWN,
                &rooms,
                vector([1.0, 2.0, 3.0, 1.0]),
                Vec3::new(1.0, 2.0, 3.0)
            ),
            Vec3::ZERO
        );
    }
}
