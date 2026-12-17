//! Actor placement, links, and appearance actions.

use crate::game::combat::is_creature;
use crate::math::{Quat, Vec3};
use crate::world::state::activity::Activity;
use crate::world::state::object::ObjectType;

/// Part of `ActionJumpToPlace::OnBind` (0x007CD3C0): once per action after its actor is bound, the jump is made at once
/// (`Update(0, 0)`) when the action starts at or before 0, so the actor stands there before the first step.
pub fn jump_applies_at_bind(start: f32) -> bool {
    start <= 0.0
}

/// `ActionPlayAnimation::UndoAppliedGad` (0x007D10B0): a clip's last direct step (`applied`: the delta and the turn
/// `ApplyGadStep` 0x007D92E0 kept at +0x90 and +0xA0) given back: the actor's place less the delta, its orientation
/// times the conjugate of the turn it multiplied in (`cur x conj(applied)`); then the record is reset
/// (`ResetAppliedGad` CALL 0x007D113E). None for a clip with ExtendGad (the file's byte at +0x82, 0x007D10D5), whose
/// direct steps before its end stay. The function also asks PlayGad (+0x80, 0x007D10C3) and BlendGad (+0x81,
/// 0x007D10CC); a record is only ever made by the direct step of a clip with PlayGad and without BlendGad (a blended
/// one goes to the blend list), and one never made is the reset's zero delta and identity, which gives nothing back: so
/// ExtendGad alone decides.
pub fn undo_applied_gad(
    extend_gad: bool,
    applied: (Vec3, Quat),
    local_position: Vec3,
    local_orientation: Quat,
) -> Option<(Vec3, Quat)> {
    if extend_gad {
        return None;
    }
    let (delta, turn) = applied;
    Some((local_position - delta, local_orientation * turn.conjugate()))
}

/// `ActionSnapToWalkmesh::Update` (0x007DCD50): where the actor's world position, snapped to the walkmesh, differs from
/// where it is, both its base place (+0x90) and its current stage-local place move by that difference. `snapped` is the
/// snapped world position or none where the snap failed; answers the new (base, local) places.
pub fn snap_to_walkmesh(world: Vec3, snapped: Option<Vec3>, base: Vec3, local: Vec3) -> Option<(Vec3, Vec3)> {
    let s = snapped?;
    let d = s - world;
    Some((base + d, local + d))
}

/// `ActionLinkToActor::Update` (0x007D3CF0), the offset of a link that uses one (UseOffset, +0x30): the linked actor's
/// stage-local place less its origin's (`CutsceneActorOriginPos`, actor +0xE0), turned by the inverse of its origin's
/// orientation (+0xF0), and its stage-local orientation turned the same way (`conj(origin) x local`). It is the offset
/// `Object::AttachToObjectNode` (0x0054D860) is given, which `ObjectAttachDependency::Update` (0x00568DB0) puts at the
/// node's place plus the node's turn of the translation, the node's orientation times the rotation. Without UseOffset
/// the link has no offset: the model sits on its node.
pub fn link_offset(
    local_position: Vec3,
    local_orientation: Quat,
    origin_position: Vec3,
    origin_orientation: Quat,
) -> (Vec3, Quat) {
    let inverse = origin_orientation.conjugate();
    (
        inverse.rotate(local_position - origin_position),
        inverse * local_orientation,
    )
}

/// Whether a link is attached at a local time (`ActionLinkToActor::Update` 0x007D3CF0, `ActionLinkToActor::Unlink`
/// 0x007D1150): every live update attaches the model, and the update with `stop - start <= tLocal` detaches it again
/// (0x007D4015), so it is seen only on the frames before its length. Reset and the destructor detach too.
pub fn link_attached(start: f32, stop: f32, t_local: f32) -> bool {
    t_local < stop - start
}

/// `EC::Cutscene::Actor::ActionChangeVisibility::Reset` (0x007D44D0), run by the action's destructor (0x007DBAE0): the
/// visibility its actor is set back to (`Actor::SetVisible` 0x007D4220). With a creature mapped (`GetMappedCreature`
/// 0x007CDD10: the actor's object id through `GetCreatureById` 0x005D58C0, which answers none for an object that is no
/// creature) it is the creature's `IsActive` (slot 0x6C of the holder at +0x70, CALL at 0x007D44E7,
/// `CCObject::IsActive` 0x00699FA0: active with no deactivation pending); with none it is visible (`PUSH 0x1` at
/// 0x007D44F7).
///
/// `GetMappedCreature`'s own tests, an id of -1 (0x007CDD16) and no client app (0x007CDD21), are `object` being none:
/// an actor bound to nothing has no id, and the app exists while a cut plays.
pub fn action_change_visibility_reset(world: &crate::world::World, object: Option<u32>) -> bool {
    let kind = object.and_then(|id| world.get(id)).map(|o| o.kind);
    visibility_at_reset(kind, object.and_then(|id| world.activity(id)))
}

/// The reset visibility from the mapped object's kind and activity.
pub fn visibility_at_reset(kind: Option<ObjectType>, activity: Option<&Activity>) -> bool {
    kind != Some(ObjectType::Creature) || activity.is_some_and(Activity::is_active)
}

/// What a SetGore action's level is put on ([`action_set_gore_update`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GoreTaker {
    /// The mapped creature's appearance, through `CAppearance::SetGore` (0x00747C40, [`crate::world::World::set_gore`]:
    /// within 0 and 1), which its model then draws as `CCCreature::ApplyGoreLevel` (0x006B73C0) reads it back: 0 with
    /// the `ShowGore` option off ([`crate::world::creature::gore::threshold`]).
    Appearance(u32),
    /// The actor's own model, through `SetModelGoreThreshold` (0x006B1BC0): the level as given, unclamped, and whatever
    /// the `ShowGore` option says, for no appearance's getter is asked.
    Model,
}

/// `EC::Cutscene::Actor::ActionSetGore::Update` (0x007CFCA0), every live update: what takes the action's level (its
/// +0x28). With a creature mapped (`GetMappedCreature` 0x007CDD10: the actor's object id through `GetCreatureById`
/// 0x005D58C0, none for an object that is no creature) it is that creature's appearance (the CALLs at 0x007CFCC3 and
/// 0x007CFCD1). With none (the JZ at 0x007CFCB0) it is the model `Actor::GetEntity` (0x007CF410, at 0x007CFCDE) gives,
/// where it gives one (the JZ at 0x007CFCE5). For an actor with an object id that is the same lookup again, so none;
/// for one with no id it is the figure at the actor's +0x1E0, which `Actor::Bind` (0x007E36B0) assembles from the
/// creature template only for an actor that names no model (the name's length at +0x3C zero, 0x007E3889, and the
/// template's at +0x1D8 not, 0x007E3902): an actor that names a model has the bare model at +0x154 instead (0x007E38B5,
/// 0x007E38F7), which `GetEntity` does not answer, and takes no gore. The host puts the level on the figure it drew for
/// the actor, if it drew one (the template's model not made leaves +0x1E0 null, 0x007E3947).
///
/// Left: the creature with no appearance (+0x7B0 null, the JZ at 0x007CFCBA), whose model would take the level
/// straight: every creature of the world has its appearance's gore ([`crate::world::World::set_gore`]).
pub fn action_set_gore_update(
    world: &crate::world::World,
    object: Option<u32>,
    model: &str,
    creature: &str,
) -> Option<GoreTaker> {
    match object {
        Some(object) => is_creature(world, object).then_some(GoreTaker::Appearance(object)),
        None => (model.is_empty() && !creature.is_empty()).then_some(GoreTaker::Model),
    }
}
