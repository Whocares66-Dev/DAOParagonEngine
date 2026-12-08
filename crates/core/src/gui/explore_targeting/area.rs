use super::AimShape;
use crate::{
    math::Vec3,
    world::{
        World,
        game::Data,
        state::{
            object::{Object, ObjectType, place::Place},
            object_table::Objects,
        },
    },
};

/// The aim mark's row in visual effects for a circle in reach, and any shape not a circle or cone ("AOE Selection").
const RING_CIRCLE: i64 = 30017;
/// The aim mark's row for a cone ("Cone Selection").
const RING_CONE: i64 = 30018;
/// The aim mark's row for a circle out of the controlled creature's reach ("AOE No Selection").
const RING_OUT_OF_REACH: i64 = 30019;

/// `GameModeExplore::AimRingEffect` (0x0070AB20): the aim mark's visual-effect row for the shape. A circle's is
/// [`RING_OUT_OF_REACH`] when `far`, else [`RING_CIRCLE`]; a cone's [`RING_CONE`], `far` unread; any other shape's
/// [`RING_CIRCLE`].
fn aim_ring_effect(shape: AimShape, far: bool) -> i64 {
    match shape {
        AimShape::Circle if far => RING_OUT_OF_REACH,
        AimShape::Cone => RING_CONE,
        _ => RING_CIRCLE,
    }
}

/// Where `UpdateAim` (0x00710F80) puts the aim's mark (`g_aimRing` 0x00C0679C): its visual-effect row, its centre
/// (0x00C35F80) and, a cone's, its direction (0x00C35F90).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimPlacement {
    pub row: i64,
    pub centre: Vec3,
    pub direction: Option<Vec3>,
}

/// `GameModeExplore::UpdateAim` (0x00710F80): the aim's mark, none (the ring removed, 0x007113B5) with no good aim
/// ([`aim_good`](super::aim_good)) or the creature's shape. `at` is the cursor object's position where there is one, else the pick's
/// point, else the origin (0x00711028 to 0x0071103A); `caster_at` the controlled creature's position; `reach` the
/// ability's `PrimaryRange` (ranges.gda at its `Range`), none for a script's request, which has no ability (0x0071105B,
/// 0x007110E9).
///
/// A circle is centred at `at`, out of reach (`AimRingEffect` 0x0070AB20's `far`) when its ground distance from the
/// caster (`Distance2D` 0x0067A000) is above the reach capped by `ClampReach60` (0x0069F330,
/// [`crate::game::combat::ability::MAX_RANGE`]); its direction is not set (the `Vector3::Zero` at 0x00711106 is thrown
/// away). A cone is centred at the caster, never out of reach, its direction the level one from `at` to the caster
/// (`at` given the caster's height, 0x00711138), made unit by `Vector3::Normalized` (0x00451A30): (1, 0, 0) where the
/// two are within a millimetre.
///
/// Left, as the game cannot reach them or they change nothing here: the ring removed for a cone out of reach
/// (0x00711119; the flag is set only for a circle, 0x00711061); no controlled creature or area (0x0071104E, 0x0071130C;
/// the callers, the mode's update 0x00712F90 and `EndTargeting` 0x007113F0, have both); the size, length and scale read
/// again on a remake (0x007111C5), the cells `BeginTargeting` read; when the ring is remade or moved (0x007111A0) and
/// its owner (0x00711322), which the app's effect does (`aim_ring`); `MarkAimedArea` not called with no ring already
/// (0x007113B3), when the marks are already clear.
pub fn update_aim(good: bool, shape: AimShape, at: Vec3, caster_at: Vec3, reach: Option<f32>) -> Option<AimPlacement> {
    match shape {
        _ if !good => None,
        AimShape::Creature => None,
        AimShape::Circle => {
            let far = reach.is_some_and(|r| {
                crate::game::combat::perception::distance_2d(at, caster_at)
                    > r.min(crate::game::combat::ability::MAX_RANGE) // 0x007110CF
            });
            Some(AimPlacement {
                row: aim_ring_effect(shape, far),
                centre: at,
                direction: None,
            })
        }
        AimShape::Cone => Some(AimPlacement {
            row: aim_ring_effect(shape, false),
            centre: caster_at,
            // SUBPS at 0x00711150, CALL 0x00451A30 at 0x00711159.
            direction: Some(Vec3::new(caster_at.x - at.x, caster_at.y - at.y, 0.0).normalized()),
        }),
    }
}

/// The room query for creatures reaches this past the circle's radius or the cone's length (0x00710DBE: the sphere's
/// radius + 5, the double 0x00B02CD0).
pub const AIM_QUERY_MARGIN: f32 = 5.0;

