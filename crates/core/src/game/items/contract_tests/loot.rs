//! The items' requirements: loot. The panel's takes (`CCCreature::HandleMessage_AcquireItemMessage` 0x006A70E0, its
//! take-all 0x006A1FD0, `CCPlaceable::HandleMessage_AcquireItemMessage` 0x0074FCC0), a body bag's fill
//! (`CCCreature::MoveLootToBag` 0x006B9620), an emptied container (`CCPlaceable::HandleEmptiedContainer` 0x0074E710,
//! `CCCreature::HandleEmptiedBodyBag` 0x006A93F0), the lootable test (`HasLootableBodyBag` 0x006AB100), and what an
//! `Inventory` makes of what arrives (`Inventory::Add` 0x00740950, `Inventory::Remove` 0x00740300) and how a location
//! merges it (`CCItem::CanStack` 0x00755CB0, `ItemLocation::Add` 0x00762240).

use std::collections::HashMap;
use std::sync::Arc;

use crate::game::items::loot::{
    ACQUIRE_ITEM_CLICK, BACKPACK_MAX, CANNOT_ADD, Loot, acquire_all_items, acquire_item, close_container,
    container_acquire_item, fill_body_bag, lootable_body_bag,
};
use crate::game::items::{EVENT_INVENTORY_ADDED, ItemTemplate, NO_ALERT, NO_MERGE, SLOT_MAIN, SLOT_RANGEDAMMO};
use crate::math::Vec3;
use crate::scripting::commands::Functions;
use crate::scripting::commands::names::{
    COUNT_ITEMS_BY_TAG, GET_CURRENT_EVENT, GET_EVENT_TYPE, INT_TO_STRING, PRINT_STRING,
};
use crate::scripting::events::Scripts;
use crate::scripting::machine::{Op, Script};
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
const NO_MODEL: bool = false;
const OUTSIDE: bool = false;
const OWN_MODEL: bool = true;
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
    fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
        None
    }
    fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
        (table == crate::game::items::TABLE_APPEARANCE && column == "CorpseModel" && row == COIN_BAG_APPEARANCE)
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

struct Table(HashMap<String, Arc<Script>>);

impl Scripts for Table {
    fn load(&mut self, name: &str) -> Option<Arc<Script>> {
        self.0.get(name).cloned()
    }
}

/// "rec": prints the event's type, then how many of the tag "sword" its object holds.
fn recorder() -> Table {
    let int = |i| Op::Const(Value::Int(i));
    let action = |command, args| Op::Action { command, args };
    let ops = vec![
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
        Op::Retn,
    ];
    Table(
        [("rec".to_owned(), Arc::new(Script::assemble("rec", ops)))]
            .into_iter()
            .collect(),
    )
}

/// A hero outside the party and a chest that cannot be added to, both running "rec".
struct Scene {
    world: World,
    scripts: Table,
    hero: u32,
    chest: u32,
}

fn scene() -> Scene {
    let mut world = World::default();
    let area = world.add(ObjectType::Area, "a", "a", world.module(), Vec3::ZERO);
    let hero = world.add(ObjectType::Creature, "hero", "hero", area, Vec3::ZERO);
    let chest = world.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
    for o in [hero, chest] {
        world.get_mut(o).unwrap().script = "rec".into();
    }
    world.get_mut(chest).unwrap().state.insert(CANNOT_ADD, 1);
    Scene {
        world,
        scripts: recorder(),
        hero,
        chest,
    }
}

