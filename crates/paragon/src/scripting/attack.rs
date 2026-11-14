//! The attack command (DAOLib dev/COMBAT.md, "The attack command"; dev/TURN_BASED.md, "How
//! close a melee attack strikes from"). One command is one swing: the attacker walks into reach
//! of its target, turns to face it, the scripts resolve the blow in COMMAND_PENDING
//! (`paragon_core::attack_pending`), the swing plays, its impact sends the attacker
//! ATTACK_IMPACT per hand (`paragon_core::attack_impact`), and the command ends with
//! COMMAND_SUCCESSFUL, after which the AI queues the next. A ranged weapon's attacker (Type 5 or 6, a
//! bow or a staff) approaches into its band and shoots (sub-action 15); a melee one walks to its place on
//! the target's melee ring (melee_ring.rs; the places' layout is read, DAOLib dev/TURN_BASED.md:201-247). The weapons are drawn
//! as part of the attack (on the move, else standing before the turn), the turn is the movement controller's, the swing's
//! clip is table 104's pick by the merged result (0x0069F530) and its lunge closes on the ring place; a large creature with
//! turn attacks strikes to the side. A shot's arrow flies as its own object once loosed. A swing whose clip file cannot be
//! opened has no event 1 to land at, so its impact comes at `IMPACT_AT` of the swing (swing.rs; the engine's is the clip's
//! animation event 1, which every shipped swing clip has).

use super::approach::{Cx, Ranged, Walk, is_creature, ranged_goal, walk};
use super::install_data::InstallData;
use super::move_update::reach_asked;
use super::performer::{BLEND, MOVE_BLEND, Performer, TABLE_ANIMATIONS, TRANSITION_BLEND};
use super::{ScriptCache, ScriptTrace, ScriptWorld, with_functions};
use crate::creature::clipset::ClipSet;
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::cast::PROJECTILE_HEIGHT;
use paragon_core::swing::{
    AIM, AIM_LOOP, ARROW_LAUNCH_HEIGHT, FIRE, Impact, NO_SPACE, SWING_SECONDS, Shot, ShotClips, ShotEvents, ShotPlan,
    SwingState, WITHDRAW, arrow_aim_of, plan_shot, swing_impacts,
};
use paragon_core::{SUCCESSFUL, USE_ABILITY, World};
use std::time::Duration;

// The rules and the state are paragon-core's (`approach`, `swing`); these names stay for the app's other files.
pub(super) use paragon_core::approach::{TIMEOUT, approach_timeout};
pub(crate) use paragon_core::approach::{fighting, is_in_combat, quick_stall};
pub use paragon_core::swing::SwingEvents;
pub(super) use paragon_core::swing::{ATTACK_SWING, AttackState, CombatAnimTable};

/// The combat animation table (table 104) as the install has it, read once (`CombatAnimTable::Load` 0x00A3B240 runs once, in
/// the sub-action handler's constructor).
pub fn combat_anims(install: &daolib_sys::Index) -> &'static CombatAnimTable {
    static TABLE: std::sync::OnceLock<CombatAnimTable> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| CombatAnimTable::load(&super::install_data::InstallData::new(install, None)))
}

/// The rows a creature is given clips for, for its swings: those the table's hit, miss and backstab rows play, and the side
/// turn attacks'.
pub fn swings(install: &daolib_sys::Index) -> &'static [i32] {
    static ROWS: std::sync::OnceLock<Vec<i32>> = std::sync::OnceLock::new();
    ROWS.get_or_init(|| {
        // And the side turn attacks' (`AttackPendingTurn` 0x007A3440: 179 and 180), which are swings with their own events.
        let mut rows = combat_anims(install).swing_animations();
        rows.extend([paragon_core::PENDING_TURN_RIGHT, paragon_core::PENDING_TURN_LEFT]);
        rows
    })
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

/// The host's half of `MeleeRing::PointFits` (0x007CB0E0) for an attacker of PersonalSpace `space`: the height of the walk
/// grid's cell under the point (`GetCellHeight` 0x00A473A0, CALL 0x007CB103; `WalkGrid::cell_height`) where no cell within the
/// attacker's PersonalSpace is unwalkable or under a creature's stamp (`CircleClear` 0x00A46FC0 with flags 1 and 0, CALL
/// 0x007CB15E; `WalkGrid::is_free_with`; the radius is the claim's `space`, passed by `MeleeRing::Claim` 0x007CC2B0 through
/// `MeleeRing::StandPoint` 0x007CBA90). The slope from the ring's centre is core's (`paragon_core::melee_ring_spot`). None
/// where the area has no walk grid: the circle test answers 0 for an area with none (0x00A46FE0).
fn ring_fits(grid: Option<&crate::movement::walkgrid::WalkGrid>, at: Vec2, space: f32) -> Option<f32> {
    let g = grid?;
    g.is_free_with(at.core(), space, true, false)
        .then(|| g.cell_height(at.core()))
}

/// `CCCreature::MeleeRingSpot` (0x006A8EE0) over the walk grid: `claim` run with the attacker's own creature stamp lifted from
/// the grid where it has one (0x006A8F25, `MovementPath::LiftObstacle` 0x00A627D0 at 0x006A8F30) and put back after it
/// (0x006A8F7D, `PlaceObstacle` 0x006A3BC0), so the attacker's own body does not make the places about it unfit
/// (`WalkGrid::with_lifted`); as it is where the level has no grid.
fn with_own_stamp_lifted<T>(
    grid: Option<&mut crate::movement::walk::Grid>,
    attacker: u32,
    claim: impl FnOnce(Option<&crate::movement::walkgrid::WalkGrid>) -> T,
) -> T {
    match grid {
        Some(g) => g.0.with_lifted(attacker, |lifted| claim(Some(lifted))),
        None => claim(None),
    }
}

