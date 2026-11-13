//! The movement controller's transitions (#353, #351): a run's start and stop clips and the standing turn, played with
//! their root motion (creature/root_motion.rs), as `MovementController` and `MovementAnimController` choose them (DAOLib
//! dev/ANIMATION.md, "Transition clips", checked by lib-agent-2 in 745f8de and d517ac9). What the rules are; walk.rs runs
//! them each frame on the creature's [`Walker`](crate::world::level::Walker).
//!
//! - **The controller's state** ([`Motion`], `MovementController` +0xF0): idle (0), moving (1 walk, 2 run), stopping (3: a
//!   stop clip carries the creature to its goal, speed 0, only the fast turn runs) and turning (4: a standing turn).
//! - **The clip held** ([`Held`], `MovementAnimController` +0x5C while the root motion holds it): a start (mode 4), a stop
//!   (mode 8) or a turn (mode 0x10), each from the creature's movement tree's `Transition` node by its anim_base row
//!   (`PlayTransition` 0x00A6A300); a row with no node there plays none and the mode falls back (`EndTransition`
//!   0x00A6BF70). A human's tree has nodes for the run's starts and stops, `shuffle` and the two 90-degree turns; no walk's,
//!   so a walk sets off and stops dead. The combat tree has none.
//! - **The stop's clip** is the one the clips' event 25 (`MvmtSetTransition`, `OnAnimEvent` 0x00A6BFA0) last named
//!   ([`SetTransition`]): the run cycle names the foot that is down (`runpausefr` at 0.07 s, `runpausefl` at 0.40,
//!   `runpausefr` at 0.80), a start clip names `shuffle` and then `runpausefr`, a stop clip `pause` (none).

use crate::creature::root_motion::GadTotals;
use crate::world::level::{ClipTree, Walker};
use bevy::prelude::*;
use daolib_sys::{Gad, Index};
use std::collections::HashMap;
use std::sync::{Arc, OnceLock};

/// The movement controller's state (`MovementController` +0xF0, `SetState` 0x00A63800).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Motion {
    /// 0: standing.
    #[default]
    Idle,
    /// 1 or 2: following its path.
    Moving,
    /// 3: its path done, its stop clip (if any) carrying it the rest of the way.
    Stopping,
    /// 4: a standing turn toward its desired facing.
    Turning,
}

/// Which transition a held clip is (the anim controller's mode while it plays).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Start,
    Stop,
    Turn,
}

/// A transition clip under way: its kind, its anim_base row and its node in the creature's graph.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub kind: Kind,
    pub row: i32,
    pub node: AnimationNodeIndex,
}

/// The stop clip's row as the chooser gives it to `EnterStop` (`GetTransitionClipId` 0x00A69BA0 with argument 1): the last one
/// event 25 named, none for none or the pause. s_startStopEnabled (0x00C1CFAC) is on and the strafing byte (+0x6F) off.
pub fn stop_row(named: i32) -> Option<i32> {
    let id = paragon_core::movement::get_transition_clip_id(true, false, true, 0, 0, named);
    (id != 0).then_some(id)
}

/// The id the chooser gives `StopClipTravelLeft` and `StopTriggerGuard` (`GetTransitionClipId` 0x00A69BA0 with argument 0,
/// called at 0x00A636B0 and 0x00A6ACF0): while a stop clip is held (mode 8) that clip's row (+0x5C), else the last one event
/// 25 named (+0x60).
fn travel_query_row(walker: &Walker) -> Option<i32> {
    let (mode, playing) = match walker.held {
        Some(held) if held.kind == Kind::Stop => (paragon_core::movement::ANIM_MODE_STOP, held.row),
        _ => (0, 0),
    };
    let id = paragon_core::movement::get_transition_clip_id(true, false, false, mode, playing, walker.stop_row);
    (id != 0).then_some(id)
}

