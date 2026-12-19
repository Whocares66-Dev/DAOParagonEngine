//! The items' requirements: loot. The panel's takes (`CCCreature::HandleMessage_AcquireItemMessage` 0x006A70E0, its
//! take-all 0x006A1FD0, `CCPlaceable::HandleMessage_AcquireItemMessage` 0x0074FCC0), a body bag's fill
//! (`CCCreature::MoveLootToBag` 0x006B9620), an emptied container (`CCPlaceable::HandleEmptiedContainer` 0x0074E710,
//! `CCCreature::HandleEmptiedBodyBag` 0x006A93F0), the lootable test (`HasLootableBodyBag` 0x006AB100), and what an
//! `Inventory` makes of what arrives (`Inventory::Add` 0x00740950, `Inventory::Remove` 0x00740300) and how a location
//! merges it (`CCItem::CanStack` 0x00755CB0, `ItemLocation::Add` 0x00762240).

use crate::tables::apr_base;
use std::sync::Arc;

use super::{Bench, sorted};
use crate::game::items::loot::{
    ACQUIRE_ITEM_CLICK, BACKPACK_MAX, Loot, container_acquire_item, fill_body_bag, lootable_body_bag,
};
use crate::game::items::{EVENT_INVENTORY_ADDED, ItemTemplate, NO_ALERT, NO_MERGE, SLOT_MAIN, SLOT_RANGEDAMMO};
use crate::math::Vec3;
use crate::scripting::commands::names::{
    COUNT_ITEMS_BY_TAG, DESTROY_OBJECT, GET_CURRENT_EVENT, GET_EVENT_OBJECT, GET_EVENT_TYPE, INT_TO_STRING,
    PRINT_STRING,
};
use crate::scripting::machine::Op;
use crate::scripting::value::{OBJECT_INVALID, Value};
use crate::world::World;
use crate::world::game::Data;
use crate::world::state::object::ObjectType;

/// The rows' named answers.
const ALL_MERGED: bool = true;
const APART: bool = false;
const BODY_BAG: bool = true;
const CLOSE_PANEL: bool = false;
const CONTAINER: bool = false;
const DECAYS: bool = true;
const DESTROYED: bool = true;
const EMPTIED: bool = false;
const FINITE: bool = false;
const INFINITE: bool = true;
const ITEMS_LEFT: bool = true;
const KEPT: bool = false;
const LINKED: bool = true;
const MAY_DECAY: bool = false;
const MEMBER: bool = true;
const MERGES: bool = true;
const NON_COMBATANT: bool = true;
const NOT_PLOT: bool = false;
const NO_DECAY: bool = false;
const OUTSIDE: bool = false;
const PLOT: bool = true;
const REST_LEFT: bool = false;
const TAKE_ALL: bool = true;
const UNLINKED: bool = false;

/// The appearance whose CorpseModel the test data makes a coin bag, and one whose CorpseModel is no coin bag.
const COIN_BAG_APPEARANCE: i32 = 77;
const OTHER_APPEARANCE: i32 = 5;
/// The coin bag's model (`HandleEmptiedContainer`'s string 0x00B1BD68).
const COIN_BAG_MODEL: &str = "plc_bagcoin03_0";
/// The body bag's money: the template `gen_im_copper.uti` (`MoveLootToBag` 0x006B986F).
const COPPER_ITEM: &str = "gen_im_copper";
/// The events the recorder prints (script.ldf's EVENT_TYPE_INVENTORY_ADDED and _REMOVED).
const ADDED: &str = "6";
const REMOVED: &str = "7";
/// bitm_base's StackSize of the arrows in the test data.
const ARROWS_STACK: i32 = 99;

/// bitm_base: row 2 a sword (does not stack), 27 arrows (99), 17 copper (1,000,000), 50 a vial; the templates; a body
/// bag's controller.
struct Tables;

impl Data for Tables {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
        (table == 6 && column.eq_ignore_ascii_case("StackSize")).then_some(match row {
            27 => ARROWS_STACK,
            17 => 1_000_000,
            _ => 1,
        })
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == apr_base::ID && column == "CorpseModel" && row == COIN_BAG_APPEARANCE)
            .then(|| COIN_BAG_MODEL.to_owned())
    }
    /// A body bag's controller: state 0 offers Action0 (a use), state 1 none.
    fn placeable_state(&self, _: i32, state: i32) -> Option<[i32; 7]> {
        Some([i32::from(state == 0) * 3, 0, 0, 0, 0, 0, 0])
    }
    fn item_template(&self, resref: &str) -> Option<ItemTemplate> {
        let (base, stack, plot, recipe) = match resref {
            "sword" => (2, 1, false, 0),
            "arrows" => (27, ARROWS_STACK, false, 0),
            "gen_im_copper" => (17, 1_000_000, false, 0),
            "vial" => (50, 1, true, 0),
            "recipe_3" => (108, 1, false, 3),
            "recipe_5" => (108, 1, false, 5),
            "recipe_plot" => (108, 1, true, 7),
            _ => return None,
        };
        Some(ItemTemplate {
            base_item: base,
            stack,
            plot,
            tag: resref.into(),
            ability: -1,
            crafting_recipe: recipe,
            ..Default::default()
        })
    }
}

/// "counts_swords"'s ops: prints the event's type, then how many of the tag "sword" its object holds.
fn counts_swords_ops() -> Vec<Op> {
    let int = |i| Op::Const(Value::Int(i));
    let action = |command, args| Op::Action { command, args };
    vec![
        int(0),
        action(GET_CURRENT_EVENT, 0),
        action(GET_EVENT_TYPE, 1),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
        int(0),
        Op::Const(Value::String(Arc::from("sword"))),
        Op::SelfObject,
        action(COUNT_ITEMS_BY_TAG, 2),
        action(INT_TO_STRING, 1),
        action(PRINT_STRING, 2),
    ]
}

/// A hero outside the party and a chest that cannot be added to, both running "counts_swords", on a bench of the loot
/// tables.
struct Scene {
    b: Bench<Tables>,
    hero: u32,
    chest: u32,
}

fn scene() -> Scene {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    for o in [hero, chest] {
        world.script_state_mut(o).unwrap().script = "counts_swords".into();
    }
    if let Some(h) = world.placeable_mut(chest) {
        h.container.cannot_add_items = true;
    }
    let mut b = Bench::over(world, area, Tables);
    b.scripts.add("counts_swords", counts_swords_ops());
    Scene { b, hero, chest }
}

impl Scene {
    /// The hero made a member of the active party.
    fn join(&mut self) {
        crate::game::party::membership::set_follower_state(&mut self.b.w, self.hero, 1);
    }

    /// The hero's backpack filled with swords, after a stack of 10 arrows when `arrows`.
    fn fill(&mut self, arrows: bool) {
        let hero = self.hero;
        if arrows {
            self.b.give(hero, "arrows", 10);
        }
        while self.b.held(hero).len() < BACKPACK_MAX {
            self.b.give(hero, "sword", 1);
        }
    }

    /// A fresh corpse and the chest as its body bag (the bag's +0x664 linking it).
    fn corpse_and_bag(&mut self) -> (u32, u32) {
        let module = self.b.w.module();
        let corpse = self.b.w.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        if let Some(h) = self.b.w.placeable_mut(self.chest) {
            h.container.lootable_object = Some(corpse);
        }
        (corpse, self.chest)
    }

    /// A corpse and the chest as its body bag linked both ways, the corpse dead as `dead` says.
    fn corpse_with_bag(&mut self, dead: bool) -> (u32, u32) {
        let (corpse, bag) = self.corpse_and_bag();
        self.b.w.creature_data_mut(corpse).corpse.body_bag = Some(bag);
        self.b.w.set_dead_for_test(corpse, dead);
        (corpse, bag)
    }

