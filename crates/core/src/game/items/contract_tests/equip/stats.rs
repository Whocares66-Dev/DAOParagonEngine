//! What an item gives its wearer and takes back: the stat modifiers (`ApplyItemStats` 0x0071B3C0), the wearer, the effects the
//! item created, the appearance and the drawn weapons, the layout a creature's equipment has, and the scale of the equipped items
//! (`ForScript_ScaleEquippedItems` 0x006A88F0 through the script command 0x006664D0).

use super::{
    ACTIVE, AMMO, AREA, AREA_54, ARMOUR, BOOTS, BOOTS_MADE_OF, BOOTS_PROGRESS, Bench, DEFENCE, EQUIPMENT_LAYOUT,
    LEATHER, LEATHER_BOOTS_ARMOUR, MAIN, NO_AREA, OFF_HAND, OWN_TARGET, SET_1, SHIELD_DEFENCE, TARGET_LEVEL, UNCHANGED,
    boots_worn, columned, modifier, scale, scaling_boots, set_area_id, stat_define,
};
use crate::game::items::contract_tests::Tables;
use crate::game::items::{BITM_BASE, MATERIAL_TYPES};
use crate::math::Vec3;
use crate::scripting::commands::names::{SCALE_EQUIPPED_ITEMS, SET_ITEM_MATERIAL_TYPE, UNEQUIP_ITEM};
use crate::scripting::value::OBJECT_INVALID;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::tables::{areadata, itemstats, materialrules, ts_material};
use crate::world::state::object::ObjectType;

/// How the tables differ from the test tables in a case of [`an_item_worn_gives_its_wearer_its_stats_by_the_tables_rules`].
enum Tweak {
    /// Not at all.
    Plain,
    /// A stat "SPEED" at itemstatdefines row 4 (property 30), whose itemstats cells are 4 (row 1) and 9 (row 2).
    Speed,
    /// Material type 70 is materialrules row 3, whose armour factor is 2.
    Material70,
    /// The rules' row 0 gives an armour factor of the value.
    RulesRow0(f32),
    /// Leather's rules row (2) gives an armour factor of the value, None for a cell that cannot be read.
    Leather(Option<f32>),
    /// A stat at itemstatdefines row 4 (property 31) that itemstats has no column for.
    Unread,
}

impl Tweak {
    fn apply(&self, d: &mut Tables) {
        match *self {
            Tweak::Plain => {}
            Tweak::Speed => {
                stat_define(d, 4, 30, "SPEED");
                d.floats.insert((itemstats::ID, "speed".into(), 1), 4.0);
                d.floats.insert((itemstats::ID, "speed".into(), 2), 9.0);
            }
            Tweak::Material70 => {
                d.ints.insert((MATERIAL_TYPES, "material".into(), 70), 3);
                d.floats.insert((materialrules::ID, "armor".into(), 3), 2.0);
            }
            Tweak::RulesRow0(factor) => _ = d.floats.insert((materialrules::ID, "armor".into(), 0), factor),
            Tweak::Leather(Some(factor)) => _ = d.floats.insert((materialrules::ID, "armor".into(), 2), factor),
            Tweak::Leather(None) => _ = d.floats.remove(&(materialrules::ID, "armor".into(), 2)),
            Tweak::Unread => stat_define(d, 4, 31, "Nothing"),
        }
    }
}

/// A case of [`an_item_worn_gives_its_wearer_its_stats_by_the_tables_rules`]: how the tables differ, the material the boots are
/// made of, the property read and the modifier it ends with.
struct Stat {
    case: &'static str,
    tweak: Tweak,
    material: i32,
    property: i32,
    want: f32,
}

impl Stat {
    const fn new(case: &'static str, tweak: Tweak, material: i32, property: i32, want: f32) -> Self {
        Self {
            case,
            tweak,
            material,
            property,
            want,
        }
    }
}

