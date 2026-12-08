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

#[cfg(test)]
mod tests;
