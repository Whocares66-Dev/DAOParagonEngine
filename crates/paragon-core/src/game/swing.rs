//! A swing's and a shot's timed state as plain data (the attack command, DAOLib dev/COMBAT.md, "The attack command"):
//! the blows of a swing at the clip's events, the steps of a ranged shot, the arrow's flight state, the aim's cone and
//! the rules that plan them from clip lengths and events. The command's carrier ([`carry_out`]) runs them over its
//! host, the app, which reads the creature's clips, plays them and draws the arrows.

use crate::game::carry_out::{ApproachMelee, ApproachRanged, Entry, SubAction};
use crate::game::commands::animation::Blend;
use crate::math::Vec3;
use crate::world::World;
use crate::world::game::Data;

pub mod carry_out;

/// anim_base's `Aim` and `Fire`, the steps 37 of a ranged shot (`0x007A4DD0`, DAOLib src/dao/Animation.cpp).
pub(crate) const AIM: i32 = 249;
pub const FIRE: i32 = 243;
/// anim_base's `Withdraw`, Fire's `TransitionTo` (Fire 243 -> 248 -> 1, the pause, which loops): the Fire step runs on
/// into it (`AnimationStepLength`, 0x006957A0: the clip plus what it runs on into, up to the first loop; DAOLib
/// dev/ANIMATION.md and src/dao/Animation.cpp). Bow: Fire 0.433 s + Withdraw 0.333 s = the 766 ms seen in play.
pub(crate) const WITHDRAW: i32 = 248;
/// anim_base's `Aim Loop`, Aim's TransitionTo (a loop): what a shot holds through SetAimLoopDuration's wait. Seen in
/// play (Eluvian's animation.played, a bandit archer at 8 m): Aim 249 at 1.044 for 1.50 s, Aim Loop 242 for 0.30 s,
/// Fire 243 for 0.43 s, Withdraw 248 for 0.33 s, Pause; the arrow's attack_impact about 0.1 s after Fire begins.
pub(crate) const AIM_LOOP: i32 = 242;

/// Fire is a new PlayAnimation sub-action. The other two are transitions from the
/// previous clip. Attacks and aimed abilities share this sequence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShotStep {
    AimLoop,
    Fire,
    Withdraw,
}

impl ShotStep {
    pub(crate) fn play(
        self,
        game: &mut crate::game::Game<'_>,
        host: &dyn crate::game::carrier::CarrierHost,
        object: u32,
    ) {
        let (row, blend) = match self {
            Self::AimLoop => (AIM_LOOP, Blend::TRANSITION),
            Self::Fire => (FIRE, Blend::DEFAULT),
            Self::Withdraw => (WITHDRAW, Blend::TRANSITION),
        };
        if host.clip(row).is_some() {
            crate::animation::play::played(
                game.world,
                game.tables,
                object,
                row,
                1.0,
                blend.code(),
                self == Self::Fire,
            );
        }
    }
}

/// `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`.
pub(crate) const NO_SPACE: i32 = -5;

/// The launch height where the shooter has no Prop01 node posed (`Posed::prop01` is the arrow's launch, 0x007E80E0):
/// its height measured from vanilla's sweep watch (DAOLib #229, hurlock archers: the first rays at z 0.92 to 0.95).
pub(crate) const ARROW_LAUNCH_HEIGHT: f32 = 0.95;

/// The aim's widest angle between the shooter's facing and its target, in degrees (0x00B2117C).
const AIM_CONE: f32 = 67.5;

/// anim_combat's Attack v1 and Miss v1: the swings an attack plays, for a hit and a miss.
pub(crate) const ATTACK_SWING: i32 = 107;

/// What `CombatAnimTable::PickNonRepeating` (0x00A3AFE0) answers for a key with no rows, no list or an empty one: the
/// exe's own 0 (`XOR EAX, EAX` at 0x00A3B0C6), not a value read from the table. The swing takes it as a row of the
/// table, as it does every answer (0x007A8A47).
pub(crate) const NO_LIST_ANSWER: i32 = 0;

/// The table `CombatAnimTable::Load` is given for the swings (`CSSubActionHandler::Initialize`: `push 0x68`).
pub(crate) use crate::tables::nosynccombatanims::ID as SWING_TABLE;

