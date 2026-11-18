//! The attack's requirements: the line of sight an attack and an aim ask, the ray it casts and what a hit on it does
//! (`Combat::LineOfSight` 0x0067C750, `Combat::LineOfSightToPoint` 0x0067C700, `CCArea::LineOfSightRaised` 0x0067C610,
//! `CCArea::LineOfSight` 0x0067C3F0, `CCPlaceable::BlocksSight` 0x0067A670, `HasLosMask` 0x0074D250,
//! `CCPlaceable::GetStrikePoint` 0x0074D580, `CCCombatData::RangedSightOffset` 0x007C3680).

use super::*;
use crate::game::combat::attack::line_of_sight::{
    CREATURE_SIGHT_MASK, DEFAULT_HEAD, NO_IGNORE, PLACEABLE_SIGHT_MASK, PLC_AT_DEST_AREA_TAG, RAISED_END_REACH,
    SIGHT_BLOCKING_BASE_TYPE, SIGHT_BLOCKING_DOOR, attack_sight_ray, head_height, line_of_sight_passes,
    line_of_sight_raised, placeable_blocks_sight, placeable_strike_point, point_sight_ray, ranged_sight_offset,
    sight_ray,
};
use crate::game::combat::attack::tests_support::PLAIN;
use crate::game::combat::combat_data::DrawnHand;
use crate::game::combat::perception::EYE_HEIGHT;
use crate::game::items::{ItemData, ItemTemplate, SLOT_MAIN};
use crate::game::swing::aim_wait_failure;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::CHECK_LINE_OF_SIGHT_OBJECT;
use crate::scripting::value::OBJECT_INVALID;
use crate::test_support::{call, creature, world};
use crate::world::World;
use crate::world::doors;
use crate::world::state::object::ObjectType;

/// [`PLAIN`]'s base items: a bow, a staff and a sword; and the humanoid's appearance row.
const BOW: i32 = 10;
const STAFF: i32 = 12;
const SWORD: i32 = 13;
const HUMANOID: i32 = 1;
/// The offsets of a drawn bow's and a drawn staff's sight (the floats at 0x00B225D8 and 0x00AE7104).
const BOW_OFFSET: f32 = 0.35;
const STAFF_OFFSET: f32 = 0.5;
/// Fixture: the float tolerance of a ray's ends.
const TOLERANCE: f32 = 1e-5;

fn close(a: Vec3, b: Vec3) -> bool {
    let d = a - b;
    d.x.abs() < TOLERANCE && d.y.abs() < TOLERANCE && d.z.abs() < TOLERANCE
}

/// `c`'s weapons drawn in both hands.
fn draw(w: &mut World, c: u32) {
    w.get_mut(c)
        .unwrap()
        .creature
        .combat
        .set_weapons_drawn(true, DrawnHand::Both);
}

/// A door at `at` (BaseType 1), its local `PLC_AT_DEST_AREA_TAG` set to `tag` where given.
fn door(w: &mut World, area: u32, at: Vec3, tag: Option<&str>) -> u32 {
    let d = w.add(ObjectType::Placeable, "door", "door", area, at);
    let o = w.get_mut(d).unwrap();
    o.state.insert("base_type", SIGHT_BLOCKING_DOOR);
    if let Some(tag) = tag {
        o.locals.strings.insert(PLC_AT_DEST_AREA_TAG.into(), tag.into());
    }
    d
}