/// `MovementController::StopClipTravelLeft` (0x00A636B0) for a creature, from its walker and its animation player: the clip is
/// the one the chooser names ([`travel_query_row`], `GetTransitionClipId` 0x00A69BA0 with argument 0: the stop clip
/// playing, else the one named), at its start, else, while the controller
/// stops (state 3), the clip it holds at its own time (the player's); a creature in combat plays no transition clip (the
/// combat trees' `Transition` node is empty), and one with no animation player (`player` none) has no anim controller.
pub fn stop_clip_travel_left(
    install: &Index,
    tree: Option<&ClipTree>,
    in_combat: bool,
    walker: &Walker,
    player: Option<&AnimationPlayer>,
) -> f32 {
    let (Some(tree), Some(player)) = (tree, player) else {
        return 0.0;
    };
    let gad_of = |row: i32| {
        let file = install.anim_clip(tree.appearance, tree.gender, row)?;
        crate::creature::root_motion::gad(install, &file)
    };
    let clip = match (travel_query_row(walker), walker.held, in_combat) {
        (_, _, true) => None,
        (Some(row), _, _) => gad_of(row).map(|gad| (gad, 0.0)),
        (None, Some(held), _) if walker.motion == Motion::Stopping => {
            gad_of(held.row).map(|gad| (gad, player.animation(held.node).map_or(0.0, |a| a.seek_time())))
        }
        _ => None,
    };
    crate::creature::root_motion::stop_clip_travel_left(
        true,
        walker.speed,
        clip.as_ref().map(|(gad, playhead)| (&**gad, *playhead)),
    )
}

/// The least a stop's travel is scaled to, and the part of it the stop band counts from (double 0x00AE7FE8).
const STOP_TRAVEL_FLOOR: f32 = 0.25;

/// The tolerance of the controller's comparisons (double 0x00AE09B0).
const EPSILON: f32 = 1e-6;

/// The stop's band (`FollowPath` 0x00A64350): with `remaining` the straight distance to the path's last point
/// (`DistanceToEnd` 0x00A63E80) and `travel` the stop clip's whole gob travel (`StopClipTravelLeft` 0x00A636B0), the
/// controller stops (state 3) when the remaining distance is under the travel; the travel is counted only while a
/// quarter of it is under the remaining distance (`StopTriggerGuard` 0x00A6ACF0, 0.25 the double 0x00AE7FE8), else it
/// is 0 and only arrival stops it. For a human's run stops (0.0958 m) the band is 0.024 to 0.096 m.
pub fn in_stop_band(remaining: f32, travel: f32) -> bool {
    let counted = if STOP_TRAVEL_FLOOR * travel < remaining {
        travel
    } else {
        0.0
    };
    remaining < counted + EPSILON
}

/// The stop clip's translation scale (`EnterStop` 0x00A6AD50): with nothing less than 0 left (`0 > remaining` or NaN
/// jumps past it, 0x00A6AD90: exactly 0 left is scaled), its travel made the distance left (the division is unguarded,
/// 0x00A6ADD3), a quarter of it at least (the double 0x00AE7FE8: a ratio under it is raised to it, 0x00A6ADE4; a NaN
/// ratio is kept), with no upper bound; 1 with less than 0 left. A clip that moves nothing is never given (`transition_clip`
/// in walk.rs: no stop clip), so the division by a travel of 0 is not met.
pub fn stop_translation_scale(remaining: f32, travel: f32) -> f32 {
    if remaining >= 0.0 {
        let ratio = remaining / travel;
        if ratio < STOP_TRAVEL_FLOOR {
            STOP_TRAVEL_FLOOR
        } else {
            ratio
        }
    } else {
        1.0
    }
}

