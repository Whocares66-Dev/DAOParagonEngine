use super::*;
use crate::game::combat::projectile::ARROW_MASK;
use crate::game::effects::projectiles::DYNAMIC_MASK;

/// The segments the first step of an [`aimed_world`] flight asks the host's `RaycastObjectIds` for.
fn rays_asked(point: Vec3, speed: f32, width: f32) -> Vec<(Vec3, Vec3)> {
    let (mut w, _, _) = aimed_world(point, speed, width);
    launch(&mut w);
    let mut asked = Vec::new();
    frame_with(&mut w, 0.1, &mut |_, _, _| None, &mut |_, a, b, _| {
        asked.push((a, b));
        Vec::new()
    });
    asked
}

/// If a projectile's row has no StaticCollisions, then the projectile shall never ask the host's static ray, and flies
/// its step. [CProjectile::SweepCollision 0x007E8C10: the JZ at 0x007E8C6D]
#[test]
fn a_row_without_static_collisions_asks_no_static_ray() {
    let (mut w, id, _, _) = sweep_world(sweeping(false, false, 0.0), false);
    launch(&mut w);
    frame_with(
        &mut w,
        0.1,
        &mut |_, _, _| panic!("no static ray"),
        &mut |_, _, _, _| panic!("no object ray"),
    );
    assert!(w.projectile(id).unwrap().in_flight());
    assert!(near(position_of(&w, id), Vec3::new(1.0, 0.0, 0.0)));
}

/// When the static ray of a step meets a wall, the projectile shall immediately end its flight at the hit point, and
/// ask no object ray that step. [SweepCollision 0x007E8C10: 0x007E8CB6; the mask ARROW_MASK]
#[test]
fn a_wall_ends_the_flight_at_the_hit_point() {
    let (mut w, id, _, _) = sweep_world(sweeping(true, true, 0.0), false);
    launch(&mut w);
    let mut masks = Vec::new();
    let ended = frame_with(
        &mut w,
        0.1,
        &mut |_, _, mask| {
            masks.push(mask);
            Some((Vec3::new(0.5, 0.0, 0.0), Struck::Wall { surface: None }))
        },
        &mut |_, _, _, _| panic!("a wall's step asks no object ray"),
    );
    assert_eq!(masks, [ARROW_MASK]);
    let [(gone, Some(arrived))] = &ended[..] else {
        panic!("{ended:?}")
    };
    assert_eq!(*gone, id);
    assert!(near(arrived.at, Vec3::new(0.5, 0.0, 0.0)), "{:?}", arrived.at);
}

/// When the static ray of a step meets an object, the projectile shall end its flight in that update unless the object
/// is its target or caster. [SweepCollision 0x007E8C10: 0x007E8CF2..0x007E8D0D, the JZs at 0x007E8CFF, 0x007E8D07]
#[test]
fn an_object_in_the_way_ends_the_flight_unless_it_is_the_target_or_caster() {
    struct Case {
        case: &'static str,
        hit: u32,
        flies_on: bool,
    }

    let (w, id, _, target) = sweep_world(sweeping(true, true, 0.0), true);
    let caster = w.projectile(id).unwrap().owner;
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "another object", hit: 77, flies_on: false },
        Case { case: "its target", hit: target, flies_on: true },
        Case { case: "its caster", hit: caster, flies_on: true },
    ];
    for Case { case, hit, flies_on } in cases {
        let (mut w, id, _, _) = sweep_world(sweeping(true, true, 0.0), true);
        launch(&mut w);
        let mut swept = 0;
        let mut ray = |_: Vec3, _: Vec3, _: u32| Some((Vec3::new(9.0, 0.0, 0.0), Struck::Object(hit)));
        frame_with(&mut w, 0.1, &mut ray, &mut |_, _, _, _| {
            swept += 1;
            Vec::new()
        });
        assert_eq!(w.projectile(id).is_some_and(Projectile::in_flight), flies_on, "{case}");
        if flies_on {
            assert_eq!(swept, 1, "{case}: the object sweep runs that step");
        }
    }
}

