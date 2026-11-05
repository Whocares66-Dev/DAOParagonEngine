//! The attack command (DAOLib dev/COMBAT.md, "The attack command"; dev/TURN_BASED.md, "How
//! close a melee attack strikes from"). One command is one swing: the attacker walks into reach
//! of its target, turns to face it, the scripts resolve the blow in COMMAND_PENDING
//! (`paragon_core::attack_pending`), the swing plays, its impact sends the attacker
//! ATTACK_IMPACT per hand (`paragon_core::attack_impact`), and the command ends with
//! COMMAND_SUCCESSFUL, after which the AI queues the next. A ranged weapon's attacker (Type 5 or 6, a
//! bow or a staff) approaches into its band and shoots (sub-action 15); a melee one walks to its place on
//! the target's melee ring (melee_ring.rs; the places' layout is read, DAOLib dev/TURN_BASED.md:201-247). Stand-ins, each
//! marked below: the turn to face is at
//! once (the engine turns to within a degree); the swing is anim_combat's Attack v1 or Miss v1 (the
//! engine's pick by the results, 0x0069F530, is not read); and the impact comes at a fixed
//! fraction of the swing where the clip's file cannot be read (the engine's is the clip's animation event 1).

use super::abilities::PROJECTILE_HEIGHT;
use super::approach::{Approach, Cx, Ranged, Walk, ranged_goal};
use super::install_data::InstallData;
use super::move_update::reach_asked;
use super::performer::{BLEND, MOVE_BLEND, Performer, TRANSITION_BLEND};
use super::{ScriptCache, ScriptTrace, ScriptWorld, with_functions};
use crate::creature::clipset::ClipSet;
use crate::movement::transition::{TURN_ANGLE, turn_between};
use bevy::prelude::*;
use paragon_core::{CommandData, SUCCESSFUL, USE_ABILITY, World};
use std::time::Duration;

/// anim_combat's Attack v1 and Miss v1: the swings an attack plays, for a hit and a miss.
pub(super) const ATTACK_SWING: i32 = 107;
/// The swings a creature is given clips for (level.rs).
pub const SWINGS: [i32; 10] = [107, 106, 138, 139, 140, 102, 105, 182, 191, 192];

/// The swings' rows and the weapon hands they are for (nosynccombatanims, table 104: WeaponWield 1
/// the main hand's, 2 the off hand's, as a dual wielder's "|Left" clips): the hits, then the misses.
pub(super) const HIT_ROWS: [(i32, u8); 6] = [(107, 1), (106, 1), (138, 1), (139, 2), (140, 2), (102, 2)];
pub(super) const MISS_ROWS: [(i32, u8); 4] = [(105, 1), (182, 1), (191, 2), (192, 2)];

/// A swing clip's events: when the blow lands (1 AttackImpact) and when its target reacts (2
/// AttackImpactReaction), seconds into the clip. Every `mh_c.*_atk_v*` clip has event 1, the two-handers' too
/// (tw_atk_v1 to v3 at 1.27, 1.20, 1.07 s, sw_atk_v1 and v2 at 0.97 and 1.20: lib-agent-2, cbt-ev Q4, which corrects
/// ANIMATION.md); the half-swing stand-in is only for a clip whose file cannot be read.
pub fn swing_events(install: &daolib_sys::Index, file: &str) -> SwingEvents {
    let _phase = daolib_sys::profile::phase("swing_events");
    let stem = file.strip_suffix(".ani").unwrap_or(file);
    let events = install
        .read(&format!("{stem}.evt"))
        .ok()
        .and_then(|b| daolib_sys::clip_events(&b).ok())
        .unwrap_or_default();
    SwingEvents::of(&events)
}

/// A swing clip's events as the swing uses them: every AttackImpact (event 1) with the hand it is for, in time order, and
/// the first AttackImpactReaction (event 2).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SwingEvents {
    /// Seconds into the clip and the hand (0 main, 1 off) of each event 1. A clip may carry several: the rage demon's
    /// atk_v3 has a "|Left" one at 0.53 s and a plain one at 1.17 s.
    pub impacts: Vec<(f32, usize)>,
    pub react: Option<f32>,
}

impl SwingEvents {
    pub fn of(events: &[daolib_sys::ClipEvent]) -> SwingEvents {
        let mut impacts: Vec<(f32, usize)> = events
            .iter()
            .filter(|e| e.id == 1)
            .map(|e| (e.time as f32, paragon_core::impact_hand(&e.text)))
            .collect();
        impacts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let react = events.iter().find(|e| e.id == 2).map(|e| e.time as f32);
        SwingEvents { impacts, react }
    }
}
/// A swing's length when neither the scripts (SetAttackDuration) nor a clip gives one.
const SWING_SECONDS: f32 = 1.5;
/// Stand-in, for a clip with no readable event 1: the impact at this fraction of the swing.
pub(super) const IMPACT_AT: f32 = 0.5;
/// How far the target may move from where the approach was walking before a new path is found.
const REPATH: f32 = 0.5;
/// A melee approach is found again when its place has moved: by any amount while the place is within
/// this far of the walker, else by more than `PLACE_FAR_MOVE` (the exe's `0x007A50F0`, floats
/// `0x00C0F6BC` and `0x00C0F6C0`; DAOLib dev/TURN_BASED.md, "An approach"). The 0.05 m of "any amount" is
/// ours, against the floating point's noise.
const PLACE_NEAR: f32 = 4.0;
const PLACE_FAR_MOVE: f32 = 1.5;
const PLACE_NOISE: f32 = 0.05;
/// `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`.
pub(super) const NO_SPACE: i32 = -5;
// A melee approach's arrival is `paragon_core::on_place` (the move update's WithinBand of the place, 0x007A9130);
// InMeleeReach is only its early way out (0x007AA749 on the first run, 0x007AA8CF before each re-path): a wolf's
// place (its `MeleeRingOffset` 0.4 in the stand radius) lies outside InMeleeReach by design, and the swing's
// InStrikingReach, a metre wider, lets the blow land from there (DAOLib dev/TURN_BASED.md).

/// Whether the approach's standing limit is the one second (`Stall::stood`'s `quick`): the combat data's first dword, the
/// combat state (`CCCreature::SetCombatState` 0x006AE0A0 stores it there), and the byte at +0xCFC both set, else doubled
/// (`0x007A9130`, `0x007A9812`-`0x007A9830`). The byte (`CCCreature::UpdateByte0xCFC` `0x006A42E0`, read whole) is
/// cleared; then, the creature's model object (`0x006958D0`: the `+0x70` holder's slot `0x60`, its `[+0x18]+4`) being
/// non-null (else it stays clear and nothing more is asked), it is set when that object's flag word has bit 0x20 (slot
/// `0xA4`, `0x0054F850` on GraphicsStructures::Object's +8 vtable: Object+0x260), or the `CAppearance` (`+0x7B0`) has
/// apr_base row 14 (`+0x58`: Wisp), or the visual effect whose id is at `+0xA08` (the selection ring `0x006A5F90` places,
/// `vfx_base` 30002 and up, from `0x006AAC50`) has that bit. The byte also lets the creature skip the update throttle
/// (`0x006A5200`). That bit 0x20 is the model drawn (as an emitter's `UpdateOnlyWhenVisible` reads it, DAOLib
/// dev/EFFECTS.md) is inferred; every creature here is taken as drawn, so the byte is set and the combat state decides.
pub(crate) fn fighting(world: &paragon_core::World, object: u32) -> bool {
    world
        .get(object)
        .and_then(|o| o.state.get("combat_state"))
        .is_some_and(|s| *s != 0)
}