/// What every step of an attack reads of its command, as `Commands::AttackStart` (0x00742FD0) set it on each
/// sub-action's data: the target (object 0 of each), the approach chosen once (0x00743057: the ranged one's range,
/// sub-action 15's float 0, none for the melee one, sub-action 4; `AttackPrepare` 0x007A6150 reads the same choice from
/// sub-action 50's int 1, so a weapon changed while the command runs changes neither) and the approach's spaces, taken
/// with it (the ranged one's float 1, both personal spaces: `CCObject::PersonalSpaces` 0x00695320 at 0x007430B7; the
/// melee one's float 3, the attacker's own: `PersonalSpace`, slot 0x9C, at 0x007431AB), which the ring's spot is asked
/// at.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttackOrder {
    pub target: u32,
    pub ranged: Option<f32>,
    pub spaces: f32,
}

/// `Commands::AttackStart` (0x00742FD0) plans the approach and preparation together.
/// A non-creature attacker or missing target adds neither (0x00743006, 0x0074302C).
/// Both approaches draw weapons (int 2 = 1) and take the command timeout (float 5).
/// A ranged approach additionally requires sight (flag 7 at 0x00743110).
pub(crate) fn attack_start(
    world: &mut World,
    tables: &dyn Data,
    attacker: u32,
    command: &crate::game::commands::CommandData,
) -> Vec<Entry> {
    use crate::game::combat::attack::reach;
    const DRAW: i32 = 1;

    let target = command.object(0);
    if world.get(target).is_none() {
        return Vec::new();
    }
    let Some(creature) = world.creature_mut(attacker) else {
        return Vec::new();
    };
    // A saved attack resumes its steps without running this start or rewriting the target.
    creature.combat.set_attack_target(Some(target));
    let timeout = crate::game::approach::approach_timeout(command);
    let ranged = crate::game::items::equipment::ranged_attack_range(world, tables, attacker);
    let (approach, spaces) = match ranged {
        Some(range) => {
            let spaces = reach::ranged_spaces(world, tables, attacker, target);
            let mut walk = ApproachRanged {
                mode: DRAW,
                timeout,
                sight: true,
                ..ApproachRanged::new(target, (range, spaces), false)
            };
            walk.walk.no_run = true;
            (SubAction::ApproachRanged(walk), spaces)
        }
        None => (
            SubAction::ApproachMelee(ApproachMelee::new(target, timeout, DRAW)),
            reach::per_space(world, tables, attacker),
        ),
    };
    let order = AttackOrder { target, ranged, spaces };
    vec![
        Entry::giving_way(approach),
        Entry::giving_way(SubAction::AttackPrepare(order)),
    ]
}

/// The swing played: the scripts' results, when it ends, and a shot's steps and arrow.
#[derive(Clone, Debug)]
pub struct SwingState {
    pub swing: crate::game::combat::attack::attack_record::Swing,
    /// The melee swing, sub-action 1 (`CSSubActionHandler::Swing` 0x007A87C0), whose every run tests its attacker first
    /// (`crate::game::combat::attack::swing::swing_run_failure`); not the side turn attack's clip (sub-action 37) nor a
    /// shot's steps.
    pub is_swing: bool,
    /// A melee swing (the evade's gate: not a shot).
    pub melee: bool,
    pub until: f32,
    /// The clips that follow the first, in order: the start time and step of each shot.
    pub steps: Vec<(f32, ShotStep)>,
    /// A shot's aim wait, sub-action 6, from when until when; none for a swing.
    pub aim_wait: Option<(f32, f32)>,
    /// A shot's arrow until it is loosed: none for a swing, a weapon whose ammunition makes no projectile, or once
    /// loosed.
    pub shot: Option<Shot>,
    /// The creature's seconds out of the scene ([`crate::world::objects::scene::away`]) the events have been put back
    /// for.
    pub away: f64,
}

impl SwingState {
    /// Puts a shot's clips' events back by the seconds the creature has been out of the scene since last asked: its
    /// animation was not running, so its steps and its arrow's load and launch fall that much later. The command's end,
    /// its sub-action's wait, is not the animation's. A melee swing's blows need none of this: they are its clip's
    /// events.
    pub fn wait_for_scene(&mut self, away: f64) {
        let lost = (away - self.away) as f32;
        self.away = away;
        if lost <= 0.0 {
            return;
        }
        for step in &mut self.steps {
            step.0 += lost;
        }
        if let Some(shot) = self.shot.as_mut() {
            for at in [&mut shot.load_at, &mut shot.launch_at].into_iter().flatten() {
                *at += lost;
            }
        }
    }
}

/// A shot's arrow as its clips make and loose it: its prj_base row, when its "Projectile Load" and "Projectile Fire"
/// events come, and the projectile once its load made it.
#[derive(Clone, Debug)]
pub struct Shot {
    pub row: i32,
    pub load_at: Option<f32>,
    pub launch_at: Option<f32>,
    /// The arrow made at the load
    /// ([`load_projectile`](crate::game::effects::projectiles::load_projectile)), its own object from
    /// then on.
    pub projectile: Option<u32>,
}

