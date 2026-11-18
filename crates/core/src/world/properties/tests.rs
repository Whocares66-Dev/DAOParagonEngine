//! The properties' tests over the set's interface: a script's or the engine's write and read, the save's lists and their
//! load, regeneration, the passives and cooldowns that ride on the stats.

use std::sync::Arc;

use super::definitions::{Row, Rows};
use super::property::{Kind, SavedProperty};
use super::save::load;
use super::set::List;
use super::*;
use crate::world::state::object::Object;

/// A property's value as a script reads it.
fn property(w: &World, o: u32, id: i32, value: PropertyValue) -> f32 {
    w.property(o, id, value)
}

/// A property's fields as a save's element puts them back, routed by id to the own or heroic list.
fn restore_property(w: &mut World, o: u32, id: i32, base: f32, modifier: f32, current: Option<f32>) {
    let Some((list, index)) = List::of(id) else { return };
    let saved = SavedProperty {
        index: index as i32,
        base,
        modifier,
        current,
        ..Default::default()
    };
    match list {
        List::Own => load(w, o, &[saved], &[], &[]),
        List::Heroic => load(w, o, &[], &[saved], &[]),
        List::Party => {}
    }
}

/// passive_abilities among the rules tables.
const TABLE_PASSIVES: i32 = 117;
use crate::TABLE_ABILITIES;
use crate::game::combat::HEALTH;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    ADD_ABILITY, CLEAR_CREATURE_PROPERTIES, CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, REMOVE_ABILITY, SET_CREATURE_PROPERTY,
};
use crate::scripting::value::Value;

fn creature(world: &mut World) -> u32 {
    // The hero in the same area: a creature in no AI level list is not updated (creature_update.rs).
    let (hero, module) = (world.hero(), world.module());
    world.put_in_area(hero, module);
    world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO)
}

/// abi_base's Passive_ID and passive_abilities' rows as the game has them: GOLEM_PROPERTIES
/// (90103, passive 17: armour +10, defense −10, physical resistance +50), a conditional row
/// (5200, Conditional 8) and an ability with no passive.
struct Passives;

impl crate::world::game::Data for Passives {
    /// Every placeable's state offers a primary action (a body bag's use, which `HasLootableBodyBag` 0x006AB100 asks).
    fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
        Some([3, 0, 0, 0, 0, 0, 0])
    }
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        match (table, column, row) {
            (TABLE_ABILITIES, "Passive_ID", 90103) => Some(17),
            // Two abilities that want the same animation tree (guitypes row 5).
            (TABLE_ABILITIES, "GUIType", 90103 | 90200) => Some(5),
            (TABLE_ABILITIES, "Passive_ID", 7000) => Some(5200),
            (TABLE_ABILITIES, "Passive_ID", 200254) => Some(0),
            (TABLE_PASSIVES, "Prop1", 17) => Some(11),
            (TABLE_PASSIVES, "Prop2", 17) => Some(10),
            (TABLE_PASSIVES, "Prop3", 17) => Some(33),
            (TABLE_PASSIVES, "Conditional", 17) => Some(0),
            (TABLE_PASSIVES, "Prop1", 5200) => Some(9),
            (TABLE_PASSIVES, "Conditional", 5200) => Some(8),
            // A row conditional on two bits (5300, Conditional 12: attack +3).
            (TABLE_ABILITIES, "Passive_ID", 7100) => Some(5300),
            (TABLE_PASSIVES, "Conditional", 5300) => Some(12),
            (TABLE_PASSIVES, "Prop1", 5300) => Some(9),
            // A row whose first Modifier is missing (5400: Prop1 9, Prop2 10 with Modifier2 2).
            (TABLE_ABILITIES, "Passive_ID", 7200) => Some(5400),
            (TABLE_PASSIVES, "Prop1", 5400) => Some(9),
            (TABLE_PASSIVES, "Prop2", 5400) => Some(10),
            // GOLEM_PROPERTIES taken as an item's ability (AbilityType 4) by 90104.
            (TABLE_ABILITIES, "Passive_ID", 90104) => Some(17),
            (TABLE_ABILITIES, "AbilityType", 90104) => Some(4),
            // Finesse's passive (5200) as an item's ability (7300, AbilityType 4).
            (TABLE_ABILITIES, "Passive_ID", 7300) => Some(5200),
            (TABLE_ABILITIES, "AbilityType", 7300) => Some(4),
            // Every other ability a row of its own kind (RemoveAbility needs one).
            (TABLE_ABILITIES, "AbilityType", _) => Some(1),
            // A passive of health +20 (18).
            (TABLE_ABILITIES, "Passive_ID", 90200) => Some(18),
            (TABLE_PASSIVES, "Prop1", 18) => Some(7),
            // TRAIT_FRAGILE (150001), passive 1001: health -20, defense -10, physical resistance -5.
            (TABLE_ABILITIES, "Passive_ID", 150001) => Some(1001),
            (TABLE_PASSIVES, "Prop1", 1001) => Some(7),
            (TABLE_PASSIVES, "Prop2", 1001) => Some(10),
            (TABLE_PASSIVES, "Prop3", 1001) => Some(33),
            // bitm_base: a longsword (2: Type 2, EquippableSlots 3), a kite shield (6: 3, 2).
            (6, "Type", 2) => Some(2),
            (6, "EquippableSlots", 2) => Some(3),
            (6, "Type", 6) => Some(3),
            (6, "EquippableSlots", 6) => Some(2),
            _ => None,
        }
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _: &str) -> Option<f32> {
        match (table, column, row) {
            (TABLE_PASSIVES, "Modifier1", 17) => Some(10.0),
            (TABLE_PASSIVES, "Modifier2", 17) => Some(-10.0),
            (TABLE_PASSIVES, "Modifier3", 17) => Some(50.0),
            (TABLE_PASSIVES, "Modifier1", 5200) => Some(5.0),
            (TABLE_PASSIVES, "Modifier1", 5300) => Some(3.0),
            (TABLE_PASSIVES, "Modifier2", 5400) => Some(2.0),
            (TABLE_PASSIVES, "Modifier1", 18) => Some(20.0),
            (TABLE_PASSIVES, "Modifier1", 1001) => Some(-20.0),
            (TABLE_PASSIVES, "Modifier2", 1001) => Some(-10.0),
            (TABLE_PASSIVES, "Modifier3", 1001) => Some(-5.0),
            _ => None,
        }
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == 111 && column == "BlendTree" && row == 5).then(|| "tree_a".to_owned())
    }
    fn item_template(&self, resref: &str) -> Option<crate::game::items::ItemTemplate> {
        let base_item = match resref {
            "sword" => 2,
            "shield" => 6,
            _ => return None,
        };
        Some(crate::game::items::ItemTemplate {
            base_item,
            stack: 1,
            ability: -1,
            ..Default::default()
        })
    }
}

fn run(w: &mut World, command: u16, args: Vec<crate::scripting::value::Value>) -> Vec<crate::scripting::value::Value> {
    use crate::scripting::machine::{Machine, Op, Script};
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&Passives);
    let mut machine = Machine::default();
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