/// When an attack's sight is asked, the creature shall immediately shift it right by 0.35 for a drawn bow in the active
/// main hand, 0.5 for a drawn staff, and 0 for anything else. [RangedSightOffset 0x007C3680: 0x007C368D, 0x007C369D,
/// 0x007C36A4, 0x007C36AD..0x007C36CD]
#[test]
fn a_drawn_bow_or_staff_shifts_the_sight_to_the_right() {
    /// Where the case's weapon is.
    #[derive(Clone, Copy, Debug)]
    enum Held {
        Active(Option<i32>),
        InactiveBowActiveSword,
    }
    // (case, held, drawn, the offset)
    const CASES: [(&str, Held, bool, f32); 8] = [
        ("a drawn bow", Held::Active(Some(BOW)), true, BOW_OFFSET),
        ("a drawn staff", Held::Active(Some(STAFF)), true, STAFF_OFFSET),
        ("a sheathed bow", Held::Active(Some(BOW)), false, 0.0),
        ("a sheathed staff", Held::Active(Some(STAFF)), false, 0.0),
        ("a drawn empty hand", Held::Active(None), true, 0.0),
        ("a drawn sword", Held::Active(Some(SWORD)), true, 0.0),
        ("a bow in the inactive set", Held::InactiveBowActiveSword, true, 0.0),
        ("a sheathed empty hand", Held::Active(None), false, 0.0),
    ];
    for (case, held, drawn, offset) in CASES {
        let (mut w, area) = world();
        let c = match held {
            Held::Active(item) => armed(&mut w, area, HUMANOID, item),
            Held::InactiveBowActiveSword => {
                let c = armed(&mut w, area, HUMANOID, Some(SWORD));
                let bow = w.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
                w.get_mut(bow).unwrap().item = Some(ItemData::of(&ItemTemplate {
                    base_item: BOW,
                    stack: 1,
                    ..Default::default()
                }));
                w.get_mut(c).unwrap().weapon_sets.insert((1, SLOT_MAIN), bow);
                c
            }
        };
        if drawn {
            draw(&mut w, c);
        }
        let mut f = Functions::new(&mut w);
        f.data = Some(&PLAIN);
        assert_eq!(ranged_sight_offset(&f, c), offset, "{case}");
    }
}

