//! The use of an object: the walk to a placeable's use spot (sub-action 4, `CSSubActionHandler::ApproachMelee`
//! 0x007AA560) and the use itself (sub-action 21, `CSSubActionHandler::UseObject` 0x007A78F0).
//!
//! For the game: a click on a door or a chest, or a script's CommandUseObject, sends the user to the placeable's
//! melee-ring spot (the placeable's patch for its state turned by its facing, a 0.5 m margin, the user's personal space
//! and its interaction radius out), then tells the placeable it is used (EVENT_TYPE_USE, the user its creator, int 0
//! whether the user is on its front side); no animation, and the command done once USE is queued. A move to a placeable
//! is the same walk with no use after it.
//!
//! What this holds: [`ApproachMelee`], the walk's data (its target, the spot it walks to, when the spot is asked again,
//! the target's place when it was) and its move update's [`Walk`].
//!
//! What happens, in order: the start ([`use_object_start`]) puts the walk and the use on the list (the use alone for a
//! user that is no creature). The walk's first run ([`approach`](fn@approach)) tests the target, asks its use spot
//! (none: -5), has arrived where the user is in reach already, else sets the weapon state and asks its search. Each
//! later run tests the target (-7) and the user's movement (-8), has arrived on slot 33's test at the spot, asks the
//! spot again where it is due (none: -5; a spot moved is searched afresh), then runs the move update. A path barred by
//! the target itself asks the spot again from behind; any other barred path fails with -9 and the blocker, the scripts'
//! to answer. The use ([`use_placeable`]) checks the target and the user's sight of it and sends the event.
//!
//! In the exe: `Commands::UseObjectStart` 0x00745920, `ApproachMelee` 0x007AA560 (with `ApproachTargetValid`
//! 0x007A59C0, the placeable's `GetUseSpot` 0x0074F240 and slot 33's arrival 0x0074D0A0), `UseObject` 0x007A78F0.

use crate::ai::drive;
use crate::game::approach;
use crate::game::carry_out;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::move_to_location::{self, approach_update, arrived, begin_walk, fail_walk};
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::carry_out::walk::{Search, Searching, Walk, Walked, Walking, approach_goal};
use crate::game::combat::attack::line_of_sight;
use crate::game::combat::attack::reach;
use crate::game::combat::attack::swing;
use crate::game::combat::is_creature;
use crate::game::combat::melee_ring;
use crate::game::commands::CommandData;
use crate::game::commands::SUCCESSFUL;
use crate::game::commands::Subaction;
use crate::game::data_arrays::Object;
use crate::game::items::loot;
use crate::math::Vec2;
use crate::math::Vec3;
use crate::world::World;
use crate::world::doors;
use crate::world::objects;
use crate::world::placement;
use crate::world::state::object::ObjectType;

/// The indices of the walk's data: int 2 the weapon-state mode, int 3 the time to the spot's next ask, float 5 the
/// timeout.
const MODE_INT: usize = 2;
const RENEW_INT: usize = 3;
const TIMEOUT_FLOAT: usize = 5;

/// Sub-action 4's data: its target (object 0), its weapon-state mode (int 2), the time to its spot's next ask (int 3),
/// its timeout (float 5), the spot it walks to (vector 1, its floor the ground's) and the target's place when the spot
/// last became the goal (vector 3).
#[derive(Clone, Debug)]
pub struct ApproachMelee {
    pub target: u32,
    /// Float 5, seconds: the approach's countdown, where above 0 (a move to a placeable's; a use's data is fresh, 0).
    pub timeout: Option<f32>,
    pub mode: i32,
    /// The user's personal space, the spot's asks' (float 3).
    pub personal_space: f32,
    /// Int 3: what is left until the spot is asked again ([`approach::use_spot_due`]).
    pub renew_ms: i32,
    pub spot: Vec3,
    pub seen: Vec2,
    pub walk: Walk,
}

impl ApproachMelee {
    /// A walk to `target`'s use spot, its first run not yet made.
    pub fn new(target: u32, timeout: Option<f32>, mode: i32) -> Self {
        Self {
            target,
            timeout,
            mode,
            personal_space: 0.0,
            renew_ms: approach::USE_SPOT_RENEW_MS,
            spot: Vec3::ZERO,
            seen: Vec2::ZERO,
            walk: Walk::default(),
        }
    }

