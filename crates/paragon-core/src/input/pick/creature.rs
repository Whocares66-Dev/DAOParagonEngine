use super::selection::Verdict;

/// What `GameModeExplore::PickUnderCursor` (0x0070EAA0) makes of a creature it meets, by its body or its selection
/// actor (after the fade and +0x23C tests, the caller's):
///
/// - passed over when its slot 0x190 (`CCCreature::IsPickable` 0x006BA810, the call at 0x0070EC18) answers false;
/// - passed over when it is the creature the pick skips (`skips`: [`crate::gui::system::pick_skips`], 0x0070EC41 to
///   0x0070EC88);
/// - passed over when it is dead (slot 0x1D0 answers 1, 0x0070EC9A) with no lootable body bag
///   (`CCCreature::HasLootableBodyBag` 0x006AB100, `has_lootable_body_bag`);
/// - passed over when the aim takes the ground (`aim_target_type`, `GameModeExplore::GetAimTargetType` 0x0070ABE0: the
///   aimed ability's TargetType or a script request's mask, 0 with no aim; its ground bit, `TEST AL, 0x20` at
///   0x0070ECB4) and `GameModeExplore::ValidTarget` (0x0070D550) refuses the creature: the ray goes on to the ground
///   behind it;
/// - else as its slot 0x194 answers (`CCObject::GetObjectInteractive` 0x0069A020, the entry of the creature's vtable
///   0x00B10484: its interactive byte +0x42C): taken, or the walk ended with nothing.
pub fn creature_verdict(
    w: &crate::world::World,
    id: u32,
    skips: u32,
    aim_target_type: i32,
    has_lootable_body_bag: impl FnOnce() -> bool,
) -> Verdict {
    let aims_at_ground = aim_target_type & crate::game::combat::ability::TARGET_GROUND != 0;
    if !crate::world::creature::pickable::is_pickable(w, id)
        || id == skips
        || (w.creature_dead(id) && !has_lootable_body_bag())
        || (aims_at_ground && !crate::gui::explore_targeting::valid_target(w, id, aim_target_type))
    {
        Verdict::Skip
    } else if w.standing(id).is_some_and(crate::world::interact::interactive) {
        Verdict::Take
    } else {
        Verdict::Stop
    }
}

/// What `GameModeExplore::PickUnderCursor` (0x0070EAA0) makes of an object it meets, by its kind: none by its id or
/// no standing, the walk ends with nothing; a creature as [`creature_verdict`] judges it (`has_lootable_body_bag` the
/// host's answer from the install's tables, the CALL 0x006AB100 at 0x0070ECA1); a placeable passed over unless shown in
/// its rooms and its slot 0x190 (`CCPlaceable::IsPickable` 0x00750ED0) answers true, then taken as its slot 0x194
/// (`IsUsableNow` 0x00750F90, called at 0x0070ED90) answers, a placeable in transition (+0x6CC) ending the walk with
/// nothing; any other kind ends it.
pub fn object_verdict(
    w: &crate::world::World,
    id: u32,
    skips: u32,
    aim_target_type: i32,
    has_lootable_body_bag: impl FnOnce() -> bool,
) -> Verdict {
    use crate::world::state::object::ObjectType;
    let (Some(o), Some(standing)) = (w.get(id), w.standing(id)) else {
        return Verdict::Stop;
    };
    match o.kind {
        ObjectType::Creature => creature_verdict(w, id, skips, aim_target_type, has_lootable_body_bag),
        ObjectType::Placeable
            if w.model_state(id).is_some_and(|m| m.shown_in_room)
                && crate::world::objects::placeables::is_pickable(w.placeable(id), standing) =>
        {
            if crate::world::objects::placeable::is_usable_now(w.placeable(id), standing) {
                Verdict::Take
            } else {
                Verdict::Stop
            }
        }
        ObjectType::Placeable => Verdict::Skip,
        _ => Verdict::Stop,
    }
}

#[cfg(test)]
mod tests;