/// When an attack's sight at a creature is asked, the attack shall immediately cast a ray under mask 0x24 from the
/// attacker's head, shifted right by its offset, to the target's head. [LineOfSight 0x0067C750: 0x0067C77D, 0x0067C7B1,
/// 0x0067C7D7..0x0067C827, 0x0067C88C, 0x0067C896, 0x0067C89A, 0x0067C8AC]
#[test]
fn an_attacks_sight_at_a_creature_runs_head_to_head_under_0x24() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 2.0));
    w.get_mut(me).unwrap().creature.head = Some(2.4);
    let ogre = creature(&mut w, area, 1, Vec3::new(0.0, 4.0, 1.0));
    w.get_mut(ogre).unwrap().creature.head = Some(3.0);
    let ray = attack_sight_ray(&Functions::new(&mut w), me, ogre).unwrap();
    assert!(
        close(ray.from, Vec3::new(0.0, 0.0, 4.4)),
        "the attacker's own head: {ray:?}"
    );
    assert!(
        close(ray.to, Vec3::new(0.0, 4.0, 4.0)),
        "the target's own head: {ray:?}"
    );
    assert_eq!(ray.end, Vec3::new(0.0, 4.0, 1.0), "the unraised end");
    assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
    // A head with no model is 1.75 (0x00B0F44C); a head node's height is its own.
    let plain = creature(&mut w, area, 0, Vec3::ZERO);
    assert_eq!(head_height(w.get(plain).unwrap()), DEFAULT_HEAD);
    assert_eq!(head_height(w.get(ogre).unwrap()), 3.0);
    // The shift: along normalize(normalize(dir) x up), each Normalized giving +x for a way too short (0x00451A30).
    // (case, the target's place, the shift, the start)
    let cases = [
        (
            "facing +y: the right is +x",
            Vec3::new(0.0, 4.0, 0.0),
            BOW_OFFSET,
            Vec3::new(BOW_OFFSET, 0.0, DEFAULT_HEAD),
        ),
        (
            "straight above: +x",
            Vec3::new(0.0, 0.0, 5.0),
            STAFF_OFFSET,
            Vec3::new(STAFF_OFFSET, 0.0, DEFAULT_HEAD),
        ),
        (
            "on the same place: -y",
            Vec3::ZERO,
            STAFF_OFFSET,
            Vec3::new(0.0, -STAFF_OFFSET, DEFAULT_HEAD),
        ),
    ];
    for (case, at, shift, start) in cases {
        let t = creature(&mut w, area, 1, at);
        let ray = sight_ray(w.get(plain).unwrap(), w.get(t).unwrap(), None, shift);
        assert!(close(ray.from, start), "{case}: {ray:?}");
    }
    // A start given (a use spot's) is taken unshifted, raised by the head alone.
    let t = creature(&mut w, area, 1, Vec3::new(0.0, 4.0, 0.0));
    for shift in [0.0, BOW_OFFSET, STAFF_OFFSET] {
        let given = sight_ray(
            w.get(plain).unwrap(),
            w.get(t).unwrap(),
            Some(Vec3::new(7.0, 8.0, 0.5)),
            shift,
        );
        assert!(
            close(given.from, Vec3::new(7.0, 8.0, 0.5 + DEFAULT_HEAD)),
            "{shift}: {given:?}"
        );
    }
    // An attacker that is no creature is not shifted.
    let trap = w.add(ObjectType::Placeable, "trap", "trap", area, Vec3::new(1.0, 1.0, 0.0));
    let foe = creature(&mut w, area, 1, Vec3::new(5.0, 1.0, 0.0));
    let unshifted = sight_ray(w.get(trap).unwrap(), w.get(foe).unwrap(), None, STAFF_OFFSET).from;
    assert!(
        (unshifted.x - 1.0).abs() < TOLERANCE && (unshifted.y - 1.0).abs() < TOLERANCE,
        "{unshifted:?}"
    );
    // The attack's own ray takes the shift of a drawn bow on the level, though the target is higher.
    const BOWS: Tables = Tables {
        ints: &[(6, "Type", 9, 6)],
        ..Tables::NONE
    };
    let (mut w, _, a, t) = crate::game::combat::attack::tests_support::fight(HIT, 0);
    w.get_mut(t).unwrap().position = Vec3::new(3.0, 0.0, 4.0);
    let bow = w.add(ObjectType::Item, "bow", "bow", OBJECT_INVALID, Vec3::ZERO);
    w.get_mut(bow).unwrap().item = Some(ItemData::of(&ItemTemplate {
        base_item: 9,
        stack: 1,
        ..Default::default()
    }));
    w.get_mut(a).unwrap().equipped.insert(SLOT_MAIN, bow);
    let start = |w: &mut World| {
        let mut f = Functions::new(w);
        f.data = Some(&BOWS);
        attack_sight_ray(&f, a, t).unwrap().from
    };
    let sheathed = start(&mut w);
    assert_eq!([sheathed.x, sheathed.y], [0.0, 0.0]);
    draw(&mut w, a);
    let drawn = start(&mut w);
    assert!(drawn.x.abs() < 1e-6 && (drawn.y + BOW_OFFSET).abs() < 1e-6, "{drawn:?}");
    // An attacker in no area has no ray.
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    let foe = creature(&mut w, area, 1, Vec3::new(3.0, 0.0, 0.0));
    w.put_in_area(me, OBJECT_INVALID);
    assert!(attack_sight_ray(&Functions::new(&mut w), me, foe).is_none());
}