/// When an item goes into a slot of the active set, the creature shall immediately hold each itemstats value of its base item
/// times its material's materialrules factor (1 if unread or not above 0). [`ApplyItemStats` 0x0071B3C0, 0x0071B500 to
/// 0x0071B57A]
#[test]
fn an_item_worn_gives_its_wearer_its_stats_by_the_tables_rules() {
    use Tweak::{Leather, Material70, Plain, RulesRow0, Speed, Unread};
    let cases = [
        Stat::new("leather's armour", Plain, LEATHER, ARMOUR, LEATHER_BOOTS_ARMOUR),
        Stat::new("the column is the label", Speed, LEATHER, 30, 4.0),
        Stat::new("the material's own rule", Material70, 70, ARMOUR, 1.5),
        Stat::new("a material of 0", RulesRow0(2.0), 82, ARMOUR, 1.5),
        Stat::new("a material with no row", RulesRow0(2.0), 77, ARMOUR, 1.5),
        Stat::new("an unreadable factor is 1", Leather(None), LEATHER, ARMOUR, 0.75),
        Stat::new("a factor of 0 is 1", Leather(Some(0.0)), LEATHER, ARMOUR, 0.75),
        Stat::new("a negative factor is 1", Leather(Some(-3.0)), LEATHER, ARMOUR, 0.75),
        Stat::new("a positive factor is used", Leather(Some(0.5)), LEATHER, ARMOUR, 0.375),
        Stat::new("an unread stat gives 0", Unread, LEATHER, 31, 0.0),
    ];
    for r in cases {
        let mut b = Bench::new();
        r.tweak.apply(&mut b.data);
        let (c, _) = boots_worn(&mut b, r.material);
        let got = modifier(&b, c, r.property).unwrap();
        assert!((got - r.want).abs() < 1e-6, "{}: {got} for {}", r.case, r.want);
    }
}

/// When an item is taken off, the creature shall immediately hold none of the stats the item gave. [`ApplyItemStats` at the scale
/// -1, `OnItemUnequipped` 0x006C19F0 at 0x006C1A5D]
#[test]
fn an_item_taken_off_takes_its_stats_back() {
    let mut b = Bench::new();
    let (c, boots) = boots_worn(&mut b, LEATHER);
    assert!((modifier(&b, c, ARMOUR).unwrap() - LEATHER_BOOTS_ARMOUR).abs() < 1e-6);
    assert!(b.unequip(c, boots));
    assert!(modifier(&b, c, ARMOUR).unwrap().abs() < 1e-6);
}

/// When an item's stats go on, the creature shall receive them in itemstatdefines' order, one modifier each, a row whose
/// CreatureProp is 0 left out and a negative one applied. [`ApplyItemStats` 0x0071B3C0, 0x0071B4B1 to 0x0071B5CB, the test at
/// 0x0071B4D2]
#[test]
fn the_stats_are_applied_in_the_defines_order_skipping_only_property_0() {
    let mut b = Bench::new();
    let (_, boots) = boots_worn(&mut b, LEATHER);
    assert_eq!(b.data(boots).applied.len(), 2);
    let applied = b.data(boots).applied.clone();
    assert_eq!(applied[0].0, ARMOUR);
    assert!((applied[0].1 - LEATHER_BOOTS_ARMOUR).abs() < 1e-6);
    assert_eq!(
        applied[1],
        (DEFENCE, 0.0),
        "Damage, whose CreatureProp is 0, is left out"
    );

    let mut b = Bench::new();
    stat_define(&mut b.data, 4, 0, "Speed");
    stat_define(&mut b.data, 5, -2, "Speed");
    b.data.floats.insert((itemstats::ID, "speed".into(), 1), 3.0);
    let (c, boots) = boots_worn(&mut b, LEATHER);
    let applied = b.data(boots).applied.clone();
    assert!(
        applied.iter().any(|&(p, v)| p == -2 && v == 3.0) && applied.iter().all(|&(p, _)| p != 0),
        "{applied:?}"
    );
    assert_eq!(
        modifier(&b, c, -2),
        Some(0.0),
        "a creature holds no property of a negative id"
    );
}

/// When a worn item's material is set, the item shall swap the amount it gives its wearer for the new material's at once, and
/// give none after the unequip. [`CCItem::SetMaterialType` 0x00756540 calls `ApplyItemStats` at -1 (0x007565A3) then at 1
/// (0x007565D8)]
#[test]
fn a_material_change_swaps_the_old_amount_for_the_new() {
    let mut b = Bench::new();
    b.data.ints.insert((MATERIAL_TYPES, "material".into(), 70), 3);
    b.data.floats.insert((materialrules::ID, "armor".into(), 3), 2.0);
    let (c, boots) = boots_worn(&mut b, LEATHER);
    b.call(c, SET_ITEM_MATERIAL_TYPE, &[O(boots), I(70)]);
    assert!((modifier(&b, c, ARMOUR).unwrap() - 1.5).abs() < 1e-6);
    b.call(c, UNEQUIP_ITEM, &[O(c), O(boots)]);
    assert!(modifier(&b, c, ARMOUR).unwrap().abs() < 1e-6);
}

