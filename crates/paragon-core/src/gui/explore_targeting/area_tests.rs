use super::*;
use crate::gui::explore_targeting::{
    Pointed, TARGET_HOSTILE, TARGET_PLACEABLE, aim_good, end_targeting,
    test_support::{aimed_world, with_placeable},
};

/// 0x0070AB3E: a circle whose target is in reach is marked "AOE Selection"; 0x0070AB44: out of reach "AOE No
/// Selection", two rows past it; 0x0070AB36: a cone is marked "Cone Selection", in reach or not; 0x0070AB2E: a
/// shape that is neither circle nor cone is marked "AOE Selection", in reach or not.
#[test]
fn the_aim_ring_effect_is_by_the_shape_and_the_reach() {
    for (shape, out_of_reach, row) in [
        (AimShape::Circle, false, 30017),
        (AimShape::Circle, true, 30019),
        (AimShape::Cone, false, 30018),
        (AimShape::Cone, true, 30018),
        (AimShape::Creature, false, 30017),
        (AimShape::Creature, true, 30017),
    ] {
        assert_eq!(aim_ring_effect(shape, out_of_reach), row, "{shape:?} {out_of_reach}");
    }
    assert_eq!(RING_CIRCLE, 30017);
    assert_eq!(RING_OUT_OF_REACH, 30019);
    assert_eq!(RING_CONE, 30018);
}

/// The area's creatures put in its tree, every one in a room.
fn build_trees(w: &mut World) {
    crate::world::area::creature_tree::rebuild_creature_trees(w, &|_, _, _| true, &|_, _| {
        crate::world::rooms::RoomMask::ALL
    });
}

/// A circle of radius 2 at the origin.
fn circle() -> AimedArea {
    AimedArea {
        shape: AimShape::Circle,
        size: 2.0,
        length: 0.0,
        centre: Vec3::ZERO,
        direction: Vec3::ZERO,
    }
}

/// A cone 35 degrees wide and 10 long at the origin, the point toward +x (its direction from the point to the
/// caster, -x).
fn cone() -> AimedArea {
    AimedArea {
        shape: AimShape::Cone,
        size: 35.0,
        length: 10.0,
        centre: Vec3::ZERO,
        direction: Vec3::new(-1.0, 0.0, 0.0),
    }
}

/// Tables whose every apr_base row has this `PerSpace`, and nothing else.
fn spaces(space: f32) -> crate::test_support::TableRows {
    crate::test_support::TableRows::default().float(
        crate::TABLE_APPEARANCE,
        "PerSpace",
        crate::test_support::ANY,
        space,
    )
}

/// What is marked where every creature's personal space is `space`.
fn marked(
    w: &World,
    good: bool,
    area: &AimedArea,
    query: Option<crate::world::rooms::RoomMask>,
    space: f32,
) -> Vec<u32> {
    let data = spaces(space);
    mark_aimed_area(w, good, area, query, &data)
}

/// GameModeExplore::MarkAimedArea 0x00710B90 (0x00710C21, 0x00710D8F): with no good aim nothing is marked, the
/// placeable and the creature at the centre included. 0x00710C9A, 0x00710E89: the creature's shape marks nothing,
/// even with a good aim.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_marks_nothing_without_a_good_aim() {
    let (mut w, area, _) = aimed_world();
    let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    build_trees(&mut w);
    assert!(marked(&w, false, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5).is_empty());
    let both = marked(&w, true, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5);
    assert!(both.contains(&p) && both.contains(&c));
    let shape = AimedArea {
        shape: AimShape::Creature,
        ..circle()
    };
    assert!(
        marked(&w, true, &shape, Some(crate::world::rooms::RoomMask::ALL), 0.5).is_empty(),
        "the creature's shape"
    );
}