/// When an attack's sight at a placeable is asked, the attack shall immediately cast a ray from the attacker's head to
/// its strike point unraised, under mask 4, 0x24 at a transition door. [LineOfSight 0x0067C8D0, 0x0067C8E1, 0x0067C8EC,
/// 0x0067C90D, 0x0067C928; HasLosMask 0x0074D250]
#[test]
fn an_attacks_sight_at_a_placeable_runs_to_its_strike_point_unraised() {
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::new(0.0, 0.0, 1.0));
    w.get_mut(me).unwrap().creature.head = Some(1.6);
    let plain = door(&mut w, area, Vec3::new(3.0, 0.0, 0.0), None);
    let ray = attack_sight_ray(&Functions::new(&mut w), me, plain).unwrap();
    assert!(close(ray.from, Vec3::new(0.0, 0.0, 2.6)), "{ray:?}");
    assert!(close(ray.to, Vec3::new(3.0, 0.0, 0.0)) && ray.end == ray.to, "{ray:?}");
    assert_eq!(ray.mask, PLACEABLE_SIGHT_MASK);
    // The mask by the door's PLC_AT_DEST_AREA_TAG: (case, its base type, its tag, an area transition)
    let cases: [(&str, i32, Option<&str>, bool); 9] = [
        ("a door naming an area", SIGHT_BLOCKING_DOOR, Some("lak100ar"), true),
        (
            "a door naming one that starts with none",
            SIGHT_BLOCKING_DOOR,
            Some("nonesuch"),
            true,
        ),
        ("a door's tag none", SIGHT_BLOCKING_DOOR, Some("none"), false),
        ("a door's tag NONE", SIGHT_BLOCKING_DOOR, Some("NONE"), false),
        ("a door's tag NoNe", SIGHT_BLOCKING_DOOR, Some("NoNe"), false),
        ("a door's empty tag", SIGHT_BLOCKING_DOOR, Some(""), false),
        ("a door with no tag", SIGHT_BLOCKING_DOOR, None, false),
        ("a placeable not a door", 2, Some("lak100ar"), false),
        ("a placeable with no base type", 0, Some("lak100ar"), false),
    ];
    for (case, base, tag, transition) in cases {
        let d = door(&mut w, area, Vec3::new(3.0, 0.0, 0.0), tag);
        if base == 0 {
            w.get_mut(d).unwrap().state.remove("base_type");
        } else {
            w.get_mut(d).unwrap().state.insert("base_type", base);
        }
        assert_eq!(
            crate::game::combat::attack::line_of_sight::has_los_mask(w.get(d).unwrap()),
            transition,
            "{case}"
        );
        let mask = attack_sight_ray(&Functions::new(&mut w), me, d).unwrap().mask;
        assert_eq!(mask == CREATURE_SIGHT_MASK, transition, "{case}");
    }
}

/// When a placeable's strike point is asked, the placeable shall immediately answer its first crust hook 1 node,
/// divided by its w unless 0, in place of its position, else its position. [GetStrikePoint 0x0074D580: 0x0074D5C2,
/// 0x0074D5C6, 0x0074D5F1; FindCrustHookNode 0x00547D20; NormalizeW 0x004D4650]
#[test]
fn a_placeables_strike_point_is_its_first_crust_hook_1_node() {
    const AT: Vec3 = Vec3::new(3.0, -2.0, 0.5);
    // (case, the crust nodes, the strike point)
    let cases: [(&str, Vec<(i32, Vec3)>, Vec3); 5] = [
        ("no model's nodes", vec![], AT),
        (
            "no node of hook 1",
            vec![(0, Vec3::new(9.0, 9.0, 9.0)), (2, Vec3::new(7.0, 7.0, 7.0))],
            AT,
        ),
        (
            "the hook 1 node, not added",
            vec![(1, Vec3::new(4.0, 1.0, 2.0))],
            Vec3::new(4.0, 1.0, 2.0),
        ),
        (
            "the first of hook 1, others passed",
            vec![
                (4, Vec3::new(9.0, 9.0, 9.0)),
                (1, Vec3::new(4.0, 1.0, 2.0)),
                (1, Vec3::new(5.0, 5.0, 5.0)),
                (0, Vec3::new(6.0, 6.0, 6.0)),
            ],
            Vec3::new(4.0, 1.0, 2.0),
        ),
        (
            "two of hook 1: the first",
            vec![(1, Vec3::new(1.0, 2.0, 3.0)), (1, Vec3::new(9.0, 9.0, 9.0))],
            Vec3::new(1.0, 2.0, 3.0),
        ),
    ];
    for (case, nodes, point) in cases {
        let (mut w, area) = world();
        let lever = w.add(ObjectType::Placeable, "lever", "lever", area, AT);
        w.get_mut(lever).unwrap().creature.crust_nodes = nodes;
        assert_eq!(placeable_strike_point(w.get(lever).unwrap()), point, "{case}");
        let me = creature(&mut w, area, 0, Vec3::ZERO);
        let ray = attack_sight_ray(&Functions::new(&mut w), me, lever).unwrap();
        assert!(close(ray.to, point), "{case}: the sight runs to it");
    }
    // The node's world place divided through by its w; a w of 0 taken as 1.
    let at = Vec3::new(1.0, 1.0, 1.0);
    // (case, the node, the point)
    let cases: [(&str, Option<[f32; 4]>, Vec3); 4] = [
        ("w 2", Some([2.0, 4.0, 6.0, 2.0]), Vec3::new(1.0, 2.0, 3.0)),
        ("w 1", Some([2.0, 4.0, 6.0, 1.0]), Vec3::new(2.0, 4.0, 6.0)),
        ("w 0", Some([2.0, 4.0, 6.0, 0.0]), Vec3::new(2.0, 4.0, 6.0)),
        ("no node", None, at),
    ];
    for (case, node, point) in cases {
        assert_eq!(doors::aim_point(at, node), point, "{case}");
    }
}

