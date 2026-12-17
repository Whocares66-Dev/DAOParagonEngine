use super::clip_placement::{DEFAULT_PERCENTAGE, EPSILON, along_from};
use super::effects::{FACE_FLOAT0, FACE_POINT};
use super::*;
use crate::game::effects::{EffectData, TYPE_DEATH};
use crate::math::{Quat, Vec3};
use crate::scripting::value::OBJECT_INVALID;
use crate::tables::TABLE_EFFECTS;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// Fixture: how far along +x the target stands in the stand-off test.
const TARGET_X: f32 = 4.0;
/// Fixture: the two personal spaces' sum.
const SPACES: f32 = 1.0;
/// Fixture: how far in front of the target the table's spot is, and where a point lies.
const SPOT: f32 = 2.0;
/// Fixture: the share of the clip the table's row gives.
const ROW_SHARE: f32 = 0.5;
/// Fixture: where the attacker stands, on both axes, away from its target.
const FAR: f32 = 5.0;
/// Fixture: a point to face, along +x.
const POINT_X: f32 = 3.0;
/// Fixture: half a quarter turn, in quarter turns (a facing of 45 degrees).
const EIGHTH: f32 = 0.5;
/// Fixture: how close two floats of a test must be to be the same.
const TOLERANCE: f32 = 1e-5;

fn near(a: f32, b: f32) -> bool {
    (a - b).abs() <= TOLERANCE
}

/// An angle in degrees, in quarter turns, as `Vector3::ToAngle` (0x004EE570) gives it: by the exe's factor (the
/// double at 0x00AF0E50, a little over 180 / pi), so a quarter turn is 90.00008.
fn degrees(quarter_turns: f32) -> f32 {
    (f64::from(std::f32::consts::FRAC_PI_2 * quarter_turns) * crate::math::angle::DEGREES_PER_RADIAN) as f32
}

/// effects.gda's rows for the sync effects: each effect type's `Priority` and `Animation`.
const ROWS_INTS: &[(i32, &str, i32, i32)] = &[
    (TABLE_EFFECTS, "Priority", TYPE_GRABBED, 989),
    (TABLE_EFFECTS, "Priority", TYPE_GRABBING, 990),
    (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMED, 10),
    (TABLE_EFFECTS, "Priority", TYPE_OVERWHELMING, 10),
    (TABLE_EFFECTS, "Priority", 1014, 981),
    (TABLE_EFFECTS, "Animation", TYPE_GRABBED, 2012),
    (TABLE_EFFECTS, "Animation", TYPE_GRABBING, 2009),
    (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMED, 2055),
    (TABLE_EFFECTS, "Animation", TYPE_OVERWHELMING, 2019),
    (TABLE_EFFECTS, "Animation", 1014, 148),
];

/// [`ROWS_INTS`] and syncabilityanimations.gda's ogre grab and giant spider's overwhelm.
const ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: ROWS_INTS,
    floats: &[
        (TABLE_SYNC_ABILITIES, "Percentage", 90036, 0.001),
        (TABLE_SYNC_ABILITIES, "Distance", 90036, 2.33),
        (TABLE_SYNC_ABILITIES, "AngleATK", 90036, 1.75),
        (TABLE_SYNC_ABILITIES, "AngleTarg", 90036, -1.9),
        (TABLE_SYNC_ABILITIES, "Percentage", 90133, 0.1),
        (TABLE_SYNC_ABILITIES, "Distance", 90133, 2.1),
        (TABLE_SYNC_ABILITIES, "AngleATK", 90133, 0.0),
        (TABLE_SYNC_ABILITIES, "AngleTarg", 90133, 0.0),
    ],
    ..crate::test_support::Tables::NONE
};

/// Only [`ROWS_INTS`]: effects.gda's rows, no sync row.
const EFFECT_ROWS: crate::test_support::Tables = crate::test_support::Tables {
    ints: ROWS_INTS,
    ..crate::test_support::Tables::NONE
};

fn creature(world: &mut World, at: Vec3, facing: f32) -> u32 {
    let id = world.add(ObjectType::Creature, "c", "c", OBJECT_INVALID, at);
    world.place_mut(id).unwrap().set_facing(facing);
    id
}

/// A world of an ogre at the origin facing +y and a hero `hero_y` along +y.
fn ogre_and_hero(hero_y: f32) -> (World, u32, u32) {
    let mut w = World::default();
    let ogre = creature(&mut w, Vec3::ZERO, 0.0);
    let hero = creature(&mut w, Vec3::new(0.0, hero_y, 0.0), 0.0);
    (w, ogre, hero)
}

/// An effect as made (0x00A650C0): its animation (+0x34) and priority (+0x38) from effects.gda's row for its type.
fn effect(kind: i32, creator: u32, ability: i32, victim: u32) -> EffectData {
    EffectData {
        kind,
        creator,
        ability,
        animation: ROWS.m2da_int(TABLE_EFFECTS, "Animation", kind, "").unwrap_or(0),
        priority: ROWS.m2da_int(TABLE_EFFECTS, "Priority", kind, "").unwrap_or(0),
        script: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            objects: vec![OBJECT_INVALID, victim],
            ..crate::game::data_arrays::Lists::default()
        }),
        ..EffectData::default()
    }
}

#[test]
fn the_victim_is_placed_in_front_of_its_partner_and_an_effect_with_int_3_not_at_all() {
    let mut w = World::default();
    let spider = creature(&mut w, Vec3::new(10.0, 10.0, 1.0), 90.0);
    let hero = creature(&mut w, Vec3::new(8.0, 11.0, 1.0), 0.0);
    // Facing 90 is along -x (orientation (-sin a, cos a)).
    let p = placement(&w, &ROWS, hero, &effect(TYPE_OVERWHELMED, spider, 90133, hero)).unwrap();
    let at = p.position.unwrap();
    assert!((at.x - 7.9).abs() < 1e-4 && (at.y - 10.0).abs() < 1e-4);
    assert_eq!(at.z, 1.0);
    assert!((p.facing.unwrap() - -90.0).abs() < 1e-3);
    assert!((p.percentage - 0.1).abs() < 1e-6);
    // The overwhelmer's own effect carries DONT_INTERPOLATE: it stays where it is.
    let mut own = effect(TYPE_OVERWHELMING, spider, 90133, hero);
    own.engine.set_ints(vec![0, 0, 0, 1]);
    assert_eq!(placement(&w, &ROWS, spider, &own), None);
}