    /// An empty closed body bag of its own linked to a fresh corpse both ways; `coin` gives it the coin bag's model.
    fn emptied_bag(&mut self, coin: bool) -> (u32, u32) {
        let module = self.b.w.module();
        let corpse = self.b.w.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        let bag = self.b.w.add(ObjectType::Placeable, "bag", "bag", module, Vec3::ZERO);
        if let Some(h) = self.b.w.placeable_mut(bag) {
            h.container.lootable_object = Some(corpse);
        }
        if let Some(h) = self.b.w.placeable_mut(bag) {
            h.container.cannot_add_items = true;
        }
        let appearance = if coin { COIN_BAG_APPEARANCE } else { OTHER_APPEARANCE };
        if let Some(h) = self.b.w.placeable_mut(bag) {
            h.container.body_bag_appearance = appearance;
        }
        self.b.w.creature_data_mut(corpse).corpse.body_bag = Some(bag);
        (corpse, bag)
    }

    /// An item made in the corpse's backpack put on it instead, in `slot` of the active set or, with `set`, of that
    /// set.
    fn wear(&mut self, corpse: u32, resref: &str, slot: i32, set: Option<i32>) -> u32 {
        let item = self.b.give(corpse, resref, 1);
        self.b
            .with(|f| crate::game::items::inventory::detach(&mut f.game, item));
        let c = self.b.w.holdings_mut(corpse).unwrap();
        match set {
            Some(set) => c.weapon_sets.insert((set, slot), item),
            None => c.equipped.insert(slot, item),
        };
        self.b.w.item_mut(item).unwrap().owner = corpse;
        item
    }

    fn lootable(&self, o: u32) -> Option<u32> {
        lootable_body_bag(&self.b.w, &self.b.data, o)
    }
}

fn moved(items: Vec<u32>, failed: bool) -> Loot {
    Loot {
        moved: items,
        failed,
        ..Default::default()
    }
}

// The takes.

/// When a take-all is answered, the creature shall immediately move the container's items into its backpack in the
/// container's order, each one's INVENTORY_REMOVED run on the container with the item gone. [HandleMessage 0x006A1FD0,
/// the flags 0x424 at 0x006A2018; MoveItemList 0x00762D60]
#[test]
fn a_take_all_moves_the_containers_items_in_its_order() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let (a, b) = (s.b.give(chest, "sword", 1), s.b.give(chest, "sword", 1));
    assert_eq!(
        s.b.held(chest),
        [b, a],
        "alike swords: the second placed first (FindLocationFor 0x007CA5E0)"
    );
    let (loot, printed) =
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest));
    assert_eq!(loot, moved(vec![b, a], false));
    assert_eq!((s.b.held(hero), s.b.held(chest)), (vec![a, b], vec![]));
    assert_eq!(
        printed,
        [REMOVED, "1", REMOVED, "0"],
        "no ADDED to a creature outside the party"
    );
}

/// If a take-all's move is refused, then the creature shall immediately go on with the items after it and answer
/// failed, listing the items moved alone. [MoveItemList 0x00762D60: the byte cleared at 0x00762E29, the append at
/// 0x00762E41]
#[test]
fn a_refused_move_fails_a_take_all_and_the_rest_go_on() {
    const MIXED: &[&str] = &["sword", "arrows", "vial", COPPER_ITEM, "sword"];
    struct Row {
        case: &'static str,
        items: &'static [&'static str],
        moves: &'static [usize],
    }
    let row = |case, items, moves| Row { case, items, moves };
    let cases = [
        row("refused, then merged", &["sword", "arrows"], &[1]),
        row("merged, then refused", &["arrows", "sword"], &[0]),
        row("merged, plot, copper: no room", MIXED, &[1, 2, 3]),
    ];
    for Row { case, items, moves } in cases {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.fill(true);
        let list: Vec<u32> = items
            .iter()
            .map(|r| {
                // A count of 1 is the template's own stack (CreateItemsFromTemplate 0x00759612): the stacking ones are
                // counted.
                let n = match *r {
                    "arrows" => 5,
                    COPPER_ITEM => 30,
                    _ => 1,
                };
                s.b.with_printed(|f| {
                    crate::game::items::inventory::with_flags(&mut f.game, NO_MERGE, |f| {
                        crate::game::items::inventory::create_items(f, r, chest, n, "", true)
                    })
                })
                .0
            })
            .collect();
        s.b.w.holdings_mut(chest).unwrap().inventory = list.clone();
        let (loot, _) =
            s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest));
        let want: Vec<u32> = moves.iter().map(|i| list[*i]).collect();
        assert_eq!(loot, moved(want.clone(), true), "{case}");
        let left: Vec<u32> = list.iter().copied().filter(|i| !want.contains(i)).collect();
        assert_eq!(sorted(s.b.held(chest)), sorted(left), "{case}");
    }
}

/// When a take-all's container holds nothing, the creature shall immediately answer done with nothing moved; a
/// container that is no item possessor answers failed. [MoveItemList 0x00762D60's byte at 1; HandleMessage 0x006A205B]
#[test]
fn a_take_all_from_nothing_answers_done_and_from_no_possessor_failed() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest))
            .0,
        Loot::default(),
        "an empty chest"
    );
    let area = s.b.w.place(hero).unwrap().area;
    let waypoint = s.b.w.add(ObjectType::Waypoint, "d", "d", area, Vec3::ZERO);
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, waypoint))
            .0,
        moved(vec![], true),
        "a waypoint"
    );
}

/// When a take-all takes from a non-party creature, the creature's copper is in its backpack (`Inventory::Add`
/// 0x00740950 only banks copper for `IsPartyInventory`), so the take-all moves both its items and its copper.
/// [ForScript_MoveAllItems 0x00763570 over CCCreature::GetItemLocation 0x006BA800, Inventory::CreateIterator
/// 0x00740530]
#[test]
fn a_take_all_from_a_non_party_creature_takes_its_copper() {
    let mut s = scene();
    let hero = s.hero;
    let module = s.b.w.module();
    let corpse = s.b.w.add(ObjectType::Creature, "corpse", "corpse", module, Vec3::ZERO);
    let sword = s.b.give(corpse, "sword", 1);
    let copper = s.b.give(corpse, COPPER_ITEM, 30);
    assert_eq!(s.b.held(corpse), [sword, copper]);
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, corpse))
            .0,
        moved(vec![sword, copper], false)
    );
    assert_eq!((s.b.held(corpse), s.b.held(hero)), (vec![], vec![sword, copper]));

    // When the taker is in the party, the corpse's copper is banked into the party purse.
    let mut s = scene();
    s.join();
    let (hero, party) = (s.hero, s.b.w.party());
    let module = s.b.w.module();
    let corpse = s.b.w.add(ObjectType::Creature, "corpse", "corpse", module, Vec3::ZERO);
    let sword = s.b.give(corpse, "sword", 1);
    let copper = s.b.give(corpse, COPPER_ITEM, 30);
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, corpse))
            .0,
        moved(vec![sword, copper], false)
    );
    assert!(s.b.held(corpse).is_empty());
    assert_eq!(s.b.held(party), [sword]);
    assert!(s.b.w.get(copper).is_none());
    assert_eq!(s.b.money(party), 30);
}

/// When a party member takes an item, the creature shall immediately place it in the party's backpack, refused while
/// that holds the party's size of entries, whoever holds them. [the Inventory's +0x28 the party's, CanAdd 0x007CA890]
#[test]
fn a_member_takes_into_the_partys_backpack_against_its_size() {
    let mut s = scene();
    let (hero, chest) = (s.b.w.hero(), s.chest);
    let module = s.b.w.module();
    let follower = s.b.w.add(ObjectType::Creature, "f", "f", module, Vec3::ZERO);
    s.b.w.script_state_mut(hero).unwrap().script = "rec".into();
    crate::game::party::membership::set_follower_state(&mut s.b.w, follower, 2);
    for _ in 0..BACKPACK_MAX - 1 {
        s.b.give(hero, "sword", 1);
    }
    s.b.give(follower, "sword", 1);
    assert_eq!(
        s.b.w.backpack(follower).len(),
        BACKPACK_MAX,
        "the party's, whoever holds them"
    );
    let sword = s.b.give(chest, "sword", 1);
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, follower, chest))
            .0,
        moved(vec![], true)
    );
    assert_eq!(s.b.held(chest), [sword]);
    let party = s.b.w.party();
    let size = BACKPACK_MAX as i32 + 1;
    s.b.w.holdings_mut(party).unwrap().purse.max_slots = size;
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest))
            .0
            .moved,
        [sword],
        "the party's size raised"
    );
    assert_eq!(
        (s.b.w.backpack(follower).len(), s.b.owner(sword)),
        (BACKPACK_MAX + 1, party)
    );
}