/// The attacker's place on the target's melee ring, asked and claimed (`MeleeRingSpot` 0x006A8EE0, its own stamp lifted):
/// none where the ring has no room.
pub(super) fn melee_place(
    world: &mut ScriptWorld,
    install: &daolib_sys::Index,
    cache: &mut ScriptCache,
    talks: Option<&crate::conversation::dialogue::Talks>,
    grid: Option<&mut crate::movement::walk::Grid>,
    attacker: u32,
    target: u32,
) -> Option<Vec2> {
    with_own_stamp_lifted(grid, attacker, |grid| {
        with_functions(world, install, cache, talks, |f| {
            let space = paragon_core::per_space(f, attacker);
            paragon_core::melee_ring_spot(f, attacker, target, true, &|p| ring_fits(grid, p.glam(), space))
        })
    })
    .glam()
}
/// Whether a use sees its target (`Combat::LineOfSight`, 0x0067C750), shared by a ranged attack's approach (sub-action 15),
/// a projectile ability's (the same sub-action, its flag 7), their shot and aim steps and a placeable's use: the ray
/// `paragon_core::attack_sight_ray` gives (to a creature its eye to eye, mask 0x24; to a placeable its strike point, mask 4 or
/// 0x24 for an area transition), cast over the level's collision with the target ignored. None (an object gone, or the user
/// in no area) is not seen; clear where the level has no collision.
pub(super) fn shot_sight(
    ground: Option<&crate::movement::ground::Ground>,
    ray: Option<paragon_core::SightRay>,
    target: u32,
) -> bool {
    ground.is_none_or(|g| {
        ray.is_some_and(|r| g.attack_sight(r.from.to_array(), r.to.to_array(), target, r.end.to_array(), r.mask))
    })
}

/// One run of the aim's wait, sub-action 6 (`paragon_core::swing::aim_wait_failure`, `CSSubActionHandler::AimWait` 0x007A2410), its
/// line of sight the level's ray ([`shot_sight`], the call at 0x007A24CD; a point's, the call at 0x007A252D). The point is none where the host keeps none (an attack's:
/// nothing is then tested; what the exe's attack puts in vector 0 is unread).
pub(super) fn aim_wait_failure(
    ground: Option<&crate::movement::ground::Ground>,
    world: &World,
    shooter: u32,
    target: u32,
    ray: Option<paragon_core::SightRay>,
    point: Option<Vec3>,
    facing: f32,
) -> Option<i32> {
    paragon_core::swing::aim_wait_failure(
        world,
        shooter,
        target,
        point.core(),
        facing,
        // The call at 0x007A24CD (`Combat::LineOfSight` 0x0067C750, its ray over 0x0067C610 and 0x0067C3F0 from 0x0067C8C4).
        || shot_sight(ground, ray, target),
        |r| {
            // The call at 0x007A252D (`Combat::LineOfSightToPoint` 0x0067C700, raising 0x0067C610 at 0x0067C73A): the ray to the point, nothing ignored; clear where the level has no collision.
            ground.is_none_or(|g| {
                g.attack_sight(
                    r.from.to_array(),
                    r.to.to_array(),
                    paragon_core::NO_IGNORE,
                    r.end.to_array(),
                    r.mask,
                )
            })
        },
    )
}

/// A root motion an attack asks for, put on the creature once the frame's commands are done (commands.rs).
pub(super) enum MotionAsk {
    /// A swing's lunge to the attacker's ring place (`paragon_core::swing_lunge`), its root motion at the swing clip's rate.
    Lunge { object: u32, to: Vec3, rate: f32 },
    /// A clip played with an animation placement (`ApplyAnimationPlacement` 0x007A3370): the side turn attack's yaw.
    Placed {
        object: u32,
        row: i32,
        seconds: f32,
        placement: paragon_core::sync::Placement,
    },
    /// The partner's opposite-side clip an interaction's step plays on it (`InteractWithObject` 0x007A6EA0 through
    /// `PlayClipWithPlacement` 0x007A6C10, placed only for a non-initiator in phase 0).
    PartnerClip {
        object: u32,
        row: i32,
        looping: bool,
        placement: Option<paragon_core::sync::Placement>,
    },
}