/// 0x007A5A30 turns the partner's orientation vector (+0x130) as it is held, by `RotateVector`: one of length 2
/// puts the victim at twice the row's distance, and its z carries.
#[test]
fn the_partners_orientation_vector_is_turned_as_it_is_held() {
    let (mut w, ogre, hero) = ogre_and_hero(2.0);
    let held = Vec3::new(0.0, 2.0, 0.5);
    w.place_mut(ogre).unwrap().orientation = held;
    let p = placement(&w, &ROWS, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
    let at = p.position.unwrap();
    let turned = Quat::from_yaw_pitch_roll(1.75, 0.0, 0.0).rotate(held) * 2.33;
    assert!((at - turned).length() < 1e-4, "{at:?}");
    assert!((at.z - 0.5 * 2.33).abs() < 1e-4, "{at:?}");
}

/// `Vector3::Normalized` of no difference is (1, 0, 0): a pull to the partner's own spot goes along +x.
#[test]
fn a_step_along_no_difference_goes_along_plus_x() {
    let at = Vec3::new(1.0, 2.0, 3.0);
    assert_eq!(along_from(at, at, 0.5), Vec3::new(1.5, 2.0, 3.0));
}

/// `ApplyAnimationPlacement` (0x007A3370): the lerp ends at `ftol(percentage x the clip's length)`, the product
/// truncated, never before 101 ms (0x65).
#[test]
fn the_lerp_ends_at_a_share_of_the_clip_and_never_before_101_ms() {
    assert_eq!(end_ms(0.25, 1367), 341);
    assert_eq!(end_ms(0.001, 1367), 101);
    assert_eq!(end_ms(0.1, 2000), 200);
}

/// A knockdown (effect 1014) through [`placement`]: with no distance its victim turns to face the knocker and is
/// not moved, over the record's 0.25 s; EFFECT_FLOAT_KNOCKBACK_DISTANCE (float 2) moves it that far back from the
/// knocker, and a negative one pulls it to that distance on the line between them; the knocker's own effect, with
/// no partner, places nothing.
#[test]
fn a_knockdown_turns_its_victim_to_the_knocker_and_its_distance_moves_it() {
    let mut w = World::default();
    let ogre = creature(&mut w, Vec3::new(0.0, 0.0, 0.0), 0.0);
    let hero = creature(&mut w, Vec3::new(0.0, 3.0, 0.0), 0.0);
    // No distance: turned to face the ogre (along -y, 180), not moved, over the record's 0.25 s.
    let mut knock = effect(1014, ogre, 90066, OBJECT_INVALID);
    let p = placement(&w, &ROWS, hero, &knock).unwrap();
    assert_eq!(p.position, None);
    assert!((p.facing.unwrap().abs() - 180.0).abs() < 1e-3);
    assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
    // EFFECT_FLOAT_KNOCKBACK_DISTANCE 2.0: 2 m back from the ogre, along +y.
    knock.engine.set_floats(vec![0.0, 0.0, 2.0]);
    let at = placement(&w, &ROWS, hero, &knock).unwrap().position.unwrap();
    assert!(at.x.abs() < 1e-4 && (at.y - 5.0).abs() < 1e-4);
    // The revenant's pull, -0.5: half a metre from it, on the line between them.
    knock.engine.set_floats(vec![0.0, 0.0, -0.5]);
    let at = placement(&w, &ROWS, hero, &knock).unwrap().position.unwrap();
    assert!(at.x.abs() < 1e-4 && (at.y - 0.5).abs() < 1e-4);
    // Its own effect with no partner places nothing.
    assert_eq!(placement(&w, &ROWS, ogre, &effect(1014, ogre, 0, OBJECT_INVALID)), None);
}

/// The placement `ComputeClipPlacement` (0x007A5A30) gives an interaction's clip (sub-action 53,
/// `InteractWithObject` 0x007A6EA0 through `PlayClipWithPlacement` 0x007A6C10; its record is the one
/// `DeathblowParams` zeroes, so no float 2, no point and no ground height): the sync row `row` of `table` (123 or
/// 124), the initiator being the record's byte +4. None where the actor is its own partner or the partner is gone,
/// as the exe's two flags stay clear (0x007A5AC3).
#[test]
fn an_interaction_clip_is_placed_by_the_partners_row_and_the_role() {
    const TABLE123: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[
            (123, "Percentage", 7, 0.5),
            (123, "Distance", 7, 1.0),
            (123, "AngleATK", 7, 0.0),
            (123, "AngleTarg", 7, 0.0),
        ],
        ..crate::test_support::Tables::NONE
    };
    let clip = |w: &World, actor: u32, partner: u32, row: i32| {
        compute_clip_placement(w, &TABLE123, actor, &ClipRequest::new(partner, true, 123, row))
    };
    let mut w = World::default();
    let placeable = creature(&mut w, Vec3::new(0.0, 0.0, 0.0), 0.0);
    let hero = creature(&mut w, Vec3::new(3.0, 3.0, 0.0), 0.0);
    // A row: one metre along the partner's facing (+y), facing back at it, over half the clip.
    let p = clip(&w, hero, placeable, 7).unwrap();
    let at = p.position.unwrap();
    assert!(at.x.abs() < 1e-4 && (at.y - 1.0).abs() < 1e-4);
    assert!((p.facing.unwrap().abs() - 180.0).abs() < 1e-3);
    assert_eq!(p.percentage, 0.5);
    // No row: only turned to face the partner, over the record's 0.25.
    let p = clip(&w, hero, placeable, 8).unwrap();
    assert_eq!((p.position, p.percentage), (None, DEFAULT_PERCENTAGE));
    // Its own partner, or one that is gone: nothing.
    assert_eq!(clip(&w, hero, hero, 7), None);
    assert_eq!(clip(&w, hero, 0x7ffe_0001, 7), None);
}

/// A deathblow's record (`DeathblowParams`, filled by `DeathblowStart` 0x0074632F-0x0074639D): no table, so the
/// attacker only turns to its target, and the float 2 (the negated personal spaces and 1.2) pulls it to that
/// distance from the target on the line between them, over 0.15 of the clip.
#[test]
fn a_deathblows_attacker_stands_off_its_target_on_the_line_between_them() {
    let mut w = World::default();
    let attacker = creature(&mut w, Vec3::ZERO, 0.0);
    let target = creature(&mut w, Vec3::new(TARGET_X, 0.0, 0.0), 0.0);
    let spaces = SPACES;
    let request = deathblow_request(target, 0, Some(1), spaces);
    assert_eq!(request.float2, -(spaces + DEATHBLOW_STAND_OFF));
    assert_eq!(request.percentage, DEATHBLOW_SLIDE_SHARE);
    assert!(request.initiator && request.table == 0);
    let p = compute_clip_placement(&w, &ROWS, attacker, &request).unwrap();
    let at = p.position.unwrap();
    assert!(
        near(at.x, TARGET_X - (spaces + DEATHBLOW_STAND_OFF)) && near(at.y, 0.0),
        "{at:?}"
    );
    assert!(near(p.facing.unwrap(), -degrees(1.0)), "faces +x: {:?}", p.facing);
    assert_eq!(p.percentage, DEATHBLOW_SLIDE_SHARE);
}

