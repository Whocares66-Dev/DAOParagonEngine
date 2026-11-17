//! Personal space and reach: `CCCreature::PersonalSpace`, `CCObject::PersonalSpaces`, `InStrikingReach`, a ranged
//! attack's range and projectile row.

use crate::TABLE_APPEARANCE;
use crate::scripting::commands::Functions;

/// A creature's personal space where its appearance row gives none: `CAppearance::SizeFromAprBase` (0x00748A40) reads
/// apr_base's `PerSpace` over this default (`MOV [ESP + local_4], 0x3f19999a`, 0.6) and keeps it where the cell is not found
/// (`CRules::GetFloat` writes only what it finds, and nothing with no rules object).
pub const APPEARANCE_RADIUS: f32 = 0.6;

/// What melee reach adds to both personal spaces, between centres (the exe's slot 33,
/// `0x006A3D00`; DAOLib dev/TURN_BASED.md, "How close a melee attack strikes from").
pub const MELEE_REACH: f32 = 1.2;

/// The most a ranged attack's range is (`0x0069F330`, DAOLib dev/TURN_BASED.md), metres.
pub const RANGED_CAP: f32 = 60.0;

/// A creature's personal space, `CCCreature::PersonalSpace` (slot 39, 0x006A21A0): its appearance record's radius (+0x60 of
/// `[+0x7B0]`, 0x006A21A8 not taken: the record exists with the creature), as `CAppearance::SizeFromAprBase` (0x00748A40) and
/// `SetRadius` (0x007484A7 `FST [ESI + 0x60]`) stored it: apr_base's `PerSpace` as the cell holds it, a 0 kept, else
/// [`APPEARANCE_RADIUS`], with no tables too. The record null (0x006A21A8 taken, `FLDZ`) is a creature not yet given an
/// appearance, none in the script world.
pub fn per_space(f: &Functions<'_>, object: u32) -> f32 {
    let appearance = f.world.get(object).map_or(0, |o| o.appearance);
    per_space_of(f.data, appearance)
}

/// [`per_space`] of an appearance row, over the data tables alone.
pub fn per_space_of(data: Option<&dyn crate::world::game::Data>, appearance: i32) -> f32 {
    data.and_then(|d| d.m2da_float(TABLE_APPEARANCE, "PerSpace", appearance, ""))
        .unwrap_or(APPEARANCE_RADIUS)
}

/// The distance between centres a melee attack strikes from: both personal spaces (a non-creature's 0.0) and 1.2 m.
pub fn reach(f: &Functions<'_>, attacker: u32, target: u32) -> f32 {
    ranged_spaces(f, attacker, target) + MELEE_REACH
}

/// `CCCreature::HasRangedWeapon` (0x006A2AD0), as the attack's end (0x00746B30) and the turn to the target (0x007A69E0) ask it.
pub fn has_ranged_weapon(f: &Functions<'_>, creature: u32) -> bool {
    f.has_ranged_weapon(creature)
}

/// Whether a ranged attacker stands within its range of the target: the distance on the ground (x and y) at most
/// the weapon's `range` and at least both personal spaces (the approach's arrival, `0x007AA200`: the spaces are a
/// least distance, not added to the range). A target that is not a creature has no space of its own: `PersonalSpaces`
/// `CCObject::PersonalSpaces` (`0x00695320`) is the plain sum of the two objects' slot 39, and `CCObject`'s slot 39 is `0x0083A430` (`fldz`: 0.0), which
/// items, triggers and placeables inherit; only `CCCreature::PersonalSpace` (`0x006A21A0`) reads apr_base (DAOLib dev/TURN_BASED.md,
/// "PersonalSpaces(a, b)"). Line of sight, which the exe also
/// asks (`0x0067C750`), is not asked here: the host's.
pub fn in_ranged_reach(f: &Functions<'_>, attacker: u32, target: u32, range: f32) -> bool {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return false;
    };
    let spaces = ranged_spaces(f, attacker, target);
    let d = (a.position.x - t.position.x).hypot(a.position.y - t.position.y);
    (spaces..=range).contains(&d)
}

/// How long a ranged attack's projectile flies from the shooter to the target: prj_base's flight of the weapon's
/// projectile (`Flight`, ability.rs; the ammunition's row) over the distance on the ground; 0 where the weapon has no projectile row or no
/// tables are at hand. The engine's own shot is a projectile object (`0x007E87C0` makes the impact), so the blow lands
/// after the flight, not at the launch (side by side with the game, 2026-10-21: an arrow's impact about 0.1 s after
/// the launch event).
pub fn ranged_flight_seconds(f: &Functions<'_>, attacker: u32, target: u32) -> f32 {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return 0.0;
    };
    let d = (a.position.x - t.position.x).hypot(a.position.y - t.position.y);
    ranged_flight(f, attacker).map_or(0.0, |flight| flight.seconds_to(d))
}