/// The start's clip row and yaw scale (`EnterStart` 0x00A6AE30) for `angle`, the degrees between the move's direction
/// and the facing (`Vector::AngleBetween`), `left` its side (the turn bit 4) and `running` the target speed at the run's
/// (`IsRunSpeed` 0x00A69C70): under 45 degrees (0x00B59A6C) the straight start, 84 `pauserunf` or 85 `pausewalkf`; to
/// 157.5 (0x00B59A70) the 90-degree ones, 91/92 run right/left, 93/94 walk, the clip's turn scaled by angle / 90; beyond,
/// the 180-degree ones, 87/88 and 89/90, by angle / 180. Not ported: 86 `pausewalkb`, a start backwards (Paragon's
/// movers do not back).
pub fn start_row(angle: f32, left: bool, running: bool) -> (i32, f32) {
    let side = i32::from(left);
    let walk = 2 * i32::from(!running);
    if angle < 45.0 {
        (if running { 84 } else { 85 }, 1.0)
    } else if angle < 157.5 {
        (91 + side + walk, angle / 90.0)
    } else {
        (87 + side + walk, angle / 180.0)
    }
}

/// The start clip's translation scale (`EnterStart`): its travel shortened to the distance left when that is less, never
/// lengthened.
pub fn start_translation_scale(remaining: f32, travel: f32) -> f32 {
    if remaining > 0.0 && remaining < travel {
        remaining / travel
    } else {
        1.0
    }
}

/// The standing turn's least angle for a clip, degrees (`EnterTurnInPlace` 0x00A6AFF0, the literal 30.0).
pub const TURN_CLIP_ANGLE: f32 = 30.0;

/// The angle a desired facing must be off for a standing turn to begin, degrees (`SetDesiredFacing` 0x00A638B0, double
/// 0x00B596E0): core's.
pub const TURN_ANGLE: f32 = paragon_core::movement::TURN_ANGLE;

/// The standing turn's clip row (`EnterTurnInPlace`): none at 30 degrees or under; over, 61 `turnl90` to the left (turn
/// bit 4), 59 `turnr90` to the right, whatever the angle (the 180s, 58 and 60, are never used).
pub fn turn_row(angle: f32, left: bool) -> Option<i32> {
    (angle > TURN_CLIP_ANGLE).then_some(if left { 61 } else { 59 })
}

/// The turn clip's play rate (`EnterTurnInPlace`): the clip's `length` made `angle` / 120 seconds (0x00B59A78), at most
/// 1.3 (0x00B59AD0); with the combat flag 240 (0x00B59A7C) and 3.0 (0x00AE7130), which a turn out of combat never meets.
pub fn turn_rate(length: f32, angle: f32, combat: bool) -> f32 {
    let (base, most) = if combat { (240.0, 3.0) } else { (120.0, 1.3) };
    if angle <= EPSILON {
        return most;
    }
    (length * base / angle).min(most)
}

/// The turn clip's yaw scale (`EnterTurnInPlace`): its end turn made the angle, |angle / end yaw|; 0 for a clip with no
/// turn (0x00A6B10A).
pub fn turn_yaw_scale(angle: f32, end_yaw: f32) -> f32 {
    if end_yaw.abs() > EPSILON {
        (angle / end_yaw).abs()
    } else {
        0.0
    }
}

/// The controller's fast turn (`TurnTowardMovement` 0x00A63B20), run in every state but idle: toward `target` by at
/// most dt x 180 degrees / (0.4 - 0.28 |angle| / 180) seconds (doubles 0x00AE7128, 0x00B596E8), never past it. Radians.
pub fn fast_turn(facing: f32, target: f32, dt: f32) -> f32 {
    let angle = turn_between(facing, target);
    if angle.abs() <= EPSILON {
        return facing;
    }
    facing + paragon_core::staging::turn_step(angle.to_degrees(), dt).to_radians()
}

