//! A mover on the ground: the capsule's move each update (`CCCreature::UpdateController` 0x006B6880), the snap a
//! placement ends in (`OnPositionChanged` 0x006B5EF0, `SnapToGround` 0x006B1790), and the anim controller's release
//! with the creature (`ReleaseAnimController` 0x00A630C0).

use super::*;
use crate::ai::movement::controller::{
    Flags, MIN_DIST, MOVE_MASK, SKIN, SLOPE_LIMIT, STEP_OFFSET, Slide, displacement, retry_step_offset,
};
use crate::world::placement::{NEAREST_FREE_REACH, SNAP_REACH, on_position_changed};

/// The slide's growth a second on ground too steep, its most and the least that pushes (0x006B6940..0x006B6986,
/// UpdateController's floats).
const SLIDE_GROWTH: f32 = 5.0;
const SLIDE_MOST: f32 = 20.0;
const SLIDE_LEAST: f32 = 0.01;
/// The share a slide keeps on ground stood on, at most and at least (0x006B69FD..0x006B6A27).
const KEPT_MOST: f32 = 0.9;
const KEPT_LEAST: f32 = 0.1;

const LEVEL: Vec3 = Vec3::new(0.0, 0.0, 1.0);

/// When a creature's capsule is moved, the creature's movement shall ask PhysX its groups, least distance, step-up,
/// skin and slope limit as the exe has them. [CreatePhysicsController 0x006B1ED0: 0x006B203D, 0x006B204B, 0x006B20EA,
/// 0x006B20FB; UpdateController 0x006B6880: 0x006B6A79, 0x006B6A84]
#[test]
fn the_capsule_is_asked_its_groups_step_skin_and_slope() {
    let cos = 1.047_196_745_872_497_6_f64.cos() as f32;
    assert_eq!((f64::from(cos) + f64::from(1e-6_f32)) as f32, 0.500_001_7);
    assert_eq!(
        (SKIN, STEP_OFFSET, MOVE_MASK, MIN_DIST, -9.81),
        (0.1, 0.5, 0x0201_1134, 0.001, -9.81)
    );
}

/// When a creature's capsule is moved on ground stood on, the creature's movement shall ask a way of the step's x and y
/// and a z of −9.81, with no push. [UpdateController 0x006B6880: 0x006B68D6, 0x006B690D..0x006B693A,
/// 0x006B69FD..0x006B6A27, 0x006B6A47]
#[test]
fn on_ground_stood_on_the_way_is_the_step_and_the_fall() {
    struct Case {
        name: &'static str,
        feet: Vec3,
        to: Vec2,
        normal: Vec3,
        slide: f32,
        dt: f32,
        way: Vec3,
        slide_after: f32,
    }
    let middling = (1.0 - f64::from(0.2_f32) * 3.0) as f32;
    let at_limit = Vec3::new(0.866, 0.0, SLOPE_LIMIT);
    #[rustfmt::skip]
    let cases = [
        Case { name: "level ground", feet: Vec3::new(1.0, 2.0, 3.0), to: Vec2::new(1.5, 1.75), normal: LEVEL, slide: 0.0, dt: 1.0 / 30.0, way: Vec3::new(0.5, -0.25, -9.81), slide_after: 0.0 },
        Case { name: "whatever the feet's z", feet: Vec3::new(1.0, 1.0, 50.0), to: Vec2::new(2.0, 3.0), normal: LEVEL, slide: 0.0, dt: 0.1, way: Vec3::new(1.0, 2.0, -9.81), slide_after: 0.0 },
        Case { name: "a short frame keeps nine tenths", feet: Vec3::ZERO, to: Vec2::ZERO, normal: LEVEL, slide: 10.0, dt: 0.01, way: Vec3::new(0.0, 0.0, -9.81), slide_after: 10.0 * KEPT_MOST },
        Case { name: "a middling frame keeps 1 - 3 dt", feet: Vec3::ZERO, to: Vec2::ZERO, normal: LEVEL, slide: 10.0, dt: 0.2, way: Vec3::new(0.0, 0.0, -9.81), slide_after: 10.0 * middling },
        Case { name: "a long frame keeps a tenth", feet: Vec3::ZERO, to: Vec2::ZERO, normal: LEVEL, slide: 10.0, dt: 1.0, way: Vec3::new(0.0, 0.0, -9.81), slide_after: 10.0 * KEPT_LEAST },
        Case { name: "a normal exactly at the slope limit is stood on", feet: Vec3::ZERO, to: Vec2::ZERO, normal: at_limit, slide: 1.0, dt: 0.1, way: Vec3::new(0.0, 0.0, -9.81), slide_after: 0.7 },
    ];
    for case in cases {
        let mut slide = Slide(case.slide);
        let way = displacement(case.feet, case.to, case.normal, &mut slide, case.dt);
        assert!(way.distance(case.way) < 1e-5, "{}: {way:?}", case.name);
        assert!((slide.0 - case.slide_after).abs() < 1e-5, "{}: {slide:?}", case.name);
    }
    let mut slide = Slide(10.0);
    displacement(Vec3::ZERO, Vec2::ZERO, LEVEL, &mut slide, f32::NAN);
    assert!(slide.0.is_nan(), "a NaN share is kept");
    // A share of 1 - 3 dt after a slide: 0.5 grown, then 0.35 kept on level ground.
    let mut slide = Slide::default();
    displacement(
        Vec3::ZERO,
        Vec2::ZERO,
        Vec3::new(0.9, 0.0, 0.3).normalized(),
        &mut slide,
        0.1,
    );
    displacement(Vec3::ZERO, Vec2::ZERO, LEVEL, &mut slide, 0.1);
    assert!((slide.0 - 0.35).abs() < 1e-6);
}