/// With a large creature's spot (a placement `p` above 0 and a target with an appearance) the record names table
/// `p + 0x75` and the target's appearance row, and no float 2 or share: the spot is the table row's, over its
/// `Percentage`.
#[test]
fn a_placed_deathblow_takes_the_large_creatures_spot_from_its_table() {
    const PLACEMENT: i32 = 1;
    const ROW: i32 = 1;
    // The table the placement names, at the target's row: the spot `SPOT` in front of the target, no turn.
    const LARGE: crate::test_support::Tables = crate::test_support::Tables {
        floats: &[
            (TABLE_LARGE_CREATURES_BASE + PLACEMENT, "Percentage", ROW, ROW_SHARE),
            (TABLE_LARGE_CREATURES_BASE + PLACEMENT, "Distance", ROW, SPOT),
            (
                TABLE_LARGE_CREATURES_BASE + PLACEMENT,
                crate::test_support::ANY_COLUMN,
                ROW,
                0.0,
            ),
        ],
        ..crate::test_support::Tables::NONE
    };
    let mut w = World::default();
    let attacker = creature(&mut w, Vec3::new(FAR, FAR, 0.0), 0.0);
    let target = creature(&mut w, Vec3::ZERO, 0.0);
    let request = deathblow_request(target, PLACEMENT, Some(ROW), SPACES);
    assert_eq!(
        (request.table, request.row, request.float2),
        (TABLE_LARGE_CREATURES_BASE + PLACEMENT, ROW, 0.0)
    );
    let p = compute_clip_placement(&w, &LARGE, attacker, &request).unwrap();
    let at = p.position.unwrap();
    assert!(near(at.x, 0.0) && near(at.y, SPOT), "{at:?}");
    assert_eq!(p.percentage, ROW_SHARE);
    // A target with no appearance leaves the table and the row zero (0x00746371-0x00746373).
    assert_eq!(deathblow_request(target, PLACEMENT, None, SPACES).table, 0);
}

/// The record's facing request (+0x30) turns the actor to float 0; its point (+0x31) skips the partner and turns it
/// to the point, or away and to |float 2| from it with a float 2 below 0.
#[test]
fn a_record_can_face_a_degree_or_a_point() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::ZERO, 0.0);
    let other = creature(&mut w, Vec3::new(FAR, FAR, 0.0), 0.0);
    let mut r = ClipRequest::new(other, false, 0, 0);
    r.face_float0 = true;
    r.float0 = degrees(EIGHTH);
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    assert_eq!((p.facing, p.position), (Some(r.float0), None));
    let mut r = ClipRequest::new(other, false, 0, 0);
    r.face_point = true;
    r.point = Vec3::new(POINT_X, 0.0, 0.0);
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    assert!(near(p.facing.unwrap(), -degrees(1.0)) && p.position.is_none());
    r.float2 = -1.0;
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    let at = p.position.unwrap();
    assert!(near(p.facing.unwrap(), degrees(1.0)), "away from the point");
    assert!(
        near(at.x, POINT_X - 1.0),
        "1 m from the point, on the actor's side: {at:?}"
    );
    // No partner, no flags: no placement.
    assert_eq!(
        compute_clip_placement(&w, &ROWS, actor, &ClipRequest::new(OBJECT_INVALID, false, 0, 0)),
        None
    );
}

/// `ExecuteEffect` (0x007AB171-0x007AB186): a sync effect shown binds its holder to the partner (its creator for a
/// victim); a plain one binds none.
#[test]
fn a_sync_effect_shown_binds_its_holder_to_its_partner() {
    const ABILITY: i32 = 1;

    // Every ability has a sync row.
    let every_row = crate::test_support::TableRows::default().with(&EFFECT_ROWS).float(
        TABLE_SYNC_ABILITIES,
        "Percentage",
        crate::test_support::ANY,
        1.0,
    );
    let mut w = World::default();
    let ogre = creature(&mut w, Vec3::ZERO, 0.0);
    let hero = creature(&mut w, Vec3::new(1.0, 0.0, 0.0), 0.0);
    let grabbed = effect(TYPE_GRABBED, ogre, ABILITY, hero);
    w.effects_mut(hero).unwrap().push(grabbed);
    sync_effect_shown(&mut w, &every_row, hero, TYPE_GRABBED);
    assert_eq!(w.sync_align(hero).unwrap().bound, Some(ogre));
    // An effect of an ability with no row is no sync effect.
    let plain = effect(TYPE_GRABBING, ogre, 0, hero);
    w.effects_mut(ogre).unwrap().push(plain);
    sync_effect_shown(&mut w, &ROWS, ogre, TYPE_GRABBING);
    assert!(w.sync_align(ogre).is_none());
}

/// `PlayEffectOneShotPlaced` (0x007A7290) at 0x007A72CE: the record of `SyncEffectPlacement` (0x007A6DA0) names
/// table 101 and the effect's ability as its row, and the holder's role (`IsHolderCreator`, 0x007A6DCB) picks the
/// row's angles; the ogre grab's row (AngleATK 1.75, AngleTarg -1.9, Distance 2.33, Percentage 0.001).
#[test]
fn play_effect_one_shot_placed_0x007a72ce_places_the_holder_by_its_sync_row_and_role() {
    let (w, ogre, hero) = ogre_and_hero(2.0);
    // The victim (not the maker): AngleATK from the ogre's facing, facing back plus AngleTarg.
    let victim = placement(&w, &ROWS, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
    let at = victim.position.unwrap();
    let a = 1.75f32.to_radians();
    assert!(near(at.x, -a.sin() * 2.33) && near(at.y, a.cos() * 2.33), "{at:?}");
    assert!((victim.facing.unwrap() - crate::game::commands::facing_from(180.0 - 1.9)).abs() < 1e-3);
    assert_eq!(victim.percentage, 0.001);
    // The maker, from the same row: -AngleTarg from the victim's facing, facing back plus AngleATK.
    let maker = placement(&w, &ROWS, ogre, &effect(TYPE_GRABBING, ogre, 90036, hero)).unwrap();
    let at = maker.position.unwrap();
    let a = 1.9f32.to_radians();
    assert!(
        near(at.x, -a.sin() * 2.33) && near(at.y, 2.0 + a.cos() * 2.33),
        "{at:?}"
    );
    assert!((maker.facing.unwrap() - crate::game::commands::facing_from(180.0 + 1.75)).abs() < 1e-3);
    // An ability of another row is placed by that row: the overwhelm's 0.1.
    assert_eq!(
        placement(&w, &ROWS, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero))
            .unwrap()
            .percentage,
        0.1
    );
}

/// With no sync row for the ability (`GetSyncPlacement` false in 0x007A5A30) the holder is only turned to its
/// partner, not moved, over the default share (the record's share 0 at 0x007A6DA0).
#[test]
fn play_effect_one_shot_placed_0x007a72ce_without_a_row_only_turns_to_the_partner() {
    let (w, ogre, hero) = ogre_and_hero(3.0);
    let p = placement(&w, &ROWS, hero, &effect(TYPE_GRABBED, ogre, 1, hero)).unwrap();
    assert_eq!(p.position, None);
    assert!(
        (p.facing.unwrap().abs() - 180.0).abs() < 1e-3,
        "faces the ogre, along -y: {p:?}"
    );
    assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
}