/// When an item's stat takes the creature's health from above 0 to 0, the creature shall die with the death effect, the modifier
/// added with the flag 1. [`ApplyItemStats` 0x0071B3C0 at 0x0071B582 through `AddModifier` 0x0071B2D0, `OnHealthChanged`
/// 0x006BC4B0]
#[test]
fn a_stat_that_takes_the_wearers_health_to_0_kills_it() {
    use crate::world::properties::definitions::{Row, Rows};
    use crate::world::properties::property::Kind;
    use crate::world::properties::{BASE, CURRENT};
    let mut b = Bench::new();
    stat_define(&mut b.data, 4, crate::game::combat::HEALTH, "Vitality");
    b.data.floats.insert((itemstats::ID, "vitality".into(), 1), -60.0);
    let mut rows = Rows::new();
    rows.insert(
        crate::game::combat::HEALTH,
        Row {
            kind: Kind::Depletable,
            min: 0.0,
            max: 999.0,
            link: 0,
            regen: 0,
            regen_combat: 0,
        },
    );
    b.w.set_property_rows(rows);
    let c = b.stranger();
    b.with(|f| {
        crate::world::creature::life::set_property(&mut f.game, c, crate::game::combat::HEALTH, BASE, 50.0);
        crate::world::creature::life::set_property(&mut f.game, c, crate::game::combat::HEALTH, CURRENT, 50.0);
    });
    let boots = b.create("boots", c, 1);
    assert!(b.equip(c, boots, BOOTS, ACTIVE));
    let deaths =
        b.w.effects(c)
            .unwrap()
            .iter()
            .filter(|e| e.duration_type == crate::game::effects::DURATION_DEATH)
            .count();
    assert_eq!(deaths, 1);
}

/// When an item goes into a slot of the active set, the item shall have the creature as its wearer and its stats on; when it comes
/// off, the item shall have no wearer and its stats off. [`OnItemEquipped` 0x006C16E0 at 0x006C17B0 and 0x006C17C7,
/// `OnItemUnequipped` 0x006C19F0 at 0x006C1A28 and 0x006C1A5D]
#[test]
fn a_worn_item_has_its_wearer_and_its_stats_until_it_comes_off() {
    let mut b = Bench::new();
    let c = b.stranger();
    let shield = b.loose("shield");
    b.data(shield).material = LEATHER;
    assert!(b.equip(c, shield, OFF_HAND, ACTIVE));
    assert_eq!(
        (
            b.with(|f| crate::game::items::item_props::wearer(f.game.world, shield)),
            modifier(&b, c, DEFENCE)
        ),
        (Some(c), Some(SHIELD_DEFENCE))
    );
    assert!(b.unequip(c, shield));
    assert_eq!(
        (
            b.with(|f| crate::game::items::item_props::wearer(f.game.world, shield)),
            modifier(&b, c, DEFENCE)
        ),
        (None, Some(0.0))
    );
}

/// When an item is put into a set that is not the active one, the item shall have no wearer. [`OnItemEquipped` 0x006C16E0 sets the
/// wearer for the active set alone]
#[test]
fn only_an_item_of_the_active_set_has_a_wearer() {
    let mut b = Bench::new();
    let c = b.stranger();
    let [active, stowed] = [b.loose("sword"), b.loose("sword")];
    assert!(b.equip(c, active, MAIN, super::SET_0) && b.equip(c, stowed, MAIN, SET_1));
    assert_eq!(
        (
            b.with(|f| crate::game::items::item_props::wearer(f.game.world, active)),
            b.with(|f| crate::game::items::item_props::wearer(f.game.world, stowed))
        ),
        (Some(c), None)
    );
}

