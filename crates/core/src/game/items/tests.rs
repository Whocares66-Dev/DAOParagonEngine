//! Tests of items: their script functions, equipping, the inventory, the weapon style and ammunition.

use crate::math::Vec3;
use crate::scripting::commands::names::{CREATE_ITEM_ON_OBJECT, STORE_FOLLOWER_INVENTORY, STORE_PARTY_INVENTORY};
use std::collections::HashMap;
use std::sync::Arc;

use super::*;
use crate::scripting::commands::NO_PERM_DEATH_CLEAR;
use crate::scripting::machine::Machine;
use crate::scripting::machine::{Op, Script};
use crate::scripting::value::Value;
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The tables and templates a few items need: bitm_base, itemstatdefines, itemstats,
/// materialtypes and materialrules as the game's rows have them (cut down), robes, light
/// boots of material type 60 (leather, Material 2 here), a longsword, a greatsword, a kite
/// shield and arrows; the template "mage" equips the robe (4) and boots (6) and carries a
/// sword in its backpack.
#[derive(Default)]
pub(super) struct Tables {
    pub(super) ints: HashMap<(i32, String, i32), i32>,
    pub(super) floats: HashMap<(i32, String, i32), f32>,
    pub(super) strings: HashMap<(i32, String, i32), String>,
    pub(super) items: HashMap<String, ItemTemplate>,
    creatures: HashMap<String, TemplateItems>,
    placeables: HashMap<String, Vec<TemplateItem>>,
}