#[test]
fn a_conditional_passive_follows_the_hands_on_equip_and_unequip() {
    use crate::scripting::value::Value::{Int as I, Object as O, String as S};
    let mut w = World::default();
    let c = creature(&mut w);
    let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
    // Dual-Weapon Finesse's passive (5200, Conditional 8: attack +5) with nothing in hand:
    // none.
    run(&mut w, ADD_ABILITY, vec![O(c), I(7000), I(0)]);
    assert_eq!(modifier(&w, 9), 0.0);
    let make = |w: &mut World, resref: &str| {
        let made = run(
            w,
            CREATE_ITEM_ON_OBJECT,
            vec![
                crate::scripting::value::Value::Resource(Arc::from(resref)),
                O(c),
                I(1),
                S(Arc::from("")),
                I(0),
                I(1),
            ],
        );
        let [O(item)] = made[..] else { panic!("{made:?}") };
        item
    };
    let (sword, second, shield) = (make(&mut w, "sword"), make(&mut w, "sword"), make(&mut w, "shield"));
    run(&mut w, EQUIP_ITEM, vec![O(c), O(sword), I(0), I(-1)]);
    assert_eq!(w.get(c).unwrap().abilities.weapon_style().bit(), Some(1));
    assert_eq!(modifier(&w, 9), 0.0);
    // A second sword in the off hand: dual weapons (8), on.
    run(&mut w, EQUIP_ITEM, vec![O(c), O(second), I(1), I(-1)]);
    assert_eq!(w.get(c).unwrap().abilities.weapon_style().bit(), Some(8));
    assert_eq!(modifier(&w, 9), 5.0);
    // A shield instead: weapon and shield (2), off.
    run(&mut w, EQUIP_ITEM, vec![O(c), O(shield), I(1), I(-1)]);
    assert_eq!(w.get(c).unwrap().abilities.weapon_style().bit(), Some(2));
    assert_eq!(modifier(&w, 9), 0.0);
    // The swords again, then the talent removed while dual-wielding: off.
    run(&mut w, EQUIP_ITEM, vec![O(c), O(second), I(1), I(-1)]);
    assert_eq!(modifier(&w, 9), 5.0);
    run(&mut w, REMOVE_ABILITY, vec![O(c), I(7000)]);
    assert_eq!(modifier(&w, 9), 0.0);
    // Gained while dual-wielding: on at once.
    run(&mut w, ADD_ABILITY, vec![O(c), I(7000), I(0)]);
    assert_eq!(modifier(&w, 9), 5.0);
}

/// `CCCreature::OnItemUnequipped` (0x006C19F0) reapplies the passives for the weapon condition (`ReapplyPassivesForCondition`
/// 0x0071B970, CALL at 0x006C1AD5) after the block a lootable corpse skips (0x006C1A76 jumps to 0x006C1ACC, before the
/// call): the off hand's sword taken off ends the dual-weapon passive, for the living and for a dead creature with loot
/// in its body bag, whose appearance slot keeps the sword's look.
#[test]
fn on_item_unequipped_0x006c19f0_reapplies_the_passives_lootable_corpse_or_not() {
    use crate::animation::character::{NO_BASE_ITEM, slot_of_inventory_slot};
    use crate::scripting::value::Value::{Int as I, Object as O, String as S};
    let mut w = World::default();
    let c = creature(&mut w);
    let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
    run(&mut w, ADD_ABILITY, vec![O(c), I(7000), I(0)]);
    let make = |w: &mut World| {
        let made = run(
            w,
            CREATE_ITEM_ON_OBJECT,
            vec![
                crate::scripting::value::Value::Resource(Arc::from("sword")),
                O(c),
                I(1),
                S(Arc::from("")),
                I(0),
                I(1),
            ],
        );
        let [O(item)] = made[..] else { panic!("{made:?}") };
        item
    };
    let (sword, second) = (make(&mut w), make(&mut w));
    let bag = w.add(ObjectType::Placeable, "bag", "bag", w.module(), Vec3::ZERO);
    let loot = w.add(
        ObjectType::Item,
        "i",
        "i",
        crate::scripting::value::OBJECT_INVALID,
        Vec3::ZERO,
    );
    w.get_mut(loot).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item: 2,
        stack: 1,
        ..Default::default()
    }));
    let look = |w: &World| {
        w.get(c)
            .unwrap()
            .creature
            .slot_looks
            .get_slot_base_item(slot_of_inventory_slot(1))
    };
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&Passives);
    assert!(f.equip(c, sword, 0, -1));
    assert!(f.equip(c, second, 1, -1));
    assert_eq!(modifier(f.game.world, 9), 5.0);
    assert!(f.unequip(c, second));
    assert_eq!(f.game.world.get(c).unwrap().abilities.weapon_style().bit(), Some(1));
    assert_eq!(modifier(f.game.world, 9), 0.0);
    assert_eq!(look(f.game.world), NO_BASE_ITEM);
    // Dead, with an item in its bag.
    assert!(f.equip(c, second, 1, -1));
    assert_eq!(modifier(f.game.world, 9), 5.0);
    let worn = look(f.game.world);
    assert_ne!(worn, NO_BASE_ITEM);
    f.game.world.set_dead_for_test(c, true);
    f.game.world.get_mut(c).unwrap().state.insert("body_bag", bag as i32);
    f.put_in(bag, loot);
    assert!(f.unequip(c, second));
    assert_eq!(look(f.game.world), worn, "the skipped block");
    assert_eq!(f.game.world.get(c).unwrap().abilities.weapon_style().bit(), Some(1));
    assert_eq!(modifier(f.game.world, 9), 0.0);
}

/// A save's modifiers hold the unconditional passives and not the conditional ones (the save `0x0071BA40`); the
/// restored equipment's on-equips put the conditional ones on for the hands (`0x006C16E0` → `0x0071B970`), and
/// nothing is applied twice (#303: the hero dual-wielding with Dual-Weapon Finesse, attack and defense +5 short).
#[test]
fn a_restored_creature_takes_its_conditional_passives_from_its_restored_weapons() {
    use crate::game::items::saved::{Holding, SavedItem, restore_item};
    use crate::scripting::value::Value::{Int as I, Object as O};
    let mut w = World::default();
    let c = creature(&mut w);
    let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
    // Restored as the save has it: Finesse (7000, conditional) and GOLEM_PROPERTIES (90103: armour +10, defense
    // −10, physical resistance +50, unconditional, so already inside the saved modifiers); attack's modifier 6
    // from elsewhere.
    for (p, m) in [(9, 6.0), (10, -10.0), (11, 10.0), (33, 50.0)] {
        restore_property(&mut w, c, p, 0.0, m, None);
    }
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&Passives);
    for a in [7000, 90103] {
        f.add_ability(c, a, None, crate::game::abilities::giving::Acquisition::FromSave);
    }
    crate::game::abilities::passives::properties_loaded(f.game.world, c);
    for slot in [0, 1] {
        let sword = SavedItem {
            resref: "sword".into(),
            stack: 1,
            ..Default::default()
        };
        restore_item(&mut f, c, &sword, Holding::Slot { slot, set: 0 });
    }
    assert_eq!(w.get(c).unwrap().abilities.weapon_style().bit(), Some(8));
    assert_eq!(modifier(&w, 9), 11.0);
    assert_eq!(modifier(&w, 11), 10.0);
    assert_eq!(modifier(&w, 10), -10.0);
    // An ability added afterwards gives its own passive only: the restored ones are not applied again.
    run(&mut w, ADD_ABILITY, vec![O(c), I(90200), I(0)]);
    assert_eq!(modifier(&w, 11), 10.0);
    assert_eq!(modifier(&w, 9), 11.0);
}