/// When a point's sight is asked, the attack shall immediately cast a ray under mask 0x24 from the creature to the
/// point, both raised 1.8 in z, the point its end; none from no area. [LineOfSightToPoint 0x0067C700: 0x0067C713,
/// 0x0067C723, 0x0067C73A; LineOfSightRaised 0x0067C610: 0x0067C64E, 0x0067C67D]
#[test]
fn a_points_sight_runs_raised_1_8_at_both_ends() {
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, Vec3::new(3.0, -4.0, 2.0));
    let point = Vec3::new(-7.0, 9.0, 1.0);
    let ray = point_sight_ray(&w, a, point).unwrap();
    assert_eq!(ray.from, Vec3::new(3.0, -4.0, 2.0 + EYE_HEIGHT));
    assert_eq!(ray.to, Vec3::new(-7.0, 9.0, 1.0 + EYE_HEIGHT));
    assert_eq!(ray.end, point);
    assert_eq!(ray.mask, CREATURE_SIGHT_MASK);
    assert_eq!(EYE_HEIGHT, 1.8);
    assert_eq!(NO_IGNORE, u32::MAX, "the -1 every caller gives");
    w.put_in_area(a, OBJECT_INVALID);
    assert!(point_sight_ray(&w, a, point).is_none(), "in no area");
    assert!(point_sight_ray(&w, 9999, point).is_none(), "no such object");
}

/// When a sight ray's closest hit is found, the area shall immediately let the sight through only for a placeable's
/// shape whose placeable exists and is ignored or blocks no sight. [CCArea::LineOfSight 0x0067C3F0: 0x0067C4B2,
/// 0x0067C4BB, 0x0067C4CB, 0x0067C4D6]
#[test]
fn a_hit_blocks_the_sight_unless_a_see_through_or_ignored_placeable() {
    /// Fixture: the hit placeable's id.
    const HIT_ID: u32 = 7;
    // (case, a placeable's shape (group bit 4), its placeable (id, blocks sight), the id ignored, passes)
    const CASES: [(&str, bool, Option<(u32, bool)>, u32, bool); 11] = [
        ("the level's shape", false, None, OBJECT_INVALID, false),
        (
            "no bit 4, a see-through owner",
            false,
            Some((HIT_ID, false)),
            OBJECT_INVALID,
            false,
        ),
        (
            "no bit 4, the owner ignored",
            false,
            Some((HIT_ID, false)),
            HIT_ID,
            false,
        ),
        ("no bit 4, a door ignored", false, Some((HIT_ID, true)), HIT_ID, false),
        ("a placeable's shape, its owner gone", true, None, OBJECT_INVALID, false),
        (
            "a placeable's shape, its owner gone, another ignored",
            true,
            None,
            HIT_ID,
            false,
        ),
        (
            "a see-through placeable",
            true,
            Some((HIT_ID, false)),
            OBJECT_INVALID,
            true,
        ),
        ("a door", true, Some((HIT_ID, true)), OBJECT_INVALID, false),
        ("the door ignored", true, Some((HIT_ID, true)), HIT_ID, true),
        (
            "a see-through placeable ignored",
            true,
            Some((HIT_ID, false)),
            HIT_ID,
            true,
        ),
        ("a door, another ignored", true, Some((HIT_ID, true)), HIT_ID + 1, false),
    ];
    for (case, shape, owner, ignore, passes) in CASES {
        assert_eq!(line_of_sight_passes(shape, owner, ignore), passes, "{case}");
    }
    // With no scene to cast in, CheckLineOfSightObject between two creatures answers TRUE.
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let b = creature(&mut w, area, 0, Vec3::new(5.0, 0.0, 0.0));
    assert_eq!(call(&mut w, a, CHECK_LINE_OF_SIGHT_OBJECT, &[O(a), O(b)]), [I(1)]);
}

