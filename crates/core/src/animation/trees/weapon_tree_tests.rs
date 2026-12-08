//! The animation set's trees at a draw, a sheathe and an equip: `CCCreature::UpdateWeaponTrees` (0x006A56B0),
//! `ApplyWieldModelTrees` (0x006B78D0) and what feeds them (`RefreshWeaponStyleTrees` 0x006B8D40,
//! `AddWeaponAnimationTrees` 0x006B8E70, `BuildModel` 0x006BDC70).

use super::tests::{order as names, set as set_of};
use super::weapons::TABLE_ITEMS;
use super::*;
use crate::TABLE_APPEARANCE;
use crate::game::combat::combat_data::WeaponSet;

/// The trees of the record of an id.
fn weapon_set_trees(id: i32) -> (&'static str, &'static str) {
    WeaponSet::of_id(id).trees()
}

/// The id of the record the hands make.
fn choose_weapon_set_record(main: Option<(i32, bool)>, off: Option<(i32, bool)>) -> i32 {
    WeaponSet::choose(main, off).id()
}
use crate::game::combat::combat_data::DrawnHand;
use crate::math::Vec3;
use crate::scripting::commands::names::{EQUIP_ITEM, UNEQUIP_ITEM};
use crate::test_support::TableRows;
use crate::world::World;
use crate::world::properties::TreeOrder;
use crate::world::state::object::ObjectType;

/// A few rows of apr_base (table 2) and bitm_base (table 6), by column, as the exe's `GetString` and `GetInt` read
/// them: a cell is its text, and a number too where the text is one.
fn put(d: &mut TableRows, table: i32, row: i32, column: &str, value: &str) {
    d.texts.push((table, column.to_owned(), row, value.to_owned()));
    if let Ok(number) = value.parse() {
        d.ints.push((table, column.to_owned(), row, number));
    }
}

const HUMAN: i32 = 15;

const STAFF: i32 = 20;

const CHEST: i32 = 60;

const SWORD: i32 = 30;

fn data() -> TableRows {
    let mut d = TableRows::default();
    for (column, tree) in [
        ("ModelTree", "humanoid.anb"),
        ("MovementTree", "movement.anb"),
        ("CombatModelTree", "combat_humanoid.anb"),
        ("CombatMoveTree", "combat_movement.anb"),
        ("OverlayTree", "humanoid_overlay.anb"),
    ] {
        put(&mut d, 2, HUMAN, column, tree);
    }
    put(&mut d, 6, STAFF, "WieldModel", "Staff.anb");
    put(&mut d, 6, STAFF, "WieldModelOverlay", "StaffOverlay.anb");
    put(&mut d, 6, STAFF, "EquippableSlots", "3");
    put(&mut d, 6, CHEST, "WieldModelOverlay", "ArmourOverlay.anb");
    put(&mut d, 6, CHEST, "EquippableSlots", "16");
    put(&mut d, 6, SWORD, "EquippableSlots", "3");
    d
}

fn none(_: &str) -> bool {
    false
}

/// Whether an appearance row whose apr_base CombatModelTree is `name`, read as `CAppearance::IsCombatHumanoid`
/// 0x0069F030 reads it.
fn humanoid_with(name: &str) -> bool {
    let mut d = TableRows::default();
    put(&mut d, TABLE_APPEARANCE, 7, "CombatModelTree", name);
    AppearanceTrees::of(&d, 7).is_combat_humanoid()
}

/// `CAppearance::IsCombatHumanoid` (0x0069F030): "combat_humanoid" found anywhere in the name makes a combat
/// humanoid (0x0069F0BC), matched case-sensitively (`wstring::find` 0x004C0F70); without the name the answer stays
/// 0 (0x0069F063); no rules or no cell answers false, as does an empty name (0x0069F07D/0x0069F097).
#[test]
fn is_combat_humanoid_0x0069f030_finds_the_name_anywhere_with_case() {
    for (name, humanoid) in [
        ("combat_humanoid", true),
        ("combat_humanoid.anb", true),
        ("x_combat_humanoid_y", true),
        ("big_combat_humanoid", true),
        ("COMBAT_HUMANOID", false),
        ("Combat_Humanoid.anb", false),
        ("c_wolf_combat.anb", false),
        ("combat_humanoi", false),
        ("", false),
    ] {
        assert_eq!(humanoid_with(name), humanoid, "{name}");
    }
    assert!(!AppearanceTrees::of(&TableRows::default(), 7).is_combat_humanoid());
}

/// 0x0069F088/0x0069F08E: only table 2's CombatModelTree at the asked row is read.
#[test]
fn is_combat_humanoid_0x0069f030_reads_combat_model_tree_of_the_row() {
    let mut d = TableRows::default();
    put(&mut d, TABLE_APPEARANCE, 7, "ModelTree", "combat_humanoid.anb");
    put(&mut d, TABLE_APPEARANCE, 7, "CombatMoveTree", "combat_humanoid.anb");
    put(&mut d, TABLE_APPEARANCE, 8, "CombatModelTree", "combat_humanoid.anb");
    put(&mut d, 6, 7, "CombatModelTree", "combat_humanoid.anb");
    assert!(!AppearanceTrees::of(&d, 7).is_combat_humanoid());
    assert!(AppearanceTrees::of(&d, 8).is_combat_humanoid());
}