/// `AddAbility` 0x0071EC8C: a newly added ability's passive is put on (`ApplyPassive(ability, stats +0x1B8, 1)`
/// 0x0071B600) for the creature's current weapon condition: an unconditional row gives its modifier at once, a row
/// conditional on dual weapons gives nothing to empty hands; an ability already held puts nothing on again
/// (0x0071EB21).
#[test]
fn add_ability_0x0071eac0_puts_a_new_abilitys_passive_on_for_the_current_condition() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    let mut w = World::default();
    let c = creature(&mut w);
    let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
    run(&mut w, ADD_ABILITY, vec![O(c), I(90103), I(0)]);
    assert_eq!(modifier(&w, 11), 10.0);
    run(&mut w, ADD_ABILITY, vec![O(c), I(7000), I(0)]);
    assert_eq!(
        modifier(&w, 9),
        0.0,
        "conditional on dual weapons: none for empty hands"
    );
    run(&mut w, ADD_ABILITY, vec![O(c), I(90103), I(0)]);
    assert_eq!(modifier(&w, 11), 10.0, "held: not put on twice");
}

/// An animation tree is applied for the first ability that wants it and removed with the last (`AddAbility` 0x0071EAC0 and
/// `RemoveAbility` 0x0071EF00 count them by name), so abilities sharing one never apply or drop it twice.
#[test]
fn a_shared_animation_tree_is_applied_once_and_removed_with_the_last_ability() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    let mut w = World::default();
    let c = creature(&mut w);
    let orders = |w: &World| -> Vec<(i32, String)> {
        w.get(c)
            .unwrap()
            .creature
            .tree_orders
            .iter()
            .filter_map(|t| match t {
                TreeOrder::Apply { kind, name } if name == "tree_a" => Some((*kind, name.clone())),
                _ => None,
            })
            .collect()
    };
    run(&mut w, ADD_ABILITY, vec![O(c), I(90103), I(0)]);
    run(&mut w, ADD_ABILITY, vec![O(c), I(90200), I(0)]);
    assert_eq!(orders(&w), [(0, "tree_a".to_owned())], "applied once for two abilities");
    run(&mut w, REMOVE_ABILITY, vec![O(c), I(90103)]);
    assert_eq!(orders(&w).len(), 1, "still wanted by the other");
    run(&mut w, REMOVE_ABILITY, vec![O(c), I(90200)]);
    assert_eq!(orders(&w), [(0, "tree_a".to_owned()), (2, "tree_a".to_owned())]);
}

#[test]
fn an_items_ability_keeps_its_passive_and_clearing_keeps_the_modifiers() {
    use crate::scripting::value::Value::{Int as I, Object as O};
    let mut w = World::default();
    let c = creature(&mut w);
    let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
    // An item's ability is given by the equipment, not by AddAbility (the command refuses AbilityType 4, 0x00669AB0).
    run(&mut w, ADD_ABILITY, vec![O(c), I(90104), I(0)]);
    assert!(!w.get(c).unwrap().abilities.holds(90104));
    {
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&Passives);
        f.add_ability(
            c,
            90104,
            Some(crate::scripting::value::OBJECT_INVALID),
            crate::game::abilities::giving::Acquisition::Live,
        );
    }
    assert_eq!(modifier(&w, 11), 10.0);
    // RemoveAbility of an item's ability: refused, the passive kept.
    run(&mut w, REMOVE_ABILITY, vec![O(c), I(90104)]);
    assert!(w.get(c).unwrap().abilities.holds(90104));
    assert_eq!(modifier(&w, 11), 10.0);
    // ClearCreatureProperties: the bases back to their defaults, the modifiers kept.
    run(
        &mut w,
        SET_CREATURE_PROPERTY,
        vec![
            O(c),
            I(11),
            crate::scripting::value::Value::Float(4.0),
            I(BASE.number()),
        ],
    );
    assert_eq!(w.get(c).unwrap().properties.value(11, BASE), 4.0);
    run(&mut w, CLEAR_CREATURE_PROPERTIES, vec![O(c)]);
    assert_eq!(w.get(c).unwrap().properties.value(11, BASE), 0.0);
    assert_eq!(modifier(&w, 11), 10.0);
    assert_eq!(modifier(&w, 33), 50.0);
    // A health passive put on at full health raises the current with the maximum; at less
    // than full, not.
    let health = |w: &World, kind| w.get(c).unwrap().properties.value(7, kind);
    run(&mut w, ADD_ABILITY, vec![O(c), I(90200), I(0)]);
    assert_eq!((health(&w, CURRENT), health(&w, TOTAL)), (21.0, 21.0));
    run(&mut w, REMOVE_ABILITY, vec![O(c), I(90200)]);
    run(
        &mut w,
        SET_CREATURE_PROPERTY,
        vec![
            O(c),
            I(7),
            crate::scripting::value::Value::Float(10.0),
            I(BASE.number()),
        ],
    );
    run(
        &mut w,
        SET_CREATURE_PROPERTY,
        vec![
            O(c),
            I(7),
            crate::scripting::value::Value::Float(5.0),
            I(CURRENT.number()),
        ],
    );
    run(&mut w, ADD_ABILITY, vec![O(c), I(90200), I(0)]);
    assert_eq!((health(&w, CURRENT), health(&w, TOTAL)), (5.0, 30.0));
}

#[test]
fn an_abilitys_passive_goes_on_the_modifiers_and_off_again() {
    use crate::scripting::machine::{Machine, Op, Script};
    use crate::scripting::value::Value;
    let mut w = World::default();
    let c = creature(&mut w);
    // A template's ability (as a placed creature has it before its spawn), synced once:
    // Valor's armour 13 from his items, defense +4 from his shield, as in play.
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&Passives);
    f.update_property(c, 11, MODIFIER, 13.0);
    f.update_property(c, 10, MODIFIER, 4.0);
    f.add_ability(c, 90103, None, crate::game::abilities::giving::Acquisition::Live);
    let modifier = |w: &World, p| crate::game::combat::property(w.get(c).unwrap(), p, MODIFIER);
    assert_eq!(modifier(&w, 11), 23.0);
    assert_eq!(modifier(&w, 10), -6.0);
    assert_eq!(modifier(&w, 33), 50.0);
    // AddAbility of one with no passive, and of a conditional one: nothing more;
    // RemoveAbility of the golem's: its passive off.
    let run = |w: &mut World, command, args: Vec<Value>| {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("test", ops));
        let mut f = crate::scripting::delivery::functions(w);
        f.game.tables = Some(&Passives);
        Machine::default().run(&script, &mut f).unwrap();
    };
    run(
        &mut w,
        ADD_ABILITY,
        vec![Value::Object(c), Value::Int(200254), Value::Int(0)],
    );
    run(
        &mut w,
        ADD_ABILITY,
        vec![Value::Object(c), Value::Int(7000), Value::Int(0)],
    );
    assert_eq!(modifier(&w, 11), 23.0);
    assert_eq!(modifier(&w, 9), 0.0);
    run(&mut w, REMOVE_ABILITY, vec![Value::Object(c), Value::Int(90103)]);
    assert_eq!(modifier(&w, 11), 13.0);
    assert_eq!(modifier(&w, 10), 4.0);
    assert_eq!(modifier(&w, 33), 0.0);
    // Added again: on again, once.
    run(
        &mut w,
        ADD_ABILITY,
        vec![Value::Object(c), Value::Int(90103), Value::Int(0)],
    );
    assert_eq!(modifier(&w, 11), 23.0);
}