/// The prj_base `Flight` of a ranged attacker's projectile: none without a projectile row or tables.
pub fn ranged_flight(f: &Functions<'_>, attacker: u32) -> Option<crate::game::combat::ability::Flight> {
    f.weapon_projectile(attacker).and_then(|row| {
        f.data
            .and_then(|data| crate::game::combat::ability::Flight::read(data, row))
    })
}

/// The prj_base row of the projectile a creature's ranged attack shoots: bitm_base's `Projectile` of the ammunition
/// item's base item (the engine fills the slot itself, items.rs `default_ammo`), the main hand's `PROJECTILE_OVERRIDE`
/// replacing it; none without ammunition. Its sounds are the row's: `SoundFlying` in flight, `SoundMatType` at the impact
/// (DAOLib dev/EFFECTS.md, "prj_base"; dev/COMBAT.md, "A shot's projectile").
pub fn ranged_projectile(f: &Functions<'_>, attacker: u32) -> Option<i32> {
    f.weapon_projectile(attacker)
}

/// The prj_base row an ability launches: the weapon's (as an attack's) where its `Flags` bit 0 is set, else its own.
pub fn ability_projectile(f: &Functions<'_>, caster: u32, ability: &crate::game::combat::ability::AbilityRow) -> i32 {
    f.ability_projectile(caster, ability)
}

/// `CCObject::PersonalSpaces` (0x00695320): the sum of both objects' slot 39 ([`space_of_target`]), the least distance of a
/// ranged approach. Each side is asked alike (0x00695336, 0x00695351): one gone (the pointer null, 0x0069532C, 0x00695347)
/// or no creature adds 0.0. The exe adds the first's space to a 0.0 constant (0x00695338, the double at 0x00ADE210), which
/// only turns a -0.0 space into +0.0: not written here, as the callers only compare the sum with a distance or add to it.
pub fn ranged_spaces(f: &Functions<'_>, attacker: u32, target: u32) -> f32 {
    space_of_target(f, attacker) + space_of_target(f, target)
}

/// An object's slot 39 as `CCObject::PersonalSpaces` (`0x00695320`) sums it: a creature's `PerSpace`, 0.0 for any other object
/// (`CCObject` slot 39 = `0x0083A430`, `fldz`, which items, triggers and placeables inherit; DAOLib dev/TURN_BASED.md).
pub(crate) fn space_of_target(f: &Functions<'_>, object: u32) -> f32 {
    match f.world.get(object) {
        Some(o) if o.kind == crate::world::state::object::ObjectType::Creature => per_space(f, object),
        _ => 0.0,
    }
}

/// One run of a ranged attack's approach as the exe runs it (sub-action 15, 0x007AA200 and the move update 0x007A9130; DAOLib
/// dev/TURN_BASED.md:194, the band and pacing): `within` is `WithinBand` (0x007A3090) of the target's place stored at the first run with the
/// persistent `float2` (written at the first run as range - least, then only by the cut, never by a re-path); `sight` the attack's
/// own ray (asked only when within). Seen: the walk ends as an arrival. Not seen: `float2` -= 1 and the walk goes on, unless the new
/// value would be at most both personal spaces `spaces`, when the walk ends as an arrival with no shot following (the status -6
/// made 1). Answers (arrived, the new float 2, whether it was given up for want of a sight).
pub fn ranged_run(within: bool, sight: bool, float2: f32, spaces: f32) -> (bool, f32, bool) {
    match (within, sight) {
        (true, true) => (true, float2, false),
        (true, false) if float2 - 1.0 > spaces => (false, float2 - 1.0, false),
        (true, false) => (false, float2, true),
        (false, _) => (false, float2, false),
    }
}

/// How much farther than melee reach a blow or a use strikes (the double at `0x00ADE218`).
pub const STRIKING_EXTRA: f32 = 1.0;