/// Whether the path to `goal` is to be found again for a goal now at `now`.
pub(super) fn goal_moved(goal: Option<Vec2>, here: Vec2, now: Vec2, melee: bool) -> bool {
    let Some(goal) = goal else {
        return true;
    };
    let moved = goal.distance(now);
    if !melee {
        moved > REPATH
    } else if here.distance(now) < PLACE_NEAR {
        moved > PLACE_NOISE
    } else {
        moved > PLACE_FAR_MOVE
    }
}

/// Whether a point may be a place on a melee ring for an attacker of PersonalSpace `space` (the exe's fit test,
/// `MeleeRing::PointFits` 0x007CB0E0: ground under a 60 degree slope, and no cell within the attacker's PersonalSpace
/// unwalkable or under a creature's stamp: IsFree 0x00A46FC0 with flags 1 and 0, `WalkGrid::is_free_with`; the radius is the
/// claim's `space`, passed by `MeleeRing::Claim` 0x007CC2B0 through `MeleeRing::StandPoint` 0x007CBA90, read 2026-10-24; the
/// slope is not tested). Any point where the level has no walk grid.
fn ring_fits(grid: Option<&crate::movement::walk::Grid>, p: [f32; 2], space: f32) -> bool {
    let Some(g) = grid else {
        return true;
    };
    g.0.is_free_with(Vec2::from_array(p), space, true, false)
}

/// The walls of a melee ring as `CCCreature::RefreshMeleeRing` (0x006AC510) asks the walk grid for them: the whole ring clear
/// (0x00A46FC0 with the ring's radius and flags 0 and 0) and a place's wedge clear (0x00A471E0, `WalkGrid::triangle_clear`).
/// Open everywhere where the level has no walk grid (as `ring_fits`).
pub(super) fn ring_walls_refresh(grid: Option<&crate::movement::walk::Grid>, f: &mut paragon_core::Functions<'_>) {
    let ring_clear = |c: [f32; 2], r: f32| grid.is_none_or(|g| g.0.is_free_with(Vec2::from_array(c), r, false, false));
    let wedge_clear = |t: [[f32; 2]; 3]| grid.is_none_or(|g| g.0.triangle_clear(t.map(Vec2::from_array)));
    paragon_core::refresh_melee_bodies(
        f,
        &paragon_core::RingWalls {
            ring_clear: &ring_clear,
            wedge_clear: &wedge_clear,
        },
    );
}

/// The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot`): none where
/// the ring has no room.
pub(super) fn melee_place(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    grid: Option<&crate::movement::walk::Grid>,
    attacker: u32,
    target: u32,
) -> Option<Vec2> {
    with_functions(world, install, cache, talks, |f| {
        let space = paragon_core::per_space(f, attacker);
        paragon_core::melee_ring_spot(f, attacker, target, true, &|p| ring_fits(grid, p, space))
    })
    .map(Vec2::from_array)
}
/// An approach's timeout (`COMMAND_FAILED_TIMEOUT`, -10), only where the command carries one in its float 5 (DAOLib
/// dev/TURN_BASED.md, "What ends an approach otherwise": `WR_AddCommand` gives the AI's commands 10 s, 5 s or 1 s and
/// followers' none; counted from the approach's first run, the creature's +0xCEC). With none, nothing but the standing
/// counter (-4) and the ring (-5) end it. Seen in play: the AI's attacks and abilities ending -10 after 1.00 s.
pub(super) fn approach_timeout(command: &CommandData) -> Option<f32> {
    command.floats.get(5).copied().filter(|t| *t > 0.0)
}
pub(super) const TIMEOUT: i32 = -10;

/// A creature's attack command under way.
pub(super) struct AttackState {
    /// The command's id, to see it has not been cleared under the attack.
    pub(super) command: u64,
    pub(super) target: u32,
    /// The walk into reach (approach.rs; the AIMaster time slice, DAOLib dev/TURN_BASED.md:209).
    pub(super) approach: Approach,
    /// The approach is over and the turn to face (sub-action 39) has begun: the arrival is not asked again, as the exe's
    /// sub-actions are separate (0x007A6150 queues them in a row).
    pub(super) turning: bool,
    pub(super) swing: Option<SwingState>,
}

/// anim_base's `Aim` and `Fire`, the steps 37 of a ranged shot (`0x007A4DD0`, DAOLib src/dao/Animation.cpp).
pub(super) const AIM: i32 = 249;
pub(super) const FIRE: i32 = 243;
/// anim_base's `Withdraw`, Fire's `TransitionTo` (Fire 243 -> 248 -> 1, the pause, which loops): the Fire step runs on into it
/// (`AnimationStepLength`, 0x006957A0: the clip plus what it runs on into, up to the first loop; DAOLib dev/ANIMATION.md and
/// src/dao/Animation.cpp). Bow: Fire 0.433 s + Withdraw 0.333 s = the 766 ms seen in play.
pub(super) const WITHDRAW: i32 = 248;
/// anim_base's `Aim Loop`, Aim's TransitionTo (a loop): what a shot holds through SetAimLoopDuration's wait. Seen in play
/// (Eluvian's animation.played, a bandit archer at 8 m): Aim 249 at 1.044 for 1.50 s, Aim Loop 242 for 0.30 s, Fire 243 for
/// 0.43 s, Withdraw 248 for 0.33 s, Pause; the arrow's attack_impact about 0.1 s after Fire begins.
pub(super) const AIM_LOOP: i32 = 242;

/// The swing played: the scripts' results, when it lands and when it ends.
pub(super) struct SwingState {
    pub(super) swing: paragon_core::Swing,
    /// A melee swing (the evade's gate: not a shot).
    pub(super) melee: bool,
    /// The clip's AttackImpactReaction (event 2): when the target reacts to a miss, and whether it has.
    react_at: Option<f32>,
    reacted: bool,
    /// The blows of the swing, each at its clip event (a shot's one arrow: every hand).
    impacts: Vec<Impact>,
    until: f32,
    /// The clips that follow the first, in order: when each begins, its animation row (found in the figure's clips when it
    /// plays), whether it loops and its fade in (a shot's Aim Loop, Fire and Withdraw).
    steps: Vec<(f32, i32, bool, Duration)>,
    /// A shot's aim wait, sub-action 6, from when until when; none for a swing.
    aim_wait: Option<(f32, f32)>,
    /// A shot's projectile, for its sounds: none for a swing or a weapon without one.
    shot: Option<Shot>,
    /// The creature's seconds out of the scene (`paragon_core::scene_away`) the events have been put back for.
    away: f64,
}

impl SwingState {
    /// Puts the clip's events back by the seconds the creature has been out of the scene since last asked: its animation
    /// was not running, so its steps, its reaction, the projectile's load and launch and the blows that fall to it fall that
    /// much later. An arrow already away is the projectile's own, and the command's end, its sub-action's wait, is not the
    /// animation's.
    fn wait_for_scene(&mut self, away: f64) {
        let lost = (away - self.away) as f32;
        self.away = away;
        if lost <= 0.0 {
            return;
        }
        for step in &mut self.steps {
            step.0 += lost;
        }
        if let Some(at) = self.react_at.as_mut() {
            *at += lost;
        }
        let arrow_away = self.shot.as_ref().is_some_and(|s| s.launched);
        if let Some(shot) = self.shot.as_mut().filter(|s| !s.launched) {
            shot.launch_at += lost;
            if let Some(load) = shot.load_at.as_mut() {
                *load += lost;
            }
        }
        if !arrow_away {
            for impact in self.impacts.iter_mut().filter(|i| !i.done) {
                impact.at += lost;
            }
        }
    }
}