/// A creature holding `ability`, its weapon condition `condition`, with its passive synced (`ApplyPassive(ability,
/// condition, 1)`); `setup` runs on it first.
fn passive_synced(w: &mut World, ability: i32, condition: i32, setup: impl FnOnce(&mut Object)) -> u32 {
    let c = creature(w);
    let o = w.get_mut(c).unwrap();
    let style = match condition {
        1 => crate::game::abilities::passives::WeaponStyle::OneWeapon,
        2 => crate::game::abilities::passives::WeaponStyle::WeaponAndShield,
        4 => crate::game::abilities::passives::WeaponStyle::TwoHanded,
        8 => crate::game::abilities::passives::WeaponStyle::DualWeapons,
        16 => crate::game::abilities::passives::WeaponStyle::RangedOrStaff,
        _ => crate::game::abilities::passives::WeaponStyle::NoStyle,
    };
    o.abilities.stand_at(style);
    setup(o);
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&Passives);
    f.add_ability(c, ability, None, crate::game::abilities::giving::Acquisition::Live);
    c
}

/// Takes `ability` off a creature (`ApplyPassive(ability, condition, 0)`, as `RemoveAbility` 0x0071EF00 does).
fn passive_removed(w: &mut World, c: u32, ability: i32) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&Passives);
    let kind = crate::game::abilities::held::AbilityType::of_ability(Some(&Passives), ability).unwrap();
    f.remove_ability(c, ability, kind, "", crate::game::abilities::giving::Removal::Whole);
}

/// Health with a Min of 0 and no engine link, so a passive can take its total to 0.
fn health_from_zero() -> Arc<Rows> {
    let mut rows = Rows::new();
    rows.insert(
        HEALTH,
        Row {
            kind: Kind::Depletable,
            min: 0.0,
            max: 9999.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        },
    );
    Arc::new(rows)
}

/// abi_base's Passive_ID 0, or no cell (`CRules::GetInt` leaves its 0), ends `ApplyPassive` at 0x0071B664: no modifier.
#[test]
fn apply_passive_0x0071b600_gives_nothing_for_an_ability_with_no_passive() {
    let mut w = World::default();
    for ability in [200254, 999] {
        let c = passive_synced(&mut w, ability, 0xFF, |_| {});
        for p in [9, 10, 11, 33] {
            assert_eq!(property(&w, c, p, MODIFIER), 0.0);
        }
    }
}

/// The loop also leaves at the first Modifier that cannot be read (0x0071B7F8), so the pairs after it give nothing.
#[test]
fn apply_passive_0x0071b600_gives_nothing_past_an_unreadable_modifier() {
    let mut w = World::default();
    let c = passive_synced(&mut w, 7200, 0xFF, |_| {});
    assert_eq!(property(&w, c, 9, MODIFIER), 0.0);
    assert_eq!(property(&w, c, 10, MODIFIER), 0.0);
}

/// A row with Conditional 0 gives its modifiers for every condition (0x0071B6B5 to 0x0071B6E8). A conditional row gives
/// them only for a condition of 1, 2, 4, 8 or 16 whose bit Conditional has: every other condition is the jump table's
/// default (0x0071B6C4), which leaves the factor at 0.
#[test]
fn apply_passive_0x0071b600_gives_a_conditional_row_only_for_a_single_bit_it_has() {
    let mut w = World::default();
    for condition in [1, 2, 4, 8, 16, 12, 0xFF] {
        let c = passive_synced(&mut w, 90103, condition, |_| {});
        assert_eq!(property(&w, c, 11, MODIFIER), 10.0, "condition {condition}");
        // Finesse (5200, Conditional 8: attack +5).
        let d = passive_synced(&mut w, 7000, condition, |_| {});
        let expected = if condition == 8 { 5.0 } else { 0.0 };
        assert_eq!(property(&w, d, 9, MODIFIER), expected, "condition {condition}");
        // Conditional 12 (attack +3): bits 4 and 8, each alone; 12 itself is no single bit.
        let e = passive_synced(&mut w, 7100, condition, |_| {});
        let expected = if matches!(condition, 4 | 8) { 3.0 } else { 0.0 };
        assert_eq!(property(&w, e, 9, MODIFIER), expected, "condition {condition}");
    }
}

/// `AddModifier(p, v, 1)` (flag pushed at 0x0071B82F): a passive that takes health from above 0 to 0 kills, with the
/// death effect the flag asks for (`OnHealthChanged` 0x006BC4B0). Taking one off adds with the same flag.
#[test]
fn apply_passive_0x0071b600_kills_with_a_health_it_takes_to_zero() {
    let mut w = World::default();
    w.set_property_rows((*health_from_zero()).clone());
    // TRAIT_FRAGILE's health -20 on a health of 20.
    let c = passive_synced(&mut w, 150001, 0xFF, |o| {
        o.properties.set(HEALTH, BASE, 20.0);
        o.properties.set(HEALTH, CURRENT, 20.0);
    });
    assert_eq!(property(&w, c, HEALTH, CURRENT), 0.0);
    assert!(w.is_dead(c));
    assert_eq!(death_effects(&w, c), 1);
    // A health +20 passive, the base then 0 and the current 20: taken off, the total and current fall to 0.
    let d = passive_synced(&mut w, 90200, 0xFF, |o| {
        o.properties.set(HEALTH, BASE, 20.0);
        o.properties.set(HEALTH, CURRENT, 20.0);
    });
    (w.get_mut(d).unwrap()).properties.set(HEALTH, BASE, 0.0);
    assert_eq!(property(&w, d, HEALTH, CURRENT), 20.0);
    assert_eq!(death_effects(&w, d), 0);
    passive_removed(&mut w, d, 90200);
    assert_eq!(property(&w, d, HEALTH, CURRENT), 0.0);
    assert_eq!(death_effects(&w, d), 1);
}

/// A health passive put on a creature at full health raises its current with its maximum (`SetCurrent(7, current +
/// Modifier, 0)` at 0x0071B8C3, where the truncated current is the old maximum, 0x0071B897). One short of full is not.
#[test]
fn apply_passive_0x0071b600_keeps_a_full_health_full() {
    let mut w = World::default();
    let full = passive_synced(&mut w, 90200, 0xFF, |o| {
        o.properties.set(HEALTH, BASE, 100.0);
        o.properties.set(HEALTH, CURRENT, 100.0);
    });
    assert_eq!(property(&w, full, HEALTH, TOTAL), 120.0);
    assert_eq!(property(&w, full, HEALTH, CURRENT), 120.0);
    let short = passive_synced(&mut w, 90200, 0xFF, |o| {
        o.properties.set(HEALTH, BASE, 100.0);
        o.properties.set(HEALTH, CURRENT, 50.0);
    });
    assert_eq!(property(&w, short, HEALTH, TOTAL), 120.0);
    assert_eq!(property(&w, short, HEALTH, CURRENT), 50.0);
}

