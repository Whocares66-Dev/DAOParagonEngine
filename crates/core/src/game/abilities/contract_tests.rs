//! The abilities' contract, asked where a script, a player or a save sees it: the script commands, the equip handler's
//! call, the gate, a save's write and read. One test a property of the page (scratch-tools/pages/abilities.md, part 5).
//! Property 8 (the engine asking the modes off through the creature's script) is asked by the modal list's own tests
//! (`crate::game::combat::modal`, whose scripts answer the event).

use super::giving::Acquisition;
use super::held::AbilityType;
use crate::game::combat::HEALTH;
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_ABILITY, ENGINE_SET_MODAL_ABILITY_GUI, GET_ABILITY_LIST, GET_REMAINING_COOLDOWN, HAS_ABILITY,
    IS_MODAL_ABILITY_ACTIVE, REMOVE_ABILITY, SET_COOLDOWN,
};
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value;
use crate::test_support::TableRows;
use crate::world::World;
use crate::world::properties::{BASE, CURRENT, MODIFIER, property};
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// Talents with passives: one of health and armour, one conditional on dual weapons.
const TOUGH: i32 = 10;
const DUAL_FINESSE: i32 = 11;
/// A talent with no passive.
const PLAIN_TALENT: i32 = 12;
/// A spell whose passive ends at an empty Prop2 (its Prop3 is never read).
const SPELL: i32 = 20;
const SKILL: i32 = 30;
/// An item's ability.
const POTION: i32 = 40;
/// An ability of type 0, and one with no row.
const UNTYPED: i32 = 50;
const NO_ROW: i32 = 99;
/// A mode, and Blood Magic.
const MODE: i32 = 60;
const BLOOD_MAGIC: i32 = 10_700;

const ARMOUR: i32 = 11;
const ATTACK: i32 = 9;
const SPELLPOWER: i32 = 33;
/// The fatigue property, whose modifier raises a cost.
const FATIGUE: i32 = 41;
const MANA_STAMINA: i32 = 8;

/// abi_base, passive_abilities and bitm_base as the tests need them.
fn rows() -> TableRows {
    let mut rows = TableRows::default();
    for (ability, kind) in [
        (TOUGH, 1),
        (DUAL_FINESSE, 1),
        (PLAIN_TALENT, 1),
        (SPELL, 2),
        (SKILL, 3),
        (POTION, 4),
        (UNTYPED, 0),
        (MODE, 1),
        (BLOOD_MAGIC, 2),
    ] {
        rows = rows.int(crate::TABLE_ABILITIES, "AbilityType", ability, kind);
    }
    rows.int(crate::TABLE_ABILITIES, "Passive_ID", TOUGH, 1)
        .int(crate::TABLE_ABILITIES, "Passive_ID", DUAL_FINESSE, 2)
        .int(crate::TABLE_ABILITIES, "Passive_ID", SPELL, 3)
        .float(crate::TABLE_ABILITIES, "Cost", SPELL, 10.0)
        .int(117, "Conditional", 1, 0)
        .int(117, "Prop1", 1, ARMOUR)
        .float(117, "Modifier1", 1, 10.0)
        .int(117, "Prop2", 1, HEALTH)
        .float(117, "Modifier2", 1, 20.0)
        .int(117, "Conditional", 2, 8)
        .int(117, "Prop1", 2, ATTACK)
        .float(117, "Modifier1", 2, 5.0)
        .int(117, "Conditional", 3, 0)
        .int(117, "Prop1", 3, ARMOUR)
        .float(117, "Modifier1", 3, 1.0)
        .int(117, "Prop2", 3, 0)
        .int(117, "Prop3", 3, SPELLPOWER)
        .float(117, "Modifier3", 3, 50.0)
        // bitm_base: 1 a melee weapon, 2 a shield.
        .int(6, "Type", 1, 2)
        .int(6, "Type", 2, 3)
}

/// A creature in an area, with the hero there.
fn scene() -> (World, u32) {
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    let hero = w.hero();
    w.get_mut(hero).unwrap().area = area;
    let c = w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO);
    (w, c)
}