/// The effect's int 1, float 0, float 2 and vector 2 (0x007A6E24..0x007A6E6B): int 1 at 1 faces float 0, at 2 faces
/// vector 2 and skips the partner's row; float 2 above 0 moves the holder back along its facing.
#[test]
fn play_effect_one_shot_placed_0x007a6e24_faces_and_pushes_by_the_effects_own_values() {
    let (w, ogre, hero) = ogre_and_hero(2.0);
    // Facing float 0 replaces the row's facing; the row still places it.
    let mut e = effect(TYPE_GRABBED, ogre, 90036, hero);
    e.engine.set_ints(vec![0, FACE_FLOAT0]);
    e.engine.set_floats(vec![degrees(EIGHTH)]);
    let p = placement(&w, &ROWS, hero, &e).unwrap();
    assert_eq!(p.facing, Some(degrees(EIGHTH)));
    assert!(p.position.is_some());
    assert_eq!(p.percentage, 0.001);
    // Facing the point: the row is skipped, so not moved, over the default share.
    let mut e = effect(TYPE_GRABBED, ogre, 90036, hero);
    e.engine.set_ints(vec![0, FACE_POINT]);
    e.engine
        .set_vectors(vec![Vec3::ZERO, Vec3::ZERO, Vec3::new(POINT_X, 2.0, 0.0)]);
    let p = placement(&w, &ROWS, hero, &e).unwrap();
    assert!(near(p.facing.unwrap(), -degrees(1.0)), "faces +x: {p:?}");
    assert_eq!((p.position, p.percentage), (None, DEFAULT_PERCENTAGE));
    // Float 2 of 2.0 with no row: turned to the ogre (along -y), then 2 m back, along +y.
    let mut e = effect(TYPE_GRABBED, ogre, 1, hero);
    e.engine.set_floats(vec![0.0, 0.0, SPOT]);
    let at = placement(&w, &ROWS, hero, &e).unwrap().position.unwrap();
    assert!(near(at.x, 0.0) && near(at.y, 2.0 + SPOT), "{at:?}");
}

/// The maker's dwarf offset as its effect is shown ([`sync_effect_record`]), each row's doc its contract.
#[test]
fn sync_effect_record_sets_the_makers_dwarf_offset() {
    /// The table's offset for every row.
    const TABLE_OFFSET: f32 = 0.75;
    /// An offset the holder already holds.
    const HELD: f32 = 0.5;
    struct Case {
        case: &'static str,
        /// The holder made the effect (else its partner did).
        maker: bool,
        /// The partner is a creature (else a placeable); of the dwarf appearance or not.
        creature: bool,
        dwarf: bool,
        /// The offset the holder's record holds before; none for no record.
        held: Option<f32>,
        offset: Option<f32>,
    }
    let cases = [
        // The record's dwarf offset (0x007A6E05..0x007A6E1F): where the holder made the effect, the offset goes
        // back to 1.0 and the table's `DwarfOffset` (table 101, the ability's row) is taken for a dwarf partner;
        // where another creature made it, it is left.
        Case {
            case: "the maker of a grab on a human: back to 1.0, no table value",
            maker: true,
            creature: true,
            dwarf: false,
            held: Some(HELD),
            offset: Some(1.0),
        },
        Case {
            case: "the maker of a grab on a dwarf: the table's offset",
            maker: true,
            creature: true,
            dwarf: true,
            held: Some(HELD),
            offset: Some(TABLE_OFFSET),
        },
        Case {
            case: "the victim did not make its effect: its offset is left, its partner a dwarf",
            maker: false,
            creature: true,
            dwarf: true,
            held: Some(HELD),
            offset: Some(HELD),
        },
        // `SetDwarfOffsetFromTable` (0x007C1600, from 0x007A6E1F) finds the partner with `GetCreatureById`
        // (0x005D58C0): a placeable partner of appearance row 3 is no dwarf, so the maker's offset stays at the 1.0
        // its record was reset to.
        Case {
            case: "a placeable of the dwarf appearance is no dwarf",
            maker: true,
            creature: false,
            dwarf: true,
            held: Some(HELD),
            offset: Some(1.0),
        },
        // `SyncEffectPlacement` (0x007A6E0B..0x007A6E10): the 1.0 is stored only into a record the maker already
        // has, and `SetDwarfOffsetFromTable` (0x007C1600) makes none for a partner that is no dwarf, so a maker
        // with no record ends with none.
        Case {
            case: "a maker with no record, on a human",
            maker: true,
            creature: true,
            dwarf: false,
            held: None,
            offset: None,
        },
    ];
    let dwarf_rows = crate::test_support::TableRows::default().float(
        TABLE_SYNC_ABILITIES,
        crate::game::combat::deathblow::COLUMN_DWARF_OFFSET,
        crate::test_support::ANY,
        TABLE_OFFSET,
    );
    for case in cases {
        let mut w = World::default();
        let holder = creature(&mut w, Vec3::ZERO, 0.0);
        let at = Vec3::new(1.0, 0.0, 0.0);
        let partner = if case.creature {
            creature(&mut w, at, 0.0)
        } else {
            w.add(ObjectType::Placeable, "p", "p", OBJECT_INVALID, at)
        };
        if case.dwarf {
            w.model_state_mut(partner).unwrap().appearance = crate::game::combat::deathblow::DWARF_APPEARANCE;
        }
        let (kind, e) = if case.maker {
            (TYPE_GRABBING, effect(TYPE_GRABBING, holder, 1, partner))
        } else {
            (TYPE_GRABBED, effect(TYPE_GRABBED, partner, 1, holder))
        };
        *w.effects_mut(holder).unwrap() = vec![e].into();
        if let Some(held) = case.held {
            w.sync_align_mut(holder).unwrap().set_dwarf_offset(held);
        }
        sync_effect_record(&mut w, &dwarf_rows, holder, kind);
        let offset = w.sync_align(holder).and_then(|s| s.record()).map(|r| r.dwarf_offset);
        assert_eq!(offset, case.offset, "{}", case.case);
    }
}

/// The clip played is the effect's animation (+0x34, `Stub::GetDword_0x34` at 0x007A72DD): a sync death, which
/// `ExecuteEffect` (0x007AAC10) plays through 0x007A7290, shows its effect's animation and is placed against its
/// killer.
#[test]
fn play_effect_one_shot_placed_0x007a72dd_plays_the_effects_animation_placed() {
    /// A death clip's row.
    const DEATH_ROW: i32 = 7;
    let mut w = World::default();
    let killer = creature(&mut w, Vec3::ZERO, 0.0);
    let victim = creature(&mut w, Vec3::new(0.0, 3.0, 0.0), 0.0);
    let mut death = effect(TYPE_DEATH, killer, 0, OBJECT_INVALID);
    death.animation = DEATH_ROW;
    // Int 0 above 0 (a deathblow's) and script int 1 set: a sync death, its engine int 3 clear.
    death.script.set_ints(vec![1, 1]);
    w.effects_mut(victim).unwrap().push(death);
    assert_eq!(
        crate::game::effects::death::death_shown(&w, victim),
        Some((DEATH_ROW, true))
    );
    let p = crate::game::effects::death::death_placement(&w, &ROWS, victim).unwrap();
    assert!(
        (p.facing.unwrap().abs() - 180.0).abs() < 1e-3,
        "turned to the killer: {p:?}"
    );
    assert!(placed_clip_fades(&p));
}

/// `PlayClipTimed` (0x007A4D72..0x007A4D8D) fades the placed clip in at 3.0 from the share 0.01, at -1.0 below it:
/// the grab's 0.001 comes in at once, the overwhelm's 0.1 and the default 0.25 fade. The share is compared as a
/// double with the double 0.01 (`FCOMP double ptr [0x00B1B7D8]` at 0x007A4D75): the float nearest 0.01 lies under
/// it and does not fade, the next does.
#[test]
fn play_effect_one_shot_placed_0x007a4d83_fades_in_by_the_placements_share() {
    let share = |percentage| Placement {
        position: None,
        facing: None,
        percentage,
    };
    let nearest = PLACED_FADE_SHARE as f32;
    assert!(!placed_clip_fades(&share(nearest)));
    assert!(placed_clip_fades(&share(f32::from_bits(nearest.to_bits() + 1))));
    assert!(!placed_clip_fades(&share(nearest * 0.5)));
    let (w, ogre, hero) = ogre_and_hero(2.0);
    let grab = placement(&w, &ROWS, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
    assert!(!placed_clip_fades(&grab), "the grab's 0.001");
    let overwhelm = placement(&w, &ROWS, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero)).unwrap();
    assert!(placed_clip_fades(&overwhelm), "the overwhelm's 0.1");
    let plain = placement(&w, &ROWS, hero, &effect(TYPE_GRABBED, ogre, 1, hero)).unwrap();
    assert!(placed_clip_fades(&plain), "the default share");
}

