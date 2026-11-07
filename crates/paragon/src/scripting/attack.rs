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

use super::approach::{Cx, Ranged, Walk, is_creature, ranged_goal, walk};
use super::install_data::InstallData;
use super::move_update::reach_asked;
use super::performer::{BLEND, MOVE_BLEND, Performer, TRANSITION_BLEND};
use super::{ScriptCache, ScriptTrace, ScriptWorld, with_functions};
use crate::creature::clipset::ClipSet;
use crate::movement::transition::{TURN_ANGLE, turn_between};
use bevy::prelude::*;
use paragon_core::cast::PROJECTILE_HEIGHT;
use paragon_core::swing::{
    AIM, AIM_LOOP, ARROW_LAUNCH_HEIGHT, FIRE, Impact, NO_SPACE, SWING_SECONDS, Shot, ShotClips, ShotEvents, ShotPlan,
    SwingState, WITHDRAW, arrow_aim_of, plan_shot, swing_impacts,
};
use paragon_core::{SUCCESSFUL, USE_ABILITY, World};
use std::time::Duration;

// The rules and the state are paragon-core's (`approach`, `swing`); these names stay for the app's other files.
pub(crate) use paragon_core::approach::fighting;
pub(super) use paragon_core::approach::{TIMEOUT, approach_timeout};
pub use paragon_core::swing::SwingEvents;
pub(super) use paragon_core::swing::{ATTACK_SWING, AttackState, CombatAnimTable};

/// The combat animation table (table 104) as the install has it, read once (`CombatAnimTable::Load` 0x00A3B240 runs once, in
/// the sub-action handler's constructor).
pub fn combat_anims(install: &daolib_sys::Index) -> &'static CombatAnimTable {
    static TABLE: std::sync::OnceLock<CombatAnimTable> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| CombatAnimTable::load(&super::install_data::InstallData::new(install, None)))
}

/// The rows a creature is given clips for, for its swings: those the table's hit and miss rows play.
pub fn swings(install: &daolib_sys::Index) -> &'static [i32] {
    static ROWS: std::sync::OnceLock<Vec<i32>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| combat_anims(install).swing_animations())
}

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
    SwingEvents::of(events.iter().map(|e| (e.id, e.time, e.text.as_str())))
}

// A melee approach's arrival is `paragon_core::on_place` (the move update's WithinBand of the place, 0x007A9130);
// InMeleeReach is only its early way out (0x007AA749 on the first run, 0x007AA8CF before each re-path): a wolf's
// place (its `MeleeRingOffset` 0.4 in the stand radius) lies outside InMeleeReach by design, and the swing's
// InStrikingReach, a metre wider, lets the blow land from there (DAOLib dev/TURN_BASED.md).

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

/// One run of the aim's wait, sub-action 6 (`paragon_core::swing::aim_wait_failure`), its line of sight the level's ray
/// ([`shot_sight`]). A point's, none where the host keeps none (an attack's: nothing is then tested, inferred).
pub(super) fn aim_wait_failure(
    ground: Option<&crate::movement::ground::Ground>,
    world: &World,
    shooter: u32,
    target: u32,
    ends: Option<([f32; 3], [f32; 3])>,
    point: Option<Vec3>,
    facing: f32,
) -> Option<i32> {
    paragon_core::swing::aim_wait_failure(world, shooter, target, point.map(|p| p.to_array()), facing, || {
        shot_sight(ground, world, shooter, target, ends)
    })
}