/// Whenever a creature's ground is steeper than 60 degrees, the creature's movement shall grow its slide by 5 a second
/// up to 20 and push its way downhill by it. [UpdateController 0x006B6880: 0x006B6940..0x006B69DE; Normalized
/// 0x00451A30]
#[test]
fn on_steep_ground_the_slide_grows_and_pushes_downhill() {
    struct Case {
        name: &'static str,
        normal: Vec3,
        slide: f32,
        dt: f32,
        slide_after: f32,
        pushed: Vec2,
    }
    let steep = Vec3::new(1.0, 0.0, 0.1).normalized();
    let downhill = Vec3::new(0.9, 0.0, 0.3).normalized();
    let under_limit = Vec3::new(0.866, 0.0, f32::from_bits(SLOPE_LIMIT.to_bits() - 1));
    let leaning = Vec3::new(0.3, -0.7, 0.2);
    let dt = 1.0 / 30.0;
    let grown = (f64::from(dt) * 5.0 + 2.0) as f32;
    let lean = Vec3::new(0.3, -0.7, 0.0).normalized() * dt * grown;
    #[rustfmt::skip]
    let cases = [
        Case { name: "grows from rest and pushes", normal: downhill, slide: 0.0, dt: 0.1, slide_after: 0.5, pushed: Vec2::new(0.05, 0.0) },
        Case { name: "a float under the limit is too steep", normal: under_limit, slide: 1.0, dt: 0.1, slide_after: 1.5, pushed: Vec2::new(0.15, 0.0) },
        Case { name: "the push is the unit level normal by dt by the grown slide", normal: leaning, slide: 2.0, dt, slide_after: grown, pushed: lean.xy() },
        Case { name: "held to twenty", normal: steep, slide: 19.9, dt: 1.0, slide_after: SLIDE_MOST, pushed: Vec2::new(SLIDE_MOST, 0.0) },
        Case { name: "above twenty made twenty", normal: steep, slide: 25.0, dt: 0.0, slide_after: SLIDE_MOST, pushed: Vec2::ZERO },
        Case { name: "under twenty kept", normal: steep, slide: 19.5, dt: 0.0, slide_after: 19.5, pushed: Vec2::ZERO },
        Case { name: "under its least, no push", normal: steep, slide: 0.0, dt: 0.001, slide_after: 0.001 * SLIDE_GROWTH, pushed: Vec2::ZERO },
        Case { name: "exactly its least, no push", normal: steep, slide: SLIDE_LEAST, dt: 0.0, slide_after: SLIDE_LEAST, pushed: Vec2::ZERO },
        Case { name: "no level part pushes along x", normal: Vec3::new(0.0, 0.0, 0.2), slide: 2.0, dt: 0.5, slide_after: 4.5, pushed: Vec2::new(2.25, 0.0) },
    ];
    for case in cases {
        let mut slide = Slide(case.slide);
        let way = displacement(
            Vec3::new(1.0, 1.0, -7.0),
            Vec2::new(1.0, 1.0),
            case.normal,
            &mut slide,
            case.dt,
        );
        assert!((slide.0 - case.slide_after).abs() < 1e-5, "{}: {slide:?}", case.name);
        assert!(way.xy().distance(case.pushed) < 1e-4, "{}: {way:?}", case.name);
        assert_eq!(way.z, -9.81, "{}", case.name);
    }
}