/// When a step ends the flight on a static stop, the projectile shall immediately draw the C runtime's rand once and no
/// other stream; a clear step draws none. [CProjectile::ComputeStuckPosition 0x007E6A80: rand 0x008E6A8E at 0x007E6A90]
#[test]
fn a_stop_draws_the_c_runtimes_rand_once() {
    // Row 5 is swept (StaticCollisions).
    let (mut w, p, _) = fired_by_placeable(|f, me| fire_at(f, 5, Vec3::new(0.0, 20.0, 0.0), me));
    let before = *w.random();
    // The launch, then a step through clear air.
    for _ in 0..2 {
        clear_frame_of(&mut w, FRAME);
    }
    assert!(w.get(p).is_some());
    assert_eq!(*w.random(), before, "no stop, no draw");
    let mut wall = |_: Vec3, to: Vec3, _: u32| Some((to, Struck::Wall { surface: None }));
    frame_with(&mut w, FRAME, &mut wall, &mut |_, _, _, _| Vec::new());
    assert!(
        w.projectile(p).is_some_and(|proj| proj.phase == Phase::Removed),
        "wall stop enters Removed phase for impact delivery"
    );
    let mut after = before;
    after.crt_rand();
    assert_eq!(
        *w.random(),
        after,
        "one draw of the C runtime's rand, nothing else moved"
    );
    clear_frame_of(&mut w, FRAME);
    assert!(w.get(p).is_none(), "removed projectile is destroyed on the next update");
}

/// If a projectile's row has no DynamicCollisions, then the projectile shall never ask an object ray nor raise an
/// impact on its way. [SweepCollision 0x007E8C10: the JZ at 0x007E8D3E]
#[test]
fn a_row_without_dynamic_collisions_strikes_nothing_on_its_way() {
    let (mut w, id, _, _) = sweep_world(sweeping(false, false, 0.0), false);
    launch(&mut w);
    frame_with(&mut w, 0.1, &mut |_, _, _| None, &mut |_, _, _, _| {
        panic!("no object ray")
    });
    assert!(w.projectile(id).unwrap().hits.is_empty());
    assert!(impacts(&mut w).is_empty());
}

/// When a DynamicCollisions row steps, the projectile shall immediately ask the host's object ray under 0x20002 from
/// its old position to its new. [SweepCollision 0x007E8C10: 0x007E8D5A..0x007E8D71]
#[test]
fn the_object_ray_runs_along_the_step() {
    let (mut w, _, _, _) = sweep_world(sweeping(false, true, 0.0), false);
    launch(&mut w);
    let mut asked = Vec::new();
    frame_with(&mut w, 0.1, &mut |_, _, _| None, &mut |_, a, b, mask| {
        asked.push((a, b, mask));
        Vec::new()
    });
    let [(a, b, mask)] = asked[..] else { panic!("{asked:?}") };
    assert_eq!(mask, DYNAMIC_MASK);
    assert!(near(a, Vec3::ZERO) && near(b, Vec3::new(1.0, 0.0, 0.0)), "{a:?} {b:?}");
}

/// When a DynamicCollisions row's model is wider than the float 0.1, the projectile shall immediately ask two more
/// object rays a step, beside its own. [SweepCollision 0x007E8C10: the double 0x00AE7D70 compared at 0x007E8D7C]
#[test]
fn a_wide_model_asks_two_side_rays() {
    struct Case {
        case: &'static str,
        width: f32,
        rays: usize,
    }
    #[rustfmt::skip]
    const CASES: [Case; 6] = [
        Case { case: "half a metre", width: 0.5, rays: 3 },
        Case { case: "just over the limit", width: 0.1_f32.next_up(), rays: 3 },
        Case { case: "at the limit", width: 0.1, rays: 1 },
        Case { case: "under it", width: 0.099, rays: 1 },
        Case { case: "none", width: 0.0, rays: 1 },
        Case { case: "a NaN", width: f32::NAN, rays: 1 },
    ];

    let point = Vec3::new(20.0, 0.0, 0.0);
    for Case { case, width, rays } in CASES {
        assert_eq!(rays_asked(point, 10.0, width).len(), rays, "{case}");
    }
}

