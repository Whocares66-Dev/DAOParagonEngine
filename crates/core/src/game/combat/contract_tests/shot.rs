//! The combat page's requirements: a shot's arrow, from the clip's load event to its arrival, as the projectile manager
//! flies it (`CProjectile`, `CProjectileManager`), and the events its shooter's script is given.

use super::*;
use crate::game::combat::attack::RESULT_MISS;
use crate::game::combat::attack::attack_record::Hand;
use crate::game::combat::projectile::{Flying, LONGEST_FLIGHT, RESULT_BLOCKED, Struck, block_arrow};
use crate::game::combat::projectile_manager::pick_target_hook;
use crate::game::effects::projectiles::{Arrived, Projectile, ProjectileHost};
use crate::scripting::events::EventData;
use crate::scripting::value::OBJECT_INVALID;

/// Fixture: the record's damage effect, and the arrow's prj_base row.
const EFFECT: i32 = 4;
const ROW: i32 = 1;

/// Fixture: a straight prj_base flight at 60 m/s, swept against the level.
const FLOWN: crate::game::combat::ability::Flight = crate::game::combat::ability::Flight {
    initial: 60.0,
    acceleration: 0.0,
    min: 60.0,
    top: 60.0,
    simulation: false,
    mass: 0.0,
    static_collisions: true,
    dynamic_collisions: false,
    length: 0.0,
    width: 0.0,
};

/// When a shooter's arrow is loaded, the projectile manager shall start it with no hook and no roll where the load made
/// it with no target, and else with the hook its attack record's result picks; the load shall make the arrow with no
/// target, aimed where the target stands, where the target is there but not active, and keep the target's id where it
/// names no object. [CCCreature::OnAnimEventProjectileLoad 0x006B6F60: the IsActive call at 0x006B7161 (0x00699FA0);
/// CProjectileManager::StartProjectile 0x00679B10: `targetId == -1` returns before the pick]
#[test]
fn a_loaded_arrow_has_no_target_and_no_hook_where_its_target_is_not_active() {
    use crate::game::combat::projectile_manager::start_hook;
    /// Fixture: an id that names no object.
    const GONE: u32 = 0x7FFF_0000;
    assert_eq!(start_hook(OBJECT_INVALID, 1, || panic!("no roll with no target")), 0);
    assert_eq!(start_hook(7, 0, || 13), pick_target_hook(0, || 13));
    let (mut w, shooter, target) = stage(5.0, 1);
    w.activity_mut(target).unwrap().deactivating = true;
    let before = *w.random();
    let id = load(&mut w, shooter, target);
    let p = w.projectile(id).unwrap();
    assert_eq!(
        (p.target, p.point, p.hook),
        (OBJECT_INVALID, Vec3::new(5.0, 0.0, 0.0), 0)
    );
    assert_eq!(p.caster_hook, 0, "an attack's arrow is held at Prop01");
    assert_eq!(*w.random(), before, "no hook drawn");
    let (mut w, shooter, _) = stage(5.0, 1);
    let mut expected = *w.random();
    let hook = pick_target_hook(1, || expected.crt_rand());
    let id = load(&mut w, shooter, GONE);
    let p = w.projectile(id).unwrap();
    assert_eq!(
        (p.target, p.hook),
        (GONE, hook),
        "an id naming no object is kept and draws its hook"
    );
}

/// A shooter at the origin and its target `far` metres along x, in the hero's area, the shooter's main hand's record
/// `result` on the target with damage effect [`EFFECT`].
fn stage(far: f32, result: i32) -> (World, u32, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.place_mut(hero).unwrap().area = area;
    let shooter = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
    let target = crate::test_support::creature(&mut w, area, 1, Vec3::new(far, 0.0, 0.0));
    w.creature_data_mut(shooter).attack.hands[0] = Hand {
        result,
        target,
        effect: EFFECT,
    };
    (w, shooter, target)
}

/// The clip's "Projectile Load": the arrow made, flown with [`FLOWN`].
fn load(w: &mut World, shooter: u32, target: u32) -> u32 {
    let id =
        crate::game::effects::projectiles::load_attack_projectile(w, None, shooter, target, ROW).expect("an arrow");
    w.projectile_mut(id).unwrap().flight = Some(FLOWN);
    id
}