/// The row's clip as the animation set finds it: a table of (tree, row) -> clip, the first tree of the list that
/// has the row.
fn clip<'a>(set: &TreeSet, has: &'a [(&str, i32, &'a str)], row: i32) -> Option<&'a str> {
    set.ask("", |tree| {
        has.iter()
            .find(|(t, r, _)| t.eq_ignore_ascii_case(tree) && *r == row)
            .map(|(_, _, clip)| *clip)
    })
}

/// 0x006BDC70 (the seven `LoadAppearanceTree` calls 0x006A1470), 0x006B8E70, 0x006A56B0: a model built has the
/// appearance's trees in the columns' order, then the weapon set's and the wielded item's after them, the
/// appearance's CombatModelTree and OverlayTree in front of the wield trees (a sheathe's `UpdateWeaponTrees(0,
/// 0)`).
#[test]
fn build_model_trees_0x006bdc70() {
    let d = data();
    let a = AppearanceTrees::of(&d, HUMAN);
    let staff = WieldModel::of(&d, STAFF);
    // A mage with a staff: no weapon set record (-1), the staff's own WieldModel and overlay.
    let set = built_trees(&a, false, &none, false, &[], WeaponSet::of_id(-1), Some(&staff));
    assert_eq!(
        names(&set),
        [
            "humanoid",
            "movement",
            "combat_humanoid",
            "combat_movement",
            "humanoid_overlay",
            "Staff",
            "StaffOverlay"
        ]
    );
    // A warrior with a sword and shield: the WS set's trees.
    let set = built_trees(&a, false, &none, false, &[], WeaponSet::of_id(1), None);
    assert_eq!(names(&set).last(), Some(&"WSOverlay"));
    assert!(names(&set).contains(&"WS"));
    // A creature whose appearance is not a combat humanoid takes no weapon trees.
    let mut beast = AppearanceTrees::of(&d, HUMAN);
    beast.combat_model = "c_wolf_combat.anb".into();
    let set = built_trees(&beast, false, &none, false, &[], WeaponSet::of_id(1), None);
    assert!(!names(&set).contains(&"WS"));
}

/// 0x006A1470 `LoadAppearanceTree`: a woman's tree is the `_fem` one where the install has it, in the column's
/// place.
#[test]
fn load_appearance_tree_takes_the_female_tree_0x006a1470() {
    let a = AppearanceTrees::of(&data(), HUMAN);
    let has = |name: &str| name == "movement_fem.anb";
    assert_eq!(names(&TreeSet::for_appearance(&a, true, &has))[1], "movement_fem");
    assert_eq!(names(&TreeSet::for_appearance(&a, false, &has))[1], "movement");
}

/// 0x006A592B and 0x006A5969 (an equip moves the wield trees in front of CombatModelTree and OverlayTree),
/// 0x006A5959 (an unequip moves those in front of the wield trees): for a row both the wield tree and the
/// appearance's CombatModelTree define the clip is by drawn against sheathed, not by the combat trees.
#[test]
fn update_weapon_trees_orders_the_wield_trees_at_a_draw_and_a_sheathe_0x006a56b0() {
    let d = data();
    let a = AppearanceTrees::of(&d, HUMAN);
    let staff = WieldModel::of(&d, STAFF);
    let wield = WieldTrees::of(WeaponSet::of_id(-1), Some(&staff));
    let clips = [
        ("combat_humanoid", 100, "unarmed_enter"),
        ("Staff", 100, "staff_enter"),
        ("humanoid_overlay", 108, "plain_equip"),
        ("StaffOverlay", 108, "staff_equip"),
    ];
    for combat in [false, true] {
        let mut set = built_trees(&a, false, &none, combat, &[], WeaponSet::of_id(-1), Some(&staff));
        // Sheathed (the build's `UpdateWeaponTrees(0, 0)`): the creature's own clip, in combat or not.
        assert_eq!(clip(&set, &clips, 100), Some("unarmed_enter"));
        assert_eq!(clip(&set, &clips, 108), Some("plain_equip"));
        // A draw: the staff's, even out of combat.
        set.update_weapon_trees(true, &a, &wield);
        assert_eq!(clip(&set, &clips, 100), Some("staff_enter"));
        assert_eq!(clip(&set, &clips, 108), Some("staff_equip"));
        // A sheathe with the combat trees still on: the creature's own again (0x006A5959).
        set.update_weapon_trees(false, &a, &wield);
        assert_eq!(clip(&set, &clips, 100), Some("unarmed_enter"));
        assert_eq!(clip(&set, &clips, 108), Some("plain_equip"));
    }
}

/// 0x006A5765, 0x006A5784, 0x006A57C7, 0x006A5832, 0x006A5851, 0x006A5894: the record's wield trees where it has
/// names, else the main hand item's WieldModel and WieldModelOverlay where it has an item with those names, else
/// none.
#[test]
fn update_weapon_trees_picks_the_wield_trees_0x006a5765() {
    let d = data();
    let staff = WieldModel::of(&d, STAFF);
    let sword = WieldModel::of(&d, SWORD);
    assert_eq!(WieldTrees::of(WeaponSet::of_id(0), Some(&staff)).tree, "OW.anb");
    assert_eq!(
        WieldTrees::of(WeaponSet::of_id(0), Some(&staff)).overlay,
        "OWOverlay.anb"
    );
    assert_eq!(WieldTrees::of(WeaponSet::of_id(-1), Some(&staff)).tree, "Staff.anb");
    assert_eq!(
        WieldTrees::of(WeaponSet::of_id(-1), Some(&staff)).overlay,
        "StaffOverlay.anb"
    );
    // An item whose cells are empty gives none (0x006A57C7, 0x006A5894 taken), and no item none (0x006A5784,
    // 0x006A5851).
    assert_eq!(
        WieldTrees::of(WeaponSet::of_id(-1), Some(&sword)),
        WieldTrees::default()
    );
    assert_eq!(WieldTrees::of(WeaponSet::of_id(-1), None), WieldTrees::default());
}

fn humanoid() -> AppearanceTrees {
    AppearanceTrees {
        model: "humanoid.anb".into(),
        combat_model: "combat_humanoid.anb".into(),
        overlay: "humanoid_overlay.anb".into(),
        ..AppearanceTrees::default()
    }
}

fn wield(tree: &str, overlay: &str) -> WieldTrees {
    WieldTrees {
        tree: tree.into(),
        overlay: overlay.into(),
    }
}

/// 0x006A58BE..0x006A58EB: 3 and 5 the main hand, 4 and 6 the off hand, any other id (the refresh's 0) both.
#[test]
fn update_weapon_trees_0x006a56b0_event_hand() {
    use crate::world::creature::drawn_weapons::event_hand;
    assert_eq!(event_hand(3), DrawnHand::Main);
    assert_eq!(event_hand(5), DrawnHand::Main);
    assert_eq!(event_hand(4), DrawnHand::Off);
    assert_eq!(event_hand(6), DrawnHand::Off);
    for other in [0, 1, 2, 7, -1] {
        assert_eq!(event_hand(other), DrawnHand::Both);
    }
}

/// 0x006A5917 and 0x006A5945: a draw sets the hands' byte to 1 and a sheathe to 0, whatever the trees; both hands
/// for `Both`.
#[test]
fn update_weapon_trees_0x006a56b0_sets_the_drawn_bytes() {
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    crate::world::creature::drawn_weapons::update_weapon_trees(w.creature_data_mut(c), true, DrawnHand::Both);
    assert!(w.creature_data(c).combat.main_hand_drawn() && w.creature_data(c).combat.off_hand_drawn());
    crate::world::creature::drawn_weapons::update_weapon_trees(w.creature_data_mut(c), false, DrawnHand::Off);
    assert!(w.creature_data(c).combat.main_hand_drawn() && !w.creature_data(c).combat.off_hand_drawn());
    crate::world::creature::drawn_weapons::update_weapon_trees(w.creature_data_mut(c), false, DrawnHand::Both);
    assert!(!w.creature_data(c).combat.main_hand_drawn() && !w.creature_data(c).combat.off_hand_drawn());
}

/// 0x006A592B then 0x006A5969: at a draw the wield tree goes in front of CombatModelTree, the wield overlay in
/// front of OverlayTree; the ModelTree is not moved.
#[test]
fn update_weapon_trees_0x006a56b0_draw_moves_the_wield_trees_in_front() {
    let mut set = set_of(&["humanoid", "combat_humanoid", "humanoid_overlay", "WS", "WSOverlay"]);
    set.update_weapon_trees(true, &humanoid(), &wield("WS.anb", "WSOverlay.anb"));
    assert_eq!(
        names(&set),
        ["humanoid", "WS", "combat_humanoid", "WSOverlay", "humanoid_overlay"]
    );
}

/// 0x006A5959 then 0x006A5969: at a sheathe CombatModelTree goes in front of the wield tree, OverlayTree in front
/// of the wield overlay.
#[test]
fn update_weapon_trees_0x006a56b0_sheathe_moves_the_appearance_trees_in_front() {
    let mut set = set_of(&["humanoid", "WS", "combat_humanoid", "WSOverlay", "humanoid_overlay"]);
    set.update_weapon_trees(false, &humanoid(), &wield("WS.anb", "WSOverlay.anb"));
    assert_eq!(
        names(&set),
        ["humanoid", "combat_humanoid", "WS", "humanoid_overlay", "WSOverlay"]
    );
}

/// `MoveTreeBefore` (0x00A60980): a tree already in front, a tree the set lacks, or an empty wield name moves
/// nothing.
#[test]
fn update_weapon_trees_0x006a56b0_moves_nothing_already_in_place_or_missing() {
    let order = ["humanoid", "WS", "combat_humanoid", "WSOverlay", "humanoid_overlay"];
    let mut set = set_of(&order);
    set.update_weapon_trees(true, &humanoid(), &wield("WS.anb", "WSOverlay.anb"));
    assert_eq!(names(&set), order);
    let order = ["humanoid", "combat_humanoid", "humanoid_overlay", "WS"];
    let mut set = set_of(&order);
    set.update_weapon_trees(true, &humanoid(), &wield("", ""));
    set.update_weapon_trees(false, &humanoid(), &wield("", ""));
    set.update_weapon_trees(true, &humanoid(), &wield("TW.anb", "TWOverlay.anb"));
    assert_eq!(names(&set), order);
}

/// The weapon set records' trees (+4, +0x20): OW, WS, TW, DW, and the none record's (-1) empty names.
#[test]
fn update_weapon_trees_0x006a56b0_record_trees() {
    for (id, tree) in [(0, "OW"), (1, "WS"), (2, "TW"), (3, "DW")] {
        let want = wield(&format!("{tree}.anb"), &format!("{tree}Overlay.anb"));
        assert_eq!(WieldTrees::of(WeaponSet::of_id(id), None), want);
    }
    assert_eq!(WieldTrees::of(WeaponSet::of_id(-1), None), wield("", ""));
}

/// 0x006A57C7 and 0x006A5894: each empty record name takes the item's own column, by itself, where that is not
/// empty; a record that names its trees keeps them.
#[test]
fn update_weapon_trees_0x006a56b0_item_fills_each_empty_name() {
    let item = |tree: &str, overlay: &str| WieldModel {
        tree: tree.into(),
        overlay: overlay.into(),
        equippable_slots: 0,
    };
    assert_eq!(
        WieldTrees::of(WeaponSet::of_id(-1), Some(&item("", "X.anb"))),
        wield("", "X.anb")
    );
    assert_eq!(
        WieldTrees::of(WeaponSet::of_id(-1), Some(&item("Y.anb", ""))),
        wield("Y.anb", "")
    );
    assert_eq!(
        WieldTrees::of(WeaponSet::of_id(1), Some(&item("Y.anb", "X.anb"))),
        wield("WS.anb", "WSOverlay.anb")
    );
    // Read from bitm_base (table 6) by the item's base row.
    let mut d = TableRows::default();
    put(&mut d, TABLE_ITEMS, 9, "WieldModel", "Mace.anb");
    put(&mut d, TABLE_ITEMS, 9, "WieldModelOverlay", "MaceOverlay.anb");
    assert_eq!(
        WieldTrees::of(WeaponSet::of_id(-1), Some(&WieldModel::of(&d, 9))),
        wield("Mace.anb", "MaceOverlay.anb")
    );
}

/// +0x28 and +0x44: the appearance's CombatModelTree and OverlayTree of its apr_base row are the trees moved, not
/// its ModelTree.
#[test]
fn update_weapon_trees_0x006a56b0_moves_the_rows_combat_and_overlay_trees() {
    let mut d = TableRows::default();
    put(&mut d, TABLE_APPEARANCE, 4, "ModelTree", "body.anb");
    put(&mut d, TABLE_APPEARANCE, 4, "CombatModelTree", "fight.anb");
    put(&mut d, TABLE_APPEARANCE, 4, "OverlayTree", "layer.anb");
    let a = AppearanceTrees::of(&d, 4);
    let mut set = set_of(&["body", "fight", "layer", "OW", "OWOverlay"]);
    set.update_weapon_trees(true, &a, &wield("OW.anb", "OWOverlay.anb"));
    assert_eq!(names(&set), ["body", "OW", "fight", "OWOverlay", "layer"]);
}

/// 0x006A58D0..0x006A58DF (the event's hand: 3 and 5 the main, 4 and 6 the off, any other both), 0x006A590D (the
/// byte set before the trees move), and the order a draw asks the set to move its trees in: an event is a draw at 3
/// and 4.
#[test]
fn update_weapon_trees_sets_the_hands_and_asks_for_the_move_0x006a590d() {
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let orders = |w: &mut World| std::mem::take(&mut w.creature_data_mut(c).tree_orders);
    crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), 3);
    assert!(w.creature_data(c).combat.main_hand_drawn() && !w.creature_data(c).combat.off_hand_drawn());
    assert_eq!(orders(&mut w), [TreeOrder::WeaponTrees { equip: true }]);
    crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), 4);
    crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), 5);
    assert!(!w.creature_data(c).combat.main_hand_drawn() && w.creature_data(c).combat.off_hand_drawn());
    assert_eq!(
        orders(&mut w),
        [
            TreeOrder::WeaponTrees { equip: true },
            TreeOrder::WeaponTrees { equip: false }
        ]
    );
    crate::world::creature::drawn_weapons::update_weapon_trees(w.creature_data_mut(c), false, DrawnHand::Both);
    assert!(!w.creature_data(c).combat.off_hand_drawn());
    assert_eq!(orders(&mut w), [TreeOrder::WeaponTrees { equip: false }]);
}

