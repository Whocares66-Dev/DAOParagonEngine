use super::*;
use crate::math::Vec3;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::Value::Object as O;
use crate::world::World;
use crate::world::state::object::ObjectType;
use std::sync::Arc;

/// An element with ability 0 makes no entry but its index counts (0x0062C486), and a slot's template is kept
/// lowercased with its tag, the tag empty or not.
#[test]
fn a_quick_slot_of_ability_0_is_skipped_and_the_template_lowercased() {
    let mut world = World::default();
    let hero = world.hero();
    let slot = |ability, template: &str| SavedQuickslot {
        ability,
        number: None,
        bar: 1,
        template: template.into(),
        ..Default::default()
    };
    load_quickbars(&mut world, hero, &[slot(0, ""), slot(6, "GEN_IM_Pot")], 0, false, 0);
    let bar = &world.interface().quickbars[&hero];
    assert_eq!(bar.slots.len(), 1);
    assert_eq!(
        bar.slots[&(1, 1)].template,
        "gen_im_pot",
        "keyed by its index, the skipped one's counted"
    );
}

/// A slot saved without a number (DAOLib #248) is keyed by its index in its bar's list, as the load 0x0062C3D0 keys
/// it, the first of two equal keys kept; it is written back with the number it was keyed by, and a slot made after
/// has its number.
#[test]
fn a_quick_slot_without_a_number_takes_its_place_in_the_list() {
    let mut world = World::default();
    let hero = world.hero();
    let slot = |number, ability| SavedQuickslot {
        ability,
        number,
        bar: 2,
        ..Default::default()
    };
    let saved = [slot(None, 5), slot(Some(0), 6), slot(None, 7), slot(Some(9), 8)];
    load_quickbars(&mut world, hero, &saved, 2, false, 0);
    let bar = &world.interface().quickbars[&hero];
    let of = |n| bar.slots.get(&(2, n)).map(|s| s.ability);
    assert_eq!(of(0), Some(5), "the first of a key is kept");
    assert_eq!(of(2), Some(7), "its index in the list, numbered or not");
    assert_eq!(of(9), Some(8));
    assert_eq!(bar.slots.len(), 3);
    world
        .interface_mut()
        .quickbars
        .get_mut(&hero)
        .unwrap()
        .slots
        .insert((2, 4), QuickSlot::ability(10));
    let written: Vec<_> = save_quickbars(&world, hero)
        .into_iter()
        .map(|q| (q.ability, q.number))
        .collect();
    assert_eq!(written, [(5, Some(0)), (7, Some(2)), (10, Some(4)), (8, Some(9))]);
}

/// `LoadQuickbars` 0x0062C3D0 (0x0062C420..0x0062C588): each of the five lists fills its own bar, and each list's
/// index counts its own elements only, whatever the order the bars' slots come in.
#[test]
fn load_quickbars_0x0062c3d0_fills_each_bar_from_its_own_list() {
    let mut world = World::default();
    let hero = world.hero();
    let slot = |bar, ability| SavedQuickslot {
        ability,
        bar,
        ..Default::default()
    };
    let saved = [slot(0, 1), slot(4, 2), slot(0, 3), slot(2, 4), slot(4, 5)];
    load_quickbars(&mut world, hero, &saved, 0, false, 0);
    let slots = &world.interface().quickbars[&hero].slots;
    let mut got: Vec<_> = slots.iter().map(|(k, s)| (*k, s.ability)).collect();
    got.sort_unstable();
    assert_eq!(got, [((0, 0), 1), ((0, 1), 3), ((2, 0), 4), ((4, 0), 2), ((4, 1), 5)]);
}

/// `LoadQuickbars` 0x0062C3D0 (0x0062C507..0x0062C543): a saved number keys the slot whatever its place in the
/// list.
#[test]
fn load_quickbars_0x0062c3d0_a_saved_number_keys_the_slot() {
    let mut world = World::default();
    let hero = world.hero();
    let slot = |number, ability| SavedQuickslot {
        ability,
        number: Some(number),
        bar: 0,
        ..Default::default()
    };
    load_quickbars(&mut world, hero, &[slot(30, 1), slot(7, 2)], 0, false, 0);
    let slots = &world.interface().quickbars[&hero].slots;
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[&(0, 30)].ability, 1);
    assert_eq!(slots[&(0, 7)].ability, 2);
    assert!(!slots.contains_key(&(0, 0)) && !slots.contains_key(&(0, 1)));
}

