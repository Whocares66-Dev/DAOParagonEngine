//! What a creature's body keeps for its commands between its updates: the creature's own fields its commands' steps
//! share (the blocked state `[creature+0xA40]`, the approach countdown +0xCEC), and the state of the commands not yet
//! steps of their own on the list (an animation's, a flight's, a deathblow's, an attack's: the departure
//! `crate::game::carry_out::sub_actions` names). The app's performer holds one; [`super::step_commands`] carries the
//! commands out over it.

use crate::ai::in_way::Blocked;
use crate::ai::movement::movement_controller::MovementController;
use crate::game::approach::Approach;
use crate::game::commands::{CommandData, Subaction, animation::PlayingAnimation};
use crate::game::swing::AttackState;

/// What a creature's body keeps for its commands between its updates.
#[derive(Default)]
pub struct Carrying {
    /// When what a carried command is doing ends: an animation's step, a flight's clip, a draw's clip.
    pub until: Option<f32>,
    /// Its PlayAnimation under way, stepped each time `until` is reached.
    pub animation: Option<PlayingAnimation>,
    /// When its animation's step in hand began and how many seconds it lasts, for the sub-action a save keeps of it
    /// ([`Carrying::saved_subactions`]).
    pub step: Option<(f32, f32)>,
    /// The sub-action record a load put back for its animation, whose bytes a save taken now keeps as read.
    pub kept: Option<Subaction>,
    /// Its attack command under way (the app's carrier, [`crate::game::swing::AttackHost`]).
    pub attack: Option<AttackState>,
    /// The approach countdown (+0xCEC), armed by an approach's first run where its float 5 is above 0 (`ApproachMelee`
    /// 0x007AA6A8, `ApproachRanged` 0x007AA312), ticked by the creature's own update ([`Carrying::tick_approach`]) and read
    /// by `ApproachTimedOut` (0x007A2210) for COMMAND_FAILED_TIMEOUT (-10).
    pub approach_timer: Option<Approach>,
    /// Its movement controller's blocked state, a creature in its way (`[creature+0xA40]`'s +0 and +4, 0x007A3A20): ticked
    /// each frame (0x006BB890, [`Carrying::movement_tick`]), read by its walks' move update ([`crate::ai::in_way`]).
    pub blocked: Blocked,
}

impl Carrying {
    /// The creature's movement tick (`CCCreature::UpdateMovement` 0x006BB890, slot 0x160's, the living's) of `ms` whole
    /// milliseconds: its blocked state counted down ([`Blocked::tick`]). A wait for a creature in its way with time left drops a
    /// walk under way (0x006A2A20: the path's data zeroed, the movement state 0), the creature standing where it is; the walk
    /// keeps its goal for the search after (its vector 1, `crate::game::carry_out::Walk::goal`). Whether it dropped one: the
    /// pause is to play.
    pub fn movement_tick<N>(&mut self, walker: &mut MovementController<N>, ms: i32) -> bool {
        if !(self.blocked.tick(ms) && walker.next < walker.path.len()) {
            return false;
        }
        // `CALL 0x006a2a20` at 0x006BB8E7: the walk dropped, no stop asked (state 0, not `RequestStop`'s 3) and no stamp placed.
        walker.drop_walk();
        true
    }

    /// A timed command the scripts cleared (ClearAllCommands) stops where it is, its command gone or an ability begun in its
    /// place: what it was doing let go, the walker's turn too, and the walker stopped. Whether an animation was under way;
    /// none where it was doing nothing timed.
    pub fn stop_cleared<N>(&mut self, walker: &mut MovementController<N>) -> Option<bool> {
        self.until?;
        let animating = self.animation.is_some();
        self.until = None;
        self.animation = None;
        walker.turning = None;
        walker.stop_movement(true);
        Some(animating)
    }

    /// `CCCreature::TickApproachTimer` (0x006A2D10) by the update's `update_ms`: the countdown of the approach under way, an
    /// attack's or a walk's.
    pub fn tick_approach(&mut self, update_ms: f32) {
        if let Some(attack) = self.attack.as_mut() {
            attack.approach.tick_in_update(update_ms);
        }
        if let Some(timer) = self.approach_timer.as_mut() {
            timer.tick_in_update(update_ms);
        }
    }

    /// `ApproachTimedOut` (0x007A2210) of a walk's approach: its countdown armed and run out.
    pub fn approach_timed_out(&mut self) -> bool {
        self.approach_timer.as_mut().is_some_and(Approach::timed_out)
    }

    /// The sub-actions a save keeps of `command`, the one this carries out (`SubAction::Write` 0x00743C70): the animation
    /// as [`super::live_subactions`] says it in the save's layout ([`CommandData::to_saved`]).
    pub fn saved_subactions(&self, command: &CommandData, now: f32) -> Option<Vec<Subaction>> {
        let animating = self.animation.as_ref().zip(self.step);
        super::live_subactions(command, self.until, animating, self.kept.as_ref(), now, &|c| {
            c.to_saved().data
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::carry_out::{Resume, resume_of};
    use crate::game::commands::PLAY_ANIMATION;
    use crate::math::Vec3;

    /// The save's layout feeds `live_subactions` (SubAction::Write 0x00743C70): an animation under way is kept with the
    /// animation now playing and its phase, and `resume_of` reads it back.
    #[test]
    fn an_animation_under_way_is_kept_in_the_saves_layout() {
        let play = CommandData {
            kind: PLAY_ANIMATION,
            ints: vec![5, 1, 0, 1],
            ..CommandData::default()
        };
        let carrying = Carrying {
            until: Some(13.0),
            animation: Some(PlayingAnimation::resumed(&play, 9, 2)),
            step: Some((11.0, 2.0)),
            ..Carrying::default()
        };
        let subs = carrying.saved_subactions(&play, 12.25).expect("an animation is kept");
        assert_eq!((subs[0].ints[0], subs[0].ints[3]), (9, 2));
        assert!(subs[0].flags[0]);
        assert!(matches!(
            resume_of(&play, &subs),
            Resume::Animation {
                animation: 9,
                phase: 2,
                ..
            }
        ));
    }

    /// `CCCreature::UpdateMovement` (0x006BB890): a wait for a creature in its way with time left calls `DropWalk` (0x006A2A20
    /// at 0x006BB8E7): the walker stands at once in state 0 with no stop clip and no stamp. A wait whose time has run out
    /// drops nothing.
    #[test]
    fn a_wait_with_time_left_drops_the_walk_0x006a2a20() {
        let goal = Vec3::new(2.0, 0.0, 0.0);
        let walking = || MovementController::<()> {
            motion: crate::ai::movement::Motion::Moving,
            speed: 1.5,
            path: vec![Vec3::ZERO, Vec3::X, goal],
            next: 1,
            ..Default::default()
        };
        let mut carrying = Carrying {
            blocked: Blocked::Waiting(100),
            ..Carrying::default()
        };
        let mut walker = walking();
        assert!(carrying.movement_tick(&mut walker, 16));
        assert_eq!(walker.motion, crate::ai::movement::Motion::Idle);
        assert!(walker.path.is_empty());
        assert_eq!(walker.speed, 0.0);
        assert!(!walker.stop_pending, "no stop clip");
        assert!(!walker.obstacle_due, "no stamp");

        let mut run_out = Carrying {
            blocked: Blocked::Waiting(0),
            ..Carrying::default()
        };
        let mut walker = walking();
        assert!(!run_out.movement_tick(&mut walker, 16));
        assert_eq!(walker.motion, crate::ai::movement::Motion::Moving);
        assert_eq!(walker.path.len(), 3);
    }
}
