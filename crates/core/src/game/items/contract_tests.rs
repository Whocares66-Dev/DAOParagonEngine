//! The items and trade area's requirements (items, inventory, equipment, loot, stores and crafting as the exe has them,
//! GOG 1.05), each the description of the one test that checks it, a file a mechanism:
//! `contract_tests/{inventory,equip,usable,item,loot}` here, and the store's and crafting's own `contract_tests` beside
//! their modules. A test changes the world as a script does (the script commands), as the player does (the interface's
//! messages: equip, take, buy, sell, close, craft), as a load does, and reads what a script, the player, the interface
//! or a save is given.
//!
//! Each requirement is one sentence, `[scope] [condition] the <component> shall <timing> <response>.`, with the exe
//! functions it stands for in brackets at its end. The timing is one of: `immediately` (inside the call, before it
//! returns), `at the next update`, `within N updates`, `for`, `until`, `before`, `after`, `never`, `in this order`.
//! Several cases of one requirement are one test with a table of named rows. A group's constants and named situations
//! are one Fixtures section at the top of its root file; the set-up is this file's alone (below).
//!
//! The components, a closed list, each the exe's owner of the rule: the inventory (`Inventory`, `Backpack`, `Money`),
//! the item location (`ItemLocation`, `ListItemLocation`), the equipment (`Equipment`), the creature (`CCCreature`'s
//! item handlers, can-use, the weapon style and appearance), the item (`CCItem`), the placeable (`CCPlaceable`'s
//! container), the store (`Store`), the crafting screen (`GUICrafting`), the item script commands (the handlers' own
//! pops, pushes and answers). A requirement whose rule is another area's module (the interface's, the tutorial's,
//! the quickbar's) says it is lodged here and moves whole at that area's rollout; the party's (`CCParty`) are in
//! the party's tree (party/contract_tests/inventory.rs).
//!
//! # The helpers
//!
//! One set-up for the whole area, the store's and crafting's requirements and the store commands' tests too: a
//! [`Bench`] holds a world, its tables and its scripts by name ([`Named`]). [`Bench::new`] is the items' world (the hero
//! in the party, its area, the item tables [`Tables`]); [`Bench::over`] is a world and tables of a test's own (the
//! loot's, the store's [`scene`], crafting's). A script command is called through [`Bench::call`] or
//! [`Bench::call_over`] (a cell under its arguments), and through [`Bench::run_command`] or
//! [`Bench::run_command_over`] where the cells or the tables are the test's own; a rule through [`Bench::with`] (or
//! [`Bench::with_tables`], [`Bench::with_printed`]). What the scripts printed is read through [`Bench::printed`]; what
//! the recorder heard through [`Bench::heard`].
//!
//! The scripts' recorder ("rec", every bench's) prints, for each event its object runs: the event's number, its ints 0
//! and 1, its creator, its target, its objects 0 and 1, and the object's active weapon set, as eight lines.
//!
//! # Open list
//!
//! Behaviours that cannot yet be put as an exact requirement, or where Paragon departs from the exe, with the evidence;
//! none of them is a test until it is settled. A test that states Paragon's own side of one names it by its number.
//!
//! Loot and trade:
//!
//! L1. The price's precision. The per-unit product is x87 arithmetic with no store to memory (`GetBuyPrice`
//!     0x007EB740..0x007EB746), so it runs at the game thread's precision control; `store.rs` `price` states 24 bits
//!     (an `f32` each step), the trade page leaves the control's value open. The pairs differ in about 3 of 1,000
//!     (MarkUp 115 on a cost of 100: 115 at 24 bits, 114 at 53). The old row "115 percent of 100 at 24 bits" is taken
//!     out of the price requirements until it is settled: by reading where the game thread sets the control word, or by
//!     buying an item of cost 100 at a store of MarkUp 115 in the running game.
//! L2. The store's buy and sell messages reach the rule a frame after the movie sends them (the app's `ui/store.rs`);
//!     in the exe the handler runs inside the send (`Messages::Send` 0x004D20C0), so the movie's check of the purse
//!     right after its buy sees the trade done. The trade's requirements are core's and immediate; the app's put-off is
//!     no core requirement until the app's message path is core's.
//! L3. A sale's placement refused: Paragon destroys the split copy and adds its count back to the stack by hand
//!     (`store/trade.rs`), the exe moves the taken item back into the seller's inventory by the ordinary move, which
//!     merges it and tells the owner (0x007EC454). Neither is reached in play (the stock has no limit after either
//!     load), so no requirement states it.
//! L4. `sell` refuses an item the store holds or no one holds and `buy` an item this store does not hold; the exe has
//!     neither test (`WillBuy` 0x007EBD00, `RemoveItemFromItsLocation` 0x00762100, `BuyItem` 0x007ECF8F). Only the
//!     remote control reaches them; no requirement states them.
//! L5. The store template's StoreGold and MaxBuyPrice are left at -1 by the app's `world/area.rs`, and the area file's
//!     own store fields, which the exe reads over the template (0x007EB7F0, flags 2), are skipped by Paragon's area
//!     load; the requirement on fields read over a store asks core's reader alone.
//! L6. The crafted item is added through the inventory's routing add (`crafting.rs`, `add_item`), the exe through the
//!     backpack's own add (0x0074014F): a product that is a plot item, money or a recipe would be routed in Paragon and
//!     kept as an item in the exe. No shipped recipe makes one; no requirement states it.
//! L7. The loot rules of the inventory (copper, recipes, merges) are also the inventory group's (items page contract 1
//!     and 5); the loot file states them as the loot tests asked them, and the inventory group may fold its own tests
//!     into them rather than state them twice.
//!
//! The inventory:
//!
//! N1. The alike rules (`CanMergeWith` 0x00755A70) beyond loot.rs's table. Old tests of stacking.rs
//!     (two_items_stack_only_when_nothing_tells_them_apart, two_items_property_lists_are_compared_from_the_asking_side,
//!     whether_an_item_goes_onto_a_stack_is_the_arriving_items_question) check the irremovable flag, the property
//!     lists' lengths, the same ids in another order, an id repeated on one side and a missing power reading as 0.
//!     loot.rs's `an_item_merges_only_onto_its_like` has none of these rows; they are folded to it by name, and the
//!     loot/trade worker owns the file, so they are not added. What a player or save sees is only "these two stack or
//!     not"; a template never repeats a property id, so the asking-side rule is reachable only by scripted
//!     AddItemProperty. Not put exactly: the exe's walk (each of the asking item's ids looked up at its first place in
//!     the other's list) is a statement about a function, not a behaviour at a boundary.
//! N2. `Inventory::RemoveByTag` 0x00740430 and `CCCreature::TakeItemsByTag` 0x006B3410 leave items in a state no script
//!     expects: with the backpack short of the count the backpack's matches are taken out of the pack and destroyed by
//!     no one (they exist, held by no one), and only the equipment's move is destroyed; the plot items are asked for
//!     the whole count again, not the remainder. The requirements state it
//!     (`remove_items_by_tag_asks_the_equipment_only_for_what_the_backpack_lacks`,
//!     `remove_items_by_tag_asks_the_plot_items_for_the_whole_count_when_the_backpack_is_short`), as the exe does and
//!     Paragon matches; it looks like a vanilla bug (a leaked item) and is a candidate for an issue (vanilla-bugs
//!     rule), not for a change of the requirement. Both tests cite this number in their docs. cite this number in their
//!     docs.
//! N3. The at-once delivery of INVENTORY_REMOVED/INVENTORY_ADDED under the flag 0x400 is asserted for the owner's
//!     script hearing it inside the call; the old tests also asserted what the handler then counts (the item gone at a
//!     departure, 0x007633D0 before 0x007633D8). The area's recorder ("rec") prints the event's numbers and the active
//!     set, not a count of items held, so "the handler counts the item gone" is not asserted. A recorder extension in
//!     contract_tests.rs's head (the coordinating worker's) would give it.
//! N4. `CCItem::SplitOff` 0x00759740: Paragon's `Functions::split_off` puts the copy in the original's holder,
//!     silently, for the caller to move on (its doc comment). The exe's copy is made by `CopyFrom` with no holder (the
//!     copy tests assert "held by no one"). The requirement on the split asserts only the copy's stack and the
//!     original's; where the copy stands between the split and the removal that takes it is not asserted: the exe's own
//!     place for it, between `SplitOff` and the take, is the reading still to make. The split's test cites this number
//!     in its doc.
//! N5. The interactive marker after StorePartyInventory, StoreFollowerInventory and CreateItemOnObject on a placeable
//!     (`SetObjectInteractive` 0x0069BA70 asking the placeable's slot 0x94): the three old tests were mapped
//!     `elsewhere` (placeables). The requirements here assert the interactive byte only.
//! N6. `GetItemPossessedBy` (0x0065CBA0) and `FindItemByTag` (0x006A2E60) share one walk in Paragon; the requirement is
//!     stated for the script command only. The exe has two functions (the creature's and the possessor's); not
//!     distinguished here.
//!
//! Equipping:
//!
//! E2. The ability projectile's Flags bit 0 (old `the_ammunition_slot_is_the_engines_and_gives_the_projectile`, its
//!     last assert: an ability with Flags bit 0 flies the weapon's projectile, another its own, `ability_projectile`).
//!     It reads the abilities' row type (`AbilityRow`) and belongs with the abilities' contract, not the equipment's;
//!     the old assert is lost when the old test is cut unless the abilities' area takes it.
//! E3. Requirements lodged here whose rule is another area's module (their docs say so; they move whole at that area's
//!     rollout): the tutorial's step test (`the_tutorial_hears_an_equip_and_an_unequip_with_their_slot`,
//!     `TutorialControl::SendEvent` 0x00693290), the quickbar's step
//!     (`an_equip_or_unequip_steps_the_quickbar_done_or_not`, `UpdateQuickbarUsable` 0x0071D4A0), the interface's
//!     inventory close (`closing_the_inventory_moves_a_lone_off_hand_weapon_to_the_main_hand`, `GUIInventory::Close`
//!     0x007315E0) and the party's forgetting of a stored item
//!     (`a_followers_stored_equipment_goes_back_to_its_slot_and_is_then_forgotten`, `ForgetStoredItem` 0x00636250).
//!
//! Use and the hand:
//!
//! U1. The attack command's reads of a weapon (old `the_weapon_style_and_the_weapons_columns`, its asserts after the
//!     style rows): `ranged_attack_range` (a bow in the main hand: its `Range`; a melee weapon, whatever its Range
//!     column says: none), `weapon_projectile` (the bow's arrows' prj_base row, none for a melee weapon) and
//!     `swing_hand_mask` (an off-hand-only blow asks for the off hand's rows). They are the attack command's
//!     (`Commands::AttackStart` 0x00742FD0 and the swing's `GetSwingResults`) and belong with combat's contract; the
//!     old asserts are lost when the old test is cut unless combat takes them.
//! U2. A creature never given a weapon style answers 0 (old assert of the same test: "a dragon's creature, never given
//!     a style by the gate"). It is the constructor's default; no exe address was found for the `CCCombatData` field,
//!     so no requirement is written.
//! U3. `GetWeaponArmorPenetration`'s cell: the production doc of `weapon_column` (items/equipment.rs) says bitm_base
//!     has no ArmourPenetration column, so the answer is always 0 (seen in play: 0 for a longsword and a dagger), while
//!     `GetHandWeaponArmourPenetration` 0x006A87E0 reads the cell by hash 0x16731BCD and the requirement
//!     `hand_1_is_the_main_hand_and_any_other_hand_the_off_hand` rows it as a cell. The install's column should be
//!     looked at (ghilana `table`) to settle whether the requirement's cell exists; until then the penetration rows
//!     rest on the exe's read, not on a measurement.
//! U4. What the restriction answer does not port (production doc of `item_restriction_answer`): the exe answers false
//!     with no `itemprps` table (0x006ACFAF) and for an index past the item's property list (0x006ACFDB); Paragon
//!     passes the property's id, not an index, so neither case can be asked. Not a requirement until the call is
//!     reshaped.
//! U6. Requirements written from the production code's documents, not from an old test:
//!     `a_use_of_an_item_that_is_not_the_creatures_own_fails` (`UseAbilityPending` 0x007A8600 at
//!     0x007A8715..0x007A8790, as `reserve_for_use` documents it). It has no old test and no measurement in the running
//!     game.
//! U7. The weapon set record of a greatsword, a bow and an off-hand sword alone is not asserted (the old test asserted
//!     the record only for a longsword 0, with a shield 1, two swords 3); the exe's choice (`ChooseWeaponSetRecord`
//!     inside 0x006B8D40) for them is the reading still to make.
//!
//! The item:
//!
//! I1. The "no wearer" branch of `CCItem::ApplyPropertyVfx` (0x00758FD0 at 0x00759006: an item whose wearer field
//!     +0x4A8 is -1 shows none). The old row of `which_on_hit_property_is_shown` ("an item nobody wears shows none")
//!     called the function by hand. Through a script or an equip it cannot be reached: AddItemProperty runs
//!     `ForScript_AddItemProperty` only for an item with a wearer (0x00665290), and an equip gives the item its wearer
//!     first. The requirement `which_on_hit_property_is_shown` therefore has nine rows, not ten; the tenth is a branch
//!     of the exe no input reaches.
//! I2. The cost of a loaded item. `CCItem::LoadFromStruct` reads the saved cost (0x007586DA) and then sets the saved
//!     material through the setter (0x00758778), which counts the cost again while the rune list is still empty, so in
//!     the exe a loaded item's cost is counted from its base cost, multiplier and properties and lacks its runes'
//!     (items page, part 7); Paragon's `restore_item` keeps the saved cost (DAOLib's note inferred it).
//!     `a_loaded_item_holds_the_saved_stack_recipe_and_cost` and
//!     `a_loaded_item_is_put_back_silently_with_its_saved_cost` state Paragon's side (the saved value read back) and
//!     name this item. To be checked in the running game (a save of an item with a rune, loaded in Eluvian and in
//!     Paragon, GetItemValue compared) before either side is changed.
//! I3. Requirements lodged here whose rule is another area's module (their docs say so; they move whole at that area's
//!     rollout): the movie's stat text (`a_movie_asking_an_items_stat_is_answered_as_the_script_command_answers`,
//!     `GuiFSCommand::GetItemStat` 0x007152F0, the interface's), the restored player character's droppable items
//!     (`a_restored_player_character_has_every_item_droppable_and_others_do_not`, `CCCreature::RestoreState`
//!     0x006A8AC0, the creature's), the ghost's hand-item visual and the stealth end's put-back of the last on-hit
//!     visual (`a_ghosts_hand_item_wears_the_ghost_visual_beside_what_it_holds`,
//!     `stealth_hides_the_on_hit_visual_until_it_ends`, `ApplyGhostVfxToItem` 0x006A6690 and `ClearHandItemStealth`
//!     0x006BC340, the effects'), and the store's stock list
//!     (`a_store_stocks_its_templates_entries_as_an_item_list_does`, `Store::ReadFields` 0x007EBDD0, the store's).
//! I4. `apply_last_on_hit_property_vfx` and `apply_ghost_vfx_to_item` are asked by hand (the old tests did): their exe
//!     callers (the equip's replay for a hand item and the stealth clear for the first, the ghost effect's apply for
//!     the second) are the effects area's, and a requirement at their boundary needs that area's helpers; the sentences
//!     state the functions' own rules and cite their addresses.
//! I5. `GetItemAttackRating`'s old assert (`stack_sizes_ratings_and_abilities`, the CombatRating of a base item) is the
//!     hand weapons' numbers and is not stated here; it is the usable group's if it is stated anywhere.
//! I6. The party byte and the stealth flag apart. The old rows of `which_on_hit_property_is_shown` ("stealth alone does
//!     not hide it", "the party byte alone does not hide it") set the two flags apart on the hero and called
//!     `ApplyPropertyVfx` by hand (0x00759020 to 0x00759032: hidden only when both are set). Through an equip the
//!     engine derives the party byte from the stealth flag, so the two cannot be given apart; the requirement has one
//!     stealth row (the item then shows the stealth visual, `STEALTH_ABILITY`, and no on-hit property).
//! I7. The keep byte after a property's removal. The old `taking_a_property_off_takes_its_visual_off_the_item_at_once`
//!     ended with a visual put on again and taken off by `remove_effect`, which played its cessation (the byte at +0x75
//!     off again after the removal, 0x00757E04 to 0x00757E0D). The script command RemoveItemVisualEffect cannot take a
//!     property's visual off (the effect is protected, duration type 4), so no script, player or save reaches that
//!     half; it is the effects area's (`SEffectsHolder::RemoveEffect`) and is not stated here.