/// `LoadQuickbars` 0x0062C3D0: a slot is a new record (`QuickslotEntry` 0x00629FD0: reason -1, marked changed) with
/// the ability, the tag as saved (0x0062C4DA, its case kept) and the template lower-cased (0x0062C502); and the
/// load leaves the bar to be rebuilt (+0x2C, 0x0062C554).
#[test]
fn load_quickbars_0x0062c3d0_makes_a_new_record_and_marks_the_bar_dirty() {
    let mut world = World::default();
    let hero = world.hero();
    let saved = SavedQuickslot {
        ability: 9,
        item_tag: "My_Potion".into(),
        template: "GEN_IM_Potion".into(),
        number: Some(3),
        bar: 0,
    };
    load_quickbars(&mut world, hero, &[saved], 0, false, 0);
    let bar = &world.interface().quickbars[&hero];
    let s = &bar.slots[&(0, 3)];
    assert_eq!(
        (s.ability, s.tag.as_str(), s.template.as_str()),
        (9, "My_Potion", "gen_im_potion")
    );
    assert_eq!((s.reason, s.changed), (-1, true));
    assert_eq!(s.item(&world, hero), OBJECT_INVALID, "no such item in the backpack");
    assert!(bar.dirty);
}

/// `LoadQuickbars` 0x0062C3D0 sets the bar shown, the lock and the auto level-up: the current bar is taken where
/// below 5 (0x0062C5B9, `JGE`, a signed test, so a negative one is taken too; 5 and above leave the bar shown as it
/// was, 0 for a new creature); the lock is set from its byte (0x0062C602) and the auto level-up kept as read,
/// signed (0x0062C64E), 0, 1 and 2 alike.
#[test]
fn load_quickbars_0x0062c3d0_sets_the_current_bar_the_lock_and_the_auto_level_up() {
    let mut world = World::default();
    let hero = world.hero();
    let current = |world: &mut World, n| {
        load_quickbars(world, hero, &[], n, false, 0);
        world.interface().quickbars[&hero].current
    };
    assert_eq!(current(&mut world, QUICKBARS - 1), QUICKBARS - 1);
    assert_eq!(current(&mut world, QUICKBARS), 0);
    assert_eq!(current(&mut world, 7), 0);
    assert_eq!(current(&mut world, -1), -1);
    for (locked, auto) in [(true, 2), (false, 1), (true, 0)] {
        load_quickbars(&mut world, hero, &[], 0, locked, auto);
        assert_eq!(world.interface().quickbars[&hero].locked, locked);
        assert_eq!(world.interface().auto_level_up[&hero], auto);
    }
}

/// `CCCreatureStats::SaveToStruct` writes the quickbars only for a creature with party data (+0x1B4 tested at
/// 0x0071BCC7 before SaveQuickbars 0x0062B1E0): a creature that has none writes no slot.
#[test]
fn a_creature_without_party_data_writes_no_quickbar() {
    let mut world = World::default();
    let module = world.module();
    let c = world.add(
        crate::world::state::object::ObjectType::Creature,
        "c",
        "c",
        module,
        crate::math::Vec3::ZERO,
    );
    assert!(!world.interface().quickbars.contains_key(&c));
    assert!(save_quickbars(&world, c).is_empty());
    assert_eq!(save_quickbars_state(&world, c), None);
}

/// `SaveQuickbars` 0x0062B1E0: the struct gets the bar shown (0x3FBD, +0x1B0; 0x0062B407), the lock (0x3FBE,
/// 0x0062B434) and the auto level-up (0x3FC9, +0x30; 0x0062B461), as the creature holds them, whatever its slots.
#[test]
fn save_quickbars_0x0062b1e0_writes_the_current_bar_the_lock_and_the_auto_level_up() {
    let mut world = World::default();
    let hero = world.hero();
    for (current, locked, auto_level_up) in [(3, true, 2), (0, false, 1), (4, true, 0)] {
        load_quickbars(&mut world, hero, &[], current, locked, auto_level_up);
        assert_eq!(
            save_quickbars_state(&world, hero),
            Some(SavedQuickbarState {
                current,
                locked,
                auto_level_up
            })
        );
    }
    // A bar switched after the load is the one written.
    world.interface_mut().quickbars.get_mut(&hero).unwrap().current = 1;
    assert_eq!(save_quickbars_state(&world, hero).map(|s| s.current), Some(1));
    // Party data with no auto level-up set writes 0.
    world.interface_mut().auto_level_up.remove(&hero);
    assert_eq!(save_quickbars_state(&world, hero).map(|s| s.auto_level_up), Some(0));
}