/// When a take is answered, the creature shall never raise the party's "items received" alert. [the flags 0x424 of
/// HandleMessage 0x006A1FD0 at 0x006A2018 and of 0x006A70E0 at 0x006A7184; CCParty::OnItemAdded 0x006313A0]
#[test]
fn a_take_raises_no_items_received_alert() {
    for take_all in [true, false] {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.join();
        s.b.give(hero, "vial", 1);
        assert!(
            crate::gui::interface_queues::take_items_alert(&mut s.b.w),
            "an add without 0x4 raises it"
        );
        let sword = s.b.give(chest, "sword", 1);
        let loot =
            s.b.with_printed(|f| {
                if take_all {
                    crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest)
                } else {
                    crate::game::items::loot::acquire_item(&mut f.game, hero, sword)
                }
            })
            .0;
        assert_eq!(loot.moved, [sword], "take all {take_all}");
        assert!(s.b.w.backpack(s.b.w.pack_of(hero)).contains(&sword));
        assert!(
            !crate::gui::interface_queues::take_items_alert(&mut s.b.w),
            "take all {take_all}"
        );
    }
}

/// After a take, the creature shall leave the inventory's flags as they were. [HandleMessage 0x006A1FD0 at
/// 0x006A2118, 0x006A70E0 at 0x006A729B, 0x0074FCC0 at 0x0074FD7E]
#[test]
fn a_take_puts_the_inventory_flags_back() {
    /// Which take: the take-all, the take-one, the container's take, the container's take of no item.
    enum Take {
        All,
        One,
        Containers,
        NoItem,
    }
    let cases = [
        ("take all", Take::All, NO_MERGE),
        ("take one", Take::One, 0),
        ("the container's take", Take::Containers, NO_ALERT),
        ("no item", Take::NoItem, 0),
    ];
    for (case, take, flags) in cases {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let in_chest = s.b.give(chest, "sword", 1);
        let in_pack = s.b.give(hero, "sword", 1);
        s.b.w.inventory_flags_mut().0 = flags;
        s.b.with_printed(|f| match take {
            Take::All => crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest),
            Take::One => crate::game::items::loot::acquire_item(&mut f.game, hero, in_chest),
            Take::Containers => container_acquire_item(&mut f.game, chest, in_pack),
            Take::NoItem => container_acquire_item(&mut f.game, chest, 99_999),
        });
        assert_eq!(s.b.w.inventory_flags().0, flags, "{case}");
    }
}

/// When a take-one names an item, the creature shall immediately move it whole from whoever holds it into its own
/// backpack and answer done. [HandleMessage_AcquireItemMessage 0x006A70E0; ForScript_MoveItem 0x007633F0 at 0x00763462]
#[test]
fn a_take_one_moves_the_whole_item_into_the_creatures_backpack() {
    for (resref, n) in [("sword", 1), ("arrows", 5)] {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let item = s.b.give(chest, resref, n);
        let other = s.b.give(chest, "vial", 1);
        let loot =
            s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, item))
                .0;
        assert_eq!((loot.moved, loot.failed), (vec![item], false), "{resref}");
        assert_eq!((s.b.held(hero), s.b.held(chest)), (vec![item], vec![other]), "{resref}");
        assert_eq!((s.b.owner(item), s.b.stack(item)), (hero, n), "{resref}");
    }
}

/// When a take-one names an item that exists, the creature shall immediately give the Click (row 0x12) to play, done
/// or refused; for an id of no item it shall move nothing and give no sound. [HandleMessage_AcquireItemMessage
/// 0x006A7137, 0x006A7164 before the move]
#[test]
fn a_take_one_clicks_for_an_item_that_exists() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let sword = s.b.give(chest, "sword", 1);
    let (loot, printed) =
        s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, 99_999));
    assert_eq!(
        (loot, printed, s.b.held(chest)),
        (Loot::default(), vec![], vec![sword]),
        "no item"
    );
    let loot =
        s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, sword))
            .0;
    let click = Some(ACQUIRE_ITEM_CLICK);
    assert_eq!(
        loot,
        Loot {
            moved: vec![sword],
            failed: false,
            sound_row: click
        },
        "done"
    );
    s.fill(false);
    let another = s.b.give(chest, "sword", 1);
    let loot =
        s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, another))
            .0;
    assert_eq!((loot.failed, loot.sound_row), (true, click), "refused");
}

/// If a take-one's move is refused by a full backpack, then the creature shall immediately answer failed, for the
/// host's full-pack flash, the item left with its holder. [HandleMessage_AcquireItemMessage 0x006A71C7]
#[test]
fn a_take_one_refused_answers_failed() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    s.fill(false);
    let sword = s.b.give(chest, "sword", 1);
    let loot =
        s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, sword))
            .0;
    assert_eq!((loot.failed, loot.moved), (true, vec![]));
    assert_eq!((s.b.held(chest), s.b.owner(sword)), (vec![sword], chest));
}

/// When a take-one moves an item, the creature shall immediately have its holder's INVENTORY_REMOVED run, the item
/// already gone from it. [HandleMessage_AcquireItemMessage: the 0x400 of the flags 0x424, 0x006A7184]
#[test]
fn a_take_ones_removal_runs_on_the_holder_at_once() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let sword = s.b.give(chest, "sword", 1);
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, sword))
            .1,
        [REMOVED, "0"]
    );
}

/// When the container's take names an item, the placeable shall immediately move it from its holder into its own
/// inventory, giving no sound. [CCPlaceable::HandleMessage_AcquireItemMessage 0x0074FCC0, ForScript_MoveItem
/// 0x007633F0]
#[test]
fn the_containers_take_moves_the_item_into_it() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let (a, b) = (s.b.give(chest, "sword", 1), s.b.give(chest, "sword", 1));
    s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, b));
    assert_eq!(
        s.b.with_printed(|f| container_acquire_item(&mut f.game, chest, b)).0,
        moved(vec![b], false)
    );
    assert_eq!(
        (s.b.held(chest), s.b.held(hero)),
        (vec![b, a], vec![]),
        "b back before a, the swords alike"
    );
    let sword = s.b.give(hero, "sword", 1);
    assert_eq!(
        s.b.with_printed(|f| container_acquire_item(&mut f.game, chest, sword))
            .0,
        moved(vec![sword], false)
    );
    assert_eq!(s.b.owner(sword), chest);
}

/// When the container's take moves an item, the placeable shall immediately have its INVENTORY_ADDED run, the item
/// already in it. [HandleMessage_AcquireItemMessage 0x0074FCC0: 0x400 or'd in at 0x0074FD1B]
#[test]
fn the_containers_addition_runs_on_it_at_once() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let sword = s.b.give(hero, "sword", 1);
    let printed =
        s.b.with_printed(|f| container_acquire_item(&mut f.game, chest, sword))
            .1;
    assert_eq!(printed, [ADDED, "1"], "no REMOVED from a creature outside the party");
}

/// If the container is full or the id names no item, then the placeable shall immediately move nothing and run
/// no event, the item left with its holder, a full container answering failed. [0x0074FCC0: 0x0074FD0B, 0x0074FD68]
#[test]
fn the_containers_take_of_nothing_or_into_a_full_container_moves_nothing() {
    for full in [false, true] {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        if full {
            for _ in 0..BACKPACK_MAX {
                s.b.give(chest, "sword", 1);
            }
        }
        let sword = s.b.give(hero, "sword", 1);
        let stock = s.b.held(chest);
        let named = if full { sword } else { 99_999 };
        let (loot, printed) = s.b.with_printed(|f| container_acquire_item(&mut f.game, chest, named));
        assert_eq!((loot, printed), (moved(vec![], full), vec![]), "full {full}");
        assert_eq!(
            (s.b.held(hero), s.b.held(chest), s.b.owner(sword)),
            (vec![sword], stock, hero),
            "full {full}"
        );
    }
}