/// `CCCreature::InStrikingReach` (`0x006A3DC0`, ID 14500; DAOLib `Addresses.h`), the swing's and the use's test: true unless the
/// target is a creature (its type byte is 6); else the distance in x and y from the attacker's position to the target's
/// slot 29 point is at most both personal spaces + 1.2 + 1.0. Slot 29 of `CCCreature` (`CCCreature::GetStrikePoint`, `0x006A4EA0`) is the creature's
/// position overridden by the centre of the nearest usable melee ring (`MeleeRings::NearestUsableRing`, `0x007CC1A0`; [`crate::game::combat::melee_ring::striking_point`]),
/// which for an offset 0 (the humans) is the position and for a wolf is 0.6 of its `MeleeRingOffset` 0.4 along its facing
/// (`CreateMeleeRings` 0x006AC39E; DAOLib dev/TURN_BASED.md,
/// "Slot 29 (vtable +0x74) is not the position for a creature"). That is 1 m more lenient than `InMeleeReach`'s
/// centres, which the approach arrives by.
///
/// The distance is worked as the exe works it (0x006A3E0E-0x006A3E39): x and y differences as floats, their squares summed
/// and rounded to a float, its square root rounded again ([`crate::game::combat::perception::distance_2d`]). The reach is the
/// spaces plus 1.2 rounded to a float (0x006A3DF2), plus 1.0 rounded again (0x006A3E4B): float sums, as both doubles are
/// floats widened. The test is out of reach only where the reach is below the distance (`TEST AH, 0x5; JP` at
/// 0x006A3E57): a distance that is not a number (unordered) is in reach.
pub fn in_striking_reach(f: &Functions<'_>, attacker: u32, target: u32) -> bool {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return false;
    };
    if t.kind != crate::world::state::object::ObjectType::Creature {
        return true;
    }
    let point = crate::game::combat::melee_ring::striking_point(f, target, a.position);
    let d = crate::game::combat::perception::distance_2d(a.position, point);
    let within = reach(f, attacker, target) + STRIKING_EXTRA;
    within.partial_cmp(&d) != Some(std::cmp::Ordering::Less)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::combat::attack::tests_support::Appearances;
    use crate::game::combat::attack::tests_support::fight;
    use crate::math::Vec2;
    use crate::math::Vec3;
    use crate::scripting::value::OBJECT_INVALID;
    use crate::world::state::object::ObjectType;

    #[test]
    fn a_ranged_run_cuts_float_2_only_within_the_band() {
        // Out of the band: no test, no cut. In it without sight: a metre cut, until it would reach the spaces.
        assert_eq!(ranged_run(false, false, 31.0, 0.75), (false, 31.0, false));
        assert_eq!(ranged_run(true, false, 31.0, 0.75), (false, 30.0, false));
        assert_eq!(ranged_run(true, true, 30.0, 0.75), (true, 30.0, false));
        assert_eq!(ranged_run(true, false, 1.6, 0.75), (false, 1.6, true));
    }

    /// A ranged attacker shoots from no nearer than both spaces and no farther than the weapon's range, on the ground.
    #[test]
    fn ranged_reach_is_a_band() {
        let (mut world, _, attacker, target) = fight(1, 0);
        let mut at = |x: f32, z: f32| {
            world.get_mut(target).unwrap().position = Vec3::new(x, 0.0, z);
            let f = Functions::new(&mut world);
            in_ranged_reach(&f, attacker, target, 45.0)
        };
        // 2 m out, high above or not; 45 m; 46 m; on top of it (both spaces 0.7 m).
        assert!(at(2.0, 0.0));
        assert!(at(45.0, 9.0), "height does not count");
        assert!(!at(46.0, 0.0));
        assert!(!at(0.5, 0.0));
    }

    /// A user 2.0 m out (both spaces 0.35): within striking reach (2.9), out of InMeleeReach (1.9).
    #[test]
    fn striking_reach_is_a_metre_wider() {
        let (mut world, _, attacker, target) = fight(1, 0);
        // The fight's target stands 2.0 m out.
        let f = crate::world::game::human_spaces(&mut world);
        assert!(in_striking_reach(&f, attacker, target));
        assert!(!crate::game::combat::melee_ring::in_melee_reach(
            &f,
            attacker,
            target,
            Vec2::new(2.0, 0.0)
        ));
        world.get_mut(target).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
        assert!(!in_striking_reach(
            &crate::world::game::human_spaces(&mut world),
            attacker,
            target
        ));
    }

    /// apr_base row 9 a wolf: PerSpace 0.45 and MeleeRingOffset 0.4 (the other rows 0.35 and 0).
    struct Wolves;

    impl crate::world::game::Data for Wolves {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (TABLE_APPEARANCE, "PerSpace", 9) => Some(0.45),
                (TABLE_APPEARANCE, "PerSpace", _) => Some(0.35),
                (TABLE_APPEARANCE, "MeleeRingOffset", 9) => Some(0.4),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// InStrikingReach measures to the target's slot 29 point (`CCCreature::GetStrikePoint`, 0x006A4EA0): the centre of its nearest usable melee ring,
    /// a wolf's 0.24 m along its facing (0.6 of its `MeleeRingOffset` 0.4, `CreateMeleeRings` 0x006AC39E). Reach
    /// 0.35 + 0.45 + 1.2 + 1.0 = 3.0.
    #[test]
    fn striking_reach_is_to_the_rings_centre() {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        world.get_mut(target).unwrap().position = Vec3::new(3.2, 0.0, 0.0);
        let mut reaches = |facing: f32| {
            world.get_mut(target).unwrap().set_facing(facing);
            let mut f = Functions::new(&mut world);
            f.data = Some(&Wolves);
            in_striking_reach(&f, attacker, target)
        };
        // Facing 90 degrees the centre is 0.24 toward the attacker (-x): 2.96 away; facing 270, 3.44.
        assert!(reaches(90.0));
        assert!(!reaches(270.0));
        // A disabled whole circle (360 degrees) is not used: the position, 3.2, is out.
        struct Closed;
        impl crate::world::game::Data for Closed {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, c: &str) -> Option<f32> {
                match column {
                    "MeleeRingDisabledEnd" => Some(360.0),
                    _ => Wolves.m2da_float(table, column, row, c),
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        world.get_mut(target).unwrap().set_facing(90.0);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Closed);
        assert!(!in_striking_reach(&f, attacker, target));
        // A target that is not a creature has a space of 0.0 (CCObject slot 39, 0x0083A430), and is always in reach.
        let area = f.world.get(attacker).unwrap().area;
        let door = f
            .world
            .add(ObjectType::Placeable, "d", "d", area, Vec3::new(9.0, 0.0, 0.0));
        assert!(in_striking_reach(&f, attacker, door));
        assert!((reach(&f, attacker, door) - 1.55).abs() < 1e-6);
    }

    /// The fight with its target's appearance `appearance` placed at `at`, the attacker at the origin, under [`Wolves`]'
    /// tables; whether the attacker is within striking reach, and the reach (both spaces + 1.2 + 1.0).
    fn striking_at(appearance: i32, at: Vec3) -> (bool, f32) {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = appearance;
        world.get_mut(target).unwrap().position = at;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        (
            in_striking_reach(&f, attacker, target),
            reach(&f, attacker, target) + STRIKING_EXTRA,
        )
    }

    /// A target that is not a creature (its type byte is not 6, 0x006A3DCE `JNZ 0x006a3e67`) is in striking reach
    /// however far it stands: an item, a trigger or a placeable 500 m off.
    #[test]
    fn striking_reach_a_non_creature_is_always_in_reach() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let area = world.get(attacker).unwrap().area;
        let far = Vec3::new(500.0, -300.0, 40.0);
        let others: Vec<u32> = [ObjectType::Item, ObjectType::Trigger, ObjectType::Placeable]
            .into_iter()
            .map(|kind| world.add(kind, "o", "o", area, far))
            .collect();
        let f = Functions::new(&mut world);
        for other in others {
            assert!(in_striking_reach(&f, attacker, other));
        }
    }

    /// A creature target is in reach at a ground distance of at most both spaces + 1.2 + 1.0 (0x006A3DE4, 0x006A3E45),
    /// out of it beyond (0x006A3E5C): 0.35 + 0.35 + 1.2 + 1.0 = 2.9 here.
    #[test]
    fn striking_reach_is_both_spaces_and_melee_reach_and_a_metre() {
        let (_, within) = striking_at(7, Vec3::new(1.0, 0.0, 0.0));
        assert!((within - (0.35 + 0.35 + MELEE_REACH + STRIKING_EXTRA)).abs() < 1e-6);
        assert!(striking_at(7, Vec3::new(2.8, 0.0, 0.0)).0);
        assert!(striking_at(7, Vec3::new(0.0, -2.85, 0.0)).0);
        assert!(!striking_at(7, Vec3::new(2.95, 0.0, 0.0)).0);
        assert!(!striking_at(7, Vec3::new(-2.1, 2.1, 0.0)).0, "2.97 m on the diagonal");
    }

    /// A distance equal to the reach is in reach: only reach < distance fails (`TEST AH, 0x5; JP` at 0x006A3E57). One
    /// float step farther is out.
    #[test]
    fn striking_reach_at_exactly_the_reach_is_in() {
        let (_, within) = striking_at(7, Vec3::new(1.0, 0.0, 0.0));
        assert!(striking_at(7, Vec3::new(within, 0.0, 0.0)).0);
        assert!(striking_at(7, Vec3::new(0.0, within, 0.0)).0);
        let beyond = f32::from_bits(within.to_bits() + 1);
        assert!(!striking_at(7, Vec3::new(beyond, 0.0, 0.0)).0);
    }

    /// Height does not count: z is multiplied out as 0 * 0 (0x006A3E26-0x006A3E2A). A target 2.8 m out on the ground is in
    /// reach 30 m above or below; one 3.0 m out is not, at the attacker's height or not.
    #[test]
    fn striking_reach_ignores_height() {
        assert!(striking_at(7, Vec3::new(2.8, 0.0, 30.0)).0);
        assert!(striking_at(7, Vec3::new(2.8, 0.0, -30.0)).0);
        assert!(!striking_at(7, Vec3::new(3.0, 0.0, 0.0)).0);
        assert!(!striking_at(7, Vec3::new(3.0, 0.0, -1.0)).0);
    }

    /// Both personal spaces widen the reach (`PersonalSpaces` 0x00695320 at 0x006A3DDF): a target whose `PerSpace` is 0.45
    /// is in reach at 2.95 m (0.35 + 0.45 + 2.2 = 3.0), one of 0.35 is not (2.9); no ring offset in these tables.
    #[test]
    fn striking_reach_counts_both_personal_spaces() {
        struct Wide;
        impl crate::world::game::Data for Wide {
            fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
                None
            }
            fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
                match (table, column, row) {
                    (TABLE_APPEARANCE, "PerSpace", 9) => Some(0.45),
                    (TABLE_APPEARANCE, "PerSpace", _) => Some(0.35),
                    _ => None,
                }
            }
            fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
                None
            }
        }
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().position = Vec3::new(2.95, 0.0, 0.0);
        let mut reaches = |appearance: i32| {
            world.get_mut(target).unwrap().appearance = appearance;
            let mut f = Functions::new(&mut world);
            f.data = Some(&Wide);
            in_striking_reach(&f, attacker, target)
        };
        assert!(reaches(9));
        assert!(!reaches(7));
        // The attacker's own space counts as the target's does.
        world.get_mut(target).unwrap().appearance = 7;
        world.get_mut(attacker).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wide);
        assert!(in_striking_reach(&f, attacker, target));
    }

    /// The distance is worked as the exe works it: the squared ground distance rounded to a float (0x006A3E2C), its root
    /// rounded to a float (0x006A3E39), compared with the reach (each sum a float, 0x006A3DF2, 0x006A3E4B). Points around
    /// the reach's circle, a float step either side, are judged as that formula judges them.
    #[test]
    fn striking_reach_rounds_the_distance_as_the_exe() {
        let (_, within) = striking_at(7, Vec3::new(1.0, 0.0, 0.0));
        let exe = |x: f32, y: f32| {
            let (dx, dy) = (f64::from(0.0 - x), f64::from(0.0 - y));
            let d = f64::from((dx * dx + dy * dy) as f32).sqrt() as f32;
            d <= within
        };
        for step in 0..360 {
            let angle = (step as f32).to_radians() * 0.25;
            let (x, y) = (within * angle.cos(), within * angle.sin());
            for (x, y) in [
                (x, y),
                (f32::from_bits(x.to_bits() + 1), y),
                (x, f32::from_bits(y.to_bits() + 1)),
                (f32::from_bits(x.to_bits().saturating_sub(1)), y),
            ] {
                assert_eq!(striking_at(7, Vec3::new(x, y, 0.0)).0, exe(x, y), "at ({x}, {y})");
            }
        }
    }

    /// A distance that is not a number is in reach: the compare is unordered, `TEST AH, 0x5` finds C0 and C2 both set and
    /// the `JP` at 0x006A3E5A is taken to the answer 1.
    #[test]
    fn striking_reach_a_distance_not_a_number_is_in() {
        assert!(striking_at(7, Vec3::new(f32::NAN, 0.0, 0.0)).0);
        assert!(striking_at(7, Vec3::new(0.0, f32::NAN, 0.0)).0);
    }

    /// `CCObject`'s slot 39 (`Stub::ReturnZeroFloat` 0x0083A430, `fldz`) answers 0.0 for an object of any kind but a
    /// creature, whatever appearance it carries: only `CCCreature::PersonalSpace` (0x006A21A0) reads apr_base. The sum
    /// `PersonalSpaces` (0x00695320) is then the attacker's space alone, where a creature target adds its own.
    #[test]
    fn a_non_creatures_personal_space_is_zero() {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        let area = world.get(attacker).unwrap().area;
        let others: Vec<u32> = [
            ObjectType::Item,
            ObjectType::Trigger,
            ObjectType::Placeable,
            ObjectType::Waypoint,
        ]
        .into_iter()
        .map(|kind| {
            let o = world.add(kind, "o", "o", area, Vec3::new(1.0, 0.0, 0.0));
            world.get_mut(o).unwrap().appearance = 9;
            o
        })
        .collect();
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        for o in others {
            assert_eq!(ranged_spaces(&f, attacker, o), 0.35);
        }
        assert!((ranged_spaces(&f, attacker, target) - 0.8).abs() < 1e-6);
    }

    /// `CCObject::PersonalSpaces` (0x00695320): the sum of both objects' slot 39 (0x00695336, 0x00695351, the FADD at
    /// 0x00695353): two creatures give the sum of their apr_base `PerSpace`, whichever is first.
    #[test]
    fn personal_spaces_0x00695320_sums_both_creatures_spaces() {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert!((ranged_spaces(&f, attacker, target) - 0.8).abs() < 1e-6);
        assert!((ranged_spaces(&f, target, attacker) - 0.8).abs() < 1e-6);
        assert!((reach(&f, attacker, target) - (0.8 + MELEE_REACH)).abs() < 1e-6);
    }

    /// `CCObject::PersonalSpaces` (0x00695320): an object that is not a creature answers its slot 39 with
    /// `Stub::ReturnZeroFloat` (0x0083A430), so a placeable target adds nothing to the attacker's space.
    #[test]
    fn personal_spaces_0x00695320_a_non_creature_counts_zero() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let area = world.get(attacker).unwrap().area;
        let chest = world.add(ObjectType::Placeable, "c", "c", area, Vec3::new(1.0, 0.0, 0.0));
        world.get_mut(chest).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert_eq!(ranged_spaces(&f, attacker, chest), 0.35);
        assert!((reach(&f, attacker, chest) - (0.35 + MELEE_REACH)).abs() < 1e-6);
    }

    /// `CCObject::PersonalSpaces` (0x00695320): a first object gone (0x0069532C JZ past its call) adds nothing, the sum the
    /// second's space alone.
    #[test]
    fn personal_spaces_0x00695320_a_missing_first_adds_nothing() {
        let (mut world, _, _, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert_eq!(ranged_spaces(&f, OBJECT_INVALID, target), 0.45);
    }

    /// `CCObject::PersonalSpaces` (0x00695320): a second object gone (0x00695347 JZ past its call) adds nothing, the sum the
    /// first's space alone; both gone, the 0.0 seed (FLDZ 0x00695321).
    #[test]
    fn personal_spaces_0x00695320_a_missing_second_adds_nothing() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert_eq!(ranged_spaces(&f, attacker, OBJECT_INVALID), 0.35);
        assert_eq!(ranged_spaces(&f, OBJECT_INVALID, OBJECT_INVALID), 0.0);
    }

    /// `CCObject::PersonalSpaces` (0x00695320) asks its first object as it asks the second (0x00695336, 0x00695351): a
    /// placeable first adds 0.0 (0x0083A430) whatever its appearance, the sum the same with the two swapped. The melee
    /// reach and the ranged reach built on it (`InMeleeReach` 0x006A3D00, `InStrikingReach` 0x006A3DC0) count it so too.
    #[test]
    fn personal_spaces_0x00695320_asks_the_first_as_the_second() {
        let (mut world, _, attacker, target) = fight(1, 0);
        world.get_mut(target).unwrap().appearance = 9;
        let area = world.get(attacker).unwrap().area;
        let lever = world.add(ObjectType::Placeable, "l", "l", area, Vec3::new(1.0, 0.0, 0.0));
        world.get_mut(lever).unwrap().appearance = 9;
        let target_at = world.get(target).unwrap().position;
        world.get_mut(lever).unwrap().position = Vec3::new(target_at.x + 0.6, target_at.y, target_at.z);
        let mut f = Functions::new(&mut world);
        f.data = Some(&Wolves);
        assert_eq!(ranged_spaces(&f, lever, target), 0.45);
        assert_eq!(ranged_spaces(&f, target, lever), 0.45);
        assert_eq!(ranged_spaces(&f, lever, lever), 0.0);
        assert!((reach(&f, lever, target) - (0.45 + MELEE_REACH)).abs() < 1e-6);
        // 0.6 m apart: beyond the target's space alone (0.45), in reach whichever is first; the placeable's row would
        // have made the least distance 0.9.
        assert!(in_ranged_reach(&f, lever, target, 10.0));
        assert!(in_ranged_reach(&f, target, lever, 10.0));
    }

    /// Slot 39 of a non-creature (0x0083A430: `fldz; ret`) reads and writes no memory: the object asked is as it was, and
    /// asking twice answers the same.
    #[test]
    fn a_non_creatures_personal_space_changes_nothing() {
        let (mut world, _, attacker, _) = fight(1, 0);
        let area = world.get(attacker).unwrap().area;
        let door = world.add(ObjectType::Placeable, "d", "d", area, Vec3::new(1.0, 0.0, 0.0));
        let before = format!("{:?}", world.get(door).unwrap());
        let f = Functions::new(&mut world);
        let first = ranged_spaces(&f, attacker, door);
        assert_eq!(ranged_spaces(&f, attacker, door), first);
        assert_eq!(format!("{:?}", f.world.get(door).unwrap()), before);
    }

    #[test]
    fn reach_from_personal_spaces() {
        let (mut world, _, attacker, target) = fight(1, 0);
        let mut f = Functions::new(&mut world);
        // No tables: both the loader's default, 0.6 (0x00748A40).
        assert!((reach(&f, attacker, target) - 2.4).abs() < 1e-6);
        f.data = Some(&Appearances);
        // A human against a giant spider: 0.35 + 0.7 + 1.2.
        assert!((reach(&f, attacker, target) - 2.25).abs() < 1e-6);
    }
}