/// Where a creature holds its arrow when its `Prop01` is not posed (the arrow's place until its hold node is drawn, and
/// its launch's): [`ARROW_LAUNCH_HEIGHT`] above where it stands.
pub(crate) fn launch_place(o: &crate::world::state::object::place::Place) -> Vec3 {
    o.position + Vec3::Z * ARROW_LAUNCH_HEIGHT
}

/// Whether what lies `to` from a creature is past the aim's cone (`CSSubActionHandler::AimWait` 0x007A2410): the way to
/// it made unit by `Vector3::Normalized` (0x00451A30, so no way is (1, 0, 0)), its angle with the creature's
/// orientation vector (+0x130, as it stands: three components, not a facing angle) by
/// `Vector3::AngleBetweenUnitDegrees` (0x004D4BF0), past it over [`AIM_CONE`] (`67.5 < angle`).
pub(crate) fn past_aim_cone(orientation: Vec3, to: Vec3) -> bool {
    orientation.angle_between_unit_degrees(to.normalized()) > AIM_CONE
}

/// Shared sight and facing checks for attacks, abilities and a saved aim wait.
pub(crate) fn check_aim(
    game: &mut crate::game::Game<'_>,
    host: &dyn crate::game::carrier::CarrierHost,
    object: u32,
    target: u32,
    point: Option<Vec3>,
) -> Option<i32> {
    let ray = crate::game::combat::attack::line_of_sight::attack_sight_ray(game, object, target);
    aim_wait_failure(
        game.world,
        object,
        target,
        point,
        host.orientation(),
        || host.shot_sight(ray, target),
        |r| host.point_sight(r),
    )
}

/// One run of the aim's wait, sub-action 6 (`CSSubActionHandler::AimWait` 0x007A2410; DAOLib dev/ABILITIES.md, "The
/// aim"): the status it fails with, none while it goes on. A dead target -7; no line of sight or past the cone -1. A
/// target that has gone does not fail: the aim goes on at `point`, the sub-action's vector 0 (`CDataArrays::GetVector`
/// answers the zero vector where there is none, and `QueueAimFireIfSeen` 0x007A4DD0 stores the zero vector it is given
/// by `ShotPending` 0x007A6490, a shooter's attack), so with none the point is the origin and is tested like any other.
/// The line of sight is `sees`, asked only of a target that exists; of a point (`Combat::LineOfSightToPoint`
/// 0x0067C700, called at 0x007A252D with ignore id -1) it is `sees_point` over
/// [`point_sight_ray`](crate::game::combat::attack::line_of_sight::point_sight_ray), and a shooter in no area fails it
/// (0x0067C713), before the cone (0x007A2537), which is measured from `orientation`, the shooter's orientation vector
/// (+0x130).
pub(crate) fn aim_wait_failure(
    world: &World,
    shooter: u32,
    target: u32,
    point: Option<Vec3>,
    orientation: Vec3,
    sees: impl FnOnce() -> bool,
    sees_point: impl FnOnce(crate::game::combat::attack::line_of_sight::SightRay) -> bool,
) -> Option<i32> {
    let here = world.place(shooter)?.position;
    let there = if let Some(t) = world.place(target) {
        if world.creature_dead(target) {
            return Some(crate::game::combat::attack::TARGET_DESTROYED);
        }
        if !sees() {
            return Some(crate::game::combat::attack::FAILED);
        }
        t.position
    } else {
        let point = point.unwrap_or(Vec3::ZERO);
        match crate::game::combat::attack::line_of_sight::point_sight_ray(world, shooter, point) {
            Some(ray) if sees_point(ray) => point,
            _ => return Some(crate::game::combat::attack::FAILED),
        }
    };
    past_aim_cone(orientation, there - here).then_some(crate::game::combat::attack::FAILED)
}

/// The clips a ranged shot has to play, by their lengths in seconds (none: the creature has no such clip).
pub struct ShotClips {
    pub aim: Option<f32>,
    pub aim_loop: bool,
    pub fire: Option<f32>,
    pub withdraw: Option<f32>,
}

/// The shot's animation events, seconds into each clip: Aim's and Fire's ProjectileLoad (9) and Fire's ProjectileFire
/// (10).
pub struct ShotEvents {
    pub aim_load: Option<f32>,
    pub fire_load: Option<f32>,
    pub fire_launch: Option<f32>,
}

