//! A walk to within a range of an object (sub-action 15, `CSSubActionHandler::ApproachRanged` 0x007AA200).
//!
//! For the game: a creature told to go up to someone (a move to an object, a conversation's walk to its listener, an
//! interaction's walk to its partner) walks until it is within the walk's range of them, and follows them while they
//! move. A move away from an object (MoveAwayFromObject) is this walk too, to a point away from it.
//!
//! What this holds: [`ApproachRanged`], the walk's data (its target, its range, the target's place when its goal was
//! last chosen, whether a dead target will do) and its move update's [`Walk`].
//!
//! What happens, in order, in the walk's runs ([`run`]): the first run tests the target, clamps the range, arms the
//! approach's countdown and either asks the search (the creature not yet in range), walks straight to a point away
//! from the target, or is done; each later run tests the target again (gone: -7), takes a new goal where the target has
//! moved (its countdown tested first: -10), then runs the move update
//! ([`crate::game::carry_out::step::move_to_location::move_update`]).
//!
//! In the exe: `ApproachRanged` 0x007AA200 with `ApproachTargetValid` 0x007A59C0, `ApproachGoalMoved` 0x007A50F0,
//! `ApproachTimedOut` 0x007A2210 and, for a move away, `ChooseAwayGoal` 0x007A5450; `Commands::MoveToObjectStart`
//! 0x00746F00, which adds it (or sub-action 4 for a placeable).

use crate::ai::drive;
use crate::ai::in_way::Blocked;
use crate::ai::multi_move::MOVE_WALK;
use crate::game::approach;
use crate::game::approach::Approach;
use crate::game::approach::Band;
use crate::game::approach::TIMEOUT;
use crate::game::approach::away_goal;
use crate::game::carry_out::step::CommandHost;
use crate::game::carry_out::step::StepCx;
use crate::game::carry_out::step::move_to_location::{SIGHT_FLAG, answer, arrived, fail_walk, move_update};
use crate::game::carry_out::step::use_object::ApproachMelee;
use crate::game::carry_out::sub_actions::{Answer, Entry, SubAction};
use crate::game::carry_out::walk::{Search, Searching, Sight, Walk, Walking, step_search};
use crate::game::combat::attack::TARGET_DESTROYED;
use crate::game::combat::attack::reach;
use crate::game::combat::melee_ring;
use crate::game::commands::CommandData;
use crate::game::commands::Subaction;
use crate::game::data_arrays::Object;
use crate::game::performing::run_flag;
use crate::game::performing::runs;
use crate::math::Vec2;
use crate::world::World;
use crate::world::state::object::ObjectType;

/// CommandMoveToObject's flag 5 keeps the first goal even if the target moves.
const FLAG_ORIGINAL_POSITION: usize = 5;

/// A move to an object's or a talk's flag 13: a dead target is valid (`ApproachTargetValid` 0x007A59C0).
pub(super) const FLAG_ALLOW_DEAD: usize = 13;

/// The indices of the walk's away distance and timeout among its floats (MoveAwayFromObject's float 4; the command's
/// float 5, `approach::approach_timeout`).
const AWAY_FLOAT: usize = 4;
const TIMEOUT_FLOAT: usize = 5;

/// The index of the weapon-state mode among the walk's ints (`GetInteger(2)` in `ApproachRanged` 0x007AA200).
const MODE_INT: usize = 2;

/// Sub-action 15's data: its target (object 0), its range (floats 0 and 1), its weapon-state mode (int 2), its away
/// distance (float 4), its timeout (float 5), whether a dead target will do (flag 13), the target's place when its goal
/// was last chosen (vector 3).
#[derive(Clone, Debug)]
pub struct ApproachRanged {
    pub target: u32,
    /// Floats 0 and 1, the most and the least, as given; clamped by the first run (`ClampRangeFloats` 0x007A2270).
    pub range: (f32, f32),
    /// Int 2, the weapon-state mode its maker stored (`GetMovementMode` 0x00745250 for a conversation's walk and a move
    /// to an object; 0 where the maker stores none, as an interaction's walk), which the first run hands to
    /// `SetWeaponState` (CALL at 0x007AA493) where the walk sets off: 0 sets nothing.
    pub mode: i32,
    /// Float 4: above 0, a walk away from the target to a point so far from it.
    pub away: f32,
    /// Float 5, seconds: the approach's countdown, where above 0.
    pub timeout: Option<f32>,
    /// Flag 13: a dead target is valid.
    pub allow_dead: bool,
    /// Flag 5 keeps the initial goal while the target remains valid.
    pub use_original_position: bool,
    /// Flag 7: the walk ends in its band only seeing its target ([`Sight::Object`]): a ranged weapon's attack
    /// (`AttackStart` 0x00742FD0) and a use of a ranged ability with a Projectile (`UseAbilityStart` 0x00743F50).
    pub sight: bool,
    /// Vector 3, the target's place when the goal was last chosen; none for a walk away, which follows nothing.
    pub seen: Option<Vec2>,
    pub walk: Walk,
}

