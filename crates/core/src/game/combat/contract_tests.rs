//! The combat page's contract for a creature's standing in a fight and for a shot's projectile (part 5, properties 6 to 8,
//! 10 and 11), a property a test, at the boundary a script observes: the script commands that set the combat state and
//! read and write the threat table, the creature's update, and a shot's arrow made at its load event, loosed at its fire
//! event and flown by the projectile manager's update, with the events its shooter's script is given. The attack's
//! properties (1 to 5 and 12) are `attack/contract_tests.rs`'s. Each property is
//! exact (a command queued, an order, an index) unless its test says it is to a tolerance.

use crate::game::combat::combat_state::{ENTER, EXIT};
use crate::game::combat::tests::call;
use crate::game::commands::{CommandData, PLAY_ANIMATION, SHEATHING, WAIT};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    CLEAR_ALL_COMMANDS, GET_COMBAT_STATE, GET_THREAT_ENEMY, GET_THREAT_TABLE_SIZE, GET_THREAT_VALUE_BY_INDEX,
    GET_THREAT_VALUE_BY_OBJECT_ID, SET_COMBAT_STATE, UPDATE_THREAT_TABLE,
};
use crate::scripting::value::Value::{Float as F, Int as I, Object as O};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// A creature in the hero's area, so the world's pass updates it.
fn creature(w: &mut World, at: Vec3) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.get_mut(hero).unwrap().area = area;
    let c = w.add(ObjectType::Creature, "c", "c", area, at);
    w.get_mut(c).unwrap().state.insert("group", 0);
    c
}

/// Another creature beside `c`, at `at`.
fn beside(w: &mut World, c: u32, at: Vec3) -> u32 {
    let area = w.get(c).unwrap().area;
    w.add(ObjectType::Creature, "e", "e", area, at)
}

/// The commands queued on `c`, as (kind, int 0).
fn queued(w: &World, c: u32) -> Vec<(i32, i32)> {
    w.get(c)
        .unwrap()
        .commands
        .iter()
        .map(|q| (q.kind, q.ints.first().copied().unwrap_or(0)))
        .collect()
}

/// Property 10: SetCombatState with a new value readies the body before the command returns (`CCCreature::SetCombatState`
/// 0x006AE0A0, `EnterCombat` 0x006ABA40, `LeaveCombat` 0x006ABBF0): an idle sheathed humanoid has its draw queued, an idle
/// beast its enter in front; the leave makes the attack target none and queues an idle armed humanoid's sheathe or an
/// idle beast's exit; a humanoid whose template keeps its weapons drawn queues nothing; the same value again does
/// nothing; only 1 is in combat (`IsInCombat` 0x006A2580), and a script reads the value as it set it.
#[test]
fn p10_a_change_of_combat_state_queues_the_draw_the_sheathe_or_the_beasts_animation_inside_the_call() {
    let mut w = World::default();
    let human = creature(&mut w, Vec3::ZERO);
    w.get_mut(human).unwrap().state.insert("humanoid", 1);
    call(&mut w, human, SET_COMBAT_STATE, &[O(human), I(1)]);
    assert_eq!(queued(&w, human), [(SHEATHING, 1)], "the draw");
    assert!(crate::game::approach::is_in_combat(&w, human));
    call(&mut w, human, SET_COMBAT_STATE, &[O(human), I(1)]);
    assert_eq!(queued(&w, human), [(SHEATHING, 1)], "the same value again does nothing");

    // Armed and standing, with an attack target: the leave.
    w.get_mut(human).unwrap().commands.clear();
    w.get_mut(human)
        .unwrap()
        .creature
        .combat
        .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Main);
    w.get_mut(human).unwrap().creature.combat.set_attack_target(Some(7));
    call(&mut w, human, SET_COMBAT_STATE, &[O(human), I(2)]);
    assert_eq!(queued(&w, human), [(SHEATHING, 0)], "the sheathe");
    assert_eq!(w.get(human).unwrap().creature.combat.attack_target(), None);
    assert!(!crate::game::approach::is_in_combat(&w, human), "2 is not in combat");
    assert_eq!(call(&mut w, human, GET_COMBAT_STATE, &[O(human)]), [I(2)]);

    let beast = beside(&mut w, human, Vec3::ZERO);
    let wait = CommandData {
        kind: WAIT,
        ..CommandData::default()
    };
    w.add_command(beast, wait);
    call(&mut w, beast, SET_COMBAT_STATE, &[O(beast), I(1)]);
    assert_eq!(queued(&w, beast)[0], (PLAY_ANIMATION, ENTER), "the enter in front");
    w.get_mut(beast).unwrap().commands.clear();
    call(&mut w, beast, SET_COMBAT_STATE, &[O(beast), I(0)]);
    assert_eq!(queued(&w, beast), [(PLAY_ANIMATION, EXIT)], "the exit");

    let kept = beside(&mut w, human, Vec3::ZERO);
    let x = w.get_mut(kept).unwrap();
    x.state.insert("humanoid", 1);
    x.creature
        .combat
        .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Main);
    x.creature.combat.set_keeps_weapons_drawn(true);
    x.creature
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    call(&mut w, kept, SET_COMBAT_STATE, &[O(kept), I(0)]);
    assert!(
        queued(&w, kept).is_empty(),
        "a template that keeps its weapons drawn sheathes nothing"
    );
    assert!(
        w.combat_body.iter().all(|(o, _)| *o != kept),
        "and asks nothing of its body"
    );
}

