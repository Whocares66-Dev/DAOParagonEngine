//! The wait (sub-action 36, `CSSubActionHandler::Wait` 0x007A20C0): a command's step that holds the list behind it for
//! a time.
//!
//! For the game: a scripted Wait and the delay before a Sheathing's draw (the exe's group move waits with it too, which
//! the body's state carries here: `Carrying::start_at`). In order: its first run takes its milliseconds as its length
//! (the runner counted none of that step against a length of 0), then each run answers done once the owner's later
//! steps have filled the length (the runner counts them, `RunCurrentCommand` 0x0073CB60), and fails with -1 for an
//! owner that is dead.

use crate::game::carry_out::step::{CommandHost, StepCx, announce};
use crate::game::carry_out::sub_actions::{Answer, Entry};
use crate::game::combat::attack::FAILED;
use crate::world::World;

/// One run of a wait of `ms` milliseconds (`CSSubActionHandler::Wait` 0x007A20C0): a length of 0 takes `ms` (its data's
/// int 0); an owner `ForScript_IsDead` names fails it with -1; it is done once nothing is left of its length
/// (`SubAction::RemainingMs` 0x007A1AE0 below 1). A wait that is its command's last step plays the pause as it ends
/// (departure: the exe's wait plays nothing; the body's carrier played it at a Wait command's end before the list, and
/// the pause stands until the body is told otherwise).
pub(super) fn wait<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, entry: &mut Entry, ms: i32) -> Answer {
    let answer = wait_answer(cx.game.world, cx.object, entry, ms);
    if answer != Answer::Done {
        return answer;
    }
    let last = cx
        .game
        .world
        .orders(cx.object)
        .is_some_and(|o| o.sub_actions.entries().is_empty());
    if last {
        let (object, now) = (cx.object, cx.now);
        announce(host, format!("{now:.2} s: object {object} completes its command"));
    }
    Answer::Done
}

/// The wait's rule itself, for any owner (`CSSubActionHandler::Wait` 0x007A20C0): its length taken from `ms` where it
/// has none, -1 for an owner `ForScript_IsDead` names, done once nothing is left of its length.
pub(super) fn wait_answer(world: &World, object: u32, entry: &mut Entry, ms: i32) -> Answer {
    if entry.length_ms == 0 {
        entry.length_ms = ms;
    }
    if world.is_dead(object) {
        return Answer::Failed(FAILED);
    }
    if entry.remaining_ms() >= 1 {
        Answer::GoingOn
    } else {
        Answer::Done
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;
    use crate::world::state::object::ObjectType;

    /// `CSSubActionHandler::Wait` (0x007A20C0) calls `CCObject::ForScript_IsDead` (0x00695300), so a dead placeable
    /// fails with -1 while a living placeable counts down normally.
    #[test]
    fn wait_fails_for_dead_placeable_and_runs_for_living_placeable() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        let mut entry = Entry::wait(500);
        assert_eq!(wait_answer(&w, p, &mut entry, 500), Answer::Failed(FAILED));
        w.placeable_mut(p).unwrap().durability.health = 10;
        let mut entry = Entry::wait(500);
        assert_eq!(wait_answer(&w, p, &mut entry, 500), Answer::GoingOn);
        entry.spent_ms = 500;
        assert_eq!(wait_answer(&w, p, &mut entry, 500), Answer::Done);
    }
}