impl ApproachRanged {
    /// A walk to `target` within `range`, its first run not yet made, with no weapon-state mode.
    pub fn new(target: u32, range: (f32, f32), allow_dead: bool) -> Self {
        Self {
            target,
            range,
            mode: 0,
            away: 0.0,
            timeout: None,
            allow_dead,
            use_original_position: false,
            sight: false,
            seen: None,
            walk: Walk::default(),
        }
    }

    /// The data a save writes: object 0, int 2, floats 0, 1, 4 and 5, flags 5, 7 and 13; flag 0 written cleared
    /// (`SubAction::Write` 0x00743C70 at 0x00743C9F), so a load sets the walk up again.
    pub(in crate::game::carry_out) fn write(&self, record: &mut Subaction) {
        record.data.set_objects(vec![self.target]);
        record.data.set_ints(vec![0; MODE_INT + 1]);
        record.data.set_int(MODE_INT, self.mode);
        record.data.set_floats(vec![0.0; TIMEOUT_FLOAT + 1]);
        record.data.set_float(0, self.range.0);
        record.data.set_float(1, self.range.1);
        record.data.set_float(AWAY_FLOAT, self.away);
        record.data.set_float(TIMEOUT_FLOAT, self.timeout.unwrap_or(0.0));
        record.data.set_flags(vec![0; FLAG_ALLOW_DEAD + 1]);
        record
            .data
            .set_flag(FLAG_ORIGINAL_POSITION, i32::from(self.use_original_position));
        record.data.set_flag(SIGHT_FLAG, i32::from(self.sight));
        record.data.set_flag(FLAG_ALLOW_DEAD, i32::from(self.allow_dead));
    }

    /// The walk a save's record holds, to be set up again from where its creature stands.
    pub(in crate::game::carry_out) fn read(record: &Subaction) -> Self {
        let float = |i: usize| record.data.floats().get(i).copied().unwrap_or(0.0);
        Self {
            use_original_position: record.data.is_flag_set(FLAG_ORIGINAL_POSITION),
            sight: record.data.is_flag_set(SIGHT_FLAG),
            mode: record.data.ints().get(MODE_INT).copied().unwrap_or(0),
            away: float(AWAY_FLOAT),
            timeout: Some(float(TIMEOUT_FLOAT)).filter(|t| *t > 0.0),
            ..Self::new(
                record.data.get(Object::at(0)),
                (float(0), float(1)),
                record.data.is_flag_set(FLAG_ALLOW_DEAD),
            )
        }
    }
}

/// `Commands::MoveToObjectStart` (0x00746F00): for a target whose placeable cast (slot 0x24) is not null, the walk to
/// its use spot (sub-action 4, [`ApproachMelee`], on a copy of the command's data, so its float 5 times it); else the
/// walk to within floats 0 and 1 of it (sub-action 15), its away distance float 4, its countdown float 5, flag 13 a
/// dead target's leave. Either with int 2 the weapon-state mode (`GetMovementMode` 0x00745250, CALL at 0x0074705C).
pub(in crate::game::carry_out) fn move_to_object_start(
    world: &World,
    object: u32,
    command: &CommandData,
) -> Vec<Entry> {
    let target = command.object(0);
    let placeable = world.get(target).is_some_and(|t| t.kind == ObjectType::Placeable);
    let mode = drive::creature_movement_mode(world, object);
    if placeable {
        let walk = ApproachMelee::new(target, approach::approach_timeout(command), mode);
        return vec![Entry::giving_way(SubAction::ApproachMelee(walk))];
    }
    let float = |i: usize| command.floats.get(i).copied().unwrap_or(0.0);
    let walk = ApproachRanged {
        mode,
        away: float(AWAY_FLOAT),
        use_original_position: command.flag(FLAG_ORIGINAL_POSITION),
        timeout: approach::approach_timeout(command),
        ..ApproachRanged::new(target, (float(0), float(1)), command.flag(FLAG_ALLOW_DEAD))
    };
    vec![Entry::giving_way(SubAction::ApproachRanged(walk))]
}

