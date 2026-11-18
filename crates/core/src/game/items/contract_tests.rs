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
//! Several cases of one requirement are one test with a table of named rows. The fixtures of each group are one
//! Fixtures section at the top of its root file.
//!
//! The components, a closed list, each the exe's owner of the rule: the inventory (`Inventory`, `Backpack`, `Money`),
//! the item location (`ItemLocation`, `ListItemLocation`), the equipment (`Equipment`), the creature (`CCCreature`'s
//! item handlers, can-use, the weapon style and appearance), the item (`CCItem`), the placeable (`CCPlaceable`'s
//! container), the store (`Store`), the crafting screen (`GUICrafting`), the item script commands (the handlers' own
//! pops, pushes and answers). A requirement whose rule is another area's module (the party's `CCParty`, the
//! interface's, the tutorial's, the quickbar's) says it is lodged here and moves whole at that area's rollout.
//!
//! The scripts' recorder ("rec") prints, for each event its object runs: the event's number, its ints 0 and 1, its
//! object 0, and the object's active weapon set, as five lines.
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
//! E1. The creator of EQUIP and UNEQUIP. The old test asserted the event's creator is the creature (`OnItemEquipped`
//!     0x006C18D2 to 0x006C196F: +0x24 of the event). The area's recorder ("rec", items/contract_tests.rs) prints the
//!     event's type, ints 0 and 1, object 0 and the active set, not the creator, so the requirement tests assert the
//!     item, the slot and int 1 only. Needs a recorder that prints GetEventCreator, which is the head's (the
//!     coordinating worker's) to extend.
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
//! U5. The restrictions' event: the area's recorder ("rec") prints no creator and no object 1, so the usable group
//!     writes its own scripts that keep the event in the creature's locals (`notes_event`,
//!     items/contract_tests/usable.rs). When the head's recorder prints GetEventCreator and object 1 these can use it.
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

use std::sync::Arc;

use super::saved::{Holding, SavedItem, restore_item};
use super::tests::{Tables, r, s};
use super::{DELIVER_NOW, NO_EVENTS, NO_NEW_MARK};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    ADD_ITEM_PROPERTY, CREATE_ITEM_ON_OBJECT, EQUIP_ITEM, GET_ACTIVE_WEAPON_SET, GET_CURRENT_EVENT, GET_EVENT_INTEGER,
    GET_EVENT_OBJECT, GET_EVENT_TYPE, GET_MAX_INVENTORY_SIZE, PRINT_INTEGER, PRINT_OBJECT, SET_CREATURE_MONEY,
    SET_FOLLOWER_STATE, SET_MAX_INVENTORY_SIZE, SWITCH_WEAPON_SET, UNEQUIP_ITEM,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Machine, Op, Script};
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// The equipment slots the tests use (script.ldf's `INVENTORY_SLOT_*`).
const MAIN: i32 = 0;
const OFF_HAND: i32 = 1;
const AMMO: i32 = 2;
const CHEST: i32 = 4;
const BOOTS: i32 = 6;
/// The inventory events and the equip events (script.ldf's `EVENT_TYPE_*`).
const ADDED: i32 = 6;
const REMOVED: i32 = 7;
/// The default size of a backpack (`ListItemLocation`'s constructor 0x007CAAE0: 0x60).
const DEFAULT_BACKPACK: i32 = 96;
/// A recipe the "recipe" template teaches.
const RECIPE: i32 = 7;

/// "rec": prints the event's number, ints 0 and 1, object 0, and OBJECT_SELF's active weapon set.
struct Recorder(Arc<Script>);

impl Scripts for Recorder {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        (name == "rec").then(|| self.0.clone())
    }
}

fn recorder() -> Recorder {
    let current = || Op::Action {
        command: GET_CURRENT_EVENT,
        args: 0,
    };
    let print_int = |mut get: Vec<Op>| {
        let mut ops = vec![Op::Const(I(0))];
        ops.append(&mut get);
        ops.push(Op::Action {
            command: PRINT_INTEGER,
            args: 2,
        });
        ops
    };
    let mut ops = print_int(vec![
        current(),
        Op::Action {
            command: GET_EVENT_TYPE,
            args: 1,
        },
    ]);
    for index in [0, 1] {
        ops.extend(print_int(vec![
            Op::Const(I(index)),
            current(),
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
        ]));
    }
    ops.extend([
        Op::Const(I(0)),
        Op::Const(I(0)),
        current(),
        Op::Action {
            command: GET_EVENT_OBJECT,
            args: 2,
        },
        Op::Action {
            command: PRINT_OBJECT,
            args: 2,
        },
    ]);
    ops.extend(print_int(vec![
        Op::SelfObject,
        Op::Action {
            command: GET_ACTIVE_WEAPON_SET,
            args: 1,
        },
    ]));
    ops.push(Op::Retn);
    Recorder(Arc::new(Script::assemble("rec", ops)))
}