/// When a wide model asks its side rays, the projectile shall shift both ends by normalize(normalize(step) x UnitZ) x
/// width, added then taken off, (1, 0, 0) for a step of no direction. [SweepCollision 0x007E8C10:
/// 0x007E8DA5..0x007E8DFB; Vector3::Normalized 0x00451A30]
#[test]
fn the_side_rays_are_shifted_level_across_the_step() {
    struct Case {
        case: &'static str,
        point: Vec3,
        speed: f32,
        side: Vec3,
    }
    #[rustfmt::skip]
    let cases: [Case; 3] = [
        Case { case: "a step along (3, 4, 2)", point: Vec3::new(30.0, 40.0, 20.0), speed: 10.0, side: Vec3::new(0.4, -0.3, 0.0) },
        Case { case: "a vertical step", point: Vec3::new(0.0, 0.0, 20.0), speed: 10.0, side: Vec3::new(0.5, 0.0, 0.0) },
        Case { case: "half a millimetre along y", point: Vec3::new(0.0, 20.0, 0.0), speed: 0.005, side: Vec3::new(0.0, -0.5, 0.0) },
    ];
    for Case {
        case,
        point,
        speed,
        side,
    } in cases
    {
        let asked = rays_asked(point, speed, 0.5);
        let [(from, to), plus, minus] = asked[..] else {
            panic!("{case}: {asked:?}")
        };
        assert!(near(from, Vec3::ZERO), "{case}: {asked:?}");
        assert!(near(plus.0, side) && near(plus.1, to + side), "{case}: {asked:?}");
        assert!(near(minus.0, -side) && near(minus.1, to - side), "{case}: {asked:?}");
    }
}

/// When a step's object rays find objects, the projectile shall immediately raise its impact with them in the order
/// found, each once, less its target, its caster and those it struck before. [SweepCollision 0x007E8C10:
/// RaycastObjectIds 0x00648FC0; 0x007E8F90..0x007E8FF4, RaiseImpact 0x007E89F0 at 0x007E900D]
#[test]
fn the_objects_found_are_struck_once_in_order() {
    // Three rays' answers merged without repeats.
    let (mut w, _, receiver) = aimed_world(Vec3::new(20.0, 0.0, 0.0), 10.0, 0.5);
    launch(&mut w);
    let mut answers = vec![vec![905, 906], vec![906, 907], vec![908, 905]].into_iter();
    frame_with(&mut w, 0.1, &mut |_, _, _| None, &mut |_, _, _, _| {
        answers.next().expect("three rays")
    });
    let merged = impacts(&mut w);
    assert_eq!(
        merged,
        [(receiver, vec![receiver, 905, 906, 907, 908])],
        "the rays' ids merged in order"
    );
    // Those struck before, the target and the caster left out.
    let (mut w, id, receiver, target) = sweep_world(sweeping(false, true, 0.0), true);
    let caster = w.projectile(id).unwrap().owner;
    w.projectile_mut(id).unwrap().hits = vec![902];
    launch(&mut w);
    struck_frame(&mut w, &[901, 902, target, caster, 903]);
    assert_eq!(
        impacts(&mut w),
        [(receiver, vec![receiver, 901, 903])],
        "the struck, target and caster left out"
    );
    // Over the flight: each struck once.
    let (mut w, id, receiver, _) = sweep_world(sweeping(false, true, 0.0), false);
    launch(&mut w);
    struck_frame(&mut w, &[31]);
    struck_frame(&mut w, &[31, 32]);
    assert_eq!(w.projectile(id).unwrap().hits, [31, 32]);
    let over = impacts(&mut w);
    assert_eq!(
        over,
        [(receiver, vec![receiver, 31]), (receiver, vec![receiver, 32])],
        "once over the flight"
    );
}