impl Scene {
    /// A call with the test data and scripts: its answer, and what the scripts printed, each line's digits.
    fn with<T>(&mut self, call: impl FnOnce(&mut Functions<'_>) -> T) -> (T, Vec<String>) {
        let mut f = crate::scripting::delivery::functions(&mut self.world);
        f.game.tables = Some(&Tables);
        f.game.scripts = Some(&mut self.scripts);
        let answer = call(&mut f);
        let printed = f.game.take_printed();
        (
            answer,
            printed
                .iter()
                .map(|l| l.chars().filter(char::is_ascii_digit).collect())
                .collect(),
        )
    }

    fn give(&mut self, to: u32, resref: &str, count: i32) -> u32 {
        self.with(|f| f.create_items(resref, to, count, "", true)).0
    }

    fn stack(&self, item: u32) -> i32 {
        self.world.get(item).unwrap().item.as_ref().unwrap().stack
    }

    fn held(&self, o: u32) -> Vec<u32> {
        self.world.get(o).unwrap().inventory.clone()
    }

    fn owner(&self, item: u32) -> u32 {
        self.world.get(item).unwrap().item.as_ref().unwrap().owner
    }

    fn money(&self, o: u32) -> i32 {
        self.world.get(o).unwrap().state.get("money").copied().unwrap_or(0)
    }

    /// The hero made a member of the active party.
    fn join(&mut self) {
        crate::game::party::membership::set_follower_state(&mut self.world, self.hero, 1);
    }

    /// The hero's backpack filled with swords, after a stack of 10 arrows when `arrows`.
    fn fill(&mut self, arrows: bool) {
        let hero = self.hero;
        if arrows {
            self.give(hero, "arrows", 10);
        }
        while self.held(hero).len() < BACKPACK_MAX {
            self.give(hero, "sword", 1);
        }
    }

    /// A fresh corpse and the chest as its body bag (the bag's +0x664 linking it).
    fn corpse_and_bag(&mut self) -> (u32, u32) {
        let module = self.world.module();
        let corpse = self.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        self.world
            .get_mut(self.chest)
            .unwrap()
            .state
            .insert("body_bag_of", corpse as i32);
        (corpse, self.chest)
    }

    /// A corpse and the chest as its body bag linked both ways, the corpse dead as `dead` says.
    fn corpse_with_bag(&mut self, dead: bool) -> (u32, u32) {
        let (corpse, bag) = self.corpse_and_bag();
        self.world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
        self.world.set_dead_for_test(corpse, dead);
        (corpse, bag)
    }

    /// An empty closed body bag of its own linked to a fresh corpse both ways; `coin` gives it the coin bag's model.
    fn emptied_bag(&mut self, coin: bool) -> (u32, u32) {
        let module = self.world.module();
        let corpse = self.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        let bag = self.world.add(ObjectType::Placeable, "bag", "bag", module, Vec3::ZERO);
        let o = self.world.get_mut(bag).unwrap();
        o.state.insert("body_bag_of", corpse as i32);
        o.state.insert(CANNOT_ADD, 1);
        let appearance = if coin { COIN_BAG_APPEARANCE } else { OTHER_APPEARANCE };
        o.state.insert(crate::world::doors::BODY_BAG_APPEARANCE, appearance);
        self.world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
        (corpse, bag)
    }

    /// An item made in the corpse's backpack put on it instead, in `slot` of the active set or, with `set`, of that set.
    fn wear(&mut self, corpse: u32, resref: &str, slot: i32, set: Option<i32>) -> u32 {
        let item = self.give(corpse, resref, 1);
        self.with(|f| f.detach(item));
        let c = self.world.get_mut(corpse).unwrap();
        match set {
            Some(set) => c.weapon_sets.insert((set, slot), item),
            None => c.equipped.insert(slot, item),
        };
        self.world.get_mut(item).unwrap().item.as_mut().unwrap().owner = corpse;
        item
    }

    fn lootable(&self, o: u32) -> Option<u32> {
        lootable_body_bag(&self.world, Some(&Tables), o)
    }
}

fn moved(items: Vec<u32>, failed: bool) -> Loot {
    Loot {
        moved: items,
        failed,
        ..Default::default()
    }
}

fn sorted(mut v: Vec<u32>) -> Vec<u32> {
    v.sort_unstable();
    v
}

// The takes.

/// When a take-all is answered, the creature shall immediately move the container's items into its backpack in the
/// container's order, each one's INVENTORY_REMOVED run on the container with the item gone. [HandleMessage 0x006A1FD0,
/// the flags 0x424 at 0x006A2018; MoveItemList 0x00762D60]
#[test]
fn a_take_all_moves_the_containers_items_in_its_order() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let (a, b) = (s.give(chest, "sword", 1), s.give(chest, "sword", 1));
    assert_eq!(
        s.held(chest),
        [b, a],
        "alike swords: the second placed first (FindLocationFor 0x007CA5E0)"
    );
    let (loot, printed) = s.with(|f| acquire_all_items(f, hero, chest));
    assert_eq!(loot, moved(vec![b, a], false));
    assert_eq!((s.held(hero), s.held(chest)), (vec![a, b], vec![]));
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
                // A count of 1 is the template's own stack (CreateItemsFromTemplate 0x00759612): the stacking ones are counted.
                let n = match *r {
                    "arrows" => 5,
                    COPPER_ITEM => 30,
                    _ => 1,
                };
                s.with(|f| f.with_flags(NO_MERGE, |f| f.create_items(r, chest, n, "", true)))
                    .0
            })
            .collect();
        s.world.get_mut(chest).unwrap().inventory = list.clone();
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        let want: Vec<u32> = moves.iter().map(|i| list[*i]).collect();
        assert_eq!(loot, moved(want.clone(), true), "{case}");
        let left: Vec<u32> = list.iter().copied().filter(|i| !want.contains(i)).collect();
        assert_eq!(sorted(s.held(chest)), sorted(left), "{case}");
    }
}

/// When a take-all's container holds nothing, the creature shall immediately answer done with nothing moved; a
/// container that is no item possessor answers failed. [MoveItemList 0x00762D60's byte at 1; HandleMessage 0x006A205B]
#[test]
fn a_take_all_from_nothing_answers_done_and_from_no_possessor_failed() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    assert_eq!(
        s.with(|f| acquire_all_items(f, hero, chest)).0,
        Loot::default(),
        "an empty chest"
    );
    let area = s.world.get(hero).unwrap().area;
    let waypoint = s.world.add(ObjectType::Waypoint, "d", "d", area, Vec3::ZERO);
    assert_eq!(
        s.with(|f| acquire_all_items(f, hero, waypoint)).0,
        moved(vec![], true),
        "a waypoint"
    );
}

/// When a take-all takes from a creature, the creature shall immediately leave the other's copper with it and
/// answer done. [ForScript_MoveAllItems 0x00763570 over CCCreature::GetItemLocation 0x006BA800, Inventory::CreateIterator
/// 0x00740530]
#[test]
fn a_take_all_from_a_creature_leaves_its_copper() {
    let mut s = scene();
    let hero = s.hero;
    let module = s.world.module();
    let corpse = s
        .world
        .add(ObjectType::Creature, "corpse", "corpse", module, Vec3::ZERO);
    let sword = s.give(corpse, "sword", 1);
    let copper = s.give(corpse, COPPER_ITEM, 30);
    assert_eq!(s.held(corpse), [sword, copper]);
    assert_eq!(
        s.with(|f| acquire_all_items(f, hero, corpse)).0,
        moved(vec![sword], false)
    );
    assert_eq!((s.held(corpse), s.held(hero)), (vec![copper], vec![sword]));
}