/// `CSSubActionHandler::TurnToward` (0x007A51F0) runs one `MovementController::Update` (0x00A644E0) itself on a copy of the
/// creature's frame, and sets the creature's orientation from it, when the byte at the movement controller's +0x74 is clear
/// (`CMP byte ptr [EDI+0x74], 0` at 0x007A534A). That is the creature's +0xAA4 (the controller sits at creature +0xA30), the
/// byte `CCCreature::SetVisible` stores its argument in (0x006AA8E2); the move update tests it too (0x007A94EC). A creature drawn has its
/// controller stepped by its own update alone (the anim controller's, `walk`); one not drawn gets this step too, in the command's
/// step. After `SetDesiredFacing` (0x00A638B0: state 4 from idle, the angle over [`TURN_ANGLE`]) the update's state 4 turns by
/// `TurnTowardMovement` ([`fast_turn`]) for the creature's update milliseconds (`MoveUpdateFrame` +0x34, `ObjectTimer` +8,
/// whole). Only the facing is written back: the step's place is dropped, as the exe's is. A creature moving (states 1, 2) or
/// stopping (3) is turned toward its way by its own update, not toward the facing asked.
pub fn turn_toward_update(walker: &mut Walker, drawn: bool, target: f32, update_ms: f32) {
    if drawn || !matches!(walker.motion, Motion::Idle | Motion::Turning) {
        return;
    }
    let dt = paragon_core::movement::ms_seconds(update_ms as i32);
    walker.facing = fast_turn(walker.facing, target, dt);
}

/// The angle from one facing to another, radians, -pi to pi (positive to the left).
pub fn turn_between(from: f32, to: f32) -> f32 {
    (to - from + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// A clip's event 25 (`MvmtSetTransition`), reached: the row its text names (0 for a name with no row), and whether the
/// clip raising it is a loop of the movement tree (its `.gad` moves nothing) rather than a transition clip.
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetTransition {
    pub entity: Entity,
    pub row: i32,
    pub from_loop: bool,
}

/// A clip's event 26 (`MvmtSetOffset`), reached: its text, the frame (at 30 a second) the walk and run loops next restart at
/// (`OnAnimEvent` 0x00A6BFA0 case 0x1A, whatever clip raises it).
#[derive(Message, Clone, Debug, PartialEq, Eq)]
pub struct SetOffset {
    pub entity: Entity,
    pub text: String,
}

/// A start clip's event 23 (`MvmtLock`, locked) or 24 (`MvmtUnlock`), reached (`OnAnimEvent` 0x00A6BFA0, cases 0x17 and 0x18, which
/// set the anim controller's byte +0x6E when the event's text is the name of the clip the controller plays): while the start
/// is locked, a controller that no longer moves (state 3, which gives no move flags) does not drop it to a stop
/// (`UpdateNoMotion` 0x00A6BCC0, mode 4).
#[derive(Message, Clone, Copy, Debug, PartialEq, Eq)]
pub struct MvmtLock {
    pub entity: Entity,
    pub locked: bool,
    /// The row the event's text names (`OnAnimEvent` sets the byte only where it is the playing clip's `AnimName`, the row at +0x5C).
    pub row: i32,
}

/// The event ids of `MvmtLock` and `MvmtUnlock`: `OnAnimEvent` 0x00A6BFA0 tests them as the cases 0x17 and 0x18 of its switch.
const LOCK: u32 = 0x17;
const UNLOCK: u32 = 0x18;
/// The event id of `MvmtSetTransition` (events.gda).
const SET_TRANSITION: u32 = 25;
/// The event id of `MvmtSetOffset`.
const SET_OFFSET: u32 = 26;

/// A clip's event 25s put into the Bevy clip (the clip's `.evt`), each raising [`SetTransition`].
///
/// `OnAnimEvent` (0x00A6BFA0, case 0x19) takes the raising clip's row: one of the run set {70, 71, 72, 66, 65}
/// (0x00B59A84) or the walk set (0x00B59A98) stores the name only while the controller moves (mode 2) with its branch
/// dominant; any other clip's is stored at once. INFERRED (#169): the raising clip's row is not known here, so a clip
/// whose `.gad` moves nothing is taken as a movement loop of the run set (a human's walk loop raises none), and one that
/// moves as a transition clip.
pub fn add_events(install: &Index, file: &str, events: &[daolib_sys::ClipEvent], clip: &mut AnimationClip) {
    for e in events.iter().filter(|e| e.id == SET_OFFSET) {
        let text = e.text.clone();
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(SetOffset {
                entity,
                text: text.clone(),
            });
        });
    }
    // The start clips' lock: only a transition clip is played as the anim controller's own (its text is that clip's name).
    for e in events.iter().filter(|e| e.id == LOCK || e.id == UNLOCK) {
        let locked = e.id == LOCK;
        let row = row_named(install, e.text.trim());
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(MvmtLock { entity, locked, row });
        });
    }
    let mut ours = events.iter().filter(|e| e.id == SET_TRANSITION).peekable();
    if ours.peek().is_none() {
        return;
    }
    let from_loop = crate::creature::root_motion::totals(install, file).is_none();
    for e in ours {
        let row = row_named(install, e.text.trim());
        clip.add_event_fn(e.time as f32, move |commands, entity, _time, _weight| {
            commands.write_message(SetTransition { entity, row, from_loop });
        });
    }
}