// A body bag's fill.

/// When a body bag is filled, the creature shall immediately destroy the made ammunition of every weapon set, none of
/// it reaching the bag. [MoveLootToBag 0x006B9665..0x006B9680, DestroyMadeAmmo 0x006A5CD0]
#[test]
fn a_fill_destroys_every_sets_made_ammunition_first() {
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let active = s.wear(corpse, "arrows", SLOT_RANGEDAMMO, None);
    let other = s.wear(corpse, "arrows", SLOT_RANGEDAMMO, Some(1));
    for ammo in [active, other] {
        s.b.w.item_mut(ammo).unwrap().made = true;
    }
    s.b.with_printed(|f| fill_body_bag(&mut f.game, bag));
    assert!(s.b.gone(active) && s.b.gone(other));
    assert!(s.b.held(bag).is_empty());
}

/// When a body bag is filled, the creature shall immediately move into it each droppable item of its pack, then of its
/// plot items, then of every weapon set, keeping the rest. [MoveLootToBag 0x006B96EE..0x006B97FC,
/// Inventory::CreateIterator 0x00740530, ForScript_MoveItemList 0x007634B0]
#[test]
fn a_fill_moves_every_droppable_item_into_the_bag() {
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let (a, kept) = (s.b.give(corpse, "sword", 1), s.b.give(corpse, "sword", 1));
    let (b, c) = (s.b.give(corpse, "arrows", 5), s.b.give(corpse, "sword", 1));
    s.b.w.item_mut(kept).unwrap().droppable = false;
    let copper = s.b.give(corpse, COPPER_ITEM, 40);
    let worn = s.wear(corpse, "sword", SLOT_MAIN, None);
    let other_set = s.wear(corpse, "arrows", SLOT_RANGEDAMMO, Some(1));
    let kept_on = s.wear(corpse, "sword", SLOT_MAIN, Some(1));
    s.b.w.item_mut(kept_on).unwrap().droppable = false;
    s.b.with_printed(|f| fill_body_bag(&mut f.game, bag));
    let held = s.b.w.backpack(bag).to_vec();
    assert!(
        [a, b, c, copper, worn, other_set].iter().all(|i| held.contains(i)),
        "a copper item as any other"
    );
    assert_eq!(s.b.stack(copper), 40);
    assert_eq!(s.b.held(corpse), [kept]);
    let body = s.b.w.holdings(corpse).unwrap();
    assert!(body.equipped.is_empty());
    assert_eq!(body.weapon_sets.values().copied().collect::<Vec<_>>(), [kept_on]);
    s.b.with_printed(|f| fill_body_bag(&mut f.game, corpse));
    assert_eq!(s.b.held(corpse), [kept], "what is no body bag is filled with nothing");
    // The plot items after the pack's: with room for one, the sword takes it though the vial is first in the list.
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let vial = s.b.give(corpse, "vial", 1);
    let sword = s.b.give(corpse, "sword", 1);
    s.b.w.holdings_mut(corpse).unwrap().inventory = vec![vial, sword];
    s.b.w.set_max_slots(bag, 1);
    s.b.with_printed(|f| fill_body_bag(&mut f.game, bag));
    assert_eq!(
        (s.b.w.backpack(bag), s.b.w.backpack(corpse)),
        (&[sword][..], &[vial][..])
    );
    s.b.w.set_max_slots(bag, BACKPACK_MAX as i32);
    s.b.with_printed(|f| fill_body_bag(&mut f.game, bag));
    assert!(s.b.w.backpack(bag).contains(&vial), "a droppable plot item moves too");
}

/// When a body bag is filled from a creature with money, the creature shall immediately make its money a copper item of
/// the copper template, moved into the bag, and set its purse to 0. [MoveLootToBag 0x006B984F..0x006B988B,
/// CreateItemsFromTemplate 0x007595A0, Money::Subtract 0x007CA020]
#[test]
fn a_fill_moves_the_creatures_money_in_as_copper() {
    struct Row {
        case: &'static str,
        purses: &'static [i32],
        copper: Option<i32>,
        purse: i32,
    }
    let row = |case, purses, copper, purse| Row {
        case,
        purses,
        copper,
        purse,
    };
    let cases = [
        row("one fill", &[250], Some(250), 0),
        row("merged onto the bag's copper", &[250, 30], Some(280), 0),
        row("no money: no copper", &[0], None, 0),
        row("a negative purse: no copper, kept", &[-5], None, -5),
    ];
    for Row {
        case,
        purses,
        copper,
        purse,
    } in cases
    {
        let mut s = scene();
        let (corpse, bag) = s.corpse_and_bag();
        for p in purses {
            s.b.w.set_money(corpse, *p);
            crate::game::party::member_gui_stats::take_money_changed(&mut s.b.w, corpse);
            s.b.with_printed(|f| fill_body_bag(&mut f.game, bag));
        }
        let held = s.b.w.backpack(bag).to_vec();
        let stacks: Vec<i32> = held.iter().map(|i| s.b.stack(*i)).collect();
        assert_eq!(stacks, copper.into_iter().collect::<Vec<_>>(), "{case}");
        assert_eq!(s.b.w.money(corpse), purse, "{case}");
        if let Some(&item) = held.first() {
            let data = s.b.w.item(item).unwrap();
            assert_eq!(
                (data.droppable, data.owner),
                (false, bag),
                "{case}: the template's own item"
            );
            assert_eq!(s.b.w.get(item).unwrap().resref, COPPER_ITEM, "{case}");
            assert!(
                crate::game::party::member_gui_stats::take_money_changed(&mut s.b.w, corpse),
                "{case}"
            );
        }
    }
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let sword = s.b.give(bag, "sword", 1);
    s.b.w.set_max_slots(bag, 1);
    s.b.w.set_money(corpse, 50);
    s.b.with_printed(|f| fill_body_bag(&mut f.game, bag));
    assert_eq!(
        (s.b.held(bag), s.b.w.money(corpse)),
        (vec![sword], 0),
        "a full bag: no copper, the purse 0 all the same"
    );
}

/// When a body bag is filled, the creature shall immediately queue the bag's INVENTORY_ADDED for each item, int 0 at 0,
/// none run before the fill returns. [MoveLootToBag: no 0x400 set before 0x006B971A]
#[test]
fn a_fill_queues_the_bags_additions() {
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let sword = s.b.give(corpse, "sword", 1);
    s.b.w.truncate_queue(0);
    let ((), printed) = s.b.with_printed(|f| fill_body_bag(&mut f.game, bag));
    assert!(printed.is_empty());
    let added: Vec<_> =
        s.b.w
            .pending_events()
            .iter()
            .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED)
            .map(|(to, q)| (*to, q.event.data.objects().to_vec(), q.event.data.ints().to_vec()))
            .collect();
    assert_eq!(added, [(bag, vec![sword], vec![0])]);
}

/// When an item is removed from a creature's inventory, the inventory shall immediately take it out of the pack, a plot
/// item alike, and a copper item as an item, its purse untouched. [Inventory::Remove 0x00740300: 0x00740366,
/// 0x0074038D, 0x007403EB]
#[test]
fn an_item_removed_from_a_creature_leaves_its_pack() {
    // (case, the item, its stack)
    let cases = [
        ("an ordinary item", "sword", 1),
        ("a plot item", "vial", 1),
        ("a copper item", COPPER_ITEM, 40),
    ];
    for (case, resref, n) in cases {
        let mut s = scene();
        let (corpse, _) = s.corpse_and_bag();
        s.b.w.set_money(corpse, 70);
        let item = s.b.give(corpse, resref, n);
        let arrows = s.b.give(corpse, "arrows", 5);
        assert_eq!(
            s.b.with_printed(|f| crate::game::items::inventory::remove_item(&mut f.game, item, -1))
                .0,
            n,
            "{case}"
        );
        assert!(s.b.gone(item), "{case}");
        assert_eq!(
            (s.b.w.backpack(corpse), s.b.w.money(corpse)),
            (&[arrows][..], 70),
            "{case}"
        );
    }
}