/// An attack and a bow talent both queue Aim, wait and Fire (0x007A4DD0).
/// Times are on the creature clock, except for the duration of Aim.
#[derive(Debug)]
pub(crate) struct ShotPlan {
    pub aim_seconds: f32,
    pub aim_speed: f32,
    pub wait: (f32, f32),
    pub loop_at: Option<f32>,
    pub fire_at: Option<f32>,
    pub withdraw_at: Option<f32>,
    pub load_at: Option<f32>,
    pub launch_at: Option<f32>,
    pub until: f32,
}

impl ShotPlan {
    /// The attack carrier's plays following Aim.
    fn steps(&self) -> Vec<(f32, ShotStep)> {
        [
            (self.loop_at, ShotStep::AimLoop),
            (self.fire_at, ShotStep::Fire),
            (self.withdraw_at, ShotStep::Withdraw),
        ]
        .into_iter()
        .filter_map(|(at, step)| Some((at?, step)))
        .collect()
    }
}

/// After the sight gate in CSSubActionHandler::QueueAimFireIfSeen (0x007A4DD0),
/// shared by ShotPending (0x007A6490) and UseAbilityPending (0x007A83F0).
pub(crate) fn begin_aim(
    game: &mut crate::game::Game<'_>,
    host: &dyn crate::game::carrier::CarrierHost,
    object: u32,
) -> ShotPlan {
    let (duration, wait) = game
        .world
        .creature(object)
        .map_or((0, 0), |o| (o.combat.attack_duration_ms(), o.combat.aim_loop_ms()));
    let [_, aim_load, _] = host.cast_events(AIM);
    let [_, fire_load, fire_launch] = host.cast_events(FIRE);
    let plan = plan_shot(
        host.now(),
        duration,
        wait,
        &ShotClips {
            aim: host.clip(AIM),
            aim_loop: host.clip(AIM_LOOP).is_some(),
            fire: host.clip(FIRE),
            withdraw: host.clip(WITHDRAW),
        },
        &ShotEvents {
            aim_load,
            fire_load,
            fire_launch,
        },
    );
    let blend = Blend::DEFAULT.code();
    crate::animation::play::played(game.world, game.tables, object, AIM, plan.aim_speed, blend, true);
    plan
}

/// The Aim step's seconds and speed, for the Aim clip's length (`CCCreature::AnimationLength` 0x00694E50, 0 for a
/// creature with none) and the scripts' attack time in whole milliseconds (`SetAttackDuration`, the combat data's
/// +0x64; not above 0: not set), the same for a shot and an aimed ability (`CSSubActionHandler::QueueAimFireIfSeen`
/// 0x007A4DD0, from both `ShotPending` 0x007A6490 and `UseAbilityPending` 0x007A83F0). The step's float 3 is the clip's
/// length over the attack time (`FIDIV` at 0x007A4E95), set only for a time above 0 (`JLE` at 0x007A4E7C), with no
/// lower bound. `PlayAnimation` (0x007A4390) applies float 3 only above 0 (`FCOMP` with 0 at 0x007A4485, `JNZ` at
/// 0x007A4490): the step's length over it (`FIDIV` at 0x007A44A3), the attack time. Else the step is the clip's own
/// length at speed 1, so a creature with no Aim clip spends no time on it, whatever time the scripts set.
pub(crate) fn aim_step(aim_length: f32, attack_duration_ms: i32) -> (f32, f32) {
    let d = crate::ai::movement::ms_seconds(attack_duration_ms);
    match (attack_duration_ms > 0).then(|| aim_length / d) {
        Some(s) if s > 0.0 => (d, s),
        _ => (aim_length, 1.0),
    }
}