/// `SaveQuickbars` 0x0062B1E0 (0x0062B220..0x0062B3ED): each bar's slots go to its own list, bar 0 to 4, each list
/// in ascending slot order (the map's walk); an empty bar writes nothing and leaves the others as they are
/// (0x0062B266).
#[test]
fn save_quickbars_0x0062b1e0_writes_each_bar_in_slot_order() {
    let mut world = World::default();
    let hero = world.hero();
    let mut bar = Quickbar::default();
    for (key, ability) in [((3, 7), 1), ((0, 12), 2), ((3, 1), 3), ((0, 2), 4), ((4, 0), 5)] {
        bar.slots.insert(key, QuickSlot::ability(ability));
    }
    world.interface_mut().quickbars.insert(hero, bar);
    let written: Vec<_> = save_quickbars(&world, hero)
        .into_iter()
        .map(|q| (q.bar, q.number, q.ability))
        .collect();
    assert_eq!(
        written,
        [
            (0, Some(2), 4),
            (0, Some(12), 2),
            (3, Some(1), 3),
            (3, Some(7), 1),
            (4, Some(0), 5)
        ]
    );
    assert!(
        !written.iter().any(|(b, ..)| *b == 1 || *b == 2),
        "bars 1 and 2 hold nothing"
    );
}

/// `SaveQuickbars` 0x0062B1E0 (0x0062B2C4..0x0062B31E): a slot writes its ability, the tag it keeps (0x3FB8) and
/// the template it keeps (0x3FBF, record+0x20), the copies standing where the item is gone.
#[test]
fn save_quickbars_0x0062b1e0_writes_the_ability_tag_and_template() {
    let mut world = World::default();
    let hero = world.hero();
    let mut slot = QuickSlot::ability(9);
    slot.tag = "Potion".into();
    slot.template = "gen_im_potion".into();
    let mut bar = Quickbar::default();
    bar.slots.insert((1, 5), slot);
    bar.slots.insert((1, 6), QuickSlot::ability(10));
    world.interface_mut().quickbars.insert(hero, bar);
    let written = save_quickbars(&world, hero);
    assert_eq!(
        written,
        [
            SavedQuickslot {
                ability: 9,
                item_tag: "Potion".into(),
                template: "gen_im_potion".into(),
                number: Some(5),
                bar: 1,
            },
            SavedQuickslot {
                ability: 10,
                item_tag: String::new(),
                template: String::new(),
                number: Some(6),
                bar: 1,
            },
        ]
    );
}

/// `SaveQuickbars` 0x0062B1E0 (0x0062B36C): the number written is the slot's key, for every slot, and loads back to
/// the same slot (`LoadQuickbars` 0x0062C3D0).
#[test]
fn save_quickbars_0x0062b1e0_writes_every_slots_number_and_it_loads_back() {
    let mut world = World::default();
    let hero = world.hero();
    let mut bar = Quickbar::default();
    bar.slots.insert((0, 49), QuickSlot::ability(1));
    bar.slots.insert((2, 0), QuickSlot::ability(2));
    world.interface_mut().quickbars.insert(hero, bar);
    let written = save_quickbars(&world, hero);
    assert!(written.iter().all(|q| q.number.is_some()));
    load_quickbars(&mut world, hero, &written, 0, false, 0);
    let slots = &world.interface().quickbars[&hero].slots;
    assert_eq!(slots.len(), 2);
    assert_eq!(slots[&(0, 49)].ability, 1);
    assert_eq!(slots[&(2, 0)].ability, 2);
}

