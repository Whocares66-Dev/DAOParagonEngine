//! A swing's and a shot's timed state as plain data (the attack command, DAOLib dev/COMBAT.md, "The attack command"): the
//! blows of a swing at the clip's events, the steps of a ranged shot, the arrow's flight state, the aim's cone and the rules
//! that plan them from clip lengths and events. The app (`paragon`, scripting/attack.rs) reads the creature's clips, calls
//! these, plays the clips and draws the arrows.

use crate::World;
use crate::angle::acos_approx;
use std::time::Duration;

/// anim_base's `Aim` and `Fire`, the steps 37 of a ranged shot (`0x007A4DD0`, DAOLib src/dao/Animation.cpp).
pub const AIM: i32 = 249;
pub const FIRE: i32 = 243;
/// anim_base's `Withdraw`, Fire's `TransitionTo` (Fire 243 -> 248 -> 1, the pause, which loops): the Fire step runs on into it
/// (`AnimationStepLength`, 0x006957A0: the clip plus what it runs on into, up to the first loop; DAOLib dev/ANIMATION.md and
/// src/dao/Animation.cpp). Bow: Fire 0.433 s + Withdraw 0.333 s = the 766 ms seen in play.
pub const WITHDRAW: i32 = 248;
/// anim_base's `Aim Loop`, Aim's TransitionTo (a loop): what a shot holds through SetAimLoopDuration's wait. Seen in play
/// (Eluvian's animation.played, a bandit archer at 8 m): Aim 249 at 1.044 for 1.50 s, Aim Loop 242 for 0.30 s, Fire 243 for
/// 0.43 s, Withdraw 248 for 0.33 s, Pause; the arrow's attack_impact about 0.1 s after Fire begins.
pub const AIM_LOOP: i32 = 242;

/// A swing's length when neither the scripts (SetAttackDuration) nor a clip gives one.
pub const SWING_SECONDS: f32 = 1.5;
/// Stand-in, for a clip with no readable event 1: the impact at this fraction of the swing.
pub const IMPACT_AT: f32 = 0.5;
/// `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`.
pub const NO_SPACE: i32 = -5;

/// Stand-in where the shooter has no Prop01 node posed (`CreatureData::prop01` is the arrow's launch, 0x007E80E0): its
/// height measured from vanilla's sweep watch (DAOLib #229, hurlock archers: the first rays at z 0.92 to 0.95).
pub const ARROW_LAUNCH_HEIGHT: f32 = 0.95;
/// Stand-in where the target has no CrustHook1 posed (`crust_nodes`, the aim's hook, 0x007E6F00): measured the same way
/// (rays ending at z 1.35 to 1.40 over a human hero's feet).
pub const ARROW_AIM_HEIGHT: f32 = 1.4;

/// The aim's widest angle between the shooter's facing and its target, in degrees (0x00B2117C).
const AIM_CONE: f32 = 67.5;

/// anim_combat's Attack v1 and Miss v1: the swings an attack plays, for a hit and a miss.
pub const ATTACK_SWING: i32 = 107;
/// The swings a creature is given clips for (level.rs).
pub const SWINGS: [i32; 10] = [107, 106, 138, 139, 140, 102, 105, 182, 191, 192];

/// The swings' rows and the weapon hands they are for (nosynccombatanims, table 104, which `CombatAnimTable::Load` 0x00A3B240
/// reads into a key's rows by result, wield mask and target: here the table's rows as the swing's two pools; WeaponWield 1
/// the main hand's, 2 the off hand's, as a dual wielder's "|Left" clips): the hits, then the misses.
pub const HIT_ROWS: [(i32, u8); 6] = [(107, 1), (106, 1), (138, 1), (139, 2), (140, 2), (102, 2)];
pub const MISS_ROWS: [(i32, u8); 4] = [(105, 1), (182, 1), (191, 2), (192, 2)];