/// `PlayClipTimed` (0x007A72E8) reads the record's share whether or not the record places the holder:
/// `ComputeClipPlacement` (0x007A5A30) stores the default share before it looks for a partner, so an effect with no
/// partner and nothing to face places nothing and still fades in at 3.0. One placed fades by its row's share. An
/// effect whose int 3 is set is not played through 0x007A7290 (0x007AB1BE, 0x006B924A).
#[test]
fn play_effect_one_shot_placed_0x007a72e8_fades_by_the_share_placed_or_not() {
    let (w, ogre, hero) = ogre_and_hero(2.0);
    // No partner: its creator is no object.
    let alone = effect(TYPE_GRABBED, OBJECT_INVALID, 90036, hero);
    assert_eq!(
        play_effect_one_shot_placed(&w, &ROWS, hero, &alone),
        Some(PlacedPlay {
            placement: None,
            fades: true
        })
    );
    // Placed by the grab's row: its 0.001 comes at once.
    let grabbed = effect(TYPE_GRABBED, ogre, 90036, hero);
    let play = play_effect_one_shot_placed(&w, &ROWS, hero, &grabbed).unwrap();
    assert_eq!(play.placement, placement(&w, &ROWS, hero, &grabbed));
    assert!(play.placement.is_some() && !play.fades);
    // By the overwhelm's: its 0.1 fades.
    let overwhelmed = effect(TYPE_OVERWHELMED, ogre, 90133, hero);
    let play = play_effect_one_shot_placed(&w, &ROWS, hero, &overwhelmed).unwrap();
    assert!(play.placement.is_some() && play.fades);
    // Int 3 set: not this function's play.
    let mut own = effect(TYPE_GRABBING, ogre, 90036, hero);
    own.engine.set_ints(vec![0, 0, 0, 1]);
    assert_eq!(play_effect_one_shot_placed(&w, &ROWS, ogre, &own), None);
}

/// `ApplyAnimationPlacement` (0x007A3370, from 0x007A4D6D): the root motion lerps to the placement over its share
/// of the clip, never less than 101 ms.
#[test]
fn play_effect_one_shot_placed_0x007a4d6d_lerps_over_the_placements_share_of_the_clip() {
    let (w, ogre, hero) = ogre_and_hero(2.0);
    let overwhelm = placement(&w, &ROWS, hero, &effect(TYPE_OVERWHELMED, ogre, 90133, hero)).unwrap();
    assert_eq!(end_ms(overwhelm.percentage, 2000), 200);
    let plain = placement(&w, &ROWS, hero, &effect(TYPE_GRABBED, ogre, 1, hero)).unwrap();
    assert_eq!(end_ms(plain.percentage, 2000), 500);
    let grab = placement(&w, &ROWS, hero, &effect(TYPE_GRABBED, ogre, 90036, hero)).unwrap();
    assert_eq!(end_ms(grab.percentage, 2000), 101);
}

/// A host whose ground lies at the height of a point's y (a slope), so a test can tell which x and y it was asked
/// at.
struct Slope;

impl Data for Slope {
    fn ground_height(&self, at: Vec3) -> Option<f32> {
        Some(at.y)
    }
}

/// 0x007A5A3B..0x007A5A6F: the request's share (+0x38) where it is above 0, else 0.25 (0x00AFF3E8).
#[test]
fn compute_clip_placement_takes_the_requests_share_above_0_else_the_default() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::ZERO, 0.0);
    let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
    r.face_float0 = true;
    for (asked, share) in [
        (ROW_SHARE, ROW_SHARE),
        (0.0, DEFAULT_PERCENTAGE),
        (-1.0, DEFAULT_PERCENTAGE),
    ] {
        r.percentage = asked;
        assert_eq!(
            compute_clip_placement(&w, &ROWS, actor, &r).unwrap().percentage,
            share,
            "{asked}"
        );
    }
}

/// 0x007A5CE4..0x007A5CED: facing float 0 (+0x30) wins over the point (+0x31): no turn to the point and no pull to
/// it.
#[test]
fn compute_clip_placement_faces_float_0_over_the_point() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::ZERO, 0.0);
    let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
    r.face_float0 = true;
    r.face_point = true;
    r.float0 = degrees(EIGHTH);
    r.point = Vec3::new(POINT_X, 0.0, 0.0);
    r.float2 = -1.0;
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    assert_eq!((p.facing, p.position), (Some(degrees(EIGHTH)), None));
}

/// 0x007A5D9E..0x007A5E44: a float 2 above 1e-6 with nothing else asked moves the actor that far back along its own
/// facing (UnitY turned by it), without turning it; one of 1e-6 itself does nothing.
#[test]
fn compute_clip_placement_pushes_back_along_the_actors_own_facing() {
    let mut w = World::default();
    // Facing 90 degrees is along -x.
    let actor = creature(&mut w, Vec3::new(0.0, 0.0, 1.0), 90.0);
    let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
    r.float2 = SPOT;
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    let at = p.position.unwrap();
    assert!(near(at.x, SPOT) && near(at.y, 0.0) && near(at.z, 1.0), "{at:?}");
    assert_eq!(p.facing, None);
    r.float2 = EPSILON;
    assert_eq!(compute_clip_placement(&w, &ROWS, actor, &r), None);
}

/// 0x007A5E48..0x007A5E6A: the ground byte (+0x10) puts the placement's z on the ground under its final x and y,
/// after the push, and moves the actor even where nothing else does; a host with no ground leaves z and still moves
/// it.
#[test]
fn compute_clip_placement_puts_the_actor_on_the_ground_last() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::new(0.0, FAR, 1.0), 0.0);
    let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
    r.ground_height = true;
    let p = compute_clip_placement(&w, &Slope, actor, &r).unwrap();
    assert_eq!(p.position, Some(Vec3::new(0.0, FAR, FAR)));
    assert_eq!((p.facing, p.percentage), (None, DEFAULT_PERCENTAGE));
    // Pushed back along +y's opposite first, then put on the ground there.
    r.float2 = SPOT;
    let at = compute_clip_placement(&w, &Slope, actor, &r).unwrap().position.unwrap();
    assert!(near(at.y, FAR - SPOT) && near(at.z, FAR - SPOT), "{at:?}");
    // No ground: z as it was, moved still.
    r.float2 = 0.0;
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    assert_eq!(p.position, Some(Vec3::new(0.0, FAR, 1.0)));
    // The byte clear (`JZ` at 0x007A5E4C): `GetGroundHeight` is skipped and byte 1 stays clear.
    r.ground_height = false;
    assert_eq!(compute_clip_placement(&w, &Slope, actor, &r), None);
}

