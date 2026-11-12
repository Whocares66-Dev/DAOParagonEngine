//! The contracts of the animation set's trees at a draw, a sheathe and an equip: `CCCreature::UpdateWeaponTrees` (0x006A56B0),
//! `ApplyWieldModelTrees` (0x006B78D0) and what feeds them (`RefreshWeaponStyleTrees` 0x006B8D40, `AddWeaponAnimationTrees`
//! 0x006B8E70, `BuildModel` 0x006BDC70), through core's public API. The set of trees is one list: a row's clip is the first
//! tree's of the list that has it.

use paragon_core::TreeOrder;
use paragon_core::animation::trees::{
    APPLY, APPLY_FIRST, AppearanceTrees, REMOVE, TreeSet, WIELD_BODY_OVERLAY_BLEND, WieldModel, WieldTrees,
    add_weapon_animation_trees, apply_wield_model_trees, built_trees, choose_weapon_set_record,
    refresh_weapon_style_trees, weapon_set_trees,
};
use paragon_core::script_commands::{EQUIP_ITEM, UNEQUIP_ITEM};
use paragon_core::{Data, DrawnHand, ObjectType, World};
use std::collections::HashMap;

/// A few rows of apr_base (table 2) and bitm_base (table 6), by column, as the exe's `GetString` and `GetInt` read them.
#[derive(Default)]
struct Cells(HashMap<(i32, String, i32), String>);

impl Cells {
    fn put(&mut self, table: i32, row: i32, column: &str, value: &str) {
        self.0.insert((table, column.to_owned(), row), value.to_owned());
    }
}

impl Data for Cells {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        self.0.get(&(table, column.to_owned(), row))?.parse().ok()
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        self.0.get(&(table, column.to_owned(), row)).cloned()
    }
}

const HUMAN: i32 = 15;
const STAFF: i32 = 20;
const CHEST: i32 = 60;
const SWORD: i32 = 30;

fn data() -> Cells {
    let mut d = Cells::default();
    for (column, tree) in [
        ("ModelTree", "humanoid.anb"),
        ("MovementTree", "movement.anb"),
        ("CombatModelTree", "combat_humanoid.anb"),
        ("CombatMoveTree", "combat_movement.anb"),
        ("OverlayTree", "humanoid_overlay.anb"),
    ] {
        d.put(2, HUMAN, column, tree);
    }
    d.put(6, STAFF, "WieldModel", "Staff.anb");
    d.put(6, STAFF, "WieldModelOverlay", "StaffOverlay.anb");
    d.put(6, STAFF, "EquippableSlots", "3");
    d.put(6, CHEST, "WieldModelOverlay", "ArmourOverlay.anb");
    d.put(6, CHEST, "EquippableSlots", "16");
    d.put(6, SWORD, "EquippableSlots", "3");
    d
}

fn none(_: &str) -> bool {
    false
}

/// The names of a list, in order.
fn names(set: &TreeSet) -> Vec<&str> {
    set.names().collect()
}

