//! A creature's command as it is carried out: what its sub-actions keep between the creature's updates (the data of the
//! sub-actions `CSSubActionHandler`'s handlers read and write on each run, and the creature's own fields they share: the
//! blocked state `[creature+0xA40]`, the approach countdown +0xCEC). The app's performer holds one; [`super::step_commands`]
//! carries the command out over it.

use super::search::{Growing, Searching};
use crate::ai::in_way::Blocked;
use crate::ai::movement::movement_controller::MovementController;
use crate::ai::multi_move::Points;
use crate::game::approach::{Approach, Band};
use crate::game::commands::interact::Interacting;
use crate::game::swing::AttackState;
use crate::game::{
    combat::melee_ring::Stall,
    commands::{CommandData, MOVE_TO_POINTS, Subaction, animation::PlayingAnimation},
};
use crate::math::{Vec2, Vec3};

/// A walk to a placeable's use spot under way (ApproachMelee 0x007AA560, sub-action 4): the placeable, the spot (its floor the
/// grid cell's height, for slot 33's arrival 0x0074D0A0), and whether a use follows the arrival (sub-action 21,
/// CommandUseObject's; a move to the placeable, `MoveToObjectStart` 0x00746F00, adds sub-action 4 alone and ends with the walk).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Using {
    pub target: u32,
    pub spot: Vec3,
    pub uses: bool,
    /// The user's personal space, the spot's asks' (float 3).
    pub personal_space: f32,
    /// What is left until the spot is asked again (int 3, [`crate::game::approach::use_spot_due`]).
    pub renew_ms: i32,
    /// The target's place when the spot last became the goal (vector 3).
    pub seen: Vec2,
}

/// A walk to a creature that follows it (ApproachRanged 0x007AA200, sub-action 15: a MoveToObject, a talk): on every run after
/// the first it tests the target (ApproachTargetValid 0x007A59C0, -7) and chooses the goal again where the target has moved
/// (ApproachGoalMoved 0x007A50F0), vectors 0 and 3 the target's place then.
#[derive(Clone, Copy, Debug)]
pub struct Follow {
    /// The command it belongs to: a walk outlives no command.
    pub command: u64,
    pub target: u32,
    /// The target's place when the goal was last chosen (vector 3).
    pub seen: Vec2,
    /// Floats 0 and 1 of the move (the most and the least), as given.
    pub range: (f32, f32),
    /// The command's flag 13: a dead target is valid.
    pub allow_dead: bool,
}

/// A move to a location waiting out its start's delay (sub-action 36 before sub-action 14, `Commands::MoveToLocationStart`
/// 0x00745630).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StartAt {
    /// When the walk sets off, the creatures' clock in seconds.
    pub due: f32,
    /// Sub-action 14's int 2, the weapon-state mode the start asked (`GetMovementMode` 0x00745250, CALL at 0x007456FB), which
    /// its first run hands to `SetWeaponState` (0x007A9B7E).
    pub mode: i32,
}

