//! The attack's requirements: personal space and the reaches built on it (`CCCreature::PersonalSpace` 0x006A21A0,
//! `CCObject::PersonalSpaces` 0x00695320, `InStrikingReach` 0x006A3DC0, a ranged attacker's band and its run).

use super::*;
use crate::TABLE_APPEARANCE;
use crate::game::combat::attack::reach::{
    APPEARANCE_RADIUS, MELEE_REACH, STRIKING_EXTRA, in_striking_reach, per_space, per_space_of, ranged_run,
    ranged_spaces, reach,
};
use crate::game::combat::attack::tests_support::{APPEARANCES, PLAIN, fight as scripted};
use crate::game::combat::melee_ring::{create_melee_rings, in_melee_reach};
use crate::test_support::{TableRows, world};
use crate::world::game::{Data, human_spaces};

/// apr_base row 9 a wolf: PerSpace 0.45 and MeleeRingOffset 0.4 (the other rows 0.35 and 0).
const WOLF: i32 = 9;
const WOLVES: Tables = Tables {
    floats: &[
        (TABLE_APPEARANCE, "PerSpace", WOLF, 0.45),
        (TABLE_APPEARANCE, "PerSpace", ANY, 0.35),
        (TABLE_APPEARANCE, "MeleeRingOffset", WOLF, 0.4),
    ],
    ..Tables::NONE
};
/// A human's row under [`WOLVES`] (any row but the wolf's).
const HUMAN: i32 = 7;
/// Fixture: the float tolerance of a sum of spaces.
const TOLERANCE: f32 = 1e-6;

/// When a creature's personal space is asked, the creature shall immediately answer its appearance's apr_base PerSpace,
/// a found 0 kept, and 0.6 with no cell or no tables. [PersonalSpace 0x006A21A0, 0x006A21AA; SizeFromAprBase
/// 0x00748A40, 0x007484A7]
#[test]
fn a_creatures_personal_space_is_its_appearances_per_space() {
    /// apr_base (2) of `PerSpace` alone: row 5 0.45, row 3 0, no other row a cell.
    const SPACES: Tables = Tables {
        floats: &[(2, "PerSpace", 5, 0.45), (2, "PerSpace", 3, 0.0)],
        ..Tables::NONE
    };
    // (case, tables, appearance, the space)
    let cases: [(&str, Option<&dyn Data>, i32, f32); 6] = [
        ("the cell", Some(&SPACES), 5, 0.45),
        ("a cell of 0", Some(&SPACES), 3, 0.0),
        ("a 0 in the plain tables", Some(&PLAIN), 3, 0.0),
        ("no cell", Some(&SPACES), 1, APPEARANCE_RADIUS),
        ("no cell in the plain tables", Some(&PLAIN), 1, APPEARANCE_RADIUS),
        ("no tables", None, 5, APPEARANCE_RADIUS),
    ];
    for (case, data, appearance, space) in cases {
        assert_eq!(
            per_space_of(data.unwrap_or(&crate::game::NoTables), appearance),
            space,
            "{case}"
        );
    }
    // Each creature reads its own row.
    let (mut w, area) = world();
    let wide = armed(&mut w, area, 5, None);
    let plain = armed(&mut w, area, 1, None);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&SPACES);
    assert_eq!(
        [
            per_space(f.game.world, f.game.tables(), wide),
            per_space(f.game.world, f.game.tables(), plain)
        ],
        [0.45, APPEARANCE_RADIUS]
    );
}