/// A creature's attack command under way.
pub struct AttackState {
    /// The command's id, to see it has not been cleared under the attack.
    pub command: u64,
    pub target: u32,
    /// The walk into reach (approach.rs; the AIMaster time slice, DAOLib dev/TURN_BASED.md:209).
    pub approach: crate::approach::Approach,
    /// The approach is over and the turn to face (sub-action 39) has begun: the arrival is not asked again, as the exe's
    /// sub-actions are separate (0x007A6150 queues them in a row).
    pub turning: bool,
    pub swing: Option<SwingState>,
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
    /// The events of a clip as (id, seconds, text).
    pub fn of<'a>(events: impl IntoIterator<Item = (u32, f64, &'a str)> + Clone) -> SwingEvents {
        let mut impacts: Vec<(f32, usize)> = events
            .clone()
            .into_iter()
            .filter(|e| e.0 == 1)
            .map(|e| (e.1 as f32, crate::impact_hand(e.2)))
            .collect();
        impacts.sort_by(|a, b| a.0.total_cmp(&b.0));
        let react = events.into_iter().find(|e| e.0 == 2).map(|e| e.1 as f32);
        SwingEvents { impacts, react }
    }
}

/// The swing's blows: each at its clip event over the speed (the two-handed swings' too: event 1 at 1.07 to 1.27 s); a clip
/// whose events cannot be read, at a fraction of the swing.
pub fn swing_impacts(events: Option<&SwingEvents>, now: f32, speed: f32, seconds: f32) -> Vec<Impact> {
    match events.filter(|e| !e.impacts.is_empty()) {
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
    }
}

/// The swing played: the scripts' results, when it lands and when it ends.
pub struct SwingState {
    pub swing: crate::Swing,
    /// A melee swing (the evade's gate: not a shot).
    pub melee: bool,
    /// The clip's AttackImpactReaction (event 2): when the target reacts to a miss, and whether it has.
    pub react_at: Option<f32>,
    pub reacted: bool,
    /// The blows of the swing, each at its clip event (a shot's one arrow: every hand).
    pub impacts: Vec<Impact>,
    pub until: f32,
    /// The clips that follow the first, in order: when each begins, its animation row (found in the figure's clips when it
    /// plays), whether it loops and its fade in (a shot's Aim Loop, Fire and Withdraw).
    pub steps: Vec<(f32, i32, bool, Duration)>,
    /// A shot's aim wait, sub-action 6, from when until when; none for a swing.
    pub aim_wait: Option<(f32, f32)>,
    /// A shot's projectile, for its sounds: none for a swing or a weapon without one.
    pub shot: Option<Shot>,
    /// The creature's seconds out of the scene (`paragon_core::scene_away`) the events have been put back for.
    pub away: f64,
}