/// 0x00710BEC to 0x00710C1F: the aim is good by the cursor object (`AimObjectValid` 0x0070F090) alone, or by the
/// pick's record (`AimRecordValid` 0x0070F030) alone, both with the aim's target type; neither, it is not.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_is_good_by_the_cursor_object_or_the_record() {
    let (w, p) = with_placeable();
    let ground = Pointed::Ground { walkable: true };
    assert!(
        aim_good(&w, TARGET_PLACEABLE, Some(p), Pointed::Nothing),
        "the object alone"
    );
    assert!(
        aim_good(&w, crate::game::combat::ability::TARGET_GROUND, Some(p), ground),
        "the record's ground alone"
    );
    assert!(!aim_good(&w, TARGET_HOSTILE, Some(p), Pointed::Object(p)));
    assert!(!aim_good(
        &w,
        TARGET_PLACEABLE,
        None,
        Pointed::Ground { walkable: false }
    ));
}

/// 0x00710D1D (`WithinRadius2D` 0x004EB340, the object's radius 0): a placeable of the area, active or not, is
/// marked within the circle's radius on the ground, the edge included, its height not counted; beyond, or in
/// another area, not.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_a_circle_marks_the_areas_placeables_on_its_disc() {
    let (mut w, area, _) = aimed_world();
    let edge = w.add(ObjectType::Placeable, "e", "e", area, Vec3::new(2.0, 0.0, 0.0));
    let high = w.add(ObjectType::Placeable, "h", "h", area, Vec3::new(0.0, 1.0, 30.0));
    let out = w.add(ObjectType::Placeable, "o", "o", area, Vec3::new(2.1, 0.0, 0.0));
    let elsewhere = w.add(ObjectType::Placeable, "x", "x", w.module(), Vec3::ZERO);
    let asleep = w.add(ObjectType::Placeable, "s", "s", area, Vec3::new(1.0, 0.0, 0.0));
    w.activity_mut(asleep).unwrap().active = false;
    let m = marked(&w, true, &circle(), None, 0.5);
    assert!(m.contains(&edge) && m.contains(&high) && m.contains(&asleep));
    assert!(!m.contains(&out) && !m.contains(&elsewhere));
}

/// 0x00710CA0 (`InCone2D` 0x004EB3B0): a placeable is marked within the cone, which opens against the aim's
/// direction, with the cone's angle and length; behind its apex, beside it or past its length, not.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_a_cone_marks_what_lies_within_it() {
    let (mut w, area, _) = aimed_world();
    let ahead = w.add(ObjectType::Placeable, "a", "a", area, Vec3::new(5.0, 0.5, 0.0));
    let behind = w.add(ObjectType::Placeable, "b", "b", area, Vec3::new(-5.0, 0.0, 0.0));
    let beside = w.add(ObjectType::Placeable, "s", "s", area, Vec3::new(5.0, 3.0, 0.0));
    let past = w.add(ObjectType::Placeable, "p", "p", area, Vec3::new(11.0, 0.0, 0.0));
    let m = marked(&w, true, &cone(), None, 0.5);
    assert_eq!(m, vec![ahead]);
    assert!(!m.contains(&behind) && !m.contains(&beside) && !m.contains(&past));
}

/// 0x00710C83: the first pass passes creatures over; a creature at the centre the room query does not return (no
/// room at the centre) is not marked.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_a_creature_is_marked_only_by_the_room_query() {
    let (mut w, area, _) = aimed_world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    assert!(
        marked(&w, true, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5).is_empty(),
        "no tree built"
    );
    build_trees(&mut w);
    assert!(
        marked(&w, true, &circle(), None, 0.5).is_empty(),
        "no room at the centre"
    );
    assert_eq!(
        marked(&w, true, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5),
        vec![c]
    );
}