/// Taking a passive off never moves the current with the maximum (`apply` tested at 0x0071B873): TRAIT_FRAGILE taken
/// off a creature full at 80 raises its maximum to 100 and leaves its current at 80.
#[test]
fn apply_passive_0x0071b600_taken_off_leaves_the_current() {
    let mut w = World::default();
    let c = passive_synced(&mut w, 150001, 0xFF, |o| o.properties.set(HEALTH, BASE, 100.0));
    (w.get_mut(c).unwrap()).properties.set(HEALTH, CURRENT, 80.0);
    assert_eq!(property(&w, c, HEALTH, TOTAL), 80.0);
    passive_removed(&mut w, c, 150001);
    assert_eq!(property(&w, c, HEALTH, TOTAL), 100.0);
    assert_eq!(property(&w, c, HEALTH, CURRENT), 80.0);
}

/// Puts a longsword (bitm_base 2) in `c`'s main hand and, with `dual`, another in its off hand: condition 1 or 8.
fn hold_swords(w: &mut World, c: u32, dual: bool) {
    let main = hand_item(w, 2);
    w.get_mut(c)
        .unwrap()
        .equipped
        .insert(crate::game::items::SLOT_MAIN, main);
    if dual {
        let off = hand_item(w, 2);
        w.get_mut(c)
            .unwrap()
            .equipped
            .insert(crate::game::items::SLOT_OFFHAND, off);
    } else {
        w.get_mut(c).unwrap().equipped.remove(&crate::game::items::SLOT_OFFHAND);
    }
}

/// `ReapplyPassivesForCondition` (0x0071B970), as the on-equip and on-unequip call it.
fn reapply(w: &mut World, c: u32) {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(&Passives);
    f.reapply_passives_for_weapons(c);
}

/// The hands' condition the same as the stored one: nothing is walked (JZ at 0x0071B982). An ability held whose
/// passive is not on stays off.
#[test]
fn reapply_passives_for_condition_0x0071b970_does_nothing_for_the_same_condition() {
    let mut w = World::default();
    let c = passive_synced(&mut w, 7000, 8, |_| {});
    hold_swords(&mut w, c, true);
    w.get_mut(c)
        .unwrap()
        .abilities
        .give(crate::game::abilities::held::AbilityType::Talent, 90103);
    reapply(&mut w, c);
    assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
    assert_eq!(property(&w, c, 11, MODIFIER), 0.0);
    assert_eq!(w.get(c).unwrap().abilities.weapon_style().bit(), Some(8));
}

/// At a change of condition each passive comes off for the old one and on for the new (0x0071B9DD, 0x0071BA09): Finesse
/// (Conditional 8, attack +5) goes on with dual swords and off with one.
#[test]
fn reapply_passives_for_condition_0x0071b970_moves_a_conditional_passive_with_the_hands() {
    let mut w = World::default();
    let c = passive_synced(&mut w, 7000, 0xFF, |_| {});
    assert_eq!(property(&w, c, 9, MODIFIER), 0.0);
    hold_swords(&mut w, c, true);
    reapply(&mut w, c);
    assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
    hold_swords(&mut w, c, false);
    reapply(&mut w, c);
    assert_eq!(property(&w, c, 9, MODIFIER), 0.0);
}

/// An unconditional passive taken off and put on again at a change of condition nets to what it was.
#[test]
fn reapply_passives_for_condition_0x0071b970_leaves_an_unconditional_passive_as_it_was() {
    let mut w = World::default();
    let c = passive_synced(&mut w, 90103, 0xFF, |_| {});
    for dual in [true, false] {
        hold_swords(&mut w, c, dual);
        reapply(&mut w, c);
        assert_eq!(property(&w, c, 11, MODIFIER), 10.0);
        assert_eq!(property(&w, c, 10, MODIFIER), -10.0);
        assert_eq!(property(&w, c, 33, MODIFIER), 50.0);
    }
}

/// The new condition is stored after the walk (0x0071BA2B): a second call with the same hands changes nothing, and the
/// next change takes off what this one put on.
#[test]
fn reapply_passives_for_condition_0x0071b970_stores_the_new_condition() {
    let mut w = World::default();
    let c = passive_synced(&mut w, 7000, 0xFF, |_| {});
    hold_swords(&mut w, c, true);
    reapply(&mut w, c);
    assert_eq!(w.get(c).unwrap().abilities.weapon_style().bit(), Some(8));
    reapply(&mut w, c);
    assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
    hold_swords(&mut w, c, false);
    reapply(&mut w, c);
    assert_eq!(w.get(c).unwrap().abilities.weapon_style().bit(), Some(1));
    assert_eq!(property(&w, c, 9, MODIFIER), 0.0);
}

/// The fourth vector, the item abilities (stats +0x180), is walked too: an item's ability with a conditional passive
/// follows the hands.
#[test]
fn reapply_passives_for_condition_0x0071b970_walks_the_item_abilities() {
    let mut w = World::default();
    let c = passive_synced(&mut w, 7300, 0xFF, |_| {});
    hold_swords(&mut w, c, true);
    reapply(&mut w, c);
    assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
}

/// Each ability's passive comes off and goes on again before the next's (0x0071B9B0 to 0x0071BA1A): a full creature with
/// an unconditional health +20 (a talent) and a conditional attack +5 (an item's) stays full at its maximum when
/// the condition changes.
#[test]
fn reapply_passives_for_condition_0x0071b970_keeps_a_full_health_full() {
    let mut w = World::default();
    let c = passive_synced(&mut w, 90200, 0xFF, |o| {
        o.properties.set(HEALTH, BASE, 100.0);
        o.properties.set(HEALTH, CURRENT, 100.0);
    });
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&Passives);
    f.add_ability(c, 7300, None, crate::game::abilities::giving::Acquisition::Live);
    assert_eq!(property(&w, c, HEALTH, CURRENT), 120.0);
    hold_swords(&mut w, c, true);
    reapply(&mut w, c);
    assert_eq!(property(&w, c, HEALTH, TOTAL), 120.0);
    assert_eq!(property(&w, c, HEALTH, CURRENT), 120.0);
    assert_eq!(property(&w, c, 9, MODIFIER), 5.0);
}