/// What an attack needs of the frame besides the attacker's own components.
pub(super) struct Attacking<'a> {
    pub(super) ground: Option<&'a crate::movement::ground::Ground>,
    pub(super) now: f32,
    /// The frame's milliseconds, the creature's own (`Time`).
    pub(super) ms: f32,
    pub(super) grid: Option<&'a mut crate::movement::walk::Grid>,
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
        // StopClipTravelLeft (0x00A636B0), for the approach's goal tests below.
        let stop_left = super::approach::stop_left(
            self.install,
            &self.world.0,
            object,
            None,
            &*body.walker,
            Some(&*body.performer),
            Some(&*body.player),
        );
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
                    o.creature.loaded.load(shot.key);
                }
                // The load's end (`CProjectileManager::StartProjectile` 0x00679B10): the hook it will stick to, by the attack's
                // result (`PickTargetHook` 0x006797D0, the C runtime's rand). An attack has no cast record's hook.
                if !shot.held {
                    let result = s.swing.hands[0].result;
                    let world = &mut self.world.0;
                    shot.hook =
                        paragon_core::projectile_manager::start_hook(true, world.get(target).is_some(), None, || {
                            paragon_core::projectile_manager::pick_target_hook(result, || world.random.crt_rand())
                        });
                }
                shot.held = true;
                self.arrows.push(crate::render::arrows::ArrowSeen {
                    shooter: object,
                    key: shot.key,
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
                        hook: shot.hook.unwrap_or(1),
                    }
                } else {
                    crate::render::arrows::ArrowPhase::Flying { at, heading }
                };
                self.arrows.push(crate::render::arrows::ArrowSeen {
                    shooter: object,
                    key: shot.key,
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
                here: here.truncate().to_array(),
                target: there.truncate().to_array(),
                most: range,
                least: spaces,
                sight,
                spaces,
                stop_left,
            };
            let arrived = state.approach.ranged_over(run, || {
                ranged_goal(
                    self.world,
                    self.install,
                    self.cache,
                    self.talks,
                    self.grid.as_deref(),
                    object,
                    here.truncate(),
                    there,
                    range,
                    spaces,
                )
                .to_array()
            });
            (
                arrived,
                state.approach.band_goal().map_or(there.truncate(), Vec2::from_array),
            )
        } else {
            let Some(place) = melee_place(
                self.world,
                self.install,
                self.cache,
                self.talks,
                self.grid.as_deref(),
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
            // A melee attack's approach is `ApproachMelee` (sub-action 4), its look-ahead only toward a creature.
            let look_ahead = ranged.is_none() && is_creature(&self.world.0, target);
            let cx = Cx {
                object,
                ms: self.ms,
                here: here.truncate(),
                z: here.z,
                world: &mut self.world.0,
                install: self.install,
                grid: self.grid.as_deref_mut(),
                walker: &mut *body.walker,
                blocked: &mut body.performer.blocked,
                view: &|w, a, b| ground.is_none_or(|g| g.views(w, a, b)),
                look_ahead,
                stop_left,
            };
            let at_step = here.truncate();
            let walk = walk(&mut state.approach, cx, goal, ranged.is_none());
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
        // The turn's goal (TurnToObject, sub-action 39, 0x007A69E0, `turn_goal`): the target's position for a ranged weapon,
        // else its strike point as seen from the attacker.
        let Some(goal) = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_core::turn_goal(f, object, target)
        }) else {
            self.end(object, paragon_core::FAILED, body);
            return;
        };
        let way = Vec3::from_array(goal).truncate() - here.truncate();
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
        // The pending step (`CSSubActionHandler::CommandStep` 0x007A1E40): COMMAND_PENDING asked of the scripts.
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
        // GetSwingResults reads the creature's weapon style as it is now (GetWeaponStyle 0x006A3C30, 2 dual weapons), not the one its
        // figure was built with: a creature that switched weapon sets swings as the set it holds. A bare model, with nothing equipped
        // in the script world, is taken in the style it was built in.
        let style = self.world.0.get(object).map_or(0, |o| {
            if o.equipped.is_empty() {
                if body.performer.dual_wield { 2 } else { 0 }
            } else {
                paragon_core::weapon_style(o)
            }
        });
        let mask = paragon_core::performing::swing_hand_mask(style, [landed(0), landed(1)]);
        let row = body
            .performer
            .pick_swing(combat_anims(self.install), swing.missed(), mask.max(1));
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
        let impacts = swing_impacts(events, now, speed, seconds);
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
        let aim = clips.get(&AIM).copied();
        let length = |row: i32| clips.get(&row).map(|c| c.1);
        let event = |row: i32, i: usize| body.performer.cast_events.get(&row).and_then(|e| e[i]);
        let ShotPlan {
            aim_seconds,
            aim_speed,
            wait,
            fire_at,
            fire_seconds,
            launched,
            load_at,
            steps,
        } = plan_shot(
            now,
            swing.duration,
            swing.aim_loop,
            &ShotClips {
                aim: length(AIM),
                aim_loop: clips.contains_key(&AIM_LOOP),
                fire: length(FIRE),
                withdraw: length(WITHDRAW),
            },
            &ShotEvents {
                aim_load: event(AIM, 1),
                fire_load: event(FIRE, 1),
                fire_launch: event(FIRE, 2),
            },
            BLEND,
            TRANSITION_BLEND,
        );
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
                    hook: None,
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