/// What a creature's command under way keeps between its updates.
#[derive(Default)]
pub struct Carrying {
    /// When what it is doing ends: a wait's end, an animation's step, a flight's clip, a sheathing's delay.
    pub until: Option<f32>,
    /// Its PlayAnimation under way, stepped each time `until` is reached.
    pub animation: Option<PlayingAnimation>,
    /// When its animation's step in hand began and how many seconds it lasts, for the sub-action a save keeps of it
    /// ([`Carrying::saved_subactions`]).
    pub step: Option<(f32, f32)>,
    /// The sub-action record a load put back for its animation, whose bytes a save taken now keeps as read.
    pub kept: Option<Subaction>,
    /// Whether what it is doing is a move along its walker's path, done when the path is.
    pub moving: bool,
    /// Its attack command under way (the app's carrier, [`crate::game::swing::AttackHost`]).
    pub attack: Option<AttackState>,
    /// The placeable whose use spot it walks to (ApproachMelee, sub-action 4), and what follows the walk's end.
    pub using: Option<Using>,
    /// A move to an object's approach countdown (+0xCEC), only where the command's float 5 is above 0: armed at the
    /// approach's first run (`ApproachMelee` 0x007AA6A8, `ApproachRanged` 0x007AA312), ticked by the creature's own update
    /// ([`Carrying::tick_approach`]) and read by `ApproachTimedOut` (0x007A2210) for COMMAND_FAILED_TIMEOUT (-10).
    pub approach_timer: Option<Approach>,
    /// The one a start-conversation command walks to, spoken to when the walk ends.
    pub talking: Option<u32>,
    /// A talk whose first step has run (`super::talk_waits`, sub-action 12's flag 0, 0x007A3700): spoken on the next.
    pub talk_due: Option<u32>,
    /// A conversation's walk to the spot before its target: the place it turns to face after the walk (sub-action 40,
    /// `CSSubActionHandler::TurnToPoint` 0x007A6AF0), before it speaks (`super::TalkApproach::ToSpot`).
    pub talk_face: Option<Vec3>,
    /// The creature a move to an object or a talk follows ([`Follow`]).
    pub follow: Option<Follow>,
    /// #34: where its move to a location is going, so a move retargeted in place (the party follow's, a click's) is found
    /// its way again.
    pub goal: Option<Vec3>,
    /// #34: a move to a location whose start a group move put off (`super::move_start_at`): when it sets off, and with
    /// what weapon-state mode.
    pub start_at: Option<StartAt>,
    /// A walk's path search still answering 4, still searching (RequestPath 0x0073EA80, once an update from the move
    /// update 0x007A9130): the goal it keeps, the calls it has had and what the walk is for; asked again each update
    /// until its answer is due (`step_search`, `Route::call`).
    pub searching: Option<Searching>,
    /// A walk's path still being made longer by the search's later calls (`grow_path`).
    pub growing: Option<Growing>,
    /// Its walk through several places under way (sub-action 52, [`Points`]).
    pub points: Option<Points>,
    /// How long its move has stood (the move update's counter, [`Stall`]): a walker its controller holds against a wall or
    /// a creature fails its move as the engine's does (#72).
    pub stall: Stall,
    /// The band that ends its walk ([`Band`]: vector 1 and float 2 of the move update 0x007A9130), where the walk has one; a
    /// turn or a walk with none ends with its path.
    pub band: Option<Band>,
    /// A move to a location's turn to its orientation (sub-action 42) begun: the command ends after it.
    pub turned: bool,
    /// Its movement controller's blocked state, a creature in its way (`[creature+0xA40]`'s +0 and +4, 0x007A3A20): ticked
    /// each frame (0x006BB890, [`Carrying::movement_tick`]), read by its walks' move update ([`crate::ai::in_way`]).
    pub blocked: Blocked,
    /// Where a walk dropped by a wait for a creature in its way was going (0x006A2A20 zeroes the path, the sub-action keeps
    /// its goal): its search afresh goes there.
    pub held: Option<Vec3>,
    /// The interact command (type 37) under way: its reposition and sync animation ([`Interacting`]).
    pub interact: Option<Interacting>,
}

impl Carrying {
    /// The creature's movement tick (`CCCreature::UpdateMovement` 0x006BB890, slot 0x160's, the living's) of `ms` whole
    /// milliseconds: its blocked state counted down ([`Blocked::tick`]). A wait for a creature in its way with time left drops a
    /// walk under way (0x006A2A20: the path's data zeroed, the movement state 0), the creature standing where it is, a move's
    /// goal kept for the search after (an approach, an attack's or an ability's, keeps its own). Whether it dropped one: the
    /// pause is to play.
    pub fn movement_tick<N>(&mut self, walker: &mut MovementController<N>, ms: i32) -> bool {
        if !(self.blocked.tick(ms) && walker.next < walker.path.len()) {
            return false;
        }
        if self.moving {
            self.held = walker.path.last().copied();
        }
        // `CALL 0x006a2a20` at 0x006BB8E7: the walk dropped, no stop asked (state 0, not `RequestStop`'s 3) and no stamp placed.
        walker.drop_walk();
        true
    }

    /// A move or a timed command the scripts cleared (ClearAllCommands) stops where it is, its command gone or an ability begun
    /// in its place: what it was doing let go, the walker's turn too. A move the clear ended drops its walk with no stop clip
    /// (`drops_walk`: `Commands::MoveToLocationEnd` 0x00746D60 and the other move ends, status not success, `CCCreature::DropWalk`;
    /// `TurnEnd` 0x00746E10 sets state 0: [`crate::world::World::walk_drops`] says which ends), else it is stopped. Whether an
    /// animation was under way; none where it was doing nothing of these.
    pub fn stop_cleared<N>(&mut self, walker: &mut MovementController<N>, drops_walk: bool) -> Option<bool> {
        if !(self.moving || self.until.is_some() || self.start_at.is_some() || self.searching.is_some()) {
            return None;
        }
        let animating = self.animation.is_some();
        self.moving = false;
        self.until = None;
        self.animation = None;
        self.start_at = None;
        self.searching = None;
        self.points = None;
        self.using = None;
        self.talking = None;
        self.held = None;
        walker.turning = None;
        self.goal = None;
        if drops_walk {
            walker.drop_walk();
        } else {
            walker.stop_movement(true);
        }
        Some(animating)
    }