    /// Part of `SubAction::Write` (0x00743C70). Update this walk's slots, preserving unrelated command data.
    pub(in crate::game::carry_out) fn encode_melee(&self, data: &mut crate::game::data_arrays::DataArrays) {
        data.set_object(0, self.target);
        data.set_int(MODE_INT, self.mode);
        data.set_int(RENEW_INT, self.renew_ms);
        data.set_float(TIMEOUT_FLOAT, self.timeout.unwrap_or(0.0));
    }

    /// The walk a save's record holds, to be set up again from where its creature stands.
    pub(in crate::game::carry_out) fn read(record: &Subaction) -> Self {
        let mut step = Self::new(
            record.data.get(Object::at(0)),
            record.data.floats().get(TIMEOUT_FLOAT).copied().filter(|t| *t > 0.0),
            record.data.ints().get(MODE_INT).copied().unwrap_or(0),
        );
        if let Some(&renew) = record.data.ints().get(RENEW_INT) {
            step.renew_ms = renew;
        }
        step
    }
}

/// `Commands::UseObjectStart` (0x00745920): for a creature, the walk to the target's use spot on fresh data (sub-action
/// 4: object 0 the target, flag 1 the run, flag 2 no move target, floats 0 and 1 at 0, float 3 the user's personal
/// space, so no countdown; int 2 the weapon-state mode, `GetMovementMode` 0x00745250 stored at 0x00745A1B), then the
/// use (sub-action 21, 0x00745A6C); for a user whose creature cast (slot 0x10, 0x00745960) is null, the use alone (`JZ
/// 0x00745a30`), from where it stands.
pub(in crate::game::carry_out) fn use_object_start(world: &World, object: u32, command: &CommandData) -> Vec<Entry> {
    let target = command.object(0);
    let use_it = Entry::giving_way(SubAction::UseObject {
        target,
        action: command.int(0),
    });
    if !world.get(object).is_some_and(|o| o.kind == ObjectType::Creature) {
        return vec![use_it];
    }
    let mode = drive::creature_movement_mode(world, object);
    let walk = ApproachMelee::new(target, None, mode);
    vec![Entry::giving_way(SubAction::ApproachMelee(walk)), use_it]
}

/// The use itself, sub-action 21 (`CSSubActionHandler::UseObject` 0x007A78F0): the target gone or dead (-3) or out of
/// the user's line of sight (-1, `Combat::LineOfSight`: the placeable branch's ray) fails the command
/// ([`crate::game::carry_out::use_check`]); a target that is not a placeable is done with no event; a body bag whose
/// creature is still there is filled (0x006B9620, [`crate::game::items::loot::fill_body_bag`]); then the step's own
/// action (its int 0, 0x007A7A2D) must be one the placeable's state offers (-1 else), is kept as its +0x68C, and
/// EVENT_TYPE_USE (14) or the trap follows ([`crate::game::carry_out::use_object()`]).
///
/// The sight is asked once, of every target, from where the user stands (`Combat::LineOfSight(user, target, the
/// target's id, no start)`, `CALL 0x0067c750` at 0x007A79BC; false is -1, `OR EAX, 0xffffffff` at 0x007A79C8), and
/// nothing else is cast: [`line_of_sight::attack_sight_ray`] is the whole rule. A placeable with no crust hook 1 is
/// aimed at its origin (`GetStrikePoint` 0x0074D580) wherever the ground lies about it, so an area transition placed
/// under the ground (`arl300ip_to_platform_4` in `arl300ar_fade`, 0.776 m under a ramp) is used from where the ray
/// meets a shape of its own before the ground. Its shapes are its boxes and, for a type with EnableCollisionEvent, each
/// box's trigger twin 0.2 m larger ([`crate::game::traps::TRIGGER_MARGIN`], `PhysicsActor::CreateTriggerShapes`
/// 0x00820120), which the scene's rays meet as they do any shape: the twin stands out of the ground where the box does
/// not, and the use spots before the door see it. The same twins raise EVENT_TYPE_PLACEABLE_COLLISION for a creature
/// walked into them ([`crate::game::traps::on_trigger`]).
pub(super) fn use_placeable<N>(
    game: &mut crate::game::Game<'_>,
    user: u32,
    target: u32,
    action: i32,
    host: Option<&mut dyn CommandHost<N>>,
) -> Answer {
    let ray = line_of_sight::attack_sight_ray(game, user, target);
    let sees = match &host {
        Some(body) => body.sees(ray, target),
        None => ray.is_some_and(|r| r.is_clear(game.world, game.tables, target)),
    };
    let answer = match carry_out::use_check(game.world, target, user, sees) {
        Err(failure) => failure,
        Ok(false) => SUCCESSFUL,
        Ok(true) => {
            // `CSSubActionHandler::UseObject` (0x007A78F0, CSSubActionHandler.cpp:2801-2808):
            // only a body bag (`is_body_bag != 0`) pulls loot from its linked creature.
            if game
                .world
                .placeable(target)
                .is_some_and(|p| p.container.is_body_bag != 0)
            {
                loot::fill_body_bag(game, target);
            }
            carry_out::use_object(game.world, game.tables, target, user, action)
        }
    };
    if let Some(body) = host {
        let tag = game.world.get(target).map_or("?", |o| o.tag.as_str());
        body.info(&format!("use {tag}: {answer}"));
    }
    if answer == SUCCESSFUL {
        Answer::Done
    } else {
        Answer::Failed(answer)
    }
}