/// When an item is taken off, the creature shall immediately hold none of the effects the item created (creator the item, duration
/// type 4) nor its stats, and what the other worn items created stays. [`OnItemUnequipped` 0x006C19F0 at 0x006C1A3E,
/// `RemoveCreatedEffects` 0x00757B90]
#[test]
fn an_item_taken_off_takes_the_effects_it_created_and_nothing_else() {
    let mut b = Bench::new();
    let c = b.stranger();
    let robe = b.create("wise_robe", c, 1);
    let shield = b.loose("shield");
    b.data(shield).material = LEATHER;
    let created = |b: &Bench, item: u32| {
        let listed = b.w.effects(c).unwrap();
        listed.iter().filter(|e| e.creator == item && !e.invalid).count()
    };
    assert!(b.equip(c, robe, super::CHOOSE, ACTIVE));
    let robed = modifier(&b, c, DEFENCE).unwrap();
    assert!(b.equip(c, shield, OFF_HAND, ACTIVE));
    assert_eq!(
        (created(&b, robe), modifier(&b, c, DEFENCE)),
        (1, Some(robed + SHIELD_DEFENCE))
    );
    assert!(b.unequip(c, shield));
    assert_eq!((created(&b, robe), modifier(&b, c, DEFENCE)), (1, Some(robed)));
    assert!(b.unequip(c, robe));
    assert_eq!((created(&b, robe), modifier(&b, c, DEFENCE)), (0, Some(0.0)));
}

/// When an item comes off, the creature shall immediately clear the appearance slot of the item's look unless it is dead with a body bag
/// that holds loot. [`OnItemUnequipped` 0x006C19F0 at 0x006C1A6F, `ClearInventorySlot` 0x007489C0, `HasLootableBodyBag` 0x006AB100]
#[test]
fn an_unequip_clears_the_appearance_slot_unless_a_lootable_corpse() {
    use crate::animation::character::{NO_BASE_ITEM, slot_of_inventory_slot};
    let mut b = Bench::new();
    let c = b.stranger();
    let bag = b.w.add(ObjectType::Placeable, "bag", "bag", b.w.module(), Vec3::ZERO);
    let sword = b.loose("sword");
    let look = |b: &Bench| {
        crate::test_support::creature_data(b.w.get(c).unwrap())
            .slot_looks
            .get_slot_base_item(slot_of_inventory_slot(MAIN))
    };
    assert!(b.equip(c, sword, MAIN, ACTIVE) && b.unequip(c, sword));
    assert_eq!(look(&b), NO_BASE_ITEM);
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    b.w.set_dead_for_test(c, true);
    crate::test_support::creature_data_mut(b.w.get_mut(c).unwrap())
        .corpse
        .body_bag = Some(bag);
    let loot = b.loose("sword");
    b.with(|f| crate::game::items::inventory::put_in(&mut f.game, bag, loot));
    assert!(b.unequip(c, sword));
    assert_eq!(look(&b), super::LONGSWORD as u16, "the slot keeps the sword's look");
}

/// When a drawn weapon is taken off, the creature shall immediately sheathe the hand and ask the weapon trees moved, unless it is dead
/// with a body bag that holds loot. [`OnItemUnequipped` 0x006C19F0 at 0x006C1AC7, `RefreshWieldedWeapons` 0x006A6640, skipped at
/// 0x006C1A76]
#[test]
fn an_unequip_sheathes_a_drawn_weapon_unless_a_lootable_corpse() {
    use crate::world::properties::TreeOrder;
    let mut b = Bench::new();
    let c = b.stranger();
    let bag = b.w.add(ObjectType::Placeable, "bag", "bag", b.w.module(), Vec3::ZERO);
    let sword = b.loose("sword");
    let draw = |b: &mut Bench| {
        let o = b.w.get_mut(c).unwrap();
        crate::world::creature::drawn_weapons::equip_animation_event(o, 3);
        crate::test_support::creature_data_mut(o).tree_orders.clear();
    };
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    draw(&mut b);
    assert!(b.unequip(c, sword));
    let o = b.w.get(c).unwrap();
    assert!(!crate::test_support::creature_data(o).combat.main_hand_drawn());
    assert!(
        crate::test_support::creature_data(o)
            .tree_orders
            .contains(&TreeOrder::WeaponTrees { equip: false })
    );
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    draw(&mut b);
    b.w.set_dead_for_test(c, true);
    crate::test_support::creature_data_mut(b.w.get_mut(c).unwrap())
        .corpse
        .body_bag = Some(bag);
    let loot = b.loose("sword");
    b.with(|f| crate::game::items::inventory::put_in(&mut f.game, bag, loot));
    assert!(b.unequip(c, sword));
    let o = b.w.get(c).unwrap();
    assert!(
        crate::test_support::creature_data(o).combat.main_hand_drawn()
            && crate::test_support::creature_data(o).tree_orders.is_empty()
    );
}