/// When a placeable is hit by a sight ray, the placeable shall immediately block the sight only for its BaseType 1, a
/// door, or 8. [BlocksSight 0x0067A670: 0x0067A676, 0x0067A67A, 0x0067A67E]
#[test]
fn only_a_door_or_base_type_8_blocks_sight() {
    for t in [SIGHT_BLOCKING_DOOR, SIGHT_BLOCKING_BASE_TYPE] {
        assert!(placeable_blocks_sight(Some(t)), "{t}");
        assert!(
            !line_of_sight_passes(true, Some((7, placeable_blocks_sight(Some(t)))), OBJECT_INVALID),
            "{t}"
        );
    }
    for t in [0, 2, 3, 4, 5, 6, 7, 9, 10, 255] {
        assert!(!placeable_blocks_sight(Some(t)), "base type {t}");
    }
    assert!(!placeable_blocks_sight(None), "no row");
}

/// If a sight ray is blocked by a hit strictly within 0.1 m of its unraised end, in three axes, then the area shall
/// immediately let the sight through; a NaN distance is out of reach. [LineOfSightRaised 0x0067C610: 0x0067C691,
/// 0x0067C6A1, 0x0067C6CC..0x0067C6D9, 0x0067C6DE, 0x0067C6EB]
#[test]
fn a_block_just_short_of_the_end_lets_the_sight_through() {
    let reach = RAISED_END_REACH as f32;
    let short = f32::from_bits(reach.to_bits() - 1);
    let end = Vec3::new(1.0, 2.0, 3.0);
    // (case, the line of sight passes, the hit, the end, seen)
    let cases = [
        ("a pass, the hit at the end", true, end, end, true),
        ("a pass, the hit far", true, Vec3::new(50.0, -20.0, 7.0), end, true),
        (
            "a pass, a NaN hit",
            true,
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::ZERO,
            true,
        ),
        ("a block at the end", false, end, end, true),
        ("a block 0.05 off in x", false, Vec3::new(1.05, 2.0, 3.0), end, true),
        ("a block 0.09 below", false, Vec3::new(1.0, 2.0, 2.91), end, true),
        (
            "a block 0.087 off on the diagonal",
            false,
            Vec3::new(1.05, 2.05, 3.05),
            end,
            true,
        ),
        (
            "a block the float below the reach",
            false,
            Vec3::new(short, 0.0, 0.0),
            Vec3::ZERO,
            true,
        ),
        (
            "a block at the reach",
            false,
            Vec3::new(reach, 0.0, 0.0),
            Vec3::ZERO,
            false,
        ),
        ("a block 0.2 off", false, Vec3::new(0.0, 0.2, 0.0), Vec3::ZERO, false),
        (
            "a block 0.104 off on the diagonal",
            false,
            Vec3::new(0.06, 0.06, 0.06),
            Vec3::ZERO,
            false,
        ),
        (
            "a block 0.15 off in z",
            false,
            end + Vec3::new(0.0, 0.0, 0.15),
            end,
            false,
        ),
        ("a block 10 m off", false, Vec3::new(10.0, 0.0, 0.0), Vec3::ZERO, false),
        (
            "a block at a NaN distance",
            false,
            Vec3::new(f32::NAN, 0.0, 0.0),
            Vec3::ZERO,
            false,
        ),
    ];
    for (case, passes, hit, end, seen) in cases {
        assert_eq!(line_of_sight_raised(passes, hit, end), seen, "{case}");
    }
    // The raised end of a point's ray is far from its unraised end: a block there blocks.
    let (mut w, area) = world();
    let a = creature(&mut w, area, 0, Vec3::ZERO);
    let ray = point_sight_ray(&w, a, Vec3::new(4.0, 0.0, 0.0)).unwrap();
    assert!(!line_of_sight_raised(false, ray.to, ray.end));
    // A door far from the end blocks unless ignored; at the end it is seen through.
    let (far, door_end) = (Vec3::new(2.0, 0.0, 1.8), Vec3::new(4.0, 0.0, 0.0));
    let door = Some((7, true));
    assert!(!line_of_sight_raised(
        line_of_sight_passes(true, door, 9),
        far,
        door_end
    ));
    assert!(line_of_sight_raised(line_of_sight_passes(true, door, 7), far, door_end));
    assert!(line_of_sight_raised(
        line_of_sight_passes(true, door, 9),
        door_end,
        door_end
    ));
}