/// One run of sub-action 4: its first run ([`first_run`]), or its later run's own tests ([`later_run`]) then the move
/// update.
pub(super) fn approach<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut ApproachMelee) -> Answer {
    if !step.walk.begun {
        return first_run(cx, host, step);
    }
    if let Some(answer) = later_run(cx, host, step) {
        return answer;
    }
    let walked = approach_update(cx, host, &mut step.walk, Walking::ToGoal, step.timeout);
    answer(cx, host, step, walked)
}

/// What sub-action 4 answers for its walk's run: arrived, it is done; with no path, the spot is asked again where the
/// target, no creature, itself bars the way ([`respot_barred`], 0x007AA7D1: `!isCreature`), else the command fails with
/// -9 and the blocker or -4.
fn answer<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut ApproachMelee, walked: Walked) -> Answer {
    match walked {
        Walked::Barred(held) if !is_creature(cx.game.world, step.target) => respot_barred(cx, host, step, held),
        other => move_to_location::answer(cx, other),
    }
}

/// Sub-action 4's first run (flag 0 clear, 0x007AA560): the target tested (`ApproachTargetValid` 0x007A59C0, called
/// with no away distance and dead not allowed, 0x007AA5C3..0x007AA5D3: gone, dead, in another area or the user itself
/// is -7, 0x007AA5DC); its spot asked (none: -5, COMMAND_FAILED_NO_SPACE_IN_MELEE_RING): a creature's the walker's
/// place on its melee ring, claimed (`CCCreature::MeleeRingSpot` 0x006A8EE0 at 0x007AA61C,
/// [`melee_ring::melee_place`]), any other object's its use spot; slot 33's reach (`CALL EDX` of [vtable + 0x84] at
/// 0x007AA749: a creature's `InMeleeReach` 0x006A3D00) answers 1 at once (`MOV EAX, 0x1` at 0x007AA74F); else the
/// weapon state set over the legs from int 2 (`SetWeaponState(creature, int 2, 1)`, 0x007AA75D..0x007AA76E), the
/// countdown armed where float 5 is above 0 (0x007AA6A8), vector 3 the target's place (0x007AA6E6) and int 3 1500
/// (0x007AA726), and the move update run (0x007AA7BA), whose search's first call switches off the auto-cancel modes
/// (`CheckModalAbilities(1, 0, 0)` at 0x007AA786) and answers as a walk's ([`begin_walk`]).
fn first_run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut ApproachMelee) -> Answer {
    let object = cx.object;
    step.walk.begun = true;
    let Some(there) = cx.approach_position(step.target, false, 0.0) else {
        return Answer::Failed(crate::game::combat::attack::TARGET_DESTROYED);
    };
    let here = host.here();
    let creature = is_creature(cx.game.world, step.target);
    let spot = if creature {
        let Some(place) = melee_ring::melee_place(
            cx.game.world,
            cx.game.tables,
            object,
            step.target,
            host.parts().1.stamps_soft(),
        ) else {
            return Answer::Failed(crate::game::swing::NO_SPACE);
        };
        if melee_ring::in_melee_reach(cx.game.world, cx.game.tables, object, step.target, place.xy()) {
            return arrived(cx, host, &mut step.walk);
        }
        place
    } else {
        step.personal_space = reach::per_space(cx.game.world, cx.game.tables, object);
        // A body bag's use radius asks for the appearance it holds (`GetBodyBagPersonalSpace` 0x0074CC30, from
        // `MeleeRingSpot` 0x0074F305), which is cached at the first ask (`CacheBodyBagAppearanceType` 0x0074CB30).
        doors::cache_body_bag_appearance_type(cx.game.world, step.target, None);
        let Some(spot) = ask_use_spot(cx, host, step.target, step.personal_space) else {
            return Answer::Failed(crate::game::swing::NO_SPACE);
        };
        if approach::in_melee_reach(there, here, spot) {
            return arrived(cx, host, &mut step.walk);
        }
        spot
    };
    host.set_weapon_state(cx.game.world, object, step.mode);
    cx.start_approach_timer(step.timeout);
    step.seen = if creature { spot.xy() } else { there.xy() };
    step.renew_ms = approach::USE_SPOT_RENEW_MS;
    let walked = begin_walk(cx, host, &mut step.walk, Walking::ToGoal, spot, (0.0, 0.0));
    step.spot = step.walk.goal.unwrap_or(spot);
    answer(cx, host, step, walked)
}