/// When a creature's capsule move hits something overhead, the creature's movement shall make it again with a step
/// offset of 0. [UpdateController 0x006B6880: 0x006B6A9D..0x006B6B0C; Move 0x00838240: the flag bits at 0x008382D6,
/// 0x008382DE, 0x008382EB]
#[test]
fn a_move_that_hit_overhead_is_made_again_without_a_step() {
    struct Case {
        name: &'static str,
        bits: u32,
        hit: Flags,
        again: bool,
    }
    const SIDES: Flags = Flags {
        sides: true,
        up: false,
        down: false,
    };
    const UP: Flags = Flags {
        sides: false,
        up: true,
        down: false,
    };
    const DOWN: Flags = Flags {
        sides: false,
        up: false,
        down: true,
    };
    const NONE: Flags = Flags {
        sides: false,
        up: false,
        down: false,
    };
    #[rustfmt::skip]
    let cases = [
        Case { name: "overhead", bits: 2, hit: UP, again: true },
        Case { name: "all three", bits: 1 | 2 | 4, hit: Flags { sides: true, up: true, down: true }, again: true },
        Case { name: "the sides", bits: 1, hit: SIDES, again: false },
        Case { name: "below", bits: 4, hit: DOWN, again: false },
        Case { name: "the sides and below", bits: 1 | 4, hit: Flags { sides: true, up: false, down: true }, again: false },
        Case { name: "nothing", bits: 0, hit: NONE, again: false },
        Case { name: "an unknown bit", bits: 8, hit: NONE, again: false },
    ];
    for case in cases {
        let flags = Flags::from_bits(case.bits);
        assert_eq!(flags, case.hit, "{}", case.name);
        assert_eq!(retry_step_offset(flags), case.again.then_some(0.0), "{}", case.name);
    }
}

/// When a creature with a controller is moved more than 0.05 squared, or with the flag, the creature's movement shall
/// snap it to the ground in that call. [CCCreature::OnPositionChanged 0x006B5EF0: 0x006B5F06, 0x006B5F13, 0x006B5F5C,
/// 0x006B5F61, 0x006B5F76, SnapToGround at 0x006B5F80; SetPosition's PUSH 0 at 0x00695577]
#[test]
fn a_long_move_is_snapped_to_the_ground() {
    struct Case {
        name: &'static str,
        to: Vec3,
        flag: bool,
        snaps: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "0.2 m is 0.04 squared, under", to: Vec3::new(0.2, 0.0, 0.0), flag: false, snaps: false },
        Case { name: "0.3 m is 0.09 squared, over", to: Vec3::new(0.3, 0.0, 0.0), flag: false, snaps: true },
        Case { name: "the flag snaps no move at all", to: Vec3::ZERO, flag: true, snaps: true },
        Case { name: "no move, no flag", to: Vec3::ZERO, flag: false, snaps: false },
    ];
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    for case in cases {
        assert_eq!(
            on_position_changed(&w, &crate::game::NoTables, c, Vec3::ZERO, case.to, case.flag),
            case.snaps,
            "{}",
            case.name
        );
    }
    w.place_mut(c).unwrap().placement.manual = true;
    assert!(
        !on_position_changed(
            &w,
            &crate::game::NoTables,
            c,
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            true
        ),
        "manual placement"
    );
    w.place_mut(c).unwrap().placement.manual = false;
    w.activity_mut(c).unwrap().active = false;
    assert!(
        !on_position_changed(
            &w,
            &crate::game::NoTables,
            c,
            Vec3::ZERO,
            Vec3::new(5.0, 0.0, 0.0),
            true
        ),
        "no controller"
    );
    // Through SetPosition over flat ground at z 2: what the creature ends at.
    const GROUND: crate::test_support::Collision = flat_ground(2.0);
    struct Moved {
        name: &'static str,
        to: Vec3,
        force: bool,
        ghost: bool,
        manual: bool,
        loading: bool,
        ends: Vec3,
    }
    #[rustfmt::skip]
    let moves = [
        Moved { name: "a long move, on the ground", to: Vec3::new(8.0, 1.0, 0.0), force: false, ghost: false, manual: false, loading: false, ends: Vec3::new(8.0, 1.0, 2.0) },
        Moved { name: "a short move, as given", to: Vec3::new(5.2, 0.0, 0.0), force: false, ghost: false, manual: false, loading: false, ends: Vec3::new(5.2, 0.0, 0.0) },
        Moved { name: "a ghost has no controller", to: Vec3::new(20.0, 0.0, 0.0), force: false, ghost: true, manual: false, loading: false, ends: Vec3::new(20.0, 0.0, 0.0) },
        Moved { name: "manual placement", to: Vec3::new(20.0, 0.0, 0.0), force: false, ghost: false, manual: true, loading: false, ends: Vec3::new(20.0, 0.0, 0.0) },
        Moved { name: "while loading", to: Vec3::new(20.0, 0.0, 0.5), force: false, ghost: false, manual: false, loading: true, ends: Vec3::new(20.0, 0.0, 0.5) },
        Moved { name: "its own place, forced: the handler's flag is 0", to: Vec3::new(5.0, 0.0, 0.0), force: true, ghost: false, manual: false, loading: false, ends: Vec3::new(5.0, 0.0, 0.0) },
        Moved { name: "a short move, forced", to: Vec3::new(5.1, 0.0, 0.0), force: true, ghost: false, manual: false, loading: false, ends: Vec3::new(5.1, 0.0, 0.0) },
    ];
    for m in moves {
        let mut w = World::default();
        let c = in_area(&mut w, Vec3::new(5.0, 0.0, 0.0));
        if m.ghost {
            w.creature_data_mut(c).controller.ghost = 1;
        }
        w.place_mut(c).unwrap().placement.manual = m.manual;
        if m.loading {
            w.game_mode_controller_mut()
                .set_mode_for_test(crate::gui::GameMode::Loading);
        }
        on_game(&mut w, Some(&GROUND), |g| {
            crate::world::placement::set_position(g.game.world, g.game.tables(), c, m.to, m.force)
        });
        assert_eq!(position_of(&w, c), m.ends, "{}", m.name);
    }
}