/// The clip's "Projectile Fire": the oldest loaded arrow loosed.
fn fire(w: &mut World, shooter: u32) {
    let mut f = crate::scripting::delivery::functions(w);
    if let Some(id) = crate::game::combat::ability::projectile_launched(&mut f.game, shooter, None) {
        crate::game::effects::projectiles::launch_projectile(&mut f.game, id);
    }
}

/// A level whose ray meets `stopper` where a step reaches that x, and the flights' ends it was told.
#[derive(Default)]
struct Level {
    stopper: Option<(f32, Struck)>,
    ended: Vec<Option<Arrived>>,
}

impl ProjectileHost for Level {
    fn ray(&mut self, from: Vec3, to: Vec3, _: u32) -> Option<(Vec3, Struck)> {
        self.stopper
            .filter(|(x, _)| to.x >= *x)
            .map(|(x, struck)| (Vec3::new(x, from.y, from.z), struck))
    }
    fn objects(&mut self, _: &World, _: Vec3, _: Vec3, _: u32) -> Vec<u32> {
        Vec::new()
    }
    fn met_wall(&mut self, _: &Projectile, _: Vec3, _: i32) {}
    fn ended(&mut self, _: &World, _: u32, _: &Projectile, arrival: Option<Arrived>) {
        self.ended.push(arrival);
    }
}

/// One frame of the projectile manager's update, 0.05 s on: the ATTACK_IMPACT events given to `to` in it.
fn frame(w: &mut World, level: &mut Level, to: u32) -> Vec<EventData> {
    w.clock_mut().now += 0.05;
    crate::game::combat::projectile_manager::update_projectiles(
        &mut crate::scripting::delivery::functions(w).game,
        level,
    );
    w.take_due_for_test()
        .into_iter()
        .filter(|(at, e)| *at == to && e.kind == crate::game::combat::attack::ATTACK_IMPACT)
        .map(|(_, e)| e)
        .collect()
}

/// The arrow's flight, as it stands.
fn flying(w: &World, id: u32) -> Flying {
    w.projectile(id).unwrap().flying
}

/// When a shot's clip reaches its load event with ammunition, the creature shall immediately hand its main hand's
/// record to the arrow and hold {0, -1, -1} itself. [OnAnimEventProjectileLoad 0x006B6F60]
#[test]
fn at_the_load_the_main_hands_record_is_the_arrows() {
    let (mut w, shooter, target) = stage(5.0, 1);
    load(&mut w, shooter, target);
    assert_eq!(w.creature_data(shooter).attack.hands[0], Hand::RESET);
}

/// When a shot's arrow arrives, the projectile manager shall immediately queue one ATTACK_IMPACT to the shooter from
/// the arrow, with its record, base item, place and heading, and none before. [CProjectile::Arrive 0x007E90B0,
/// RaiseAttackImpact 0x007E87C0; the place to 1 cm, the heading to 1e-4]
#[test]
fn a_shots_attack_impact_comes_from_its_arrow_when_it_arrives() {
    let (mut w, shooter, target) = stage(5.0, 1);
    let arrow = load(&mut w, shooter, target);
    fire(&mut w, shooter);
    let mut level = Level::default();
    let mut given = Vec::new();
    for frame_number in 0.. {
        let impacts = frame(&mut w, &mut level, shooter);
        if w.get(arrow).is_some() {
            assert!(impacts.is_empty(), "nothing before the arrival, frame {frame_number}");
            continue;
        }
        given = impacts;
        break;
    }
    let [impact] = &given[..] else {
        panic!("one ATTACK_IMPACT at the arrival: {given:?}");
    };
    assert_eq!(impact.creator, arrow);
    assert_eq!(impact.data.objects(), [shooter, target]);
    // The ammunition's base item: none here, 0.
    assert_eq!(impact.data.ints(), [1, EFFECT, 0]);
    // It flies straight from the shooter's hand height to where the target stands.
    let aim = Vec3::new(5.0, 0.0, 0.0);
    assert!(
        impact
            .data
            .get(crate::scripting::event_types::attack_impact::AT)
            .distance(aim)
            < 0.011,
        "{:?}",
        impact.data.vectors()
    );
    let way = (aim - Vec3::Z * crate::game::swing::ARROW_LAUNCH_HEIGHT).normalized();
    let heading = impact.data.get(crate::scripting::event_types::attack_impact::HEADING);
    assert!(heading.distance(way) < 1e-4, "{heading:?}");
    assert!(matches!(level.ended[..], [Some(_)]));
}