/// TRAIT_FRAGILE's health -20 on a template creature (health at its Min, 1, before its spawn's
/// scaling) leaves it alive: ApplyPassive (0x0071B600) moves the current only where the
/// maximum (vtable +0x128, the TOTAL truncated) changed and the current after the modifier is
/// the old maximum. The bec210 estate's guards (#223) carry it and died at their placing.
#[test]
fn a_fragile_template_creature_lives_to_be_scaled() {
    let mut w = World::default();
    let c = creature(&mut w);
    let health = |w: &World, kind| w.get(c).unwrap().properties.value(7, kind);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&Passives);
    f.add_ability(c, 150001, None, crate::game::abilities::giving::Acquisition::Live);
    assert_eq!(
        (health(&w, MODIFIER), health(&w, TOTAL), health(&w, CURRENT)),
        (-20.0, 1.0, 1.0)
    );
    assert!(!w.is_dead(c));
    // The spawn's AS_SetDepletable: the base, then the current filled to the total.
    let o = w.get_mut(c).unwrap();
    o.properties.set(7, BASE, 100.0);
    let total = o.properties.value(7, TOTAL);
    o.properties.set(7, CURRENT, total);
    assert_eq!((health(&w, TOTAL), health(&w, CURRENT)), (80.0, 80.0));
    // Put on a creature at full health: the maximum falls, the current is pulled down to it by
    // the modifier's clamp, which is no longer the old maximum, so it is not lowered again.
    let d = creature(&mut w);
    let o = w.get_mut(d).unwrap();
    o.properties.set(7, BASE, 100.0);
    o.properties.set(7, CURRENT, 100.0);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&Passives);
    f.add_ability(d, 150001, None, crate::game::abilities::giving::Acquisition::Live);
    let o = w.get(d).unwrap();
    assert_eq!(
        (o.properties.value(7, TOTAL), o.properties.value(7, CURRENT)),
        (80.0, 80.0)
    );
}

/// A creature's maximum health as the scripts read it: Deprecated_GetMaxHealth (0x0065A2C0), the creature's slot +0x128,
/// `CCCreature::GetMaxHealth` (0x006AB530).
fn max_health(w: &mut World, c: u32) -> Vec<Value> {
    crate::test_support::call(
        w,
        c,
        crate::scripting::commands::names::DEPRECATED_GET_MAX_HEALTH,
        &[Value::Object(c)],
    )
}

/// `CCCreature::GetMaxHealth` (0x006AB530) under a passive's Health modifier (`ApplyPassive` 0x0071B600 reads it before and
/// after): TRAIT_FRAGILE's -20 lowers the maximum by 20, but not below Health's Min of 1.
#[test]
fn get_max_health_0x006ab530_follows_a_passives_modifier_within_min() {
    let mut w = World::default();
    for (base, expected) in [(100.0, 80), (10.0, 1)] {
        let c = creature(&mut w);
        (w.get_mut(c).unwrap())
            .properties
            .set(crate::game::combat::HEALTH, BASE, base);
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&Passives);
        f.add_ability(c, 150001, None, crate::game::abilities::giving::Acquisition::Live);
        assert_eq!(max_health(&mut w, c), [Value::Int(expected)], "base {base}");
    }
}

/// `TickCooldowns` (0x0071CA70) is the client update's (slot 0x160): a creature off `ClientAIMaster`'s list or throttled
/// this frame keeps its remaining time, the throttle's gathered time is taken off when it passes, and a creature whose
/// Combatant byte is set is never ticked.
#[test]
fn cooldowns_run_with_the_client_update() {
    let mut w = World::default();
    let c = creature(&mut w);
    w.get_mut(c)
        .unwrap()
        .abilities
        .cooldowns_mut()
        .running(1, "", 20.0, 20.0);
    let left = |w: &World| w.get(c).unwrap().abilities.cooldowns().remaining(1, "");
    // Throttled two frames, then given the three seconds at once: the remaining time is as if ticked each frame.
    for _ in 0..2 {
        w.slice.set_client_pass([(c, None)]);
        super::tick_cooldowns(&mut w, 1.0);
    }
    assert_eq!(left(&w), 20.0, "nothing was taken off");
    w.slice.set_client_pass([(c, Some(3.0))]);
    super::tick_cooldowns(&mut w, 1.0);
    assert_eq!(left(&w), 17.0);
    // A conversation does not stop it.
    w.frozen.insert(c);
    w.slice.set_client_pass([(c, Some(1.0))]);
    super::tick_cooldowns(&mut w, 1.0);
    assert_eq!(left(&w), 16.0);
    w.get_mut(c).unwrap().state.insert("combatant", 1);
    super::tick_cooldowns(&mut w, 1.0);
    assert_eq!(left(&w), 16.0, "a non-combatant's cooldowns stand");
}

/// A frame of `secs` on the world's clock with `c`'s client update run for those seconds (`CooldownManager::Tick`
/// 0x0071C840 through `TickCooldowns` 0x0071CA70).
fn tick_frame(w: &mut World, c: u32, secs: f32) {
    w.slice.set_client_pass([(c, Some(secs))]);
    super::tick_cooldowns(w, secs);
}

/// `c`'s cooldown under (ability, tag), if one is kept.
fn cooling(w: &World, c: u32, ability: i32, tag: &str) -> Option<crate::game::abilities::cooldowns::CooldownEntry> {
    w.get(c)
        .unwrap()
        .abilities
        .cooldowns()
        .entries()
        .iter()
        .find(|e| e.ability() == ability && e.tag().eq_ignore_ascii_case(tag))
        .cloned()
}

/// The seconds left of `c`'s cooldown under (ability, tag): 0 for none, as `Find` (0x0071C250) finding no entry reads.
fn left(w: &World, c: u32, ability: i32, tag: &str) -> f64 {
    cooling(w, c, ability, tag).map_or(0.0, |cd| f64::from(cd.left()))
}

/// The fraction left of `c`'s cooldown under (ability, tag): 0 for none.
fn fraction_left(w: &World, c: u32, ability: i32, tag: &str) -> f32 {
    cooling(w, c, ability, tag).map_or(0.0, |cd| cd.fraction())
}

/// A creature with ability 10 set cooling for `secs` (`CooldownManager::SetCooldown` 0x0071D630).
fn cooling_creature(w: &mut World, secs: f32) -> u32 {
    let c = creature(w);
    w.get_mut(c)
        .unwrap()
        .abilities
        .give(crate::game::abilities::held::AbilityType::Talent, 10);
    w.get_mut(c).unwrap().abilities.cooldowns_mut().set(10, "", secs);
    c
}

/// `CooldownManager::Tick` 0x0071C879-0x0071C8AE: the tick's seconds are taken off the entry's remaining time (+0x24).
#[test]
fn tick_0x0071c840_takes_the_seconds_off_the_remaining_time() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, 4.0);
    tick_frame(&mut w, c, 1.0);
    assert_eq!(left(&w, c, 10, ""), 3.0);
    tick_frame(&mut w, c, 0.5);
    assert_eq!(left(&w, c, 10, ""), 2.5);
}

/// `CooldownManager::Tick` 0x0071C88A-0x0071C899: a remaining time that would fall below 0 is 0, never negative.
#[test]
fn tick_0x0071c840_floors_the_remaining_time_at_0() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, 2.0);
    tick_frame(&mut w, c, 5.0);
    assert_eq!(left(&w, c, 10, ""), 0.0);
    assert_eq!(fraction_left(&w, c, 10, ""), 0.0);
}

/// `CooldownManager::Tick` 0x0071C893: the `JP` is taken for an unordered compare too, so a NaN remaining time is made 0
/// and the cooldown ends at the tick.
#[test]
fn tick_0x0071c840_makes_a_nan_remaining_time_0() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, f32::NAN);
    tick_frame(&mut w, c, 1.0);
    let l = left(&w, c, 10, "");
    assert_eq!(l, 0.0, "{l}");
    assert_eq!(fraction_left(&w, c, 10, ""), 0.0);
}