/// When a script removes an item, the item shall stay an object until its destroy is delivered
/// (`REMOVEITEMFROMINVENTORY` 0x0066C400 asks the item's slot 0x198 with 0, `CCItem::ForScript_DestroyObject`
/// 0x00752C90): the holder's INVENTORY_REMOVED is queued ahead of the event 0xB, so its handler reads the item.
#[test]
fn a_removed_item_is_an_object_until_its_destroy_is_delivered() {
    let mut s = scene();
    let chest = s.b.chest();
    let item = s.b.give(chest, "sword", 1);
    let queued = s.b.w.pending_events().len();
    s.b.with(|f| crate::game::items::inventory::remove_item(&mut f.game, item, -1));
    assert!(!s.b.w.backpack(chest).contains(&item), "out of the chest");
    assert!(s.b.w.get(item).is_some(), "still an object for the removal's handler");
    let kinds: Vec<i32> = s.b.w.pending_events()[queued..]
        .iter()
        .filter(|(to, _)| [chest, item].contains(to))
        .map(|(_, q)| q.event.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            crate::game::items::EVENT_INVENTORY_REMOVED,
            crate::world::destroy::DESTROY_EVENT
        ],
        "INVENTORY_REMOVED to the chest, then the item's destroy"
    );
    crate::world::destroy::deliver(&mut s.b.w, item);
    assert!(s.b.w.get(item).is_none(), "destroyed when its event is delivered");
}

// An emptied container.

/// When a body bag that cannot be added to is emptied, the placeable shall immediately make itself not interactive; a
/// container that can be added to, or that keeps items, stays as it was. [HandleEmptiedContainer 0x0074E710, its
/// +0x618]
#[test]
fn an_emptied_body_bag_is_made_not_interactive() {
    let cases = [
        ("emptied by a take-all", BODY_BAG, TAKE_ALL, EMPTIED, 0),
        ("its panel closed empty", BODY_BAG, CLOSE_PANEL, EMPTIED, 0),
        ("closed with items left", CONTAINER, CLOSE_PANEL, ITEMS_LEFT, 1),
        ("one that can be added to", CONTAINER, TAKE_ALL, EMPTIED, 1),
    ];
    for (case, bag_of_a_corpse, take_all, left, interactive) in cases {
        let mut s = scene();
        let (hero, bag) = (s.hero, s.chest);
        if bag_of_a_corpse {
            s.corpse_and_bag();
        } else if !left && let Some(h) = s.b.w.placeable_mut(bag) {
            h.container.cannot_add_items = false;
        }
        if left || take_all {
            s.b.give(bag, "sword", 1);
        }
        if take_all {
            s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, bag));
        } else {
            s.b.with_printed(|f| crate::game::items::loot::close_container(&mut f.game, bag));
        }
        assert_eq!(
            Some(i32::from(s.b.w.standing(bag).unwrap().interaction.interactive)),
            Some(interactive),
            "{case}"
        );
    }
}

/// If an emptied body bag's corpse model is the coin bag, then the placeable shall immediately queue its own destroy,
/// and be destroyed when that event falls due. [HandleEmptiedContainer 0x0074E710 at 0x0074E77C, GetBodyBagModelName
/// 0x0074CB80 at 0x0074E7A5, `ForScript_DestroyObject(0)` 0x00696A60]
#[test]
fn an_emptied_coin_bag_is_destroyed() {
    let (coin, other) = (Some(COIN_BAG_APPEARANCE), Some(OTHER_APPEARANCE));
    let cases = [
        ("the coin bag's model", LINKED, coin, DESTROYED),
        ("another corpse model", LINKED, other, KEPT),
        ("none linked", UNLINKED, None, KEPT),
    ];
    for (case, linked, appearance, destroyed) in cases {
        let mut s = scene();
        let hero = s.hero;
        let module = s.b.w.module();
        let corpse = s.b.w.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        let bag = s.b.w.add(ObjectType::Placeable, "bag", "bag", module, Vec3::ZERO);
        if let Some(h) = s.b.w.placeable_mut(bag) {
            h.container.cannot_add_items = true;
        }
        if linked && let Some(h) = s.b.w.placeable_mut(bag) {
            h.container.lootable_object = Some(corpse);
        }
        if let Some(a) = appearance
            && let Some(h) = s.b.w.placeable_mut(bag)
        {
            h.container.body_bag_appearance = a;
        }
        s.b.give(bag, "arrows", 3);
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, bag));
        let pending = s.b.w.activity(bag).is_some_and(|a| a.destroy_pending);
        assert_eq!(pending, destroyed, "{case}: the destroy queued");
        assert!(s.b.w.get(bag).is_some(), "{case}: there until the event falls due");
        s.b.w.destroy_due();
        assert_eq!(s.b.w.get(bag).is_none(), destroyed, "{case}");
    }
}

/// When an item leaves a coin bag or a container destroyed when empty and leaves it empty, the container shall queue
/// its destroy behind the INVENTORY_REMOVED the removal queued, once, and shall still be there until the destroy falls
/// due. [OnItemRemoved 0x0074FC60: `ItemPossessor::OnItemRemoved` then HandleEmptiedContainer 0x0074E710; its two
/// `ForScript_DestroyObject(0)` calls 0x00696A60, the second finding the flag set]
#[test]
fn an_emptied_containers_destroy_is_queued_behind_the_removal() {
    for (case, coin) in [("a coin bag", true), ("destroyed when empty", false)] {
        let mut s = scene();
        let (_, bag) = s.emptied_bag(coin);
        if let Some(h) = s.b.w.placeable_mut(bag) {
            h.container.die_when_empty = true;
        }
        let item = s.b.give(bag, "sword", 1);
        s.b.w.inventory_flags_mut().0 = 0;
        let before = s.b.w.pending_events().len();
        s.b.with(|f| crate::game::items::inventory::remove_item(&mut f.game, item, 1));
        let to_bag: Vec<(i32, Option<i32>)> =
            s.b.w
                .pending_events()
                .into_iter()
                .skip(before)
                .filter(|(to, _)| *to == bag)
                .map(|(_, q)| (q.event.kind, q.event.plain))
                .collect();
        assert_eq!(
            to_bag,
            [
                (crate::scripting::event_types::inventory_removed::KIND, None),
                (
                    crate::world::destroy::DESTROY_EVENT,
                    Some(crate::world::destroy::DESTROY_EVENT)
                ),
            ],
            "{case}"
        );
        assert!(s.b.w.get(bag).is_some(), "{case}");
    }
}

/// When a body bag is emptied, its creature shall immediately be made not interactive. [HandleEmptiedBodyBag
/// 0x006A93F8..0x006A93FC]
#[test]
fn an_emptied_body_bags_creature_is_made_not_interactive() {
    /// How the bag is emptied: its handling run, its panel closed empty, a take-all.
    enum How {
        Emptied,
        Closed,
        TakeAll,
    }
    for (case, how) in [
        ("emptied", How::Emptied),
        ("its panel closed empty", How::Closed),
        ("by a take-all", How::TakeAll),
    ] {
        let mut s = scene();
        let (corpse, bag) = s.emptied_bag(false);
        s.b.w.standing_mut(corpse).unwrap().interaction.interactive = true;
        let hero = s.hero;
        match how {
            How::Emptied => {
                s.b.with_printed(|f| crate::game::items::loot::emptied(&mut f.game, bag));
            }
            How::Closed => {
                s.b.with_printed(|f| crate::game::items::loot::close_container(&mut f.game, bag));
            }
            How::TakeAll => {
                s.b.give(bag, "sword", 1);
                drop(s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, bag)));
            }
        }
        assert_eq!(
            i32::from(s.b.w.standing(corpse).unwrap().interaction.interactive),
            0,
            "{case}"
        );
    }
}