/// When a party member takes an item, the creature shall immediately place it in the party's backpack, refused while
/// that holds the party's size of entries, whoever holds them. [the Inventory's +0x28 the party's, CanAdd 0x007CA890]
#[test]
fn a_member_takes_into_the_partys_backpack_against_its_size() {
    let mut s = scene();
    let (hero, chest) = (s.world.hero(), s.chest);
    let module = s.world.module();
    let follower = s.world.add(ObjectType::Creature, "f", "f", module, Vec3::ZERO);
    s.world.get_mut(hero).unwrap().script = "rec".into();
    crate::game::party::membership::set_follower_state(&mut s.world, follower, 2);
    for _ in 0..BACKPACK_MAX - 1 {
        s.give(hero, "sword", 1);
    }
    s.give(follower, "sword", 1);
    assert_eq!(
        s.world.backpack(follower).len(),
        BACKPACK_MAX,
        "the party's, whoever holds them"
    );
    let sword = s.give(chest, "sword", 1);
    assert_eq!(s.with(|f| acquire_all_items(f, follower, chest)).0, moved(vec![], true));
    assert_eq!(s.held(chest), [sword]);
    let party = s.world.party();
    let size = BACKPACK_MAX as i32 + 1;
    s.world
        .get_mut(party)
        .unwrap()
        .state
        .insert(crate::game::items::list_item_location::MAX_SLOTS, size);
    assert_eq!(
        s.with(|f| acquire_all_items(f, hero, chest)).0.moved,
        [sword],
        "the party's size raised"
    );
    assert_eq!(
        (s.world.backpack(follower).len(), s.owner(sword)),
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
        s.give(hero, "vial", 1);
        assert!(
            crate::gui::interface_queues::take_items_alert(&mut s.world),
            "an add without 0x4 raises it"
        );
        let sword = s.give(chest, "sword", 1);
        let loot = s
            .with(|f| {
                if take_all {
                    acquire_all_items(f, hero, chest)
                } else {
                    acquire_item(f, hero, sword)
                }
            })
            .0;
        assert_eq!(loot.moved, [sword], "take all {take_all}");
        assert!(s.world.backpack(s.world.pack_of(hero)).contains(&sword));
        assert!(
            !crate::gui::interface_queues::take_items_alert(&mut s.world),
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
    struct Row<T0, T1, T2> {
        case: T0,
        take: T1,
        flags: T2,
    }
    let row = |case, take, flags| Row { case, take, flags };
    let cases = [
        row("take all", Take::All, NO_MERGE),
        row("take one", Take::One, 0),
        row("the container's take", Take::Containers, NO_ALERT),
        row("no item", Take::NoItem, 0),
    ];
    for Row { case, take, flags } in cases {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let in_chest = s.give(chest, "sword", 1);
        let in_pack = s.give(hero, "sword", 1);
        s.world.inventory_flags = flags;
        s.with(|f| match take {
            Take::All => acquire_all_items(f, hero, chest),
            Take::One => acquire_item(f, hero, in_chest),
            Take::Containers => container_acquire_item(f, chest, in_pack),
            Take::NoItem => container_acquire_item(f, chest, 99_999),
        });
        assert_eq!(s.world.inventory_flags, flags, "{case}");
    }
}

/// When a take-one names an item, the creature shall immediately move it whole from whoever holds it into its own
/// backpack and answer done. [HandleMessage_AcquireItemMessage 0x006A70E0; ForScript_MoveItem 0x007633F0 at 0x00763462]
#[test]
fn a_take_one_moves_the_whole_item_into_the_creatures_backpack() {
    for (resref, n) in [("sword", 1), ("arrows", 5)] {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let item = s.give(chest, resref, n);
        let other = s.give(chest, "vial", 1);
        let loot = s.with(|f| acquire_item(f, hero, item)).0;
        assert_eq!((loot.moved, loot.failed), (vec![item], false), "{resref}");
        assert_eq!((s.held(hero), s.held(chest)), (vec![item], vec![other]), "{resref}");
        assert_eq!((s.owner(item), s.stack(item)), (hero, n), "{resref}");
    }
}

/// When a take-one names an item that exists, the creature shall immediately give the Click (row 0x12) to play, done
/// or refused; for an id of no item it shall move nothing and give no sound. [HandleMessage_AcquireItemMessage
/// 0x006A7137, 0x006A7164 before the move]
#[test]
fn a_take_one_clicks_for_an_item_that_exists() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let sword = s.give(chest, "sword", 1);
    let (loot, printed) = s.with(|f| acquire_item(f, hero, 99_999));
    assert_eq!(
        (loot, printed, s.held(chest)),
        (Loot::default(), vec![], vec![sword]),
        "no item"
    );
    let loot = s.with(|f| acquire_item(f, hero, sword)).0;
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
    let another = s.give(chest, "sword", 1);
    let loot = s.with(|f| acquire_item(f, hero, another)).0;
    assert_eq!((loot.failed, loot.sound_row), (true, click), "refused");
}

/// If a take-one's move is refused by a full backpack, then the creature shall immediately answer failed, for the
/// host's full-pack flash, the item left with its holder. [HandleMessage_AcquireItemMessage 0x006A71C7]
#[test]
fn a_take_one_refused_answers_failed() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    s.fill(false);
    let sword = s.give(chest, "sword", 1);
    let loot = s.with(|f| acquire_item(f, hero, sword)).0;
    assert_eq!((loot.failed, loot.moved), (true, vec![]));
    assert_eq!((s.held(chest), s.owner(sword)), (vec![sword], chest));
}

