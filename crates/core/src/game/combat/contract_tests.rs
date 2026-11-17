//! The combat page's contract for a creature's standing in a fight (part 5, properties 10 and 11), a property a test, at
//! the boundary a script observes: the script commands that set the combat state and read and write the threat table,
//! and the creature's update. The attack's properties (1 to 5 and 12) are `attack/contract_tests.rs`'s. Each property is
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
use crate::world::creature::drawn_weapons::{DRAWN_MAIN, TEMPLATE_DRAWN};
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
    w.get_mut(human).unwrap().state.insert(DRAWN_MAIN, 1);
    w.get_mut(human).unwrap().creature.attack_target = Some(7);
    call(&mut w, human, SET_COMBAT_STATE, &[O(human), I(2)]);
    assert_eq!(queued(&w, human), [(SHEATHING, 0)], "the sheathe");
    assert_eq!(w.get(human).unwrap().creature.attack_target, None);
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
    x.state.insert(DRAWN_MAIN, 1);
    x.state.insert(TEMPLATE_DRAWN, 1);
    x.state.insert("combat_state", 1);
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
    x.state.insert(DRAWN_MAIN, 1);
    x.state.insert("combat_state", 1);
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
    x.state.insert(DRAWN_MAIN, 1);
    x.state.insert("combat_state", 1);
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
    w.get_mut(c).unwrap().state.insert("combat_state", 2);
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