/// When a body bag is emptied, its creature shall immediately lose its valid innate effects of type 2, keeping the
/// others. [HandleEmptiedBodyBag 0x006A93F3, RemoveInnateType2Effects]
#[test]
fn an_emptied_body_bags_creature_loses_its_innate_type_2_effects() {
    use crate::game::effects::{DURATION_INNATE, EffectData, shimmer::TYPE_INTERACTIVE_MARKER};
    let mut s = scene();
    let (corpse, bag) = s.emptied_bag(false);
    let innate = |id: i32, kind: i32| EffectData {
        id,
        kind,
        duration_type: DURATION_INNATE,
        ..Default::default()
    };
    *s.b.w.effects_mut(corpse).unwrap() = vec![
        innate(1, TYPE_INTERACTIVE_MARKER),
        innate(2, TYPE_INTERACTIVE_MARKER + 1),
    ]
    .into();
    s.b.with_printed(|f| crate::game::items::loot::emptied(&mut f.game, bag));
    let effects = s.b.w.effects(corpse).unwrap();
    let left: Vec<i32> = effects.iter().filter(|e| !e.invalid).map(|e| e.id).collect();
    assert_eq!(left, [2]);
}

/// When a body bag is emptied, its creature shall immediately start decaying if it may decay. [HandleEmptiedBodyBag
/// 0x006A9412..0x006A9426: CanCorpseDecay, SetDecayDelay(0)]
#[test]
fn an_emptied_body_bags_creature_starts_decaying_if_it_may() {
    let cases = [
        ("a creature that may decay", MAY_DECAY, DECAYS),
        ("a non-combatant", NON_COMBATANT, NO_DECAY),
    ];
    for (case, combatant, decays) in cases {
        let mut s = scene();
        let (corpse, bag) = s.emptied_bag(false);
        if combatant {
            s.b.w.creature_data_mut(corpse).profile.combatant = 1;
        }
        assert!(!s.b.w.creature_data(corpse).decay.delay_set, "{case}");
        s.b.with_printed(|f| crate::game::items::loot::emptied(&mut f.game, bag));
        assert_eq!(
            (
                s.b.w.creature_data(corpse).decay.delay_set,
                i32::from(s.b.w.standing(corpse).unwrap().interaction.interactive)
            ),
            (decays, 0),
            "{case}"
        );
    }
}

/// When a coin bag is emptied, its creature shall immediately forget its bag; an emptied bag of another model stays its
/// creature's. [HandleEmptiedBodyBag 0x006A9401..0x006A9408, the creature's +0x790]
#[test]
fn an_emptied_coin_bags_creature_forgets_it() {
    for coin in [true, false] {
        let mut s = scene();
        let (corpse, bag) = s.emptied_bag(coin);
        s.b.with_printed(|f| crate::game::items::loot::emptied(&mut f.game, bag));
        let link = s.b.w.creature_data(corpse).corpse.body_bag.map(|o| o as i32);
        assert_eq!(link, (!coin).then_some(bag as i32), "coin {coin}");
    }
}

// The lootable test.

/// When asked for its lootable body bag, the creature shall immediately answer its bag if it is dead, the bag a
/// placeable whose state offers an action, with loot on it or any item in the bag; else none. [HasLootableBodyBag
/// 0x006AB100: 0x006AB10F, 0x006AB12C, 0x006AB13F, HasLootableItems 0x006A90D0 at 0x006AB14F, 0x006AB165]
#[test]
fn a_creature_has_a_lootable_body_bag_while_dead_with_loot() {
    let mut s = scene();
    let (corpse, bag) = s.corpse_with_bag(true);
    assert_eq!(s.lootable(corpse), None, "nothing on the corpse or in the bag");
    s.b.w.set_money(corpse, 1);
    assert_eq!(s.lootable(corpse), Some(bag), "its money");
    s.b.w.set_dead_for_test(corpse, false);
    assert_eq!(s.lootable(corpse), None, "alive");
    s.b.w.set_dead_for_test(corpse, true);
    s.b.w.set_money(corpse, 0);
    let sword = s.b.give(corpse, "sword", 1);
    assert_eq!(s.lootable(corpse), Some(bag), "a droppable item");
    s.b.w.item_mut(sword).unwrap().droppable = false;
    assert_eq!(s.lootable(corpse), None, "an item not droppable is no loot of its own");
    let in_bag = s.b.give(bag, "sword", 1);
    s.b.w.item_mut(in_bag).unwrap().droppable = false;
    s.b.w.standing_mut(bag).unwrap().interaction.interactive = false;
    assert_eq!(
        s.lootable(corpse),
        Some(bag),
        "any item in the bag, the bag not interactive"
    );
    s.b.w.placeable_mut(bag).unwrap().load(1);
    assert_eq!(s.lootable(corpse), None, "the bag's state offers no action");
    s.b.w.placeable_mut(bag).unwrap().load(0);
    assert_eq!(
        lootable_body_bag(&s.b.w, &crate::game::NoTables, corpse),
        None,
        "no state tables"
    );
    assert_eq!(s.lootable(bag), None, "no creature");
    let hero = s.hero;
    s.b.w.creature_data_mut(corpse).corpse.body_bag = Some(hero);
    assert_eq!(s.lootable(corpse), None, "a creature recorded as the bag");
    s.b.w.creature_data_mut(corpse).corpse.body_bag = None;
    assert_eq!(s.lootable(corpse), None, "no bag recorded");
    s.b.w.creature_data_mut(corpse).corpse.body_bag = Some(bag);
    s.b.w.destroy(bag);
    assert_eq!(s.lootable(corpse), None, "the bag gone");
    // Through a fill and a take-all: the bag while it holds the loot, none once emptied.
    let mut s = scene();
    let (corpse, bag) = s.corpse_with_bag(true);
    s.b.w.standing_mut(bag).unwrap().interaction.interactive = true;
    s.b.give(corpse, "sword", 1);
    s.b.with_printed(|f| fill_body_bag(&mut f.game, bag));
    assert_eq!(s.lootable(corpse), Some(bag), "the loot in the bag");
    let hero = s.hero;
    s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, bag));
    assert_eq!(s.lootable(corpse), None, "emptied");
}

// What an Inventory makes of what arrives.

/// When copper arrives in a party member's inventory, the inventory shall immediately add its stack to the party's
/// money and keep no item, raising no INVENTORY_ADDED. [Inventory::Add 0x00740950: 0x00740A07, 0x00740A56]
#[test]
fn copper_into_a_party_member_is_the_partys_money() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    s.join();
    let party = s.b.w.pack_of(hero);
    // (case, the stack made, the money after)
    let cases = [
        ("a stack", 250, 250),
        ("more than one stack's size", 1_500_000, 1_500_250),
    ];
    for (case, n, total) in cases {
        s.b.w.truncate_queue(0);
        let id = s.b.give(hero, COPPER_ITEM, n);
        assert_ne!(id, OBJECT_INVALID, "{case}");
        assert!(s.b.w.get(id).is_none() && s.b.w.backpack(hero).is_empty(), "{case}");
        assert_eq!(s.b.money(party), total, "{case}");
        let added =
            s.b.w
                .pending_events()
                .iter()
                .any(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED);
        assert!(!added, "{case}");
    }
    let copper = s.b.give(chest, COPPER_ITEM, 30);
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest))
            .0
            .moved,
        [copper],
        "taken from a chest"
    );
    assert!(s.b.w.get(copper).is_none());
    assert_eq!(s.b.money(party), 1_500_280);
}