    /// `CCCreature::TickApproachTimer` (0x006A2D10) by the update's `update_ms`: the countdown of the approach under way, an
    /// attack's, a search's ([`super::Then::timer_mut`]) or a walk's.
    pub fn tick_approach(&mut self, update_ms: f32) {
        if let Some(attack) = self.attack.as_mut() {
            attack.approach.tick_in_update(update_ms);
        }
        let searched = self.searching.as_mut().and_then(|s| s.then.timer_mut());
        if let Some(timer) = searched.or(self.approach_timer.as_mut()) {
            timer.tick_in_update(update_ms);
        }
    }

    /// The sub-actions a save keeps of `command`, the one this carries out (`SubAction::Write` 0x00743C70): a walk through places
    /// as its sub-action 52 (so a load walks on from the place it was walking to, int 5, not from the command's first), the
    /// wait and the animation as [`super::live_subactions`] says them in the save's layout ([`CommandData::to_saved`]).
    pub fn saved_subactions(&self, command: &CommandData, now: f32) -> Option<Vec<Subaction>> {
        if command.kind == MOVE_TO_POINTS {
            return self.points.as_ref().and_then(|p| p.saved(command)).map(|s| vec![s]);
        }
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
    use crate::{
        game::commands::{Location, PLAY_ANIMATION},
        world::World,
    };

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
    /// at 0x006BB8E7): the walker stands at once in state 0 with no stop clip and no stamp, and a move keeps its goal for the
    /// search that follows. A wait whose time has run out drops nothing.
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
            moving: true,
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
        assert_eq!(carrying.held, Some(goal));

        let mut run_out = Carrying {
            moving: true,
            blocked: Blocked::Waiting(0),
            ..Carrying::default()
        };
        let mut walker = walking();
        assert!(!run_out.movement_tick(&mut walker, 16));
        assert_eq!(walker.motion, crate::ai::movement::Motion::Moving);
        assert_eq!(walker.path.len(), 3);
    }

    fn points_command(first: i32, looped: bool) -> CommandData {
        let mut flags = vec![false; 16];
        flags[crate::ai::multi_move::LOOP_FLAG] = looped;
        CommandData {
            kind: MOVE_TO_POINTS,
            ints: vec![0, first, 0, 0, 3, first, first],
            locations: (0..3)
                .map(|i| Location {
                    position: Vec3::new(i as f32, 0.0, 0.0),
                    ..Location::default()
                })
                .collect(),
            flags,
            ..CommandData::default()
        }
    }

    /// #360: a save taken while a creature walks through places keeps the walk as its sub-action 52 (`SubAction::Write`
    /// 0x00743C70), so the load walks on from the place it was walking to, as the original's saves do (DAOLib dev/SAVES.md: 52
    /// resumes at its saved int 5). The save had put the command back at the front of the queue with no sub-action, and the
    /// load began the walk again at the command's first place.
    #[test]
    fn a_save_keeps_a_walk_through_places_at_its_place() {
        let mut script = World::default();
        let walker = script.add(
            crate::world::state::object::ObjectType::Creature,
            "walker",
            "walker",
            script.module(),
            Vec3::ZERO,
        );
        let mut walking = points_command(0, false);
        walking.id = 7;
        script.get_mut(walker).expect("the walker").current = Some(walking.clone());
        script.get_mut(walker).expect("the walker").sub_actions =
            crate::game::carry_out::SubActionList::under_way(false);
        let mut points = Points::of(&walking, 2).expect("a walk");
        // It has passed the first two places and walks to the third.
        points.walk.current = 2;
        points.walk.ahead = 2;
        points.walk.begun = true;
        let carrying = Carrying {
            points: Some(points),
            ..Carrying::default()
        };
        let live = |object: u32, command: &CommandData| {
            (object == walker)
                .then(|| carrying.saved_subactions(command, 0.0))
                .flatten()
        };
        let (queue, current, subs) = script.saved_commands(walker, &live);
        assert!(queue.is_empty(), "the walk is under way, not queued again");
        let current = CommandData::from_saved(&current.expect("the walk under way"), script.module(), 0.0);
        let subs = subs.expect("its sub-action");
        assert_eq!(resume_of(&current, &subs), Resume::Waypoint { index: 2, mode: 2 });
        // Another command's save is not given this walk's sub-action.
        let other = CommandData { id: 8, ..walking };
        assert_eq!(live(walker, &other), None);
    }
}