/// `CooldownManager::Tick` 0x0071C8C8-0x0071C8DA: the fraction left (+0x34) is the new remaining time over the duration
/// set (+0x20) where 0 < duration.
#[test]
fn tick_0x0071c840_makes_the_fraction_the_remaining_time_over_the_duration() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, 4.0);
    tick_frame(&mut w, c, 1.0);
    assert_eq!(fraction_left(&w, c, 10, ""), 0.75);
    tick_frame(&mut w, c, 0.5);
    assert_eq!(fraction_left(&w, c, 10, ""), 0.625);
}

/// `CooldownManager::Tick` 0x0071C8C4: a duration of 0, below 0 or NaN gives a fraction left of 0 (the `FLDZ` is passed
/// on), whatever the remaining time.
#[test]
fn tick_0x0071c840_gives_a_fraction_of_0_for_a_duration_not_above_0() {
    for duration in [0.0, -1.0, f32::NAN] {
        let mut w = World::default();
        let c = creature(&mut w);
        w.get_mut(c)
            .unwrap()
            .abilities
            .cooldowns_mut()
            .running(10, "", 3.0, duration);
        tick_frame(&mut w, c, 1.0);
        assert_eq!(left(&w, c, 10, ""), 2.0);
        assert_eq!(fraction_left(&w, c, 10, ""), 0.0, "duration {duration}");
    }
}

/// `CooldownManager::Tick` 0x0071C8DC-0x0071C909: an entry reaching 0 is taken off the cooling list and reads as no
/// cooldown from then on; frames the creature is not ticked do not bring it back.
#[test]
fn tick_0x0071c840_ends_an_entry_reaching_0() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, 2.0);
    tick_frame(&mut w, c, 2.0);
    assert_eq!(left(&w, c, 10, ""), 0.0);
    assert_eq!(fraction_left(&w, c, 10, ""), 0.0);
    for _ in 0..3 {
        w.slice.set_client_pass([(c, None)]);
        super::tick_cooldowns(&mut w, 1.0);
    }
    assert_eq!(left(&w, c, 10, ""), 0.0, "an ended cooldown stays ended");
    tick_frame(&mut w, c, 1.0);
    assert_eq!(left(&w, c, 10, ""), 0.0);
}

/// `CooldownManager::Tick` 0x0071C8F1: an entry still above 0 stays cooling and the walk goes on, so every entry of the
/// manager is ticked in the one call, an item's under its tag as the creature's own.
#[test]
fn tick_0x0071c840_ticks_every_entry_still_cooling() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, 4.0);
    w.get_mut(c)
        .unwrap()
        .abilities
        .cooldowns_mut()
        .running(20, "ring", 6.0, 6.0);
    tick_frame(&mut w, c, 1.0);
    assert_eq!(left(&w, c, 10, ""), 3.0);
    assert_eq!(left(&w, c, 20, "ring"), 5.0);
    tick_frame(&mut w, c, 1.0);
    assert_eq!(left(&w, c, 10, ""), 2.0);
    assert_eq!(left(&w, c, 20, "ring"), 4.0);
}

/// `CooldownManager::Tick` 0x0071C90E-0x0071C95B: the erase hands back the next entry, so one entry ending neither stops
/// the walk nor touches the others, each taking the same seconds.
#[test]
fn tick_0x0071c840_ends_one_entry_without_stopping_the_others() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, 2.0);
    w.get_mut(c)
        .unwrap()
        .abilities
        .give(crate::game::abilities::held::AbilityType::Talent, 11);
    w.get_mut(c).unwrap().abilities.cooldowns_mut().set(11, "", 5.0);
    tick_frame(&mut w, c, 3.0);
    assert_eq!(left(&w, c, 10, ""), 0.0);
    assert_eq!(left(&w, c, 11, ""), 2.0);
    assert_eq!(fraction_left(&w, c, 11, ""), 0.4);
    tick_frame(&mut w, c, 1.0);
    assert_eq!(left(&w, c, 11, ""), 1.0);
}

/// `CCCreatureStats::TickCooldowns` 0x0071CA75-0x0071CA7F: the seconds given are passed on to the creature's manager as
/// they are, each entry losing exactly those.
#[test]
fn tick_cooldowns_0x0071ca70_ticks_by_exactly_the_seconds_given() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, 4.0);
    tick_frame(&mut w, c, 0.25);
    assert_eq!(left(&w, c, 10, ""), 3.75);
    tick_frame(&mut w, c, 1.5);
    assert_eq!(left(&w, c, 10, ""), 2.25);
}

/// `CCCreatureStats::TickCooldowns` 0x0071CA7A: the manager ticked is this creature's own; another creature's cooldowns,
/// its update not run this frame, keep their remaining time.
#[test]
fn tick_cooldowns_0x0071ca70_ticks_only_the_creatures_own_manager() {
    let mut w = World::default();
    let c = cooling_creature(&mut w, 4.0);
    let d = creature(&mut w);
    w.get_mut(d)
        .unwrap()
        .abilities
        .give(crate::game::abilities::held::AbilityType::Talent, 10);
    w.get_mut(d).unwrap().abilities.cooldowns_mut().set(10, "", 4.0);
    w.slice.set_client_pass([(c, Some(1.0)), (d, None)]);
    super::tick_cooldowns(&mut w, 1.0);
    assert_eq!(left(&w, c, 10, ""), 3.0);
    assert_eq!(left(&w, d, 10, ""), 4.0);
}

/// `CCCreatureStats::Cooldowns` 0x0071CA24-0x0071CA53 through `TickCooldowns` 0x0071CA70: a creature with no manager yet
/// gets an empty one, so the tick changes nothing and it still has no cooldowns.
#[test]
fn tick_cooldowns_0x0071ca70_leaves_a_creature_without_cooldowns_without_any() {
    let mut w = World::default();
    let c = creature(&mut w);
    tick_frame(&mut w, c, 1.0);
    assert!(w.get(c).unwrap().abilities.cooldowns().entries().is_empty());
    assert_eq!(left(&w, c, 10, ""), 0.0);
}

fn death_effects(w: &World, c: u32) -> usize {
    w.get(c)
        .unwrap()
        .effects
        .iter()
        .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
        .count()
}

/// bitm_base for the weapon condition: base item 1 a bow (Type 6), 2 a staff (5), 3 a one-handed sword (2,
/// EquippableSlots 3), 4 a two-handed sword (2, EquippableSlots 1), 5 a shield (3), 6 an item of Type 0, 7 one of Type 4.
const HANDS: crate::test_support::Tables = crate::test_support::Tables {
    ints: &[
        (crate::game::items::BITM_BASE, "Type", 1, 6),
        (crate::game::items::BITM_BASE, "Type", 2, 5),
        (crate::game::items::BITM_BASE, "Type", 3, 2),
        (crate::game::items::BITM_BASE, "Type", 4, 2),
        (crate::game::items::BITM_BASE, "Type", 5, 3),
        (crate::game::items::BITM_BASE, "Type", 6, 0),
        (crate::game::items::BITM_BASE, "Type", 7, 4),
        (crate::game::items::BITM_BASE, "EquippableSlots", 3, 3),
        (crate::game::items::BITM_BASE, "EquippableSlots", 4, 1),
        (crate::game::items::BITM_BASE, "EquippableSlots", 5, 2),
    ],
    ..crate::test_support::Tables::NONE
};