/// A creature with the weapon set record and drawn hands given, and its tree orders cleared.
fn armed(record: i32, main: bool, off: bool) -> (World, u32) {
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    w.creature_data_mut(c)
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(record));
    w.creature_data_mut(c).combat.set_weapons_drawn(main, DrawnHand::Main);
    w.creature_data_mut(c).combat.set_weapons_drawn(off, DrawnHand::Off);
    w.creature_data_mut(c).tree_orders.clear();
    (w, c)
}

/// `RefreshWieldedWeapons` (0x006A6640) after an item changes: drawn weapons and a slot outside the hands raise
/// EquipR then EquipL (0x006A6669, 0x006A6672): both hands drawn, two draws of the trees.
#[test]
fn refresh_wielded_weapons_0x006a6640_redraws_for_a_slot_outside_the_hands() {
    for slot in [2, 3, 4, 10] {
        let (mut w, c) = armed(1, true, true);
        crate::world::creature::drawn_weapons::refresh_wielded_weapons(w.creature_data_mut(c), slot);
        assert!(w.creature_data(c).combat.main_hand_drawn() && w.creature_data(c).combat.off_hand_drawn());
        assert_eq!(
            w.creature_data(c).tree_orders,
            [
                TreeOrder::WeaponTrees { equip: true },
                TreeOrder::WeaponTrees { equip: true }
            ]
        );
    }
}