/// One run of sub-action 15: its first run ([`first_run`]), or the target followed ([`follow`]) then the move update.
pub(super) fn run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut ApproachRanged) -> Answer {
    if !step.walk.begun {
        return first_run(cx, host, step);
    }
    if let Some(answer) = follow(cx, host, step) {
        return answer;
    }
    let walked = move_update(cx, host, &mut step.walk, Walking::ToGoal, MOVE_WALK);
    answer(cx, host, &mut step.walk, walked)
}

/// Sub-action 15's first run (flag 0 clear, 0x007AA200): target check ([`StepCx::approach_position`], -7); floats 0 and 1
/// clamped (`ClampRangeFloats` 0x007A2270); the countdown armed where float 5 is above 0 (0x007AA312). A creature in
/// range (`WithinBand` of the target's place, floats 0 and 1) and, with flag 7, seeing it (`Combat::LineOfSight`
/// 0x0067C750) is done; one not yet asks its search for a goal float 1 from the target
/// ([`crate::ai::move_update::plain_goal`], the move update from this run, [`step_search`]), its first call switching
/// off the auto-cancel modes (`CheckModalAbilities(1, 0, 0)` at 0x007AA4AB); a walk away (float 4 set) walks straight to the point
/// [`crate::game::approach::away_goal::choose_away_goal`] finds (0x007A5450: a point float 4 from the target, else no
/// path). A walk that sets off (not the in-range return at 0x007AA47B) first sets the weapon state of its int 2
/// (`SetWeaponState(creature, mode, 1)`, CALL at 0x007AA493, before `CheckModalAbilities` at 0x007AA4AB and the goal).
fn first_run<N>(cx: &mut StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut ApproachRanged) -> Answer {
    let (object, now) = (cx.object, cx.now);
    step.walk.begun = true;
    let Some(position) = cx.approach_position(step.target, step.allow_dead, step.away) else {
        return Answer::Failed(TARGET_DESTROYED);
    };
    let there = position.xy();
    let here = host.here();
    let (range, least) = approach::clamp_range(step.range.0, step.range.1);
    step.range = (range, least);
    host.carrying_mut().approach_timer = step.timeout.map(|t| Approach::new(now, Some(t)));
    // Away from a creature (0x007A5450): a point `away` from the target, straight to walk, none else.
    let flee = approach::asks_away_goal(step.away).then(|| reach::per_space(cx.game.world, cx.game.tables, object));
    step.walk.sight = step.sight.then_some(Sight::Object(step.target));
    let in_range = flee.is_none()
        && melee_ring::within_band(here.xy(), there, range, least)
        && step.walk.sight.is_none_or(|sight| sight.seen(cx.game, object, host).0);
    let searches = flee.is_none() && !in_range;
    if searches || flee.is_some() {
        host.set_weapon_state(cx.game.world, object, step.mode, now);
    }
    if searches {
        step.seen = Some(there);
        step.walk.searching = Some(Searching::new(Search::First, there.extend(0.0), (range, least)));
        let walked = step_search(cx, host, &mut step.walk, Walking::ToGoal);
        return answer(cx, host, &mut step.walk, walked);
    }
    let Some(space) = flee else {
        return arrived(cx, host, &mut step.walk);
    };
    let away = step.away;
    // `MovementPath::Direct` (0x00A626F0) through `Pathfinding::World::CanWalkStraight` (0x00A46710) judges the walk by
    // the pathfinder's mover as the last search left it, its size and class, not the fleeing creature's own.
    let pathfinder = cx.game.world.pathfinder_mover();
    let goal = cx.game.world.with_walk_grid_and_random(object, |grid, random| {
        grid.and_then(|g| {
            // 0x007A5450 lifts the mover's own stamp (LiftObstacle 0x00A627D0 at 0x007A553C) before any candidate and
            // puts it back on both exits (PlaceObstacle 0x006A3BC0 at 0x007A596D, 0x007A59A3), in place; the target's
            // is not lifted (DAOLib dev/PATHFINDING.md "The away goal"). Without it a class 0 mover's start cell is
            // kind 6 and the straight walk (Direct 0x00A626F0) fails at its first sample.
            g.with_lifted(object, |grid| {
                away_goal::choose_away_goal(
                    here.xy(),
                    there,
                    away,
                    space,
                    // The function's own seed (`ChooseAwayGoal::s_randomSeed` 0x00C389D8), not the scripts' `Random`.
                    &mut |n| random.away_goal_below(n.max(0) as u32) as i32,
                    // IsFree's radius, half the size (`MovementPath::IsFree` 0x00A62A90).
                    &|p, strict| grid.is_free_with(p, space * 0.5, false, strict),
                    // `MovementPath::Direct(0, 1)` (0x00A626F0; PUSH 1, PUSH 0 at 0x007A5788 and 0x007A58D4): the
                    // creature stamps minded, the placeable counter not.
                    &|p| grid.straight_walk(here, p.extend(here.z), pathfinder.size, pathfinder.class, false, true),
                    // GroundHeight (0x00685430 at 0x007A595D), before the stamp is put back.
                    &|p| grid.cell_height(p),
                )
            })
        })
    });
    let Some(goal) = goal else {
        return Answer::Failed(cx.game.world.no_path_status(object));
    };
    // The path is the whole walk here, its start the creature's place and its goal the away goal (`SetStart`
    // 0x00A62990, `SetGoal` 0x00A629C0 in `RequestPath` 0x0073EA80).
    let flag = cx
        .game
        .world
        .orders(object)
        .and_then(|o| o.current.as_ref())
        .is_some_and(run_flag);
    let fighting = approach::fighting(cx.game.world, object);
    let w = host.controller_mut();
    w.running = runs(flag, fighting, here, goal, &[here, goal]);
    w.path.clear();
    w.path.extend([here, goal]);
    w.next = 1;
    // Away from the target: the away goal is vector 1, float 2 = float 0 - float 1 (0x007A99E5's twin, 0x007AA2B5).
    step.walk.band = Some(Band::ranged(goal.xy(), range, least));
    step.walk.goal = Some(goal);
    step.walk.moving = true;
    step.walk.stall.restart();
    host.begin_move(cx.game.world);
    Answer::GoingOn
}

