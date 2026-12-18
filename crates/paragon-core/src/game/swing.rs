//! Attack commands, bow and staff shots, and the shared aim checks for ranged attacks and talents.

use crate::game::carry_out::{ApproachMelee, ApproachRanged, Entry, SubAction};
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
            walk.walk.run = Some(false);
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
        if world.is_dead(target) {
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

/// QueueAimFireIfSeen (0x007A4DD0), after the sight check. Snapshot the draw speed
/// now (0x007A4E95). AimWait reads the script's delay only when it reaches the front.
pub(crate) fn aim_fire(
    world: &World,
    object: u32,
    host: &dyn crate::game::carrier::CarrierHost,
    target: u32,
    point: Vec3,
    added_by: crate::game::carry_out::PlayAddedBy,
) -> [Entry; 3] {
    use crate::game::carry_out::PlayAnimationStep;
    use crate::game::commands::animation::PlayingAnimation;

    let play = |playing| {
        let step = PlayAnimationStep::new(playing, added_by);
        Entry::new(SubAction::PlayAnimation(Box::new(step)), true)
    };
    let mut aim = PlayingAnimation::added_by_start(AIM, None, false);
    let duration_ms = world.creature(object).map_or(0, |o| o.combat.attack_duration_ms());
    if duration_ms > 0 {
        aim.speed = crate::ai::ai_slice::ms_of(host.clip(world, AIM).unwrap_or_default()) / duration_ms as f32;
    }
    let mut wait = Entry::new(SubAction::AimWait, true);
    wait.record.data.set_flag(0, 0);
    wait.record.data.set_object(0, target);
    wait.record.data.set_vector(0, point);
    [
        play(aim),
        wait,
        play(PlayingAnimation::added_by_start(FIRE, None, false)),
    ]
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
}