/// Property 10, the leave inside the call: the sheathe is the queue's when the script goes on, so rules_core's hard clear
/// after a SetCombatState(0) frees it (`ForScript_ClearAllCommands` 0x0073C930 frees every queued command not static), as
/// it frees the enter's draw.
#[test]
fn p10_a_hard_clear_after_the_leave_frees_the_sheathe() {
    let mut w = World::default();
    let c = creature(&mut w, Vec3::ZERO);
    let x = w.get_mut(c).unwrap();
    x.state.insert("humanoid", 1);
    x.creature
        .combat
        .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Main);
    x.creature
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(0)]);
    assert_eq!(queued(&w, c), [(SHEATHING, 0)]);
    call(&mut w, c, CLEAR_ALL_COMMANDS, &[O(c), I(1)]);
    assert!(queued(&w, c).is_empty());
}

/// Property 10: a moving armed humanoid's leave sheathes over its walk, no command queued (`LeaveCombat` 0x006ABC85: its
/// movement controller's state +0xB20 not 0).
#[test]
fn p10_an_armed_humanoid_on_the_move_sheathes_over_its_walk() {
    use crate::game::combat::combat_state::{BodyChange, OVERLAY_DRAW, OVERLAY_SHEATHE};
    let mut w = World::default();
    let c = creature(&mut w, Vec3::ZERO);
    let x = w.get_mut(c).unwrap();
    x.state.insert("humanoid", 1);
    x.creature
        .combat
        .set_weapons_drawn(true, crate::game::combat::combat_data::DrawnHand::Main);
    x.creature
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::InCombat);
    x.creature.movement_state = 1;
    call(&mut w, c, SET_COMBAT_STATE, &[O(c), I(0)]);
    assert!(queued(&w, c).is_empty());
    assert_eq!(
        w.combat_body,
        [(
            c,
            BodyChange::Overlay {
                row: OVERLAY_SHEATHE,
                unless: [EXIT, OVERLAY_DRAW]
            }
        )]
    );
}