/// A later run's following of its target (ApproachRanged 0x007AA200, every run after the first, a search under way or a
/// path walked): the target tested valid, else -7 (ApproachTargetValid 0x007A59C0); the goal chosen again where the
/// target has moved from where the walk was sent (ApproachGoalMoved 0x007A50F0: within 4 m any move, beyond a move past
/// 1.55 m; SetApproachGoal 0x007A6CA0, vectors 1 and 3 the target's place), its search the move update's flag 3, a new
/// one from call 1 even while one is under way (0x007A9240); then the timeout, -10 (ApproachTimedOut 0x007A2210).
/// Before the move update's own tests, as there. A walk away follows nothing (its flag 5 skips the re-goal,
/// 0x007AA4D0). Some where the run ends here.
fn follow<N>(cx: &StepCx<'_, '_>, host: &mut dyn CommandHost<N>, step: &mut ApproachRanged) -> Option<Answer> {
    let object = cx.object;
    let seen = step.seen?;
    if !(step.walk.moving || step.walk.searching.is_some()) {
        return None;
    }
    if cx.approach_position(step.target, step.allow_dead, step.away).is_none() {
        fail_walk(cx, host, "loses its target");
        return Some(Answer::Failed(TARGET_DESTROYED));
    }
    // A walk waiting for a creature in its way searches nothing (the move update answers at its head in state 4,
    // 0x007A9190); its re-goal is taken when the wait is out.
    if step.use_original_position || matches!(host.parts().0.blocked, Blocked::Waiting(_)) {
        return None;
    }
    let stop_left = host.stop_left(cx.game.world, object);
    let here = host.here();
    let there = cx.game.world.place(step.target).map(|t| t.position)?;
    if !approach::goal_moved(Some(seen), here.xy(), there.xy(), stop_left) {
        return None;
    }
    // The timeout is tested on the re-goal's run too: a target that keeps moving re-goals every update
    // (ApproachTimedOut 0x007A2210).
    if host.approach_timed_out() {
        fail_walk(cx, host, "times out");
        return Some(Answer::Failed(TIMEOUT));
    }
    step.seen = Some(there.xy());
    // A walk under way re-goals in place; a first search not yet answered starts again with what it was for (the first
    // run's own work, the auto modes and the goal chooser, run again on its call 1).
    let kind = match step.walk.searching.as_ref() {
        Some(search) if !step.walk.moving => search.kind,
        _ => Search::Regoal,
    };
    step.walk.searching = Some(Searching::new(kind, there, step.range));
    None
}