/// An item of base item `base`.
fn hand_item(w: &mut World, base: i32) -> u32 {
    let i = w.add(ObjectType::Item, "i", "i", w.module(), Vec3::ZERO);
    w.get_mut(i).unwrap().item = Some(crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item: base,
        stack: 1,
        ..Default::default()
    }));
    i
}

/// The weapon condition of a creature holding base items `main` and `off` (0 an empty hand) in its active set.
fn condition_of(main: i32, off: i32) -> i32 {
    let mut w = World::default();
    let c = creature(&mut w);
    for (slot, base) in [
        (crate::game::items::SLOT_MAIN, main),
        (crate::game::items::SLOT_OFFHAND, off),
    ] {
        if base != 0 {
            let i = hand_item(&mut w, base);
            w.get_mut(c).unwrap().equipped.insert(slot, i);
        }
    }
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&HANDS);
    f.weapon_style_of_hands(c).bit().unwrap_or(0xFF)
}

/// `GetWeaponStyleCondition` (0x0071A0C0): a main hand of Type 6 or 5 is 16 whatever the off hand holds
/// (0x0071A133-0x0071A13B).
#[test]
fn get_weapon_style_condition_0x0071a0c0_of_a_ranged_weapon_or_staff_is_16() {
    for main in [1, 2] {
        for off in [0, 3, 5, 7] {
            assert_eq!(condition_of(main, off), 16, "main {main}, off {off}");
        }
    }
}

/// `GetWeaponStyleCondition` (0x0071A0C0): a melee main hand alone is 4 two-handed (`IsTwoHanded` 0x00A664C0), else 1
/// (0x0071A142-0x0071A15C).
#[test]
fn get_weapon_style_condition_0x0071a0c0_of_a_melee_weapon_alone_is_4_two_handed_else_1() {
    assert_eq!(condition_of(4, 0), 4);
    assert_eq!(condition_of(3, 0), 1);
}

/// `GetWeaponStyleCondition` (0x0071A0C0): both types start at 0 (0x0071A0C8, 0x0071A0CA), so an off-hand item of Type 0
/// is no off hand.
#[test]
fn get_weapon_style_condition_0x0071a0c0_counts_an_off_hand_of_type_0_as_empty() {
    assert_eq!(condition_of(4, 6), 4);
    assert_eq!(condition_of(3, 6), 1);
}

/// `GetWeaponStyleCondition` (0x0071A0C0): a melee main hand with a shield is 2 (0x0071A163), with a melee off hand 8
/// (0x0071A173), two-handed or not.
#[test]
fn get_weapon_style_condition_0x0071a0c0_of_a_shield_is_2_and_of_dual_weapons_8() {
    assert_eq!(condition_of(3, 5), 2);
    assert_eq!(condition_of(4, 5), 2);
    assert_eq!(condition_of(3, 3), 8);
    assert_eq!(condition_of(4, 4), 8);
}

/// `GetWeaponStyleCondition` (0x0071A0C0): everything else is 0xFF (0x0071A186): an empty main hand, a main hand of
/// another Type, a melee main hand with an off hand of another Type.
#[test]
fn get_weapon_style_condition_0x0071a0c0_of_anything_else_is_0xff() {
    for (main, off) in [(0, 0), (0, 3), (0, 5), (5, 0), (7, 3), (6, 3), (3, 1), (3, 2), (3, 7)] {
        assert_eq!(condition_of(main, off), 0xFF, "main {main}, off {off}");
    }
}

/// `GetWeaponStyleCondition` (0x0071A0C0) reads the hands through `GetHandItems` (0x006A2B40): the active set's slots 0
/// and 1. A bow in the inactive set does not count.
#[test]
fn get_weapon_style_condition_0x0071a0c0_reads_the_active_sets_hands() {
    let mut w = World::default();
    let c = creature(&mut w);
    let sword = hand_item(&mut w, 3);
    let bow = hand_item(&mut w, 1);
    let o = w.get_mut(c).unwrap();
    o.equipped.insert(crate::game::items::SLOT_MAIN, sword);
    o.weapon_sets.insert((1, crate::game::items::SLOT_MAIN), bow);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&HANDS);
    assert_eq!(f.weapon_style_of_hands(c).bit().unwrap_or(0xFF), 1);
}

/// `GetWeaponStyleCondition` (0x0071A0C0): with no creature behind the stats (JZ at 0x0071A0D3) it is 0xFF, the
/// creature's hands unread: a placeable or no object.
#[test]
fn get_weapon_style_condition_0x0071a0c0_without_a_creature_is_0xff() {
    let mut w = World::default();
    let p = w.add(ObjectType::Placeable, "p", "p", w.module(), Vec3::ZERO);
    let bow = hand_item(&mut w, 1);
    w.get_mut(p)
        .unwrap()
        .equipped
        .insert(crate::game::items::SLOT_MAIN, bow);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&HANDS);
    assert_eq!(f.weapon_style_of_hands(p).bit().unwrap_or(0xFF), 0xFF);
    assert_eq!(
        f.weapon_style_of_hands(crate::scripting::value::OBJECT_INVALID)
            .bit()
            .unwrap_or(0xFF),
        0xFF
    );
}

// The passive abilities' properties: `CCCreatureStats::ApplyPassive` (0x0071B600).
mod passives_tests {
    use crate::math::Vec3;
    use crate::scripting::commands::names::ADD_ABILITY;
    use crate::scripting::{
        machine::{Machine, Op, Script},
        value::Value,
    };
    use crate::test_support::{creature, world};
    use std::sync::Arc;

    /// PASSIVE 30 of the shipped table (Prop1 11, Prop2 0, Prop3 45), given by an ability that has it as its Passive_ID.
    const PASSIVE: crate::test_support::Tables = crate::test_support::Tables {
        ints: &[
            (1, "Passive_ID", 90_300, 30),
            (1, "AbilityType", crate::test_support::ANY, 1),
            (117, "Prop1", 30, 11),
            (117, "Prop2", 30, 0),
            (117, "Prop3", 30, 45),
        ],
        floats: &[(117, "Modifier1", 30, 10.0), (117, "Modifier3", 30, 7.0)],
        ..crate::test_support::Tables::NONE
    };

    /// The Prop/Modifier loop leaves at the first Prop that is 0 (0x0071B7DA), so a passive with Prop1 set, Prop2 empty and Prop3 set
    /// gives its first property alone.
    #[test]
    fn apply_passive_0x0071b600_gives_nothing_past_an_empty_prop() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        // AddAbility (script command 253) on the creature.
        let ops = vec![
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(90_300)),
            Op::Const(Value::Object(c)),
            Op::Action {
                command: ADD_ABILITY,
                args: 3,
            },
            Op::Retn,
        ];
        let script = Arc::new(Script::assemble("test", ops));
        let mut machine = Machine::default();
        machine.caller = c;
        let mut f = crate::scripting::delivery::functions(&mut w);
        f.game.tables = Some(&PASSIVE);
        machine.run(&script, &mut f).unwrap();
        let modifier = |p| w.property(c, p, crate::world::properties::MODIFIER);
        assert_eq!(modifier(11), 10.0);
        assert_eq!(modifier(45), 0.0);
    }
}