/// The aimed area as `UpdateAim` (0x00710F80) leaves it for [`mark_aimed_area`]: the shape (0x00C35F74), the circle's
/// radius or the cone's angle in degrees (0x00C35F78), the cone's length (0x00C35F7C), the centre (0x00C35F80) and the
/// direction (0x00C35F90, from the point to the caster; the cone opens along its opposite).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AimedArea {
    pub shape: AimShape,
    pub size: f32,
    pub length: f32,
    pub centre: Vec3,
    pub direction: Vec3,
}

/// `GameModeExplore::MarkAimedArea` (0x00710B90): what is inside the aimed area, the objects whose +0x42E it sets (the
/// rest it clears), for `UpdateGlow`. `good` is the aim's judgement of what is under the cursor (`AimObjectValid`
/// 0x0070F090 or `AimRecordValid` 0x0070F030, [`aim_good`](super::aim_good)); `query` the room mask of the room at the centre
/// (`CCArea::RoomAt` 0x0067B3A0, its +0x278), `None` for no room; `data` the tables a creature's slot 0x9C reads
/// (`CCCreature::PersonalSpace` 0x006A21A0, [`crate::game::combat::attack::reach::per_space_of`]).
///
/// Nothing with no good aim, or a creature's shape (0x00710BEA: the shape 0 is no good aim). Else, first, every
/// placeable of the controlled creature's area (the exe tests every object that is no creature, 0x00710C83; only a
/// placeable can glow), active or not, by its position alone (slot 0x9C is `Stub::ReturnZeroFloat` 0x0083A430 for
/// those); then the creatures of the room query about the centre (`SpatialQuerySphere` 0x00686F70, the radius or length
/// and [`AIM_QUERY_MARGIN`]), by their personal space, interactive (+0x42C) and not the controlled creature. A circle
/// takes what its disc meets on the ground (`WithinRadius2D` 0x004EB340), a cone what
/// [`crate::world::objects::shapes::in_cone_2d`] takes (0x004EB3B0).
///
/// Left, as the game cannot reach them or they change nothing here: with no controlled creature's area the exe returns
/// with the old marks kept (0x00710BD1; `UpdateAim` 0x00710F80 runs only in the explore and combat modes, which have
/// one), where this marks nothing; the writes skipped where the byte already holds the value (0x00710D4F, 0x00710D61,
/// 0x00710F3E), which only spare `UpdateGlow` a call; the checked iterator's guards (0x00710E42) and a null in the
/// query's result (0x00710E74), which the tree's leaves never hold; an index past the object list (0x00710C45), bounded
/// by its own size.
pub fn mark_aimed_area(
    w: &World,
    good: bool,
    area: &AimedArea,
    query: Option<crate::world::rooms::RoomMask>,
    data: Option<&dyn Data>,
) -> Vec<u32> {
    if !good || area.shape == AimShape::Creature {
        return Vec::new();
    }
    let controlled = crate::game::party::selection::controlled(w.party_state());
    let Some(home) = w.place(controlled).map(|o| o.area) else {
        return Vec::new();
    };
    let hit = |o: &crate::world::state::object::place::Place, radius: f32| match area.shape {
        AimShape::Cone => crate::world::objects::shapes::in_cone_2d(
            o.position,
            radius,
            area.centre,
            -area.direction,
            area.size,
            area.length,
        ),
        _ => crate::math::Vec2::new(o.position.x, o.position.y).within_radius(
            radius,
            crate::math::Vec2::new(area.centre.x, area.centre.y),
            area.size,
        ),
    };
    // Pass 1 (0x00710C40): the area's objects that are no creature (0x00710C83); of those only a placeable ever glows
    // (`UpdateGlow` 0x006965E0: slot 0x19C answers false for every other kind).
    let ecs = w.ecs();
    let mut inside: Vec<u32> = ecs
        .resource::<Objects>()
        .iter()
        .filter_map(|(id, entity)| {
            let object = ecs.get::<Object>(entity)?;
            let place = ecs.get::<Place>(entity)?;
            (object.kind == ObjectType::Placeable && place.area == home && hit(place, 0.0)).then_some(id)
        })
        .collect();
    // Pass 2 (0x00710DD7 to 0x00710F55): the room query's creatures.
    let reach = match area.shape {
        AimShape::Cone => area.length,
        _ => area.size,
    } + AIM_QUERY_MARGIN;
    let queried = query.map_or_else(Vec::new, |q| {
        crate::world::area::creature_tree::creatures_near(w, home, q, area.centre, reach)
    });
    for id in queried {
        let (Some(_), Some(place), Some(model)) = (w.get(id), w.place(id), w.model_state(id)) else {
            continue;
        };
        let interactive = w.standing(id).is_some_and(crate::world::interact::interactive);
        if id != controlled
            && interactive
            && hit(
                place,
                crate::game::combat::attack::reach::per_space_of(
                    data.unwrap_or(&crate::game::NoTables),
                    model.appearance,
                ),
            )
            && !inside.contains(&id)
        {
            inside.push(id);
        }
    }
    inside
}

#[cfg(test)]
#[path = "area_tests.rs"]
mod tests;
