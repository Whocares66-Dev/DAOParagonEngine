use crate::world::World;
use crate::world::state::object::ObjectType;

/// What `CCCreature::UpdateInteractionMarker` reads of a creature.
#[derive(Clone, Copy, Debug, Default)]
pub struct StatsInputs {
    /// The party's target byte (+0xA10, set by `UpdateSelectedTargetMarker` 0x00712700), the hover byte (+0x42D,
    /// `SetHighlighted`) and the `force` argument (the highlight key held, 0x0070D340): the first test, 0x006A52CA to
    /// 0x006A52DA.
    pub target: bool,
    pub hover: bool,
    pub force: bool,
    /// Slot 0x6C (`CCObject::IsActive` 0x00699FA0) true and the byte +0x421 clear (0x006A52EE, 0x006A52F7).
    pub active: bool,
    /// Slot 0x1D0 (`CCCreature::IsDead` 0x006A3660) answers 0 (0x006A530D).
    pub alive: bool,
    /// Interactive (+0x42C), stealthed (+0x7F0 non-zero) and in the active party (+0x4F8), which
    /// `CCCreature::IsPickable` (0x006BA810) reads.
    pub interactive: bool,
    pub stealthed: bool,
    pub in_party: bool,
    /// Slot 0x19C (`CCCreature::CanGlow` 0x006AD200) true (0x006A532D).
    pub can_glow: bool,
    /// In the world (+0x1AC, 0x006A5345).
    pub in_world: bool,
    /// Slot 0x1A0 (`CCCreature::IsWithinCameraRange` 0x006A3E80) true (0x006A5351):
    /// [`crate::world::creature::effect_queries::within_camera_range`].
    pub camera_range: bool,
    /// `IsObjectNearCameraFocus` (0x007C4AE0) true (0x006A5362).
    pub near_focus: bool,
}

/// Squared, the 2-D distance under which `IsObjectNearCameraFocus` (0x007C4AE0) is true: the float 2500.0 at 0x00B22B0C
/// (50 m).
const NEAR_FOCUS_SQUARED: f32 = 2500.0;

/// `IsObjectNearCameraFocus` (0x007C4AE0), for `DisplayFloatyMessage` (0x00662180) and `UpdateInteractionMarker`: false
/// for an object whose visible byte (+0x1AC, [`crate::world::objects::scene::Scene::shown`]) is clear (`CMP byte
/// [obj+0x1AC], 0` 0x007C4AF0, `JZ` 0x007C4AF6), for a creature whose byte +0xCFC is clear (0x007C4B14,
/// [`crate::ai::ai_slice::SliceState::is_flagged`]), and with no area for the controlled creature (0x007C4B23) or no
/// layout (0x007C4B2D, [`crate::game::performing::LayoutOrigin`]); else whether the 2-D squared distance from the
/// layout's point to the object is under 2500 (`DistanceSquaredXY`, CALL at 0x007C4B52; a NaN is not, 0x007C4B5A).
pub fn is_object_near_camera_focus(world: &World, object: u32) -> bool {
    let Some(o) = world
        .get(object)
        .filter(|_| world.model_state(object).is_some_and(|m| m.scene.shown()))
    else {
        return false;
    };
    if o.kind == ObjectType::Creature && !world.slice().is_flagged(object) {
        return false;
    }
    if world.get(crate::game::party::player::controlled_area(world)).is_none() {
        return false;
    }
    let Some(origin) = world.layout_origin() else {
        return false;
    };
    let Some(at) = world.place(object) else {
        return false;
    };
    let (dx, dy) = (origin.x - at.position.x, origin.y - at.position.y);
    dx * dx + dy * dy < NEAR_FOCUS_SQUARED
}

/// `CCCreature::IsPickable` (0x006BA810): interactive and not stealthed, or in the party (0x006BA82F).
pub fn is_pickable(interactive: bool, stealthed: bool, in_party: bool) -> bool {
    (interactive && !stealthed) || in_party
}

/// Whether `UpdateInteractionMarker` makes the stats floaty (at 0x006A5362's fall-through) or destroys it (0x006A536D).
pub fn creature_stats_floaty(i: StatsInputs) -> bool {
    (i.target || i.hover || i.force) // 0x006A52CA, 0x006A52D3, 0x006A52DA
        && i.active // 0x006A5338
        && i.alive // 0x006A530D
        && is_pickable(i.interactive, i.stealthed, i.in_party) // 0x006A531D
        && i.can_glow // 0x006A532D
        && i.in_world // 0x006A5345
        && i.camera_range // 0x006A5351
        && i.near_focus // 0x006A5362
}

#[cfg(test)]
mod tests;