/// When a take-one moves an item, the creature shall immediately have its holder's INVENTORY_REMOVED run, the item
/// already gone from it. [HandleMessage_AcquireItemMessage: the 0x400 of the flags 0x424, 0x006A7184]
#[test]
fn a_take_ones_removal_runs_on_the_holder_at_once() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let sword = s.give(chest, "sword", 1);
    assert_eq!(s.with(|f| acquire_item(f, hero, sword)).1, [REMOVED, "0"]);
}

/// When the container's take names an item, the placeable shall immediately move it from its holder into its own
/// inventory, giving no sound. [CCPlaceable::HandleMessage_AcquireItemMessage 0x0074FCC0, ForScript_MoveItem 0x007633F0]
#[test]
fn the_containers_take_moves_the_item_into_it() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let (a, b) = (s.give(chest, "sword", 1), s.give(chest, "sword", 1));
    s.with(|f| acquire_item(f, hero, b));
    assert_eq!(s.with(|f| container_acquire_item(f, chest, b)).0, moved(vec![b], false));
    assert_eq!(
        (s.held(chest), s.held(hero)),
        (vec![b, a], vec![]),
        "b back before a, the swords alike"
    );
    let sword = s.give(hero, "sword", 1);
    assert_eq!(
        s.with(|f| container_acquire_item(f, chest, sword)).0,
        moved(vec![sword], false)
    );
    assert_eq!(s.owner(sword), chest);
}

/// When the container's take moves an item, the placeable shall immediately have its INVENTORY_ADDED run, the item
/// already in it. [HandleMessage_AcquireItemMessage 0x0074FCC0: 0x400 or'd in at 0x0074FD1B]
#[test]
fn the_containers_addition_runs_on_it_at_once() {
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    let sword = s.give(hero, "sword", 1);
    let printed = s.with(|f| container_acquire_item(f, chest, sword)).1;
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
                s.give(chest, "sword", 1);
            }
        }
        let sword = s.give(hero, "sword", 1);
        let stock = s.held(chest);
        let named = if full { sword } else { 99_999 };
        let (loot, printed) = s.with(|f| container_acquire_item(f, chest, named));
        assert_eq!((loot, printed), (moved(vec![], full), vec![]), "full {full}");
        assert_eq!(
            (s.held(hero), s.held(chest), s.owner(sword)),
            (vec![sword], stock, hero),
            "full {full}"
        );
    }
}

// A body bag's fill.

/// When a body bag is filled, the creature shall immediately destroy the made ammunition of every weapon set, none of it
/// reaching the bag. [MoveLootToBag 0x006B9665..0x006B9680, DestroyMadeAmmo 0x006A5CD0]
#[test]
fn a_fill_destroys_every_sets_made_ammunition_first() {
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let active = s.wear(corpse, "arrows", SLOT_RANGEDAMMO, None);
    let other = s.wear(corpse, "arrows", SLOT_RANGEDAMMO, Some(1));
    for ammo in [active, other] {
        s.world.get_mut(ammo).unwrap().item.as_mut().unwrap().made = true;
    }
    s.with(|f| fill_body_bag(f, bag));
    assert!(s.world.get(active).is_none() && s.world.get(other).is_none());
    assert!(s.held(bag).is_empty());
}