/// A ranged attacker's shot once in range and the scripts have answered: `Aim` (249) for the scripts' attack time where
/// they set one (SetAttackDuration, for a humanoid) and the creature has the clip, else at its own length; the aim
/// wait, SetAimLoopDuration's whole milliseconds (`aim_loop_ms`, none at 0 or less: the wait's `RemainingMs` below 1
/// ends it, `AimWait` 0x007A2410); then `Fire` (243) at its own length. A creature with no clip for a step spends no
/// time on it, the Aim too whatever the attack time. The arrow is made at the shot's ProjectileLoad event (9), Aim's
/// (played at its speed) or else Fire's, held at Prop01 until Fire's ProjectileFire event (10, 0x00694EE0), and lands its blow when it arrives (0x007E6F70, 0x007E90B0; DAOLib dev/COMBAT.md, "An arrow's
/// flight"). What follows the aim: its loop through the wait, Fire, and Fire's Withdraw, the loop and the Withdraw each
/// a clip's TransitionTo (the animation set's, at 3.0: [`Blend::TRANSITION`]), Fire the step's own play
/// ([`Blend::DEFAULT`]).
pub(crate) fn plan_shot(
    now: f32,
    attack_duration_ms: i32,
    aim_loop_ms: i32,
    clips: &ShotClips,
    events: &ShotEvents,
) -> ShotPlan {
    // The Aim clip's length, 0 for a creature with none (`CCCreature::AnimationLength` and `AnimationStepLength` of
    // a row with no clip: `AnimBase::GetNodeLengthById` 0x00A5F7A0).
    let (aim_seconds, aim_speed) = aim_step(clips.aim.unwrap_or(0.0), attack_duration_ms);
    let wait = crate::ai::movement::ms_seconds(aim_loop_ms.max(0));
    let fire_at = now + aim_seconds + wait;
    let fire = clips.fire.map(|_| fire_at);
    let withdraw = clips.withdraw.filter(|_| fire.is_some());
    let load_at = clips
        .aim
        .and(events.aim_load)
        .map(|t| now + t / aim_speed)
        .or_else(|| fire.zip(events.fire_load).map(|(at, t)| at + t));
    // OnAnimationEvent (0x00694EE0) dispatches launch only at event 10.
    // A load alone leaves an arrow held until EndShared clears it.
    let launch_at = fire.zip(events.fire_launch).map(|(at, t)| at + t);
    ShotPlan {
        aim_seconds,
        aim_speed,
        wait: (now + aim_seconds, fire_at),
        loop_at: (wait > 0.0 && clips.aim.is_some() && clips.aim_loop).then_some(now + aim_seconds),
        fire_at: fire,
        withdraw_at: withdraw.and(clips.fire).map(|length| fire_at + length),
        load_at,
        launch_at,
        until: fire_at + (clips.fire.unwrap_or(0.0) + withdraw.unwrap_or(0.0)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_aim_cone_is_67_and_a_half_degrees_from_the_facing() {
        // Facing +y.
        // Clockwise from +y, where `Vector3::FromAngle` (0x004EAE30) turns the other way.
        let at = |degrees: f32| Vec3::from_angle(-degrees);
        assert!(!past_aim_cone(Vec3::Y, at(0.0)));
        assert!(!past_aim_cone(Vec3::Y, at(67.0)));
        assert!(!past_aim_cone(Vec3::Y, at(-67.0)));
        assert!(past_aim_cone(Vec3::Y, at(68.0)));
        assert!(past_aim_cone(Vec3::Y, at(-68.0)));
        // Three-dimensional: straight ahead and far up is past it.
        assert!(past_aim_cone(Vec3::Y, Vec3::new(0.0, 1.0, 3.0)));
        // No way at all is (1, 0, 0) by Normalized: a quarter turn from +y, past the cone; from +x, inside it.
        assert!(past_aim_cone(Vec3::Y, Vec3::ZERO));
        assert!(!past_aim_cone(Vec3::X, Vec3::ZERO));
        // Facing -x.
        assert!(!past_aim_cone(-Vec3::X, Vec3::new(-1.0, 0.0, 0.0)));
        assert!(past_aim_cone(-Vec3::X, Vec3::new(1.0, 0.0, 0.0)));
    }

    /// A shooter at `at` and a living target at `target_at`, in one area.
    fn aim_pair(at: Vec3, target_at: Vec3) -> (World, u32, u32) {
        let (mut w, area) = crate::test_support::world();
        let shooter = crate::test_support::creature(&mut w, area, 0, at);
        let target = crate::test_support::creature(&mut w, area, 1, target_at);
        crate::test_support::set_health(&mut w, target, 10.0);
        (w, shooter, target)
    }

    /// A dead target (health at or below 0, `ForScript_IsDead` 0x00695300 at 0x007A24AD) fails with -7 (0x007A24B6)
    /// before any line of sight is asked, whatever the facing; no point is aimed at in its place.
    #[test]
    fn aim_wait_0x007a2410_fails_a_dead_target_before_its_sight() {
        let (mut w, shooter, target) = aim_pair(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0));
        crate::test_support::set_health(&mut w, target, 0.0);
        for facing in [Vec3::Y, -Vec3::Y] {
            let got = aim_wait_failure(
                &w,
                shooter,
                target,
                Some(Vec3::new(0.0, 1.0, 0.0)),
                facing,
                || panic!("no sight of a dead target"),
                |_| panic!("no point's sight"),
            );
            assert_eq!(got, Some(crate::game::combat::attack::TARGET_DESTROYED));
        }
        crate::test_support::set_health(&mut w, target, -3.0);
        let got = aim_wait_failure(&w, shooter, target, None, Vec3::Y, || true, |_| true);
        assert_eq!(got, Some(crate::game::combat::attack::TARGET_DESTROYED));
    }

    /// A living target not seen (`Combat::LineOfSight` 0x0067C750, at 0x007A24CD) fails with -1 (0x007A24D9) even
    /// straight ahead; the point's sight is not asked of a target that exists.
    #[test]
    fn aim_wait_0x007a2410_fails_an_unseen_living_target_whatever_the_facing() {
        let (w, shooter, target) = aim_pair(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0));
        for facing in [Vec3::Y, -Vec3::Y, Vec3::X] {
            let got = aim_wait_failure(
                &w,
                shooter,
                target,
                Some(Vec3::new(0.0, 1.0, 0.0)),
                facing,
                || false,
                |_| panic!("no point's sight"),
            );
            assert_eq!(got, Some(crate::game::combat::attack::FAILED));
        }
    }

    /// A seen living target goes on (0, 0x007A25AA) within the cone of the orientation vector, the way to it the
    /// target's position less the shooter's (SUBPS at 0x007A24F3), not the target's position alone.
    #[test]
    fn aim_wait_0x007a2410_measures_the_way_from_the_shooter_to_a_seen_target() {
        let (w, shooter, target) = aim_pair(Vec3::new(10.0, 0.0, 0.0), Vec3::new(10.0, 5.0, 0.0));
        let run = |facing: Vec3| aim_wait_failure(&w, shooter, target, None, facing, || true, |_| panic!("no point"));
        assert_eq!(run(Vec3::Y), None);
        // From +x the target's own position is 27 degrees off, but the way to it is 90.
        assert_eq!(run(Vec3::X), Some(crate::game::combat::attack::FAILED));
        // The orientation vector as it stands, three components: straight up is a quarter turn off.
        assert_eq!(run(Vec3::Z), Some(crate::game::combat::attack::FAILED));
        assert_eq!(run(-Vec3::Y), Some(crate::game::combat::attack::FAILED));
    }

    /// The cone fails only past `AIM_CONE` (`FCOMP` with 0x00B2117C, `TEST AH, 0x41` / JZ at 0x007A25A2): an angle of
    /// exactly 67.5 goes on, one a step over fails with -1.
    #[test]
    fn aim_wait_0x007a2410_goes_on_at_exactly_the_cone() {
        let (w, shooter, target) = aim_pair(Vec3::ZERO, Vec3::new(0.0, 5.0, 0.0));
        let angle = |o: Vec3| o.angle_between_unit_degrees(Vec3::Y.normalized());
        // Facings on the ground whose y, the dot with the way +y, steps down from cos 67 degrees a float at a time:
        // each step turns the angle by less than a float's step at 67.5, so one lands on it exactly.
        let start = 67.0_f32.to_radians().cos().to_bits();
        let facings = || {
            (0..600_000u32).map(|i| {
                let y = f32::from_bits(start - i);
                Vec3::new((1.0 - y * y).sqrt(), y, 0.0)
            })
        };
        let at = facings()
            .find(|&o| angle(o) == 67.5)
            .expect("a facing exactly on the cone");
        let over = facings().find(|&o| angle(o) > 67.5).expect("a facing past the cone");
        let run = |facing| aim_wait_failure(&w, shooter, target, None, facing, || true, |_| true);
        assert_eq!(run(at), None);
        assert_eq!(run(over), Some(crate::game::combat::attack::FAILED));
        let gone = crate::scripting::value::OBJECT_INVALID;
        let point = Some(Vec3::new(0.0, 5.0, 0.0));
        assert_eq!(aim_wait_failure(&w, shooter, gone, point, at, || true, |_| true), None);
        assert_eq!(
            aim_wait_failure(&w, shooter, gone, point, over, || true, |_| true),
            Some(crate::game::combat::attack::FAILED)
        );
    }

    /// With no target object (JZ at 0x007A24A9) the aim is at the kept point: unseen (`LineOfSightToPoint` 0x0067C700
    /// at 0x007A252D) it fails with -1 (0x007A2537) even straight ahead; seen, the cone is measured to the point from
    /// the shooter. The target's sight is never asked.
    #[test]
    fn aim_wait_0x007a2410_aims_at_the_point_where_no_target_is() {
        let (w, shooter, _) = aim_pair(Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO);
        let gone = crate::scripting::value::OBJECT_INVALID;
        let point = Some(Vec3::new(10.0, 5.0, 0.0));
        let run = |facing: Vec3, sees: bool| {
            aim_wait_failure(
                &w,
                shooter,
                gone,
                point,
                facing,
                || panic!("no target's sight"),
                |_| sees,
            )
        };
        assert_eq!(run(Vec3::Y, false), Some(crate::game::combat::attack::FAILED));
        assert_eq!(run(Vec3::Y, true), None);
        assert_eq!(run(Vec3::X, true), Some(crate::game::combat::attack::FAILED));
        assert_eq!(run(-Vec3::Y, true), Some(crate::game::combat::attack::FAILED));
        // No point is the origin (`GetVector`'s zero vector).
        for facing in [Vec3::Y, -Vec3::Y] {
            let failure = |point| aim_wait_failure(&w, shooter, gone, point, facing, || true, |_| true);
            assert_eq!(failure(None), Some(-1));
            assert_eq!(failure(Some(Vec3::ZERO)), Some(-1));
        }
    }

    /// A target on the shooter's very spot has no way to it: `Vector3::Normalized` (0x00451A30) makes it (1, 0, 0), so
    /// the aim goes on facing +x and fails a quarter turn from it.
    #[test]
    fn aim_wait_0x007a2410_takes_no_way_as_plus_x() {
        let (w, shooter, target) = aim_pair(Vec3::new(3.0, 4.0, 0.0), Vec3::new(3.0, 4.0, 0.0));
        let run = |facing| aim_wait_failure(&w, shooter, target, None, facing, || true, |_| true);
        assert_eq!(run(Vec3::X), None);
        assert_eq!(run(Vec3::Y), Some(crate::game::combat::attack::FAILED));
        assert_eq!(run(-Vec3::X), Some(crate::game::combat::attack::FAILED));
    }

    /// A shot's clips do not run while its creature is out of the scene, so its clips' events (its steps, its arrow's
    /// load and launch) come later by the time spent out, while the command's own end does not move
    /// (`CCObject::DispatchAnimationEvents` 0x0069A600 raises only what the scene's animations gave; DAOLib
    /// dev/COMBAT.md, "The impact comes from the animation").
    #[test]
    fn a_shots_clip_events_wait_for_the_creatures_return_and_its_end_does_not() {
        let mut s = SwingState {
            swing: crate::game::combat::attack::attack_record::Swing::default(),
            is_swing: false,
            melee: false,
            until: 2.0,
            steps: vec![(1.5, ShotStep::Fire)],
            aim_wait: None,
            shot: Some(Shot {
                row: 1,
                load_at: Some(0.5),
                launch_at: Some(1.0),
                projectile: None,
            }),
            away: 3.0,
        };
        s.wait_for_scene(4.5);
        let shot = s.shot.as_ref().unwrap();
        assert_eq!(
            (shot.load_at, shot.launch_at, s.steps[0].0),
            (Some(2.0), Some(2.5), 3.0)
        );
        assert_eq!(s.until, 2.0);
        // Asked again with no more time out, nothing moves.
        s.wait_for_scene(4.5);
        assert_eq!(s.shot.as_ref().unwrap().launch_at, Some(2.5));
    }

    /// `QueueAimFireIfSeen` (0x007A4DD0): float 3 is the Aim's length over the attack time (`FIDIV` at 0x007A4E95) with
    /// no lower bound, set only for a time above 0 (`JLE` at 0x007A4E7C); the step then lasts the attack time. A
    /// creature with no Aim clip has an `AnimationLength` of 0 (0x00694E5F), so float 3 is 0, which `PlayAnimation`
    /// does not apply (0x007A4485): the Aim takes no time, whatever the attack time.
    #[test]
    fn the_aim_step_is_the_attack_time_at_the_clips_length_over_it() {
        // (case, the Aim clip's length, the attack time in ms, the step's seconds and speed)
        for (case, aim, ms, step) in [
            ("a time twice the clip", 1.0, 2000, (2.0, 0.5)),
            ("half the clip", 1.0, 500, (0.5, 2.0)),
            ("no floor on the speed", 1.0, 20000, (20.0, 0.05)),
            ("no time set", 1.0, 0, (1.0, 1.0)),
            ("a negative time", 1.0, -1000, (1.0, 1.0)),
            ("no clip, no time", 0.0, 0, (0.0, 1.0)),
            ("no clip, a time", 0.0, 1500, (0.0, 1.0)),
        ] {
            assert_eq!(aim_step(aim, ms), step, "{case}");
        }
        // The shot's plan takes the speed from it: a time more than ten times the clip is a speed under 0.1.
        let plan = plan_shot(
            0.0,
            20000,
            0,
            &ShotClips {
                aim: Some(1.0),
                aim_loop: true,
                fire: Some(0.8),
                withdraw: Some(0.4),
            },
            &ShotEvents {
                aim_load: None,
                fire_load: None,
                fire_launch: None,
            },
        );
        assert!((plan.aim_speed - 0.05).abs() < 1e-6, "{}", plan.aim_speed);
    }

    /// A shooter with no Aim clip (a staff's wielder without one) spends no time on the Aim, even with an attack time
    /// set: `QueueAimFireIfSeen` (0x007A4DD0) makes its speed 0 over the time (0x007A4E95), and `PlayAnimation`
    /// (0x007A4390) takes a speed only above 0 (0x007A4485), so the step keeps the clip's length, 0. The wait and Fire
    /// follow at once.
    #[test]
    fn with_no_aim_clip_the_aim_takes_no_time_whatever_the_attack_time() {
        let clips = ShotClips {
            aim: None,
            aim_loop: false,
            fire: Some(0.8),
            withdraw: Some(0.4),
        };
        let events = ShotEvents {
            aim_load: None,
            fire_load: None,
            fire_launch: None,
        };
        let now = 3.0;
        for duration in [0, 1500] {
            let plan = plan_shot(now, duration, 250, &clips, &events);
            assert_eq!(plan.aim_seconds, 0.0, "{duration:?}");
            assert_eq!(plan.aim_speed, 1.0, "{duration:?}");
            assert_eq!(plan.fire_at, Some(now + 0.25), "{duration:?}: the wait, then Fire");
        }
        // With the clip, the attack time is the Aim's.
        let plan = plan_shot(
            now,
            1500,
            0,
            &ShotClips {
                aim: Some(1.0),
                ..clips
            },
            &events,
        );
        // 1500 ms as the exe's seconds (`ms x 0.001f`), to a tolerance.
        assert!((plan.aim_seconds - 1.5).abs() < 1e-5, "{}", plan.aim_seconds);
        assert!((plan.fire_at.unwrap() - (now + 1.5)).abs() < 1e-5, "{:?}", plan.fire_at);
    }

    /// A shot's arrow is made at its load event (Aim's, scaled by the aim's speed, else Fire's) before the string is
    /// let go, the projectile leaves inside Fire's clip, and the shot ends only after Fire and its Withdraw
    /// (`0x007A4DD0`'s steps; the arrow held at Prop01 until ProjectileFire, 0x007E6F70; DAOLib dev/COMBAT.md, "An
    /// arrow's flight").
    #[test]
    fn a_shots_arrow_is_made_at_its_load_event_and_leaves_inside_fire() {
        let now = 5.0;
        let clips = ShotClips {
            aim: Some(1.0),
            aim_loop: true,
            fire: Some(0.8),
            withdraw: Some(0.4),
        };
        let events = ShotEvents {
            aim_load: Some(0.3),
            fire_load: Some(0.1),
            fire_launch: Some(0.5),
        };
        // The scripts' attack time of 2 s stretches the 1 s aim: it plays at half speed, so its event comes at twice
        // its time.
        let plan = plan_shot(now, 2000, 500, &clips, &events);
        assert_eq!(plan.aim_speed, 0.5);
        assert!((plan.load_at.unwrap() - 5.6).abs() < 1e-5);
        assert_eq!(plan.fire_at, Some(7.5));
        assert_eq!(plan.launch_at, Some(8.0));
        assert!((plan.until - 8.7).abs() < 1e-5);
        assert_eq!(
            plan.steps(),
            [
                (7.0, ShotStep::AimLoop),
                (7.5, ShotStep::Fire),
                (8.3, ShotStep::Withdraw),
            ],
            "anim_base Aim Loop, Fire, Withdraw"
        );
        // With no load event on the aim, Fire's makes it, in Fire's own time.
        let events = ShotEvents {
            aim_load: None,
            ..events
        };
        let plan = plan_shot(now, 0, 0, &clips, &events);
        assert_eq!(plan.fire_at, Some(6.0));
        assert_eq!(plan.load_at, Some(6.1));
        // A creature with no Fire clip fires nothing and has no Withdraw to play.
        let none = ShotClips { fire: None, ..clips };
        let plan = plan_shot(now, 0, 0, &none, &events);
        assert!(plan.steps().iter().all(|s| s.1 == ShotStep::AimLoop));
        assert_eq!(plan.until, 6.0);
        assert_eq!((plan.load_at, plan.launch_at), (None, None));
    }

    /// CCObject::OnAnimationEvent (0x00694EE0) cannot launch on a timer.
    #[test]
    fn a_load_without_projectile_fire_never_releases_the_arrow() {
        let clips = ShotClips {
            aim: Some(1.0),
            aim_loop: false,
            fire: Some(0.8),
            withdraw: None,
        };
        let events = ShotEvents {
            aim_load: Some(0.57),
            fire_load: None,
            fire_launch: None,
        };
        let plan = plan_shot(0.0, 0, 0, &clips, &events);
        assert_eq!(plan.load_at, Some(0.57));
        assert_eq!(plan.launch_at, None);
        assert_eq!(plan.until, 1.8);
    }
}