/// One AttackImpact of a swing: when it falls, the hand whose record it raises (none: every hand's, a shot's), and whether it has.
struct Impact {
    at: f32,
    hand: Option<usize>,
    done: bool,
}

/// A ranged attack's projectile, heard (creature_sound's `ProjectileSound`): its prj_base row, when it leaves (Fire's
/// ProjectileFire event), how long it flies, and whether it has left.
struct Shot {
    row: i32,
    launch_at: f32,
    /// The arrow's key among the shooter's (arrows.rs): its first launch time, which a wait for the scene moves on.
    key: u32,
    seconds: f32,
    launched: bool,
    /// The row's flight, and the distance the arrow must fly before its static test runs (`arrow_sweep_skip`).
    flight: Option<paragon_core::Flight>,
    skip: f32,
    /// The arrow in flight once launched, the time of its last step, whether it has reached its aim, and where it was
    /// stopped by a wall or an object (the host draws it stuck there: `ProjectilePhase::Arrived`).
    arrow: Option<paragon_core::Flying>,
    last: f32,
    arrived: bool,
    stuck: Option<paragon_core::ArrowStop>,
    /// A miss's fixed destination (`paragon_core::miss_destination`, 0x007E76D0): the arrow flies straight at it, not at the
    /// target, and its impact comes where a wall stops it (DAOLib dev/COMBAT.md:177).
    miss: Option<[f32; 3]>,
    /// When the arrow is made and held at the shooter's Prop01 (the shot's ProjectileLoad, 0x007E6F70), and whether it is:
    /// drawn from then (arrows.rs).
    load_at: Option<f32>,
    held: bool,
}

impl Shot {
    /// The arrow's own key among the shooter's (arrows.rs): its launch time.
    fn key(&self) -> u32 {
        self.key
    }
}

/// Stand-in where the shooter has no Prop01 node posed (`CreatureData::prop01` is the arrow's launch, 0x007E80E0): its
/// height measured from vanilla's sweep watch (DAOLib #229, hurlock archers: the first rays at z 0.92 to 0.95).
const ARROW_LAUNCH_HEIGHT: f32 = 0.95;
/// Stand-in where the target has no CrustHook1 posed (`crust_nodes`, the aim's hook, 0x007E6F00): measured the same way
/// (rays ending at z 1.35 to 1.40 over a human hero's feet).
const ARROW_AIM_HEIGHT: f32 = 1.4;

/// The aim point of an arrow at a target: its CrustHook1 as the host last posed it (the hook the projectile sets as its aim,
/// 0x007E6F4A), else its feet plus the stand-in height. None where the target is gone.
fn arrow_aim_of(world: &World, target: u32) -> Option<[f32; 3]> {
    world.get(target).map(|o| {
        o.creature.crust_nodes.iter().find(|(id, _)| *id == 1).map_or(
            [o.position[0], o.position[1], o.position[2] + ARROW_AIM_HEIGHT],
            |(_, at)| *at,
        )
    })
}

/// Whether a ranged use sees its target (`Combat::LineOfSight`, 0x0067C750), shared by a ranged attack's approach
/// (sub-action 15) and a projectile ability's (the same sub-action, its flag 7): a creature target by the eye-to-eye
/// ray of the attack's own ends (mask 0x24, creatures not blocking); a placeable by the placeable branch's ray (mask 4, `Ground::placeable_clear`),
/// from the attacker's eye to its place. Clear where the level has no collision.
pub(super) fn shot_sight(
    ground: Option<&crate::movement::ground::Ground>,
    world: &World,
    attacker: u32,
    target: u32,
    ends: Option<([f32; 3], [f32; 3])>,
) -> bool {
    ground.is_none_or(|g| match (world.get(attacker), world.get(target)) {
        // A creature target: the attack's own ray (`paragon_core::attack_sight_ends`), not perception's.
        (Some(_), Some(t)) if ends.is_some() => {
            let (from, to) = ends.unwrap_or_default();
            g.attack_sight(from, to, target, t.position)
        }
        (Some(a), Some(t)) if t.kind != paragon_core::ObjectType::Creature => g.placeable_clear(
            [a.position[0], a.position[1], a.position[2] + paragon_core::EYE_HEIGHT],
            t.position,
            target,
        ),
        _ => g.sees(world, attacker, target),
    })
}

/// The aim's widest angle between the shooter's facing and its target, in degrees (0x00B2117C).
const AIM_CONE: f32 = 67.5;

/// Whether what lies `to` from a creature of this facing is past the aim's cone (`CSSubActionHandler::AimWait` 0x007A2410: the
/// direction is three-dimensional, the facing flat). The walker's facing, in radians: `atan2(-x, y)`.
fn past_aim_cone(facing: f32, to: Vec3) -> bool {
    let facing = Vec3::new(-facing.sin(), facing.cos(), 0.0);
    facing.angle_between(to.normalize_or_zero()).to_degrees() > AIM_CONE
}

/// One run of the aim's wait, sub-action 6 (`CSSubActionHandler::AimWait` 0x007A2410; DAOLib dev/ABILITIES.md, "The aim"):
/// the status it fails with, none while it goes on. A dead target -7; no line of sight or past the cone -1. A target
/// that has gone does not fail: the aim goes on at `point`, the sub-action's vector 0, none where the host keeps none
/// (an attack's: nothing is then tested, inferred).
/// Inferred: the sight of a point (0x0067C700) is unread, so a point has only the cone.
pub(super) fn aim_wait_failure(
    ground: Option<&crate::movement::ground::Ground>,
    world: &World,
    shooter: u32,
    target: u32,
    ends: Option<([f32; 3], [f32; 3])>,
    point: Option<Vec3>,
    facing: f32,
) -> Option<i32> {
    let here = Vec3::from_array(world.get(shooter)?.position);
    let there = match world.get(target) {
        Some(t) => {
            if world.creature_dead(target) {
                return Some(paragon_core::TARGET_DESTROYED);
            }
            if !shot_sight(ground, world, shooter, target, ends) {
                return Some(paragon_core::FAILED);
            }
            Vec3::from_array(t.position)
        }
        None => point?,
    };
    past_aim_cone(facing, there - here).then_some(paragon_core::FAILED)
}

/// What an attack needs of the frame besides the attacker's own components.
pub(super) struct Attacking<'a> {
    pub(super) ground: Option<&'a crate::movement::ground::Ground>,
    pub(super) now: f32,
    /// The frame's milliseconds, the creature's own (`Time`).
    pub(super) ms: f32,
    pub(super) grid: Option<&'a crate::movement::walk::Grid>,
    pub(super) world: &'a mut ScriptWorld,
    pub(super) install: &'a daolib_sys::Index,
    pub(super) cache: &'a mut ScriptCache,
    pub(super) talks: Option<&'a crate::conversation::dialogue::Talks>,
    pub(super) trace: &'a mut ScriptTrace,
    pub(super) log: bool,
    /// The projectiles' sounds of the frame, written once the creatures are done.
    pub(super) shots: &'a mut Vec<crate::audio::creature_sound::ProjectileSound>,
    /// The arrows of the frame, for their drawing (arrows.rs).
    pub(super) arrows: &'a mut Vec<crate::render::arrows::ArrowSeen>,
}