impl MotionAsk {
    pub(super) fn object(&self) -> u32 {
        match self {
            Self::Lunge { object, .. } | Self::Placed { object, .. } | Self::PartnerClip { object, .. } => *object,
        }
    }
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
    /// The root motions asked for this frame ([`MotionAsk`]).
    pub(super) motions: &'a mut Vec<MotionAsk>,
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
        // The attack's end (AttackEnd 0x00746B30, DAOLib dev/COMBAT.md): where the command's status (the handler's +0x50, as
        // `SendCommandComplete` 0x00743DD0 sends it) is not 1 and the creature has a ranged weapon (HasRangedWeapon 0x006A2AD0:
        // humanoid, main hand Type 5 or 6) it plays row 1, the pause, through its slot 44 at speed 1.0 with the blend code -2.0
        // (0x00AFF63C), a fade over a fifth of the clip, before the shared end ([`paragon_core::attack_end`]). It
        // plays nothing for a melee attacker or after a success: the creature's pose then is its movement animation controller's
        // (state 0, `MovementController::SetState` 0x00A63800), which `stand` stands in for. The root motion's flags (a lunge's)
        // are cleared by the shared end (movement/command_end.rs).
        // (`AttackEnd` asks `HasRangedWeapon` at 0x00746B50; the status is the handler's +0x50 that `EndShared` hands
        // `SendCommandComplete` at 0x007469F4.)
        let ranged = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_core::has_ranged_weapon(f, object)
        });
        let pause = paragon_core::attack_end(status, ranged); // 0x00746B50
        if pause {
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
            let ray = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::attack_sight_ray(f, object, target)
            });
            let failure = aim_wait_failure(
                self.ground,
                &self.world.0,
                object,
                target,
                ray,
                None,
                body.walker.facing,
            );
            if let Some(status) = failure {
                self.end(object, status, body);
                return;
            }
        }
        // The swing's later runs (`CSSubActionHandler::Swing` 0x007A87C0) test the attacker first, as its first did: dead (-1,
        // 0x007A8820) or its effects' bit 4 (-8, 0x007A8830), before the wait (0x007A8867), so no blow left lands.
        if state.swing.as_ref().is_some_and(|s| s.is_swing)
            && let Some(status) = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::swing_run_failure(f, object)
            })
        {
            self.end(object, status, body);
            return;
        }
        let Some(state) = body.performer.attack.as_mut() else {
            return;
        };
        // The swing: its impacts at the clip's events, then its end.
        if let Some(s) = state.swing.as_mut() {
            // The clip's events are the animation's: it does not advance while the creature is out of the scene (the band
            // pass's show distance), so they wait for its return, while the command's own time goes on.
            s.wait_for_scene(paragon_core::scene_away(&self.world.0, object));
            while let Some(&(at, row, repeat, blend)) = s.steps.first()
                && now >= at
            {
                s.steps.remove(0);
                if let Some(&(node, _)) = body.performer.clips.get(&row) {
                    let active = body.transitions.play(body.player, row, node, blend);
                    if repeat {
                        active.repeat();
                    }
                }
            }
            // Each AttackImpactReaction (event 2) reaches `PlayMissEvadeReaction` (0x006AAE20) with its own hand's record
            // (`OnAttackImpactReactionEvent` 0x006AB040: "Left" in the text, the off hand's): that record a miss, its target
            // may evade (the target's side of the gate is `evade`'s).
            for r in s.reacts.iter_mut().filter(|r| !r.done && now >= r.at) {
                r.done = true;
                let hand = s.swing.hands[r.hand.unwrap_or(0)];
                if hand.result == paragon_core::RESULT_MISS {
                    body.performer.evade_for = Some(hand.target);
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
                    o.creature.loaded.on_anim_event_projectile_load(shot.key);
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
            if s.shot
                .as_ref()
                .is_some_and(|shot| !shot.launched && now >= shot.launch_at)
                && let Some(mut shot) = s.shot.take()
            {
                shot.launched = true;
                shot.last = now;
                // `RaiseProjectileLaunched` (0x006AFA40): the look-at's byte cleared, the oldest queued projectile popped.
                if let Some(o) = self.world.0.get_mut(object) {
                    o.creature.loaded.launched();
                }
                shot.arrow = self.world.0.get(object).map(|o| {
                    paragon_core::Flying::new(o.creature.prop01.unwrap_or(paragon_core::math::Vec3::new(
                        o.position.x,
                        o.position.y,
                        o.position.z + ARROW_LAUNCH_HEIGHT,
                    )))
                });
                let mut impact = s.impacts.pop().unwrap_or(Impact {
                    at: now,
                    hand: None,
                    done: false,
                });
                // A miss (result 3 alone) is retargeted at the release (0x007E822A -> 0x007E76D0): a fixed point past the target.
                // The aim it scatters from is `GetDestination`'s (0x007E76E4), the arrow's own hook first.
                let usual_aim = arrow_aim_of(&self.world.0, target, shot.hook); // 0x007E76E4
                if s.swing.hands[0].result == paragon_core::RESULT_MISS
                    && let (Some(arrow), Some(aim)) = (shot.arrow, usual_aim)
                {
                    let angle = self.world.0.random_below(180) as f32;
                    let unit = self.world.0.random_below(32768) as f32 / 32767.0;
                    shot.miss = Some(paragon_core::miss_destination(arrow.at, aim, angle, unit));
                    // The impact comes when the arrow stops, not at the planned time.
                    impact.at = f32::INFINITY;
                }
                // Projectile Fire spends a real arrow and makes ammunition where the slot is empty.
                with_functions(self.world, self.install, self.cache, self.talks, |f| {
                    paragon_core::shot_fired(f, object)
                });
                let at = |id: u32| {
                    self.world
                        .0
                        .get(id)
                        .map(|o| o.position.glam() + Vec3::Z * PROJECTILE_HEIGHT)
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
                // From here the arrow is its own object, flown by `fly_arrows` whatever becomes of the command.
                body.performer.arrows_away.push(paragon_core::swing::ArrowAway {
                    target,
                    swing: s.swing.clone(),
                    impact,
                    shot,
                });
            }
            // A melee swing's blows (a shot's is its arrow's).
            for i in 0..s.impacts.len() {
                if s.shot.is_some() || s.impacts[i].done || now < s.impacts[i].at {
                    continue;
                }
                s.impacts[i].done = true;
                // An impact raises the blow of its own hand; a hand with no record raises none (the demon's "|Left" clips).
                let blow = s.impacts[i]
                    .hand
                    .map_or_else(|| s.swing.clone(), |h| s.swing.of_hand(h));
                self.strike(object, target, &blow, false);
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
            .map(|o| o.position.glam())
        else {
            self.end(object, paragon_core::TARGET_DESTROYED, body);
            return;
        };
        let here = body.at.translation;
        // The approach is the one `Commands::AttackStart` (0x00742FD0, at 0x00743057) chose at the start, whatever the hands
        // hold now (`AttackState::ranged`): sub-action 15 (0x007AA200) for a ranged weapon, in range when the target is
        // within its Range, else a walk toward the target; else sub-action 4 (0x007AA560), the target asked for the
        // attacker's place on its melee ring on every update, claiming it (-5 where the ring has no room); in reach is
        // InMeleeReach, the centres within both spaces and 1.2 m and the attacker within 1.25 m of the place; else it walks
        // to the place, found again as `goal_moved` says.
        let ranged = state.ranged;
        // The approach's first run (flag 0 clear) that does not answer 1 at once draws on the move: `SetWeaponState(creature,
        // int 2 = 1, overlay 1)` (0x007A4F90; ApproachMelee at 0x007AA76E after `InMeleeReach` failed at 0x007AA74D `JZ`,
        // ApproachRanged after its band-and-sight test, before `CheckModalAbilities` and the goal), whatever the move update
        // then finds.
        let first_run = !state.approach.begun && !state.turning && state.prepared.is_none();
        let (arrived, goal, draws) = if state.turning || state.prepared.is_some() {
            (true, there.truncate(), false)
        } else if let Some(range) = ranged {
            // Within the stop distance, and with a line of sight (0x0067C750): the shot's ray, eye to eye, over the
            // level's collision. In the band without one the stop distance is cut by 1 m an update and the walk goes
            // on; once a cut would bring it to both spaces the walk is given up as an arrival (`paragon_core::sight_cut`):
            // the move update 0x007A9130, called by sub-action 15 (0x007AA200) with flags 7, overwrites its -6 with 1 when
            // the flags' bit 4 is set (0x007A973E, 0x007A9746 `test byte [ebp+0x14], 4`, 0x007A976E), so the approach
            // answers 1 and the attack goes on to its turn and its shot step, which tests the sight again (below).
            // A creature target: the eye-to-eye ray (mask 0x24, creatures not blocking); a placeable: the placeable
            // branch's ray (mask 4, `Ground::placeable_clear`), from the attacker's eye to its place.
            let ray = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::attack_sight_ray(f, object, target)
            });
            let sight = shot_sight(self.ground, ray, target);
            let spaces = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::ranged_spaces(f, object, target)
            });
            // Floats 0 and 1 are the range and both spaces (float 2 = their difference); the band is about the goal, the
            // target's place with `spaces` toward the walker (0x007A6CA0), so a straight approach stops `range` from the target.
            let run = Ranged {
                here: here.truncate().core(),
                target: there.truncate().core(),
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
                .core()
            });
            // The first run's immediate answer 1 (0x007AA47B) leaves no band chosen.
            let draws = first_run && state.approach.band.is_some();
            (
                arrived,
                state.approach.band_goal().map_or(there.truncate(), |goal| goal.glam()),
                draws,
            )
        } else {
            let Some(place) = melee_place(
                self.world,
                self.install,
                self.cache,
                self.talks,
                self.grid.as_deref_mut(),
                object,
                target,
            ) else {
                self.end(object, NO_SPACE, body);
                return;
            };
            // A later run of `ApproachMelee` (flag 0 set: `GetFlag(0)`, 0x007AA684 `JNZ 0x007aa86d`) fails -8 for a creature
            // whose effects forbid its movement (0x007AA870 `CALL GetEffectsFlags`, 0x007AA875 `TEST AL, 0x1`, 0x007AA877 `JZ`,
            // 0x007AA879 `MOV EAX, 0xfffffff8`), after the ring's place is asked (0x007AA64E); `ApproachRanged` has no such test.
            if state.approach.begun
                && with_functions(self.world, self.install, self.cache, self.talks, |f| {
                    paragon_core::movement_disabled(f, object)
                })
            {
                self.end(object, paragon_core::TURN_DISABLED, body);
                return;
            }
            // Slot 33 (InMeleeReach) is asked at the first run, and on later runs only of a target that is no creature
            // (0x007AA893); a creature's approach ends by the band of its place alone (`on_place`).
            let in_reach = reach_asked(self.world, state.approach.begun, target)
                && with_functions(self.world, self.install, self.cache, self.talks, |f| {
                    paragon_core::in_melee_reach(f, object, target, place.core())
                });
            let arrived = in_reach || paragon_core::on_place(here.truncate().core(), place.core());
            (arrived, place, first_run && !in_reach)
        };
        if draws {
            // `SetWeaponState(creature, 1, overlay 1)` (0x007A4F90, `set_weapon_state`): weapons not drawn are drawn over the
            // legs (row 108 at a 3.0 blend), or with no such clip the combat trees taken at once; drawn, its guards.
            super::performer::set_weapon_state(&mut self.world.0, body.performer, body.player, object, 1, now);
        }
        let Some(state) = body.performer.attack.as_mut() else {
            return;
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
                Walk::Ended(status) => {
                    self.end(object, status, body);
                    return;
                }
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
                            .play_movement(body.player, walk, MOVE_BLEND)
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
        body.walker.stop_movement(true);
        // `CSSubActionHandler::AttackPrepare` (the attack's `CommandStep`, 0x007A6150, read 2026-11-06), once: the target gone or
        // dead fails -7 (tested above), then `SetWeaponState(attacker, 1, overlay 0)` (0x007A4F90): weapons not drawn get the
        // standing draw (sub-action 48 put in front, `DrawOrSheathe` 0x007A26E0, done at once where the overlay's draw is under
        // way: `stance_already`), which the turn and the swing wait for.
        if body.performer.attack.as_ref().is_some_and(|a| a.prepared.is_none()) {
            let until = self.prepare(object, body);
            if let Some(a) = body.performer.attack.as_mut() {
                a.prepared = Some(until);
            }
        }
        let Some(state) = body.performer.attack.as_mut() else {
            return;
        };
        if state.prepared.is_some_and(|until| now < until) {
            return;
        }
        // The side turn attack (`AttackPrepare` at 0x007A62C4): a melee attacker with `HasTurnAttacks` and its target 45 to 135
        // degrees off its facing attacks with sub-action 13 alone: no turn to face, no swing.
        if ranged.is_none()
            && !state.turning
            && with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::turn_attack_wanted(f, object, target)
            })
        {
            self.attack_pending_turn(object, target, body);
            return;
        }
        // The turn's goal (TurnToObject, sub-action 39, 0x007A69E0, `turn_goal`): the target's position for a ranged weapon,
        // else its strike point as seen from the attacker. `AttackPrepare` adds it before the shot's step as before the swing.
        let Some(goal) = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_core::turn_goal(f, object, target)
        }) else {
            self.end(object, paragon_core::FAILED, body);
            return;
        };
        let way = goal.glam() - here;
        // `TurnToward` 0x007A51F0: a way under the float 1e-6 at 0x00B21168 is done at once (0x007A522A).
        if way.truncate().length_squared() > 1e-6 {
            let desired = f32::atan2(-way.x, way.y);
            // The turn (sub-action 39, `CSSubActionHandler::TurnToward` 0x007A51F0, `paragon_core::turn_toward_run`): from a
            // facing within a degree of the target's way it is done; else each run gives the movement controller the way to
            // the target where it now is (`SetDesiredFacing` and `SetMoveTarget` at 0x007A5345, so the turn follows a
            // moving target: state 4, movement/walk.rs: over 30 degrees its turn clip, 59 or 61, at 120 degrees a second,
            // 240 with the combat flag, else the fast turn), the same turn an ability's is (abilities.rs), and the command
            // waits while the angle is over a degree. A creature whose effects' flags have bit 2 fails -8 (0x007A5301).
            // `TurnToward` also runs one `MovementController::Update` itself and sets the orientation from it, for a
            // creature not drawn (byte +0xAA4, `turn_toward_update`).
            let facing = body.walker.facing.to_degrees();
            let run = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::turn_toward_run(f, object, way.core(), facing)
            });
            if run == paragon_core::TurnRun::Disabled {
                self.end(object, paragon_core::TURN_DISABLED, body);
                return;
            }
            let Some(state) = body.performer.attack.as_mut() else {
                return;
            };
            let wait = run == paragon_core::TurnRun::Turning;
            if wait || state.turning {
                state.turning = true;
                if wait {
                    body.walker.turning = Some(desired);
                }
                if wait {
                    crate::movement::transition::turn_toward_update(
                        body.walker,
                        paragon_core::drawn(&self.world.0, object),
                        desired,
                        self.world.0.update_ms(object, self.ms),
                    );
                }
            }
            // The script world's facing is the drawn one's (walk.rs draws the walker's when the creature stands).
            if let Some(o) = self.world.0.get_mut(object) {
                o.set_facing(body.walker.facing.to_degrees());
            }
            if wait {
                return;
            }
        }
        // The pending step (`CSSubActionHandler::CommandStep` 0x007A1E40): COMMAND_PENDING asked of the scripts, or the
        // command's forced result taken.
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
            let ray = with_functions(self.world, self.install, self.cache, self.talks, |f| {
                paragon_core::attack_sight_ray(f, object, target)
            });
            if !shot_sight(self.ground, ray, target) {
                self.end(object, SUCCESSFUL, body);
                return;
            }
            self.shoot(object, target, swing, body);
            return;
        }
        self.swing(object, target, swing, body);
    }

    /// `AttackPrepare`'s draw (`SetWeaponState(attacker, 1, overlay 0)` 0x007A4F90): when the standing draw it put in front ends
    /// (`play_stance`'s step, sub-action 48), now where none was needed. Drawn already (`WeaponsDrawn` equal to the draw), the
    /// guards are `set_weapon_state`'s: nothing where the movement controller's combat flag (`CCCreature` +0xB29, +0xF9 of the
    /// controller at +0xA30, written by `MovementController::SetCombatSpeed` 0x00A631D0 from `SetCombatTrees` 0x006A7F30:
    /// `stance_wanted`) already is drawn, nothing where the creature has a weapon set (`CCCombatData` +0x1C, not
    /// `s_weaponSetNone`), else the combat trees (`SetCombatTrees(1)`). The overlay argument only chooses the not-drawn branch.
    fn prepare(&mut self, object: u32, body: &mut Body<'_>) -> f32 {
        let now = self.now;
        let (drawn, combat_state) = self.world.0.get(object).map_or((true, 0), |o| {
            (
                paragon_core::weapons_drawn(o),
                o.state.get("combat_state").copied().unwrap_or(0),
            )
        });
        if drawn {
            super::performer::set_weapon_state(&mut self.world.0, body.performer, body.player, object, 1, now);
            return now;
        }
        let overlay = body.performer.upper.and(body.performer.drawing.map(|d| d.1));
        if paragon_core::performing::stance_already(true, drawn, overlay) {
            return now;
        }
        let step = super::performer::play_stance(
            &mut self.world.0,
            body.performer,
            body.player,
            body.transitions,
            object,
            true,
            combat_state,
            now,
        );
        self.say(format!(
            "{now:.2} s: object {object} draws before its swing ({step:?} s)"
        ));
        step.map_or(now, |seconds| now + seconds)
    }

    /// `CSSubActionHandler::AttackPendingTurn` (sub-action 13, 0x007A3440, `paragon_core::attack_pending_turn`): COMMAND_PENDING,
    /// then the side clip (179 right, 180 left) played as sub-action 37 with its flag 2 and the yaw it turns to (float 2), the
    /// placement's share 0.25 (float 1, which `PlayAnimation` hands `ApplyAnimationPlacement`): the clip's root motion eases the
    /// facing there (`ApplyAnimationPlacement` 0x007A3370). Its blows are
    /// the clip's AttackImpact events, as a swing's; no reach, elevation or sight is tested, and the command's forced result is
    /// not passed to it. The sub-action's time is the row's `AnimationStepLength` (0x006957A0, `PlayAnimation` 0x007A4390 with
    /// flags 3 and 4 clear: the clip and what it runs on into up to the first loop, `paragon_core::animation::animation_step_length`).
    fn attack_pending_turn(&mut self, object: u32, target: u32, body: &mut Body<'_>) {
        let now = self.now;
        let turned = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            paragon_core::attack_pending_turn(f, object, target)
        });
        let turn = match turned {
            Ok(turn) => turn,
            Err(status) => {
                self.end(object, status, body);
                return;
            }
        };
        let swing = self
            .world
            .0
            .get(object)
            .map_or_else(paragon_core::Swing::default, |o| paragon_core::Swing {
                hands: o.creature.attack.hands,
                duration: o.creature.attack.duration,
                aim_loop: o.creature.attack.aim_loop,
                left: false,
            });
        let Some((node, _)) = body.performer.clips.get(&turn.clip).copied() else {
            // No clip for the row: `CSSubActionHandler::PlayAnimation` 0x007A4390 answers -3 (`return 0xfffffffd` at its
            // `HasAnimName` test), the command fails.
            self.end(object, paragon_core::PLAY_REFUSED, body);
            return;
        };
        let seconds = {
            use paragon_core::Data;
            let data = InstallData::new(self.install, self.talks);
            let tree = super::approach::clip_tree_of(&self.world.0, object);
            let clips = &body.performer.clips;
            // A row the creature's trees lack but which has an AnimName is -1 s (0x00A5F7FB, core's `get_node_length_by_id`), not 0.
            let node = |r: i32| -> i32 {
                let seconds = clips.get(&r).map(|c| c.1).or_else(|| {
                    tree.as_ref()
                        .and_then(|t| data.animation_length(t.appearance, t.gender, r))
                });
                let named = data
                    .m2da_string(TABLE_ANIMATIONS, "AnimName", r, "")
                    .is_some_and(|n| !n.is_empty());
                paragon_core::animation::get_node_length_by_id(r, seconds, named)
            };
            let looping = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "Type", r, "").unwrap_or(0) & 1 != 0;
            let next = |r: i32| data.m2da_int(TABLE_ANIMATIONS, "TransitionTo", r, "").unwrap_or(0);
            let file = |r: i32| {
                tree.as_ref()
                    .and_then(|t| super::performer::tree_file(self.install, t, clips.trees(), r))
            };
            paragon_core::movement::ms_seconds(paragon_core::animation::animation_step_length(
                &paragon_core::animation::StepRows {
                    length_ms: &node,
                    has_node: &|r| clips.contains_key(&r),
                    loops: &looping,
                    transition_to: &next,
                    event_ms: &|r, id| {
                        file(r).and_then(|f| super::performer::clip_event_ms(self.install, &f, id as u32))
                    },
                    killer: paragon_core::killer_rows(&self.world.0, object),
                },
                turn.clip,
            ))
        };
        // Sub-action 37's play at its default rate (int 7 unset: 2.5, `PlayAnimation` 0x007A4390), the commands' `BLEND`.
        body.transitions.play(body.player, turn.clip, node, BLEND);
        self.motions.push(MotionAsk::Placed {
            object,
            row: turn.clip,
            seconds,
            placement: paragon_core::sync::Placement {
                position: None,
                facing: Some(turn.facing),
                percentage: paragon_core::PENDING_TURN_BLEND,
            },
        });
        let events = body.performer.swing_events.get(&node);
        let impacts = swing_impacts(events, now, 1.0, seconds);
        let reacts = reactions(events, now, 1.0);
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        self.say(format!(
            "{now:.2} s: object {object} turn-attacks {target}: {results:?}, row {}, to {:.0} degrees",
            turn.clip, turn.facing
        ));
        if let Some(state) = body.performer.attack.as_mut() {
            state.turning = true;
            state.swing = Some(SwingState {
                swing,
                is_swing: false,
                melee: true,
                reacts,
                impacts,
                until: now + seconds,
                steps: Vec::new(),
                aim_wait: None,
                shot: None,
                away: paragon_core::scene_away(&self.world.0, object),
            });
        }
    }

    /// The swing (`CSSubActionHandler::Swing` 0x007A87C0, read whole 2026-11-06) once COMMAND_PENDING has answered or the command
    /// forces a result: the clip picked by the merged result and the hands' mask (`paragon_core::swing_key`; a result of 0 plays
    /// nothing and the swing is over at once, with no blow), played as `PlayAttackAnimationRow` (0x006A41A0) times it; then the
    /// lunge to the attacker's ring place (`paragon_core::swing_lunge`), whose ring with no room fails the swing -5 with its
    /// clip begun.
    fn swing(&mut self, object: u32, target: u32, swing: paragon_core::Swing, body: &mut Body<'_>) {
        let now = self.now;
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
        let forced = paragon_core::forced_result(&self.world.0, object);
        let (result, mask) = paragon_core::swing_key(&swing, forced, style);
        if result == 0 {
            // No animation, +0x14 = 0 and flag 0 left clear: `RemainingMs` < 1 answers 1 at once (0x007A8A7F -> 0x007A8BB0).
            self.say(format!(
                "{now:.2} s: object {object}'s swing at {target} merges to no result: no clip"
            ));
            self.end(object, SUCCESSFUL, body);
            return;
        }
        let row = body
            .performer
            .pick_swing(combat_anims(self.install), result, mask, &mut self.world.0.random);
        let clips = &body.performer.clips;
        // `HasAnimation(row)` else 107 (0x006A41A0).
        let row = if clips.contains_key(&row) { row } else { ATTACK_SWING };
        let clip = clips.get(&row).copied();
        // Its time, speed and fade in, as the swing's play call works them out (0x006A41A0, `paragon_core::swing_timing`).
        let timing = paragon_core::swing_timing(
            swing.duration,
            clip.map(|(_, length)| length),
            SWING_SECONDS,
            BLEND.as_secs_f32(),
        );
        let (seconds, speed) = (timing.seconds, timing.speed);
        let fade = Duration::from_secs_f32(timing.fade);
        let pause = body.performer.pause;
        match clip {
            Some((node, _)) => _ = body.transitions.play(body.player, row, node, fade).set_speed(speed),
            None => _ = body.transitions.play(body.player, PAUSE_ROW, pause, BLEND).repeat(),
        }
        // The lunge, after the play (0x007A8A8E), only for a swing of some time (0x007A8A88 `JLE` past it): to the attacker's
        // ring place, at the space 0.0.
        let (world, install, cache, talks) = (&mut *self.world, self.install, &mut *self.cache, self.talks);
        let lunge = if seconds > 0.0 {
            with_own_stamp_lifted(self.grid.as_deref_mut(), object, |grid| {
                with_functions(world, install, cache, talks, |f| {
                    paragon_core::swing_lunge(f, object, target, &|p| ring_fits(grid, p.glam(), 0.0))
                })
            })
        } else {
            Ok(None)
        };
        match lunge {
            Err(status) => {
                self.end(object, status, body);
                return;
            }
            Ok(Some(to)) => {
                self.say(format!("{now:.2} s: object {object} lunges to {to:.2?}"));
                self.motions.push(MotionAsk::Lunge {
                    object,
                    to: to.glam(),
                    rate: speed,
                });
            }
            Ok(None) => {}
        }
        // The blow lands at the clip's AttackImpact event, over the speed (the two-handed swings' too: event 1 at
        // 1.07 to 1.27 s); a clip whose events cannot be read at a fraction of the swing.
        let events = clip.and_then(|(node, _)| body.performer.swing_events.get(&node));
        let impacts = swing_impacts(events, now, speed, seconds);
        let reacts = reactions(events, now, speed);
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        self.say(format!(
            "{now:.2} s: object {object} swings at {target}: {results:?} as {result} (forced {forced}) for {seconds:.2} s, row {row}"
        ));
        if let Some(state) = body.performer.attack.as_mut() {
            state.swing = Some(SwingState {
                swing,
                is_swing: true,
                melee: true,
                reacts,
                impacts,
                until: now + seconds,
                steps: Vec::new(),
                aim_wait: None,
                shot: None,
                away: paragon_core::scene_away(&self.world.0, object),
            });
        }
    }

    /// A blow struck: ATTACK_IMPACT per hand (`RaiseAttackImpact` 0x006A6080) and the weapons' on-hit events.
    fn strike(&mut self, object: u32, target: u32, blow: &paragon_core::Swing, shot: bool) {
        let now = self.now;
        paragon_core::attack_impact(&mut self.world.0, object, target, blow);
        // The weapons' on-hit events of the landed blows (item_props.rs).
        let data = InstallData::new(self.install, self.talks);
        let mut functions = paragon_core::Functions::new(&mut self.world.0);
        functions.data = Some(&data);
        paragon_core::landed_blow(&mut functions, object, target, blow, shot);
        let results: Vec<i32> = blow.hands.iter().map(|h| h.result).collect();
        self.say(format!("{now:.2} s: object {object} strikes {target}: {results:?}"));
    }

    /// The shooter's arrows away, each a frame of its flight (0x007E9170, DAOLib dev/COMBAT.md:152): it re-reads its aim, moves
    /// toward it at the flight's speed and sweeps the step (0x007E8C10, `paragon_core::Flying::update`); a stop makes the
    /// swing's hits BLOCKED and the impact comes at once, at the hit point. At the planned impact an arrow not yet there
    /// finishes its path. A miss flies on to its far point until something stops it (its impact) or it passes 1000 m (none,
    /// 0x007E9630). The command that shot it has nothing to do with it any more.
    pub(super) fn fly_arrows(&mut self, object: u32, performer: &mut Performer) {
        let now = self.now;
        let mut away = std::mem::take(&mut performer.arrows_away);
        for a in away.iter_mut() {
            let target = a.target;
            let shot = &mut a.shot;
            if !shot.arrived
                && shot.stuck.is_none()
                && let Some(mut arrow) = shot.arrow
                && let Some(aim) = shot.miss.or_else(|| arrow_aim_of(&self.world.0, target, shot.hook))
            // 0x007E919D
            {
                let due = shot.miss.is_none() && now >= a.impact.at;
                let dt = (now - shot.last).max(0.0);
                shot.last = now;
                // The shooter's space as it is now, asked at each sweep (`IsInsideCasterSpace` 0x007E6A10).
                let skip = {
                    let data = InstallData::new(self.install, self.talks);
                    let mut f = paragon_core::Functions::new(&mut self.world.0);
                    f.data = Some(&data);
                    paragon_core::arrow_sweep_skip(&f, object)
                };
                let ground = self.ground;
                let mut ray = |p: paragon_core::math::Vec3, q: paragon_core::math::Vec3, m: u32| {
                    ground
                        .and_then(|g| g.arrow_ray(p.to_array(), q.to_array(), m))
                        .map(|(at, struck)| (paragon_core::math::Vec3::from_array(at), struck))
                };
                let world = &mut *self.world;
                // `CProjectile::ComputeStuckPosition` 0x007E6A80: the C runtime's `rand()` (0x008E6A8E), taken modulo 100 there.
                let mut roll = || world.0.random.crt_rand();
                // With a miss's target id -1 the original target is not excluded from the sweep (0x007E8CF9).
                let ignored = if shot.miss.is_some() {
                    paragon_core::OBJECT_INVALID
                } else {
                    target
                };
                let before = arrow.at.glam();
                let (stop, arrived) = match shot.flight.as_ref().filter(|_| !due) {
                    Some(flight) => arrow.update(flight, dt, aim, skip, object, ignored, &mut roll, &mut ray),
                    // At the planned impact (or with no row read) the arrow finishes its path in one step.
                    None => arrow.finish(
                        aim,
                        Some(skip),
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
                let at = arrow.at.glam();
                let heading = (at - before)
                    .try_normalize()
                    .or_else(|| (aim.glam() - at).try_normalize())
                    .unwrap_or(Vec3::Y);
                let phase = if stop.is_some() || shot.arrived {
                    // At the arrival (0x007E90B0) it sticks into the object it ends on when there is one (0x007E79D0): a
                    // creature hit (the attack's target), or an object a stop struck, kept where it stopped (its result 5,
                    // or a miss's 3). A wall leaves no object (the stop's id unwritten, a float's bits: no object); a
                    // miss's flight has none (its target -1).
                    let (stuck_in, kept) = match stop {
                        Some(stop) => (stop.object, true),
                        None if shot.miss.is_some() => (None, true),
                        None => (Some(target), false),
                    };
                    crate::render::arrows::ArrowPhase::Arrived {
                        at,
                        heading,
                        target: stuck_in,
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
                // A miss that flew its whole way with nothing met (past 1000 m) is removed with no impact (0x007E9630).
                if shot.miss.is_some() && arrived && stop.is_none() {
                    a.impact.done = true;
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
                                at: stop.point.glam(),
                                surface,
                            },
                        });
                    }
                    // A miss stays a miss (only a non-3 becomes 5); a wall behind it is struck all the same.
                    if shot.miss.is_none() {
                        paragon_core::block_arrow(&mut a.swing);
                    }
                    if !a.impact.done {
                        a.impact.at = a.impact.at.min(now);
                    }
                    let line = format!(
                        "{now:.2} s: object {object}'s arrow is stopped at {:?} (sits at {:?}) by {:?}, {:.1} m flown",
                        stop.point, stop.stuck, stop.object, arrow.flown
                    );
                    self.say(line);
                }
            }
            if !a.impact.done && now >= a.impact.at {
                a.impact.done = true;
                // The arrow's impact is the target's when it struck it (0x007E90B0; a miss flies past, a block stops short).
                let hit = a
                    .swing
                    .hands
                    .first()
                    // `CProjectile` arrival 0x007E90B0: a result of 0, 3 (miss), 5 (blocked) or 8 strikes no target.
                    .is_some_and(|h| !matches!(h.result, 0 | 3 | 5 | 8));
                self.shots.push(crate::audio::creature_sound::ProjectileSound {
                    shooter: object,
                    target,
                    row: a.shot.row,
                    phase: crate::audio::creature_sound::ProjectilePhase::Arrived { hit },
                });
                let blow = a.swing.clone();
                self.strike(object, target, &blow, true);
            }
        }
        // An arrow is done once it has struck (or been lost) and come to rest.
        away.retain(|a| !(a.impact.done && (a.shot.arrived || a.shot.stuck.is_some())));
        performer.arrows_away.append(&mut away);
    }
}