/// Every `PlayClipOnce` fades in (`PlayClipTimed` 0x007A4D83 at blend 3.0, never -1.0): with no sync row its share
/// is the default, at least [`PLACED_FADE_SHARE`], with or without a partner, placed or not. Each row's doc is its
/// own contract, held for either role.
#[test]
fn play_clip_once_places_by_its_partner_and_ground_byte_and_always_fades_in() {
    struct Case {
        case: &'static str,
        partner: bool,
        ground: bool,
        /// Put on the ground under its own x and y (else not moved).
        grounded: bool,
        /// Turned to its partner (else not turned).
        turned: bool,
    }
    let cases = [
        // `PlayClipOnce` 0x007A5F1C (its sixth argument, 1 at 0x007AB76E) with no partner (-1 at 0x007AB772): the
        // end clip's holder is put on the ground under its own x and y, not turned, at the default share.
        Case {
            case: "an end clip's holder",
            partner: false,
            ground: true,
            grounded: true,
            turned: false,
        },
        // `PlayClipOnce` with no partner and the ground byte clear places nothing, and the clip still fades in: the
        // share `ComputeClipPlacement` writes is the default 0.25 (`PlayClipTimed` 0x007A4D83 then blends at 3.0).
        Case {
            case: "nothing asked",
            partner: false,
            ground: false,
            grounded: false,
            turned: false,
        },
        // `PlayClipOnce` with a partner (the INSTANT effect's call, 0x007AB605: object 1, not initiator, no
        // ground): table and row 0 (0x007A5F05, 0x007A5F09), so no sync row: the actor only turns to its partner,
        // is not moved, at the default share.
        Case {
            case: "a partner",
            partner: true,
            ground: false,
            grounded: false,
            turned: true,
        },
        // `PlayClipOnce` with a partner and the ground byte (+0x10, 0x007A5F1C): the actor turns to its partner (no
        // sync row: table 0 at 0x007A5F05) and is put on the ground under its own place (`ComputeClipPlacement`
        // 0x007A5E62, after the turn), whichever its role (+4, 0x007A5ED8), at the default share.
        Case {
            case: "a partner and the ground",
            partner: true,
            ground: true,
            grounded: true,
            turned: true,
        },
    ];
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::new(1.0, FAR, 1.0), 0.0);
    let partner = creature(&mut w, Vec3::new(1.0 + POINT_X, FAR, 1.0), 0.0);
    for case in cases {
        for initiator in [false, true] {
            let with = if case.partner { partner } else { OBJECT_INVALID };
            let once = play_clip_once(&w, &Slope, actor, with, initiator, case.ground);
            assert!(once.fades, "{} {initiator}", case.case);
            if !case.grounded && !case.turned {
                assert_eq!(once.placement, None, "{} {initiator}: no placement at all", case.case);
            }
            let Some(p) = once.placement else {
                assert!(!case.grounded && !case.turned, "{} {initiator}", case.case);
                continue;
            };
            assert!(placed_clip_fades(&p));
            assert_eq!(p.percentage, DEFAULT_PERCENTAGE, "{}", case.case);
            let grounded = case.grounded.then_some(Vec3::new(1.0, FAR, FAR));
            assert_eq!(p.position, grounded, "{} {initiator}", case.case);
            match (p.facing, case.turned) {
                (Some(f), true) => assert!(near(f, Vec3::new(POINT_X, 0.0, 0.0).to_angle()), "{}", case.case),
                (f, turned) => assert_eq!((f, turned), (None, false), "{} {initiator}", case.case),
            }
        }
    }
}

/// `PlayClipOnce` with a partner (the INSTANT effect's call, 0x007AB605: object 1, not initiator, no ground): table
/// and row 0 (0x007A5F05, 0x007A5F09), so no sync row: the actor only turns to its partner, is not moved, at the
/// default share.
#[test]
fn play_clip_once_with_a_partner_only_turns_to_it() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::ZERO, 0.0);
    let partner = creature(&mut w, Vec3::new(POINT_X, 0.0, 0.0), 0.0);
    let once = play_clip_once(&w, &ROWS, actor, partner, false, false);
    let p = once.placement.unwrap();
    assert_eq!(p.position, None);
    assert!(
        near(p.facing.unwrap(), Vec3::new(POINT_X, 0.0, 0.0).to_angle()),
        "{p:?}"
    );
    assert_eq!(p.percentage, DEFAULT_PERCENTAGE);
    assert!(once.fades);
}

/// `PlayClipOnce`'s record holds no float 2, float 0 nor point (0x007A5EB6..0x007A5F28): an effect the actor stands
/// under with a knockback distance and a facing asked neither moves nor turns it.
#[test]
fn play_clip_once_reads_no_effects_distance_or_facing() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::new(0.0, FAR, 1.0), 0.0);
    let mut e = effect(1014, actor, 1, OBJECT_INVALID);
    e.engine.set_floats(vec![degrees(EIGHTH), 0.0, SPOT]);
    e.engine.set_ints(vec![0, FACE_FLOAT0]);
    w.effects_mut(actor).unwrap().push(e);
    assert_eq!(
        play_clip_once(&w, &ROWS, actor, OBJECT_INVALID, false, false).placement,
        None
    );
    let p = play_clip_once(&w, &ROWS, actor, OBJECT_INVALID, false, true)
        .placement
        .unwrap();
    assert_eq!((p.position, p.facing), (Some(Vec3::new(0.0, FAR, 1.0)), None));
}

/// `SyncEffectPlacement` (0x007A6DBE) zeroes the record's ground byte: a pushed holder keeps its own z, whatever
/// the ground.
#[test]
fn sync_effect_placement_asks_no_ground_height() {
    let mut w = World::default();
    let ogre = creature(&mut w, Vec3::ZERO, 0.0);
    let hero = creature(&mut w, Vec3::new(0.0, FAR, 1.0), 0.0);
    let mut e = effect(TYPE_GRABBED, ogre, 1, hero);
    e.engine.set_floats(vec![0.0, 0.0, SPOT]);
    let at = placement(&w, &Slope, hero, &e).unwrap().position.unwrap();
    assert!(near(at.y, FAR + SPOT) && at.z == 1.0, "{at:?}");
}

/// `SyncEffectPlacement` (0x007A6E38..0x007A6E47): the record's byte +0x30 is `GetInteger(1) == 1`, so only an int
/// 1 of 1 turns the holder to the effect's float 0; with any other value it turns to its partner.
#[test]
fn sync_effect_placement_faces_float_0_only_where_int_1_is_1() {
    let (w, ogre, hero) = ogre_and_hero(2.0);
    let facing = |int1: i32| {
        let mut e = effect(TYPE_GRABBED, ogre, 1, hero);
        e.engine.set_ints(vec![0, int1]);
        e.engine.set_floats(vec![degrees(EIGHTH)]);
        placement(&w, &ROWS, hero, &e).unwrap().facing.unwrap()
    };
    assert_eq!(facing(FACE_FLOAT0), degrees(EIGHTH));
    for other in [0, 3, -1] {
        assert!(
            (facing(other).abs() - 180.0).abs() < 1e-3,
            "int 1 of {other} faces the ogre, along -y"
        );
    }
}