impl Attacking<'_> {
    fn say(&mut self, line: String) {
        if self.log {
            info!("{line}");
        }
        self.trace.push(line);
    }

    /// The attack ends with a status: the command completed (if it is still the one under way),
    /// the creature stopped and standing.
    fn end(&mut self, object: u32, status: i32, body: &mut Body<'_>) {
        let command = body.performer.attack.take().map(|a| a.command);
        self.world.0.melee.release(object, None);
        let current = self.world.0.get(object).and_then(|o| o.current.as_ref()).map(|c| c.id);
        if command.is_some() && command == current {
            self.world.0.complete(object, status);
        }
        // The attack's end (AttackEnd 0x00746B30, DAOLib dev/COMBAT.md): a creature with a ranged weapon (HasRangedWeapon
        // 0x006A2AD0: humanoid, main hand Type 5 or 6) plays row 1, the pause, through its slot 44 at speed 1.0 with the
        // blend code -2.0 (0x00AFF63C), a fade over a fifth of the clip, before the shared end. Inferred: a melee
        // attacker's pause comes from its animation tree and is `stand`'s stand-in here; the handler's skip when its
        // field +0x50 is 1 is not modelled (its meaning unread). ClearRootMotionFlags (0x006A3CD0) has no per-command
        // flags in creature/root_motion.rs to clear.
        let ranged = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_core::ranged_range(f, object)
        })
        .is_some();
        if ranged {
            body.stand_blended(PAUSE_ROW);
        } else {
            body.stand();
        }
        let now = self.now;
        self.say(format!("{now:.2} s: object {object} ends its attack: {status}"));
    }

    /// One frame of a creature's attack: its approach, its swing, or its end.
    pub(super) fn carry_out(&mut self, object: u32, body: &mut Body<'_>) {
        let now = self.now;
        let Some(state) = body.performer.attack.as_mut() else {
            return;
        };
        let target = state.target;
        // Cleared under it (ClearAllCommands, a deathblow put in front): nothing more to do.
        let current = self
            .world
            .0
            .get(object)
            .and_then(|o| o.current.as_ref())
            .map(|c| (c.id, c.kind));
        if current.map(|c| c.0) != Some(state.command) {
            body.performer.attack = None;
            self.world.0.melee.release(object, None);
            // An ability put in its place plays its own clips, perhaps already this frame (`use_abilities`): standing here
            // would put the pause over its cast (Wynne's Glyph of Paralysis ordered over her attack showed no Cast Area 247).
            // So does an ExecuteEffect (its effect's pose, `effect_poses`).
            if current.is_some_and(|c| c.1 == USE_ABILITY || c.1 == paragon_core::EXECUTE_EFFECT) {
                body.walker.path.clear();
                body.walker.next = 0;
            } else {
                body.stand();
            }
            self.say(format!("{now:.2} s: object {object}'s attack is cleared"));
            return;
        }
        // A shot's aim wait, each run until it is over (0x007A2410).
        if state
            .swing
            .as_ref()
            .and_then(|s| s.aim_wait)
            .is_some_and(|(from, to)| now >= from && now < to)
        {
            let ends = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::attack_sight_ends(f, object, target)
            });
            let failure = aim_wait_failure(
                self.ground,
                &self.world.0,
                object,
                target,
                ends,
                None,
                body.walker.facing,
            );
            if let Some(status) = failure {
                self.end(object, status, body);
                return;
            }
        }
        // The swing: its impact (stand-in: at a fixed fraction of it), then its end.
        if let Some(s) = state.swing.as_mut() {
            // The clip's events are the animation's: it does not advance while the creature is out of the scene (the band
            // pass's show distance), so they wait for its return, while the command's own time goes on.
            s.wait_for_scene(paragon_core::scene_away(&self.world.0, object));
            while let Some(&(at, row, repeat, blend)) = s.steps.first()
                && now >= at
            {
                s.steps.remove(0);
                if let Some(&(node, _)) = body.performer.clips.get(&row) {
                    let active = body.transitions.play(body.player, node, blend);
                    if repeat {
                        active.repeat();
                    }
                }
            }
            if !s.reacted
                && let Some(at) = s.react_at
                && now >= at
            {
                s.reacted = true;
                if s.swing.missed() {
                    body.performer.evade_for = Some(target);
                }
            }
            // Made at the shot's ProjectileLoad and held at the hand until it leaves (0x007E6F70; HideLaunch, the
            // alpha 0 while held, is off for arrows and bolts).
            if let Some(shot) = s.shot.as_mut()
                && !shot.launched
                && shot.load_at.is_some_and(|t| now >= t)
                && now < shot.launch_at
            {
                // `OnAnimEventProjectileLoad` (0x006B6F60): the made projectile queued, the look-at's loaded set on.
                if !shot.held
                    && let Some(o) = self.world.0.get_mut(object)
                {
                    o.creature.loaded.load(shot.key());
                }
                shot.held = true;
                self.arrows.push(crate::render::arrows::ArrowSeen {
                    shooter: object,
                    key: shot.key(),
                    row: shot.row,
                    phase: crate::render::arrows::ArrowPhase::Held,
                });
            }
            if let Some(shot) = s.shot.as_mut()
                && !shot.launched
                && now >= shot.launch_at
            {
                shot.launched = true;
                shot.last = now;
                // `RaiseProjectileLaunched` (0x006AFA40): the look-at's byte cleared, the oldest queued projectile popped.
                if let Some(o) = self.world.0.get_mut(object) {
                    o.creature.loaded.launched();
                }
                shot.arrow = self.world.0.get(object).map(|o| {
                    paragon_core::Flying::new(o.creature.prop01.unwrap_or([
                        o.position[0],
                        o.position[1],
                        o.position[2] + ARROW_LAUNCH_HEIGHT,
                    ]))
                });
                // A miss (result 3 alone) is retargeted at the release (0x007E822A -> 0x007E76D0): a fixed point past the target.
                if s.swing.hands[0].result == paragon_core::RESULT_MISS
                    && let (Some(arrow), Some(aim)) = (shot.arrow, arrow_aim_of(&self.world.0, target))
                {
                    let angle = self.world.0.random_below(180) as f32;
                    let unit = self.world.0.random_below(32768) as f32 / 32767.0;
                    shot.miss = Some(paragon_core::miss_destination(arrow.at, aim, angle, unit));
                    // The impact comes when the arrow stops, not at the planned time.
                    for i in s.impacts.iter_mut() {
                        i.at = f32::INFINITY;
                    }
                }
                // Projectile Fire spends a real arrow and makes ammunition where the slot is empty.
                with_functions(self.world, self.install, self.cache, self.talks, |f| {
                    paragon_core::shot_fired(f, object)
                });
                let at = |id: u32| {
                    self.world
                        .0
                        .get(id)
                        .map(|o| Vec3::from_array(o.position) + Vec3::Z * PROJECTILE_HEIGHT)
                };
                if let (Some(from), Some(to)) = (at(object), at(target)) {
                    self.shots.push(crate::audio::creature_sound::ProjectileSound {
                        shooter: object,
                        target,
                        row: shot.row,
                        phase: crate::audio::creature_sound::ProjectilePhase::Launched {
                            from,
                            to,
                            seconds: shot.seconds,
                        },
                    });
                }
            }
            // The arrow's steps (0x007E9170, DAOLib dev/COMBAT.md:152): each frame it re-reads its aim, moves toward it at the
            // flight's speed and sweeps the step (0x007E8C10, `paragon_core::Flying::update`); a stop makes the swing's hits BLOCKED
            // and the impact comes at once, at the hit point. At the planned impact an arrow not yet there finishes its path.
            if let Some(shot) = s.shot.as_mut()
                && shot.launched
                && !shot.arrived
                && shot.stuck.is_none()
                && let Some(mut arrow) = shot.arrow
                && let Some(aim) = shot.miss.or_else(|| arrow_aim_of(&self.world.0, target))
            {
                let due = shot.miss.is_none() && s.impacts.first().is_some_and(|i| now >= i.at);
                let dt = (now - shot.last).max(0.0);
                shot.last = now;
                let ground = self.ground;
                let mut ray = |a: [f32; 3], b: [f32; 3], m: u32| ground.and_then(|g| g.arrow_ray(a, b, m));
                let world = &mut *self.world;
                let mut roll = || world.0.random_below(100) as u32;
                // With a miss's target id -1 the original target is not excluded from the sweep (0x007E8CF9).
                let ignored = if shot.miss.is_some() {
                    paragon_core::OBJECT_INVALID
                } else {
                    target
                };
                let before = Vec3::from_array(arrow.at);
                let (stop, arrived) = match shot.flight.as_ref().filter(|_| !due) {
                    Some(flight) => arrow.update(flight, dt, aim, shot.skip, object, ignored, &mut roll, &mut ray),
                    // At the planned impact (or with no row read) the arrow finishes its path in one step.
                    None => arrow.finish(
                        aim,
                        Some(shot.skip),
                        shot.flight.map_or(0.0, |f| f.length),
                        object,
                        ignored,
                        &mut roll,
                        &mut ray,
                    ),
                };
                shot.arrow = Some(arrow);
                shot.arrived = arrived || due;
                // Its drawing: turned along its flight (0x007E9170), the step's way, or toward its aim before it moves.
                let at = Vec3::from_array(arrow.at);
                let heading = (at - before)
                    .try_normalize()
                    .or_else(|| (Vec3::from_array(aim) - at).try_normalize())
                    .unwrap_or(Vec3::Y);
                let phase = if stop.is_some() || shot.arrived {
                    // At the arrival (0x007E90B0) it sticks into the object it ends on when there is one (0x007E79D0): a
                    // creature hit (the attack's target), or an object a stop struck, kept where it stopped (its result 5,
                    // or a miss's 3). A wall leaves no object (the stop's id unwritten, a float's bits: no object); a
                    // miss's flight has none (its target -1).
                    let (target, kept) = match stop {
                        Some(stop) => (stop.object, true),
                        None if shot.miss.is_some() => (None, true),
                        None => (Some(target), false),
                    };
                    crate::render::arrows::ArrowPhase::Arrived {
                        at,
                        heading,
                        target,
                        kept,
                    }
                } else {
                    crate::render::arrows::ArrowPhase::Flying { at, heading }
                };
                self.arrows.push(crate::render::arrows::ArrowSeen {
                    shooter: object,
                    key: shot.key(),
                    row: shot.row,
                    phase,
                });
                if shot.miss.is_some() {
                    // The command goes on while the arrow flies; one past 1000 m is removed with no impact (0x007E9630).
                    s.until = s.until.max(now + 0.1);
                    if arrived && stop.is_none() {
                        for i in s.impacts.iter_mut() {
                            i.done = true;
                        }
                    }
                }
                if let Some(stop) = stop {
                    shot.stuck = Some(stop);
                    // A wall's surface sounds at the static hit, before the arrival (0x007E8CCE calls 0x007E67F0).
                    if let Some(surface) = stop.surface {
                        self.shots.push(crate::audio::creature_sound::ProjectileSound {
                            shooter: object,
                            target,
                            row: shot.row,
                            phase: crate::audio::creature_sound::ProjectilePhase::Wall {
                                at: Vec3::from_array(stop.point),
                                surface,
                            },
                        });
                    }
                    // A miss stays a miss (only a non-3 becomes 5); a wall behind it is struck all the same.
                    if shot.miss.is_none() {
                        paragon_core::block_arrow(&mut s.swing);
                    }
                    for i in s.impacts.iter_mut().filter(|i| !i.done) {
                        i.at = i.at.min(now);
                    }
                    let line = format!(
                        "{now:.2} s: object {object}'s arrow is stopped at {:?} (sits at {:?}) by {:?}, {:.1} m flown",
                        stop.point, stop.stuck, stop.object, arrow.flown
                    );
                    self.say(line);
                }
            }
            for i in 0..s.impacts.len() {
                if s.impacts[i].done || now < s.impacts[i].at {
                    continue;
                }
                s.impacts[i].done = true;
                // An impact raises the blow of its own hand; a hand with no record raises none (the demon's "|Left" clips).
                let blow = s.impacts[i]
                    .hand
                    .map_or_else(|| s.swing.clone(), |h| s.swing.of_hand(h));
                if let Some(shot) = s.shot.as_ref() {
                    // The arrow's impact is the target's when it struck it (0x007E90B0; a miss flies past, a block stops short).
                    let hit = blow.hands.first().is_some_and(|h| !matches!(h.result, 0 | 3 | 5 | 8));
                    self.shots.push(crate::audio::creature_sound::ProjectileSound {
                        shooter: object,
                        target,
                        row: shot.row,
                        phase: crate::audio::creature_sound::ProjectilePhase::Arrived { hit },
                    });
                }
                paragon_core::attack_impact(&mut self.world.0, object, target, &blow);
                // The weapons' on-hit events of the landed blows (item_props.rs).
                let data = InstallData::new(self.install, self.talks);
                let mut functions = paragon_core::Functions::new(&mut self.world.0);
                functions.data = Some(&data);
                paragon_core::landed_blow(&mut functions, object, target, &blow, s.shot.is_some());
                let results: Vec<i32> = blow.hands.iter().map(|h| h.result).collect();
                self.say(format!("{now:.2} s: object {object} strikes {target}: {results:?}"));
            }
            if now >= s.until {
                self.end(object, SUCCESSFUL, body);
            }
            return;
        }
        // The target gone or dead: COMMAND_FAILED_TARGET_DESTROYED.
        let Some(there) = self
            .world
            .0
            .get(target)
            .filter(|_| !self.world.0.creature_dead(target))
            .map(|o| Vec3::from_array(o.position))
        else {
            self.end(object, paragon_core::TARGET_DESTROYED, body);
            return;
        };
        let here = body.at.translation;
        // The approach is the weapon's: sub-action 15 (0x007AA200) for a ranged weapon, in range when the target is
        // within its Range (the attack command's own test, `ranged_range`), else a walk toward the target; else
        // sub-action 4 (0x007AA560), the target asked for the attacker's place on its melee ring on every update,
        // claiming it (-5 where the ring has no room); in reach is InMeleeReach, the centres within both spaces and
        // 1.2 m and the attacker within 1.25 m of the place; else it walks to the place, found again as
        // `goal_moved` says.
        let ranged = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_core::ranged_range(f, object)
        });
        let (arrived, goal) = if state.turning {
            (true, there.truncate())
        } else if let Some(range) = ranged {
            // Within the stop distance, and with a line of sight (0x0067C750): the shot's ray, eye to eye, over the
            // level's collision. In the band without one the stop distance is cut by 1 m an update and the walk goes
            // on; once a cut would bring it to both spaces the walk is given up as an arrival (`paragon_core::sight_cut`):
            // the move update 0x007A9130, called by sub-action 15 (0x007AA200) with flags 7, overwrites its -6 with 1 when
            // the flags' bit 4 is set (0x007A973E, 0x007A9746 `test byte [ebp+0x14], 4`, 0x007A976E), so the approach
            // answers 1 and the attack goes on to its turn and its shot step, which tests the sight again (below).
            // A creature target: the eye-to-eye ray (mask 0x24, creatures not blocking); a placeable: the placeable
            // branch's ray (mask 4, `Ground::placeable_clear`), from the attacker's eye to its place.
            let ends = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::attack_sight_ends(f, object, target)
            });
            let sight = shot_sight(self.ground, &self.world.0, object, target, ends);
            let spaces = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::ranged_spaces(f, object, target)
            });
            // Floats 0 and 1 are the range and both spaces (float 2 = their difference); the band is about the goal, the
            // target's place with `spaces` toward the walker (0x007A6CA0), so a straight approach stops `range` from the target.
            let run = Ranged {
                here: here.truncate(),
                target: there.truncate(),
                most: range,
                least: spaces,
                sight,
                spaces,
            };
            let arrived = state.approach.ranged_over(run, || {
                ranged_goal(
                    self.world,
                    self.install,
                    self.cache,
                    self.talks,
                    self.grid,
                    object,
                    here.truncate(),
                    there,
                    range,
                    spaces,
                )
            });
            (arrived, state.approach.band_goal().unwrap_or(there.truncate()))
        } else {
            let Some(place) = melee_place(
                self.world,
                self.install,
                self.cache,
                self.talks,
                self.grid,
                object,
                target,
            ) else {
                self.end(object, NO_SPACE, body);
                return;
            };
            // Slot 33 (InMeleeReach) is asked at the first run, and on later runs only of a target that is no creature
            // (0x007AA893); a creature's approach ends by the band of its place alone (`on_place`).
            let arrived = paragon_core::on_place(here.truncate().to_array(), place.to_array())
                || (reach_asked(self.world, state.approach.begun, target)
                    && with_functions(self.world, self.install, self.cache, self.talks, |f| {
                        paragon_core::in_melee_reach(f, object, target, place.to_array())
                    }));
            (arrived, place)
        };
        if !arrived {
            // The approach's walk (approach.rs): a melee approach runs on a long path (flag 1 set), a ranged one only in combat
            // (`Commands::AttackStep` 0x00742FD0).
            let ground = self.ground;
            let cx = Cx {
                object,
                now,
                ms: self.ms,
                here: here.truncate(),
                z: here.z,
                world: &mut self.world.0,
                install: self.install,
                grid: self.grid,
                walker: &mut *body.walker,
                blocked: &mut body.performer.blocked,
                view: &|w, a, b| ground.is_none_or(|g| g.views(w, a, b)),
            };
            let at_step = here.truncate();
            let walk = state.approach.walk(cx, goal, ranged.is_none(), ranged.is_none());
            // PARAGON_SCRIPT_TRACE: each update of the approach's move update (0x007A9130), for a frame-exact comparison with
            // the game's (#375): the frame's ms, the search's calls so far (RequestPath 0x0073EA80 answering 4), the path the
            // walker holds after the step, and the speed and place the update began with.
            if self.log {
                let search = state.approach.search.map_or(0, |(_, calls)| calls);
                let line = format!(
                    "{now:.3} s: object {object} approach update: dt {:.1} ms, search calls {search}, path {} next {}, speed {:.2}, at {:.3}, {:.3}",
                    self.ms,
                    body.walker.path.len(),
                    body.walker.next,
                    body.walker.speed,
                    at_step.x,
                    at_step.y,
                );
                self.say(line);
            }
            if self.log
                && let Some(blocked) = state.approach.blocked_seen.take()
            {
                self.say(format!("{now:.2} s: object {object} approach blocked: {blocked:?}"));
            }
            match walk {
                Walk::Ended(status) => self.end(object, status, body),
                Walk::Going(Some(started)) => {
                    if started.fresh {
                        self.say(format!(
                            "{now:.2} s: object {object} {} its approach ({} points, ranged {}, speeds {:.2}/{:.2})",
                            if started.running { "runs" } else { "walks" },
                            started.points,
                            ranged.is_some(),
                            body.walker.walk_speed,
                            body.walker.run_speed,
                        ));
                    }
                    if started.first
                        // `Performer::cycle`, its fields apart (the attack's state is borrowed).
                        && let Some((walk, rate)) = if started.running {
                            body.performer.run.or(body.performer.walk)
                        } else {
                            body.performer.walk
                        }
                    {
                        body.transitions
                            .play(body.player, walk, MOVE_BLEND)
                            .repeat()
                            .set_speed(rate);
                    }
                }
                Walk::Going(None) => {}
            }
            return;
        }
        // In reach: stop (`StopMovement`, so the controller leaves state 1 and the turn below can begin from idle), turn to
        // face the target, and let the scripts resolve the blow.
        body.walker.stop(true);
        let way = there.truncate() - here.truncate();
        if way.length_squared() > 1e-6 {
            let desired = f32::atan2(-way.x, way.y);
            if ranged.is_some() {
                // A shot's turn is its own steps' (unread): at once (stand-in, INFERRED).
                body.walker.facing = desired;
            } else {
                // The turn (sub-action 39, `CSSubActionHandler::TurnToward` 0x007A51F0): from a facing within a degree of the
                // target's way at the first run it does nothing; else each run gives the movement controller its desired
                // facing (`SetDesiredFacing`, state 4, movement/walk.rs: over 30 degrees its turn clip, 59 or 61, at 120
                // degrees a second, 240 with the combat flag, else the fast turn), the same turn an ability's is
                // (abilities.rs), and the command waits while the angle is over a degree. A creature whose effects' flags have
                // bit 2 fails -8 (0x007A5260). INFERRED: the sub-action's own step of the controller's update (the exe's copy)
                // is the controller's turn here.
                let wait = turn_between(body.walker.facing, desired).abs().to_degrees() > TURN_ANGLE;
                if wait || state.turning {
                    if wait
                        && with_functions(self.world, self.install, self.cache, self.talks, |f| {
                            paragon_core::turn_disabled(f, object)
                        })
                    {
                        self.end(object, paragon_core::TURN_DISABLED, body);
                        return;
                    }
                    state.turning = true;
                    if wait && body.walker.turning.is_none() {
                        body.walker.turning = Some(desired);
                    }
                }
                // The script world's facing is the drawn one's (walk.rs draws the walker's when the creature stands).
                if let Some(o) = self.world.0.get_mut(object) {
                    o.facing = body.walker.facing.to_degrees();
                }
                if wait {
                    return;
                }
            }
            if ranged.is_some()
                && let Some(o) = self.world.0.get_mut(object)
            {
                o.facing = body.walker.facing.to_degrees();
            }
        }
        let resolved = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_core::attack_pending(f, object, target, ranged.is_some())
        });
        let swing = match resolved {
            Ok(swing) => swing,
            Err(status) => {
                self.end(object, status, body);
                return;
            }
        };
        if ranged.is_some() {
            // The shot's step (sub-action 2, 0x007A6490) runs COMMAND_PENDING and then 0x007A4DD0, which queues the Aim, the
            // aim and the Fire (37, 6, 37) only when `Combat::LineOfSight` (0x0067C750, no start point given) sees the
            // target. Unseen, nothing is queued: the step answers 1, the command has no sub-actions left and ends with
            // success at the next step (StepCommands 0x0073D320, ClearCurrentCommand(1, ...)), no shot made.
            let ends = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::attack_sight_ends(f, object, target)
            });
            if !shot_sight(self.ground, &self.world.0, object, target, ends) {
                self.end(object, SUCCESSFUL, body);
                return;
            }
            self.shoot(object, target, swing, body);
            return;
        }
        // The swing's clip (stand-in: Attack v1, or Miss v1 when every hand misses) and length:
        // the scripts' SetAttackDuration for a humanoid (taken as armed: weapons are not equipped
        // yet), else the clip's own less a fifth, else a default.
        // Which hands landed, for a dual wielder (0x006A40D0): bit 0 the main hand, bit 1 the off hand's.
        let landed = |h: usize| matches!(swing.hands[h].result, 1 | 2 | 3 | 9);
        let mask = if body.performer.dual_wield {
            u8::from(landed(0)) | (u8::from(landed(1)) << 1)
        } else {
            3
        };
        let row = body.performer.pick_swing(swing.missed(), mask.max(1));
        let clips = &body.performer.clips;
        // The row played: the picked one, else Attack v1 (the creature has no clip for the pick).
        let row = if clips.contains_key(&row) { row } else { ATTACK_SWING };
        let clip = clips.get(&row).copied();
        let humanoid = self
            .world
            .0
            .get(object)
            .and_then(|o| o.state.get("humanoid"))
            .is_some_and(|h| *h != 0);
        // Its time, speed and fade in, as the swing's play call works them out (0x006A41A0, `paragon_core::swing_timing`).
        let timing = paragon_core::swing_timing(
            swing.duration,
            clip.map(|(_, length)| length),
            humanoid,
            SWING_SECONDS,
            BLEND.as_secs_f32(),
        );
        let (seconds, speed) = (timing.seconds, timing.speed);
        let fade = Duration::from_secs_f32(timing.fade);
        let pause = body.performer.pause;
        match clip {
            Some((node, _)) => _ = body.transitions.play(body.player, node, fade).set_speed(speed),
            None => _ = body.transitions.play(body.player, pause, BLEND).repeat(),
        }
        // The blow lands at the clip's AttackImpact event, over the speed (the two-handed swings' too: event 1 at
        // 1.07 to 1.27 s); a clip whose events cannot be read at a fraction of the swing.
        let events = body.performer.swing_events.get(&row);
        let impacts: Vec<Impact> = match events.filter(|e| !e.impacts.is_empty()) {
            Some(e) => e
                .impacts
                .iter()
                .map(|&(t, hand)| Impact {
                    at: now + t / speed,
                    hand: Some(hand),
                    done: false,
                })
                .collect(),
            None => vec![Impact {
                at: now + seconds * IMPACT_AT,
                hand: Some(0),
                done: false,
            }],
        };
        let react = events.and_then(|e| e.react).map(|t| t / speed);
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        self.say(format!(
            "{now:.2} s: object {object} swings at {target}: {results:?} for {seconds:.2} s, row {row}"
        ));
        if let Some(state) = body.performer.attack.as_mut() {
            state.swing = Some(SwingState {
                swing,
                melee: true,
                react_at: react.map(|t| now + t),
                reacted: false,
                impacts,
                until: now + seconds,
                steps: Vec::new(),
                aim_wait: None,
                shot: None,
                away: paragon_core::scene_away(&self.world.0, object),
            });
        }
    }
}