/// If a step's object rays find no object once its target, caster and those struck before are left out, then the
/// projectile shall raise no impact. [SweepCollision 0x007E8C10: the empty test at 0x007E8FFD, JNZ 0x007E9004]
#[test]
fn no_object_left_raises_no_impact() {
    let (mut w, id, _, target) = sweep_world(sweeping(false, true, 0.0), false);
    launch(&mut w);
    struck_frame(&mut w, &[]);
    struck_frame(&mut w, &[target]);
    assert!(impacts(&mut w).is_empty());
    assert!(w.projectile(id).unwrap().hits.is_empty());
}

/// When a step's object rays strike objects, the projectile shall fly its whole step on. [SweepCollision 0x007E8C10:
/// the dynamic part answers 0 at 0x007E9092]
#[test]
fn objects_struck_do_not_stop_the_flight() {
    let (mut w, id, _, _) = sweep_world(sweeping(false, true, 0.0), false);
    launch(&mut w);
    struck_frame(&mut w, &[31, 32]);
    assert!(w.projectile(id).unwrap().in_flight());
    assert!(near(position_of(&w, id), Vec3::new(1.0, 0.0, 0.0)));
}

/// When a trap's bolt flies through a scene of creatures, the projectile shall strike, once each, the creatures the
/// host's object rays along its steps report, and never its own target on its way. [SweepCollision 0x007E8C10, part 2:
/// 0x007E8D71, 0x007E8D87, 0x007E8FE4]
#[test]
fn a_bolt_strikes_the_creatures_its_rays_pass_through() {
    struct Case {
        case: &'static str,
        row: i32,
        in_way: bool,
        beside: bool,
        aimed: bool,
        expect: &'static [&'static str],
    }
    #[rustfmt::skip]
    let cases = [
        Case { case: "a narrow bolt strikes the one in its path", row: NARROW_ROW, in_way: true, beside: true, aimed: false, expect: &["in the way"] },
        Case { case: "a narrow bolt misses the one beside", row: NARROW_ROW, in_way: false, beside: true, aimed: false, expect: &[] },
        Case { case: "a wide bolt's side ray strikes the one beside", row: WIDE_ROW, in_way: false, beside: true, aimed: false, expect: &["beside"] },
        Case { case: "the target is not struck on the way", row: NARROW_ROW, in_way: true, beside: false, aimed: true, expect: &[] },
    ];
    for Case {
        case,
        row,
        in_way,
        beside,
        aimed,
        expect,
    } in cases
    {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let hero = w.hero();
        w.put_in_area(hero, area);
        w.place_mut(hero).unwrap().position = APART;
        let trap = w.add(ObjectType::Placeable, "trap", "t", area, Vec3::ZERO);
        let mut names = Vec::new();
        let mut target = OBJECT_INVALID;
        if in_way {
            let c = w.add(ObjectType::Creature, "w", "w", area, Vec3::new(0.0, HALFWAY, 0.0));
            names.push((c, "in the way"));
            if aimed {
                target = c;
            }
        }
        if beside {
            let c = w.add(ObjectType::Creature, "b", "b", area, Vec3::new(WIDE, HALFWAY, 0.0));
            names.push((c, "beside"));
        }
        let to = Vec3::new(0.0, PATH_END, 0.0);
        rule(&mut w, Some(&Projectiles), |f| {
            crate::game::effects::projectiles::fire_projectile(
                f.game.world,
                f.game.tables,
                row,
                Vec3::ZERO,
                to,
                target,
                0,
                false,
                trap,
            )
        });
        let asked = std::cell::RefCell::new(Vec::new());
        while w.clock().now < FLOWN {
            let mut objects = creature_shapes(&asked);
            frame_with(&mut w, FRAME, &mut |_, _, _| None, &mut objects);
        }
        let rays = if row == WIDE_ROW { WIDE_RAYS } else { NARROW_RAYS };
        assert_eq!(asked.borrow().len() % rays, 0, "{case}: rays a step");
        assert!(asked.borrow().iter().all(|r| r.2 == DYNAMIC_MASK), "{case}");
        let mut struck = Vec::new();
        for (_, _, e) in due(&mut w) {
            // The landing's object 1 is the record's target, -1 (0x007E88A8), not one struck.
            struck.extend(
                e.data
                    .objects()
                    .iter()
                    .skip(1)
                    .copied()
                    .filter(|&o| o != OBJECT_INVALID),
            );
        }
        let name = |o: &u32| names.iter().find(|(c, _)| c == o).map_or("another", |(_, n)| *n);
        let struck: Vec<&str> = struck.iter().map(name).collect();
        assert_eq!(struck, expect, "{case}");
    }
}