/// When two objects' spaces are summed, the creature shall immediately add each creature's personal space, 0 for any
/// other object or one gone, whichever comes first, and change neither. [PersonalSpaces 0x00695320: 0x00695321,
/// 0x0069532C, 0x00695336, 0x00695347, 0x00695351; Stub::ReturnZeroFloat 0x0083A430]
#[test]
fn two_objects_spaces_are_their_creatures_personal_spaces_summed() {
    let (mut w, _, a, t) = scripted(HIT, 0);
    w.model_state_mut(t).unwrap().appearance = WOLF;
    let area = w.place(a).unwrap().area;
    let others: Vec<u32> = [
        ObjectType::Item,
        ObjectType::Trigger,
        ObjectType::Placeable,
        ObjectType::Waypoint,
    ]
    .into_iter()
    .map(|kind| {
        let o = w.add(kind, "o", "o", area, Vec3::X);
        w.model_state_mut(o).unwrap().appearance = WOLF;
        o
    })
    .collect();
    let before: Vec<String> = others.iter().map(|&o| format!("{:?}", w.get(o).unwrap())).collect();
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&WOLVES);
    // (case, first, second, the sum)
    let mut cases = vec![
        ("two creatures", a, t, 0.35 + 0.45),
        ("two creatures the other way", t, a, 0.35 + 0.45),
        ("the first gone", OBJECT_INVALID, t, 0.45),
        ("the second gone", a, OBJECT_INVALID, 0.35),
        ("both gone", OBJECT_INVALID, OBJECT_INVALID, 0.0),
    ];
    for &o in &others {
        cases.push(("a creature and another object", a, o, 0.35));
        cases.push(("another object and a creature", o, t, 0.45));
    }
    cases.push(("one placeable twice", others[2], others[2], 0.0));
    for (case, first, second, sum) in cases {
        assert!(
            (ranged_spaces(f.game.world, f.game.tables(), first, second) - sum).abs() < TOLERANCE,
            "{case}"
        );
    }
    let after: Vec<String> = others
        .iter()
        .map(|&o| format!("{:?}", f.game.world.get(o).unwrap()))
        .collect();
    assert_eq!(before, after, "asking changes nothing");
}

/// When a melee reach is asked, the attack command shall immediately answer both objects' spaces plus 1.2 m, 0.6 a
/// creature's space with no tables. [InMeleeReach 0x006A3D00; PersonalSpaces 0x00695320]
#[test]
fn a_melee_reach_is_both_spaces_and_1_2_m() {
    let (mut w, _, a, spider) = scripted(HIT, 0);
    let area = w.place(a).unwrap().area;
    let chest = w.add(ObjectType::Placeable, "c", "c", area, Vec3::X);
    w.model_state_mut(chest).unwrap().appearance = WOLF;
    let mut f = crate::scripting::delivery::functions(&mut w);
    // (case, tables, attacker, target, the reach)
    let cases: [(&str, Option<&dyn Data>, u32, u32, f32); 3] = [
        ("no tables", None, a, spider, 2.0 * APPEARANCE_RADIUS + MELEE_REACH),
        (
            "a human at a giant spider",
            Some(&APPEARANCES),
            a,
            spider,
            0.35 + 0.7 + MELEE_REACH,
        ),
        ("at a placeable", Some(&WOLVES), a, chest, 0.35 + MELEE_REACH),
    ];
    for (case, data, attacker, target, expected) in cases {
        f.game.tables = data;
        assert!(
            (reach(f.game.world, f.game.tables(), attacker, target) - expected).abs() < TOLERANCE,
            "{case}"
        );
    }
    // The fight's own target given the wolf's appearance.
    f.game.world.model_state_mut(spider).unwrap().appearance = WOLF;
    assert!(
        (reach(f.game.world, f.game.tables(), a, spider) - (0.35 + 0.45 + MELEE_REACH)).abs() < TOLERANCE,
        "at a wolf"
    );
    assert!(
        (reach(f.game.world, f.game.tables(), chest, spider) - (0.45 + MELEE_REACH)).abs() < TOLERANCE,
        "a placeable's"
    );
}