/// The use spot `ApproachMelee` asks of its target (its slot 0x98, at 0x007AA64E and 0x007AA96C, 5th argument 0) for
/// the user at its place: an object that is no placeable nor creature answers its own place (`CCObject::MeleeRingSpot`
/// 0x0069A0E0), its height its own; a placeable its use spot on the ground under it (`CCPlaceable::GetUseSpot`
/// 0x0074F240). None where the melee ring has no room.
fn ask_use_spot<N>(cx: &StepCx<'_, '_>, host: &dyn CommandHost<N>, target: u32, personal_space: f32) -> Option<Vec3> {
    let object = cx.object;
    let here = host.here();
    let t = cx.game.world.get(target)?;
    let t_place = cx.game.world.place(target)?;
    let base = objects::melee_ring_spot(t, t_place);
    match (base, cx.game.world.walk_grid_of(object)) {
        (Some(base), _) => Some(base),
        (None, None) => Some(t_place.position),
        (None, Some(g)) => {
            let eye = user_eye(cx.game.world, object);
            cx.game.world.script_state(target)?;
            cx.game.world.model_state(target)?;
            // GetSafeLocation uses creature check 0 (0x0074F56A and 0x0074F5F3).
            let probe = placement::safe_probe(cx.game.world, cx.game.tables, object, false);
            host.use_spot(g, cx.game.world, target, here, personal_space, eye, false, &probe)
        }
    }
}