/// When a body bag is filled, the creature shall immediately move into it each droppable item of its pack, then of its
/// plot items, then of every weapon set, keeping the rest. [MoveLootToBag 0x006B96EE..0x006B97FC, Inventory::CreateIterator
/// 0x00740530, ForScript_MoveItemList 0x007634B0]
#[test]
fn a_fill_moves_every_droppable_item_into_the_bag() {
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let (a, kept) = (s.give(corpse, "sword", 1), s.give(corpse, "sword", 1));
    let (b, c) = (s.give(corpse, "arrows", 5), s.give(corpse, "sword", 1));
    s.world.get_mut(kept).unwrap().item.as_mut().unwrap().droppable = false;
    let copper = s.give(corpse, COPPER_ITEM, 40);
    let worn = s.wear(corpse, "sword", SLOT_MAIN, None);
    let other_set = s.wear(corpse, "arrows", SLOT_RANGEDAMMO, Some(1));
    let kept_on = s.wear(corpse, "sword", SLOT_MAIN, Some(1));
    s.world.get_mut(kept_on).unwrap().item.as_mut().unwrap().droppable = false;
    s.with(|f| fill_body_bag(f, bag));
    let held = s.world.backpack(bag).to_vec();
    assert!(
        [a, b, c, copper, worn, other_set].iter().all(|i| held.contains(i)),
        "a copper item as any other"
    );
    assert_eq!(s.stack(copper), 40);
    assert_eq!(s.held(corpse), [kept]);
    let body = s.world.get(corpse).unwrap();
    assert!(body.equipped.is_empty());
    assert_eq!(body.weapon_sets.values().copied().collect::<Vec<_>>(), [kept_on]);
    s.with(|f| fill_body_bag(f, corpse));
    assert_eq!(s.held(corpse), [kept], "what is no body bag is filled with nothing");
    // The plot items after the pack's: with room for one, the sword takes it though the vial is first in the list.
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let vial = s.give(corpse, "vial", 1);
    let sword = s.give(corpse, "sword", 1);
    s.world.get_mut(corpse).unwrap().inventory = vec![vial, sword];
    s.world.set_max_slots(bag, 1);
    s.with(|f| fill_body_bag(f, bag));
    assert_eq!(
        (s.world.backpack(bag), s.world.backpack(corpse)),
        (&[sword][..], &[vial][..])
    );
    s.world.set_max_slots(bag, BACKPACK_MAX as i32);
    s.with(|f| fill_body_bag(f, bag));
    assert!(s.world.backpack(bag).contains(&vial), "a droppable plot item moves too");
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
            s.world.set_money(corpse, *p);
            crate::game::party::member_gui_stats::take_money_changed(&mut s.world, corpse);
            s.with(|f| fill_body_bag(f, bag));
        }
        let held = s.world.backpack(bag).to_vec();
        let stacks: Vec<i32> = held.iter().map(|i| s.stack(*i)).collect();
        assert_eq!(stacks, copper.into_iter().collect::<Vec<_>>(), "{case}");
        assert_eq!(s.world.money(corpse), purse, "{case}");
        if let Some(&item) = held.first() {
            let data = s.world.get(item).unwrap().item.as_ref().unwrap();
            assert_eq!(
                (data.droppable, data.owner),
                (false, bag),
                "{case}: the template's own item"
            );
            assert_eq!(s.world.get(item).unwrap().resref, COPPER_ITEM, "{case}");
            assert!(
                crate::game::party::member_gui_stats::take_money_changed(&mut s.world, corpse),
                "{case}"
            );
        }
    }
    let mut s = scene();
    let (corpse, bag) = s.corpse_and_bag();
    let sword = s.give(bag, "sword", 1);
    s.world.set_max_slots(bag, 1);
    s.world.set_money(corpse, 50);
    s.with(|f| fill_body_bag(f, bag));
    assert_eq!(
        (s.held(bag), s.world.money(corpse)),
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
    let sword = s.give(corpse, "sword", 1);
    s.world.truncate_queue(0);
    let ((), printed) = s.with(|f| fill_body_bag(f, bag));
    assert!(printed.is_empty());
    let added: Vec<_> = s
        .world
        .pending_events()
        .iter()
        .filter(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED)
        .map(|(_, q)| (q.event.target, q.event.objects.clone(), q.event.ints.clone()))
        .collect();
    assert_eq!(added, [(bag, vec![sword], vec![0])]);
}

/// When an item is removed from a creature's inventory, the inventory shall immediately take it out of the pack, a plot
/// item alike, and a copper item as an item, its purse untouched. [Inventory::Remove 0x00740300: 0x00740366, 0x0074038D,
/// 0x007403EB]
#[test]
fn an_item_removed_from_a_creature_leaves_its_pack() {
    // (case, the item, its stack)
    struct Row<T0, T1, T2> {
        case: T0,
        resref: T1,
        n: T2,
    }
    let row = |case, resref, n| Row { case, resref, n };
    let cases = [
        row("an ordinary item", "sword", 1),
        row("a plot item", "vial", 1),
        row("a copper item", COPPER_ITEM, 40),
    ];
    for Row { case, resref, n } in cases {
        let mut s = scene();
        let (corpse, _) = s.corpse_and_bag();
        s.world.set_money(corpse, 70);
        let item = s.give(corpse, resref, n);
        let arrows = s.give(corpse, "arrows", 5);
        assert_eq!(s.with(|f| f.remove_item(item, -1)).0, n, "{case}");
        assert!(s.world.get(item).is_none(), "{case}");
        assert_eq!(
            (s.world.backpack(corpse), s.world.money(corpse)),
            (&[arrows][..], 70),
            "{case}"
        );
    }
}

// An emptied container.

/// When a body bag that cannot be added to is emptied, the placeable shall immediately make itself not interactive; a
/// container that can be added to, or that keeps items, stays as it was. [HandleEmptiedContainer 0x0074E710, its +0x618]
#[test]
fn an_emptied_body_bag_is_made_not_interactive() {
    struct Row<T0, T1, T2, T3, T4> {
        case: T0,
        bag_of_a_corpse: T1,
        take_all: T2,
        left: T3,
        interactive: T4,
    }
    let row = |case, bag_of_a_corpse, take_all, left, interactive| Row {
        case,
        bag_of_a_corpse,
        take_all,
        left,
        interactive,
    };
    let cases = [
        row("emptied by a take-all", BODY_BAG, TAKE_ALL, EMPTIED, 0),
        row("its panel closed empty", BODY_BAG, CLOSE_PANEL, EMPTIED, 0),
        row("closed with items left", CONTAINER, CLOSE_PANEL, ITEMS_LEFT, 1),
        row("one that can be added to", CONTAINER, TAKE_ALL, EMPTIED, 1),
    ];
    for Row {
        case,
        bag_of_a_corpse,
        take_all,
        left,
        interactive,
    } in cases
    {
        let mut s = scene();
        let (hero, bag) = (s.hero, s.chest);
        if bag_of_a_corpse {
            s.corpse_and_bag();
        } else if !left {
            s.world.get_mut(bag).unwrap().state.insert(CANNOT_ADD, 0);
        }
        if left || take_all {
            s.give(bag, "sword", 1);
        }
        if take_all {
            s.with(|f| acquire_all_items(f, hero, bag));
        } else {
            s.with(|f| close_container(f, bag));
        }
        assert_eq!(
            s.world.get(bag).unwrap().state.get("interactive").copied(),
            Some(interactive),
            "{case}"
        );
    }
}