/// 0x006A6654, 0x006A6659 -> 0x006A6685: drawn weapons and a hand's slot (0 or 1) sheathe both hands, one sheathe
/// of the trees.
#[test]
fn refresh_wielded_weapons_0x006a6640_sheathes_for_a_hand_slot() {
    for slot in [0, 1] {
        let (mut w, c) = armed(1, true, true);
        crate::world::creature::drawn_weapons::refresh_wielded_weapons(w.creature_data_mut(c), slot);
        assert!(!w.creature_data(c).combat.main_hand_drawn() && !w.creature_data(c).combat.off_hand_drawn());
        assert_eq!(
            w.creature_data(c).tree_orders,
            [TreeOrder::WeaponTrees { equip: false }]
        );
    }
}

/// 0x006A6663: weapons not drawn sheathe both hands for any slot, a hand drawn alone under WS (1) or DW (3)
/// included.
#[test]
fn refresh_wielded_weapons_0x006a6640_sheathes_when_not_drawn() {
    for record in [1, 3] {
        for slot in [0, 1, 4] {
            let (mut w, c) = armed(record, true, false);
            crate::world::creature::drawn_weapons::refresh_wielded_weapons(w.creature_data_mut(c), slot);
            assert!(!w.creature_data(c).combat.main_hand_drawn() && !w.creature_data(c).combat.off_hand_drawn());
            assert_eq!(
                w.creature_data(c).tree_orders,
                [TreeOrder::WeaponTrees { equip: false }]
            );
        }
    }
    let (mut w, c) = armed(-1, false, false);
    crate::world::creature::drawn_weapons::refresh_wielded_weapons(w.creature_data_mut(c), 4);
    assert_eq!(
        w.creature_data(c).tree_orders,
        [TreeOrder::WeaponTrees { equip: false }]
    );
}

/// 0x006A6649: drawn is judged by the record as the item change left it: the main hand alone is drawn for OW (0)
/// and TW (2), so the hands are drawn again, but not for WS (1), so they are sheathed.
#[test]
fn refresh_wielded_weapons_0x006a6640_judges_drawn_by_the_record_now() {
    for record in [0, 2] {
        let (mut w, c) = armed(record, true, false);
        crate::world::creature::drawn_weapons::refresh_wielded_weapons(w.creature_data_mut(c), 4);
        assert!(w.creature_data(c).combat.main_hand_drawn() && w.creature_data(c).combat.off_hand_drawn());
    }
    let (mut w, c) = armed(1, true, false);
    crate::world::creature::drawn_weapons::refresh_wielded_weapons(w.creature_data_mut(c), 4);
    assert!(!w.creature_data(c).combat.main_hand_drawn());
}

/// An item's bitm_base wield cells, as plain values.
fn item_wield(tree: &str, overlay: &str, equippable_slots: i32) -> WieldModel {
    WieldModel {
        tree: tree.into(),
        overlay: overlay.into(),
        equippable_slots,
    }
}

/// 0x006B790E: a creature that is no humanoid gets nothing, whatever the item's rows name, bit 0x10 or not.
#[test]
fn apply_wield_model_trees_not_a_humanoid_does_nothing_0x006b790e() {
    for slots in [0, 3, 0x10, 0x13] {
        assert_eq!(
            apply_wield_model_trees(false, &item_wield("W.anb", "WO.anb", slots)),
            WieldApplied::default()
        );
    }
}

/// 0x006B7947: the WieldModel tree is applied first where it has a name; an empty one applies nothing for it.
#[test]
fn apply_wield_model_trees_applies_the_wield_model_where_named_0x006b7947() {
    assert_eq!(
        apply_wield_model_trees(true, &item_wield("W.anb", "", 3)).trees,
        ["W.anb"]
    );
    assert_eq!(
        apply_wield_model_trees(true, &item_wield("", "WO.anb", 3)).trees,
        ["WO.anb"]
    );
    assert_eq!(
        apply_wield_model_trees(true, &item_wield("", "", 3)),
        WieldApplied::default()
    );
}

/// 0x006B79BB: EquippableSlots bit 0x10 asks the body overlay's slot 0 (`SetBodyOverlayWeightSlot0`) and skips the
/// WieldModelOverlay tree though it is named; the WieldModel tree is still applied before it.
#[test]
fn apply_wield_model_trees_bit_0x10_asks_the_overlay_not_its_tree_0x006b79bb() {
    for slots in [0x10, 0x13, 0x1F] {
        let applied = apply_wield_model_trees(true, &item_wield("W.anb", "WO.anb", slots));
        assert_eq!(applied.trees, ["W.anb"]);
        assert!(applied.ask_body_overlay);
    }
    let applied = apply_wield_model_trees(true, &item_wield("", "", 0x10));
    assert!(applied.trees.is_empty() && applied.ask_body_overlay);
}

/// 0x006B79C2: the ask's blend is the float at 0x00B0F26C, 0.05, and it is what the overlay's asks take a wield ask
/// at.
#[test]
fn apply_wield_model_trees_asks_the_overlay_at_its_blend_0x006b79c2() {
    use crate::animation::body_overlay::BLEND;
    use crate::animation::body_overlay::{OverlayAsks, Step};
    assert_eq!(BLEND, 0.05);
    let mut asks = OverlayAsks::default();
    assert_eq!(
        asks.ask(0.2, 0.0, false, true),
        Step::Make {
            weight: 0.2,
            blend: BLEND
        }
    );
}