/// The attack command's contracts: how `Commands::AttackStart` (0x00742FD0) chooses the approach and its range
/// (`CCCreature::HasRangedWeapon` 0x006A2AD0), a creature's personal space (`CCCreature::PersonalSpace` 0x006A21A0), the turn to
/// face (`CSSubActionHandler::TurnToward` 0x007A51F0), the swing's every-run tests (`CSSubActionHandler::Swing` 0x007A87C0) and
/// the melee ring's claim (`CCCreature::MeleeRingSpot` 0x006A8EE0).
#[cfg(test)]
mod combat_tests {
    use crate::game::combat::attack::reach::APPEARANCE_RADIUS;
    use crate::game::combat::attack::reach::per_space_of;
    use crate::game::combat::attack::tests_support::KIT;
    use crate::game::combat::attack::tests_support::Kit;
    use crate::game::combat::attack::tests_support::PLAIN;
    use crate::game::combat::attack::tests_support::armed;
    use crate::game::combat::attack::tests_support::ranged;
    use crate::game::combat::attack::tests_support::start_with;
    use crate::game::commands::CommandData;
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::test_support::world;
    use crate::world::game::Data;
    use crate::world::state::object::ObjectType;

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): a creature that is no humanoid (`ForScript_IsHumanoid` 0x006A25A0 false, its
    /// CombatModelTree not combat_humanoid; 0x006A2ADE taken) has none, a bow or a staff in its main hand too.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_not_a_humanoid_has_none() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 2, Some(10));
        let staff = armed(&mut w, area, 2, Some(12));
        assert!(!ranged(&mut w, Some(&PLAIN), bow));
        assert!(!ranged(&mut w, Some(&PLAIN), staff));
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): a humanoid with nothing in its main hand (`ItemIn(0)` null, 0x006A2AF6) has none.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_an_empty_main_hand_has_none() {
        let (mut w, area) = world();
        let empty = armed(&mut w, area, 1, None);
        assert!(!ranged(&mut w, Some(&PLAIN), empty));
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): a humanoid whose main-hand item is of bitm_base Type 6 (a bow or crossbow,
    /// 0x006A2B23) or 5 (a staff, 0x006A2B2F) has one, a Range cell or none.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_a_bow_or_a_staff_is_ranged() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        let bare_bow = armed(&mut w, area, 1, Some(11));
        let staff = armed(&mut w, area, 1, Some(12));
        for c in [bow, bare_bow, staff] {
            assert!(ranged(&mut w, Some(&PLAIN), c), "{c}");
        }
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): any other Type (a sword's 2), or an item whose row has no Type cell (the result
    /// zeroed at 0x006A2B00 before `CRules::GetInt` and kept, so 0), has none.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_another_or_no_type_is_not_ranged() {
        let (mut w, area) = world();
        let sword = armed(&mut w, area, 1, Some(13));
        let untyped = armed(&mut w, area, 1, Some(99));
        assert!(!ranged(&mut w, Some(&PLAIN), sword));
        assert!(!ranged(&mut w, Some(&PLAIN), untyped));
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0) asks the main hand alone (`ItemIn` with slot 0, `PUSH EDI` at 0x006A2AEB): a bow
    /// held in the off hand only gives none; the same bow moved to the main hand gives one.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_asks_the_main_hand_only() {
        let (mut w, area) = world();
        let c = armed(&mut w, area, 1, Some(10));
        let bow = w
            .get_mut(c)
            .unwrap()
            .equipped
            .remove(&crate::game::items::SLOT_MAIN)
            .unwrap();
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_OFFHAND, bow);
        assert!(!ranged(&mut w, Some(&PLAIN), c));
        let bow = w
            .get_mut(c)
            .unwrap()
            .equipped
            .remove(&crate::game::items::SLOT_OFFHAND)
            .unwrap();
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_MAIN, bow);
        assert!(ranged(&mut w, Some(&PLAIN), c));
    }

    /// `CCCreature::HasRangedWeapon` (0x006A2AD0): with no rules tables (`g_rules` 0x00C1D090 null, 0x006A2B04 taken) a humanoid
    /// holding a bow has none.
    #[test]
    fn has_ranged_weapon_0x006a2ad0_with_no_tables_has_none() {
        let (mut w, area) = world();
        let bow = armed(&mut w, area, 1, Some(10));
        assert!(!ranged(&mut w, None, bow));
    }

    /// `Commands::AttackStart` (0x00742FD0): the ranged approach's float 0 is the bow's `Range` (`CRules::GetFloat` at
    /// 0x0074309D), 65505 where it has none (0x0074305D), through `ClampReach60` (0x0069F330): at or over 60 it is 60.
    #[test]
    fn attack_start_0x00742fd0_ranged_range_is_the_bows_capped_at_60() {
        let (mut w, area) = world();
        let foe = armed(&mut w, area, 5, None);
        let bow = armed(&mut w, area, 1, Some(10));
        let no_range = armed(&mut w, area, 1, Some(11));
        let mut ranged = |data: &Kit, c: u32| {
            start_with(&mut w, data, c, foe, &CommandData::default())
                .unwrap()
                .ranged
        };
        assert_eq!(ranged(&Kit { range: 59.5 }, bow), Some(59.5));
        assert_eq!(ranged(&Kit { range: 60.0 }, bow), Some(super::RANGED_CAP));
        assert_eq!(ranged(&Kit { range: 75.0 }, bow), Some(super::RANGED_CAP));
        assert_eq!(ranged(&KIT, no_range), Some(super::RANGED_CAP));
    }

    /// `Commands::AttackStart` (0x00742FD0): the ranged approach's float 1 is `CCObject::PersonalSpaces` (0x00695320 at
    /// 0x007430B7), the attacker's and the target's together (0 for a target that is no creature), taken at the start: an
    /// appearance changed under the command does not change it.
    #[test]
    fn attack_start_0x00742fd0_ranged_spaces_are_both_taken_at_the_start() {
        let (mut w, area) = world();
        let me = armed(&mut w, area, 1, Some(10));
        let foe = armed(&mut w, area, 5, None);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::new(1.0, 0.0, 0.0));
        let state = start_with(&mut w, &KIT, me, foe, &CommandData::default()).unwrap();
        assert!((state.spaces - 0.8).abs() < 1e-6, "{}", state.spaces);
        w.get_mut(me).unwrap().appearance = 6;
        w.get_mut(foe).unwrap().appearance = 6;
        assert!((state.spaces - 0.8).abs() < 1e-6, "{}", state.spaces);
        let state = start_with(&mut w, &KIT, me, chest, &CommandData::default()).unwrap();
        assert_eq!(state.spaces, 0.25);
    }

    /// apr_base (2) of `PerSpace` alone: row 5 0.45, row 3 0, no other row a cell.
    struct Spaces;

    impl Data for Spaces {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
            match (table, column, row) {
                (2, "PerSpace", 5) => Some(0.45),
                (2, "PerSpace", 3) => Some(0.0),
                _ => None,
            }
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
    }

    /// `CCCreature::PersonalSpace` (0x006A21A0, the record there: 0x006A21A8 not taken, `FLD [EAX + 0x60]` at 0x006A21AA) is the
    /// radius `SizeFromAprBase` (0x00748A40) stored through `SetRadius` (0x007484A7): apr_base's `PerSpace` as the cell holds it,
    /// a found 0 kept as 0.
    #[test]
    fn personal_space_0x006a21a0_is_the_per_space_cell_as_stored() {
        assert_eq!(per_space_of(Some(&Spaces), 5), 0.45);
        assert_eq!(per_space_of(Some(&Spaces), 3), 0.0);
        assert_eq!(per_space_of(Some(&PLAIN), 3), 0.0);
    }

    /// `CCCreature::PersonalSpace` (0x006A21A0): where the row has no `PerSpace` cell, or there are no tables, the record keeps
    /// its preset (`SizeFromAprBase` 0x00748A40), [`APPEARANCE_RADIUS`].
    #[test]
    fn personal_space_0x006a21a0_with_no_cell_is_the_preset() {
        assert_eq!(per_space_of(Some(&Spaces), 1), APPEARANCE_RADIUS);
        assert_eq!(per_space_of(Some(&PLAIN), 1), APPEARANCE_RADIUS);
        assert_eq!(per_space_of(None, 5), APPEARANCE_RADIUS);
    }

    /// `CCCreature::PersonalSpace` (0x006A21A0) asked of a creature (slot 0x9C) reads its own appearance's row: two creatures of
    /// different appearances in one world answer their own rows' radii.
    #[test]
    fn personal_space_0x006a21a0_reads_the_creatures_own_appearance() {
        let (mut w, area) = world();
        let wide = armed(&mut w, area, 5, None);
        let plain = armed(&mut w, area, 1, None);
        let mut f = Functions::new(&mut w);
        f.data = Some(&Spaces);
        assert_eq!(crate::game::combat::attack::reach::per_space(&f, wide), 0.45);
        assert_eq!(
            crate::game::combat::attack::reach::per_space(&f, plain),
            APPEARANCE_RADIUS
        );
    }
}