/// If copper or a recipe arriving is a plot item, or copper arrives at a creature outside the pool, then the inventory
/// shall immediately keep it as an item in the pack. [Inventory::Add 0x00740950, the plot branch at 0x007409CA]
#[test]
fn plot_copper_plot_recipes_and_copper_outside_the_pool_stay_items() {
    let cases = [
        ("plot copper into a member", MEMBER, COPPER_ITEM, 250, PLOT),
        ("a plot recipe outside the pool", OUTSIDE, "recipe_plot", 1, NOT_PLOT),
        ("copper outside the pool", OUTSIDE, COPPER_ITEM, 250, NOT_PLOT),
    ];
    for (case, member, resref, n, plot) in cases {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        if member {
            s.join();
        }
        let item = s.b.give(chest, resref, n);
        if plot {
            s.b.w.item_mut(item).unwrap().plot = true;
        }
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest));
        let pack = s.b.w.pack_of(hero);
        assert!(
            s.b.w.get(item).is_some() && s.b.w.backpack(pack).contains(&item),
            "{case}"
        );
        assert_eq!((s.b.stack(item), s.b.money(pack)), (n, 0), "{case}");
    }
    let mut s = scene();
    let hero = s.hero;
    let queued = s.b.w.queue_len();
    let id = s.b.give(hero, COPPER_ITEM, 250);
    assert_eq!(
        (s.b.w.backpack(hero), s.b.stack(id)),
        (&[id][..], 250),
        "copper made on a creature outside the pool"
    );
    let plot = s.b.give(hero, "recipe_plot", 1);
    assert_eq!(s.b.w.backpack(hero), [id, plot], "a plot recipe made on it");
    assert_eq!(s.b.w.queue_len(), queued, "no event outside the party");
}

/// When an item neither copper nor a recipe arrives in a party member's inventory, the inventory shall immediately
/// place it in the pack and queue INVENTORY_ADDED. [Inventory::Add 0x00740950, the Backpack's add at 0x00740AAD]
#[test]
fn any_other_item_into_a_party_member_is_placed_and_heard() {
    let mut s = scene();
    let hero = s.hero;
    s.join();
    s.b.w.truncate_queue(0);
    let sword = s.b.give(hero, "sword", 1);
    assert!(s.b.w.backpack(s.b.w.pack_of(hero)).contains(&sword));
    assert!(
        s.b.w
            .pending_events()
            .iter()
            .any(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED)
    );
    assert_eq!(s.b.money(s.b.w.pack_of(hero)), 0);
}

/// When a recipe item arrives in an inventory, the inventory shall immediately append its recipe to its list unless
/// listed, the party's for a member, keeping no item and raising no event or alert. [Inventory::Add 0x00740950 at
/// 0x00740A58, LearnRecipe 0x007408B0, ECDynArray::IndexOf 0x00768B80]
#[test]
fn a_recipe_item_is_learnt_into_its_inventorys_list() {
    struct Row {
        case: &'static str,
        member: bool,
        before: &'static [i32],
        resref: &'static str,
        after: &'static [i32],
    }
    let row = |case, member, before, resref, after| Row {
        case,
        member,
        before,
        resref,
        after,
    };
    let cases = [
        row("a new recipe", MEMBER, &[], "recipe_5", &[5]),
        row("appended after those known", MEMBER, &[1, 2], "recipe_3", &[1, 2, 3]),
        row("known anywhere in the list", MEMBER, &[5, 1, 2], "recipe_5", &[5, 1, 2]),
        row("outside the pool: the creature's own", OUTSIDE, &[], "recipe_3", &[3]),
    ];
    for Row {
        case,
        member,
        before,
        resref,
        after,
    } in cases
    {
        let mut s = scene();
        let hero = s.hero;
        if member {
            s.join();
        }
        *s.b.w.party_recipes_mut() = before.to_vec();
        let queued = s.b.w.queue_len();
        let id = s.b.give(hero, resref, 1);
        assert!(s.b.w.get(id).is_none() && s.b.w.backpack(hero).is_empty(), "{case}");
        let list = if member {
            s.b.w.party_recipes().to_vec()
        } else {
            s.b.w.holdings(hero).unwrap().recipes.clone()
        };
        assert_eq!(list, after, "{case}");
        assert_eq!(
            (
                s.b.w.queue_len(),
                crate::gui::interface_queues::items_alert_told(&s.b.w)
            ),
            (queued, false),
            "{case}"
        );
        if !member {
            assert!(s.b.w.party_recipes().is_empty(), "{case}: not the party's");
        }
    }
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    s.join();
    s.b.give(hero, "recipe_5", 1);
    let loot = s.b.give(chest, "recipe_3", 1);
    assert_eq!(s.b.held(chest), [loot], "a placeable keeps it as an item");
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, loot))
            .0
            .moved,
        [loot]
    );
    assert!(s.b.w.get(loot).is_none());
    assert_eq!(s.b.w.party_recipes(), [5, 3], "in the order learnt");
}

// How a location merges.

/// When a stackable item arrives where like entries are, the item location shall immediately fill each to its StackSize
/// in order and leave the rest to be placed; an infinite entry takes all, unchanged. [ItemLocation::Add 0x00762240,
/// CCItem::CanStack 0x00755CB0]
#[test]
fn an_arriving_stack_fills_its_like_entries_to_their_size() {
    let most = ARROWS_STACK;
    let (low, top, full) = ([most - 2, most - 1], [most - 1, most], [most, most]);
    let cases = [
        ("two, one, the rest", low, FINITE, 5, REST_LEFT, full, 2),
        ("one fits whole", top, FINITE, 1, ALL_MERGED, full, 0),
        ("an infinite entry", top, INFINITE, 3, ALL_MERGED, top, 0),
    ];
    for (case, entries, infinite, arriving, all, after, rest) in cases {
        let mut s = scene();
        let hero = s.hero;
        let first = s.b.give(hero, "arrows", 1);
        let data = s.b.w.item_mut(first).unwrap();
        data.stack = entries[0];
        data.props.infinite = infinite;
        let second =
            s.b.with_printed(|f| {
                crate::game::items::inventory::with_flags(&mut f.game, NO_MERGE, |f| {
                    crate::game::items::inventory::create_items(f, "arrows", hero, entries[1], "", true)
                })
            })
            .0;
        let module = s.b.w.module();
        let holder = s.b.w.add(ObjectType::Placeable, "h", "h", module, Vec3::ZERO);
        let item = s.b.give(holder, "arrows", 1);
        s.b.w.item_mut(item).unwrap().stack = arriving;
        assert_eq!(
            s.b.with_printed(|f| crate::game::items::stacking::merge_onto_stacks(
                f.game.world,
                f.game.tables,
                hero,
                item
            ))
            .0,
            all,
            "{case}"
        );
        assert_eq!([s.b.stack(first), s.b.stack(second)], after, "{case}");
        if !all {
            assert_eq!(s.b.stack(item), rest, "{case}");
        }
    }
}

/// When an item arrives, the item location shall immediately merge it only onto another entry of the same tag,
/// material, ability, mark, damaged, indestructible and properties, its template not compared. [CCItem::CanStack
/// 0x00755CB0, 0x00755AD2; ItemLocation::Add 0x00762240 passing the item's own cell]
#[test]
fn an_item_merges_only_onto_its_like() {
    use crate::world::World;
    type Change = fn(&mut World, u32);
    fn data(w: &mut World, o: u32) -> &mut crate::game::items::ItemData {
        w.item_mut(o).unwrap()
    }
    fn other_template(w: &mut World, o: u32) {
        w.get_mut(o).unwrap().resref = "other_arrows".into();
    }
    fn other_case(w: &mut World, o: u32) {
        w.get_mut(o).unwrap().tag = "ARROWS".into();
    }
    fn other_material(w: &mut World, o: u32) {
        data(w, o).material = 3;
    }
    fn other_ability(w: &mut World, o: u32) {
        data(w, o).ability = 7;
    }
    fn marked(w: &mut World, o: u32) {
        data(w, o).store_mark = crate::game::store::StoreMark::Bought;
    }
    fn damaged(w: &mut World, o: u32) {
        data(w, o).damaged = 1;
    }
    fn indestructible(w: &mut World, o: u32) {
        data(w, o).indestructible = true;
    }
    fn other_properties(w: &mut World, o: u32) {
        data(w, o).props.properties = vec![5];
    }
    struct Row {
        case: &'static str,
        change: Change,
        merges: bool,
    }
    let row = |case, change, merges| Row { case, change, merges };
    let cases = [
        row("alike", |_, _| {}, MERGES),
        row("another template, same tag", other_template, MERGES),
        row("a tag of another case", other_case, APART),
        row("another material", other_material, APART),
        row("another ability", other_ability, APART),
        row("marked", marked, APART),
        row("damaged", damaged, APART),
        row("indestructible", indestructible, APART),
        row("other properties", other_properties, APART),
    ];
    for Row { case, change, merges } in cases {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let base = s.b.give(hero, "arrows", 10);
        let item = s.b.give(chest, "arrows", 5);
        change(&mut s.b.w, item);
        assert_eq!(
            s.b.with_printed(|f| crate::game::items::inventory::find_location_for_or_invalid(
                f.game.world,
                f.game.tables,
                hero,
                item
            ))
            .0,
            merges.then_some(base),
            "{case}"
        );
    }
    let mut s = scene();
    let hero = s.hero;
    let own = s.b.give(hero, "arrows", 1);
    s.b.w.item_mut(own).unwrap().stack = ARROWS_STACK - 1;
    assert_eq!(
        s.b.with_printed(|f| crate::game::items::inventory::find_location_for_or_invalid(
            f.game.world,
            f.game.tables,
            hero,
            own
        ))
        .0,
        Some(own),
        "CanStack says yes to itself"
    );
    assert!(
        !s.b.with_printed(|f| crate::game::items::stacking::merge_onto_stacks(f.game.world, f.game.tables, hero, own))
            .0,
        "the add never merges an entry onto itself"
    );
    assert_eq!(s.b.stack(own), ARROWS_STACK - 1);
}