/// GetQuickslot(`o`, `slot`) run as a script: the stack it leaves.
fn get_quickslot(world: &mut World, o: u32, slot: i32) -> Vec<crate::scripting::value::Value> {
    let ops = vec![
        Op::Const(crate::scripting::value::Value::Int(slot)),
        Op::Const(O(o)),
        Op::Action {
            command: crate::scripting::commands::names::GET_QUICKSLOT,
            args: 2,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = crate::scripting::machine::Machine::default();
    machine
        .run(&script, &mut crate::scripting::delivery::functions(world))
        .unwrap();
    machine.stack().to_vec()
}

/// SetQuickslotBar(`o`, `bar`) run as a script.
fn set_quickslot_bar(world: &mut World, o: u32, bar: i32) {
    let ops = vec![
        Op::Const(crate::scripting::value::Value::Int(bar)),
        Op::Const(O(o)),
        Op::Action {
            command: crate::scripting::commands::names::SET_QUICKSLOT_BAR,
            args: 2,
        },
        Op::Retn,
    ];
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = crate::scripting::machine::Machine::default();
    machine
        .run(&script, &mut crate::scripting::delivery::functions(world))
        .unwrap();
}

/// The hero's bar: its current bar and whether it is to be rebuilt.
fn bar_state(world: &World, hero: u32) -> (i32, bool) {
    let b = &world.interface().quickbars[&hero];
    (b.current, b.dirty)
}

/// A world whose hero has a clean bar, `current` the current one.
fn hero_with_clean_bar(current: i32) -> (World, u32) {
    let (mut world, hero) = hero_with_bar(current);
    world.interface_mut().quickbars.get_mut(&hero).unwrap().dirty = false;
    (world, hero)
}

/// `SetQuickslotBar` 0x00719AE0 (0x00719AFB, 0x00719B07): a bar from 0 to 4 other than the current becomes the
/// current, and the bar is to be rebuilt. 0x00719AF4: the bar that is current already changes nothing, so a clean
/// bar stays clean. 0x00719AF9 (`JGE` 5): a bar of QUICKBARS or more is refused, the current bar and the flag kept;
/// the compare is signed, so a negative bar is taken and the bar marked dirty.
#[test]
fn set_quickslot_bar_0x00719ae0_takes_a_bar_below_5_and_refuses_the_rest() {
    // (case, the current bar, the bar asked for, the bar after and whether it is to be rebuilt)
    for (case, current, bar, expected) in [
        ("a new bar", 0, 2, (2, true)),
        ("the last bar", 2, QUICKBARS - 1, (QUICKBARS - 1, true)),
        ("bar 0", 4, 0, (0, true)),
        ("the current bar", 3, 3, (3, false)),
        ("QUICKBARS", 1, QUICKBARS, (1, false)),
        ("QUICKBARS + 1", 1, QUICKBARS + 1, (1, false)),
        ("100", 1, 100, (1, false)),
        ("a negative bar", 0, -1, (-1, true)),
    ] {
        let (mut world, hero) = hero_with_clean_bar(current);
        set_quickslot_bar(&mut world, hero, bar);
        assert_eq!(bar_state(&world, hero), expected, "{case}");
    }
}

/// 0x00719AE8: a creature without party data is ignored, and none is made for it.
#[test]
fn set_quickslot_bar_0x00719ae0_ignores_a_creature_without_party_data() {
    let mut world = World::default();
    let module = world.module();
    let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    set_quickslot_bar(&mut world, c, 2);
    assert!(!world.interface().quickbars.contains_key(&c));
}

/// The current bar is the one GetQuickslot (0x0071C62A) reads: after a switch the same slot answers the new bar's.
#[test]
fn set_quickslot_bar_0x00719ae0_decides_the_bar_get_quickslot_reads() {
    let (mut world, hero) = hero_with_clean_bar(0);
    let bar = world.interface_mut().quickbars.get_mut(&hero).unwrap();
    bar.slots.insert((0, 4), QuickSlot::ability(10));
    bar.slots.insert((2, 4), QuickSlot::ability(12));
    assert_eq!(
        get_quickslot(&mut world, hero, 4),
        [crate::scripting::value::Value::Int(10)]
    );
    set_quickslot_bar(&mut world, hero, 2);
    assert_eq!(
        get_quickslot(&mut world, hero, 4),
        [crate::scripting::value::Value::Int(12)]
    );
    set_quickslot_bar(&mut world, hero, QUICKBARS);
    assert_eq!(
        get_quickslot(&mut world, hero, 4),
        [crate::scripting::value::Value::Int(12)],
        "a refused bar keeps bar 2"
    );
}

/// A world whose hero has party data, its current bar `current`.
fn hero_with_bar(current: i32) -> (World, u32) {
    let mut world = World::default();
    let hero = world.hero();
    ensure_party_data(&mut world, hero);
    world.interface_mut().quickbars.get_mut(&hero).unwrap().current = current;
    (world, hero)
}

/// 0x0066B81D then 0x0066B83C: the object is popped first, the slot second (the object pushed last); one integer is
/// pushed back (0x0066B87A). 0x0071C62A..0x0071C64A: the ability of the slot's record in the current bar (+0x1B0's
/// map), an item slot's too.
#[test]
fn get_quickslot_0x0066b800_pops_the_object_then_the_slot_and_answers_the_slots_ability() {
    let (mut world, hero) = hero_with_bar(2);
    let bar = world.interface_mut().quickbars.get_mut(&hero).unwrap();
    bar.slots.insert((2, 3), QuickSlot::ability(40));
    bar.slots.insert((2, 7), QuickSlot::ability(70));
    let mut item_slot = QuickSlot::ability(500);
    item_slot.tag = "gen_im_potion".into();
    item_slot.template = "gen_im_potion".into();
    bar.slots.insert((2, 6), item_slot);
    for (slot, ability) in [(3, 40), (7, 70), (6, 500)] {
        assert_eq!(
            get_quickslot(&mut world, hero, slot),
            [crate::scripting::value::Value::Int(ability)],
            "slot {slot}"
        );
    }
}

/// 0x0071C62A: only the current bar is read; another bar's slot of the same number is not, and making that bar
/// current gives its ability.
#[test]
fn get_quickslot_0x0066b800_reads_the_current_bar_only() {
    let (mut world, hero) = hero_with_bar(0);
    let bar = world.interface_mut().quickbars.get_mut(&hero).unwrap();
    bar.slots.insert((0, 4), QuickSlot::ability(10));
    bar.slots.insert((1, 4), QuickSlot::ability(11));
    bar.slots.insert((3, 9), QuickSlot::ability(39));
    assert_eq!(
        get_quickslot(&mut world, hero, 4),
        [crate::scripting::value::Value::Int(10)]
    );
    assert_eq!(
        get_quickslot(&mut world, hero, 9),
        [crate::scripting::value::Value::Int(0)],
        "bar 3's slot"
    );
    world.interface_mut().quickbars.get_mut(&hero).unwrap().current = 1;
    assert_eq!(
        get_quickslot(&mut world, hero, 4),
        [crate::scripting::value::Value::Int(11)]
    );
    world.interface_mut().quickbars.get_mut(&hero).unwrap().current = 3;
    assert_eq!(
        get_quickslot(&mut world, hero, 9),
        [crate::scripting::value::Value::Int(39)]
    );
    assert_eq!(
        get_quickslot(&mut world, hero, 4),
        [crate::scripting::value::Value::Int(0)]
    );
}

/// 0x0071C648..0x0071C64F: a slot with no record in the current bar answers 0.
#[test]
fn get_quickslot_0x0066b800_an_empty_slot_is_0() {
    let (mut world, hero) = hero_with_bar(0);
    world
        .interface_mut()
        .quickbars
        .get_mut(&hero)
        .unwrap()
        .slots
        .insert((0, 1), QuickSlot::ability(8));
    assert_eq!(
        get_quickslot(&mut world, hero, 2),
        [crate::scripting::value::Value::Int(0)]
    );
    assert_eq!(
        get_quickslot(&mut world, hero, 49),
        [crate::scripting::value::Value::Int(0)]
    );
}

/// 0x0071C628: a creature with no party data (stats +0x1B4 null) answers 0, whatever another creature's bar holds.
#[test]
fn get_quickslot_0x0066b800_a_creature_without_party_data_is_0() {
    let (mut world, hero) = hero_with_bar(0);
    world
        .interface_mut()
        .quickbars
        .get_mut(&hero)
        .unwrap()
        .slots
        .insert((0, 2), QuickSlot::ability(8));
    let module = world.module();
    let c = world.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    assert!(!has_party_data(&world, c));
    assert_eq!(
        get_quickslot(&mut world, c, 2),
        [crate::scripting::value::Value::Int(0)]
    );
    assert!(
        !world.interface().quickbars.contains_key(&c),
        "the getter makes no party data"
    );
}

/// 0x0066B858: an object that is no creature (`GetCreatureById` 0x005D58C0 null), or no object, still has 0 pushed.
#[test]
fn get_quickslot_0x0066b800_no_creature_pushes_0() {
    let (mut world, _) = hero_with_bar(0);
    let module = world.module();
    let chest = world.add(ObjectType::Placeable, "p", "p", module, Vec3::ZERO);
    // A bar under a placeable's id is never read: only a creature's party data is.
    world
        .interface_mut()
        .quickbars
        .entry(chest)
        .or_default()
        .slots
        .insert((0, 2), QuickSlot::ability(8));
    assert_eq!(
        get_quickslot(&mut world, chest, 2),
        [crate::scripting::value::Value::Int(0)]
    );
    assert_eq!(
        get_quickslot(&mut world, OBJECT_INVALID, 2),
        [crate::scripting::value::Value::Int(0)]
    );
}