/// SpatialQueryNode (0x00685B50) tests each leaf's current room against the room at the aim point.
#[test]
fn mark_aimed_area_checks_the_live_room_from_the_aim_point() {
    use crate::world::rooms::RoomMask;

    struct Rooms;
    impl Data for Rooms {
        fn room_masks(&self, world: &World, id: u32) -> crate::world::rooms::RoomMasks {
            let own = RoomMask::from_index(i32::from(world.place(id).unwrap().position.x >= 0.0));
            crate::world::rooms::RoomMasks { own, seen: own }
        }
    }

    let (mut w, area, caster) = aimed_world();
    w.place_mut(caster).unwrap().position = Vec3::new(-4.0, 0.0, 0.0);
    let aim = AimedArea {
        centre: Vec3::X,
        ..circle()
    };
    let target = w.add(ObjectType::Creature, "target", "", area, aim.centre);
    let moving = w.add(ObjectType::Creature, "moving", "", area, Vec3::new(0.5, 0.0, 0.0));
    build_trees(&mut w);

    // Cross into the caster's room after the tree was built, still inside the circle.
    w.place_mut(moving).unwrap().position.x = -0.5;
    let marked = mark_aimed_area(&w, true, &aim, Some(RoomMask::from_index(1)), &Rooms);
    assert_eq!(marked, vec![target]);
}

/// 0x00710DD7, 0x00710E1C: the room query is a sphere about the centre, of the circle's radius or the cone's length
/// (not its angle) and [`AIM_QUERY_MARGIN`]: a creature beyond it is not marked whatever its personal space.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_the_query_reaches_the_radius_or_length_and_the_margin() {
    let (mut w, area, _) = aimed_world();
    let reach = circle().size + AIM_QUERY_MARGIN;
    let high = w.add(ObjectType::Creature, "h", "h", area, Vec3::new(0.0, 0.0, reach + 1.0));
    let low = w.add(ObjectType::Creature, "l", "l", area, Vec3::new(0.0, 0.0, reach));
    let near_tip = w.add(ObjectType::Creature, "n", "n", area, Vec3::new(14.0, 0.0, 0.0));
    let far_tip = w.add(ObjectType::Creature, "f", "f", area, Vec3::new(16.0, 0.0, 0.0));
    build_trees(&mut w);
    let all = Some(crate::world::rooms::RoomMask::ALL);
    let m = marked(&w, true, &circle(), all, 0.5);
    assert!(m.contains(&low), "the sphere's edge is in");
    assert!(!m.contains(&high), "the distance is the sphere's, not the ground's");
    let m = marked(&w, true, &cone(), all, 10.0);
    assert!(m.contains(&near_tip));
    assert!(
        !m.contains(&far_tip),
        "the cone's query is its length and 5, not its angle"
    );
}

/// 0x00710EDD, 0x00710F0D: a creature counts by its personal space (slot 0x9C, `CCCreature::PersonalSpace`
/// 0x006A21A0): one whose centre is outside the circle is marked when its space reaches it. The space is its
/// appearance's `PerSpace`, and where the row has none the record's preset
/// ([`crate::game::combat::attack::reach::APPEARANCE_RADIUS`]), not 0.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_a_creature_counts_by_its_personal_space() {
    let (mut w, area, _) = aimed_world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::new(2.5, 0.0, 0.0));
    let beyond = w.add(
        ObjectType::Creature,
        "d",
        "d",
        area,
        Vec3::new(
            circle().size + crate::game::combat::attack::reach::APPEARANCE_RADIUS + 0.1,
            0.0,
            0.0,
        ),
    );
    build_trees(&mut w);
    let all = Some(crate::world::rooms::RoomMask::ALL);
    assert_eq!(marked(&w, true, &circle(), all, 0.5), vec![c]);
    assert!(marked(&w, true, &circle(), all, 0.4).is_empty());
    let preset = mark_aimed_area(&w, true, &circle(), all, &crate::game::NO_TABLES);
    assert!(preset.contains(&c), "no PerSpace cell: the preset reaches 2.5");
    assert!(!preset.contains(&beyond), "and not 2.7");
}

/// 0x00710F26: a creature that is not interactive (+0x42C clear) is not marked, though inside. 0x00710F35 to
/// 0x00710F3C: the controlled creature is never marked, though inside.
#[test]
fn game_mode_explore_mark_aimed_area_0x00710b90_a_creature_not_interactive_is_not_marked() {
    let (mut w, area, me) = aimed_world();
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    w.standing_mut(c).unwrap().interaction.interactive = false;
    let at_me = AimedArea {
        centre: w.place(me).unwrap().position,
        ..circle()
    };
    build_trees(&mut w);
    let all = Some(crate::world::rooms::RoomMask::ALL);
    assert!(marked(&w, true, &circle(), all, 0.5).is_empty(), "not interactive");
    assert!(marked(&w, true, &at_me, all, 0.5).is_empty(), "the controlled creature");
}