/// Property 11: while a creature's combat state is not 0, each of its updates cools every threat by property 40 times the
/// seconds, floored at 0, adds the proximity of an enemy creature within 60 m, and sorts the table; a script reads
/// threat plus proximity, index 0 the most hated (`CCCreature::UpdateThreatTable` 0x006AB620, `ThreatTable::UpdateAndSort`
/// 0x00741AC0, `GetThreatValueByIndex` 0x00740D10). Out of combat the table stands. Exact but for the proximity, a
/// continuous value asked to a tolerance.
#[test]
fn p11_threat_cools_and_nears_at_each_update_in_combat_and_the_most_hated_is_first() {
    let mut w = World::default();
    let c = creature(&mut w, Vec3::ZERO);
    let far = beside(&mut w, c, Vec3::new(90.0, 0.0, 0.0));
    let near = beside(&mut w, c, Vec3::new(30.0, 0.0, 5.0));
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(far), F(20.0)]);
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(near), F(10.0)]);
    w.get_mut(c)
        .unwrap()
        .properties
        .insert((40, crate::world::properties::BASE), -0.5);
    let update = |w: &mut World, ms: f32| crate::game::combat::threat::decay_threat(&mut Functions::new(w), ms);
    update(&mut w, 1000.0);
    assert_eq!(
        call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]),
        [O(far)],
        "out of combat the table stands"
    );
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(0)]), [F(20.0)]);
    w.get_mut(c)
        .unwrap()
        .creature
        .combat
        .set_state(crate::game::combat::combat_data::CombatState::from_script(2));
    update(&mut w, 2000.0);
    assert_eq!(
        call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(0)]),
        [O(near)],
        "the near enemy now leads"
    );
    let [F(hatred)] = call(&mut w, c, GET_THREAT_VALUE_BY_OBJECT_ID, &[O(c), O(near)])[..] else {
        panic!("one float")
    };
    assert!(
        (hatred - (9.0 + 50.0)).abs() < 1e-3,
        "threat 10 - 1 plus half the bonus at 30 m: {hatred}"
    );
    assert_eq!(call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(1)]), [F(19.0)]);
    update(&mut w, 100_000.0);
    assert_eq!(
        call(&mut w, c, GET_THREAT_VALUE_BY_INDEX, &[O(c), I(1)]),
        [F(0.0)],
        "never below 0"
    );
}

/// Property 11: a new enemy at five entries is refused when its change is below the fifth's hatred; a table above five
/// loses the entry at its old last index after the sort (`ForScript_UpdateThreatTable` 0x00741D80).
#[test]
fn p11_the_table_takes_a_sixth_only_over_the_fifth_and_then_drops_the_last_ranked() {
    let mut w = World::default();
    let c = creature(&mut w, Vec3::ZERO);
    let enemies: Vec<u32> = (0..7).map(|_| beside(&mut w, c, Vec3::new(90.0, 0.0, 0.0))).collect();
    for (e, threat) in enemies[..5].iter().zip([5.0, 4.0, 3.0, 2.0, 1.0]) {
        call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(*e), F(threat)]);
    }
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(enemies[5]), F(0.5)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]),
        [I(5)],
        "below the fifth: refused"
    );
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(enemies[5]), F(1.0)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]),
        [I(6)],
        "equal to the fifth: taken"
    );
    call(&mut w, c, UPDATE_THREAT_TABLE, &[O(c), O(enemies[6]), F(0.1)]);
    assert_eq!(call(&mut w, c, GET_THREAT_TABLE_SIZE, &[O(c)]), [I(6)]);
    assert_eq!(
        call(&mut w, c, GET_THREAT_ENEMY, &[O(c), I(5)]),
        [O(enemies[6])],
        "the sixth-ranked erased, not the newcomer"
    );
}

/// A shot's stage for properties 6 to 8: a shooter at the origin and its target `far` metres along x, in the hero's area,
/// the shooter's main hand's record a hit (1) on the target with damage effect [`EFFECT`].
mod shot {
    use crate::game::combat::attack::attack_record::Hand;
    use crate::game::combat::projectile::{Flying, Struck};
    use crate::game::effects::projectiles::{Arrived, Projectile, ProjectileHost};
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::events::EventData;
    use crate::world::World;

    /// Fixture: the record's damage effect, and the arrow's prj_base row.
    pub const EFFECT: i32 = 4;
    pub const ROW: i32 = 1;