/// If an arrow has flown over 1000 m when its update comes, then the projectile manager shall end it with no impact;
/// a tie or a distance not a number flies on. [CProjectile::Update 0x007E9630: 0x007E9633..0x007E9644]
#[test]
fn an_arrow_flown_past_1000_m_ends_with_no_impact() {
    // (case, the distance flown before the frame, ended at that frame)
    #[rustfmt::skip]
    let cases = [
        ("over 1000 m: ended", LONGEST_FLIGHT + 1.0, true),
        ("exactly 1000 m: flown on", LONGEST_FLIGHT, false),
        ("a distance not a number: flown on", f32::NAN, false),
        ("the step that takes it past 1000 m is flown", LONGEST_FLIGHT - 1.0, false),
    ];
    for (case, flown, ended) in cases {
        let (mut w, shooter, target) = stage(5.0, 1);
        let arrow = load(&mut w, shooter, target);
        fire(&mut w, shooter);
        let mut level = Level::default();
        frame(&mut w, &mut level, shooter);
        let mut flight = flying(&w, arrow);
        flight.flown = flown;
        w.projectile_mut(arrow).unwrap().flying = flight;
        assert!(frame(&mut w, &mut level, shooter).is_empty(), "{case}: no impact");
        assert_eq!(w.get(arrow).is_none(), ended, "{case}");
        assert_eq!(level.ended, if ended { vec![None] } else { vec![] }, "{case}");
    }
}

/// When an arrow is stopped by a wall or by an object that is neither its target nor its shooter, the projectile
/// manager shall give its impact the result 5, a miss keeping its 3. [CProjectile::UpdateFlying 0x007E9170,
/// 0x007E949B..0x007E94AB]
#[test]
fn a_stopped_arrow_is_blocked_unless_it_missed() {
    // (case, the result, what stops it, the result in the impact)
    #[rustfmt::skip]
    let cases = [
        ("a hit stopped by a wall", 1, Struck::Wall { surface: None }, RESULT_BLOCKED),
        ("a hit stopped by an object in the way", 1, Struck::Object(0), RESULT_BLOCKED),
        ("a miss stopped by a wall", RESULT_MISS, Struck::Wall { surface: None }, RESULT_MISS),
    ];
    for (case, result, struck, wanted) in cases {
        let (mut w, shooter, target) = stage(30.0, result);
        let area = w.place(shooter).unwrap().area;
        let in_the_way = crate::test_support::creature(&mut w, area, 2, Vec3::new(12.0, 0.0, 0.0));
        let struck = match struck {
            Struck::Object(_) => Struck::Object(in_the_way),
            wall => wall,
        };
        load(&mut w, shooter, target);
        fire(&mut w, shooter);
        let mut level = Level {
            stopper: Some((12.0, struck)),
            ..Default::default()
        };
        let mut given = Vec::new();
        for _ in 0..40 {
            given.extend(frame(&mut w, &mut level, shooter));
            if !level.ended.is_empty() {
                break;
            }
        }
        let [impact] = &given[..] else {
            panic!("{case}: one impact: {given:?}");
        };
        assert_eq!(
            impact.data.get(crate::scripting::event_types::attack_impact::RESULT),
            wanted,
            "{case}"
        );
    }
}

/// When a stop blocks an arrow, the projectile shall immediately make each hand's result 5, a miss's 3 and a hand of no
/// result's 0 kept. [UpdateFlying 0x007E94AB]
#[test]
fn a_stop_blocks_each_hand_that_would_have_hit() {
    // (case, the hand's result, after the stop)
    let cases = [
        ("a hit", 1, RESULT_BLOCKED),
        ("a miss", RESULT_MISS, RESULT_MISS),
        ("no attack with that hand", 0, 0),
    ];
    for (case, result, after) in cases {
        let mut swing = crate::game::combat::attack::tests_support::swing_of(result);
        block_arrow(&mut swing);
        assert_eq!(swing.hands[0].result, after, "{case}");
    }
}