/// The later runs' own tests (`ApproachMelee` 0x007AA560 with its flag 0 set, toward an object that is no creature: a
/// search under way or a path walked), before the move update's and in the exe's order: the target tested valid, else
/// -7 ([`crate::game::combat::attack::TARGET_DESTROYED`], 0x007AA5D3); a creature whose effects stop its movement fails
/// -8 (0x007AA870, `TEST AL,
/// 0x1`); slot 33's arrival at the walk's spot (vector 1) answers 1 for a placeable that is no door
/// ([`approach::use_arrived`], 0x007AA893..0x007AA8D7); the spot asked again where it is due
/// ([`approach::use_spot_due`]: each 1500 ms, or the target moved from where the spot became the goal), none found -5
/// (0x007AA970); a spot more than 0.1 m from the walk's own is the new goal (vector 1, SetApproachGoal 0x007A6CA0 and
/// its flag 3: searched afresh from where the walker is, no stop asked) and the target's place now is vector 3
/// (0x007AAA1A). The timeout after them (0x007AAA25) precedes the move update. Some where the run ends
/// here.
///
/// Left out: the -3 for a null creature, sub-action or data (0x007AA585, 0x007AA5A1) and for a creature in no area
/// (0x007AA5F7), which no start passes (`Commands::UseObjectStart` 0x00745920 and `MoveToObjectStart` 0x00746F00 add
/// sub-action 4 for a creature they have, with data they made) and no command's step meets (it runs for the creatures
/// of the world's areas, and ApproachTargetValid has held the target's area to the walker's by then).
fn later_run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut ApproachMelee) -> Option<Answer> {
    let object = cx.object;
    let target = step.target;
    if cx.approach_position(target, false, 0.0).is_none() {
        fail_walk(cx, host, "loses the target of its walk to a use spot");
        return Some(Answer::Failed(crate::game::combat::attack::TARGET_DESTROYED));
    }
    if swing::movement_disabled(cx.game.world, cx.game.tables, object) {
        fail_walk(cx, host, "cannot move on its walk to a use spot");
        return Some(Answer::Failed(crate::game::combat::attack::turn_toward::TURN_DISABLED));
    }
    if is_creature(cx.game.world, target) {
        return follow_ring(cx, host, step);
    }
    // Slot 33 at vector 1 (0x007AA8D3), before the spot is asked again and before the timeout: the answer 1
    // (0x007AA74F).
    let here = host.here();
    if approach::use_arrived(cx.game.world, target, here, step.spot) {
        step.walk.searching = None;
        step.walk.growing = None;
        cx.stop_movement(host.controller_mut(), true);
        return Some(arrived(cx, host, &mut step.walk));
    }
    let there = cx.game.world.place(target).map_or(Vec2::ZERO, |t| t.position.xy());
    let stop_left = host.stop_left(cx.game.world, object);
    // ApproachGoalMoved (0x007A50F0) of vector 3 to vector 0 (the target's place), int 3 less the update's
    // milliseconds.
    let seen = step.seen;
    let due = approach::use_spot_due(&mut step.renew_ms, cx.update_ms as i32, || {
        approach::goal_moved(Some(seen), here.xy(), there, stop_left)
    });
    if !due {
        return None;
    }
    let Some(new) = ask_use_spot(cx, host, target, step.personal_space) else {
        fail_walk(cx, host, "finds no use spot");
        return Some(Answer::Failed(crate::game::swing::NO_SPACE));
    };
    if !approach::use_spot_moved(step.spot.xy(), new.xy()) {
        return None;
    }
    // A search under way searched afresh to the new spot; a walk under way has its path searched afresh to it, the
    // walker going on to the waypoint it was walking to.
    step.spot = approach_goal(cx, here, new, (0.0, 0.0));
    step.seen = there;
    step.walk.searching = Some(Searching::new(Search::Respot, step.spot, (0.0, 0.0)));
    None
}

/// A later run's following of a creature's melee ring (`ApproachMelee` 0x007AA560, flag 0 set, `isCreature`): the
/// walker's place on the ring asked and claimed again on every run (0x007AA61C; none: -5); where it has moved from the
/// goal the walk was sent to ([`approach::goal_moved`], `ApproachGoalMoved` 0x007A50F0), it is the new vector 1 (the
/// band's goal with it) and goal (`SetApproachGoal` 0x007A6CA0), and a walk under way first has its path cut to join
/// it (`MovementPath::LookAheadApproach` 0x00A62C90 at 0x007AA9FB, [`look_ahead`]), which clears flag 3 so nothing is
/// searched; uncut, it is searched afresh. The arrival is the move update's band about vector 1 (float 2 is 0).
///
/// Improvement over the exe ("fix combat stalls", 33a7a18d0; PROTECTED_IMPROVEMENTS A18): `InMeleeReach` (0x006A3D00)
/// is asked again on a later run whose ring place has moved, whose walker has nothing left to walk (its path
/// walked out) or has begun to stand ([`crate::game::combat::melee_ring::Stall::is_stalling`]),
/// so an attacker or a melee caster already beside its target, held off its ring place by a crowd of allies, strikes
/// rather than standing until the -4 (or, at AI levels 0 and 1, which count no standing, for ever); the exe asks it at
/// the first run alone (0x007AA749).
fn follow_ring<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut ApproachMelee) -> Option<Answer> {
    let (object, target) = (cx.object, step.target);
    let Some(place) = melee_ring::melee_place(
        cx.game.world,
        cx.game.tables,
        object,
        target,
        host.parts().1.stamps_soft(),
    ) else {
        fail_walk(cx, host, "finds no place on its target's melee ring");
        return Some(Answer::Failed(crate::game::swing::NO_SPACE));
    };
    let here = host.here();
    let stop_left = host.stop_left(cx.game.world, object);
    let moved = approach::goal_moved(Some(step.seen), here.xy(), place.xy(), stop_left);
    let walker = host.parts().1;
    let walked_out = step.walk.searching.is_none() && walker.next >= walker.path.len();
    if (moved || walked_out || step.walk.stall.is_stalling())
        && melee_ring::in_melee_reach(cx.game.world, cx.game.tables, object, target, place.xy())
    {
        step.walk.searching = None;
        step.walk.growing = None;
        cx.stop_movement(host.controller_mut(), true);
        return Some(arrived(cx, host, &mut step.walk));
    }
    if !moved {
        return None;
    }
    step.spot = approach_goal(cx, here, place, (0.0, 0.0));
    step.seen = step.spot.xy();
    if let Some(band) = step.walk.band.as_mut() {
        band.goal = step.spot.xy();
    }
    if step.walk.moving && step.walk.searching.is_none() && look_ahead(cx, host, place) {
        step.walk.goal = Some(step.spot);
    } else {
        step.walk.searching = Some(Searching::new(Search::Respot, step.spot, (0.0, 0.0)));
    }
    None
}