/// `SyncEffectPlacement` (0x007A6E58..0x007A6E7D): the record's byte +0x31 is `GetInteger(1) == 2` and its point
/// the effect's vector 2, so only an int 1 of 2 turns the holder to the point; with any other value it turns to its
/// partner.
#[test]
fn sync_effect_placement_faces_the_point_only_where_int_1_is_2() {
    let (w, ogre, hero) = ogre_and_hero(2.0);
    let facing = |int1: i32| {
        let mut e = effect(TYPE_GRABBED, ogre, 1, hero);
        e.engine.set_ints(vec![0, int1]);
        e.engine
            .set_vectors(vec![Vec3::ZERO, Vec3::ZERO, Vec3::new(POINT_X, 2.0, 0.0)]);
        placement(&w, &ROWS, hero, &e).unwrap().facing.unwrap()
    };
    assert!(near(facing(FACE_POINT), -degrees(1.0)), "faces the point, along +x");
    for other in [0, 3, -1] {
        assert!(
            (facing(other).abs() - 180.0).abs() < 1e-3,
            "int 1 of {other} faces the ogre, along -y"
        );
    }
}

/// 0x007A5ACB: a partner with the point to face skips the partner's step, so the partner neither turns nor pulls
/// the actor.
#[test]
fn compute_clip_placement_skips_the_partner_where_a_point_is_faced() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::ZERO, 0.0);
    let other = creature(&mut w, Vec3::new(0.0, FAR, 0.0), 0.0);
    let mut r = ClipRequest::new(other, false, 0, 0);
    r.face_point = true;
    r.point = Vec3::new(POINT_X, 0.0, 0.0);
    r.float2 = -1.0;
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    let at = p.position.unwrap();
    assert!(near(p.facing.unwrap(), degrees(1.0)), "away from the point: {p:?}");
    assert!(near(at.x, POINT_X - 1.0) && near(at.y, 0.0), "{at:?}");
}

/// 0x007A5A64..0x007A5A6C, 0x007A5A9F, 0x007A5AC3: both flags start clear, and a partner that is the actor itself
/// or is no object sets neither; nor does a float 2 within 1e-6 of 0 (0x007A5C8A, 0x007A5DAC).
#[test]
fn compute_clip_placement_places_nothing_where_nothing_is_asked() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::ZERO, 0.0);
    let mut r = ClipRequest::new(OBJECT_INVALID, false, 0, 0);
    assert_eq!(compute_clip_placement(&w, &ROWS, actor, &r), None);
    r.float2 = -EPSILON;
    assert_eq!(compute_clip_placement(&w, &ROWS, actor, &r), None);
    // Its own partner, with a pull that a partner would take.
    r.partner = actor;
    r.float2 = -1.0;
    assert_eq!(compute_clip_placement(&w, &ROWS, actor, &r), None);
}

/// 0x007A5C7C..0x007A5CE0: with a partner taken, a float 2 below -1e-6 puts the actor |float 2| from the partner on
/// the line from the place it has by then (the row's spot where the row gave one, 0x007A5C8C reading the record's
/// +0x10) to the partner; one of -1e-6 itself leaves it only turned.
#[test]
fn compute_clip_placement_pulls_to_the_partner_only_below_minus_epsilon() {
    let mut w = World::default();
    let actor = creature(&mut w, Vec3::ZERO, 0.0);
    let other = creature(&mut w, Vec3::new(0.0, FAR, 0.0), 0.0);
    // No row: from where the actor stands.
    let mut r = ClipRequest::new(other, false, 0, 0);
    r.float2 = -1.0;
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    let at = p.position.unwrap();
    assert!(near(at.x, 0.0) && near(at.y, FAR - 1.0), "{at:?}");
    assert!(near(p.facing.unwrap(), 0.0), "faces the partner, along +y: {p:?}");
    r.float2 = -EPSILON;
    let p = compute_clip_placement(&w, &ROWS, actor, &r).unwrap();
    assert!(p.position.is_none() && p.facing.is_some(), "{p:?}");
    // A row (the fixture's 90133: 2.1 along the partner's +y, no angles) puts the actor past the partner first, so
    // the pull leaves it 1 m past it, not 1 m short.
    let mut r = ClipRequest::new(other, false, TABLE_SYNC_ABILITIES, 90133);
    r.float2 = -1.0;
    let at = compute_clip_placement(&w, &ROWS, actor, &r).unwrap().position.unwrap();
    assert!(near(at.x, 0.0) && near(at.y, FAR + 1.0), "{at:?}");
}

/// Fixture: the sync placement table and row of the `GetSyncPlacement` tests.
const SYNC_TABLE: i32 = crate::tables::syncplaceableanimations::ID;
const SYNC_ROW: i32 = 7;
/// Fixture: the row's AngleATK and AngleTarg, degrees, and its Distance.
const ATK: f32 = 90.0;
const TARG: f32 = 30.0;
const DISTANCE: f32 = 2.0;

/// One row of one sync placement table, each column present or not.
fn sync_table(
    percentage: Option<f32>,
    angle_atk: Option<f32>,
    angle_targ: Option<f32>,
    distance: Option<f32>,
) -> crate::test_support::TableRows {
    let mut table = crate::test_support::TableRows::default();
    for (column, value) in [
        ("Percentage", percentage),
        ("AngleATK", angle_atk),
        ("AngleTarg", angle_targ),
        ("Distance", distance),
    ] {
        if let Some(value) = value {
            table = table.float(SYNC_TABLE, column, SYNC_ROW, value);
        }
    }
    table
}

/// [`sync_table`] with every column present.
fn full_table(percentage: f32) -> crate::test_support::TableRows {
    sync_table(Some(percentage), Some(ATK), Some(TARG), Some(DISTANCE))
}

/// A partner at the origin facing 0 (orientation +y), an actor at (3, 3) asking for `table`'s `SYNC_ROW`.
fn sync_placed(data: &dyn Data, initiator: bool, table: i32) -> Placement {
    let mut w = World::default();
    let partner = creature(&mut w, Vec3::ZERO, 0.0);
    let actor = creature(&mut w, Vec3::new(3.0, 3.0, 0.0), 0.0);
    compute_clip_placement(&w, data, actor, &ClipRequest::new(partner, initiator, table, SYNC_ROW)).unwrap()
}

/// What a false answer leaves the caller: only turned to the partner (from (3, 3) toward the origin), unmoved, over
/// the default share.
fn assert_no_row(p: &Placement) {
    assert_eq!(p.position, None, "{p:?}");
    assert_eq!(p.percentage, DEFAULT_PERCENTAGE, "{p:?}");
    assert!(near(p.facing.unwrap(), Vec3::new(-3.0, -3.0, 0.0).to_angle()), "{p:?}");
}

/// The facing the row gives: the partner's orientation (+0x130, as `sync_placed`'s partner holds it, its x the sign
/// `FromAngle` of 0 gives) reversed, turned by `then` degrees.
fn back_turned(then: f32) -> f32 {
    let mut w = World::default();
    let partner = creature(&mut w, Vec3::ZERO, 0.0);
    let held = w.place(partner).unwrap().orientation;
    crate::game::commands::facing_from((-held).to_angle() + then)
}

/// 0x005CA7CB: `FindTable` answering null returns false with no column read and no output written.
#[test]
fn get_sync_placement_without_the_table_answers_false() {
    assert_no_row(&sync_placed(&full_table(ROW_SHARE), false, SYNC_TABLE + 1));
}