impl Tables {
    pub(super) fn new() -> Self {
        let mut t = Tables::default();
        let mut int = |table, column: &str, row, v| _ = t.ints.insert((table, column.to_ascii_lowercase(), row), v);
        // bitm_base: EquippableSlots, Type, StackSize, Ammo.
        for (base, slots, kind, stack, ammo) in [
            (38, 16, 4, 1, 0),  // clothing
            (1, 64, 4, 1, 0),   // light boots
            (2, 3, 2, 1, 0),    // longsword
            (5, 1, 2, 1, 0),    // greatsword
            (6, 2, 3, 1, 0),    // kite shield
            (19, 1, 6, 1, 27),  // shortbow
            (27, 4, 7, 99, 0),  // arrows
            (20, 1, 6, 1, 28),  // crossbow
            (28, 4, 7, 99, 0),  // bolts
            (21, 1, 5, 1, 101), // staff
            (101, 4, 7, 1, 0),  // the staff's bolt
        ] {
            int(BITM_BASE, "EquippableSlots", base, slots);
            int(BITM_BASE, "Type", base, kind);
            int(BITM_BASE, "StackSize", base, stack);
            int(BITM_BASE, "Ammo", base, ammo);
        }
        // bitm_base: WeaponWield (a longsword 2, a greatsword 3), BaseDamage.
        // A bow's projectile is its ammunition's (the core table's bows have none of their own).
        int(BITM_BASE, "Projectile", 27, 1);
        int(BITM_BASE, "Projectile", 28, 2);
        int(BITM_BASE, "Projectile", 101, 6);
        // A bow's own Projectile is never read (the engine's is the ammunition's).
        int(BITM_BASE, "Projectile", 19, 9);
        int(BITM_BASE, "WeaponWield", 2, 2);
        int(BITM_BASE, "WeaponWield", 5, 3);
        int(BITM_BASE, "BaseDamage", 2, 7);
        int(MATERIAL_TYPES, "Material", 60, 2);
        // apr_base's CombatModelTree: appearance 0 a humanoid's (as 1 to 3 have it), 4 a
        // dragon's.
        t.strings.insert(
            (TABLE_APPEARANCE, "combatmodeltree".into(), 0),
            "combat_humanoid.anb".into(),
        );
        t.strings.insert(
            (TABLE_APPEARANCE, "combatmodeltree".into(), 4),
            "c_dragona_cbt.anb".into(),
        );
        int(MATERIAL_TYPES, "Material", 82, 0);
        // TS_Material: progression 45 (all leather, cut down) is material type 82 at column 1,
        // 60 at columns 2, 3 and 8.
        int(TS_MATERIAL, "Material1", 45, 82);
        int(TS_MATERIAL, "Material2", 45, 60);
        int(TS_MATERIAL, "Material3", 45, 60);
        // bitm_base's ShowMaterial: boots show theirs; areadata 54's TargetLevel 7.
        int(BITM_BASE, "ShowMaterial", 1, 1);
        int(TABLE_AREA_DATA, "TargetLevel", 54, 7);
        int(TS_MATERIAL, "Material8", 45, 60);
        for (id, label, property) in [(1, "Armor", 11), (2, "Damage", 0), (3, "Defense", 10)] {
            int(ITEM_STAT_DEFINES, "CreatureProp", id, property);
            t.strings.insert((ITEM_STAT_DEFINES, "label".into(), id), label.into());
        }
        let mut float = |table, column: &str, row, v| _ = t.floats.insert((table, column.to_ascii_lowercase(), row), v);
        float(BITM_BASE, "CombatRating", 2, 2.0);
        float(ITEM_STATS, "Armor", 1, 0.75);
        float(ITEM_STATS, "Damage", 2, 7.0);
        float(ITEM_STATS, "Defense", 6, 5.0);
        float(MATERIAL_RULES, "Armor", 2, 1.2);
        float(MATERIAL_RULES, "Damage", 2, 1.1);
        float(MATERIAL_RULES, "Defense", 2, 0.0);
        float(BITM_BASE, "CombatRating", 2, 2.0);
        // A shortbow's Range, and a melee weapon's (a greatsword, which does not make it ranged).
        float(BITM_BASE, "Range", 19, 45.0);
        float(BITM_BASE, "Range", 5, 90.0);
        // itemprps: 1002 Increase Willpower (passive, modify property 3, 1 per power), 4001 +Fire damage (on hit).
        for (row, ip, effect, int0, float0) in [(1002, 1, 1012, 3, 1.0), (4001, 2, 1013, 2, 1.0)] {
            int(107, "IPType", row, ip);
            int(107, "Effect", row, effect);
            int(107, "Int0", row, int0);
            float(107, "Float0", row, float0);
        }
        for row in [1002, 4001] {
            t.strings.insert((107, "scalingvector".into(), row), "Float0".into());
        }
        let item = |base, material, tag: &str| ItemTemplate {
            base_item: base,
            material,
            stack: 1,
            tag: tag.into(),
            ability: -1,
            ..Default::default()
        };
        for (resref, base, material) in [
            ("robe", 38, 82),
            ("boots", 1, 60),
            ("sword", 2, 60),
            ("greatsword", 5, 60),
            ("shield", 6, 60),
            ("arrows", 27, 0),
        ] {
            t.items.insert(resref.into(), item(base, material, resref));
        }
        // A robe with +2 Willpower and a fire brand; a duplicate property is dropped and one with power 0 kept (the template load, `CCItem::ReadFields` 0x007572D0, drops only -1s and an id the item has).
        t.items.insert(
            "wise_robe".into(),
            ItemTemplate {
                properties: vec![(1002, 2), (4001, 1), (1002, 5), (1003, 0)],
                ..item(38, 82, "wise_robe")
            },
        );
        // Boots that scale (MaterialProgress 45), and a shortbow.
        let mut scaling = item(1, 60, "scaling_boots");
        scaling.material_progress = 45;
        t.items.insert("scaling_boots".into(), scaling);
        t.items.insert("bow".into(), item(19, 0, "bow"));
        let entry = |resref: &str, slot| TemplateItem {
            resref: resref.into(),
            stack: Some(1),
            slot,
            set: -1,
            droppable: Some(false),
            stealable: Some(false),
            infinite: None,
        };
        t.creatures.insert(
            "mage".into(),
            TemplateItems {
                equipped: vec![entry("robe", 4), entry("boots", 6)],
                backpack: vec![entry("sword", 255)],
            },
        );
        t.placeables.insert(
            "chest".into(),
            vec![
                TemplateItem {
                    stack: Some(3),
                    droppable: Some(true),
                    ..entry("sword", 255)
                },
                entry("robe", 255),
                entry("nothing", 255),
            ],
        );
        t
    }
}