use crate::tables::{apr_base, areadata, itemstatdefines, itemstats, materialrules, ts_material};
use std::collections::HashMap;
use std::sync::Arc;

use super::saved::{Holding, SavedItem};
use super::{BITM_BASE, DELIVER_NOW, ItemData, ItemTemplate, MATERIAL_TYPES, NO_EVENTS, TemplateItem, TemplateItems};
use crate::game::store::load as store_load;
use crate::game::store::{StoreFields, StoreStock, StoreTemplate};
use crate::gui::quickbar::{QuickSlot, Quickbar};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, GET_ACTIVE_WEAPON_SET, GET_CURRENT_EVENT, GET_EVENT_CREATOR,
    GET_EVENT_INTEGER, GET_EVENT_OBJECT, GET_EVENT_TARGET, GET_EVENT_TYPE, GET_MAX_INVENTORY_SIZE, PRINT_INTEGER,
    PRINT_OBJECT, SET_FOLLOWER_STATE, SET_LOCAL_INT, SET_LOCAL_OBJECT, SET_MAX_INVENTORY_SIZE, SWITCH_WEAPON_SET,
    UNEQUIP_ITEM,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Int as I, Object as O, String as S};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The equipment slots the tests use (script.ldf's `INVENTORY_SLOT_*`).
pub(crate) const MAIN: i32 = 0;
const OFF_HAND: i32 = 1;
const AMMO: i32 = 2;
const CHEST: i32 = 4;
const BOOTS: i32 = 6;
/// The inventory events and the equip events (script.ldf's `EVENT_TYPE_*`).
pub(crate) const ADDED: i32 = 6;
pub(crate) const REMOVED: i32 = 7;
/// The default size of a backpack ([`super::loot::BACKPACK_MAX`]).
const DEFAULT_BACKPACK: i32 = super::loot::BACKPACK_MAX as i32;
/// A recipe the "recipe" template teaches.
const RECIPE: i32 = 7;
/// The base items of the templates the bench adds beside the item tables' own: a crossbow and its bolts, a staff and its
/// bolt (bitm_base rows of [`Tables::new`]).
const CROSSBOW: i32 = 20;
pub(crate) const BOLTS: i32 = 28;
const STAFF: i32 = 21;
const STAFF_BOLT: i32 = 101;
/// An item ability of abi_base whose `abilitytype` the bench's tables give as 4 (an item's use).
pub(crate) const POTION_ABILITY: i32 = 500;

// The tables: bitm_base and the item stat tables as the game's rows have them (cut down), and the templates.

/// The tables and templates a few items need: bitm_base, itemstatdefines, itemstats,
/// materialtypes and materialrules as the game's rows have them (cut down), robes, light
/// boots of material type 60 (leather, Material 2 here), a longsword, a greatsword, a kite
/// shield and arrows; the template "mage" equips the robe (4) and boots (6) and carries a
/// sword in its backpack.
#[derive(Default)]
pub(crate) struct Tables {
    pub(crate) ints: HashMap<(i32, String, i32), i32>,
    pub(crate) floats: HashMap<(i32, String, i32), f32>,
    pub(crate) strings: HashMap<(i32, String, i32), String>,
    pub(crate) items: HashMap<String, ItemTemplate>,
    pub(crate) creatures: HashMap<String, TemplateItems>,
    placeables: HashMap<String, Vec<TemplateItem>>,
}

impl Tables {
    pub(crate) fn new() -> Self {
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
            (apr_base::ID, "combatmodeltree".into(), 0),
            "combat_humanoid.anb".into(),
        );
        t.strings
            .insert((apr_base::ID, "combatmodeltree".into(), 4), "c_dragona_cbt.anb".into());
        int(MATERIAL_TYPES, "Material", 82, 0);
        // TS_Material: progression 45 (all leather, cut down) is material type 82 at column 1,
        // 60 at columns 2, 3 and 8.
        int(ts_material::ID, "Material1", 45, 82);
        int(ts_material::ID, "Material2", 45, 60);
        int(ts_material::ID, "Material3", 45, 60);
        // bitm_base's ShowMaterial: boots show theirs; areadata 54's TargetLevel 7.
        int(BITM_BASE, "ShowMaterial", 1, 1);
        int(areadata::ID, "TargetLevel", 54, 7);
        int(ts_material::ID, "Material8", 45, 60);
        for (id, label, property) in [(1, "Armor", 11), (2, "Damage", 0), (3, "Defense", 10)] {
            int(itemstatdefines::ID, "CreatureProp", id, property);
            t.strings
                .insert((itemstatdefines::ID, "label".into(), id), label.into());
        }
        let mut float = |table, column: &str, row, v| _ = t.floats.insert((table, column.to_ascii_lowercase(), row), v);
        float(BITM_BASE, "CombatRating", 2, 2.0);
        float(itemstats::ID, "Armor", 1, 0.75);
        float(itemstats::ID, "Damage", 2, 7.0);
        float(itemstats::ID, "Defense", 6, 5.0);
        float(materialrules::ID, "Armor", 2, 1.2);
        float(materialrules::ID, "Damage", 2, 1.1);
        float(materialrules::ID, "Defense", 2, 0.0);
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

/// The ids sorted, for a membership whose order is not the rule's.
pub(crate) fn sorted(mut ids: Vec<u32>) -> Vec<u32> {
    ids.sort_unstable();
    ids
}

/// A resource cell: what the exe's `StackPopResource` (0x00A2F5F0) takes where a command wants a resource.
pub(crate) fn r(text: &str) -> Value {
    Value::Resource(Arc::from(text))
}

/// A string cell.
pub(crate) fn s(text: &str) -> Value {
    Value::String(Arc::from(text))
}

/// The creature's armour total (property 11).
pub(crate) fn armour(w: &World, c: u32) -> f32 {
    crate::game::combat::property(w.properties(c).unwrap(), 11, crate::world::properties::TOTAL)
}

// The scripts: by name, "rec" (the recorder) and "genev_tutorial" in every bench, and those a test adds.

/// The scripts of a bench, by name; any other name is not there to load.
#[derive(Default)]
pub(crate) struct Named(HashMap<String, Arc<Script>>);

impl Named {
    /// The script `name` of `ops`, a return added where they lack one.
    pub(crate) fn add(&mut self, name: &str, mut ops: Vec<Op>) {
        if !matches!(ops.last(), Some(Op::Retn)) {
            ops.push(Op::Retn);
        }
        self.0.insert(name.into(), Arc::new(Script::assemble(name, ops)));
    }
}

impl Scripts for Named {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// "rec"'s ops without their return: prints the event's number, ints 0 and 1, its creator, its target, objects 0 and 1,
/// and OBJECT_SELF's active weapon set, one line each ([`heard`] reads them).
pub(crate) fn recorder_ops() -> Vec<Op> {
    let current = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let print = |command: u16, mut get: Vec<Op>| {
        let mut ops = vec![Op::Const(I(0))];
        ops.append(&mut get);
        ops.push(Op::Action { command, args: 2 });
        ops
    };
    let of_event = |command: u16| vec![current(), Op::Action { command, args: 1 }];
    let mut ops = print(PRINT_INTEGER, of_event(GET_EVENT_TYPE));
    for index in [0, 1] {
        ops.extend(print(
            PRINT_INTEGER,
            vec![
                Op::Const(I(index)),
                current(),
                Op::Action {
                    command: GET_EVENT_INTEGER,
                    args: 2,
                },
            ],
        ));
    }
    ops.extend(print(PRINT_OBJECT, of_event(GET_EVENT_CREATOR)));
    ops.extend(print(PRINT_OBJECT, of_event(GET_EVENT_TARGET)));
    for index in [0, 1] {
        ops.extend(print(
            PRINT_OBJECT,
            vec![
                Op::Const(I(index)),
                current(),
                Op::Action {
                    command: GET_EVENT_OBJECT,
                    args: 2,
                },
            ],
        ));
    }
    ops.extend(print(
        PRINT_INTEGER,
        vec![
            Op::SelfObject,
            Op::Action {
                command: GET_ACTIVE_WEAPON_SET,
                args: 1,
            },
        ],
    ));
    ops
}

/// "genev_tutorial"'s ops: keeps what it hears of the event it is run for in the module's locals, as the tutorial's
/// script does (`TutorialControl::SendEvent` 0x00693290 runs it): its type in "kind", its int 0 in "int0", its target
/// in "target" and its creator in "creator".
fn tutorial_ops(module: u32) -> Vec<Op> {
    let current = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let keep = |set: u16, name: &str| {
        [
            Op::Const(S(Arc::from(name))),
            Op::Const(O(module)),
            Op::Action { command: set, args: 3 },
        ]
    };
    let mut ops = vec![
        current(),
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
    ];
    ops.extend(keep(SET_LOCAL_INT, "kind"));
    ops.extend([
        Op::Const(I(0)),
        current(),
        Op::Action {
            command: GET_EVENT_INTEGER,
            args: 2,
        },
    ]);
    ops.extend(keep(SET_LOCAL_INT, "int0"));
    for (get, name) in [(GET_EVENT_TARGET, "target"), (GET_EVENT_CREATOR, "creator")] {
        ops.extend([current(), Op::Action { command: get, args: 1 }]);
        ops.extend(keep(SET_LOCAL_OBJECT, name));
    }
    ops
}

/// One event as "rec" printed it.
#[derive(Debug, PartialEq)]
pub(crate) struct Heard {
    pub(crate) event: i32,
    pub(crate) int0: i32,
    pub(crate) int1: i32,
    pub(crate) creator: u32,
    pub(crate) target: u32,
    pub(crate) object: u32,
    pub(crate) object1: u32,
    pub(crate) active_set: i32,
}

/// The lines "rec" prints for one event.
const HEARD_LINES: usize = 8;

/// The events "rec" printed, in order (the runner's own "event ..." lines left out).
pub(crate) fn heard(log: &[String]) -> Vec<Heard> {
    let lines: Vec<&String> = log.iter().filter(|l| !l.starts_with("event ")).collect();
    let object = |l: &str| u32::from_str_radix(l, 16).unwrap();
    lines
        .chunks(HEARD_LINES)
        .map(|c| Heard {
            event: c[0].parse().unwrap(),
            int0: c[1].parse().unwrap(),
            int1: c[2].parse().unwrap(),
            creator: object(c[3]),
            target: object(c[4]),
            object: object(c[5]),
            object1: object(c[6]),
            active_set: c[7].parse().unwrap(),
        })
        .collect()
}

/// A rule run over `w` with `tables` and `scripts`, what the scripts printed appended to `log`: its answer.
fn rule_over<R>(
    w: &mut World,
    tables: Option<&dyn Data>,
    scripts: &mut Named,
    log: &mut Vec<String>,
    body: impl FnOnce(&mut Functions<'_>) -> R,
) -> R {
    let mut f = crate::scripting::delivery::functions(w);
    f.game.tables = tables;
    f.game.scripts = Some(scripts);
    let out = body(&mut f);
    log.append(&mut f.game.take_printed());
    out
}

/// A script of `cells` pushed in order and `command` popping `pops` of them, run by `caller` as [`rule_over`] runs a
/// rule: whether the command ran, and what is left of the stack.
fn command_over(
    w: &mut World,
    tables: Option<&dyn Data>,
    scripts: &mut Named,
    log: &mut Vec<String>,
    cells: Vec<Value>,
    caller: u32,
    command: u16,
    pops: u8,
) -> (Result<(), String>, Vec<Value>) {
    let mut ops: Vec<Op> = cells.into_iter().map(Op::Const).collect();
    ops.push(Op::Action { command, args: pops });
    ops.push(Op::Retn);
    let script = Arc::new(Script::assemble("contract", ops));
    let mut machine = Machine::default();
    machine.caller = caller;
    let ran = rule_over(w, tables, scripts, log, |f| machine.run(&script, f));
    (ran.map_err(|e| e.to_string()), machine.stack().to_vec())
}

// The bench: the one set-up of the area's requirements.

/// A world, its tables and its scripts: the one set-up every requirement of the items and trade area builds. A script
/// command is called through [`Bench::call`] (or [`Bench::call_over`], a cell under its arguments), a rule through
/// [`Bench::with`] (or [`Bench::with_tables`], other tables than the bench's), and what the scripts printed is read through
/// [`Bench::printed`] or, for "rec", [`Bench::heard`].
pub(crate) struct Bench<T = Tables> {
    pub(crate) w: World,
    pub(crate) area: u32,
    pub(crate) data: T,
    pub(crate) scripts: Named,
    /// What the scripts printed since the last [`Bench::printed`].
    log: Vec<String>,
}

impl Bench {
    /// The hero (in the party, controlled, inactive) and its area (`test_support::world`), the item tables
    /// ([`Tables::new`]) with the templates the groups make beside theirs: copper, a recipe item, a crossbow and its
    /// bolts, a staff and its bolt; abi_base's `abilitytype` of [`POTION_ABILITY`].
    pub(crate) fn new() -> Self {
        let (w, area) = crate::test_support::world();
        let mut data = Tables::new();
        let template = |base, stack, tag: &str| ItemTemplate {
            base_item: base,
            stack,
            tag: tag.into(),
            ability: -1,
            ..Default::default()
        };
        data.items
            .insert("copper".into(), template(super::loot::COPPER, 25, "copper"));
        data.items.insert(
            "recipe".into(),
            ItemTemplate {
                crafting_recipe: RECIPE,
                ..template(crate::game::crafting::BASE_ITEM_RECIPE, 1, "recipe")
            },
        );
        for (resref, base) in [
            ("crossbow", CROSSBOW),
            ("bolts", BOLTS),
            ("staff", STAFF),
            ("staff_bolt", STAFF_BOLT),
        ] {
            data.items.insert(resref.into(), template(base, 1, resref));
        }
        data.ints.insert((1, "abilitytype".into(), POTION_ABILITY), 4);
        Bench::over(w, area, data)
    }
}

impl<T: Data> Bench<T> {
    /// A bench over a world and tables of a test's own, with the scripts "rec" and "genev_tutorial".
    pub(crate) fn over(mut w: World, area: u32, data: T) -> Self {
        // What the tutorial's script keeps, declared as the campaign declares the module's variables.
        let module = w.module();
        crate::test_support::declare_ints(&mut w, module, &["kind", "int0"]);
        crate::test_support::declare_objects(&mut w, module, &["target", "creator"]);
        let mut scripts = Named::default();
        scripts.add("rec", recorder_ops());
        scripts.add("genev_tutorial", tutorial_ops(w.module()));
        Bench {
            w,
            area,
            data,
            scripts,
            log: Vec::new(),
        }
    }

    /// A rule run with the bench's tables and scripts, as a script command runs it: its answer.
    pub(crate) fn with<R>(&mut self, body: impl FnOnce(&mut Functions<'_>) -> R) -> R {
        let Bench {
            w, data, scripts, log, ..
        } = self;
        rule_over(w, Some(data), scripts, log, body)
    }

    /// [`Bench::with`], and what the scripts printed inside this call alone (the log left as it was).
    pub(crate) fn with_printed<R>(&mut self, body: impl FnOnce(&mut Functions<'_>) -> R) -> (R, Vec<String>) {
        let Bench { w, data, scripts, .. } = self;
        let mut printed = Vec::new();
        let answer = rule_over(w, Some(data), scripts, &mut printed, body);
        (answer, printed)
    }

    /// [`Bench::with`] over other tables than the bench's (none, where the test's rule runs with none).
    pub(crate) fn with_tables<R>(
        &mut self,
        tables: Option<&dyn Data>,
        body: impl FnOnce(&mut Functions<'_>) -> R,
    ) -> R {
        rule_over(&mut self.w, tables, &mut self.scripts, &mut self.log, body)
    }

    /// A script command run by `caller`, its arguments pushed last to first so that it pops them in order: what is left
    /// of the stack.
    pub(crate) fn call(&mut self, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        self.call_over(None, caller, command, args)
    }

    /// [`Bench::call`] with a cell `below` its arguments on the stack when given.
    pub(crate) fn call_over(&mut self, below: Option<Value>, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let cells = below.into_iter().chain(args.iter().rev().cloned()).collect();
        let ran = self.run_command(cells, caller, command, args.len() as u8);
        ran.0.unwrap();
        ran.1
    }

    /// The general form of [`Bench::call`]: `cells` pushed in order (the last on top), then `command` popping `pops`,
    /// run by `caller`: whether the command ran, and what is left of the stack.
    pub(crate) fn run_command(
        &mut self,
        cells: Vec<Value>,
        caller: u32,
        command: u16,
        pops: u8,
    ) -> (Result<(), String>, Vec<Value>) {
        let Bench {
            w, data, scripts, log, ..
        } = self;
        command_over(w, Some(data), scripts, log, cells, caller, command, pops)
    }

    /// [`Bench::run_command`] over other tables than the bench's (none, where the test's command runs with none).
    pub(crate) fn run_command_over(
        &mut self,
        tables: Option<&dyn Data>,
        cells: Vec<Value>,
        caller: u32,
        command: u16,
        pops: u8,
    ) -> (Result<(), String>, Vec<Value>) {
        command_over(
            &mut self.w,
            tables,
            &mut self.scripts,
            &mut self.log,
            cells,
            caller,
            command,
            pops,
        )
    }

    /// What the scripts printed since the last read, in order.
    pub(crate) fn printed(&mut self) -> Vec<String> {
        std::mem::take(&mut self.log)
    }

    /// The events "rec" printed since the last read, in order.
    pub(crate) fn heard(&mut self) -> Vec<Heard> {
        heard(&self.printed())
    }

    /// The (event, slot, item) of the EQUIP and UNEQUIP events "rec" printed since the last read.
    pub(crate) fn told(&mut self) -> Vec<(i32, i32, u32)> {
        const EQUIP: i32 = 11;
        const UNEQUIP: i32 = 12;
        self.heard()
            .into_iter()
            .filter(|h| [EQUIP, UNEQUIP].contains(&h.event))
            .map(|h| (h.event, h.int0, h.object))
            .collect()
    }

    // The set-ups.

    /// A creature outside the party in the bench's area, its script "rec".
    pub(crate) fn stranger(&mut self) -> u32 {
        let c = crate::test_support::creature(&mut self.w, self.area, 0, Vec3::ZERO);
        self.w.script_state_mut(c).unwrap().script = "rec".into();
        c
    }

    /// A placeable "chest" in the bench's area, no items in it.
    pub(crate) fn chest(&mut self) -> u32 {
        self.w
            .add(ObjectType::Placeable, "chest", "chest", self.area, Vec3::ZERO)
    }

    /// `count` of the template `resref` made and added to `to` as CreateItemOnObject adds them: the last item made.
    pub(crate) fn give(&mut self, to: u32, resref: &str, count: i32) -> u32 {
        self.with(|f| crate::game::items::inventory::create_items(&mut f.game, resref, to, count, "", true))
    }

    /// An item made from its template, in no place.
    pub(crate) fn loose(&mut self, resref: &str) -> u32 {
        self.with(|f| crate::game::items::inventory::make_item(&mut f.game, resref))
            .unwrap()
    }

    /// An item of a base item row the tables have no template for, in no place.
    pub(crate) fn item_of(&mut self, base: i32) -> u32 {
        let item = self.w.add(ObjectType::Item, "i", "i", OBJECT_INVALID, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate {
            base_item: base,
            stack: 1,
            ability: -1,
            ..Default::default()
        });
        data.ability = crate::game::items::can_use::NO_ITEM_ABILITY;
        self.w.insert_part(item, data);
        item
    }

    /// CreateItemOnObject(resref, on, count), run by `on`: the last item made.
    pub(crate) fn create(&mut self, resref: &str, on: u32, count: i32) -> u32 {
        let made = self.call(
            on,
            CREATE_ITEM_ON_OBJECT,
            &[r(resref), O(on), I(count), s(""), I(0), I(1)],
        );
        let [O(item)] = made[..] else { panic!("{made:?}") };
        item
    }

    /// The creature's equip of `item` into `slot` of `set` (`CCCreature::Equip`): whether it went in.
    pub(crate) fn equip(&mut self, creature: u32, item: u32, slot: i32, set: i32) -> bool {
        self.with(|f| crate::game::items::equipment::equip(&mut f.game, creature, item, slot, set))
    }

    /// The script command EquipItem(creature, item, slot, set): its answer.
    pub(crate) fn equip_item(&mut self, creature: u32, item: u32, slot: i32, set: i32) -> bool {
        self.call(creature, EQUIP_ITEM, &[O(creature), O(item), I(slot), I(set)]) == [I(1)]
    }

    /// The creature's unequip of `item` (`CCCreature::Unequip`): whether it came off.
    pub(crate) fn unequip(&mut self, creature: u32, item: u32) -> bool {
        self.with(|f| crate::game::items::equipment::unequip(&mut f.game, creature, item))
    }

    /// The creature switched to the weapon set `set`.
    pub(crate) fn switch_to(&mut self, creature: u32, set: i32) {
        self.with(|f| crate::game::items::equipment::switch_weapon_set(&mut f.game, creature, set));
    }

    /// The backpack of `creature` made full: room for one entry, and that one taken by an item nothing stacks onto.
    pub(crate) fn fill_pack(&mut self, creature: u32) {
        self.call(creature, SET_MAX_INVENTORY_SIZE, &[I(1), O(creature)]);
        let filler = self.item_of(BOLTS);
        let o = self.w.get_mut(filler).unwrap();
        o.tag = "filler".into();
        o.resref = "filler".into();
        self.data(filler).owner = creature;
        let pack = self.w.pack_of(creature);
        self.w.holdings_mut(pack).unwrap().inventory.push(filler);
    }

    /// The hero in a training mode whose step waits for the tutorial event `kind` (and the one slot `slot`).
    pub(crate) fn training(&mut self, kind: i32, slot: Option<u64>) -> u32 {
        let hero = self.w.hero();
        crate::game::party::selection::set_selection(&mut self.w, hero, false);
        self.w.interface_mut().training_mode = 2;
        self.w.interface_mut().tutorials.waiting = Some(crate::gui::tutorials::Waiting {
            step: 1,
            kind,
            event: slot,
        });
        hero
    }

    /// The hero's quickbar given enough item slots that one `UpdateQuickbarUsable` step each never wraps its cursor.
    pub(crate) fn quickbar(&mut self) -> u32 {
        /// The item slots given: more than one step's.
        const QUICKBAR_SLOTS: i32 = 8;
        let hero = self.w.hero();
        crate::game::party::selection::set_selection(&mut self.w, hero, false);
        let mut bar = Quickbar::default();
        for n in 0..QUICKBAR_SLOTS {
            bar.slots.insert((0, n), QuickSlot::ability(POTION_ABILITY));
        }
        self.w.interface_mut().quickbars.insert(hero, bar);
        self.with(|f| crate::gui::quickbar::rebuild_movie_quick_slots(f, hero));
        hero
    }

    // The readers.

    /// The item's own record, to read or to set.
    pub(crate) fn data(&mut self, item: u32) -> &mut ItemData {
        self.w.item_mut(item).unwrap()
    }

    /// The item's stack.
    pub(crate) fn stack(&self, item: u32) -> i32 {
        self.w.item(item).unwrap().stack
    }

    /// Who holds the item (its owner field).
    pub(crate) fn owner(&self, item: u32) -> u32 {
        self.w.item(item).unwrap().owner
    }

    /// What `o` holds in its one list, in order.
    pub(crate) fn held(&self, o: u32) -> Vec<u32> {
        self.w.holdings(o).unwrap().inventory.clone()
    }

    /// The money `o` holds (a creature's or a store's purse; 0 where it has none).
    pub(crate) fn money(&self, o: u32) -> i32 {
        self.w.holdings(o).unwrap().purse.money
    }

    /// Whether the item is gone: destroyed, or its destruction pending.
    pub(crate) fn gone(&self, item: u32) -> bool {
        self.w.activity(item).is_none_or(|o| o.destroy_pending)
    }

    /// Whether the item is ammunition a launcher made.
    pub(crate) fn is_made(&self, item: u32) -> bool {
        self.w.item(item).is_some_and(|i| i.made)
    }

    /// What a creature wears in a live slot (the active set's).
    pub(crate) fn slot(&self, creature: u32, slot: i32) -> Option<u32> {
        self.w.holdings(creature).unwrap().equipped.get(&slot).copied()
    }

    /// What a creature has stored in a slot of a set that is not the active one.
    pub(crate) fn stowed(&self, creature: u32, set: i32, slot: i32) -> Option<u32> {
        self.w
            .holdings(creature)
            .unwrap()
            .weapon_sets
            .get(&(set, slot))
            .copied()
    }

    /// Whether the item is in the creature's backpack.
    pub(crate) fn in_pack(&self, creature: u32, item: u32) -> bool {
        self.w.backpack(creature).contains(&item)
    }

    /// The type of the last event the tutorial's script ran for, if it ran (no event's type is the declared 0).
    pub(crate) fn tutorial_heard(&self) -> Option<i32> {
        self.tutorial_int("kind")
    }

    /// The module's int `name` as the tutorial's script kept it: none where it holds the declared 0.
    pub(crate) fn tutorial_int(&self, name: &str) -> Option<i32> {
        let locals = &self.w.script_state(self.w.module()).unwrap().locals;
        locals.ints.get(name).copied().filter(|v| *v != 0)
    }

    /// The module's object `name` as the tutorial's script kept it.
    pub(crate) fn tutorial_object(&self, name: &str) -> Option<u32> {
        let locals = &self.w.script_state(self.w.module()).unwrap().locals;
        locals.objects.get(name).copied()
    }

    /// Where the quickbar's usable walk of the creature stands.
    pub(crate) fn quickbar_cursor(&self, creature: u32) -> i64 {
        self.w
            .interface()
            .quickbar_cursor
            .get(&creature)
            .copied()
            .unwrap_or_default() as i64
    }
}

// The store's bench: a hero with a purse and a store loaded from a template, over the store's tables.

/// The store's tables: bitm_base StackSize (row 27 arrows 99, the rest 1); the templates "sword" (cost 7), "arrows" (11)
/// and "potion" (100).
pub(crate) struct StoreTables;

impl Data for StoreTables {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == BITM_BASE && column.eq_ignore_ascii_case("StackSize")).then_some(if row == 27 { 99 } else { 1 })
    }
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, _: i32, _: &str, _: i32, _: &str) -> Option<String> {
        None
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        let (base, value) = match resref {
            "sword" => (2, 7),
            "arrows" => (27, 11),
            "potion" => (30, 100),
            _ => return None,
        };
        Some(ItemTemplate {
            base_item: base,
            stack: 1,
            cost: value,
            tag: resref.into(),
            ability: -1,
            ..Default::default()
        })
    }
}

/// A hero with 1,000 in its purse and a store loaded from its template, on a bench of [`StoreTables`].
pub(crate) struct Scene {
    pub(crate) b: Bench<StoreTables>,
    pub(crate) hero: u32,
    pub(crate) store: u32,
}

/// The store's scene, the store loaded from `template` (the area's own fields left at their defaults).
pub(crate) fn scene(template: StoreTemplate) -> Scene {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "store", "store", area, Vec3::ZERO);
    world.holdings_mut(hero).unwrap().purse.money = 1000;
    let mut b = Bench::over(world, area, StoreTables);
    b.with(|f| {
        crate::game::store::load::load(
            &mut f.game,
            store,
            Some(&template),
            store_load::Source::Area(&StoreFields::default()),
        )
    });
    Scene { b, hero, store }
}

impl Scene {
    /// The hero's purse.
    pub(crate) fn purse(&self) -> i32 {
        self.b.w.money(self.hero)
    }

    /// What `who`'s backpack holds, in order: each item's template and stack (1 for one of no stack).
    pub(crate) fn held(&self, who: u32) -> Vec<(String, i32)> {
        self.b
            .w
            .backpack(who)
            .iter()
            .map(|i| {
                let o = self.b.w.get(*i).unwrap();
                (o.resref.clone(), self.b.w.item(*i).map_or(1, |d| d.stack.max(1)))
            })
            .collect()
    }

    /// The first item of `who`'s backpack.
    pub(crate) fn world_first(&self, who: u32) -> u32 {
        self.b.w.backpack(who)[0]
    }

    /// The store's money.
    pub(crate) fn gold(&self) -> i32 {
        crate::game::store::get(&self.b.w, self.store).unwrap().money()
    }

    /// Whether the item's stack is infinite.
    pub(crate) fn item_infinite(&self, item: u32) -> bool {
        self.b.w.item(item).unwrap().props.infinite
    }
}

/// A template of the given stock (template, stack, endless) selling at 150 percent and buying at 25, `tweak` over it.
pub(crate) fn stock_of(items: &[(&str, i32, bool)], tweak: impl FnOnce(&mut StoreFields)) -> StoreTemplate {
    let mut fields = StoreFields {
        markup: Some(150),
        markdown: Some(25),
        ..Default::default()
    };
    tweak(&mut fields);
    StoreTemplate {
        fields,
        items: items
            .iter()
            .map(|(r, s, i)| StoreStock {
                resref: (*r).into(),
                stack: Some(*s),
                infinite: *i,
            })
            .collect(),
    }
}

pub(crate) mod equip;
pub(crate) mod inventory;
mod item;
mod loot;
mod usable;