/// 0x005CA7EE: a row whose Percentage cannot be read answers false, whatever its other columns hold.
#[test]
fn get_sync_placement_without_a_percentage_answers_false() {
    let data = sync_table(None, Some(ATK), Some(TARG), Some(DISTANCE));
    assert_no_row(&sync_placed(&data, false, SYNC_TABLE));
    assert_no_row(&sync_placed(&data, true, SYNC_TABLE));
}

/// 0x005CA7F0..0x005CA7FF: a Percentage of 0, below 0 or NaN answers false (FCOM, TEST AH 0x41), the row as if
/// absent.
#[test]
fn get_sync_placement_answers_false_unless_the_percentage_is_above_0() {
    for pct in [0.0, -0.0, -1.0, f32::NAN] {
        assert_no_row(&sync_placed(&full_table(pct), false, SYNC_TABLE));
    }
    // The least above 0 is a row.
    let tiny = f32::MIN_POSITIVE;
    assert_eq!(sync_placed(&full_table(tiny), false, SYNC_TABLE).percentage, tiny);
}

/// 0x005CA807: a Percentage above 0 is written out and answers true: the clip is placed over that share.
#[test]
fn get_sync_placement_writes_a_percentage_above_0() {
    let p = sync_placed(&full_table(ROW_SHARE), false, SYNC_TABLE);
    assert_eq!(p.percentage, ROW_SHARE);
    assert!(p.position.is_some() && p.facing.is_some(), "{p:?}");
}

/// 0x005CA819, 0x005CA82D, 0x005CA841: AngleATK goes to the 4th argument, AngleTarg to the 5th and Distance to the
/// 6th, as `ComputeClipPlacement` uses them: the other one turns by +AngleATK and faces back plus AngleTarg, the
/// initiator turns by -AngleTarg and faces back plus AngleATK, both `Distance` from the partner.
#[test]
fn get_sync_placement_reads_angle_atk_angle_targ_and_distance_into_their_own_outputs() {
    let data = full_table(ROW_SHARE);
    // +90 from +y is -x.
    let p = sync_placed(&data, false, SYNC_TABLE);
    let at = p.position.unwrap();
    assert!(near(at.x, -DISTANCE) && near(at.y, 0.0), "{at:?}");
    assert!(near(p.facing.unwrap(), back_turned(TARG)), "{p:?}");
    // -30 from +y is (sin 30, cos 30).
    let p = sync_placed(&data, true, SYNC_TABLE);
    let at = p.position.unwrap();
    let a = TARG.to_radians();
    assert!(
        near(at.x, a.sin() * DISTANCE) && near(at.y, a.cos() * DISTANCE),
        "{at:?}"
    );
    assert!(near(p.facing.unwrap(), back_turned(ATK)), "{p:?}");
}

/// 0x005CA819..0x005CA841: a column after Percentage that cannot be read leaves its output as the caller set it,
/// which `ComputeClipPlacement` sets to 0: the row still answers true and places the actor.
#[test]
fn get_sync_placement_leaves_an_unread_column_at_the_callers_zero() {
    // No Distance: at the partner's own place, still turned by the row.
    let p = sync_placed(
        &sync_table(Some(ROW_SHARE), Some(ATK), Some(TARG), None),
        false,
        SYNC_TABLE,
    );
    assert_eq!(p.position, Some(Vec3::ZERO));
    assert!(near(p.facing.unwrap(), back_turned(TARG)), "{p:?}");
    assert_eq!(p.percentage, ROW_SHARE);
    // No AngleATK: the other one straight along +y, the initiator facing straight back.
    let no_atk = sync_table(Some(ROW_SHARE), None, Some(TARG), Some(DISTANCE));
    let at = sync_placed(&no_atk, false, SYNC_TABLE).position.unwrap();
    assert!(near(at.x, 0.0) && near(at.y, DISTANCE), "{at:?}");
    assert!(near(
        sync_placed(&no_atk, true, SYNC_TABLE).facing.unwrap(),
        back_turned(0.0)
    ));
    // No AngleTarg: the other one facing straight back, the initiator straight along +y.
    let no_targ = sync_table(Some(ROW_SHARE), Some(ATK), None, Some(DISTANCE));
    assert!(near(
        sync_placed(&no_targ, false, SYNC_TABLE).facing.unwrap(),
        back_turned(0.0)
    ));
    let at = sync_placed(&no_targ, true, SYNC_TABLE).position.unwrap();
    assert!(near(at.x, 0.0) && near(at.y, DISTANCE), "{at:?}");
}

/// `ComputeSyncPlacement`'s caller (0x005CA860) reads table 123 through it: a row only where Percentage is above 0,
/// its columns each in their own field.
#[test]
fn get_sync_placement_gates_the_interaction_row_on_its_percentage() {
    use crate::game::commands::interact::{SyncPlacement, sync_placement};
    assert_eq!(
        sync_placement(&full_table(ROW_SHARE), SYNC_ROW),
        Some(SyncPlacement {
            angle_atk: ATK,
            angle_targ: TARG,
            distance: DISTANCE,
        })
    );
    for pct in [0.0, -1.0, f32::NAN] {
        assert_eq!(sync_placement(&full_table(pct), SYNC_ROW), None);
    }
    let none = sync_table(None, Some(ATK), Some(TARG), Some(DISTANCE));
    assert_eq!(sync_placement(&none, SYNC_ROW), None);
}

/// ExecuteEffect 0x007AAC10 keeps the pair on sub-action 51 even after the displayed effect was removed.
#[test]
fn replacing_a_sync_pose_releases_both_halves() {
    use crate::game::Game;
    use crate::game::effects::animation::{begin_execute_effect, show_top_effect};
    let (mut w, ogre, hero) = ogre_and_hero(1.0);
    let rows =
        crate::test_support::TableRows::default()
            .with(&EFFECT_ROWS)
            .float(TABLE_SYNC_ABILITIES, "Percentage", 1, 1.0);
    w.effects_mut(hero).unwrap().push(effect(TYPE_GRABBED, ogre, 1, hero));
    w.effects_mut(ogre).unwrap().push(effect(TYPE_GRABBING, ogre, 1, hero));
    for id in [hero, ogre] {
        w.orders_mut(id)
            .unwrap()
            .commands
            .push_back(crate::game::commands::CommandData {
                kind: crate::game::commands::EXECUTE_EFFECT,
                ..Default::default()
            });
        assert!(begin_execute_effect(&mut w, id));
        show_top_effect(&mut Game::new(&mut w, &rows, None), id);
    }
    assert_eq!(w.sync_align(hero).unwrap().bound, Some(ogre));
    let r = w.sync_align_mut(hero).unwrap().record_mut();
    r.creature = Some(ogre);
    r.a = Some(3);
    r.b = Some(1);
    r.rate = 4.0;
    *w.effects_mut(hero).unwrap() = vec![effect(TYPE_OVERWHELMED, ogre, 0, hero)].into();
    show_top_effect(&mut Game::new(&mut w, &rows, None), hero);
    assert_eq!(w.sync_align(hero).unwrap().bound, None);
    assert_eq!(w.sync_align(ogre).unwrap().bound, None);
    assert_eq!(w.sync_align(hero).unwrap().record().unwrap().rate, -10.0);
    assert!(w.effects(ogre).unwrap().valid().next().is_none());
}