impl Data for Tables {
    /// Every placeable's state offers a primary action (a body bag's use).
    fn placeable_state(&self, _: i32, _: i32) -> Option<[i32; 7]> {
        Some([3, 0, 0, 0, 0, 0, 0])
    }
    fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
        self.ints.get(&(table, column.to_ascii_lowercase(), row)).copied()
    }
    fn m2da_float(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<f32> {
        self.floats.get(&(table, column.to_ascii_lowercase(), row)).copied()
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<String> {
        self.strings.get(&(table, column.to_ascii_lowercase(), row)).cloned()
    }
    /// A variation worksheet exists where one of its cells was given; the equipment layout is read as absent.
    fn m2da_rows(&self, table: i32, _file: &str) -> Option<i32> {
        let count = self
            .ints
            .keys()
            .filter(|k| k.0 == table && k.1 == "defaultammovariation")
            .count();
        (count > 0).then_some(count as i32)
    }
    /// globals.gda: row 18 (`ITEM_PROPERTY_IGNORE_ITEM_REQUIREMENTS`) of the `Value` column (hash 0x3FC13DE1) holds 10000,
    /// which `CCItem::IgnoresRequirements` (0x00755E50) reads; no other cell.
    fn m2da_float_hashed(&self, table: i32, column_hash: i32, row: i32) -> Option<f32> {
        use crate::game::items::can_use::{GLOBAL_VALUE_COLUMN, IGNORE_REQUIREMENTS_ROW};
        ((table, column_hash, row) == (crate::TABLE_GLOBAL, GLOBAL_VALUE_COLUMN, IGNORE_REQUIREMENTS_ROW))
            .then_some(10_000.0)
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        self.items.get(resref).cloned()
    }
    fn creature_items(&self, resref: &str) -> Option<TemplateItems> {
        self.creatures.get(resref).cloned()
    }
    fn object_template(&self, resref: &str) -> Option<crate::world::game::ObjectTemplate> {
        (resref == "mage.utc").then(|| crate::world::game::ObjectTemplate {
            tag: "a_mage".into(),
            script: String::new(),
            locals: Default::default(),
            state: Vec::new(),
            abilities: Vec::new(),
            perception_range: None,
            appearance: 12,
            dialog: String::new(),
            sound_set: String::new(),
            head_morph: String::new(),
        })
    }
    fn placeable_items(&self, resref: &str) -> Vec<TemplateItem> {
        self.placeables.get(resref).cloned().unwrap_or_default()
    }
}

/// Calls a script function with arguments, with the tables, and answers what it left.
pub(super) fn call(world: &mut World, data: &Tables, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
    call_over(world, data, caller, command, None, args)
}

/// As [`call`], with `below` pushed first, under the arguments and not one of them: what the function leaves of the
/// stack it did not take.
fn call_over(
    world: &mut World,
    data: &Tables,
    caller: u32,
    command: u16,
    below: Option<Value>,
    args: &[Value],
) -> Vec<Value> {
    let mut ops: Vec<Op> = below.into_iter().map(Op::Const).collect();
    ops.extend(args.iter().rev().cloned().map(Op::Const));
    ops.push(Op::Action {
        command,
        args: args.len() as u8,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let mut f = crate::scripting::delivery::functions(world);
    f.game.tables = Some(data);
    machine.run(&script, &mut f).unwrap();
    machine.stack().to_vec()
}

use Value::{Int as I, Object as O};

/// A resource cell: what the exe's `StackPopResource` (0x00A2F5F0) takes where a command wants a resource.
pub(super) fn r(text: &str) -> Value {
    Value::Resource(Arc::from(text))
}

pub(super) fn s(text: &str) -> Value {
    Value::String(Arc::from(text))
}

pub(super) fn armour(w: &World, c: u32) -> f32 {
    crate::game::combat::property(w.get(c).unwrap(), 11, crate::world::properties::TOTAL)
}

fn creature(w: &mut World) -> u32 {
    let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
    w.add(ObjectType::Creature, "c", "c", area, Vec3::ZERO)
}

/// A world with the item tables, the hero and a chest (a placeable).
fn store_party_fixture() -> (World, Tables, u32, u32) {
    let data = Tables::new();
    let mut w = World::default();
    let hero = w.hero();
    let chest = w.add(ObjectType::Placeable, "chest", "chest", w.module(), Vec3::ZERO);
    (w, data, hero, chest)
}

/// One item of the template `what` made on `to` (CreateItemOnObject), its id.
fn give(w: &mut World, data: &Tables, to: u32, what: &str) -> u32 {
    let caller = w.hero();
    let v = call(
        w,
        data,
        caller,
        CREATE_ITEM_ON_OBJECT,
        &[r(what), O(to), I(1), s(""), I(0), I(1)],
    );
    let [O(i)] = v[..] else { panic!() };
    i
}

/// A creature made from its template (CreateObject, the remote's spawn) has its appearance, and the
/// same items a placed one is given: equipped in their slots, the backpack's carried, with the
/// entry's stack and flags.
#[test]
fn a_created_creature_has_its_templates_appearance_and_items() {
    let mut data = Tables::new();
    data.creatures.get_mut("mage").unwrap().backpack[0].stack = Some(4);
    data.creatures.get_mut("mage").unwrap().backpack[0].droppable = Some(true);
    let mut w = World::default();
    let area = w.add(ObjectType::Area, "area", "area", w.module(), Vec3::ZERO);
    let hero = w.add(ObjectType::Creature, "hero", "hero", area, Vec3::new(500.0, 500.0, 0.0));
    crate::game::party::selection::select(&mut crate::scripting::delivery::functions(&mut w), hero, false);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&data);
    let l = crate::game::commands::Location {
        area,
        position: Vec3::ZERO,
        facing: 0.0,
        orientation: None,
    };
    let c = f.create_object(32, "mage.utc", l, "", true, NO_PERM_DEATH_CLEAR);
    let o = w.get(c).unwrap();
    assert_eq!(o.appearance, 12);
    assert_eq!(o.equipped.keys().copied().collect::<Vec<_>>(), [4, 6]);
    assert_eq!(w.get(o.equipped[&4]).unwrap().resref, "robe");
    assert_eq!(o.inventory.len(), 1);
    let i = w.get(o.inventory[0]).unwrap().item.as_ref().unwrap();
    assert_eq!((i.stack, i.droppable), (4, true));
}

// `CCItem::ReadEntryFields` (0x00753710): a list entry's StackSize, Droppable, Stealable and Infinite read over the item
// just made from its `.uti`, each with the item's own value as the default.

// `Stub::GetDword_0xE8` (0x0069A0D0): the item holder's slot 2 (the holder at +0x70), its +0xE8, the item's +0x158: the
// object's own effect record, the one the apply adds to and GetItemVisualEffectsIDs (0x00673BE0) lists.

// `Stub::NoOp` (0x005BDCF0): the item's virtual slot +0x64, a bare `RET`, called last by the item's setters, its stack's
// use and its entry reader. It changes nothing: what the caller set is all there is.

// `CCCreature::LoadEquipItemList` (0x006BCC30): a template's Equip_ItemList equipped, each entry the slot refuses put in the
// backpack, then with bReplaceInventory its ItemList loaded into the backpack.

/// The object's valid innate effects of type 2, the interactive marker (`AddInteractiveEffect` 0x0069B900 adds one,
/// `RemoveInnateType2Effects` 0x0069B830 ends them).
fn interactive_markers(w: &World, o: u32) -> usize {
    let innate = crate::game::effects::DURATION_INNATE;
    let marker = crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER;
    let listed = &w.get(o).unwrap().effects;
    listed
        .iter()
        .filter(|e| e.kind == marker && e.duration_type == innate && !e.invalid)
        .count()
}

/// A stale interactive marker: an innate effect of type 2 listed with no visual made.
fn stale_marker() -> crate::game::effects::EffectData {
    crate::game::effects::EffectData {
        id: 9001,
        kind: crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER,
        duration_type: crate::game::effects::DURATION_INNATE,
        ..Default::default()
    }
}

/// Whether the chest's slot 0x94 answers that it shows the marker (`CCPlaceable::ShouldShowInteractiveEffect` 0x0074E940).
fn chest_shows(w: &World, data: &Tables, chest: u32) -> bool {
    crate::world::objects::placeables::placeable_should_show_interactive_effect(w, Some(data), chest)
}

/// The store's last call is `CCObject::SetObjectInteractive(1)` (0x0069BA70, CALL at 0x00638E85), the whole function: after
/// the byte the chest's slot 0x94 is asked, and the marker is added where it answers yes (`AddInteractiveEffect` 0x0069B900)
/// and its innate type 2 effects ended where it answers no (`RemoveInnateType2Effects` 0x0069B830). So after the store
/// the chest carries the marker exactly where its slot says so, whether it carried one before or not.
#[test]
fn store_party_inventory_0x00638d10_leaves_the_chests_marker_as_its_slot_0x94_answers() {
    for stale in [false, true] {
        let (mut w, data, hero, chest) = store_party_fixture();
        give(&mut w, &data, hero, "sword");
        if stale {
            w.get_mut(chest).unwrap().effects = vec![stale_marker()].into();
        }
        call(&mut w, &data, hero, STORE_PARTY_INVENTORY, &[O(chest)]);
        let shows = chest_shows(&w, &data, chest);
        assert_eq!(
            interactive_markers(&w, chest),
            usize::from(shows),
            "a marker before: {stale}"
        );
    }
}

/// StoreFollowerInventory ends the same way (`SetObjectInteractive(1)` 0x0069BA70 on the chest).
#[test]
fn store_follower_inventory_leaves_the_chests_marker_as_its_slot_0x94_answers() {
    for stale in [false, true] {
        let (mut w, data, hero, chest) = store_party_fixture();
        let follower = creature(&mut w);
        give(&mut w, &data, follower, "sword");
        if stale {
            w.get_mut(chest).unwrap().effects = vec![stale_marker()].into();
        }
        call(&mut w, &data, hero, STORE_FOLLOWER_INVENTORY, &[O(follower), O(chest)]);
        let shows = chest_shows(&w, &data, chest);
        assert_eq!(
            interactive_markers(&w, chest),
            usize::from(shows),
            "a marker before: {stale}"
        );
    }
}

/// CreateItemOnObject onto a placeable ends in `SetObjectInteractive(1)` (0x0069BA70, CALL at 0x00673896): the chest
/// given items carries the marker exactly where its slot 0x94 says so.
#[test]
fn create_item_on_object_leaves_a_placeables_marker_as_its_slot_0x94_answers() {
    for stale in [false, true] {
        let (mut w, data, _, chest) = store_party_fixture();
        if stale {
            w.get_mut(chest).unwrap().effects = vec![stale_marker()].into();
        }
        give(&mut w, &data, chest, "sword");
        let shows = chest_shows(&w, &data, chest);
        assert_eq!(
            interactive_markers(&w, chest),
            usize::from(shows),
            "a marker before: {stale}"
        );
    }
}
