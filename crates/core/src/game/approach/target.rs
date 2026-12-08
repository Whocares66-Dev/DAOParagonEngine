use crate::world::World;

/// Part of `ApproachTargetValid`: ApproachTargetValid (0x007A59C0) answering false for an existing target: dead and not
/// allowed (flag 13), or in another area than the walker's (+0x254 differing, 0x007A59F2), or the creature itself with
/// no away distance (float 4). The exe tests it on every update of the approach.
pub fn target_gone(dead: bool, allow_dead: bool, other_area: bool, itself: bool, away: f32) -> bool {
    (dead && !allow_dead) || other_area || (itself && away == 0.0)
}

/// `ApproachTargetValid` (0x007A59C0)'s two tests that are not of the target's life, for an approach with no away
/// distance, as an attack's and an ability's are (`ApproachMelee` 0x007AA560 passes 0.0 itself; `AttackStart`
/// 0x00742FD0 and `UseAbilityStart` 0x00743F50 set no float 4 on sub-action 15's data): whether the target, being
/// there, is in another area than the walker (the area ids compared at 0x007A59F2) or is the walker itself. Either ends
/// the approach with COMMAND_FAILED_TARGET_DESTROYED (-7), on whichever run finds it.
pub(crate) fn elsewhere_or_itself(world: &World, walker: u32, target: u32) -> bool {
    world.place(target).is_some_and(|t| {
        target_gone(
            false,
            false,
            Some(t.area) != world.place(walker).map(|o| o.area),
            target == walker,
            0.0,
        )
    })
}

/// `CSSubActionHandler::SetApproachGoal` (0x007A6CA0)'s branch: whether the goal is `ChooseAwayGoal`'s (0x007A5450,
/// [`crate::game::approach::away_goal::flee_goal`]) at `away` (float 4) from the target rather than
/// `PlainApproachGoal`'s (0x007A31C0, [`crate::ai::move_update::plain_goal`]) about vector 1. Any float 4 but 0 asks
/// the away goal, a NaN too (`FUCOM` unordered, `TEST AH, 0x44; JP` at 0x007A6D12). A goal found, either way, is vector
/// 1 and sets flag 3 (0x007A6D77, 0x007A6D82); an away goal not found writes neither and answers 0 (0x007A6D6C).
pub(crate) fn asks_away_goal(away: f32) -> bool {
    away != 0.0
}