/// 0x006B79D5: without bit 0x10, the WieldModelOverlay tree follows the WieldModel tree where named, and no overlay
/// is asked.
#[test]
fn apply_wield_model_trees_without_bit_0x10_applies_the_overlay_tree_0x006b79d5() {
    for slots in [0, 1, 3, 0x0F, 0x20] {
        let applied = apply_wield_model_trees(true, &item_wield("W.anb", "WO.anb", slots));
        assert_eq!(applied.trees, ["W.anb", "WO.anb"]);
        assert!(!applied.ask_body_overlay);
    }
    let d = data();
    let staff = apply_wield_model_trees(true, &WieldModel::of(&d, STAFF));
    assert_eq!(staff.trees, ["Staff.anb", "StaffOverlay.anb"]);
    // A sword names no tree: nothing.
    assert_eq!(
        apply_wield_model_trees(true, &WieldModel::of(&d, SWORD)),
        WieldApplied::default()
    );
}

/// 0x006B79AE: EquippableSlots is zeroed before it is read, so an item without the cell reads 0: the overlay tree
/// applies.
#[test]
fn apply_wield_model_trees_missing_slots_read_as_zero_0x006b79ae() {
    let mut d = TableRows::default();
    put(&mut d, 6, 40, "WieldModel", "W.anb");
    put(&mut d, 6, 40, "WieldModelOverlay", "WO.anb");
    let item = WieldModel::of(&d, 40);
    assert_eq!(item.equippable_slots, 0);
    let applied = apply_wield_model_trees(true, &item);
    assert_eq!(applied.trees, ["W.anb", "WO.anb"]);
    assert!(!applied.ask_body_overlay);
}

/// 0x006B7950 and 0x006B79DA with the kind: applied at an equip (kind 0) and taken out at an unequip (kind 2), so
/// the wielded item's trees are in the list while it is held and not after.
#[test]
fn apply_wield_model_trees_apply_and_remove_0x006b7959() {
    let d = data();
    let a = AppearanceTrees::of(&d, HUMAN);
    let staff = WieldModel::of(&d, STAFF);
    let mut set = TreeSet::for_appearance(&a, false, &none);
    for tree in apply_wield_model_trees(true, &staff).trees {
        set.apply(APPLY, &tree, None);
    }
    assert!(names(&set).ends_with(&["Staff", "StaffOverlay"]));
    for tree in apply_wield_model_trees(true, &staff).trees {
        set.apply(REMOVE, &tree, None);
    }
    assert!(!names(&set).contains(&"Staff") && !names(&set).contains(&"StaffOverlay"));
}

/// 0x006B8D7B: a creature that is no humanoid moves no tree, whatever the records.
#[test]
fn refresh_weapon_style_trees_not_a_humanoid_moves_nothing_0x006b8d7b() {
    for (stored, chosen) in [(0, 3), (-1, 1), (2, -1), (1, 1)] {
        assert!(refresh_weapon_style_trees(false, WeaponSet::of_id(stored), WeaponSet::of_id(chosen)).is_empty());
    }
}

/// 0x006B8D7B at an equip: the record and style a creature that is no humanoid holds stay, and no tree is moved.
#[test]
fn refresh_weapon_style_trees_not_a_humanoid_keeps_its_record_0x006b8d7b() {
    let d = d_with_swords(data());
    let mut w = World::default();
    let (c, sword) = wearer(&mut w, LONGSWORD, 99);
    w.creature_data_mut(c)
        .combat
        .set_weapon_set(crate::game::combat::combat_data::WeaponSet::of_id(2));
    assert!(equip(&mut w, &d, c, sword, 0));
    assert_eq!(Some(&w.creature_data(c).combat.weapon_set().id()), Some(&2));
    assert_eq!(w.creature_data(c).combat.weapon_style().number(), 3);
    assert!(
        !w.creature_data(c)
            .tree_orders
            .iter()
            .any(|t| matches!(t, TreeOrder::Apply { .. }))
    );
}

/// 0x006B8DC0: the chosen record being the stored one moves no tree.
#[test]
fn refresh_weapon_style_trees_same_record_moves_nothing_0x006b8dc0() {
    for record in -1..=3 {
        assert!(refresh_weapon_style_trees(true, WeaponSet::of_id(record), WeaponSet::of_id(record)).is_empty());
    }
}

/// 0x006B8DD9 (`SetWeaponSetRecord` 0x007C3600): a changed record is stored with its style, OW 1 and TW 3.
#[test]
fn refresh_weapon_style_trees_stores_the_chosen_record_and_style_0x006b8dd9() {
    let d = d_with_swords(data());
    for (base, record, style) in [(LONGSWORD, 0, 1), (GREATSWORD, 2, 3)] {
        let mut w = World::default();
        let (c, item) = wearer(&mut w, base, HUMAN);
        assert!(equip(&mut w, &d, c, item, 0));
        assert_eq!(Some(&w.creature_data(c).combat.weapon_set().id()), Some(&record));
        assert_eq!(w.creature_data(c).combat.weapon_style().number(), style);
    }
}

/// 0x006B8DE9, 0x006B8DF9, 0x006B8E09, 0x006B8E19: the stored record's tree and overlay removed (kind 2), then the
/// chosen record's tree and overlay applied (kind 0), in that order.
#[test]
fn refresh_weapon_style_trees_removes_old_then_applies_new_0x006b8de9() {
    let (old, new) = (weapon_set_trees(0), weapon_set_trees(3));
    assert_eq!(
        refresh_weapon_style_trees(true, WeaponSet::of_id(0), WeaponSet::of_id(3)),
        [(REMOVE, old.0), (REMOVE, old.1), (APPLY, new.0), (APPLY, new.1)]
    );
    let (old, new) = (weapon_set_trees(2), weapon_set_trees(1));
    assert_eq!(
        refresh_weapon_style_trees(true, WeaponSet::of_id(2), WeaponSet::of_id(1)),
        [(REMOVE, old.0), (REMOVE, old.1), (APPLY, new.0), (APPLY, new.1)]
    );
}

/// 0x006B5B3E: the none record's empty names move nothing, so to or from it only the other record's trees move.
#[test]
fn refresh_weapon_style_trees_the_none_record_moves_nothing_0x006b5b3e() {
    let ws = weapon_set_trees(1);
    assert_eq!(
        refresh_weapon_style_trees(true, WeaponSet::of_id(-1), WeaponSet::of_id(1)),
        [(APPLY, ws.0), (APPLY, ws.1)]
    );
    let tw = weapon_set_trees(2);
    assert_eq!(
        refresh_weapon_style_trees(true, WeaponSet::of_id(2), WeaponSet::of_id(-1)),
        [(REMOVE, tw.0), (REMOVE, tw.1)]
    );
}