/// When ammunition is equipped into the ammunition slot, the creature shall leave a drawn main hand drawn. [`CCCreature::RefreshWieldedWeapons`
/// 0x006A6640 sheathes for a hand's slot alone, 0x006A6663 and 0x006A6667]
#[test]
fn an_ammunition_equip_keeps_a_drawn_hand() {
    let mut b = Bench::new();
    let c = b.stranger();
    let staff = b.loose("staff");
    assert!(b.equip(c, staff, MAIN, ACTIVE));
    let bolt = b.slot(c, AMMO).unwrap();
    crate::world::creature::drawn_weapons::equip_animation_event(b.w.get_mut(c).unwrap(), 3);
    assert!(b.unequip(c, bolt), "the made bolt destroyed, the slot emptied");
    b.with(|f| crate::game::items::equipment::shot_fired(&mut f.game, c));
    assert_eq!(b.slot(c, AMMO), None, "nothing is made with the slot empty");
    let real = b.loose("staff_bolt");
    assert!(b.equip(c, real, AMMO, ACTIVE));
    b.with(|f| crate::game::items::equipment::shot_fired(&mut f.game, c));
    assert!(
        b.slot(c, AMMO).is_some_and(|made| b.is_made(made)),
        "a bolt made again once the real one is spent"
    );
    let o = b.w.get(c).unwrap();
    assert!(
        crate::test_support::creature_data(o).combat.main_hand_drawn()
            && crate::test_support::creature_data(o).combat.weapons_drawn()
    );
}

/// When a creature is made, the creature shall read its equipment layout from the first row of equipmentlayout, and keep the
/// constructor's values with no table. [`CCCreature::LoadEquipmentLayout` 0x006A3EB0
/// at 0x006A3FA9]
#[test]
fn a_creatures_layout_is_read_from_the_first_row_of_the_table() {
    use crate::test_support::{ANY, ANY_COLUMN, TableRows};
    let rows = TableRows::default()
        .int(EQUIPMENT_LAYOUT, "Layout", ANY, 5)
        .int(EQUIPMENT_LAYOUT, "EnableWeaponSets", ANY, 0)
        .int(EQUIPMENT_LAYOUT, "AvailableEquipmentSlots", ANY, 7)
        .text(EQUIPMENT_LAYOUT, ANY_COLUMN, ANY, "x")
        .ids(EQUIPMENT_LAYOUT, &[0]);
    let l = crate::game::items::can_use::equipment_layout(&rows, "anyone");
    assert_eq!((l.layout, l.can_switch_weapon_sets, l.available_slots), (5, false, 7));
    let none = crate::game::items::can_use::equipment_layout(&crate::test_support::Tables::NONE, "anyone");
    assert_eq!(
        (none.layout, none.can_switch_weapon_sets, none.available_slots),
        (0, true, -1)
    );
}

/// A case of [`a_level_picks_the_column_of_the_equipped_items_material`]: the level asked, the area the creature stands in, that
/// area's TargetLevel, and the material the boots end with ([`UNCHANGED`]: the one they were made of).
struct Level {
    case: &'static str,
    level: i32,
    area: Option<i32>,
    target: Option<i32>,
    want: i32,
}

impl Level {
    const fn new(case: &'static str, level: i32, area: Option<i32>, target: Option<i32>, want: i32) -> Self {
        Self {
            case,
            level,
            area,
            target,
            want,
        }
    }
}