impl Attacking<'_> {
    /// A ranged attacker's shot once in range and the scripts have answered (the attack's sub-action 2 then the
    /// steps `0x007A4DD0` queues, DAOLib src/dao/Animation.cpp): `Aim` (249) for the scripts' attack time where they
    /// set one (SetAttackDuration, for a humanoid), else at its own length; the aim wait, SetAimLoopDuration's
    /// seconds; then `Fire` (243) at its own length. A creature with no clip for a step spends no time on it.
    /// Stand-in: the impact is made at Fire's ProjectileFire event (else half of it) rather than by an arrow in
    /// flight (the weapon's ammunition is not read for its projectile).
    fn shoot(&mut self, object: u32, target: u32, swing: paragon_core::Swing, body: &mut Body<'_>) {
        let now = self.now;
        let clips = &body.performer.clips;
        let (aim, fire) = (clips.get(&AIM).copied(), clips.get(&FIRE).copied());
        let aim_seconds = match (swing.duration.filter(|d| *d > 0.0), aim) {
            (Some(d), _) => d,
            (None, Some((_, length))) => length,
            (None, None) => 0.0,
        };
        let aim_speed = match (swing.duration.filter(|d| *d > 0.0), aim) {
            (Some(d), Some((_, length))) => (length / d).max(0.1),
            _ => 1.0,
        };
        let wait = swing.aim_loop.unwrap_or(0.0).max(0.0);
        let fire_at = now + aim_seconds + wait;
        // The Fire step is the clip and its Withdraw (StepLength); the shot ends with it. The projectile leaves at Fire's own
        // ProjectileFire event.
        let fire_clip = fire.map_or(0.0, |(_, length)| length);
        let withdraw = if fire.is_some() {
            clips.get(&WITHDRAW).map_or(0.0, |(_, length)| *length)
        } else {
            0.0
        };
        let fire_seconds = fire_clip + withdraw;
        let launched = body
            .performer
            .cast_events
            .get(&FIRE)
            .and_then(|e| e[2])
            .unwrap_or(fire_clip * IMPACT_AT);
        // The arrow is made at the shot's ProjectileLoad event (9), Aim's (played at its speed) or else Fire's, and held
        // at Prop01 until ProjectileFire (0x007E6F70; DAOLib dev/COMBAT.md, "An arrow's flight").
        let load_at = match (
            body.performer.cast_events.get(&AIM).and_then(|e| e[1]),
            body.performer.cast_events.get(&FIRE).and_then(|e| e[1]),
        ) {
            (Some(t), _) if aim.is_some() => Some(now + t / aim_speed),
            (_, Some(t)) => Some(fire_at + t),
            _ => None,
        };
        // The projectile's flight (prj_base's, the weapon's projectile) from the launch to the blow.
        let (flight, row, arrow_flight, arrow_skip) =
            with_functions(self.world, self.install, self.cache, self.talks, |f| {
                (
                    paragon_core::ranged_flight_seconds(f, object, target),
                    paragon_core::ranged_projectile(f, object),
                    paragon_core::ranged_flight(f, object),
                    paragon_core::arrow_sweep_skip(paragon_core::per_space(f, object)),
                )
            });
        // What follows the aim: its loop through the wait, Fire, and Fire's Withdraw, the loop and the Withdraw each a
        // clip's TransitionTo (the animation set's, at 3.0), Fire the step's own play.
        let mut steps = Vec::new();
        if wait > 0.0 && aim.is_some() && clips.contains_key(&AIM_LOOP) {
            steps.push((now + aim_seconds, AIM_LOOP, true, TRANSITION_BLEND));
        }
        if let Some((_, length)) = fire {
            steps.push((fire_at, FIRE, false, BLEND));
            if clips.contains_key(&WITHDRAW) {
                steps.push((fire_at + length, WITHDRAW, false, TRANSITION_BLEND));
            }
        }
        let pause = body.performer.pause;
        match aim {
            Some((node, _)) => _ = body.transitions.play(body.player, node, BLEND).set_speed(aim_speed),
            None => _ = body.transitions.play(body.player, pause, BLEND).repeat(),
        }
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        self.say(format!(
            "{now:.2} s: object {object} shoots at {target}: {results:?}, aim {aim_seconds:.2} s, wait {wait:.2} s, fire {fire_seconds:.2} s"
        ));
        if let Some(state) = body.performer.attack.as_mut() {
            state.swing = Some(SwingState {
                swing,
                melee: false,
                react_at: None,
                reacted: false,
                impacts: vec![Impact {
                    at: fire_at + launched + flight,
                    hand: None,
                    done: false,
                }],
                until: (fire_at + fire_seconds).max(fire_at + launched + flight),
                steps,
                away: paragon_core::scene_away(&self.world.0, object),
                aim_wait: Some((now + aim_seconds, fire_at)),
                shot: row.map(|row| Shot {
                    row,
                    launch_at: fire_at + launched,
                    key: (fire_at + launched).to_bits(),
                    seconds: flight,
                    launched: false,
                    flight: arrow_flight,
                    skip: arrow_skip,
                    arrow: None,
                    last: 0.0,
                    arrived: false,
                    stuck: None,
                    miss: None,
                    load_at,
                    held: false,
                }),
            });
        }
    }
}