/// When an `EVENT_TYPE_INVENTORY_ADDED` handler consumes the acquired item via `DestroyObject(oItem, 0)` (as codex
/// notes do), the item is detached (`owner = OBJECT_INVALID`) while its destroy event is still queued; `acquire_all_items`
/// and `acquire_item` must still report the move as succeeded (`failed = false`) rather than flashing "Inventory Full".
#[test]
fn acquiring_item_destroyed_by_inventory_added_script_does_not_fail() {
    let mut s = scene();
    s.join();
    let (hero, chest) = (s.hero, s.chest);
    crate::game::party::selection::set_selection(&mut s.b.w, hero, false);
    let int = |i| Op::Const(Value::Int(i));
    let action = |command, args| Op::Action { command, args };
    // `DestroyObject(GetEventObject(GetCurrentEvent(), 0), 0)`
    s.b.scripts.add(
        "consume_on_add",
        vec![
            int(0),
            int(0),
            action(GET_CURRENT_EVENT, 0),
            action(GET_EVENT_OBJECT, 2),
            action(DESTROY_OBJECT, 2),
        ],
    );
    s.b.w.script_state_mut(hero).unwrap().script = "consume_on_add".into();

    let note = s.b.give(chest, "sword", 1);
    let (loot, _) =
        s.b.with_printed(|f| crate::game::items::loot::acquire_all_items(&mut f.game, hero, chest));
    assert_eq!(loot, moved(vec![note], false));
    assert!(s.b.held(chest).is_empty());
    assert!(s.b.held(hero).is_empty());
    assert!(
        s.b.w.item(note).is_some_and(|i| i.owner == OBJECT_INVALID),
        "DestroyObject(item, 0) detaches the item while queueing its destroy"
    );

    let single = s.b.give(chest, "sword", 1);
    let (single_loot, _) =
        s.b.with_printed(|f| crate::game::items::loot::acquire_item(&mut f.game, hero, single));
    assert_eq!(
        single_loot,
        Loot {
            moved: vec![single],
            failed: false,
            sound_row: Some(ACQUIRE_ITEM_CLICK),
        }
    );
}

/// A take fills the receiver's stack before its full list refuses the rest (`ItemLocation::MoveItemFindingPlace`
/// 0x00762C40, `CCItem::MergeStack` 0x00755D10), and the rest goes back where it was: a single take's by
/// `ItemMove::MoveItemsTo` (0x00762FB0, from 0x006A70E0 and 0x0074FCC0); Take All's too, which the exe leaves in no
/// place (0x006A1FD0, an improvement over the exe).
#[test]
fn partial_fill_fills_the_stack_and_returns_the_rest_to_its_holder() {
    use crate::game::items::loot::{acquire_all_items, acquire_item};
    #[derive(Clone, Copy, PartialEq)]
    enum Take {
        One,
        All,
        Deposit,
    }
    for (take, coin) in [
        (Take::One, None),
        (Take::One, Some(false)),
        (Take::One, Some(true)),
        (Take::All, None),
        (Take::All, Some(false)),
        (Take::All, Some(true)),
        (Take::Deposit, None),
    ] {
        let mut s = scene();
        s.join();
        let hero = s.hero;
        let chest = coin.map_or(s.chest, |coin| s.emptied_bag(coin).1);
        let party = s.b.w.party();
        let (from, to) = if take == Take::Deposit {
            (party, chest)
        } else {
            (chest, party)
        };
        s.b.w.set_max_slots(to, 1);
        let pack = s.b.give(to, "arrows", ARROWS_STACK - 2);
        let loot = s.b.give(from, "arrows", 5);
        let result = s.b.with(|f| match take {
            Take::One => acquire_item(&mut f.game, hero, loot),
            Take::All => acquire_all_items(&mut f.game, hero, chest),
            Take::Deposit => container_acquire_item(&mut f.game, chest, loot),
        });
        assert!(result.failed && result.moved.is_empty());
        assert_eq!(s.b.w.item(pack).unwrap().stack, ARROWS_STACK);
        // Emptying the coin-model bag queues its destruction. A partial take must
        // still leave the rest accessible after the queue runs.
        s.b.w.destroy_due();
        assert!(s.b.w.get(chest).is_some(), "the bag still holds three arrows");
        assert_eq!(s.b.w.item(loot).unwrap().stack, 3);
        assert_eq!(s.b.owner(loot), from);
        assert!(s.b.w.backpack(from).contains(&loot));
        assert!(s.b.w.standing(chest).unwrap().interaction.interactive);
    }
}

#[test]
fn a_full_pack_accepts_loot_that_fits_across_multiple_stacks() {
    use crate::game::items::{inventory, loot::acquire_item};
    let mut s = scene();
    s.join();
    let hero = s.hero;
    let first = s.b.give(hero, "arrows", ARROWS_STACK - 2);
    let second = s.b.with(|f| {
        inventory::with_flags(&mut f.game, NO_MERGE, |g| {
            inventory::create_items(g, "arrows", hero, ARROWS_STACK - 3, "", true)
        })
    });
    let party = s.b.w.party();
    s.b.w.set_max_slots(party, 2);
    let loot = s.b.give(s.chest, "arrows", 5);
    assert!(!s.b.with(|f| acquire_item(&mut f.game, hero, loot)).failed);
    assert!(s.b.w.backpack(s.chest).is_empty());
    for item in [first, second] {
        assert_eq!(s.b.w.item(item).unwrap().stack, ARROWS_STACK);
    }
}

/// CCItem::SetDamaged (0x00753250) stores the integer compared by CanMergeWith (0x00755A70).
#[test]
fn damage_one_and_two_remain_separate() {
    use crate::scripting::commands::names::{GET_ITEM_DAMAGED, SET_ITEM_DAMAGED};
    use Value::{Int, Object};
    let mut s = scene();
    let hero = s.hero;
    let base = s.b.give(hero, "arrows", 10);
    let item = s.b.give(s.chest, "arrows", 5);
    for (id, damage) in [(base, 1), (item, 2)] {
        s.b.call(hero, SET_ITEM_DAMAGED, &[Object(id), Int(damage)]);
    }
    assert!(!s.b.with(|f| crate::game::items::stacking::merge_onto_stacks(f.game.world, f.game.tables, hero, item)));
    assert_eq!([s.b.stack(base), s.b.stack(item)], [10, 5]);
    for damage in [2, -1, 257] {
        s.b.call(hero, SET_ITEM_DAMAGED, &[Object(item), Int(damage)]);
        assert_eq!(s.b.call(hero, GET_ITEM_DAMAGED, &[Object(item)]), [Int(damage)]);
    }
}