/// One event as "rec" printed it.
#[derive(Debug, PartialEq)]
struct Heard {
    event: i32,
    int0: i32,
    int1: i32,
    object: u32,
    active_set: i32,
}

/// The events "rec" printed, in order.
fn heard(log: &[String]) -> Vec<Heard> {
    let lines: Vec<&String> = log.iter().filter(|l| !l.starts_with("event ")).collect();
    lines
        .chunks(5)
        .map(|c| Heard {
            event: c[0].parse().unwrap(),
            int0: c[1].parse().unwrap(),
            int1: c[2].parse().unwrap(),
            object: u32::from_str_radix(c[3], 16).unwrap(),
            active_set: c[4].parse().unwrap(),
        })
        .collect()
}

/// A world with the item tables and the recorder at hand: the hero (in the party, controlled), its area, and the tables
/// with a copper template, a recipe template and a priced sword.
struct Game {
    w: World,
    area: u32,
    data: Tables,
    scripts: Recorder,
    /// What the scripts printed since the last [`Game::take_log`].
    log: Vec<String>,
}

impl Game {
    fn new() -> Self {
        let (w, area) = crate::test_support::world();
        let mut data = Tables::new();
        let template = |base, stack, tag: &str| super::ItemTemplate {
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
            super::ItemTemplate {
                crafting_recipe: RECIPE,
                ..template(crate::game::crafting::BASE_ITEM_RECIPE, 1, "recipe")
            },
        );
        Game {
            w,
            area,
            data,
            scripts: recorder(),
            log: Vec::new(),
        }
    }

    /// A creature outside the party, its script "rec".
    fn stranger(&mut self) -> u32 {
        let c = crate::test_support::creature(&mut self.w, self.area, 0, Vec3::ZERO);
        self.w.get_mut(c).unwrap().script = "rec".into();
        c
    }

    fn chest(&mut self) -> u32 {
        self.w
            .add(ObjectType::Placeable, "chest", "chest", self.area, Vec3::ZERO)
    }

    /// `body` with the tables and the scripts, as a script command runs.
    fn with<T>(&mut self, body: impl FnOnce(&mut Functions<'_>) -> T) -> T {
        let mut f = crate::scripting::delivery::functions(&mut self.w);
        f.game.tables = Some(&self.data);
        f.game.scripts = Some(&mut self.scripts);
        let out = body(&mut f);
        self.log.append(&mut f.game.take_printed());
        out
    }

    /// A script command run by `caller`: what it left on the stack.
    fn call(&mut self, caller: u32, command: u16, args: &[Value]) -> Vec<Value> {
        let mut ops: Vec<Op> = args.iter().rev().cloned().map(Op::Const).collect();
        ops.push(Op::Action {
            command,
            args: args.len() as u8,
        });
        ops.push(Op::Retn);
        let script = Arc::new(Script::assemble("contract", ops));
        let mut machine = Machine::default();
        machine.caller = caller;
        self.with(|f| machine.run(&script, f).unwrap());
        machine.stack().to_vec()
    }

    /// CreateItemOnObject(resref, on, count): the last item made.
    fn create(&mut self, resref: &str, on: u32, count: i32) -> u32 {
        let made = self.call(
            on,
            CREATE_ITEM_ON_OBJECT,
            &[r(resref), O(on), I(count), s(""), I(0), I(1)],
        );
        let [O(item)] = made[..] else { panic!("{made:?}") };
        item
    }

    /// An item made from its template, in no place.
    fn loose(&mut self, resref: &str) -> u32 {
        self.with(|f| f.make_item(resref)).unwrap()
    }

    /// EquipItem(creature, item, slot, set): its answer.
    fn equip(&mut self, creature: u32, item: u32, slot: i32, set: i32) -> bool {
        self.call(creature, EQUIP_ITEM, &[O(creature), O(item), I(slot), I(set)]) == [I(1)]
    }

    fn take_log(&mut self) -> Vec<Heard> {
        heard(&std::mem::take(&mut self.log))
    }

    fn data(&mut self, item: u32) -> &mut super::ItemData {
        self.w.get_mut(item).unwrap().item.as_mut().unwrap()
    }

    fn stack(&self, item: u32) -> i32 {
        self.w.get(item).unwrap().item.as_ref().unwrap().stack
    }

    fn gone(&self, item: u32) -> bool {
        self.w.get(item).is_none_or(|o| o.destroy_pending)
    }

    fn slot(&self, creature: u32, slot: i32) -> Option<u32> {
        self.w.get(creature).unwrap().equipped.get(&slot).copied()
    }
}

mod equip;
mod inventory;
mod item;
mod loot;
mod usable;