/// An attacker's own components for the frame.
pub(super) struct Body<'a> {
    pub(super) performer: &'a mut Performer,
    pub(super) player: &'a mut AnimationPlayer,
    pub(super) transitions: &'a mut ClipSet,
    pub(super) at: &'a Transform,
    pub(super) walker: &'a mut crate::world::level::Walker,
}

impl Body<'_> {
    /// The exe's stop (`Commands::EndShared` 0x00746A0C: `RequestStop` 0x00A63AC0 unless the keys drive it, `paragon_core::end_shared`),
    /// its pause playing where it was already standing; a walker that was moving goes to state 3 and the walk system plays its
    /// stop clip and then hands to the pause.
    pub(super) fn stand(&mut self) {
        self.walker.stop(!self.walker.driven);
        if self.walker.motion == crate::movement::transition::Motion::Idle {
            let pause = self.performer.pause;
            self.transitions.play(self.player, pause, BLEND).repeat();
        }
    }

    /// Stopped where it is, the clip of row `row` played with the blend code -2.0: a fade over a fifth of the clip's
    /// length (CCCreature::Play 0x006AA7E0 through slot 44); the usual blend where the creature has no such clip.
    fn stand_blended(&mut self, row: i32) {
        self.walker.path.clear();
        self.walker.next = 0;
        let (node, length) = self
            .performer
            .clips
            .get(&row)
            .copied()
            .unwrap_or((self.performer.pause, 0.0));
        let blend = if length > 0.0 {
            Duration::from_secs_f32(length * 0.2)
        } else {
            BLEND
        };
        self.transitions.play(self.player, node, blend).repeat();
    }
}