/// When a creature is snapped, the creature's movement shall put it at the ground's z, or at the search's spot where
/// its capsule overlaps there or the snap is forced. [SnapToGround 0x006B1790: 0x006B17A4, 0x006B17D1, 0x006B17DB,
/// 0x006B17E4, 0x006B1801, 0x006B1896, 0x006B18A9, 0x006B18E0, 0x006B18E7, 0x006B18FD; NearestFree's direction:
/// Vector3::Normalized 0x00451A30 at 0x006B1850, IsMoving 0x00A630E0 at 0x006B183B]
#[test]
fn a_snap_takes_the_ground_and_on_an_overlap_the_searchs_spot() {
    const PUT: Vec3 = Vec3::new(9.0, 9.0, 0.0);
    const GROUNDED: Vec3 = Vec3::new(9.0, 9.0, SNAP_GROUND);
    const FOUND: Vec3 = Vec3::new(1.0, 2.0, 3.0);
    struct Case {
        name: &'static str,
        overlap: bool,
        answer: Option<Vec3>,
        forced: bool,
        ends: Vec3,
        searched: bool,
    }
    #[rustfmt::skip]
    let cases = [
        Case { name: "no overlap: the ground, no search", overlap: false, answer: Some(FOUND), forced: false, ends: GROUNDED, searched: false },
        Case { name: "no overlap, forced: the search", overlap: false, answer: Some(FOUND), forced: true, ends: FOUND, searched: true },
        Case { name: "an overlap: the search", overlap: true, answer: Some(FOUND), forced: false, ends: FOUND, searched: true },
        Case { name: "an overlap, forced: the search", overlap: true, answer: Some(FOUND), forced: true, ends: FOUND, searched: true },
        Case { name: "a search finding none: the ground", overlap: true, answer: None, forced: false, ends: GROUNDED, searched: true },
        Case { name: "a forced search finding none: the ground", overlap: true, answer: None, forced: true, ends: GROUNDED, searched: true },
    ];
    for case in cases {
        let mut w = World::default();
        let hero = hero_in_an_area(&mut w);
        let host = SnapHost::new(case.overlap, case.answer);
        let ends = on_game(&mut w, Some(&host), |g| {
            if case.forced {
                crate::world::placement::snap_placement_forced(g.game.world, g.game.tables(), hero, PUT)
            } else {
                crate::world::placement::snap_placement(g.game.world, g.game.tables(), hero, PUT)
            }
        });
        assert_eq!(ends, case.ends, "{}", case.name);
        assert_eq!(!host.asked().is_empty(), case.searched, "{}", case.name);
    }
    // No controller, or no area: as given, nothing searched, forced or not.
    for (name, in_area) in [("no controller", true), ("in no area", false)] {
        let mut w = World::default();
        let hero = if in_area { hero_in_an_area(&mut w) } else { w.hero() };
        w.activity_mut(hero).unwrap().active = !in_area;
        let host = SnapHost::new(true, Some(FOUND));
        let ends = on_game(&mut w, Some(&host), |g| {
            (
                crate::world::placement::snap_placement(g.game.world, g.game.tables(), hero, PUT),
                crate::world::placement::snap_placement_forced(g.game.world, g.game.tables(), hero, PUT),
            )
        });
        assert_eq!(ends, (PUT, PUT), "{name}");
        assert!(host.asked().is_empty(), "{name}");
    }
    // Which search: standing, moving, moving with no direction (the normalizer's (1, 0, 0) negated, not the facing),
    // listed by a conversation but not bound (`IsMoving` 0x00A630E0 still answers moving); and one held by a scene
    // (`BindObjectForScene` 0x007F2460 turns its movement controller off at 0x007F25BD and destroys its physics controller
    // at 0x007F25EE) has no controller to snap: as given, nothing searched.
    let mut w = World::default();
    let hero = hero_in_an_area(&mut w);
    w.place_mut(hero).unwrap().set_facing(33.0);
    let host = SnapHost::new(true, Some(FOUND));
    on_game(&mut w, Some(&host), |g| {
        crate::world::placement::snap_placement(g.game.world, g.game.tables(), hero, PUT)
    });
    w.set_moving(hero, true);
    w.insert_move_direction(hero, Vec2::new(0.0, 4.0));
    on_game(&mut w, Some(&host), |g| {
        crate::world::placement::snap_placement(g.game.world, g.game.tables(), hero, PUT)
    });
    w.insert_move_direction(hero, Vec2::ZERO);
    on_game(&mut w, Some(&host), |g| {
        crate::world::placement::snap_placement(g.game.world, g.game.tables(), hero, PUT)
    });
    w.insert_move_direction(hero, Vec2::new(0.0, 4.0));
    w.insert_frozen(hero);
    on_game(&mut w, Some(&host), |g| {
        crate::world::placement::snap_placement(g.game.world, g.game.tables(), hero, PUT)
    });
    w.set_movement_enabled(hero, false);
    let held = on_game(&mut w, Some(&host), |g| {
        crate::world::placement::snap_placement(g.game.world, g.game.tables(), hero, PUT)
    });
    assert_eq!(held, PUT, "held by a scene: no controller");
    assert_eq!(
        host.asked(),
        vec![
            (GROUNDED, SNAP_REACH, None),
            (GROUNDED, NEAREST_FREE_REACH, Some(Vec2::new(0.0, -1.0))),
            (GROUNDED, NEAREST_FREE_REACH, Some(Vec2::new(-1.0, 0.0))),
            (GROUNDED, NEAREST_FREE_REACH, Some(Vec2::new(0.0, -1.0))),
        ]
    );
    assert_eq!((SNAP_REACH, NEAREST_FREE_REACH), (10.0, 1.0));
    // The void a forced snap leaves and an unforced one keeps.
    let void = crate::test_support::Collision {
        capsule_overlaps: Some(false),
        controllers_overlap: Some(false),
        snap: Some(Some(Vec3::new(1.0, 2.0, 0.0))),
        ..Default::default()
    };
    let mut w = World::default();
    let hero = hero_in_an_area(&mut w);
    let ends = on_game(&mut w, Some(&void), |g| {
        (
            crate::world::placement::snap_placement(g.game.world, g.game.tables(), hero, PUT),
            crate::world::placement::snap_placement_forced(g.game.world, g.game.tables(), hero, PUT),
        )
    });
    assert_eq!(ends, (PUT, Vec3::new(1.0, 2.0, 0.0)));
}

/// When a creature is destroyed, the creature's movement shall release its anim controller, leaving it not drawn so its
/// clip events are dropped. [ReleaseAnimController 0x00A630C0: 0x00A630C8, 0x00A630D2, 0x00A630D9;
/// ReleaseAnimationState 0x006A06B0]
#[test]
fn a_destroyed_creature_is_not_drawn_and_its_events_are_dropped() {
    let mut w = World::default();
    let c = in_area(&mut w, Vec3::ZERO);
    let other = beside(&mut w, c, Vec3::ZERO);
    crate::world::objects::scene::set_visible(
        &mut crate::scripting::delivery::functions(&mut w).game,
        c,
        true,
        0.0,
        0.0,
    );
    assert!(crate::world::objects::scene::controller_drawn(&w, c) && crate::ai::movement::on_anim_event(&w, c));
    assert!(w.destroy(c).is_some());
    assert!(w.get(c).is_none());
    assert!(!crate::world::objects::scene::controller_drawn(&w, c) && !crate::ai::movement::on_anim_event(&w, c));
    assert!(w.destroy(c).is_none(), "a second release does nothing");
    assert!(w.get(other).is_some(), "another creature is untouched");
}