/// Fixture: the least squared length a segment's step is divided by, so a point has no direction.
const MIN_SPAN: f32 = 1e-9;

/// Fixture: how near a segment passes the test scene's shape of a creature for the scene to report it, m.
const SHAPE_RADIUS: f32 = 0.5;

/// The host's `RaycastObjectIds` over a test scene of one round shape for each creature of `world` (alive or not): the
/// ids of those a segment passes within [`SHAPE_RADIUS`] of in the plane, nearest the start first, and the masks and
/// segments asked.
fn creature_shapes(
    asked: &std::cell::RefCell<Vec<(Vec3, Vec3, u32)>>,
) -> impl FnMut(&World, Vec3, Vec3, u32) -> Vec<u32> {
    move |world, from, to, mask| {
        let shapes: Vec<(u32, Vec3)> = world
            .ids()
            .into_iter()
            .filter_map(|id| {
                world
                    .get(id)
                    .filter(|o| o.kind == ObjectType::Creature)
                    .and(world.place(id))
                    .map(|o| (id, o.position))
            })
            .collect();
        asked.borrow_mut().push((from, to, mask));
        let mut met: Vec<(f32, u32)> = shapes
            .iter()
            .filter_map(|&(id, at)| {
                let d = [to.x - from.x, to.y - from.y];
                let along = (((at.x - from.x) * d[0] + (at.y - from.y) * d[1])
                    / (d[0] * d[0] + d[1] * d[1]).max(MIN_SPAN))
                .clamp(0.0, 1.0);
                let nearest = [from.x + d[0] * along, from.y + d[1] * along];
                ((nearest[0] - at.x).hypot(nearest[1] - at.y) <= SHAPE_RADIUS).then_some((along, id))
            })
            .collect();
        met.sort_by(|a, b| a.0.total_cmp(&b.0));
        met.into_iter().map(|(_, id)| id).collect()
    }
}

/// Fixture: where the wide-model test's creature stands along the path, the path's end, the frame and the time flown,
/// in m, m, s, s.
const HALFWAY: f32 = 10.0;

/// Fixture: where the path ends, m.
const PATH_END: f32 = 20.0;

/// Fixture: how long the flight is run, s.
const FLOWN: f64 = 3.0;

/// Fixture: where the hero stands, clear of the path.
const APART: Vec3 = Vec3::new(100.0, 100.0, 0.0);

/// Fixture: the prj_base row of a model as narrow as a script's.
const NARROW_ROW: i32 = 7;

/// Fixture: the rays a step casts for a narrow model and for a wide one (the step's own and a pair across it).
const NARROW_RAYS: usize = 1;

/// Fixture: the same for a wide model.
const WIDE_RAYS: usize = 3;