/// The anim_base row of an animation's name (`GdaTables`' lookup, 0x005CB780), 0 for none.
fn row_named(install: &Index, name: &str) -> i32 {
    static ROWS: OnceLock<HashMap<String, i32>> = OnceLock::new();
    let rows = ROWS.get_or_init(|| {
        let mut rows = HashMap::new();
        for id in install.table_rows("anim_base.gda").unwrap_or_default() {
            if let Ok(daolib_sys::Cell::Text(t)) = install.table_cell("anim_base.gda", id, "AnimName") {
                rows.entry(t.trim().to_ascii_lowercase()).or_insert(id);
            }
        }
        rows
    });
    rows.get(&name.to_ascii_lowercase()).copied().unwrap_or(0)
}

/// A transition row's clip and its root motion for a creature of an appearance and gender (`PlayTransition`'s test that
/// the row has a node, then `RootMotion::Start`'s that its `.gad` moves), read once a run.
#[derive(Resource, Default)]
pub struct ClipMotions(HashMap<(i32, i32, i32), Option<(Arc<Gad>, GadTotals)>>);

impl ClipMotions {
    pub fn of(&mut self, install: &Index, appearance: i32, gender: i32, row: i32) -> Option<(Arc<Gad>, GadTotals)> {
        self.0
            .entry((appearance, gender, row))
            .or_insert_with(|| {
                let file = install.anim_clip(appearance, gender, row)?;
                let gad = crate::creature::root_motion::gad(install, &file)?;
                let totals = crate::creature::root_motion::totals(install, &file)?;
                Some((gad, totals))
            })
            .clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fixture: a run stop's travel, metres.
    const FIXTURE_TRAVEL: f32 = 0.0958;
    /// Fixture: a distance left before the stop that is behind the creature, metres.
    const FIXTURE_BEHIND: f32 = -0.1;

    /// A human's run stop travels 0.0958 m: the band is a quarter of that to the whole.
    #[test]
    fn the_stop_band_is_a_quarter_to_the_whole_travel() {
        let travel = 0.0958;
        assert!(!in_stop_band(0.2, travel));
        assert!(!in_stop_band(0.097, travel));
        assert!(in_stop_band(0.095, travel));
        assert!(in_stop_band(0.03, travel));
        // Under a quarter the travel is not counted: only arrival stops it.
        assert!(!in_stop_band(0.02, travel));
        // No stop clip: only arrival.
        assert!(!in_stop_band(0.01, 0.0));
        assert!(in_stop_band(0.0, 0.0));
    }

    #[test]
    fn the_start_clip_goes_by_the_angle() {
        assert_eq!(start_row(0.0, false, true), (84, 1.0));
        assert_eq!(start_row(44.9, true, true).0, 84);
        assert_eq!(start_row(10.0, false, false).0, 85);
        assert_eq!(start_row(45.0, false, true), (91, 0.5));
        assert_eq!(start_row(90.0, true, true), (92, 1.0));
        assert_eq!(start_row(90.0, false, false).0, 93);
        assert_eq!(start_row(90.0, true, false).0, 94);
        assert_eq!(start_row(157.4, false, true).0, 91);
        assert_eq!(start_row(157.5, false, true).0, 87);
        assert_eq!(start_row(180.0, true, true), (88, 1.0));
        assert_eq!(start_row(170.0, true, false).0, 90);
        assert!((start_row(135.0, false, true).1 - 1.5).abs() < 1e-6);
    }

    /// `EnterStop` 0x00A6AD50 at 0x00A6AD90: exactly nothing left is scaled too, to the floor; only less than nothing keeps 1.
    #[test]
    fn enter_stop_scales_with_nothing_left() {
        assert_eq!(stop_translation_scale(0.0, FIXTURE_TRAVEL), STOP_TRAVEL_FLOOR);
        assert_eq!(stop_translation_scale(FIXTURE_BEHIND, FIXTURE_TRAVEL), 1.0);
    }

    #[test]
    fn the_scales() {
        // The start's travel shortened, never lengthened.
        assert_eq!(start_translation_scale(0.186, 0.372), 0.5);
        assert_eq!(start_translation_scale(5.0, 0.372), 1.0);
        assert_eq!(start_translation_scale(0.0, 0.372), 1.0);
        // The stop's made the distance left, at least a quarter, no upper bound.
        assert!((stop_translation_scale(0.0479, 0.0958) - 0.5).abs() < 1e-6);
        assert_eq!(stop_translation_scale(0.01, 0.0958), 0.25);
        assert!((stop_translation_scale(0.1916, 0.0958) - 2.0).abs() < 1e-5);
        // The turn's yaw made the angle.
        assert!((turn_yaw_scale(45.0, -90.0) - 0.5).abs() < 1e-6);
        assert!((turn_yaw_scale(170.0, 90.0) - 170.0 / 90.0).abs() < 1e-6);
        assert_eq!(turn_yaw_scale(45.0, 0.0), 0.0);
        // The chooser: the pause is none.
        assert_eq!(stop_row(1), None);
        assert_eq!(stop_row(0), None);
        assert_eq!(stop_row(74), Some(74));
    }

    /// A 0.8 s turn clip: 90 degrees at 1.067 (0.75 s), 45 at the cap 1.3, 180 at 0.533 (1.5 s); the clip only over 30.
    #[test]
    fn the_turn_takes_angle_over_120_seconds() {
        assert!((turn_rate(0.8, 90.0, false) - 1.0667).abs() < 1e-3);
        assert_eq!(turn_rate(0.8, 45.0, false), 1.3);
        assert!((turn_rate(0.8, 180.0, false) - 0.5333).abs() < 1e-3);
        assert!((0.8 / turn_rate(0.8, 170.0, false) - 170.0 / 120.0).abs() < 1e-3);
        assert_eq!(turn_rate(0.8, 45.0, true), 3.0);
        assert_eq!(turn_row(30.0, true), None);
        assert_eq!(turn_row(31.0, true), Some(61));
        assert_eq!(turn_row(170.0, false), Some(59));
    }

    /// The human's clips from the install: the run stops' travel (the band's), the turns' end yaws by their side, and the
    /// event 25 names found as rows.
    #[test]
    fn the_human_clips_from_the_install() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        let mut motions = ClipMotions::default();
        // Appearance 1, the human male.
        for row in [74, 75] {
            let (_, t) = motions.of(&install, 1, 1, row).expect("a run stop");
            assert!(
                (t.travel - 0.0958).abs() < 0.005 && (t.length - 2.267).abs() < 0.01,
                "{row}: {t:?}"
            );
        }
        let (_, left) = motions.of(&install, 1, 1, 61).expect("turnl90");
        let (_, right) = motions.of(&install, 1, 1, 59).expect("turnr90");
        assert!(left.end_yaw > 80.0 && right.end_yaw < -80.0, "{left:?} {right:?}");
        let (_, start) = motions.of(&install, 1, 1, 84).expect("pauserunf");
        assert!((start.travel - 0.372).abs() < 0.01, "{start:?}");
        // No walk start has a node.
        assert!(install.anim_clip_in_tree("movement.anb", 85).is_none());
        assert_eq!(row_named(&install, "runpausefl"), 74);
        assert_eq!(row_named(&install, "runpausefr"), 75);
        assert_eq!(row_named(&install, "pause"), 1);
        assert_eq!(row_named(&install, "shuffle"), 97);
    }