/// If an emptied body bag's corpse model is the coin bag, then the placeable shall immediately destroy itself.
/// [HandleEmptiedContainer 0x0074E77C, GetBodyBagModelName 0x0074CB80 at 0x0074E7A5]
#[test]
fn an_emptied_coin_bag_is_destroyed() {
    struct Row<T0, T1, T2, T3, T4> {
        case: T0,
        linked: T1,
        appearance: T2,
        model: T3,
        destroyed: T4,
    }
    let row = |case, linked, appearance, model, destroyed| Row {
        case,
        linked,
        appearance,
        model,
        destroyed,
    };
    let (coin, other) = (Some(COIN_BAG_APPEARANCE), Some(OTHER_APPEARANCE));
    let cases = [
        row("the coin bag's model", LINKED, coin, NO_MODEL, DESTROYED),
        row("another corpse model", LINKED, other, NO_MODEL, KEPT),
        row("own model, none linked", UNLINKED, None, OWN_MODEL, KEPT),
    ];
    for Row {
        case,
        linked,
        appearance,
        model,
        destroyed,
    } in cases
    {
        let mut s = scene();
        let hero = s.hero;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        let bag = s.world.add(ObjectType::Placeable, "bag", "bag", module, Vec3::ZERO);
        let o = s.world.get_mut(bag).unwrap();
        o.state.insert(CANNOT_ADD, 1);
        if linked {
            o.state.insert("body_bag_of", corpse as i32);
        }
        if let Some(a) = appearance {
            o.state.insert(crate::world::doors::BODY_BAG_APPEARANCE, a);
        }
        if model {
            o.strings.insert("model", COIN_BAG_MODEL.to_owned());
        }
        s.give(bag, "arrows", 3);
        s.with(|f| acquire_all_items(f, hero, bag));
        assert_eq!(s.world.get(bag).is_none(), destroyed, "{case}");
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
        s.world.get_mut(corpse).unwrap().state.insert("interactive", 1);
        let hero = s.hero;
        match how {
            How::Emptied => s.with(|f| f.emptied(bag)).0,
            How::Closed => s.with(|f| close_container(f, bag)).0,
            How::TakeAll => {
                s.give(bag, "sword", 1);
                drop(s.with(|f| acquire_all_items(f, hero, bag)));
            }
        }
        assert_eq!(s.world.get(corpse).unwrap().state["interactive"], 0, "{case}");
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
    s.world.get_mut(corpse).unwrap().effects = vec![
        innate(1, TYPE_INTERACTIVE_MARKER),
        innate(2, TYPE_INTERACTIVE_MARKER + 1),
    ]
    .into();
    s.with(|f| f.emptied(bag));
    let effects = &s.world.get(corpse).unwrap().effects;
    let left: Vec<i32> = effects.iter().filter(|e| !e.invalid).map(|e| e.id).collect();
    assert_eq!(left, [2]);
}

/// When a body bag is emptied, its creature shall immediately start decaying if it may decay. [HandleEmptiedBodyBag
/// 0x006A9412..0x006A9426: CanCorpseDecay, SetDecayDelay(0)]
#[test]
fn an_emptied_body_bags_creature_starts_decaying_if_it_may() {
    struct Row<T0, T1, T2> {
        case: T0,
        combatant: T1,
        decays: T2,
    }
    let row = |case, combatant, decays| Row {
        case,
        combatant,
        decays,
    };
    let cases = [
        row("a creature that may decay", MAY_DECAY, DECAYS),
        row("a non-combatant", NON_COMBATANT, NO_DECAY),
    ];
    for Row {
        case,
        combatant,
        decays,
    } in cases
    {
        let mut s = scene();
        let (corpse, bag) = s.emptied_bag(false);
        if combatant {
            s.world.get_mut(corpse).unwrap().state.insert("combatant", 1);
        }
        assert!(!s.world.get(corpse).unwrap().creature.decay.delay_set, "{case}");
        s.with(|f| f.emptied(bag));
        let c = s.world.get(corpse).unwrap();
        assert_eq!(
            (c.creature.decay.delay_set, c.state["interactive"]),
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
        s.with(|f| f.emptied(bag));
        let link = s.world.get(corpse).unwrap().state.get("body_bag").copied();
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
    s.world.set_money(corpse, 1);
    assert_eq!(s.lootable(corpse), Some(bag), "its money");
    s.world.set_dead_for_test(corpse, false);
    assert_eq!(s.lootable(corpse), None, "alive");
    s.world.set_dead_for_test(corpse, true);
    s.world.set_money(corpse, 0);
    let sword = s.give(corpse, "sword", 1);
    assert_eq!(s.lootable(corpse), Some(bag), "a droppable item");
    s.world.get_mut(sword).unwrap().item.as_mut().unwrap().droppable = false;
    assert_eq!(s.lootable(corpse), None, "an item not droppable is no loot of its own");
    let in_bag = s.give(bag, "sword", 1);
    s.world.get_mut(in_bag).unwrap().item.as_mut().unwrap().droppable = false;
    s.world.get_mut(bag).unwrap().state.insert("interactive", 0);
    assert_eq!(
        s.lootable(corpse),
        Some(bag),
        "any item in the bag, the bag not interactive"
    );
    s.world.get_mut(bag).unwrap().placeable.as_mut().unwrap().load(1);
    assert_eq!(s.lootable(corpse), None, "the bag's state offers no action");
    s.world.get_mut(bag).unwrap().placeable.as_mut().unwrap().load(0);
    assert_eq!(lootable_body_bag(&s.world, None, corpse), None, "no state tables");
    assert_eq!(s.lootable(bag), None, "no creature");
    let hero = s.hero;
    s.world.get_mut(corpse).unwrap().state.insert("body_bag", hero as i32);
    assert_eq!(s.lootable(corpse), None, "a creature recorded as the bag");
    s.world.get_mut(corpse).unwrap().state.remove("body_bag");
    assert_eq!(s.lootable(corpse), None, "no bag recorded");
    s.world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
    s.world.destroy(bag);
    assert_eq!(s.lootable(corpse), None, "the bag gone");
    // Through a fill and a take-all: the bag while it holds the loot, none once emptied.
    let mut s = scene();
    let (corpse, bag) = s.corpse_with_bag(true);
    s.world.get_mut(bag).unwrap().state.insert("interactive", 1);
    s.give(corpse, "sword", 1);
    s.with(|f| fill_body_bag(f, bag));
    assert_eq!(s.lootable(corpse), Some(bag), "the loot in the bag");
    let hero = s.hero;
    s.with(|f| acquire_all_items(f, hero, bag));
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
    let party = s.world.pack_of(hero);
    // (case, the stack made, the money after)
    struct Row<T0, T1, T2> {
        case: T0,
        n: T1,
        total: T2,
    }
    let row = |case, n, total| Row { case, n, total };
    let cases = [
        row("a stack", 250, 250),
        row("more than one stack's size", 1_500_000, 1_500_250),
    ];
    for Row { case, n, total } in cases {
        s.world.truncate_queue(0);
        let id = s.give(hero, COPPER_ITEM, n);
        assert_ne!(id, OBJECT_INVALID, "{case}");
        assert!(s.world.get(id).is_none() && s.world.backpack(hero).is_empty(), "{case}");
        assert_eq!(s.money(party), total, "{case}");
        let added = s
            .world
            .pending_events()
            .iter()
            .any(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED);
        assert!(!added, "{case}");
    }
    let copper = s.give(chest, COPPER_ITEM, 30);
    assert_eq!(
        s.with(|f| acquire_all_items(f, hero, chest)).0.moved,
        [copper],
        "taken from a chest"
    );
    assert!(s.world.get(copper).is_none());
    assert_eq!(s.money(party), 1_500_280);
}

/// If copper or a recipe arriving is a plot item, or copper arrives at a creature outside the pool, then the inventory
/// shall immediately keep it as an item in the pack. [Inventory::Add 0x00740950, the plot branch at 0x007409CA]
#[test]
fn plot_copper_plot_recipes_and_copper_outside_the_pool_stay_items() {
    struct Row<T0, T1, T2, T3, T4> {
        case: T0,
        member: T1,
        resref: T2,
        n: T3,
        plot: T4,
    }
    let row = |case, member, resref, n, plot| Row {
        case,
        member,
        resref,
        n,
        plot,
    };
    let cases = [
        row("plot copper into a member", MEMBER, COPPER_ITEM, 250, PLOT),
        row("a plot recipe outside the pool", OUTSIDE, "recipe_plot", 1, NOT_PLOT),
        row("copper outside the pool", OUTSIDE, COPPER_ITEM, 250, NOT_PLOT),
    ];
    for Row {
        case,
        member,
        resref,
        n,
        plot,
    } in cases
    {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        if member {
            s.join();
        }
        let item = s.give(chest, resref, n);
        if plot {
            s.world.get_mut(item).unwrap().item.as_mut().unwrap().plot = true;
        }
        s.with(|f| acquire_all_items(f, hero, chest));
        let pack = s.world.pack_of(hero);
        assert!(
            s.world.get(item).is_some() && s.world.backpack(pack).contains(&item),
            "{case}"
        );
        assert_eq!((s.stack(item), s.money(pack)), (n, 0), "{case}");
    }
    let mut s = scene();
    let hero = s.hero;
    let queued = s.world.queue_len();
    let id = s.give(hero, COPPER_ITEM, 250);
    assert_eq!(
        (s.world.backpack(hero), s.stack(id)),
        (&[id][..], 250),
        "copper made on a creature outside the pool"
    );
    let plot = s.give(hero, "recipe_plot", 1);
    assert_eq!(s.world.backpack(hero), [id, plot], "a plot recipe made on it");
    assert_eq!(s.world.queue_len(), queued, "no event outside the party");
}

/// When an item neither copper nor a recipe arrives in a party member's inventory, the inventory shall immediately place
/// it in the pack and queue INVENTORY_ADDED. [Inventory::Add 0x00740950, the Backpack's add at 0x00740AAD]
#[test]
fn any_other_item_into_a_party_member_is_placed_and_heard() {
    let mut s = scene();
    let hero = s.hero;
    s.join();
    s.world.truncate_queue(0);
    let sword = s.give(hero, "sword", 1);
    assert!(s.world.backpack(s.world.pack_of(hero)).contains(&sword));
    assert!(
        s.world
            .pending_events()
            .iter()
            .any(|(_, q)| q.event.kind == EVENT_INVENTORY_ADDED)
    );
    assert_eq!(s.money(s.world.pack_of(hero)), 0);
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
        *s.world.party_recipes_mut() = before.to_vec();
        let queued = s.world.queue_len();
        let id = s.give(hero, resref, 1);
        assert!(s.world.get(id).is_none() && s.world.backpack(hero).is_empty(), "{case}");
        let list = if member {
            s.world.party_recipes().to_vec()
        } else {
            s.world.get(hero).unwrap().recipes.clone()
        };
        assert_eq!(list, after, "{case}");
        assert_eq!(
            (s.world.queue_len(), s.world.interface.items_alert),
            (queued, false),
            "{case}"
        );
        if !member {
            assert!(s.world.party_recipes().is_empty(), "{case}: not the party's");
        }
    }
    let mut s = scene();
    let (hero, chest) = (s.hero, s.chest);
    s.join();
    s.give(hero, "recipe_5", 1);
    let loot = s.give(chest, "recipe_3", 1);
    assert_eq!(s.held(chest), [loot], "a placeable keeps it as an item");
    assert_eq!(s.with(|f| acquire_item(f, hero, loot)).0.moved, [loot]);
    assert!(s.world.get(loot).is_none());
    assert_eq!(s.world.party_recipes(), [5, 3], "in the order learnt");
}

// How a location merges.

/// When a stackable item arrives where like entries are, the item location shall immediately fill each to its StackSize
/// in order and leave the rest to be placed; an infinite entry takes all, unchanged. [ItemLocation::Add 0x00762240,
/// CCItem::CanStack 0x00755CB0]
#[test]
fn an_arriving_stack_fills_its_like_entries_to_their_size() {
    let most = ARROWS_STACK;
    struct Row<T0, T1, T2, T3, T4, T5, T6> {
        case: T0,
        entries: T1,
        infinite: T2,
        arriving: T3,
        all: T4,
        after: T5,
        rest: T6,
    }
    let row = |case, entries, infinite, arriving, all, after, rest| Row {
        case,
        entries,
        infinite,
        arriving,
        all,
        after,
        rest,
    };
    let (low, top, full) = ([most - 2, most - 1], [most - 1, most], [most, most]);
    let cases = [
        row("two, one, the rest", low, FINITE, 5, REST_LEFT, full, 2),
        row("one fits whole", top, FINITE, 1, ALL_MERGED, full, 0),
        row("an infinite entry", top, INFINITE, 3, ALL_MERGED, top, 0),
    ];
    for Row {
        case,
        entries,
        infinite,
        arriving,
        all,
        after,
        rest,
    } in cases
    {
        let mut s = scene();
        let hero = s.hero;
        let first = s.give(hero, "arrows", 1);
        let data = s.world.get_mut(first).unwrap().item.as_mut().unwrap();
        data.stack = entries[0];
        data.props.infinite = infinite;
        let second = s
            .with(|f| f.with_flags(NO_MERGE, |f| f.create_items("arrows", hero, entries[1], "", true)))
            .0;
        let module = s.world.module();
        let holder = s.world.add(ObjectType::Placeable, "h", "h", module, Vec3::ZERO);
        let item = s.give(holder, "arrows", 1);
        s.world.get_mut(item).unwrap().item.as_mut().unwrap().stack = arriving;
        assert_eq!(s.with(|f| f.merge_onto_stacks(hero, item)).0, all, "{case}");
        assert_eq!([s.stack(first), s.stack(second)], after, "{case}");
        if !all {
            assert_eq!(s.stack(item), rest, "{case}");
        }
    }
}

/// When an item arrives, the item location shall immediately merge it only onto another entry of the same tag, material,
/// ability, mark, damaged, indestructible and properties, its template not compared. [CCItem::CanStack 0x00755CB0,
/// 0x00755AD2; ItemLocation::Add 0x00762240 passing the item's own cell]
#[test]
fn an_item_merges_only_onto_its_like() {
    use crate::world::state::object::Object;
    type Change = fn(&mut Object);
    fn data(o: &mut Object) -> &mut crate::game::items::ItemData {
        o.item.as_mut().unwrap()
    }
    fn other_template(o: &mut Object) {
        o.resref = "other_arrows".into();
    }
    fn other_case(o: &mut Object) {
        o.tag = "ARROWS".into();
    }
    fn other_material(o: &mut Object) {
        data(o).material = 3;
    }
    fn other_ability(o: &mut Object) {
        data(o).ability = 7;
    }
    fn marked(o: &mut Object) {
        data(o).store_mark = crate::game::store::StoreMark::Bought;
    }
    fn damaged(o: &mut Object) {
        data(o).damaged = true;
    }
    fn indestructible(o: &mut Object) {
        data(o).indestructible = true;
    }
    fn other_properties(o: &mut Object) {
        data(o).props.properties = vec![5];
    }
    struct Row {
        case: &'static str,
        change: Change,
        merges: bool,
    }
    let row = |case, change, merges| Row { case, change, merges };
    let cases = [
        row("alike", |_| {}, MERGES),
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
        let base = s.give(hero, "arrows", 10);
        let item = s.give(chest, "arrows", 5);
        change(s.world.get_mut(item).unwrap());
        assert_eq!(
            s.with(|f| f.find_location_for_or_invalid(hero, item)).0,
            merges.then_some(base),
            "{case}"
        );
    }
    let mut s = scene();
    let hero = s.hero;
    let own = s.give(hero, "arrows", 1);
    s.world.get_mut(own).unwrap().item.as_mut().unwrap().stack = ARROWS_STACK - 1;
    assert_eq!(
        s.with(|f| f.find_location_for_or_invalid(hero, own)).0,
        Some(own),
        "CanStack says yes to itself"
    );
    assert!(
        !s.with(|f| f.merge_onto_stacks(hero, own)).0,
        "the add never merges an entry onto itself"
    );
    assert_eq!(s.stack(own), ARROWS_STACK - 1);
}