/// When a script scales a creature's equipped items to a level, the item script commands shall give each the material of
/// column level / 3, the area's TargetLevel for a level of 0 or less. [`ForScript_ScaleEquippedItems` 0x006A88F0, 0x006A8950 to
/// 0x006A89A3]
#[test]
fn a_level_picks_the_column_of_the_equipped_items_material() {
    let cases = [
        Level::new("level 1", 1, NO_AREA, OWN_TARGET, 101),
        Level::new("level 3", 3, NO_AREA, OWN_TARGET, 102),
        Level::new("level 8", 8, NO_AREA, OWN_TARGET, 103),
        Level::new("level 9", 9, NO_AREA, OWN_TARGET, 104),
        Level::new("level 12", 12, NO_AREA, OWN_TARGET, 105),
        Level::new("level 15", 15, NO_AREA, OWN_TARGET, 106),
        Level::new("level 18", 18, NO_AREA, OWN_TARGET, 107),
        Level::new("level 22", 22, NO_AREA, OWN_TARGET, 108),
        Level::new("a positive level in an area", 13, AREA, OWN_TARGET, 105),
        Level::new("level 24 is past the columns", 24, NO_AREA, OWN_TARGET, UNCHANGED),
        Level::new("a huge level", i32::MAX, NO_AREA, OWN_TARGET, UNCHANGED),
        Level::new("level 0, no AREA_ID", 0, NO_AREA, Some(4), UNCHANGED),
        Level::new("a negative level, no AREA_ID", -5, NO_AREA, OWN_TARGET, UNCHANGED),
        Level::new("level 0 takes TargetLevel 7", 0, AREA, OWN_TARGET, 103),
        Level::new("a negative level takes it too", -30, AREA, OWN_TARGET, 103),
        Level::new("an unread TargetLevel is -1", 0, Some(99), OWN_TARGET, 101),
        Level::new("a TargetLevel of 2", 0, AREA, Some(2), 101),
        Level::new("a TargetLevel of 5", 0, AREA, Some(5), 102),
        Level::new("a TargetLevel of 23", 0, AREA, Some(23), 108),
        Level::new("a TargetLevel of 24", 0, AREA, Some(24), UNCHANGED),
        Level::new("a TargetLevel of -3", 0, AREA, Some(-3), UNCHANGED),
    ];
    for r in cases {
        let mut b = Bench::new();
        b.data = columned();
        if let Some(target) = r.target {
            b.data.ints.insert((areadata::ID, TARGET_LEVEL.into(), AREA_54), target);
            b.data.ints.insert((areadata::ID, TARGET_LEVEL.into(), 0), target);
        }
        let (c, boots) = scaling_boots(&mut b, BOOTS);
        if let Some(id) = r.area {
            set_area_id(&mut b, c, id);
        }
        scale(&mut b, c, r.level);
        assert_eq!(b.data(boots).material, r.want, "{}", r.case);
    }
}

/// What the scaled creature is.
enum Kind {
    Plain,
    Combatant,
    Member,
    /// Already marked scaled.
    Scaled,
}

/// What a scale leaves of the creature: its boots changed and it marked, nothing, or only the mark.
enum Outcome {
    Scaled,
    Untouched,
    MarkOnly,
}

/// A case of [`a_creature_is_scaled_unless_a_combatant_or_a_party_member`]: who is scaled, the level asked and what is left.
struct Who {
    case: &'static str,
    kind: Kind,
    level: i32,
    outcome: Outcome,
}

impl Who {
    const fn new(case: &'static str, kind: Kind, level: i32, outcome: Outcome) -> Self {
        Self {
            case,
            kind,
            level,
            outcome,
        }
    }
}

/// When a script scales a creature's equipped items, the item script commands shall mark it scaled, a combatant or a party
/// member left unmarked, a scaled creature taking no level of 0. [`ForScript_ScaleEquippedItems` 0x006A88F0: 0x006A890A, 0x006A892D, 0x006A8945, 0x006A88F9 to 0x006A8904]
#[test]
fn a_creature_is_scaled_unless_a_combatant_or_a_party_member() {
    use Outcome::{MarkOnly, Scaled, Untouched};
    let cases = [
        Who::new("a plain creature", Kind::Plain, 2, Scaled),
        Who::new("a combatant", Kind::Combatant, 2, Untouched),
        Who::new("a party member", Kind::Member, 2, Untouched),
        Who::new("scaled already, level 0", Kind::Scaled, 0, MarkOnly),
        Who::new("scaled already, a level", Kind::Scaled, 4, Scaled),
    ];
    for r in cases {
        let mut b = Bench::new();
        b.data = columned();
        let c = if matches!(r.kind, Kind::Member) {
            b.w.hero()
        } else {
            b.stranger()
        };
        let boots = b.create("scaling_boots", c, 1);
        assert!(b.equip(c, boots, BOOTS, ACTIVE), "{}", r.case);
        set_area_id(&mut b, c, AREA_54);
        if matches!(r.kind, Kind::Combatant) {
            crate::test_support::creature_data_mut(b.w.get_mut(c).unwrap())
                .profile
                .combatant = 1;
        }
        crate::test_support::creature_data_mut(b.w.get_mut(c).unwrap()).items_scaled = matches!(r.kind, Kind::Scaled);
        scale(&mut b, c, r.level);
        let changed = b.data(boots).material != BOOTS_MADE_OF;
        let marked = crate::test_support::creature_data(b.w.get(c).unwrap()).items_scaled;
        let (changes, marks) = match r.outcome {
            Outcome::Scaled => (true, true),
            Outcome::Untouched => (false, false),
            Outcome::MarkOnly => (false, true),
        };
        assert_eq!(changed, changes, "{}", r.case);
        assert_eq!(marked, marks, "{}", r.case);
    }
}