    /// `StopClipTravelLeft` (0x00A636B0) for a creature, the clip it reads: the one `GetTransitionClipId(0)` names, from its
    /// start (0x00A636E5); with none named, the held clip at its own time only while stopping (state 3, 0x00A636FD-0x00A6370C),
    /// else 0 (0x00A63704); a named id with no clip is 0 (0x00A63714).
    #[test]
    fn stop_clip_travel_left_reads_the_named_clip_from_its_start_or_the_held_one_while_stopping() {
        let Some(install) = crate::test_support::install() else {
            return;
        };
        // Appearance 1, the human male.
        let tree = ClipTree {
            appearance: 1,
            gender: 1,
        };
        let player = AnimationPlayer::default();
        // A run stop named (row 74): its whole travel, 0.0958 m.
        let walker = Walker {
            speed: 3.0,
            stop_row: 74,
            ..Default::default()
        };
        let named = stop_clip_travel_left(&install, Some(&tree), false, &walker, Some(&player));
        assert!((named - 0.0958).abs() < 0.005, "{named}");
        // None named, not stopping: 0.
        let node = AnimationNodeIndex::new(1);
        let held = Held {
            kind: Kind::Start,
            row: 84,
            node,
        };
        let walker = Walker {
            speed: 3.0,
            held: Some(held),
            ..Default::default()
        };
        assert_eq!(
            stop_clip_travel_left(&install, Some(&tree), false, &walker, Some(&player)),
            0.0
        );
        // None named, stopping: the held clip (pauserunf, 0.372 m) at its own time, less than the whole further on.
        let walker = Walker {
            speed: 3.0,
            held: Some(held),
            motion: Motion::Stopping,
            ..Default::default()
        };
        let at_start = stop_clip_travel_left(&install, Some(&tree), false, &walker, Some(&player));
        assert!((at_start - 0.372).abs() < 0.01, "{at_start}");
        let mut playing = AnimationPlayer::default();
        playing.play(node).seek_to(0.2);
        let further = stop_clip_travel_left(&install, Some(&tree), false, &walker, Some(&playing));
        assert!(further < at_start && further >= 0.0, "{further} against {at_start}");
        // A named id with no clip: 0.
        let walker = Walker {
            speed: 3.0,
            stop_row: 99_999,
            ..Default::default()
        };
        assert_eq!(
            stop_clip_travel_left(&install, Some(&tree), false, &walker, Some(&player)),
            0.0
        );
    }

    #[test]
    fn the_fast_turn_never_overshoots() {
        let dt = 1.0 / 60.0;
        // 90 degrees: 692 degrees a second at first.
        let after = fast_turn(0.0, std::f32::consts::FRAC_PI_2, dt);
        assert!((after.to_degrees() - 692.3 * dt).abs() < 0.1, "{}", after.to_degrees());
        let mut f = 0.0;
        for _ in 0..60 {
            f = fast_turn(f, 1.0, dt);
        }
        assert!((f - 1.0).abs() < 1e-6);
    }
}