/// A clip's reactions (event 2) as the swing's timeline holds them, each for its hand, over the clip's speed.
fn reactions(events: Option<&SwingEvents>, now: f32, speed: f32) -> Vec<Impact> {
    events.map_or_else(Vec::new, |e| {
        e.reacts
            .iter()
            .map(|&(t, hand)| Impact {
                at: now + t / speed,
                hand: Some(hand),
                done: false,
            })
            .collect()
    })
}

impl Attacking<'_> {
    /// A ranged attacker's shot once in range and the scripts have answered (the attack's sub-action 2 then the
    /// steps `0x007A4DD0` queues, DAOLib src/dao/Animation.cpp): `Aim` (249) for the scripts' attack time where they
    /// set one (SetAttackDuration, for a humanoid), else at its own length; the aim wait, SetAimLoopDuration's
    /// seconds; then `Fire` (243) at its own length and its Withdraw, with which the command ends. The arrow is made at the
    /// load event and leaves at Fire's ProjectileFire event as its own object (`fly_arrows`), its blow landing when it
    /// arrives, after the command if need be.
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
        let (flight, row, arrow_flight) = with_functions(self.world, self.install, self.cache, self.talks, |f| {
            (
                paragon_core::ranged_flight_seconds(f, object, target),
                paragon_core::ranged_projectile(f, object),
                paragon_core::ranged_flight(f, object),
            )
        });
        let pause = body.performer.pause;
        match aim {
            Some((node, _)) => {
                _ = body
                    .transitions
                    .play(body.player, AIM, node, BLEND)
                    .set_speed(aim_speed)
            }
            None => _ = body.transitions.play(body.player, PAUSE_ROW, pause, BLEND).repeat(),
        }
        let results: Vec<i32> = swing.hands.iter().map(|h| h.result).collect();
        self.say(format!(
            "{now:.2} s: object {object} shoots at {target}: {results:?}, aim {aim_seconds:.2} s, wait {wait:.2} s, fire {fire_seconds:.2} s"
        ));
        if let Some(state) = body.performer.attack.as_mut() {
            // A weapon with no projectile row looses nothing: its blow lands at the planned time, within the command.
            let impact_at = fire_at + launched + flight;
            let until = if row.is_some() {
                fire_at + fire_seconds
            } else {
                (fire_at + fire_seconds).max(impact_at)
            };
            state.swing = Some(SwingState {
                swing,
                is_swing: false,
                melee: false,
                reacts: Vec::new(),
                impacts: vec![Impact {
                    at: impact_at,
                    hand: None,
                    done: false,
                }],
                until,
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
        self.walker.stop_movement(!self.walker.driven);
        if self.walker.motion == crate::movement::transition::Motion::Idle {
            let pause = self.performer.pause;
            self.transitions.play(self.player, PAUSE_ROW, pause, BLEND).repeat();
        }
    }

    /// Stopped where it is, the clip of row `row` played with the blend code -2.0: a fade over a fifth of the clip's
    /// length (CCCreature::Play 0x006AA7E0 through slot 44); the usual blend where the creature has no such clip.
    fn stand_blended(&mut self, row: i32) {
        self.walker.path.clear();
        self.walker.next = 0;
        let (row, (node, length)) = self
            .performer
            .clips
            .get(&row)
            .map_or((PAUSE_ROW, (self.performer.pause, 0.0)), |&clip| (row, clip));
        let blend = if length > 0.0 {
            Duration::from_secs_f32(length * 0.2)
        } else {
            BLEND
        };
        self.transitions.play(self.player, row, node, blend).repeat();
    }
}

/// The animation row of a creature's pause (anim_base row 1).
const PAUSE_ROW: i32 = 1;