/// GameModeExplore::UpdateAim 0x00710F80 (0x00710FFD to 0x007113C4): with no good aim there is no mark, whatever
/// the shape. 0x00711422: EndTargeting runs `UpdateAim` after the reset, when no aim is up and so none is good: the
/// mark is taken away, whatever shape the ended aim had. 0x00710FEE: the creature's shape has no mark, even with a
/// good aim.
#[test]
fn game_mode_explore_update_aim_0x00710f80_no_good_aim_has_no_mark() {
    let at = Vec3::new(3.0, 0.0, 0.0);
    for shape in [AimShape::Circle, AimShape::Cone, AimShape::Creature] {
        assert_eq!(update_aim(false, shape, at, Vec3::ZERO, Some(10.0)), None, "{shape:?}");
    }
    for shape in [AimShape::Circle, AimShape::Cone] {
        let mut aim = Some(shape);
        end_targeting(&mut aim);
        // No aim: nothing for `aim_good` to judge, so `UpdateAim` is run with no good aim.
        let good = aim.is_some();
        assert_eq!(
            update_aim(good, shape, at, Vec3::ZERO, Some(10.0)),
            None,
            "{shape:?} after the end"
        );
    }
    assert_eq!(
        update_aim(true, AimShape::Creature, at, Vec3::ZERO, Some(10.0)),
        None,
        "the creature's shape, good"
    );
}

/// 0x007110FF: a circle's mark is centred at the aimed point, its height kept, with no direction.
#[test]
fn game_mode_explore_update_aim_0x00710f80_a_circle_is_centred_at_the_point() {
    let at = Vec3::new(3.0, 4.0, 2.0);
    let placed = update_aim(true, AimShape::Circle, at, Vec3::new(1.0, 1.0, 0.0), Some(10.0)).unwrap();
    assert_eq!(placed.centre, at);
    assert_eq!(placed.direction, None);
    assert_eq!(placed.row, RING_CIRCLE);
}

/// 0x007110C6 to 0x007110DB (`Distance2D` 0x0067A000): out of reach only strictly beyond the reach on the ground;
/// at the reach, however far above the caster, in reach.
#[test]
fn game_mode_explore_update_aim_0x00710f80_a_circle_is_out_of_reach_strictly_beyond_it_on_the_ground() {
    let me = Vec3::new(1.0, 2.0, 0.0);
    let row = |at: Vec3| update_aim(true, AimShape::Circle, at, me, Some(5.0)).unwrap().row;
    assert_eq!(
        row(Vec3::new(4.0, 6.0, 100.0)),
        RING_CIRCLE,
        "5 on the ground, high above"
    );
    assert_eq!(row(Vec3::new(4.0, 6.5, 0.0)), RING_OUT_OF_REACH);
    assert_eq!(row(Vec3::new(2.0, 2.0, 0.0)), RING_CIRCLE);
}

/// `ClampReach60` (0x0069F330, at 0x007110B1): a reach above [`crate::game::combat::ability::MAX_RANGE`] is taken
/// as it.
#[test]
fn game_mode_explore_update_aim_0x00710f80_the_reach_is_capped_at_60() {
    let cap = crate::game::combat::ability::MAX_RANGE;
    let row = |x: f32| {
        update_aim(
            true,
            AimShape::Circle,
            Vec3::new(x, 0.0, 0.0),
            Vec3::ZERO,
            Some(cap * 2.0),
        )
        .unwrap()
        .row
    };
    assert_eq!(row(cap + 1.0), RING_OUT_OF_REACH);
    assert_eq!(row(cap), RING_CIRCLE);
}

/// 0x0071105B, 0x007110E2 to 0x007110EB: a circle with no ability (a script's request) is never out of reach.
#[test]
fn game_mode_explore_update_aim_0x00710f80_a_circle_with_no_ability_is_never_out_of_reach() {
    let placed = update_aim(true, AimShape::Circle, Vec3::new(500.0, 0.0, 0.0), Vec3::ZERO, None).unwrap();
    assert_eq!(placed.row, RING_CIRCLE);
}