/// A script command run with the tables, its arguments the first first; what it left on the stack.
fn run(w: &mut World, command: u16, args: &[Value]) -> Vec<Value> {
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let rows = rows();
    let mut machine = Machine::default();
    let mut f = Functions::new(w);
    f.data = Some(&rows);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

fn with_tables<T>(w: &mut World, call: impl FnOnce(&mut Functions<'_>) -> T) -> T {
    let rows = rows();
    let mut f = Functions::new(w);
    f.data = Some(&rows);
    call(&mut f)
}

fn add(w: &mut World, c: u32, ability: i32) {
    run(w, ADD_ABILITY, &[Value::Object(c), Value::Int(ability)]);
}

fn remove(w: &mut World, c: u32, ability: i32) {
    run(w, REMOVE_ABILITY, &[Value::Object(c), Value::Int(ability)]);
}

fn has(w: &mut World, c: u32, ability: i32) -> bool {
    run(w, HAS_ABILITY, &[Value::Object(c), Value::Int(ability)]) == [Value::Int(1)]
}

fn modifier(w: &World, c: u32, p: i32) -> f32 {
    property(w, c, p, MODIFIER)
}

fn left(w: &mut World, c: u32, ability: i32, tag: &str) -> f32 {
    match run(
        w,
        GET_REMAINING_COOLDOWN,
        &[Value::Object(c), Value::Int(ability), Value::String(tag.into())],
    )[..]
    {
        [Value::Float(left)] => left,
        ref other => panic!("{other:?}"),
    }
}

fn set_cooldown(w: &mut World, c: u32, ability: i32, seconds: f32, tag: &str) {
    run(
        w,
        SET_COOLDOWN,
        &[
            Value::Object(c),
            Value::Int(ability),
            Value::Float(seconds),
            Value::String(tag.into()),
        ],
    );
}

/// Health at `current` of a maximum of `max`.
fn health(w: &mut World, c: u32, max: f32, current: f32) {
    with_tables(w, |f| {
        f.set_property(c, HEALTH, BASE, max);
        f.set_property(c, HEALTH, CURRENT, current);
    });
}

/// An item of base `base` in `slot` of `c`.
fn wield(w: &mut World, c: u32, slot: i32, base: i32) {
    let i = w.add(
        ObjectType::Item,
        "i",
        "i",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    w.get_mut(i).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item: base,
        stack: 1,
        ..Default::default()
    }));
    w.get_mut(c).unwrap().equipped.insert(slot, i);
    with_tables(w, |f| f.reapply_passives_for_weapons(c));
}