/// The bitm_base rows the weapon-style tests equip: a one-handed sword with a WieldModel and a two-handed one.
fn d_with_swords(mut d: TableRows) -> TableRows {
    put(&mut d, 6, LONGSWORD, "Type", "2");
    put(&mut d, 6, LONGSWORD, "EquippableSlots", "3");
    put(&mut d, 6, LONGSWORD, "WieldModel", "Sword.anb");
    put(&mut d, 6, GREATSWORD, "Type", "2");
    put(&mut d, 6, GREATSWORD, "EquippableSlots", "1");
    d
}

const LONGSWORD: i32 = 31;

const GREATSWORD: i32 = 32;

/// 0x006C1808 then 0x006C1812: at an equip the style's trees move before the item's wield trees, from the record
/// stored before the equip: a first sword applies OW, a second in the off hand removes OW and applies DW.
#[test]
fn on_item_equipped_moves_the_style_trees_first_0x006c1808() {
    let d = d_with_swords(data());
    let mut w = World::default();
    let (c, first) = wearer(&mut w, LONGSWORD, HUMAN);
    let module = w.module();
    let second = w.add(ObjectType::Item, "j", "j", module, Vec3::ZERO);
    let mut item = crate::game::items::ItemData::of(&crate::game::items::ItemTemplate {
        base_item: LONGSWORD,
        stack: 1,
        ..Default::default()
    });
    item.owner = c;
    w.insert_part(second, item);
    let orders = |w: &mut World| std::mem::take(&mut w.creature_data_mut(c).tree_orders);
    let apply = |kind, name: &str| TreeOrder::Apply {
        kind,
        name: name.into(),
    };
    let (ow, dw) = (weapon_set_trees(0), weapon_set_trees(3));
    assert!(equip(&mut w, &d, c, first, 0));
    assert_eq!(
        orders(&mut w)[..3],
        [apply(APPLY, ow.0), apply(APPLY, ow.1), apply(APPLY, "Sword.anb")]
    );
    assert!(equip(&mut w, &d, c, second, 1));
    assert_eq!(
        orders(&mut w)[..5],
        [
            apply(REMOVE, ow.0),
            apply(REMOVE, ow.1),
            apply(APPLY, dw.0),
            apply(APPLY, dw.1),
            apply(APPLY, "Sword.anb")
        ]
    );
    assert_eq!(w.creature_data(c).combat.weapon_set().id(), 3);
}

/// 0x006B8F09, 0x006B8F5E: the main hand item's bitm_base WieldModel first, then its WieldModelOverlay.
#[test]
fn add_weapon_animation_trees_0x006b8e70_the_item_s_wield_model_then_its_overlay() {
    let mut d = TableRows::default();
    put(&mut d, 6, 5, "WieldModelOverlay", "b_overlay.anb");
    put(&mut d, 6, 5, "WieldModel", "a_tree.anb");
    let item = WieldModel::of(&d, 5);
    assert_eq!(
        add_weapon_animation_trees(WeaponSet::of_id(-1), Some(&item)),
        ["a_tree.anb", "b_overlay.anb"]
    );
}

/// 0x006B8F0E, 0x006B8F63: an empty cell is not applied, and the item's other tree still is.
#[test]
fn add_weapon_animation_trees_0x006b8e70_an_empty_item_cell_is_skipped() {
    let d = data();
    let chest = WieldModel::of(&d, CHEST);
    assert_eq!(
        add_weapon_animation_trees(WeaponSet::of_id(-1), Some(&chest)),
        ["ArmourOverlay.anb"]
    );
    let mut d = TableRows::default();
    put(&mut d, 6, 5, "WieldModel", "a_tree.anb");
    let only_tree = WieldModel::of(&d, 5);
    assert_eq!(
        add_weapon_animation_trees(WeaponSet::of_id(-1), Some(&only_tree)),
        ["a_tree.anb"]
    );
    let sword = WieldModel::of(&data(), SWORD);
    assert!(add_weapon_animation_trees(WeaponSet::of_id(-1), Some(&sword)).is_empty());
}

/// 0x006B8ECC: with nothing in the main hand the item's trees are skipped, and the record's are still applied.
#[test]
fn add_weapon_animation_trees_0x006b8e70_an_empty_hand_still_gives_the_record_s_trees() {
    assert_eq!(
        add_weapon_animation_trees(WeaponSet::of_id(1), None),
        ["WS.anb", "WSOverlay.anb"]
    );
    assert!(add_weapon_animation_trees(WeaponSet::of_id(-1), None).is_empty());
}

/// 0x006B8FC0, 0x006B8FF9: after the item's trees, the record's tree (+4) and then its overlay tree (+0x20); the
/// none record's empty names apply to nothing (0x006B5B3E).
#[test]
fn add_weapon_animation_trees_0x006b8e70_the_record_s_trees_follow_the_item_s() {
    let staff = WieldModel::of(&data(), STAFF);
    for record in 0..4 {
        let (tree, overlay) = weapon_set_trees(record);
        assert_eq!(
            add_weapon_animation_trees(WeaponSet::of_id(record), Some(&staff)),
            ["Staff.anb", "StaffOverlay.anb", tree, overlay]
        );
    }
    assert_eq!(
        add_weapon_animation_trees(WeaponSet::of_id(-1), Some(&staff)),
        ["Staff.anb", "StaffOverlay.anb"]
    );
}

/// 0x006B8F22, 0x006B8F77, 0x006B8FC4, 0x006B8FFD: every tree goes to `ApplyAnimationTree` with the caller's kind,
/// so kind 0 adds them all to the set in order, and kind 2 removes them all.
#[test]
fn add_weapon_animation_trees_0x006b8e70_each_tree_is_applied_with_the_caller_s_kind() {
    let staff = WieldModel::of(&data(), STAFF);
    let trees = add_weapon_animation_trees(WeaponSet::of_id(1), Some(&staff));
    let mut set = TreeSet::default();
    for tree in &trees {
        set.apply(APPLY, tree, None);
    }
    assert_eq!(names(&set), ["Staff", "StaffOverlay", "WS", "WSOverlay"]);
    for tree in &trees {
        set.apply(REMOVE, tree, None);
    }
    assert!(names(&set).is_empty());
}

/// 0x006BDC70: `BuildModel` calls this with kind 0, so a built model holds the item's trees in front of the
/// record's.
#[test]
fn add_weapon_animation_trees_0x006b8e70_build_model_adds_them() {
    let d = data();
    let a = AppearanceTrees::of(&d, HUMAN);
    let staff = WieldModel::of(&d, STAFF);
    let set = built_trees(&a, false, &none, false, &[], WeaponSet::of_id(1), Some(&staff));
    let n = names(&set);
    let at = |t: &str| n.iter().position(|x| *x == t).unwrap();
    assert!(at("Staff") < at("WS"));
    assert!(at("StaffOverlay") < at("WSOverlay"));
}