/// When a script scales a creature's equipped items, the item script commands shall mark the creature scaled even where nothing
/// changes. [`ForScript_ScaleEquippedItems` 0x006A88F0 at 0x006A8945]
#[test]
fn a_scale_marks_the_creature_even_where_nothing_changes() {
    for level in [-1, 0, 24, 40, -3, 2] {
        let mut b = Bench::new();
        b.data = columned();
        let c = b.stranger();
        scale(&mut b, c, level);
        assert!(
            crate::test_support::creature_data(b.w.get(c).unwrap()).items_scaled,
            "level {level}"
        );
    }
}

/// When a script scales a creature's equipped items, the item script commands shall scale the items of the slots 0, 1, 2, 4, 5,
/// 6, 7, 9, 10, 11, 12 and 13 of the active set alone. [`ForScript_ScaleEquippedItems` 0x006A88F0, s_equipmentSlots 0x00B0F880 to
/// 0x00B0F8B0]
#[test]
fn a_scale_reaches_only_the_listed_slots_of_the_active_set() {
    const SCALED_SLOTS: [i32; 12] = [0, 1, 2, 4, 5, 6, 7, 9, 10, 11, 12, 13];
    let mut b = Bench::new();
    b.data = columned();
    let c = b.stranger();
    let mut items = Vec::new();
    for slot in 0..16 {
        let boots = b.create("scaling_boots", c, 1);
        b.w.holdings_mut(c).unwrap().inventory.retain(|&i| i != boots);
        b.w.holdings_mut(c).unwrap().equipped.insert(slot, boots);
        items.push((slot, boots));
    }
    let stowed = b.create("scaling_boots", c, 1);
    b.w.holdings_mut(c).unwrap().inventory.retain(|&i| i != stowed);
    b.w.holdings_mut(c).unwrap().weapon_sets.insert((SET_1, MAIN), stowed);
    scale(&mut b, c, 2);
    for (slot, item) in items {
        let want = if SCALED_SLOTS.contains(&slot) {
            super::FIRST_COLUMN
        } else {
            BOOTS_MADE_OF
        };
        assert_eq!(b.data(item).material, want, "slot {slot}");
    }
    assert_eq!(b.data(stowed).material, BOOTS_MADE_OF);
}

/// What differs about the item scaled.
enum Differs {
    /// Its base item shows no material (ShowMaterial 0).
    NoShow,
    /// Its base item's ShowMaterial is 2.
    ShowsTwo,
    /// Its base item has no ShowMaterial cell.
    NoShowCell,
    /// It has no progression.
    NoProgression,
    /// Its progression is row 46, whose first cell is 90.
    OtherProgression,
    /// Its progression's cell is 0.
    ZeroCell,
    /// Its progression's cell cannot be read.
    UnreadCell,
}

impl Differs {
    fn apply(&self, b: &mut Bench, boots: u32) {
        match self {
            Differs::NoShow => _ = b.data.ints.insert((BITM_BASE, "showmaterial".into(), 1), 0),
            Differs::ShowsTwo => _ = b.data.ints.insert((BITM_BASE, "showmaterial".into(), 1), 2),
            Differs::NoShowCell => _ = b.data.ints.remove(&(BITM_BASE, "showmaterial".into(), 1)),
            Differs::NoProgression => b.data(boots).material_progress = 0,
            Differs::OtherProgression => {
                b.data.ints.insert((ts_material::ID, "material1".into(), 46), 90);
                b.data(boots).material_progress = 46;
            }
            Differs::ZeroCell => {
                _ = b
                    .data
                    .ints
                    .insert((ts_material::ID, "material1".into(), BOOTS_PROGRESS), 0)
            }
            Differs::UnreadCell => {
                _ = b
                    .data
                    .ints
                    .remove(&(ts_material::ID, "material1".into(), BOOTS_PROGRESS))
            }
        }
    }
}

/// A case of [`a_scale_gives_each_qualifying_item_its_own_progression_cell`]: what differs about the item scaled, and the
/// material it ends with.
struct Item {
    case: &'static str,
    differs: Differs,
    want: i32,
}