/// The row's clip as the animation set finds it: a table of (tree, row) -> clip, the first tree of the list that has the row.
fn clip<'a>(set: &TreeSet, has: &'a [(&str, i32, &'a str)], row: i32) -> Option<&'a str> {
    set.ask("", |tree| {
        has.iter()
            .find(|(t, r, _)| t.eq_ignore_ascii_case(tree) && *r == row)
            .map(|(_, _, clip)| *clip)
    })
}

/// 0x006BDC70 (the seven `LoadAppearanceTree` calls 0x006A1470), 0x006B8E70, 0x006A56B0: a model built has the appearance's
/// trees in the columns' order, then the weapon set's and the wielded item's after them, the appearance's CombatModelTree and
/// OverlayTree in front of the wield trees (a sheathe's `UpdateWeaponTrees(0, 0)`).
#[test]
fn build_model_trees_0x006bdc70() {
    let d = data();
    let a = AppearanceTrees::of(&d, HUMAN);
    let staff = WieldModel::of(&d, STAFF);
    // A mage with a staff: no weapon set record (-1), the staff's own WieldModel and overlay.
    let set = built_trees(&a, false, &none, false, &[], -1, Some(&staff));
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
    let set = built_trees(&a, false, &none, false, &[], 1, None);
    assert_eq!(names(&set).last(), Some(&"WSOverlay"));
    assert!(names(&set).contains(&"WS"));
    // A creature whose appearance is not a combat humanoid takes no weapon trees.
    let mut beast = AppearanceTrees::of(&d, HUMAN);
    beast.combat_model = "c_wolf_combat.anb".into();
    let set = built_trees(&beast, false, &none, false, &[], 1, None);
    assert!(!names(&set).contains(&"WS"));
}

/// 0x006A6[1470] `LoadAppearanceTree`: a woman's tree is the `_fem` one where the install has it, in the column's place.
#[test]
fn load_appearance_tree_takes_the_female_tree_0x006a1470() {
    let a = AppearanceTrees::of(&data(), HUMAN);
    let has = |name: &str| name == "movement_fem.anb";
    assert_eq!(names(&TreeSet::for_appearance(&a, true, &has))[1], "movement_fem");
    assert_eq!(names(&TreeSet::for_appearance(&a, false, &has))[1], "movement");
}

/// 0x006A592B and 0x006A5969 (an equip moves the wield trees in front of CombatModelTree and OverlayTree), 0x006A5959 (an
/// unequip moves those in front of the wield trees): for a row both the wield tree and the appearance's CombatModelTree define
/// the clip is by drawn against sheathed, not by the combat trees.
#[test]
fn update_weapon_trees_orders_the_wield_trees_at_a_draw_and_a_sheathe_0x006a56b0() {
    let d = data();
    let a = AppearanceTrees::of(&d, HUMAN);
    let staff = WieldModel::of(&d, STAFF);
    let wield = WieldTrees::of(-1, Some(&staff));
    let clips = [
        ("combat_humanoid", 100, "unarmed_enter"),
        ("Staff", 100, "staff_enter"),
        ("humanoid_overlay", 108, "plain_equip"),
        ("StaffOverlay", 108, "staff_equip"),
    ];
    for combat in [false, true] {
        let mut set = built_trees(&a, false, &none, combat, &[], -1, Some(&staff));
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

/// 0x006A5765, 0x006A5784, 0x006A57C7, 0x006A5832, 0x006A5851, 0x006A5894: the record's wield trees where it has names, else
/// the main hand item's WieldModel and WieldModelOverlay where it has an item with those names, else none.
#[test]
fn update_weapon_trees_picks_the_wield_trees_0x006a5765() {
    let d = data();
    let staff = WieldModel::of(&d, STAFF);
    let sword = WieldModel::of(&d, SWORD);
    assert_eq!(WieldTrees::of(0, Some(&staff)).tree, "OW.anb");
    assert_eq!(WieldTrees::of(0, Some(&staff)).overlay, "OWOverlay.anb");
    assert_eq!(WieldTrees::of(-1, Some(&staff)).tree, "Staff.anb");
    assert_eq!(WieldTrees::of(-1, Some(&staff)).overlay, "StaffOverlay.anb");
    // An item whose cells are empty gives none (0x006A57C7, 0x006A5894 taken), and no item none (0x006A5784, 0x006A5851).
    assert_eq!(WieldTrees::of(-1, Some(&sword)), WieldTrees::default());
    assert_eq!(WieldTrees::of(-1, None), WieldTrees::default());
}

/// 0x006A58D0..0x006A58DF (the event's hand: 3 and 5 the main, 4 and 6 the off, any other both), 0x006A590D (the byte set before
/// the trees move), and the order a draw asks the set to move its trees in: an event is a draw at 3 and 4.
#[test]
fn update_weapon_trees_sets_the_hands_and_asks_for_the_move_0x006a590d() {
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, [0.0; 3]);
    let orders = |w: &mut World| std::mem::take(&mut w.get_mut(c).unwrap().creature.tree_orders);
    paragon_core::equip_animation_event(w.get_mut(c).unwrap(), 3);
    assert!(paragon_core::hand_drawn(w.get(c).unwrap(), true) && !paragon_core::hand_drawn(w.get(c).unwrap(), false));
    assert_eq!(orders(&mut w), [TreeOrder::WeaponTrees { equip: true }]);
    paragon_core::equip_animation_event(w.get_mut(c).unwrap(), 4);
    paragon_core::equip_animation_event(w.get_mut(c).unwrap(), 5);
    assert!(!paragon_core::hand_drawn(w.get(c).unwrap(), true) && paragon_core::hand_drawn(w.get(c).unwrap(), false));
    assert_eq!(
        orders(&mut w),
        [
            TreeOrder::WeaponTrees { equip: true },
            TreeOrder::WeaponTrees { equip: false }
        ]
    );
    paragon_core::update_weapon_trees(w.get_mut(c).unwrap(), false, DrawnHand::Both);
    assert!(!paragon_core::hand_drawn(w.get(c).unwrap(), false));
    assert_eq!(orders(&mut w), [TreeOrder::WeaponTrees { equip: false }]);
}

/// 0x006A6640 (`RefreshWieldedWeapons`): after an item changes, a creature drawn keeps its weapons for a slot outside the hands
/// and has them raised again (events 3 and 4: two draws of the trees), and any other goes to sheathed (`UpdateWeaponTrees(0, 0)`:
/// one sheathe of the trees).
#[test]
fn refresh_wielded_weapons_asks_the_trees_0x006a6640() {
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, [0.0; 3]);
    let orders = |w: &mut World| std::mem::take(&mut w.get_mut(c).unwrap().creature.tree_orders);
    paragon_core::equip_animation_event(w.get_mut(c).unwrap(), 3);
    orders(&mut w);
    paragon_core::refresh_wielded_weapons(w.get_mut(c).unwrap(), 4);
    assert_eq!(
        orders(&mut w),
        [
            TreeOrder::WeaponTrees { equip: true },
            TreeOrder::WeaponTrees { equip: true }
        ]
    );
    paragon_core::refresh_wielded_weapons(w.get_mut(c).unwrap(), 0);
    assert_eq!(orders(&mut w), [TreeOrder::WeaponTrees { equip: false }]);
    assert!(!paragon_core::weapons_drawn(w.get(c).unwrap()));
}

/// 0x006B790E (not a humanoid: nothing), 0x006B7950 (the WieldModel tree where named), 0x006B79C0 (EquippableSlots & 0x10:
/// the body overlay is asked at 0.05 and the overlay tree is not applied; else the overlay tree where named), 0x006B79DA.
#[test]
fn apply_wield_model_trees_0x006b78d0() {
    let d = data();
    let staff = WieldModel::of(&d, STAFF);
    let chest = WieldModel::of(&d, CHEST);
    let sword = WieldModel::of(&d, SWORD);
    assert_eq!(apply_wield_model_trees(false, &staff), Default::default());
    let applied = apply_wield_model_trees(true, &staff);
    assert_eq!(applied.trees, ["Staff.anb", "StaffOverlay.anb"]);
    assert!(!applied.ask_body_overlay);
    // The chest armour's bit 0x10: the weight is asked, its overlay tree is not applied.
    let applied = apply_wield_model_trees(true, &chest);
    assert!(applied.trees.is_empty());
    assert!(applied.ask_body_overlay);
    assert_eq!(WIELD_BODY_OVERLAY_BLEND, 0.05);
    // A sword names no tree.
    assert_eq!(apply_wield_model_trees(true, &sword), Default::default());
}

/// 0x006B7950 and 0x006B79DA with the kind: applied at an equip (kind 0) and taken out at an unequip (kind 2), so the wielded
/// item's trees are in the list while it is held and not after.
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

/// 0x006B8D40: for a humanoid whose chosen record differs from the stored one, the old record's trees are removed and the new
/// ones applied (in that order); the same record, or a creature that is not a humanoid, does nothing.
#[test]
fn refresh_weapon_style_trees_0x006b8d40() {
    assert_eq!(
        refresh_weapon_style_trees(true, 0, 3),
        [(2, "OW.anb"), (2, "OWOverlay.anb"), (0, "DW.anb"), (0, "DWOverlay.anb")]
    );
    // From the none record: only the new set's are applied (the none record's empty names ask nothing, 0x006B5B3E).
    assert_eq!(
        refresh_weapon_style_trees(true, -1, 1),
        [(0, "WS.anb"), (0, "WSOverlay.anb")]
    );
    assert!(refresh_weapon_style_trees(true, 2, 2).is_empty());
    assert!(refresh_weapon_style_trees(false, 0, 3).is_empty());
}

/// 0x006B8E70: the main hand item's trees, then the record's.
#[test]
fn add_weapon_animation_trees_0x006b8e70() {
    let d = data();
    let staff = WieldModel::of(&d, STAFF);
    assert_eq!(
        add_weapon_animation_trees(-1, Some(&staff)),
        ["Staff.anb", "StaffOverlay.anb"]
    );
    assert_eq!(
        add_weapon_animation_trees(3, Some(&staff)),
        ["Staff.anb", "StaffOverlay.anb", "DW.anb", "DWOverlay.anb"]
    );
    assert!(add_weapon_animation_trees(-1, None).is_empty());
}

/// 0x007C3500 (`ChooseWeaponSetRecord`) and the records' trees (0x00AD2F20..0x00AD31A0).
#[test]
fn the_weapon_set_records_and_their_trees_0x007c3500() {
    assert_eq!(choose_weapon_set_record(Some((2, true)), Some((3, false))), 2);
    assert_eq!(choose_weapon_set_record(Some((2, false)), None), 0);
    assert_eq!(choose_weapon_set_record(Some((2, false)), Some((3, false))), 1);
    assert_eq!(choose_weapon_set_record(Some((2, false)), Some((2, false))), 3);
    assert_eq!(choose_weapon_set_record(Some((1, false)), None), -1);
    assert_eq!(choose_weapon_set_record(None, Some((2, false))), -1);
    assert_eq!(weapon_set_trees(-1), ("", ""));
    assert_eq!(weapon_set_trees(3), ("DW.anb", "DWOverlay.anb"));
}

/// An EquipItem script command (392) run over the cells: what it leaves in the wearer's queue of tree orders.
fn equip(w: &mut World, d: &Cells, creature: u32, item: u32, slot: i32) -> bool {
    use paragon_core::{Functions, Machine, Op, Script, Value};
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
    let mut f = Functions::new(w);
    f.data = Some(d);
    machine.run(&script, &mut f).unwrap();
    machine.stack().last() == Some(&Value::Int(1))
}

fn wearer(w: &mut World, base_item: i32, appearance: i32) -> (u32, u32) {
    use paragon_core::{ItemData, ItemTemplate};
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, [0.0; 3]);
    w.get_mut(c).unwrap().appearance = appearance;
    let item = w.add(ObjectType::Item, "i", "i", module, [0.0; 3]);
    let mut data = ItemData::of(&ItemTemplate {
        base_item,
        stack: 1,
        ..Default::default()
    });
    data.owner = c;
    w.get_mut(item).unwrap().item = Some(data);
    (c, item)
}

/// 0x006C16E0 (`OnItemEquipped`: 0x006C1808 `RefreshWeaponStyleTrees`, 0x006C1812 `ApplyWieldModelTrees(item, 0)`, 0x006C1850
/// `RefreshWieldedWeapons`): a staff put in the main hand of a humanoid asks its WieldModel and overlay trees applied (kind 0),
/// then the refresh sheathes (the trees' move of `UpdateWeaponTrees(0, 0)`); the same item taken off asks them removed (kind 2).
#[test]
fn on_item_equipped_applies_the_wield_trees_0x006c1812() {
    let mut d = data();
    d.put(6, STAFF, "Type", "5");
    let mut w = World::default();
    let (c, staff) = wearer(&mut w, STAFF, HUMAN);
    let orders = |w: &mut World| std::mem::take(&mut w.get_mut(c).unwrap().creature.tree_orders);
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
    use paragon_core::{Functions, Machine, Op, Script, Value};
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
    let mut f = Functions::new(&mut w);
    f.data = Some(&d);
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

/// 0x006B79C0 at an equip: an item with EquippableSlots bit 0x10 asks the body overlay's slot 0 and applies no overlay tree; a
/// creature that is not a humanoid (0x006B790E) asks and applies nothing.
#[test]
fn on_item_equipped_asks_the_body_overlay_for_bit_0x10_0x006b79c0() {
    let d = data();
    let mut w = World::default();
    let (c, chest) = wearer(&mut w, CHEST, HUMAN);
    assert!(equip(&mut w, &d, c, chest, 4));
    let o = w.get(c).unwrap();
    assert!(o.creature.wield_overlay_ask);
    assert!(
        !o.creature
            .tree_orders
            .iter()
            .any(|t| matches!(t, TreeOrder::Apply { name, .. } if name == "ArmourOverlay.anb"))
    );
    // A creature whose appearance row is no humanoid's (no combat_humanoid tree there).
    let mut w = World::default();
    let (c, chest) = wearer(&mut w, CHEST, 99);
    assert!(equip(&mut w, &d, c, chest, 4));
    let o = w.get(c).unwrap();
    assert!(!o.creature.wield_overlay_ask);
    assert!(
        !o.creature
            .tree_orders
            .iter()
            .any(|t| matches!(t, TreeOrder::Apply { .. }))
    );
}

/// #444, 0x006AAC00 (`OnEquipAnimationEvent`: events 3 to 6 alone reach `HandleEquipAnimationEvent`): a staff's draw (row 108,
/// EquipR at 0.2 s, BlendStart 11 at 0.23 s) leaves the main hand drawn; the clip's other events move no hand and no tree.
#[test]
fn only_the_equip_events_move_the_hands_0x006aac00() {
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, [0.0; 3]);
    paragon_core::equip_animation_event(w.get_mut(c).unwrap(), 3);
    let orders = w.get(c).unwrap().creature.tree_orders.clone();
    for id in [0, 1, 2, 7, 11, 13] {
        paragon_core::equip_animation_event(w.get_mut(c).unwrap(), id);
    }
    assert!(paragon_core::hand_drawn(w.get(c).unwrap(), true));
    assert_eq!(w.get(c).unwrap().creature.tree_orders, orders);
}

/// `CAppearance::IsCombatHumanoid`: the `wstring::find` at 0x0069F0D2 is case-sensitive, so a CombatModelTree that spells
/// `combat_humanoid` in another case names no combat humanoid.
#[test]
fn is_combat_humanoid_finds_the_name_with_its_case_0x0069f0d2() {
    let named = |name: &str| AppearanceTrees {
        combat_model: name.into(),
        ..AppearanceTrees::default()
    };
    assert!(named("combat_humanoid_look").is_combat_humanoid());
    assert!(!named("Combat_Humanoid").is_combat_humanoid());
    assert!(!named("").is_combat_humanoid());
}

/// A mode's blend tree as `Engine_SetModalAbilityGUI` (0x0071DA90) queues it: a PlayAnimation command (`QueuePlayAnimation`
/// 0x0073D150) of row 0x88 or 0x89 at the front of the queue, static, whose tree change `PlayAnimationStart` (0x00744870) makes
/// sub-action 5 (0x007A2110): the kind is 2 for the off change (0x0071DC07) and `quiet == 0` for the on change (0x0071DC78), so a
/// script's switch-on puts the tree first (1, carried out as the command starts: sub-action 5 linked at the front) and a save
/// load's (quiet) last (0, likewise), and the off comes off when the animation is done (linked at the back).
#[test]
fn set_modal_ability_gui_0x0071da90_queues_a_play_animation_that_carries_the_tree_kind() {
    use paragon_core::performing::animation_tree_order;
    const ABILITIES: i32 = 1;
    const MODE: i32 = 17010;
    let mut cells = Cells::default();
    cells.put(ABILITIES, MODE, "BlendTree", "mode");
    let mut w = World::default();
    let module = w.module();
    let c = w.add(ObjectType::Creature, "c", "c", module, [0.0; 3]);
    let mut f = paragon_core::Functions::new(&mut w);
    f.data = Some(&cells);
    f.set_modal_ability(c, MODE, true, false);
    f.set_modal_ability(c, MODE, false, false);
    f.set_modal_ability(c, MODE, true, true);
    let queued: Vec<_> = w.get(c).unwrap().commands.iter().cloned().collect();
    assert!(
        queued
            .iter()
            .all(|command| command.is_static && command.kind == paragon_core::PLAY_ANIMATION)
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

/// The release of an effect's lent tree (`SEffectsHolder_OnSyncEffectRemoved` 0x006B9330, `ApplyAnimationTree` kind 2): a clip
/// playing from the tree is played again, its row if it loops, else the pause (row 1); one of the creature's own is left.
#[test]
fn on_sync_effect_removed_0x006b9330_replays_a_clip_of_the_lent_tree() {
    use paragon_core::performing::lent_tree_replay;
    let loops = |row: i32| row == 2054;
    assert_eq!(lent_tree_replay(Some(2054), true, loops), Some(2054));
    assert_eq!(lent_tree_replay(Some(2019), true, loops), Some(1));
    assert_eq!(lent_tree_replay(None, true, loops), Some(1));
    assert_eq!(lent_tree_replay(Some(2054), false, loops), None);
}

/// AnimBase::AddTree 0x00A61B10: the name is cut of its `.anb`, `.cub` or `.dlb` (0x00A61B98 on), then `StringList::Contains` 0x004C5B30
/// (`std::find` with `operator==`, 0x004C53C0) asks for it with case: the same name in another case is added again.
#[test]
fn anim_base_add_tree_0x00a61b10_cuts_the_extension_and_compares_with_case() {
    let mut set = TreeSet::default();
    set.apply(APPLY, "Stance.dlb", None);
    set.apply(APPLY, "Stance.ANB", None);
    assert_eq!(names(&set), ["Stance"]);
    set.apply(APPLY, "stance", None);
    assert_eq!(names(&set), ["Stance", "stance"]);
}
