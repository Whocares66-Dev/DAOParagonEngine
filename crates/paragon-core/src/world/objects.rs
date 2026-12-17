//! Script functions of objects in space and of their kinds (dev/plan.md, workstream 3): place,
//! facing and orientation, objects by tag, team, area and shape, creating and destroying them,
//! names and tags; placeables, traps and areas of effect; the plot actions control; plots'
//! summaries; conversations; locals of type resource, location, player and item property; the
//! data tables' rows.
//!
//! An object's and a location's facing is kept as the engine angle, in degrees: its direction in the game's axes (z up,
//! y north) is (-sin, cos), 0 along +y (`Vector::FromAngle` 0x004EAE30, `ToAngle` 0x004EE570). The script's facing
//! (script.ldf's DIRECTION_*: south 0, west 90, north 180, east 270) is 180 minus it, which `GetFacing`, `SetFacing`,
//! `Location` and their kin map at the boundary ([`crate::game::commands::mirror_facing`], DAOLib
//! dev/script_commands/posorient.md).
//!
//! `CCObject`, the base of every object, is held as [`crate::world::state::object::Object`] and these modules; its
//! functions by address:
//! - `GetNameText` 0x00640310: Object.name.text.clone().unwrap() (SetName/GetName).
//! - `SetOrientation` 0x00694CE0: Object.facing in degrees, vector (-sin, cos) (objects.rs head, commands/interact.rs).
//! - `CreateAnimBase` 0x00694DB0: host model/animation set; cited scripting/commands/combat/creature_state.rs.
//! - `OnAnimationEvent` 0x00694EE0: the clip-event ids dispatch (9, 10, 11, 13, 16, 33, 38): the host raises them, core
//!   consumes by id (swing.rs, cast.rs, end_shared.rs, anim_event_vfx_instant).
//! - `GetAppliedFade` 0x00695140: party::scene_alpha.
//! - `GetObjectById` 0x00695C80: World::get.
//! - `GetArea` 0x00695CD0: Object.area.
//! - `ApplyCameraShake` 0x00695FE0: `CameraShake::apply_camera_shake_params`, on the shakes the world tells the host
//!   (CameraShakeApplied).
//! - `ReplayEffectAnimation` 0x006964D0: effects/animation.rs: the top effect's row, TransitionTo up to five times to a
//!   loop.
//! - `MoveLinkedObjects` 0x006969F0: aoe.rs move_linked_objects (every frame's diff, creatures_moved); the jump's carry
//!   is carry_attached.
//! - `RunScriptWithEvent` 0x00697310: scripting/events.rs dispatch: the event parked while the script runs.
//! - `FindEventEntry` 0x00697350: World::listen/unlisten (a flat list in registration order).
//! - `OnPositionChanged` 0x00697AE0: MoveLinkedObjects done; ResortObjectByX is CCArea's (the World batch); the model
//!   position is the host's.
//! - `UnregisterEventListener` 0x006983A0: World::unlisten.
//! - `RemoveAttachedObject` 0x006983D0: the AoE's owner link is its only attachment (aoe.rs); the list is derived.
//! - `GetProjectileQueue` 0x006984F0: end_shared.rs LoadedShots (the object's projectile queue: a creature's, and a
//!   shooting placeable's, placeables.rs).
//! - `AddAttachedObject` 0x00698C70: aoe.rs (AoeData.owner, attach 0x007E64D0).
//! - `SetSceneControlled` 0x00698E50: party.rs scene_controlled_list: the list derived, an active creature or placeable
//!   with its model loaded.
//! - `CCObject (ctor)` 0x00699670: Object defaults (facing 0, active, interactive 1, destroyable, team -1, interaction
//!   radius 0); the group id default -1 is not kept (see report).
//! - `SetFacingAngle` 0x00699EB0: Object.facing in degrees; the vector (sin(-a), cos(-a), 0).
//! - `ForScript_SetLocName` 0x00699F80: Object.name.text.clone().unwrap().
//! - `SetAILevel` 0x00699FC0: `AiLevel::level` (ai_level::ccobject_set_ai_level).
//! - `ForScript_SetPlot` 0x00699FD0: `Protection::plot`.
//! - `ForScript_Engine_SetImmortal` 0x00699FE0: `Protection::immortal`.
//! - `ForScript_SetGroupId` 0x00699FF0: `Allegiance::group`.
//! - `GetObjectInteractive` 0x0069A020: `Interaction::interactive`, on as made.
//! - `GetStrikePoint` 0x0069A090: Object.position (base: the position), combat/melee_ring.rs striking_point's
//!   fallthrough.
//! - `MeleeRingSpot` 0x0069A0E0: [`melee_ring_spot`] (base: the position, +0x120..+0x12C), the use approach's spot
//!   (carry_out/step.rs).
//! - `DispatchAnimationEvents` 0x0069A600: party.rs Scene / swing.rs (cited).
//! - `GetPreviousCommand` 0x0073C5E0: Object.previous (commands/queue.rs).
//! - `GetCommandByIndex` 0x0073C6D0: scripting/commands/creature_commands/command_queue.rs 536 over the queue.
//! - `ForScript_RemoveCommandByIndex` 0x0073CA90: scripting/commands/creature_commands/command_queue.rs 535.
//! - `SetCurrentCommand` 0x0073CB20: Object.previous set by the command's end (commands/queue.rs).