/// The animation row of a creature's pause (anim_base row 1).
const PAUSE_ROW: i32 = 1;

/// CCCreature::Update's validation of the combat data's +4 (0x006BE7FF to 0x007C3490), once a frame.
pub(super) fn validate_attack_targets(mut world: ResMut<ScriptWorld>) {
    world.0.validate_attack_targets();
}

#[cfg(test)]
mod aim_tests {
    use super::*;

    #[test]
    fn the_aim_cone_is_67_and_a_half_degrees_from_the_facing() {
        // Facing +y, as a walker's atan2(-x, y) of 0 is.
        let at = |degrees: f32| {
            let r = degrees.to_radians();
            Vec3::new(r.sin(), r.cos(), 0.0)
        };
        assert!(!past_aim_cone(0.0, at(0.0)));
        assert!(!past_aim_cone(0.0, at(67.0)));
        assert!(!past_aim_cone(0.0, at(-67.0)));
        assert!(past_aim_cone(0.0, at(68.0)));
        assert!(past_aim_cone(0.0, at(-68.0)));
        // Three-dimensional: straight ahead and far up is past it.
        assert!(past_aim_cone(0.0, Vec3::new(0.0, 1.0, 3.0)));
        // A facing of 90 degrees, atan2(-x, y) of (-1, 0).
        assert!(!past_aim_cone(std::f32::consts::FRAC_PI_2, Vec3::NEG_X));
        assert!(past_aim_cone(std::f32::consts::FRAC_PI_2, Vec3::X));
    }