impl SwingState {
    /// Puts the clip's events back by the seconds the creature has been out of the scene since last asked: its animation
    /// was not running, so its steps, its reaction, the projectile's load and launch and the blows that fall to it fall that
    /// much later. An arrow already away is the projectile's own, and the command's end, its sub-action's wait, is not the
    /// animation's.
    pub fn wait_for_scene(&mut self, away: f64) {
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
pub struct Impact {
    pub at: f32,
    pub hand: Option<usize>,
    pub done: bool,
}

/// A ranged attack's projectile, heard (creature_sound's `ProjectileSound`): its prj_base row, when it leaves (Fire's
/// ProjectileFire event), how long it flies, and whether it has left.
pub struct Shot {
    pub row: i32,
    pub launch_at: f32,
    /// The arrow's key among the shooter's (arrows.rs): its first launch time, which a wait for the scene moves on.
    pub key: u32,
    pub seconds: f32,
    pub launched: bool,
    /// The row's flight, and the distance the arrow must fly before its static test runs (`arrow_sweep_skip`).
    pub flight: Option<crate::Flight>,
    pub skip: f32,
    /// The arrow in flight once launched, the time of its last step, whether it has reached its aim, and where it was
    /// stopped by a wall or an object (the host draws it stuck there: `ProjectilePhase::Arrived`).
    pub arrow: Option<crate::Flying>,
    pub last: f32,
    pub arrived: bool,
    pub stuck: Option<crate::ArrowStop>,
    /// A miss's fixed destination (`paragon_core::miss_destination`, 0x007E76D0): the arrow flies straight at it, not at the
    /// target, and its impact comes where a wall stops it (DAOLib dev/COMBAT.md:177).
    pub miss: Option<[f32; 3]>,
    /// When the arrow is made and held at the shooter's Prop01 (the shot's ProjectileLoad, 0x007E6F70), and whether it is:
    /// drawn from then (arrows.rs).
    pub load_at: Option<f32>,
    pub held: bool,
    /// The target's hook it sticks to (+0x4A8), picked as its load ends (`projectile_manager::start_hook`, 0x00679B10); none
    /// before, or with no target.
    pub hook: Option<u32>,
}

impl Shot {
    /// The arrow's own key among the shooter's (arrows.rs): its launch time.
    pub fn key(&self) -> u32 {
        self.key
    }
}

/// The aim point of an arrow at a target: its CrustHook1 as the host last posed it (the hook the projectile sets as its aim,
/// 0x007E6F4A), else its feet plus the stand-in height. None where the target is gone.
pub fn arrow_aim_of(world: &World, target: u32) -> Option<[f32; 3]> {
    world.get(target).map(|o| {
        o.creature.crust_nodes.iter().find(|(id, _)| *id == 1).map_or(
            [o.position[0], o.position[1], o.position[2] + ARROW_AIM_HEIGHT],
            |(_, at)| *at,
        )
    })
}

/// Whether what lies `to` from a creature of this facing is past the aim's cone (`CSSubActionHandler::AimWait` 0x007A2410: the
/// direction is three-dimensional, the facing flat). The walker's facing, in radians: `atan2(-x, y)`.
pub fn past_aim_cone(facing: f32, to: [f32; 3]) -> bool {
    let facing = [-facing.sin(), facing.cos(), 0.0];
    // As glam's `normalize_or_zero` and `angle_between` do it (glam 0.33, as Bevy 0.20 uses), step by step, so the angle is
    // the same to the bit.
    let dot = |a: [f32; 3], b: [f32; 3]| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    let rcp = 1.0 / dot(to, to).sqrt();
    let unit = if rcp.is_finite() && rcp > 0.0 {
        [to[0] * rcp, to[1] * rcp, to[2] * rcp]
    } else {
        [0.0; 3]
    };
    let cosine = dot(facing, unit) / (dot(facing, facing) * dot(unit, unit)).sqrt();
    acos_approx(cosine).to_degrees() > AIM_CONE
}

/// One run of the aim's wait, sub-action 6 (`CSSubActionHandler::AimWait` 0x007A2410; DAOLib dev/ABILITIES.md, "The aim"):
/// the status it fails with, none while it goes on. A dead target -7; no line of sight or past the cone -1. A target
/// that has gone does not fail: the aim goes on at `point`, the sub-action's vector 0, none where the host keeps none
/// (an attack's: nothing is then tested, inferred).
/// The line of sight is `sees`, asked only of a target that exists.
/// Inferred: the sight of a point (0x0067C700) is unread, so a point has only the cone.
pub fn aim_wait_failure(
    world: &World,
    shooter: u32,
    target: u32,
    point: Option<[f32; 3]>,
    facing: f32,
    sees: impl FnOnce() -> bool,
) -> Option<i32> {
    let here = world.get(shooter)?.position;
    let there = match world.get(target) {
        Some(t) => {
            if world.creature_dead(target) {
                return Some(crate::TARGET_DESTROYED);
            }
            if !sees() {
                return Some(crate::FAILED);
            }
            t.position
        }
        None => point?,
    };
    past_aim_cone(facing, [there[0] - here[0], there[1] - here[1], there[2] - here[2]]).then_some(crate::FAILED)
}

/// The clips a ranged shot has to play, by their lengths in seconds (none: the creature has no such clip).
pub struct ShotClips {
    pub aim: Option<f32>,
    pub aim_loop: bool,
    pub fire: Option<f32>,
    pub withdraw: Option<f32>,
}

/// The shot's animation events, seconds into each clip: Aim's and Fire's ProjectileLoad (9) and Fire's ProjectileFire (10).
pub struct ShotEvents {
    pub aim_load: Option<f32>,
    pub fire_load: Option<f32>,
    pub fire_launch: Option<f32>,
}

/// A ranged shot's timeline (the attack's sub-action 2 then the steps `0x007A4DD0` queues, DAOLib src/dao/Animation.cpp).
#[derive(Debug)]
pub struct ShotPlan {
    pub aim_seconds: f32,
    pub aim_speed: f32,
    pub wait: f32,
    pub fire_at: f32,
    pub fire_seconds: f32,
    /// Seconds into Fire when the projectile leaves.
    pub launched: f32,
    pub load_at: Option<f32>,
    /// What follows the aim: when each begins, its row, whether it loops and its fade in.
    pub steps: Vec<(f32, i32, bool, Duration)>,
}

/// A ranged attacker's shot once in range and the scripts have answered: `Aim` (249) for the scripts' attack time where they
/// set one (SetAttackDuration, for a humanoid), else at its own length; the aim wait, SetAimLoopDuration's seconds
/// (`aim_loop`); then `Fire` (243) at its own length. A creature with no clip for a step spends no time on it.
/// Stand-in: the impact is made at Fire's ProjectileFire event (else half of it) rather than by an arrow in flight (the
/// weapon's ammunition is not read for its projectile). The arrow is made at the shot's ProjectileLoad event (9), Aim's
/// (played at its speed) or else Fire's, and held at Prop01 until ProjectileFire (0x007E6F70; DAOLib dev/COMBAT.md, "An
/// arrow's flight"). What follows the aim: its loop through the wait, Fire, and Fire's Withdraw, the loop and the Withdraw each
/// a clip's TransitionTo (the animation set's, at 3.0, `transition`), Fire the step's own play (`blend`).
pub fn plan_shot(
    now: f32,
    duration: Option<f32>,
    aim_loop: Option<f32>,
    clips: &ShotClips,
    events: &ShotEvents,
    blend: Duration,
    transition: Duration,
) -> ShotPlan {
    let duration = duration.filter(|d| *d > 0.0);
    let aim_seconds = match (duration, clips.aim) {
        (Some(d), _) => d,
        (None, Some(length)) => length,
        (None, None) => 0.0,
    };
    let aim_speed = match (duration, clips.aim) {
        (Some(d), Some(length)) => (length / d).max(0.1),
        _ => 1.0,
    };
    let wait = aim_loop.unwrap_or(0.0).max(0.0);
    let fire_at = now + aim_seconds + wait;
    // The Fire step is the clip and its Withdraw (StepLength); the shot ends with it. The projectile leaves at Fire's own
    // ProjectileFire event.
    let fire_clip = clips.fire.unwrap_or(0.0);
    let withdraw = if clips.fire.is_some() {
        clips.withdraw.unwrap_or(0.0)
    } else {
        0.0
    };
    let launched = events.fire_launch.unwrap_or(fire_clip * IMPACT_AT);
    // The arrow is made at the shot's ProjectileLoad event (9), Aim's (played at its speed) or else Fire's, and held
    // at Prop01 until ProjectileFire (0x007E6F70; DAOLib dev/COMBAT.md, "An arrow's flight").
    let load_at = match (events.aim_load, events.fire_load) {
        (Some(t), _) if clips.aim.is_some() => Some(now + t / aim_speed),
        (_, Some(t)) => Some(fire_at + t),
        _ => None,
    };
    // What follows the aim: its loop through the wait, Fire, and Fire's Withdraw, the loop and the Withdraw each a
    // clip's TransitionTo (the animation set's, at 3.0), Fire the step's own play.
    let mut steps = Vec::new();
    if wait > 0.0 && clips.aim.is_some() && clips.aim_loop {
        steps.push((now + aim_seconds, AIM_LOOP, true, transition));
    }
    if let Some(length) = clips.fire {
        steps.push((fire_at, FIRE, false, blend));
        if clips.withdraw.is_some() {
            steps.push((fire_at + length, WITHDRAW, false, transition));
        }
    }
    ShotPlan {
        aim_seconds,
        aim_speed,
        wait,
        fire_at,
        fire_seconds: fire_clip + withdraw,
        launched,
        load_at,
        steps,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_aim_cone_is_67_and_a_half_degrees_from_the_facing() {
        // Facing +y, as a walker's atan2(-x, y) of 0 is.
        let at = |degrees: f32| {
            let r = degrees.to_radians();
            [r.sin(), r.cos(), 0.0]
        };
        assert!(!past_aim_cone(0.0, at(0.0)));
        assert!(!past_aim_cone(0.0, at(67.0)));
        assert!(!past_aim_cone(0.0, at(-67.0)));
        assert!(past_aim_cone(0.0, at(68.0)));
        assert!(past_aim_cone(0.0, at(-68.0)));
        // Three-dimensional: straight ahead and far up is past it.
        assert!(past_aim_cone(0.0, [0.0, 1.0, 3.0]));
        // A facing of 90 degrees, atan2(-x, y) of (-1, 0).
        assert!(!past_aim_cone(std::f32::consts::FRAC_PI_2, [-1.0, 0.0, 0.0]));
        assert!(past_aim_cone(std::f32::consts::FRAC_PI_2, [1.0, 0.0, 0.0]));
    }

    #[test]
    fn the_wait_fails_on_a_dead_target_and_past_the_cone_and_a_gone_one_falls_to_the_point() {
        let mut world = World::default();
        let area = world.add(crate::ObjectType::Area, "a", "a", world.module(), [0.0; 3]);
        let shooter = world.add(crate::ObjectType::Creature, "s", "", area, [0.0; 3]);
        let target = world.add(crate::ObjectType::Creature, "t", "", area, [0.0, 5.0, 0.0]);
        // Dead is current health (property 7, kind 3) at or below 0: there is no flag.
        let health = (7, 3);
        world.get_mut(target).unwrap().properties.insert(health, 10.0);
        let failure = |w: &World, target, point, facing| aim_wait_failure(w, shooter, target, point, facing, || true);
        assert_eq!(failure(&world, target, None, 0.0), None);
        assert_eq!(failure(&world, target, None, std::f32::consts::PI), Some(crate::FAILED));
        // No such object: the point, or with none nothing to test.
        let gone = crate::OBJECT_INVALID;
        assert_eq!(failure(&world, gone, None, std::f32::consts::PI), None);
        assert_eq!(failure(&world, gone, Some([0.0, 1.0, 0.0]), 0.0), None);
        assert_eq!(failure(&world, gone, Some([0.0, -1.0, 0.0]), 0.0), Some(crate::FAILED));
        world.get_mut(target).unwrap().properties.insert(health, 0.0);
        assert_eq!(failure(&world, target, None, 0.0), Some(crate::TARGET_DESTROYED));
    }

    #[test]
    fn a_left_impact_belongs_to_the_off_hand() {
        let of = |e: &[(u32, f64, &str)]| SwingEvents::of(e.iter().copied());
        let v1 = of(&[(19, 0.83, " "), (1, 0.97, "|Left")]);
        assert_eq!(v1.impacts, [(0.97, 1)]);
        let v3 = of(&[(1, 0.53, "|Left"), (19, 1.07, ""), (1, 1.17, "")]);
        assert_eq!(v3.impacts, [(0.53, 1), (1.17, 0)]);
        let v6 = of(&[(7, 0.87, ""), (19, 0.9, "|Left")]);
        assert!(v6.impacts.is_empty());
    }

    #[test]
    fn impacts_come_in_time_order_and_react_is_the_first_event_2() {
        let e = SwingEvents::of([(1, 1.2, ""), (2, 0.8, ""), (2, 0.87, ""), (1, 0.5, "|Left")]);
        assert_eq!(e.impacts, [(0.5, 1), (1.2, 0)]);
        assert_eq!(e.react, Some(0.8));
    }

    /// A creature with only a main-hand record strikes at a plain impact and not at a "|Left" one.
    #[test]
    fn a_hand_with_no_record_strikes_nothing() {
        let swing = crate::Swing {
            hands: [
                crate::Hand {
                    result: 1,
                    target: 2,
                    effect: 106,
                },
                crate::Hand::default(),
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
            swing: crate::Swing::default(),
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

    /// A swing's blows fall at their clip events, scaled by the speed the clip plays at, each for its hand and in the clip's
    /// order; a clip whose events cannot be read lands one blow at a fraction of the swing, never none (the blow comes from
    /// the animation's event, `CCCreature::OnAnimationEvent` 0x006C0BF0; DAOLib dev/COMBAT.md, "The impact comes from the
    /// animation").
    #[test]
    fn a_swings_blows_fall_at_their_events_time() {
        let now = 10.0;
        let events = SwingEvents::of([(1, 0.5, "|Left"), (1, 1.0, "")]);
        let blows = swing_impacts(Some(&events), now, 2.0, 1.5);
        let at: Vec<(f32, Option<usize>)> = blows.iter().map(|b| (b.at, b.hand)).collect();
        assert_eq!(at, [(now + 0.25, Some(1)), (now + 0.5, Some(0))]);
        assert!(blows.iter().all(|b| !b.done));
        for unread in [None, Some(&SwingEvents::default())] {
            let blows = swing_impacts(unread, now, 1.0, 1.5);
            assert_eq!(blows.len(), 1);
            assert_eq!(blows[0].at, now + 1.5 * IMPACT_AT);
        }
    }

    /// A shot's arrow is made at its load event (Aim's, scaled by the aim's speed, else Fire's) before the string is let go, the
    /// projectile leaves inside Fire's clip, and the shot ends only after Fire and its Withdraw (`0x007A4DD0`'s steps; the arrow
    /// held at Prop01 until ProjectileFire, 0x007E6F70; DAOLib dev/COMBAT.md, "An arrow's flight").
    #[test]
    fn a_shots_arrow_is_made_at_its_load_event_and_leaves_inside_fire() {
        let now = 5.0;
        let clips = ShotClips {
            aim: Some(1.0),
            aim_loop: true,
            fire: Some(0.8),
            withdraw: Some(0.4),
        };
        let blend = Duration::from_millis(100);
        let transition = Duration::from_millis(300);
        let events = ShotEvents {
            aim_load: Some(0.3),
            fire_load: Some(0.1),
            fire_launch: Some(0.5),
        };
        // The scripts' attack time of 2 s stretches the 1 s aim: it plays at half speed, so its event comes at twice its time.
        let plan = plan_shot(now, Some(2.0), Some(0.5), &clips, &events, blend, transition);
        let load = plan.load_at.expect("an arrow is made");
        assert!((load - (now + 0.3 / plan.aim_speed)).abs() < 1e-5);
        assert!(load <= plan.fire_at, "the arrow is made before the string is let go");
        assert!(
            plan.launched <= clips.fire.unwrap(),
            "the projectile leaves inside Fire's clip"
        );
        assert!(
            (plan.fire_seconds - 1.2).abs() < 1e-5,
            "the shot lasts through Fire and its Withdraw"
        );
        let times: Vec<f32> = plan.steps.iter().map(|s| s.0).collect();
        assert!(times.windows(2).all(|w| w[0] <= w[1]), "the steps follow in order");
        assert_eq!(plan.steps.last().map(|s| s.1), Some(WITHDRAW));
        // With no load event on the aim, Fire's makes it, in Fire's own time.
        let events = ShotEvents {
            aim_load: None,
            ..events
        };
        let plan = plan_shot(now, None, None, &clips, &events, blend, transition);
        assert_eq!(plan.load_at, Some(plan.fire_at + 0.1));
        // A creature with no Fire clip fires nothing and has no Withdraw to play.
        let none = ShotClips { fire: None, ..clips };
        let plan = plan_shot(now, None, None, &none, &events, blend, transition);
        assert!(plan.steps.iter().all(|s| s.1 != FIRE && s.1 != WITHDRAW));
        assert_eq!(plan.fire_seconds, 0.0);
    }
}