/// When a miss's arrow is fired, the projectile manager shall immediately give it no target and an aim 1000 m out, to a
/// metre (the scatter's 0.2 to 1.0 m off the usual aim). [CProjectile::ScatterMissAim 0x007E76D0 within Launch
/// 0x007E80E0]
#[test]
fn a_miss_flies_at_a_point_1000_m_out_with_no_target() {
    let (mut w, shooter, target) = stage(5.0, RESULT_MISS);
    let arrow = load(&mut w, shooter, target);
    fire(&mut w, shooter);
    let p = w.projectile(arrow).cloned().unwrap();
    assert_eq!(p.target, OBJECT_INVALID);
    let out = p.point.distance(p.flying.at);
    assert!((out - LONGEST_FLIGHT).abs() < 1.0, "{out}");
}

/// When a creature's command ends, the creature shall immediately delete its loaded, unfired arrow with no event, and
/// leave a fired one to the manager, its impact to come. [Commands::ReleaseLookAtAndProjectiles 0x00745D70,
/// CProjectileManager::RemoveProjectile 0x00679B90]
#[test]
fn a_commands_end_lets_go_of_an_unfired_arrow_and_not_of_one_in_flight() {
    let end = |w: &mut World, shooter: u32| {
        w.end_shared_creature(
            shooter,
            &crate::game::commands::CommandData::default(),
            crate::game::commands::CLEARED,
        );
    };
    let (mut w, shooter, target) = stage(5.0, 1);
    let arrow = load(&mut w, shooter, target);
    end(&mut w, shooter);
    assert!(w.get(arrow).is_none(), "let go before the fire");
    let mut level = Level::default();
    assert!(frame(&mut w, &mut level, shooter).is_empty());
    assert!(level.ended.is_empty(), "deleted, not arrived");

    let (mut w, shooter, target) = stage(5.0, 1);
    let arrow = load(&mut w, shooter, target);
    fire(&mut w, shooter);
    end(&mut w, shooter);
    assert!(w.get(arrow).is_some(), "the manager's after the fire");
    let mut given = Vec::new();
    for _ in 0..10 {
        given.extend(frame(&mut w, &mut level, shooter));
    }
    assert_eq!(given.len(), 1, "its impact still comes: {given:?}");
}

/// When a started arrow picks its target's hook, the projectile manager shall immediately take 5 for a result of 3 with
/// no roll, 5 or 6 by roll % 2 for a 4, else one of ten by roll % 10. [PickTargetHook 0x006797D0, InitTargetHookTables
/// 0x00679840: 0x0067985D..0x00679995]
#[test]
fn an_arrow_sticks_to_a_hook_its_attacks_result_picks() {
    /// The ten hooks of every other result, in the table's order (0x0067985D..0x00679935).
    const TEN: [u32; 10] = [1, 8, 9, 4, 10, 14, 11, 15, 18, 21];
    assert_eq!(
        pick_target_hook(RESULT_MISS, || panic!("a table of one needs no roll")),
        5
    );
    // (case, the result, the roll, the hook)
    let cases = [
        ("a 4 at roll 0", 4, 0, 5),
        ("a 4 at roll 1", 4, 1, 6),
        ("a 4 at roll 8", 4, 8, 5),
        ("a 4 at roll 9", 4, 9, 6),
        ("a 3 whatever the roll", RESULT_MISS, 12345, 5),
        ("a 2 at roll 23", 2, 23, TEN[3]),
    ];
    for (case, result, roll, hook) in cases {
        assert_eq!(pick_target_hook(result, || roll), hook, "{case}");
    }
    for (roll, hook) in TEN.iter().enumerate() {
        for result in [0, 1] {
            assert_eq!(
                pick_target_hook(result, || roll as u32),
                *hook,
                "result {result}, roll {roll}"
            );
            assert_eq!(
                pick_target_hook(result, || roll as u32 + 10),
                *hook,
                "result {result}, roll {roll} + 10"
            );
        }
    }
}