/// When a ranged attack asks its reach, the attack command shall immediately answer true for a target whose ground
/// distance is at least both spaces and at most the weapon's range. [the ranged approach's arrival 0x007AA200;
/// PersonalSpaces 0x00695320] The band is the approach's first run, `WithinBand` (0x007A3090, its 0.05 m slack) of the
/// target's place from the range down to both spaces ([`crate::game::approach::Approach::ranged_over`], the spaces
/// [`ranged_spaces`] as `AttackStart` 0x00742FD0 gives them).
#[test]
fn a_ranged_reach_is_a_band_on_the_ground() {
    use crate::game::combat::melee_ring::within_band;
    /// Fixture: the weapon's range.
    const RANGE: f32 = 45.0;
    let in_band = |w: &World, tables: &dyn Data, a: u32, t: u32, range: f32| {
        let (here, there) = (w.place(a).unwrap().position, w.place(t).unwrap().position);
        within_band(here.xy(), there.xy(), range, ranged_spaces(w, tables, a, t))
    };
    // (case, the target's place, in reach)
    let cases = [
        ("2 m out", Vec3::new(2.0, 0.0, 0.0), true),
        ("45 m out, high above", Vec3::new(45.0, 0.0, 9.0), true),
        ("46 m out", Vec3::new(46.0, 0.0, 0.0), false),
        ("inside both spaces", Vec3::new(0.5, 0.0, 0.0), false),
    ];
    for (case, at, expected) in cases {
        let (mut w, _, a, t) = scripted(HIT, 0);
        w.place_mut(t).unwrap().position = at;
        let f = crate::scripting::delivery::functions(&mut w);
        assert_eq!(in_band(f.game.world, f.game.tables(), a, t, RANGE), expected, "{case}");
    }
    // A placeable's space is 0, whichever end it is.
    let (mut w, _, a, t) = scripted(HIT, 0);
    w.model_state_mut(t).unwrap().appearance = WOLF;
    let area = w.place(a).unwrap().area;
    let at = w.place(t).unwrap().position;
    let lever = w.add(ObjectType::Placeable, "l", "l", area, Vec3::new(at.x + 0.6, at.y, at.z));
    w.model_state_mut(lever).unwrap().appearance = WOLF;
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&WOLVES);
    assert!(
        in_band(f.game.world, f.game.tables(), lever, t, 10.0)
            && in_band(f.game.world, f.game.tables(), t, lever, 10.0)
    );
}

/// When a swing asks its striking reach, the attack command shall immediately answer true for a target no creature, or
/// one at most the melee reach plus 1 m away on the ground, a NaN distance in reach. [InStrikingReach 0x006A3DC0:
/// 0x006A3DCE, 0x006A3DE4, 0x006A3E26..0x006A3E5C]
#[test]
fn a_swings_striking_reach_is_the_melee_reach_and_a_metre_on_the_ground() {
    /// apr_base of PerSpace alone: the wolf 0.45, every other row 0.35; no ring offset.
    const WIDE: Tables = Tables {
        floats: &[
            (TABLE_APPEARANCE, "PerSpace", WOLF, 0.45),
            (TABLE_APPEARANCE, "PerSpace", ANY, 0.35),
        ],
        ..Tables::NONE
    };

    let within = 0.35 + 0.35 + MELEE_REACH + STRIKING_EXTRA;
    let beyond = f32::from_bits(within.to_bits() + 1);
    // (case, the target's appearance, its place, in reach)
    let cases = [
        ("2.8 m ahead", HUMAN, Vec3::new(2.8, 0.0, 0.0), true),
        ("2.85 m behind", HUMAN, Vec3::new(0.0, -2.85, 0.0), true),
        ("2.95 m ahead", HUMAN, Vec3::new(2.95, 0.0, 0.0), false),
        ("2.97 m on the diagonal", HUMAN, Vec3::new(-2.1, 2.1, 0.0), false),
        ("exactly the reach along x", HUMAN, Vec3::new(within, 0.0, 0.0), true),
        ("exactly the reach along y", HUMAN, Vec3::new(0.0, within, 0.0), true),
        ("a float past the reach", HUMAN, Vec3::new(beyond, 0.0, 0.0), false),
        ("30 m above", HUMAN, Vec3::new(2.8, 0.0, 30.0), true),
        ("30 m below", HUMAN, Vec3::new(2.8, 0.0, -30.0), true),
        ("3 m ahead, a metre down", HUMAN, Vec3::new(3.0, 0.0, -1.0), false),
        ("a wolf's wider space at 2.95 m", WOLF, Vec3::new(2.95, 0.0, 0.0), true),
        ("a NaN x", HUMAN, Vec3::new(f32::NAN, 0.0, 0.0), true),
        ("a NaN y", HUMAN, Vec3::new(0.0, f32::NAN, 0.0), true),
    ];
    for (case, appearance, at, expected) in cases {
        let (mut w, _, a, t) = scripted(HIT, 0);
        w.model_state_mut(t).unwrap().appearance = appearance;
        w.place_mut(t).unwrap().position = at;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&WIDE);
        assert_eq!(
            in_striking_reach(f.game.world, f.game.tables(), a, t),
            expected,
            "{case}"
        );
    }
    // The attacker's own space counts as the target's does.
    let (mut w, _, a, t) = scripted(HIT, 0);
    w.model_state_mut(t).unwrap().appearance = HUMAN;
    w.place_mut(t).unwrap().position = Vec3::new(2.95, 0.0, 0.0);
    w.model_state_mut(a).unwrap().appearance = WOLF;
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&WIDE);
    assert!(
        in_striking_reach(f.game.world, f.game.tables(), a, t),
        "a wolf's own space"
    );
    // A target that is no creature is in reach however far.
    let (mut w, _, a, _) = scripted(HIT, 0);
    let area = w.place(a).unwrap().area;
    let far = Vec3::new(500.0, -300.0, 40.0);
    let others: Vec<u32> = [ObjectType::Item, ObjectType::Trigger, ObjectType::Placeable]
        .into_iter()
        .map(|kind| w.add(kind, "o", "o", area, far))
        .collect();
    let f = crate::scripting::delivery::functions(&mut w);
    assert!(
        others
            .iter()
            .all(|&o| in_striking_reach(f.game.world, f.game.tables(), a, o))
    );
    // A wider band than the melee reach: 2.0 m out is within striking reach and out of InMeleeReach.
    let (mut w, _, a, t) = scripted(HIT, 0);
    let f = human_spaces(&mut w);
    assert!(in_striking_reach(f.game.world, f.game.tables(), a, t));
    assert!(!in_melee_reach(
        f.game.world,
        f.game.tables(),
        a,
        t,
        Vec2::new(2.0, 0.0)
    ));
}