    /// Fixture: a straight prj_base flight at 60 m/s, swept against the level.
    pub const FLOWN: crate::game::combat::ability::Flight = crate::game::combat::ability::Flight {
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

    pub fn stage(far: f32, result: i32) -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(
            crate::world::state::object::ObjectType::Area,
            "a",
            "a",
            w.module(),
            Vec3::ZERO,
        );
        let hero = w.hero();
        w.get_mut(hero).unwrap().area = area;
        let shooter = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        let target = crate::test_support::creature(&mut w, area, 1, Vec3::new(far, 0.0, 0.0));
        w.get_mut(shooter).unwrap().creature.attack.hands[0] = Hand {
            result,
            target,
            effect: EFFECT,
        };
        (w, shooter, target)
    }

    /// The clip's "Projectile Load": the arrow made, flown with [`FLOWN`].
    pub fn load(w: &mut World, shooter: u32, target: u32) -> u32 {
        let id = Functions::new(w)
            .load_attack_projectile(shooter, target, ROW)
            .expect("an arrow");
        w.get_mut(id).unwrap().projectile.as_mut().unwrap().flight = Some(FLOWN);
        id
    }

    /// The clip's "Projectile Fire": the oldest loaded arrow loosed.
    pub fn fire(w: &mut World, shooter: u32) {
        let mut f = Functions::new(w);
        if let Some(id) = crate::game::combat::ability::projectile_launched(&mut f, shooter, None) {
            f.launch_projectile(id);
        }
    }

    /// A level whose ray meets `stopper` where a step reaches that x, and the flights' ends it was told.
    #[derive(Default)]
    pub struct Level {
        pub stopper: Option<(f32, Struck)>,
        pub ended: Vec<Option<Arrived>>,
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
    pub fn frame(w: &mut World, level: &mut Level, to: u32) -> Vec<EventData> {
        w.now += 0.05;
        crate::game::combat::projectile_manager::update_projectiles(&mut Functions::new(w), level);
        w.take_due_for_test()
            .into_iter()
            .filter(|(at, e)| *at == to && e.kind == crate::game::combat::attack::ATTACK_IMPACT)
            .map(|(_, e)| e)
            .collect()
    }