impl Item {
    const fn new(case: &'static str, differs: Differs, want: i32) -> Self {
        Self { case, differs, want }
    }
}

/// When a script scales a creature's equipped items, the item script commands shall leave an item showing no material, with no
/// progression or a 0 cell, and give the others their own progression's cell. [`ForScript_ScaleEquippedItems` 0x006A88F0 at
/// 0x006A89D9, 0x006A89E6, 0x006A8A03 and 0x006A8A16, `CCItem::GetShowMaterial` 0x00752C80]
#[test]
fn a_scale_gives_each_qualifying_item_its_own_progression_cell() {
    use Differs::{NoProgression, NoShow, NoShowCell, OtherProgression, ShowsTwo, UnreadCell, ZeroCell};
    let cases = [
        Item::new("a base item showing none", NoShow, UNCHANGED),
        Item::new("a ShowMaterial of 2", ShowsTwo, super::FIRST_COLUMN),
        Item::new("no ShowMaterial cell", NoShowCell, UNCHANGED),
        Item::new("no progression", NoProgression, UNCHANGED),
        Item::new("another progression row", OtherProgression, 90),
        Item::new("a cell of 0", ZeroCell, UNCHANGED),
        Item::new("a cell that cannot be read", UnreadCell, UNCHANGED),
    ];
    for r in cases {
        let mut b = Bench::new();
        b.data = columned();
        let (c, boots) = scaling_boots(&mut b, BOOTS);
        r.differs.apply(&mut b, boots);
        scale(&mut b, c, 2);
        assert_eq!(b.data(boots).material, r.want, "{}", r.case);
    }
}

/// When a scale gives an item the material it has, the item script commands shall still set it: the appearance slot takes it
/// again and the item's stats go off and on, the armour not doubled. [`ForScript_ScaleEquippedItems` 0x006A88F0 at 0x006A8A1B
/// through `CCItem::SetMaterialType` 0x00756540]
#[test]
fn a_scale_sets_the_material_even_where_it_is_the_same() {
    let mut b = Bench::new();
    let (c, boots) = scaling_boots(&mut b, BOOTS);
    let before = crate::game::items::contract_tests::armour(&b.w, c);
    let look = crate::animation::character::slot_of_inventory_slot(BOOTS);
    crate::test_support::creature_data_mut(b.w.get_mut(c).unwrap())
        .slot_looks
        .set_slot_material_type(look, 999);
    scale(&mut b, c, 3);
    assert_eq!(
        b.data(boots).material,
        BOOTS_MADE_OF,
        "Material2 of row 45 is the boots' own"
    );
    assert_eq!(
        crate::test_support::creature_data(b.w.get(c).unwrap())
            .slot_looks
            .get_slot_material_type(look),
        BOOTS_MADE_OF
    );
    assert!((crate::game::items::contract_tests::armour(&b.w, c) - before).abs() < 1e-6);
}

/// When a script calls ScaleEquippedItems, the item script commands shall take the object then the level, push nothing, and
/// scale nothing for no object or a non-creature. [`ScriptCommand::ScaleEquippedItems` 0x006664D0: the pops at 0x006664E6 and
/// 0x00666504, the failures at 0x006664EF and 0x0066650B, the return at 0x00666546]
#[test]
fn the_scale_command_takes_an_object_and_a_level_and_pushes_nothing() {
    let mut b = Bench::new();
    b.data = columned();
    let (c, boots) = scaling_boots(&mut b, BOOTS);
    let chest = b.w.add(ObjectType::Placeable, "chest", "chest", b.area, Vec3::ZERO);
    for (name, target) in [
        ("no object", OBJECT_INVALID),
        ("a placeable", chest),
        ("an item", boots),
    ] {
        let left = b.call(c, SCALE_EQUIPPED_ITEMS, &[O(target), I(2)]);
        assert!(left.is_empty(), "{name}");
        assert_eq!(b.data(boots).material, BOOTS_MADE_OF, "{name}");
        assert!(
            !crate::test_support::creature_data(b.w.get(c).unwrap()).items_scaled,
            "{name}"
        );
    }
    assert!(b.call(c, SCALE_EQUIPPED_ITEMS, &[O(c), I(2)]).is_empty());
    assert_eq!(b.data(boots).material, super::FIRST_COLUMN);
}