/// 0x00711061, 0x0071112A: a cone is centred at the caster and never out of reach, however far the point.
#[test]
fn game_mode_explore_update_aim_0x00710f80_a_cone_is_at_the_caster_never_out_of_reach() {
    let me = Vec3::new(1.0, 2.0, 3.0);
    let placed = update_aim(true, AimShape::Cone, Vec3::new(500.0, 0.0, 0.0), me, Some(1.0)).unwrap();
    assert_eq!(placed.centre, me);
    assert_eq!(placed.row, RING_CONE);
}

/// 0x00711138 to 0x00711164: the cone's direction is the level unit vector from the point to the caster, the
/// point's height not counted.
#[test]
fn game_mode_explore_update_aim_0x00710f80_a_cones_direction_is_level_from_the_point_to_the_caster() {
    let me = Vec3::new(0.0, 0.0, 0.0);
    let at = Vec3::new(3.0, 4.0, 20.0);
    let d = update_aim(true, AimShape::Cone, at, me, None)
        .unwrap()
        .direction
        .unwrap();
    assert!((d.x + 0.6).abs() < 1e-6 && (d.y + 0.8).abs() < 1e-6, "{d:?}");
    assert_eq!(d.z, 0.0);
}

/// `Vector3::Normalized` (0x00451A30, at 0x00711159): the point on the caster (within a millimetre on the ground)
/// gives the direction (1, 0, 0), not none or zero.
#[test]
fn game_mode_explore_update_aim_0x00710f80_a_cone_aimed_at_the_caster_points_along_x() {
    let me = Vec3::new(2.0, 3.0, 0.0);
    let on_me = update_aim(true, AimShape::Cone, Vec3::new(2.0, 3.0, 5.0), me, None).unwrap();
    assert_eq!(on_me.direction, Some(Vec3::X));
    let near = update_aim(true, AimShape::Cone, Vec3::new(2.0005, 3.0, 0.0), me, None).unwrap();
    assert_eq!(near.direction, Some(Vec3::X));
}

/// MarkAimedArea 0x00710B90 visits noncreatures through the area's objectIds.
#[test]
fn proof_camera_area_aim_excludes_unlisted_placeables() {
    let (mut w, area, _) = aimed_world();
    let id = w.add(ObjectType::Placeable, "p", "p", 0, Vec3::ZERO);
    w.place_mut(id).unwrap().area = area;
    assert!(!w.objects_by_x(area).contains(&id));
    assert!(!marked(&w, true, &circle(), None, 0.5).contains(&id));
}

#[test]
fn mark_aimed_area_tracks_moved_placeables_and_changed_control() {
    let (mut w, area, hero) = aimed_world();
    w.place_mut(hero).unwrap().position = Vec3::ZERO;
    let chest = w.add(ObjectType::Placeable, "chest", "", area, Vec3::X);
    w.add(ObjectType::Item, "item", "", area, Vec3::ZERO);
    let companion = w.add(ObjectType::Creature, "companion", "", area, Vec3::ZERO);
    w.add(ObjectType::Trigger, "trigger", "", area, Vec3::ZERO);
    let barrel = w.add(ObjectType::Placeable, "barrel", "", area, Vec3::new(-1.0, 0.0, 0.0));
    build_trees(&mut w);

    let check = |w: &World, expected: &[u32]| {
        let mut expected = expected.to_vec();
        expected.sort_unstable();
        for _ in 0..2 {
            let mut ids = marked(w, true, &circle(), Some(crate::world::rooms::RoomMask::ALL), 0.5);
            ids.sort_unstable();
            assert_eq!(ids, expected);
        }
    };
    check(&w, &[chest, barrel, companion]);
    w.place_mut(chest).unwrap().position = Vec3::new(3.0, 0.0, 0.0);
    check(&w, &[barrel, companion]);
    w.party_state_mut().selection.put(&[companion]);
    check(&w, &[barrel, hero]);
}