/// When an attack's line of sight is asked, the attack shall immediately cast the ray with its target ignored.
/// [LineOfSight 0x0067C750; QueueAimFireIfSeen 0x007A4DD0, 0x007A4DF3]
#[test]
fn an_attacks_sight_ignores_its_target() {
    struct IgnoresOnly(u32);
    impl crate::world::game::Data for IgnoresOnly {
        fn m2da_int(&self, _: i32, _: &str, _: i32, _: &str) -> Option<i32> {
            None
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
            None
        }
        fn attack_line_of_sight(&self, _: Vec3, _: Vec3, ignore: u32, _: Vec3, _: u32) -> Option<bool> {
            Some(ignore == self.0)
        }
    }
    let (mut w, area) = world();
    let me = creature(&mut w, area, 0, Vec3::ZERO);
    let foe = creature(&mut w, area, 1, Vec3::new(3.0, 0.0, 0.0));
    let (data, other) = (IgnoresOnly(foe), IgnoresOnly(me));
    let mut f = Functions::new(&mut w);
    f.data = Some(&data);
    assert!(crate::game::combat::ability::queue_aim_fire_if_seen(
        &f,
        me,
        foe,
        Vec3::ZERO
    ));
    f.data = Some(&other);
    assert!(!crate::game::combat::ability::queue_aim_fire_if_seen(
        &f,
        me,
        foe,
        Vec3::ZERO
    ));
}

/// If an aim with no object finds its point unseen, then the attack shall immediately fail the aim with -1, the point
/// the origin when none is kept and a shooter in no area unseeing. [AimWait 0x007A2410: 0x007A252D, 0x007A2537;
/// LineOfSightToPoint 0x0067C700, 0x0067C713]
#[test]
fn an_aim_at_an_unseen_point_fails_with_minus_one() {
    let (mut w, area) = world();
    let shooter = creature(&mut w, area, 0, Vec3::ZERO);
    let point = Vec3::new(0.0, 5.0, 0.0);
    // (case, sight answers, the failure)
    for (case, sees, failure) in [("seen", true, None), ("unseen", false, Some(FAILED))] {
        let got = aim_wait_failure(
            &w,
            shooter,
            OBJECT_INVALID,
            Some(point),
            Vec3::Y,
            || true,
            |ray| {
                assert_eq!(ray.from, Vec3::new(0.0, 0.0, EYE_HEIGHT));
                assert_eq!(ray.to, Vec3::new(0.0, 5.0, EYE_HEIGHT));
                sees
            },
        );
        assert_eq!(got, failure, "{case}");
    }
    // No point kept: the origin is asked, raised.
    let away = creature(&mut w, area, 0, Vec3::new(0.0, 5.0, 0.0));
    let got = aim_wait_failure(
        &w,
        away,
        OBJECT_INVALID,
        None,
        -Vec3::Y,
        || true,
        |ray| {
            assert_eq!(ray.to, Vec3::new(0.0, 0.0, EYE_HEIGHT));
            false
        },
    );
    assert_eq!(got, Some(FAILED), "the origin unseen");
    // In no area: unseen with no ray cast.
    w.put_in_area(shooter, OBJECT_INVALID);
    let got = aim_wait_failure(
        &w,
        shooter,
        OBJECT_INVALID,
        Some(point),
        Vec3::Y,
        || true,
        |_| panic!("no ray"),
    );
    assert_eq!(got, Some(FAILED), "in no area");
}