/// Part of `CSSubActionHandler::ApproachMelee` (0x007AA560): its call of `MovementPath::LookAheadApproach` (0x00A62C90,
/// budget 0.003 s, [`approach::look_ahead_approach`]), the walker's path cut to join `goal` from a waypoint ahead it
/// can walk straight from (`Pathfinding::World::CanWalkStraightInArea` 0x00A46760 with flags 1, 1: the creature stamps,
/// kinds 5 and 6, and the placeable counter not minded), the budget read against the pathfinding world's timer
/// restarted at the call ([`paragon_pathfinding::grid::WalkGrid::restarted_timer`]). Whether it was cut; an uncut
/// path is left as it was.
fn look_ahead<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, goal: Vec3) -> bool {
    let world = &*cx.game.world;
    let Some(grid) = world.walk_grid_of(cx.object) else {
        return false;
    };
    let area = world.place(cx.object).map(|p| p.area);
    let here = host.here();
    let walker = host.controller_mut();
    let next = walker.next;
    approach::look_ahead_approach(
        &mut walker.path,
        next,
        here,
        goal,
        approach::LOOK_AHEAD_BUDGET,
        |a, b| area.is_some_and(|area| world.can_walk_straight(area, a, b, true, true)),
        grid.restarted_timer(),
    )
}

/// A walk to a use spot whose search answered 6 or 5 (`ApproachMelee` 0x007AA560, 0x007AA7D1): a -9 whose blocker
/// (CCCreature::PathBlocker 0x006A7E10) is the target itself, not a creature, asks the spot again with the 5th argument
/// set (`CCPlaceable::GetUseSpot` 0x0074F240 then jumps past the line spot's and the near side's tests to the spot
/// behind, 0x0074F4D3: UseRing::retry) and answers 0; the new goal's search (flag 3, set by 0x007A6CA0 when its chooser
/// succeeds, 0x007A6D82) starts on the next update. Asked on every such -9 (a spot behind barred again asks again), int
/// 3 set to 1500 (0x007AA846); no spot is -5 (0x007AA822 `JZ 0x007aa654`). Any other fails the command with -9 and the
/// blocker or -4, a walk under way stopping where it is.
fn respot_barred<N>(
    cx: &StepCx<'_, '_>,
    host: &mut dyn CommandHost<N>,
    step: &mut ApproachMelee,
    held: Option<Vec3>,
) -> Answer {
    let object = cx.object;
    let target = step.target;
    let here = host.here();
    let barred_by_target = cx.game.world.path_blocker(object) == Some(target);
    if barred_by_target
        && let Some(g) = cx.game.world.walk_grid_of(object)
        && cx.game.world.get(target).is_some()
        && cx.game.world.place(target).is_some()
        && cx.game.world.script_state(target).is_some()
        && cx.game.world.model_state(target).is_some()
    {
        // The blocker is a placeable (`CCCreature::PathBlocker` 0x006A7E10 answers no other object), so the spot asked
        // again is the placeable's own: the base slot (`CCObject::MeleeRingSpot` 0x0069A0E0) is never asked here.
        let eye = user_eye(cx.game.world, object);
        // Improvement over the exe (PROTECTED_IMPROVEMENTS A16, `a8ef6685c`). Preserves vanilla `ApproachMelee`
        // (0x007AA560) whenever `skip_primary` (retry=true) finds a
        // different spot. If the actor crossed the door's facing plane mid-search, `skip_primary` repeats the exact
        // barred spot (`!use_spot_moved`), trapping the 1500 ms timer in a livelock (#603): fall back to
        // `skip_primary = false` (near side), and if even that repeats the barred spot leave `renew_ms` unreset so
        // the normal 1500 ms re-ask still fires.
        let probe = placement::safe_probe(cx.game.world, cx.game.tables, object, false);
        let goal_at = |spot| {
            crate::ai::move_update::plain_goal(cx.game.world, cx.game.tables, g, &probe, spot, here.xy(), (0.0, 0.0))
        };
        let Some(spot) = host.use_spot(g, cx.game.world, target, here, step.personal_space, eye, true, &probe) else {
            return Answer::Failed(crate::game::swing::NO_SPACE);
        };
        let mut goal = goal_at(spot);
        let mut moved = approach::use_spot_moved(step.spot.xy(), goal.xy());
        if !moved
            && let Some(near) = host.use_spot(g, cx.game.world, target, here, step.personal_space, eye, false, &probe)
        {
            goal = goal_at(near);
            moved = approach::use_spot_moved(step.spot.xy(), goal.xy());
        }
        step.spot = goal;
        if moved {
            step.renew_ms = approach::USE_SPOT_RENEW_MS;
        }
        if let Some(held) = held {
            host.controller_mut().finish_direct_path(held);
        }
        step.walk.searching = Some(Searching::new(Search::Respot, goal, (0.0, 0.0)));
        return Answer::GoingOn;
    }
    Answer::Failed(cx.game.world.no_path_status(object))
}