/// When a swing asks its striking reach of a creature with melee rings, the attack command shall immediately measure to
/// the centre of its nearest usable ring, a ring closed all round passed over. [InStrikingReach 0x006A3DC0;
/// GetStrikePoint 0x006A4EA0; CreateMeleeRings 0x006AC39E]
#[test]
fn a_swings_striking_reach_is_measured_to_the_rings_centre() {
    /// The wolf 3.2 m along +x; its ring 0's centre 0.24 m along its facing (0.6 of its MeleeRingOffset 0.4); the reach
    /// 0.35 + 0.45 + 1.2 + 1.0 = 3.0.
    const AT: Vec3 = Vec3::new(3.2, 0.0, 0.0);
    let closed = TableRows::default()
        .float(ANY, "MeleeRingDisabledEnd", ANY, 360.0)
        .with(&WOLVES);
    // (case, the wolf's facing, every ring closed, in reach)
    let cases = [
        ("facing the attacker: 2.96 m", 90.0, false, true),
        ("facing away: 3.44 m", 270.0, false, false),
        ("every ring closed: its place, 3.2 m", 90.0, true, false),
    ];
    for (case, facing, all_closed, expected) in cases {
        let (mut w, _, a, t) = scripted(HIT, 0);
        w.model_state_mut(t).unwrap().appearance = WOLF;
        let o = w.place_mut(t).unwrap();
        o.position = AT;
        o.set_facing(facing);
        let mut f = crate::scripting::delivery::functions(&mut w);
        let data: &dyn Data = if all_closed { &closed } else { &WOLVES };
        f.game.tables = Some(data);
        create_melee_rings(f.game.world, f.game.tables(), t);
        assert_eq!(
            in_striking_reach(f.game.world, f.game.tables(), a, t),
            expected,
            "{case}"
        );
    }
}

/// While a ranged attacker's approach is in its band, the attack command shall at each update stop when it sees the
/// target, else shorten its range by a metre, until that would reach both spaces. [sub-action 15 0x007AA200; WithinBand
/// 0x007A3090; the move update 0x007A9130]
#[test]
fn a_ranged_approach_shortens_its_range_until_it_sees() {
    /// Fixture: both spaces.
    const SPACES: f32 = 0.75;
    // (case, in the band, sees, range before, (stops, range after, gives up))
    #[rustfmt::skip]
    const CASES: [(&str, bool, bool, f32, (bool, f32, bool)); 4] = [
        ("out of the band: nothing", false, false, 31.0, (false, 31.0, false)),
        ("in the band, unseen: a metre shorter", true, false, 31.0, (false, 30.0, false)),
        ("in the band, seen: it stops", true, true, 30.0, (true, 30.0, false)),
        ("a metre would reach the spaces: it gives up", true, false, 1.6, (false, 1.6, true)),
    ];
    for (case, within, sight, range, expected) in CASES {
        assert_eq!(ranged_run(within, sight, range, SPACES), expected, "{case}");
    }
}