/// `ChooseWeaponSetRecord` (0x007C3500): a two-handed Type 2 main hand is TW, the off hand never read (0x007C3567);
/// a one-handed one is OW with nothing in the off hand (0x007C35DE), WS with a Type 3 off hand, a shield
/// (0x007C35B3), DW with a Type 2 off hand, its two-handedness not asked (0x007C35CB), and the none record with any
/// other off hand (0x007C35C9); an empty main hand, or one whose Type is not 2, is the none record whatever the off
/// hand (0x007C3544, 0x007C3554).
#[test]
fn choose_weapon_set_record_0x007c3500_reads_the_hands_types() {
    for off in [
        None,
        Some((3, false)),
        Some((2, false)),
        Some((2, true)),
        Some((9, false)),
    ] {
        assert_eq!(choose_weapon_set_record(Some((2, true)), off), 2, "{off:?}");
    }
    let one_handed = [
        (None, 0),
        (Some((3, false)), 1),
        (Some((3, true)), 1),
        (Some((2, false)), 3),
        (Some((2, true)), 3),
    ];
    for (off, record) in one_handed {
        assert_eq!(choose_weapon_set_record(Some((2, false)), off), record, "{off:?}");
    }
    for t in [0, 1, 4, 5, 6, 7] {
        assert_eq!(choose_weapon_set_record(Some((2, false)), Some((t, false))), -1, "{t}");
    }
    for off in [None, Some((3, false)), Some((2, false))] {
        assert_eq!(choose_weapon_set_record(None, off), -1, "{off:?}");
        for t in [0, 3, 5, 6] {
            assert_eq!(choose_weapon_set_record(Some((t, true)), off), -1, "{t} {off:?}");
            assert_eq!(choose_weapon_set_record(Some((t, false)), off), -1, "{t} {off:?}");
        }
    }
}

/// The record's +4 and +0x20 (the copies at 0x007C3519 to 0x007C3584 and `StringPairEntry::operator=` 0x0069F7E0):
/// each choice carries its record's tree and overlay tree, the none record's two empty names.
#[test]
fn choose_weapon_set_record_0x007c3500_each_record_names_its_trees() {
    let trees = |main, off| weapon_set_trees(choose_weapon_set_record(main, off));
    assert_eq!(trees(Some((2, true)), None), ("TW.anb", "TWOverlay.anb"));
    assert_eq!(trees(Some((2, false)), None), ("OW.anb", "OWOverlay.anb"));
    assert_eq!(trees(Some((2, false)), Some((3, false))), ("WS.anb", "WSOverlay.anb"));
    assert_eq!(trees(Some((2, false)), Some((2, false))), ("DW.anb", "DWOverlay.anb"));
    assert_eq!(trees(None, None), ("", ""));
}

/// An EquipItem script command (392) run over the cells: what it leaves in the wearer's queue of tree orders.
fn equip(w: &mut World, d: &TableRows, creature: u32, item: u32, slot: i32) -> bool {
    use crate::scripting::{
        machine::{Machine, Op, Script},
        value::Value,
    };
    use std::sync::Arc;
    let args = [
        Value::Object(creature),
        Value::Object(item),
        Value::Int(slot),
        Value::Int(-1),
    ];
    let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
    ops.push(Op::Action {
        command: EQUIP_ITEM,
        args: 4,
    });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = creature;
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = Some(d);
    machine.run(&script, &mut f).unwrap();
    machine.stack().last() == Some(&Value::Int(1))
}

fn wearer(w: &mut World, base_item: i32, appearance: i32) -> (u32, u32) {
    use crate::game::items::{ItemData, ItemTemplate};
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    w.model_state_mut(c).unwrap().appearance = appearance;
    let item = w.add(ObjectType::Item, "i", "i", module, Vec3::ZERO);
    let mut data = ItemData::of(&ItemTemplate {
        base_item,
        stack: 1,
        ..Default::default()
    });
    data.owner = c;
    w.insert_part(item, data);
    (c, item)
}

/// 0x006C16E0 (`OnItemEquipped`: 0x006C1808 `RefreshWeaponStyleTrees`, 0x006C1812 `ApplyWieldModelTrees(item, 0)`,
/// 0x006C1850 `RefreshWieldedWeapons`): a staff put in the main hand of a humanoid asks its WieldModel and overlay
/// trees applied (kind 0), then the refresh sheathes (the trees' move of `UpdateWeaponTrees(0, 0)`); the same item
/// taken off asks them removed (kind 2).
#[test]
fn on_item_equipped_applies_the_wield_trees_0x006c1812() {
    use crate::scripting::{
        machine::{Machine, Op, Script},
        value::Value,
    };

    let mut d = data();
    put(&mut d, 6, STAFF, "Type", "5");
    let mut w = World::default();
    let (c, staff) = wearer(&mut w, STAFF, HUMAN);
    let orders = |w: &mut World| std::mem::take(&mut w.creature_data_mut(c).tree_orders);
    assert!(equip(&mut w, &d, c, staff, 0));
    let apply = |kind, name: &str| TreeOrder::Apply {
        kind,
        name: name.into(),
    };
    assert_eq!(
        orders(&mut w),
        [
            apply(0, "Staff.anb"),
            apply(0, "StaffOverlay.anb"),
            TreeOrder::WeaponTrees { equip: false }
        ]
    );
    // Taken off (UnequipItem, 393): `OnItemUnequipped` 0x006C1A95 asks them removed.
    let ops = vec![
        Op::Const(Value::Object(staff)),
        Op::Const(Value::Object(c)),
        Op::Action {
            command: UNEQUIP_ITEM,
            args: 2,
        },
        Op::Retn,
    ];
    let script = std::sync::Arc::new(Script::assemble("test", ops));
    let mut machine = Machine::default();
    machine.caller = c;
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&d);
    machine.run(&script, &mut f).unwrap();
    assert_eq!(
        orders(&mut w),
        [
            apply(2, "Staff.anb"),
            apply(2, "StaffOverlay.anb"),
            TreeOrder::WeaponTrees { equip: false }
        ]
    );
}

/// 0x006B79C0 at an equip: an item with EquippableSlots bit 0x10 asks the body overlay's slot 0 and applies no
/// overlay tree; a creature that is not a humanoid (0x006B790E) asks and applies nothing.
#[test]
fn on_item_equipped_asks_the_body_overlay_for_bit_0x10_0x006b79c0() {
    let d = data();
    let mut w = World::default();
    let (c, chest) = wearer(&mut w, CHEST, HUMAN);
    assert!(equip(&mut w, &d, c, chest, 4));
    assert!(w.creature_data(c).wield_overlay_ask);
    assert!(
        !w.creature_data(c)
            .tree_orders
            .iter()
            .any(|t| matches!(t, TreeOrder::Apply { name, .. } if name == "ArmourOverlay.anb"))
    );
    // A creature whose appearance row is no humanoid's (no combat_humanoid tree there).
    let mut w = World::default();
    let (c, chest) = wearer(&mut w, CHEST, 99);
    assert!(equip(&mut w, &d, c, chest, 4));
    assert!(!w.creature_data(c).wield_overlay_ask);
    assert!(
        !w.creature_data(c)
            .tree_orders
            .iter()
            .any(|t| matches!(t, TreeOrder::Apply { .. }))
    );
}