/// The user's `GetHeight(1)` (0x006A1A30), its eye for a use spot's sight test: the head height of an object with a
/// model, the default head where it has none.
fn user_eye(world: &World, object: u32) -> f32 {
    world
        .get(object)
        .and(world.model_state(object))
        .map_or(line_of_sight::DEFAULT_HEAD, |_| {
            line_of_sight::head_height(world, object)
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::carry_out::tests::Bare;
    use crate::game::items::{OPTION_BACKPACK, inventory};

    /// `CSSubActionHandler::UseObject` (0x007A78F0, CSSubActionHandler.cpp:2801-2808) calls `FillBodyBag`
    /// only when the target placeable has `is_body_bag != 0`.
    #[test]
    fn use_placeable_fills_body_bag_only_when_flagged() {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let user = w.add(ObjectType::Creature, "user", "user", area, Vec3::ZERO);
        let corpse = w.add(ObjectType::Creature, "corpse", "corpse", area, Vec3::ZERO);
        let bag = w.add(ObjectType::Placeable, "bag", "bag", area, Vec3::ZERO);
        let item = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        w.insert_part(
            item,
            crate::game::items::ItemData {
                owner: corpse,
                droppable: true,
                ..crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
                    base_item: 1,
                    stack: 1,
                    ..Default::default()
                })
            },
        );
        w.holdings_mut(corpse).unwrap().inventory.push(item);
        let bag_data = w.placeable_mut(bag).unwrap();
        bag_data.durability.health = 5;
        bag_data.container.lootable_object = Some(corpse);
        bag_data.container.is_body_bag = 0;
        assert_eq!(carry_out::use_check(&w, bag, user, true), Ok(true));

        let mut host = Bare::default();
        let mut f = crate::scripting::delivery::functions(&mut w);
        let _ = use_placeable(&mut f.game, user, bag, 0, Some(&mut host));
        assert!(
            inventory::held(f.game.world, bag, OPTION_BACKPACK).is_empty(),
            "non-body-bag placeable must not pull creature loot"
        );
        assert_eq!(inventory::held(f.game.world, corpse, OPTION_BACKPACK), vec![item]);

        f.game.world.placeable_mut(bag).unwrap().container.is_body_bag = 1;
        let _ = use_placeable(&mut f.game, user, bag, 0, Some(&mut host));
        assert_eq!(
            inventory::held(f.game.world, bag, OPTION_BACKPACK),
            vec![item],
            "flagged body bag pulls droppable creature loot"
        );
    }
}