/// Property 1: AddAbility (0x00669AB0 into 0x0071EAC0): the ability held before the command returns, last in its type's list, its
/// passive on for the present style, no event; nothing for one held, one of no type or an item's. An item's ability the
/// party gives tells the creature once (0x0071A450).
#[test]
fn an_ability_given_is_held_at_once_with_its_passive_and_no_event() {
    let (mut w, c) = scene();
    add(&mut w, c, PLAIN_TALENT);
    add(&mut w, c, TOUGH);
    assert!(has(&mut w, c, TOUGH));
    assert_eq!(
        w.get(c).unwrap().abilities.of_type(AbilityType::Talent),
        [PLAIN_TALENT, TOUGH]
    );
    assert_eq!(modifier(&w, c, ARMOUR), 10.0);
    assert_eq!(modifier(&w, c, HEALTH), 20.0);
    assert!(crate::test_support::events(&mut w).is_empty(), "no script is told");
    add(&mut w, c, TOUGH);
    assert_eq!(modifier(&w, c, ARMOUR), 10.0, "held: nothing changes");
    for refused in [UNTYPED, NO_ROW, POTION] {
        add(&mut w, c, refused);
        assert!(!w.get(c).unwrap().abilities.holds(refused), "{refused}");
    }
    let potion = w.add(
        ObjectType::Item,
        "pot",
        "pot",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    for _ in 0..2 {
        with_tables(&mut w, |f| f.add_ability(c, POTION, Some(potion), Acquisition::Live));
    }
    let told: Vec<_> = crate::test_support::events(&mut w)
        .into_iter()
        .filter(|e| e.1 == 73)
        .map(|e| (e.0, e.3))
        .collect();
    assert_eq!(told, [(c, vec![1, POTION])]);
}

/// Property 2: ApplyPassive (0x0071B600): the pairs in order, ending at the first Prop of 0; health's current follows its maximum
/// only for a creature at full health; a passive taken off never tops up.
#[test]
fn a_passive_goes_on_pair_by_pair_and_keeps_a_full_creature_full() {
    let (mut w, c) = scene();
    health(&mut w, c, 100.0, 100.0);
    add(&mut w, c, SPELL);
    assert_eq!(modifier(&w, c, ARMOUR), 1.0);
    assert_eq!(modifier(&w, c, SPELLPOWER), 0.0, "the walk ends at Prop2's 0");
    add(&mut w, c, TOUGH);
    assert_eq!(property(&w, c, HEALTH, CURRENT), 120.0, "full: raised with the maximum");
    remove(&mut w, c, TOUGH);
    assert_eq!(property(&w, c, HEALTH, CURRENT), 100.0, "the clamp alone");

    let (mut w, c) = scene();
    health(&mut w, c, 100.0, 90.0);
    add(&mut w, c, TOUGH);
    assert_eq!(property(&w, c, HEALTH, CURRENT), 90.0, "not full: the current stays");
}

/// Property 3: A template's lists (0x0071F1F0): each passive on as its ability is given, spells first; an ability listed twice
/// given once. Read from a save, no passive and no event.
#[test]
fn a_template_gives_its_passives_at_once_and_a_save_gives_none() {
    let order: Vec<i32> = super::lists::template_ability_order(|kind| match kind {
        2 => vec![SPELL],
        1 => vec![TOUGH, -1, TOUGH],
        _ => vec![SKILL],
    })
    .collect();
    assert_eq!(order, [SPELL, TOUGH, TOUGH, SKILL]);
    let (mut w, c) = scene();
    with_tables(&mut w, |f| {
        super::lists::give_template_abilities(f, c, &order, Acquisition::Live)
    });
    assert_eq!(modifier(&w, c, ARMOUR), 11.0, "both passives, once each");
    let (mut w, c) = scene();
    with_tables(&mut w, |f| {
        super::lists::give_template_abilities(f, c, &order, Acquisition::FromSave)
    });
    assert!(w.get(c).unwrap().abilities.holds(TOUGH));
    assert_eq!(modifier(&w, c, ARMOUR), 0.0);
}

/// Property 4: RemoveAbility (0x0071EF00): not held at once, its passive off, its queued uses gone; a running cooldown still read and
/// running out, no longer set; given back while it runs, its time left kept.
#[test]
fn an_ability_taken_leaves_its_running_cooldown_to_run_out() {
    let (mut w, c) = scene();
    add(&mut w, c, TOUGH);
    set_cooldown(&mut w, c, TOUGH, 10.0, "");
    w.add_command(
        c,
        crate::game::commands::CommandData {
            kind: crate::game::commands::USE_ABILITY,
            ints: vec![TOUGH],
            ..Default::default()
        },
    );
    remove(&mut w, c, TOUGH);
    assert!(!has(&mut w, c, TOUGH));
    assert_eq!(modifier(&w, c, ARMOUR), 0.0);
    assert!(
        w.get(c)
            .unwrap()
            .commands
            .iter()
            .all(|cmd| cmd.ints.first() != Some(&TOUGH))
    );
    assert_eq!(left(&mut w, c, TOUGH, ""), 10.0);
    set_cooldown(&mut w, c, TOUGH, 30.0, "");
    assert_eq!(left(&mut w, c, TOUGH, ""), 10.0, "not settable");
    w.get_mut(c).unwrap().abilities.cooldowns_mut().tick(4.0);
    add(&mut w, c, TOUGH);
    assert_eq!(left(&mut w, c, TOUGH, ""), 6.0, "given back with its time left");
    set_cooldown(&mut w, c, TOUGH, 30.0, "");
    assert_eq!(left(&mut w, c, TOUGH, ""), 30.0, "held again: settable");
}

/// Property 5: ReapplyPassivesForCondition (0x0071B970): a conditional passive on exactly while its style is held, from the equip
/// that brings the style to the one that ends it.
#[test]
fn a_conditional_passive_follows_the_weapons() {
    let (mut w, c) = scene();
    add(&mut w, c, DUAL_FINESSE);
    add(&mut w, c, TOUGH);
    assert_eq!(modifier(&w, c, ATTACK), 0.0, "no weapons: no style");
    wield(&mut w, c, crate::game::items::SLOT_MAIN, 1);
    assert_eq!(
        w.get(c).unwrap().abilities.weapon_style(),
        super::passives::WeaponStyle::OneWeapon
    );
    assert_eq!(modifier(&w, c, ATTACK), 0.0);
    wield(&mut w, c, crate::game::items::SLOT_OFFHAND, 1);
    assert_eq!(modifier(&w, c, ATTACK), 5.0, "dual weapons");
    assert_eq!(modifier(&w, c, ARMOUR), 10.0, "the unconditional one nets to itself");
    wield(&mut w, c, crate::game::items::SLOT_OFFHAND, 2);
    assert_eq!(modifier(&w, c, ATTACK), 0.0, "weapon and shield");
}

/// Property 6: SetCooldown (0x0071D630) and the tick (0x0071C840): the time set, a negative one 0, falling by each update's seconds
/// to 0; tags without case; nothing for an ability never given, nor for an item's ability held only under its tag asked
/// with none. GetAbilityList's cooling flag keeps exactly those with time left (0x0071D920).
#[test]
fn a_cooldown_runs_down_with_the_creatures_updates() {
    let (mut w, c) = scene();
    add(&mut w, c, TOUGH);
    add(&mut w, c, SPELL);
    set_cooldown(&mut w, c, TOUGH, 5.0, "");
    set_cooldown(&mut w, c, SPELL, -3.0, "");
    assert_eq!(left(&mut w, c, TOUGH, ""), 5.0);
    assert_eq!(left(&mut w, c, SPELL, ""), 0.0);
    w.get_mut(c).unwrap().abilities.cooldowns_mut().tick(2.0);
    assert!((left(&mut w, c, TOUGH, "") - 3.0).abs() < 1e-6);
    set_cooldown(&mut w, c, PLAIN_TALENT, 5.0, "");
    assert_eq!(left(&mut w, c, PLAIN_TALENT, ""), 0.0, "never given");
    let potion = w.add(
        ObjectType::Item,
        "Pot",
        "pot",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    with_tables(&mut w, |f| f.add_ability(c, POTION, Some(potion), Acquisition::Live));
    set_cooldown(&mut w, c, POTION, 5.0, "");
    assert_eq!(left(&mut w, c, POTION, ""), 0.0, "no entry under the empty tag");
    set_cooldown(&mut w, c, POTION, 5.0, "POT");
    assert_eq!(left(&mut w, c, POTION, "pot"), 5.0);
    w.interface.quickbars.insert(c, Default::default());
    let cooling = run(
        &mut w,
        GET_ABILITY_LIST,
        &[Value::Object(c), Value::Int(0), Value::Int(1)],
    );
    assert_eq!(
        cooling,
        [Value::array(crate::game::combat::INTS, vec![Value::Int(TOUGH)])]
    );
    w.get_mut(c).unwrap().abilities.cooldowns_mut().tick(10.0);
    assert_eq!(left(&mut w, c, TOUGH, ""), 0.0, "to 0 and no further");
}

/// Property 7: Engine_SetModalAbilityGUI (0x0071DA90) and IsModalAbilityActive (0x0066DD80): on and off before the command
/// returns, in switch-on order; a repeat changes nothing; no script is told.
#[test]
fn a_mode_switched_on_and_off_is_seen_at_once_in_order() {
    let (mut w, c) = scene();
    let set = |w: &mut World, ability: i32, on: i32| {
        run(
            w,
            ENGINE_SET_MODAL_ABILITY_GUI,
            &[Value::Object(c), Value::Int(ability), Value::Int(on)],
        );
    };
    let active = |w: &mut World, ability: i32| {
        run(w, IS_MODAL_ABILITY_ACTIVE, &[Value::Object(c), Value::Int(ability)]) == [Value::Int(1)]
    };
    set(&mut w, MODE, 1);
    set(&mut w, BLOOD_MAGIC, 1);
    set(&mut w, MODE, 1);
    assert!(active(&mut w, MODE));
    assert_eq!(w.get(c).unwrap().creature.modal, [MODE, BLOOD_MAGIC]);
    set(&mut w, MODE, 0);
    assert!(!active(&mut w, MODE));
    assert_eq!(w.get(c).unwrap().creature.modal, [BLOOD_MAGIC]);
    assert!(w.get(c).unwrap().commands.is_empty(), "no BlendTree: nothing queued");
    assert!(crate::test_support::events(&mut w).is_empty());
}

/// Property 9: CanUseAbility (0x0071CE90): a mode on is usable whatever else holds; the cost (Cost x (1 + fatigue's modifier /
/// 100)) refuses only above the current, and Blood Magic on excuses it; a cooldown refuses with no line written.
#[test]
fn the_gate_answers_in_the_exes_order() {
    let (mut w, c) = scene();
    add(&mut w, c, SPELL);
    let gate = |w: &mut World| {
        with_tables(w, |f| {
            super::gate::can_use_ability(f, c, SPELL, "").map_err(|r| r.reason)
        })
    };
    with_tables(&mut w, |f| {
        f.set_property(c, MANA_STAMINA, BASE, 10.0);
        f.set_property(c, MANA_STAMINA, CURRENT, 10.0);
    });
    assert_eq!(gate(&mut w), Ok(None), "an equal cost passes");
    with_tables(&mut w, |f| f.update_property(c, FATIGUE, MODIFIER, 10.0));
    assert_eq!(gate(&mut w), Err(Some(super::gate::REASON_NO_STAMINA)), "11 against 10");
    w.get_mut(c).unwrap().creature.modal.push(BLOOD_MAGIC);
    assert_eq!(gate(&mut w), Ok(None), "Blood Magic excuses the cost");
    set_cooldown(&mut w, c, SPELL, 5.0, "");
    assert_eq!(gate(&mut w), Err(None), "the cooldown writes nothing");
    w.get_mut(c).unwrap().creature.modal.push(SPELL);
    assert_eq!(gate(&mut w), Ok(None), "a mode on passes before the cooldown");
}

/// Property 10: A save (0x0071BA40, 0x0071EDC0): the talents, spells and skills each in list order, no item ability, the
/// unconditional passives in the properties written and the conditional out, the live creature untouched; after the load
/// no cooldown runs and the modes on are the saved ones.
#[test]
fn a_save_holds_the_lists_and_the_unconditional_passives_and_no_cooldown() {
    let (mut w, c) = scene();
    for ability in [SKILL, DUAL_FINESSE, SPELL, TOUGH] {
        add(&mut w, c, ability);
    }
    let potion = w.add(
        ObjectType::Item,
        "pot",
        "pot",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    with_tables(&mut w, |f| f.add_ability(c, POTION, Some(potion), Acquisition::Live));
    wield(&mut w, c, crate::game::items::SLOT_MAIN, 1);
    wield(&mut w, c, crate::game::items::SLOT_OFFHAND, 1);
    set_cooldown(&mut w, c, TOUGH, 30.0, "");
    let lists = super::lists::saved_lists(&w.get(c).unwrap().abilities);
    assert_eq!(lists, [vec![DUAL_FINESSE, TOUGH], vec![SPELL], vec![SKILL]]);
    let rows = rows();
    let saved = super::passives::saved_properties(&w, Some(&rows), w.get(c).unwrap());
    let rows_of = w.property_rows.clone().unwrap_or_default();
    let get = |o: &crate::world::state::object::Object, p| crate::world::properties::get(&rows_of, o, p, MODIFIER);
    assert_eq!(get(&saved, ATTACK), 0.0, "the conditional passive out");
    assert_eq!(get(&saved, ARMOUR), 11.0, "the unconditional ones in");
    assert_eq!(modifier(&w, c, ATTACK), 5.0, "the live creature as it was");

    let (mut w, c) = scene();
    with_tables(&mut w, |f| {
        super::lists::load_from_struct(f, c, &lists[0], &lists[1], &lists[2], &[MODE]);
    });
    assert_eq!(
        w.get(c).unwrap().abilities.of_type(AbilityType::Talent),
        [DUAL_FINESSE, TOUGH]
    );
    assert_eq!(left(&mut w, c, TOUGH, ""), 0.0);
    assert_eq!(w.get(c).unwrap().creature.modal, [MODE]);
    assert_eq!(modifier(&w, c, ARMOUR), 0.0, "a save's lists add no passive");
}