/// #444, 0x006AAC00 (`OnEquipAnimationEvent`: events 3 to 6 alone reach `HandleEquipAnimationEvent`): a staff's
/// draw (row 108, EquipR at 0.2 s, BlendStart 11 at 0.23 s) leaves the main hand drawn; the clip's other events
/// move no hand and no tree.
#[test]
fn only_the_equip_events_move_the_hands_0x006aac00() {
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), 3);
    let orders = w.creature_data(c).tree_orders.clone();
    for id in [0, 1, 2, 7, 11, 13] {
        crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), id);
    }
    assert!(w.creature_data(c).combat.main_hand_drawn());
    assert_eq!(w.creature_data(c).tree_orders, orders);
}

/// 0x006AAC04, 0x006AAC07: each of 3 EquipR, 4 EquipL, 5 UnequipR, 6 UnequipL moves its own hand, drawn at an Equip
/// and sheathed at an Unequip, and asks one move of the trees (a draw for 3 and 4, a sheathe for 5 and 6).
#[test]
fn on_equip_animation_event_0x006aac00_moves_the_events_hand() {
    for (id, main, drawn) in [(3, true, true), (4, false, true), (5, true, false), (6, false, false)] {
        let (mut w, c) = armed(1, !drawn, !drawn);
        crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), id);
        assert_eq!(
            if main {
                w.creature_data(c).combat.main_hand_drawn()
            } else {
                w.creature_data(c).combat.off_hand_drawn()
            },
            drawn,
            "event {id}: its hand"
        );
        assert_eq!(
            if main {
                w.creature_data(c).combat.off_hand_drawn()
            } else {
                w.creature_data(c).combat.main_hand_drawn()
            },
            !drawn,
            "event {id}: the other hand untouched"
        );
        assert_eq!(
            w.creature_data(c).tree_orders,
            [TreeOrder::WeaponTrees { equip: drawn }]
        );
    }
}

/// Each event alone, in the clip's order: a sword and shield's draw (EquipL, EquipR) leaves both hands drawn, its
/// sheathe (UnequipR, UnequipL) both sheathed, one move of the trees per event.
#[test]
fn on_equip_animation_event_0x006aac00_each_event_in_order() {
    let (mut w, c) = armed(1, false, false);
    crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), 4);
    assert!(!w.creature_data(c).combat.weapons_drawn(), "WS asks for both hands");
    crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), 3);
    assert!(w.creature_data(c).combat.weapons_drawn());
    crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), 5);
    assert!(!w.creature_data(c).combat.main_hand_drawn() && w.creature_data(c).combat.off_hand_drawn());
    crate::world::creature::drawn_weapons::equip_animation_event(w.creature_data_mut(c), 6);
    assert!(!w.creature_data(c).combat.main_hand_drawn() && !w.creature_data(c).combat.off_hand_drawn());
    assert_eq!(
        w.creature_data(c).tree_orders,
        [
            TreeOrder::WeaponTrees { equip: true },
            TreeOrder::WeaponTrees { equip: true },
            TreeOrder::WeaponTrees { equip: false },
            TreeOrder::WeaponTrees { equip: false }
        ]
    );
}

/// A mode's blend tree as `Engine_SetModalAbilityGUI` (0x0071DA90) queues it: a PlayAnimation command
/// (`QueuePlayAnimation` 0x0073D150) of row 0x88 or 0x89 at the front of the queue, static, whose tree change
/// `PlayAnimationStart` (0x00744870) makes sub-action 5 (0x007A2110): the kind is 2 for the off change (0x0071DC07)
/// and `quiet == 0` for the on change (0x0071DC78), so a script's switch-on puts the tree first (1, carried out as
/// the command starts: sub-action 5 linked at the front) and a save load's (quiet) last (0, likewise), and the off
/// comes off when the animation is done (linked at the back).
#[test]
fn set_modal_ability_gui_0x0071da90_queues_a_play_animation_that_carries_the_tree_kind() {
    use crate::game::performing::animation_tree_order;
    const ABILITIES: i32 = 1;
    const MODE: i32 = 17010;
    let mut cells = TableRows::default();
    put(&mut cells, ABILITIES, MODE, "BlendTree", "mode");
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, Vec3::ZERO);
    let mut f = crate::scripting::delivery::functions(&mut w);
    f.game.tables = Some(&cells);
    crate::game::combat::modal::set_modal_ability(&mut f.game, c, MODE, true, false);
    crate::game::combat::modal::set_modal_ability(&mut f.game, c, MODE, false, false);
    crate::game::combat::modal::set_modal_ability(&mut f.game, c, MODE, true, true);
    let queued: Vec<_> = w.orders(c).unwrap().commands.iter().cloned().collect();
    assert!(
        queued
            .iter()
            .all(|command| command.is_static && command.kind == crate::game::commands::PLAY_ANIMATION)
    );
    let order = |at: usize| animation_tree_order(&queued[at]).unwrap();
    // Each is put at the front, so the last asked is the first of the queue.
    let tree = |kind| TreeOrder::Apply {
        kind,
        name: "mode".into(),
    };
    assert_eq!(order(2), (tree(APPLY_FIRST), true));
    assert_eq!(order(0), (tree(APPLY), true));
    assert_eq!(order(1), (tree(REMOVE), false));
    assert_eq!(
        [queued[0].ints[0], queued[1].ints[0], queued[2].ints[0]],
        [0x88, 0x89, 0x88]
    );
}

/// AnimBase::AddTree 0x00A61B10: the name is cut of its `.anb`, `.cub` or `.dlb` (0x00A61B98 on), then
/// `StringList::Contains` 0x004C5B30 (`std::find` with `operator==`, 0x004C53C0) asks for it with case: the same
/// name in another case is added again.
#[test]
fn anim_base_add_tree_0x00a61b10_cuts_the_extension_and_compares_with_case() {
    let mut set = TreeSet::default();
    set.apply(APPLY, "Stance.dlb", None);
    set.apply(APPLY, "Stance.ANB", None);
    assert_eq!(names(&set), ["Stance"]);
    set.apply(APPLY, "stance", None);
    assert_eq!(names(&set), ["Stance", "stance"]);
}