    /// The arrow's flight, as it stands.
    pub fn flying(w: &World, id: u32) -> Flying {
        w.get(id).unwrap().projectile.as_ref().unwrap().flying
    }
}

/// Property 6 (`CCCreature::OnAnimEventProjectileLoad` 0x006B6F60; `CProjectile::Arrive` 0x007E90B0 raising
/// `RaiseAttackImpact` 0x007E87C0): at the load the main hand's record is the arrow's and the shooter's is {0, -1, -1}; the
/// shooter's script is given ATTACK_IMPACT once, queued, when the arrow arrives and not before: creator the arrow, object 0
/// the shooter, object 1 the attack's target, ints the result, the effect and the ammunition's base item (none here: 0),
/// vector 0 where the arrow is (to a tolerance of the flight's arrival, 1 cm) and vector 1 its heading.
#[test]
fn p6_a_shots_attack_impact_comes_from_its_arrow_when_it_arrives() {
    use crate::game::combat::attack::attack_record::Hand;
    let (mut w, shooter, target) = shot::stage(5.0, 1);
    let arrow = shot::load(&mut w, shooter, target);
    assert_eq!(w.get(shooter).unwrap().creature.attack.hands[0], Hand::RESET);
    shot::fire(&mut w, shooter);
    let mut level = shot::Level::default();
    let mut given = Vec::new();
    for frame in 0.. {
        let impacts = shot::frame(&mut w, &mut level, shooter);
        if w.get(arrow).is_some() {
            assert!(impacts.is_empty(), "nothing before the arrival, frame {frame}");
            continue;
        }
        given = impacts;
        break;
    }
    let [impact] = &given[..] else {
        panic!("one ATTACK_IMPACT at the arrival: {given:?}");
    };
    assert_eq!(impact.creator, arrow);
    assert_eq!(impact.objects, [shooter, target]);
    assert_eq!(impact.ints, [1, shot::EFFECT, 0]);
    // It flies straight from the shooter's hand height to where the target stands, and arrives within 1 cm of it.
    let aim = Vec3::new(5.0, 0.0, 0.0);
    assert!(
        impact.locations[0].position.distance(aim) < 0.011,
        "{:?}",
        impact.locations[0]
    );
    let way = (aim - Vec3::Z * crate::game::swing::ARROW_LAUNCH_HEIGHT).normalized();
    let heading = impact.locations[1].orientation.expect("its heading");
    assert!(heading.distance(way) < 1e-4, "{heading:?}");
    assert!(matches!(level.ended[..], [Some(_)]));
}

/// Property 6 (`CProjectile::Update` 0x007E9630): an arrow flown past 1000 m begins its cessation and raises nothing.
#[test]
fn p6_an_arrow_flown_past_1000_m_raises_no_impact() {
    let (mut w, shooter, target) = shot::stage(5.0, 1);
    let arrow = shot::load(&mut w, shooter, target);
    shot::fire(&mut w, shooter);
    let mut level = shot::Level::default();
    shot::frame(&mut w, &mut level, shooter);
    let mut flown = shot::flying(&w, arrow);
    flown.flown = crate::game::combat::projectile::LONGEST_FLIGHT + 1.0;
    w.get_mut(arrow).unwrap().projectile.as_mut().unwrap().flying = flown;
    assert!(shot::frame(&mut w, &mut level, shooter).is_empty());
    assert!(w.get(arrow).is_none(), "ended");
    assert_eq!(level.ended, [None]);
}

/// Property 7 (`CProjectile::UpdateFlying` 0x007E9170, 0x007E949B..0x007E94AB): an arrow stopped by a wall, or by an object
/// that is neither its target nor its shooter, gives its impact the result 5 (blocked); one that was a miss keeps its 3.
#[test]
fn p7_a_stopped_arrow_is_blocked_unless_it_missed() {
    use crate::game::combat::projectile::Struck;
    for (result, struck, wanted) in [
        (1, Struck::Wall { surface: None }, 5),
        (1, Struck::Object(9_000), 5),
        (
            crate::game::combat::attack::RESULT_MISS,
            Struck::Wall { surface: None },
            3,
        ),
    ] {
        let (mut w, shooter, target) = shot::stage(30.0, result);
        let area = w.get(shooter).unwrap().area;
        let in_the_way = crate::test_support::creature(&mut w, area, 2, Vec3::new(12.0, 0.0, 0.0));
        let struck = match struck {
            Struck::Object(_) => Struck::Object(in_the_way),
            wall => wall,
        };
        shot::load(&mut w, shooter, target);
        shot::fire(&mut w, shooter);
        let mut level = shot::Level {
            stopper: Some((12.0, struck)),
            ..Default::default()
        };
        let mut given = Vec::new();
        for _ in 0..40 {
            given.extend(shot::frame(&mut w, &mut level, shooter));
            if !level.ended.is_empty() {
                break;
            }
        }
        let [impact] = &given[..] else {
            panic!("one impact for {struck:?}: {given:?}");
        };
        assert_eq!(impact.ints[0], wanted, "{struck:?}, result {result}");
    }
}

/// Property 7 (`CProjectile::ScatterMissAim` 0x007E76D0 within `Launch` 0x007E80E0): a miss's arrow has no target and flies
/// at a point 1000 m out (to a tolerance of a metre: the scatter's 0.2 to 1.0 m off the aim).
#[test]
fn p7_a_miss_flies_at_a_point_1000_m_out_with_no_target() {
    let (mut w, shooter, target) = shot::stage(5.0, crate::game::combat::attack::RESULT_MISS);
    let arrow = shot::load(&mut w, shooter, target);
    shot::fire(&mut w, shooter);
    let p = w.get(arrow).unwrap().projectile.clone().unwrap();
    assert_eq!(p.target, crate::scripting::value::OBJECT_INVALID);
    let out = p.point.distance(p.flying.at);
    assert!(
        (out - crate::game::combat::projectile::LONGEST_FLIGHT).abs() < 1.0,
        "{out}"
    );
}

/// Property 8 (`Commands::ReleaseLookAtAndProjectiles` 0x00745D70, `CProjectileManager::RemoveProjectile` 0x00679B90): a
/// command that ends between the load and the fire lets its arrow go, deleted with no event; one that ends after the fire
/// leaves the arrow the manager's, and its impact still comes.
#[test]
fn p8_a_commands_end_lets_go_of_an_unfired_arrow_and_not_of_one_in_flight() {
    let end = |w: &mut World, shooter: u32| {
        w.end_shared_creature(
            shooter,
            &crate::game::commands::CommandData::default(),
            crate::game::commands::CLEARED,
        );
    };
    let (mut w, shooter, target) = shot::stage(5.0, 1);
    let arrow = shot::load(&mut w, shooter, target);
    end(&mut w, shooter);
    assert!(w.get(arrow).is_none(), "let go before the fire");
    let mut level = shot::Level::default();
    assert!(shot::frame(&mut w, &mut level, shooter).is_empty());
    assert!(level.ended.is_empty(), "deleted, not arrived");

    let (mut w, shooter, target) = shot::stage(5.0, 1);
    let arrow = shot::load(&mut w, shooter, target);
    shot::fire(&mut w, shooter);
    end(&mut w, shooter);
    assert!(w.get(arrow).is_some(), "the manager's after the fire");
    let mut given = Vec::new();
    for _ in 0..10 {
        given.extend(shot::frame(&mut w, &mut level, shooter));
    }
    assert_eq!(given.len(), 1, "its impact still comes: {given:?}");
}

/// The combat record's times: `SetAttackDuration` and `SetAimLoopDuration` (`ScriptCommand::SetAttackOrAimLoopDuration`
/// 0x00659D30) keep the script's seconds as whole milliseconds, truncated (`ftol` at 0x00659D81), on a creature alone
/// (`GetCreatureById` at 0x00659D93); a time under a millisecond is none, so the Aim plays at its own length
/// (`QueueAimFireIfSeen` 0x007A4DD0 tests the stored int above 0), and a command's end zeroes both (`EndShared` 0x00746A74).
/// Exact.
#[test]
fn the_scripts_swing_times_are_whole_milliseconds_on_a_creature_until_its_command_ends() {
    use crate::scripting::commands::names::{SET_AIM_LOOP_DURATION, SET_ATTACK_DURATION};
    let mut w = World::default();
    let c = creature(&mut w, Vec3::ZERO);
    let chest = beside(&mut w, c, Vec3::ZERO);
    w.get_mut(chest).unwrap().kind = ObjectType::Placeable;
    call(&mut w, c, SET_ATTACK_DURATION, &[O(c), F(1.2345)]);
    call(&mut w, c, SET_AIM_LOOP_DURATION, &[O(c), F(0.0004)]);
    call(&mut w, c, SET_ATTACK_DURATION, &[O(chest), F(2.0)]);
    let times = |w: &World, o: u32| {
        let combat = &w.get(o).unwrap().creature.combat;
        (combat.attack_duration_ms(), combat.aim_loop_ms())
    };
    assert_eq!(times(&w, c), (1234, 0));
    assert_eq!(times(&w, chest), (0, 0), "no creature keeps no time");
    call(&mut w, c, SET_ATTACK_DURATION, &[O(c), F(0.0009)]);
    assert_eq!(
        crate::game::swing::aim_step(1.0, times(&w, c).0),
        (1.0, 1.0),
        "under a millisecond the Aim keeps its own length"
    );
    call(&mut w, c, SET_ATTACK_DURATION, &[O(c), F(0.5)]);
    w.add_command(
        c,
        CommandData {
            kind: WAIT,
            ..CommandData::default()
        },
    );
    assert!(w.start_next(c, None).is_some());
    w.clear_all_commands(c);
    assert_eq!(times(&w, c), (0, 0));
}