use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::place::Place;
use crate::world::state::object::{Object, ObjectType};

pub mod create;
pub mod door;
pub mod placeable;
pub mod placeables;
pub mod plot_actions;
pub mod script_commands;
pub mod shapes;
pub mod sound;
pub mod trigger;
pub mod walk_patch;
pub mod waypoint;

pub mod scene;
#[cfg(test)]
mod tests;

/// What an object's `GetHeight(0)` (slot 0x1B0) answers: how far above its place `CCObject::UpdateRoom` (0x00695D70,
/// the call at 0x00695DA5) starts the ray that finds its room. By class:
/// - a creature (`CCCreature::GetHeight` 0x006A1A30): its appearance's height (`[+0x7B0]+0x64`, 0x006A1A6B), which
///   `CAppearance::SizeFromAprBase` (0x00748A40) stored from its apr_base row: `Height`, or `Height_F` where the
///   appearance's gender byte +0x50 was 2 at that call (0x00748A7C), 1.8 where the row has none (the float at
///   0x00AFEBA0); a later change of gender alone keeps it ([`crate::world::creature::appearance::height`]). The
///   appearance object is made with the creature (`InitMembers` 0x006B4114) and the argument is 0 here, so the head
///   node's height and the 1.75 after it (0x006A1A82 onward) are not reached from this call;
/// - a placeable (`CCPlaceable::GetHeight` 0x00750F80): its +0x6C8, `GetModelTopHeight` (0x0074CC80) as its model
///   loaded: the placeable_types (table 93, 0x0074CCC6) `Height` where it has a model (0x0074CCA1) and the row gives a
///   non-zero one ([`placeables::model_top_height`]), else the top of its model's box placed where it stands
///   (`GetWorldBoundingBoxCorners` 0x00543010 over the bounds `ObjectBlueprint::Instantiate` 0x00568590 gives it,
///   [`Data::model_box`] of the model it loads, [`crate::world::doors::loaded_model_name`]: a decayed body bag's is
///   its creature's corpse model). Computed here as asked from what the exe stores at the model's load; a placeable's place and
///   model do not change after (inferred for one a script moves). The blend tree `OnModelReady` adds first
///   (`ExpandObjectBounds` 0x00566410 grows the bounds by its box) is not read;
/// - any other object (`CCObject::GetHeight` 0x0069A030): 0.
///
/// Component-ref form of [`get_height`].
pub fn object_height(
    data: &dyn Data,
    object: &Object,
    place: Option<&Place>,
    model: Option<&crate::world::state::object::model_state::ModelState>,
    creature: Option<&crate::game::combat::CreatureData>,
    placeable: Option<&crate::world::objects::placeable::Placeable>,
    has_model: bool,
) -> f32 {
    let (Some(place), Some(model)) = (place, model) else {
        return 0.0;
    };
    match object.kind {
        ObjectType::Creature => crate::world::creature::appearance::creature_height(data, creature, Some(model)),
        // A decayed bag's corpse model is drawn whatever its type names (`InitBodyBagFromCreature` 0x007526F0).
        ObjectType::Placeable if has_model || placeable.is_some_and(|p| p.container.decayed_appearance().is_some()) => {
            // 0x0074CCC6 `PUSH 0x5d`: placeable_types.
            let table = crate::tables::placeable_types::height(data, model.appearance);
            // The corners in `GetWorldBoundingBoxCorners`' order (0x00543010): c0 the box's max, c6 its min.
            let loaded = crate::world::doors::loaded_model_name(data, model.appearance, placeable);
            let corners = loaded.and_then(|m| data.model_box(&m)).map(|[lo, hi]| {
                let placed = crate::math::Mat4::from_quaternion_translation(place.rotation, place.position);
                let corner = |x: bool, y: bool, z: bool| {
                    let at = |high: bool, l: f32, h: f32| if high { h } else { l };
                    placed.multiply_vector4([at(x, lo.x, hi.x), at(y, lo.y, hi.y), at(z, lo.z, hi.z), 1.0])[2]
                };
                let (t, f) = (true, false);
                [
                    corner(t, t, t),
                    corner(t, f, t),
                    corner(f, f, t),
                    corner(f, t, t),
                    corner(t, t, f),
                    corner(t, f, f),
                    corner(f, f, f),
                    corner(f, t, f),
                ]
            });
            placeables::model_top_height(table, corners, place.position.z)
        }
        _ => 0.0,
    }
}