    #[test]
    fn the_wait_fails_on_a_dead_target_and_past_the_cone_and_a_gone_one_falls_to_the_point() {
        let mut world = World::default();
        let area = world.add(paragon_core::ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let shooter = world.add(paragon_core::ObjectType::Creature, "s", "", area, [0.0; 3]);
        let target = world.add(paragon_core::ObjectType::Creature, "t", "", area, [0.0, 5.0, 0.0]);
        // Dead is current health (property 7, kind 3) at or below 0: there is no flag.
        let health = (7, 3);
        world.get_mut(target).unwrap().properties.insert(health, 10.0);
        let failure =
            |w: &World, target, point, facing| aim_wait_failure(None, w, shooter, target, None, point, facing);
        assert_eq!(failure(&world, target, None, 0.0), None);
        assert_eq!(
            failure(&world, target, None, std::f32::consts::PI),
            Some(paragon_core::FAILED)
        );
        // No such object: the point, or with none nothing to test.
        let gone = paragon_core::OBJECT_INVALID;
        assert_eq!(failure(&world, gone, None, std::f32::consts::PI), None);
        assert_eq!(failure(&world, gone, Some(Vec3::Y), 0.0), None);
        assert_eq!(
            failure(&world, gone, Some(Vec3::NEG_Y), 0.0),
            Some(paragon_core::FAILED)
        );
        world.get_mut(target).unwrap().properties.insert(health, 0.0);
        assert_eq!(failure(&world, target, None, 0.0), Some(paragon_core::TARGET_DESTROYED));
    }
}

#[cfg(test)]
mod swing_event_tests {
    use super::*;

    fn event(time: f64, id: u32, text: &str) -> daolib_sys::ClipEvent {
        daolib_sys::ClipEvent {
            time,
            id,
            target: 1,
            text: text.into(),
        }
    }

    #[test]
    fn a_left_impact_belongs_to_the_off_hand() {
        let v1 = SwingEvents::of(&[event(0.83, 19, " "), event(0.97, 1, "|Left")]);
        assert_eq!(v1.impacts, [(0.97, 1)]);
        let v3 = SwingEvents::of(&[event(0.53, 1, "|Left"), event(1.07, 19, ""), event(1.17, 1, "")]);
        assert_eq!(v3.impacts, [(0.53, 1), (1.17, 0)]);
        let v6 = SwingEvents::of(&[event(0.87, 7, ""), event(0.9, 19, "|Left")]);
        assert!(v6.impacts.is_empty());
    }

    #[test]
    fn impacts_come_in_time_order_and_react_is_the_first_event_2() {
        let e = SwingEvents::of(&[
            event(1.2, 1, ""),
            event(0.8, 2, ""),
            event(0.87, 2, ""),
            event(0.5, 1, "|Left"),
        ]);
        assert_eq!(e.impacts, [(0.5, 1), (1.2, 0)]);
        assert_eq!(e.react, Some(0.8));
    }

    /// A creature with only a main-hand record strikes at a plain impact and not at a "|Left" one.
    #[test]
    fn a_hand_with_no_record_strikes_nothing() {
        let swing = paragon_core::Swing {
            hands: [
                paragon_core::Hand {
                    result: 1,
                    target: 2,
                    effect: 106,
                },
                paragon_core::Hand::default(),
            ],
            duration: None,
            aim_loop: None,
            left: false,
        };
        assert_eq!(swing.of_hand(0).hands[0].result, 1);
        assert_eq!(swing.of_hand(1).hands[0].result, 0);
        assert_eq!(swing.of_hand(1).hands[1].result, 0);
    }

    /// A swing's clip does not run while its creature is out of the scene, so its events (the blow, the arrow's launch)
    /// come later by the time spent out, while the command's own end does not move (`CCObject::DispatchAnimationEvents`
    /// 0x0069A600 raises only what the scene's animations gave; DAOLib dev/COMBAT.md, "The impact comes from the animation").
    #[test]
    fn a_swings_events_wait_for_the_creatures_return_and_its_end_does_not() {
        let mut s = SwingState {
            swing: paragon_core::Swing::default(),
            melee: true,
            react_at: Some(0.5),
            reacted: false,
            impacts: vec![Impact {
                at: 1.0,
                hand: Some(0),
                done: false,
            }],
            until: 2.0,
            steps: vec![(1.5, 7, false, Duration::ZERO)],
            aim_wait: None,
            shot: None,
            away: 3.0,
        };
        s.wait_for_scene(4.5);
        assert_eq!((s.impacts[0].at, s.react_at, s.steps[0].0), (2.5, Some(2.0), 3.0));
        assert_eq!(s.until, 2.0);
        // Asked again with no more time out, nothing moves.
        s.wait_for_scene(4.5);
        assert_eq!(s.impacts[0].at, 2.5);
    }
}