/// `has_model` is whether the host built the object's model.
pub fn get_height(world: &World, data: &dyn Data, id: u32, has_model: bool) -> f32 {
    let Some(object) = world.get(id) else {
        return 0.0;
    };
    object_height(
        data,
        object,
        world.place(id),
        world.model_state(id),
        world.creature(id),
        world.placeable(id),
        has_model,
    )
}

/// `CCObject::MeleeRingSpot` (0x0069A0E0, slot 0x98): the base answer of where an asker stands at `target`, kept by
/// every class but the creature (`CCCreature::MeleeRingSpot` 0x006A8EE0,
/// [`crate::game::combat::melee_ring::melee_ring_place`]) and the placeable (`CCPlaceable::MeleeRingSpot` 0x0074F240,
/// the use spot): the object's own position, the 16 bytes at +0x120 copied whole (0x0069A0E9 `MOVAPS`), and always
/// found (0x0069A0F3 `MOV AL, 0x1`), whoever asks and whatever the other arguments. None for a creature or a placeable,
/// whose own slot answers.
///
/// Left: the fourth float of the copy (+0x12C, the position vector's padding), which no caller reads, Paragon's
/// position being three floats; and the re-ask of `ApproachMelee` after a barred path (0x007AA81E, the 5th argument 1),
/// which only a target that is the walker's path blocker gets, and that is a placeable (`CCCreature::PathBlocker`
/// 0x006A7E10).
pub fn melee_ring_spot(target: &Object, place: &Place) -> Option<Vec3> {
    match target.kind {
        ObjectType::Creature | ObjectType::Placeable => None,
        _ => Some(place.position),
    }
}

/// `CCCreature::GetHeight` (0x006A1A30, slot 0x1B0) whole, for a host that has the parts at hand: the appearance
/// object's height (`[+0x7B0]+0x64`, 0x006A1A6B; `appearance` none where +0x7B0 is null) where it has one and
/// `use_appearance` is false (0x006A1A63, 0x006A1A69); else the `head` node's z over the model's own (`head`: the
/// node's world place, slot 8 at 0x006A1B21, less the model's, slot 0x34's +8 at 0x006A1B39), or
/// [`crate::game::combat::attack::line_of_sight::DEFAULT_HEAD`] where there is no model, no animation base or no such
/// node (0x006A1A8F, 0x006A1A9D, 0x006A1AAE, 0x006A1AF6). [`get_height`] is the argument 0 with the appearance always
/// made, [`crate::game::combat::attack::line_of_sight::head_height`] the argument 1.
pub fn creature_get_height(appearance: Option<f32>, use_appearance: bool, head: Option<f32>) -> f32 {
    match appearance {
        Some(height) if !use_appearance => height,
        _ => head.unwrap_or(crate::game::combat::attack::line_of_sight::DEFAULT_HEAD),
    }
}

/// [`creature_get_height`] as the camera's `UpdateTargetHeight` (0x007EEA70) asks it of the followed creature: the
/// argument is whether the creature is on the follow list (`on_list`: the controller's +0x30, `SetObjectFollowed`
/// 0x007EED00, core's `Interface::camera_followed`). The creature has an appearance object where its apr_base row
/// (`appearance`, 0 with no creature drawn) is above 0; its height is the one its sizing stored (`sized`,
/// [`crate::world::creature::appearance::size_from_apr_base`]), else `apr_height` (its row's, never sized). `head` (the
/// `head` node's height over its model) is asked only where the appearance's is not taken.
pub fn followed_height(
    on_list: bool,
    appearance: i32,
    sized: Option<f32>,
    apr_height: impl FnOnce() -> f32,
    head: impl FnOnce() -> Option<f32>,
) -> f32 {
    let appearance = (appearance > 0 && !on_list).then(|| sized.unwrap_or_else(apr_height));
    let head = if appearance.is_some() { None } else { head() };
    creature_get_height(appearance, on_list, head)
}
