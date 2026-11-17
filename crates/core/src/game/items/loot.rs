//! Looting (DAOLib dev/ITEMS.md "Looting" and dev/PLACEABLES.md, read in the exe by lib-agent-2): what the
//! loot panel's buttons send (`SelectedChar.AcquireAllItems <container>`, `SelectedChar.AcquireItem
//! <item>`, `Container.AcquireItem <item>`), the move each makes item by item, and what a body bag's
//! use does first. The panel is the host's; these are the functions it calls.
//!
//! One item's move is the exe's `MoveItem` (0x00762C40 to 0x00762990): the destination's `CanAdd` (a
//! backpack's, 0x007CA890) and the holder's `CanRemove`; then the item leaves its holder (INVENTORY_REMOVED
//! to it) and goes to the destination (INVENTORY_ADDED to it), merged into a stack where one takes it.
//! The takes run under the global flags 0x424, of which 0x400 delivers each event at once (the item is in
//! its new place when its event runs, which the module's item-acquired chain needs: player_core's
//! INVENTORY_ADDED handler sends EVENT_TYPE_CAMPAIGN_ITEM_ACQUIRED to the module by itself, nothing here
//! does). A body bag's fill (0x006B9620) is the same move without them, the events queued.

use crate::game::items::{DELIVER_NOW, NO_ALERT};
use crate::scripting::commands::Functions;
use crate::world::state::object::ObjectType;

/// A backpack's most entries by default, stacks counting one each: the base constructor `ListItemLocation`
/// (0x007CAAE0) sets the attribute at +0x28 to 0x60. That attribute is what `can_add` tests
/// (`World::max_slots`: the party's for a pool member, which `SetMaxInventorySize` changes); a placeable's
/// starts the same: its item location is an `ItemRepository` (0x0080D310) whose constructor runs `ListItemLocation`'s
/// (0x0080D33E), and `InitFields` 0x0074EA90 makes it.
pub const BACKPACK_MAX: usize = 96;

/// bitm_base row 17, "Money - Copper": an item of StackSize 1,000,000, which the party's `Inventory` turns into its
/// money, not a backpack item (`Inventory::Add` 0x00740950; `Inventory::Remove` 0x00740300 the reverse, lowering the money).
/// Any other holder keeps it as an item in its backpack.
pub(crate) const COPPER: i32 = 17;
/// The flags a creature's takes run under (`CCCreature::HandleMessage` 0x006A1FD0, 0x006A7184): at once, no alert.
const CREATURE_TAKE: u32 = DELIVER_NOW | NO_ALERT | 0x20;
/// The body bag's money: the template `gen_im_copper.uti`.
const COPPER_ITEM: &str = "gen_im_copper";

/// A placeable's state: it cannot be added to (the exe's +0x618, which `OpenInventory` sets to
/// !bCanAddItems), what makes its emptying end its use (0x0074E710).
pub(crate) const CANNOT_ADD: &str = "cannot_add_items";
/// A placeable's state: destroyed when emptied (the exe's +0x614: its template's DieWhenEmpty, `CCPlaceable::ReadFields`
/// 0x00750370 at 0x00750813, `placeables::read_fields`).
pub(crate) const DESTROY_WHEN_EMPTY: &str = "destroy_when_empty";
/// The model of a coin bag, whose emptying destroys it (string 0x00B1BD68). The world keeps no placeable's
/// model (`strings["model"]` is for the host to fill); a body bag's is its corpse model, read from the
/// appearance the decay step kept on it.
const COIN_BAG_MODEL: &str = "plc_bagcoin03_0";

/// What a take did: the items it moved (the item as it was, one that merged into a stack too), and whether
/// any failed, for which the creature's takes tell the GUI `Inventory.FlashFullOverlay` (the host's).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loot {
    pub moved: Vec<u32>,
    pub failed: bool,
    /// The `sound_gui` row the interface plays (`PlayGUISound(row, "Click")`), where the take plays one.
    pub sound_row: Option<i32>,
}

/// The `sound_gui` row `CCCreature::HandleMessage_AcquireItemMessage` plays, "Click" (`PlayGUISound(0x12, "Click")` at 0x006A7164).
pub const ACQUIRE_ITEM_CLICK: i32 = 0x12;

/// `SelectedChar.AcquireAllItems <container>` (`CCCreature::HandleMessage` 0x006A1FD0 to
/// `ForScript_MoveAllItems` 0x00763570): every item of the container, in its list order (no droppable,
/// stolen or plot test), moved one by one into the receiver's backpack with the events delivered at once.
/// An item that does not fit stays and the rest are still tried. Nothing for a container or receiver that
/// holds no items.
pub fn acquire_all_items(f: &mut Functions<'_>, receiver: u32, container: u32) -> Loot {
    let mut loot = Loot::default();
    if !f.possessor(container) || !f.possessor(receiver) {
        // ForScript_MoveAllItems returns a default ItemMove (byte +0 = 0) for a null possessor, so the JNZ at 0x006A205B
        // is not taken and the overlay flashes.
        loot.failed = true;
        return loot;
    }
    // The list is copied first (0x00762E90), the moves made after: the container's item location as its iterator walks it
    // (a creature's Inventory without its copper).
    let items = f.location_items(container);
    // Under the flags 0x424 (CCCreature::HandleMessage 0x006A1FD0, DAOLib dev/ITEMS.md "Taking loot"): 0x4 no "Items
    // received" alert.
    f.with_flags(CREATURE_TAKE, |f| {
        for item in items {
            if f.move_into(item, receiver) {
                loot.moved.push(item);
            } else {
                loot.failed = true;
            }
        }
    });
    loot
}

/// Items made in an object's inventory from a template (the scripts' CreateItemOnObject): for a host that tests a panel.
pub fn create_items_in(f: &mut Functions<'_>, owner: u32, resref: &str, count: i32) -> u32 {
    f.create_items(resref, owner, count, "", true)
}

/// `SelectedChar.AcquireItem <item>` (`CCCreature::HandleMessage` 0x006A70E0): one item, from whatever holds
/// it, into the receiver's backpack. The flags 0x424 are or'd in at 0x006A7184 (restored at 0x006A729B), so the
/// events are delivered at once. The exe's rollback of what a failed move had moved (0x00762FB0) has nothing to undo for one item.
///
/// The "Click" (row [`ACQUIRE_ITEM_CLICK`], 0x006A7164) plays whenever the item exists, before the move; no item, no sound.
pub fn acquire_item(f: &mut Functions<'_>, receiver: u32, item: u32) -> Loot {
    let sound_row = f.item(item).is_some().then_some(ACQUIRE_ITEM_CLICK);
    let mut loot = f.with_flags(CREATURE_TAKE, |f| take_one(f, receiver, item));
    loot.sound_row = sound_row;
    loot
}

/// `Container.AcquireItem <item>` (`CCPlaceable::HandleMessage` 0x0074FCC0): one item, a pack item dropped on
/// the panel, into the placeable's own inventory. The same move, but under the flags 0x400 ONLY (or'd in at
/// 0x0074FD1B, restored at 0x0074FD7E; ITEMS.md "Taking loot"): the events are delivered at once, and neither the
/// 0x20 (REMOVED's flag 0, which no script reads) nor the 0x4 (no new-item notice) bit is set. The creature's single
/// take (`acquire_item`) runs under 0x424.
pub fn container_acquire_item(f: &mut Functions<'_>, container: u32, item: u32) -> Loot {
    f.with_flags(DELIVER_NOW, |f| take_one(f, container, item))
}

/// `Container.InventoryClosedMessage` (`CCPlaceable::HandleMessage` 0x0074E8D0, DAOLib dev/PLACEABLES.md): the
/// panel closed runs the emptied-container check (0x0074E710) on the container, so a body bag opened empty (or
/// emptied by single takes) is not interactive once it is closed, as one emptied by Take All is at once.
pub fn close_container(f: &mut Functions<'_>, container: u32) {
    f.emptied(container);
}

fn take_one(f: &mut Functions<'_>, to: u32, item: u32) -> Loot {
    let mut loot = Loot::default();
    if !f.possessor(to) || f.item(item).is_none() {
        return loot;
    }
    if f.move_into(item, to) {
        loot.moved.push(item);
    } else {
        loot.failed = true;
    }
    loot
}

/// The use of a body bag, before anything else on any use (`0x006B9620`, called from sub-action 21 at
/// 0x007A7A0C): a bag whose creature is still there gets that creature's droppable items, its backpack first
/// (its plot items after the rest) then what it wears, and its money, moved in.
/// Neither plot nor stealable flags are tested. Each item moves
/// as `MoveItem` moves it (0x00762C40), under the flags the caller has set, here none, so the events are
/// queued. Then the money (0x006B9620; COMBAT.md "The body bag", read 2026-10-22): when the creature's count
/// (+0xBF0 -> +0x28 -> +0x90) is above 0 new `gen_im_copper` items of that count are made (0x007595A0: the template's own,
/// split into full stacks), each moved into the bag as the others are (0x007634B0 over `MoveItemList` 0x00762D60, so a bag
/// that cannot add one does not get it), and the count lowered by the same amount whether or not they went in
/// (`Money::Subtract`, 0x007CA020); with no item made (JZ 0x006B9879) nothing is moved and the count stays. The order is
/// the backpack, the equipment, the money. The creature's equipped items flagged +0x5D0 (made ammunition, DefaultAmmo)
/// are destroyed first, for each weapon set (0x006A5CD0, `destroy_made_ammo`). Nothing for anything else.
pub fn fill_body_bag(f: &mut Functions<'_>, bag: u32) {
    let Some(creature) = f
        .world
        .get(bag)
        .and_then(|b| b.state.get("body_bag_of"))
        .map(|&c| c as u32)
    else {
        return;
    };
    if f.world.get(creature).is_none_or(|c| c.kind != ObjectType::Creature) {
        return;
    }
    // Each weapon set below `Equipment::GetSetCount` (0x007977B0), 0x006B9665..0x006B9680.
    for set in 0..super::SETS {
        f.destroy_made_ammo(creature, set);
    }
    let Some(c) = f.world.get(creature) else { return };
    let droppable = |f: &Functions<'_>, i: &u32| f.item(*i).is_some_and(|i| i.droppable);
    // A pool member's backpack and purse are the party's (the exe reads the creature's +0xBF0 location here). The
    // Inventory's iterator (`ItemIteratorHandle` 0x007641D0, CALL 0x006B9696; `Inventory::CreateIterator` 0x00740530) is a
    // copy of the Backpack's items then the PlotItems' (0x00740566, 0x00740582), so the moves do not disturb it. A copper item
    // a creature outside the party holds is a Backpack item (`Inventory::Add` 0x00740950 sends copper to the Money only for
    // the party), so it is walked and moved as any other.
    let carried = f.backpack_then_plot(f.world.backpack(creature).to_vec());
    let worn: Vec<u32> = c.equipped.values().chain(c.weapon_sets.values()).copied().collect();
    for item in carried.into_iter().chain(worn) {
        if droppable(f, &item) {
            f.move_into(item, bag);
        }
    }
    let money = f.world.money(creature);
    if money > 0 {
        // `CreateItemsFromTemplate` (CALL 0x006B986F) with the empty tag: the items are the template's own, their droppable
        // flag included. `ForScript_MoveItemList` (CALL 0x006B988B; `MoveItemList` 0x00762D60) moves each as any item is moved.
        let coppers = f.items_from_template(COPPER_ITEM, money);
        if !coppers.is_empty() {
            for copper in coppers {
                f.move_into(copper, bag);
            }
            f.world.purse_add(creature, -money);
        }
    }
}

/// `CCCreature::HasLootableBodyBag` (0x006AB100; DAOLib dev/ITEMS.md, "0x006AB100"): a dead creature's body bag, when it
/// has one worth a click. The exe asks: the creature dead (its vtable +0x1D0); its bag (+0x790) a placeable
/// (`GetPlaceableById` 0x005D5B40); the bag's vtable +0x100(0) non-zero, `CCPlaceable::GetAction` 0x0074C720: the primary
/// action its current state offers ([`placeable_action`]), not its interactive flag (a bag made not interactive that still holds
/// items is lootable, and a state with no action never is); and something to take: the creature's money above 0 or an item of
/// its equipment or backpack for which the predicate 0x006A4440 holds (`CCItem::IsDroppableByte`: item +0x4B0, what the
/// bag's fill moves, `fill_body_bag`), or the bag's own inventory not empty. A host with no state tables (`data` none) has
/// no action to offer. The click's use of it is
/// `GameModeExplore::GetPrimaryActionKind` (0x0070CAD0): kind 8 (use) for such a corpse, and
/// `GameModeExplore::PerformActionOnTarget` (0x00712830) swaps the corpse for its bag before `Orders::UseObject`
/// (DAOLib dev/GUI.md, "What the click does by target").
pub fn lootable_body_bag(
    world: &crate::world::World,
    data: Option<&dyn crate::world::game::Data>,
    creature: u32,
) -> Option<u32> {
    let c = world.get(creature).filter(|c| c.kind == ObjectType::Creature)?;
    if !world.creature_dead(creature) {
        return None;
    }
    let bag = crate::game::combat::body_bag::body_bag(world, creature);
    let b = world.get(bag).filter(|b| b.kind == ObjectType::Placeable)?;
    if crate::world::objects::placeables::placeable_action(world, data, bag, 0) == 0 {
        return None;
    }
    (crate::game::combat::body_bag::has_loot(world, c) || !b.inventory.is_empty()).then_some(bag)
}

impl Functions<'_> {
    /// `CCCreature::HandleEmptiedBodyBag` (0x006A93F0), on the creature of an emptied body bag: its innate type-2 effects
    /// removed (`RemoveInnateType2Effects` 0x0069B830), made not interactive (`SetObjectInteractive(0)` 0x0069BA70), for a
    /// coin bag its link to the bag (+0x790) set to -1, then, where it may decay (`CanCorpseDecay` 0x006A3AD0),
    /// `SetDecayDelay(0)` (0x0069F360).
    fn handle_emptied_body_bag(&mut self, creature: u32, coin_bag: bool) {
        crate::game::combat::remove_innate_type_2_effects(self, creature);
        self.set_object_interactive(creature, false); // CCObject::SetObjectInteractive(0) 0x0069BA70
        if coin_bag && let Some(c) = self.world.get_mut(creature) {
            c.state.remove("body_bag");
        }
        if crate::game::combat::decay::decayable(self, creature) {
            crate::game::combat::decay::set_decay_delay(self.world, creature, 0.0);
        }
    }

    /// The check after a removal from a placeable, which `Container.InventoryClosedMessage` runs too
    /// (0x0074E710): with the container not to be added to (+0x618) and its inventory empty, it is made not
    /// interactive; a body bag's creature is handled (`handle_emptied_body_bag`, 0x006A93F0, CALL 0x0074E7C9); a coin
    /// bag (by its model's name) and a placeable with +0x614 are destroyed. An ordinary body bag stays.
    pub(crate) fn emptied(&mut self, container: u32) {
        let Some(o) = self.world.get(container).filter(|o| o.kind == ObjectType::Placeable) else {
            return;
        };
        if !o.inventory.is_empty() {
            return;
        }
        // After the +0x618 block, whatever +0x618 is, an empty inventory has its innate type-2 effects removed (0x0074E81E:
        // `RemoveInnateType2Effects`, 0x0074E81C the count test).
        if o.state.get(CANNOT_ADD).copied().unwrap_or(0) == 0 {
            crate::game::combat::remove_innate_type_2_effects(self, container);
            return;
        }
        // The model's name is asked only inside the +0x664 != -1 branch (0x0074E77C), with the creature by that id
        // (`GetBodyBagModelName` 0x0074CB80, CALL 0x0074E7A5, which caches its appearance): a placeable with no linked creature is never a coin
        // bag here.
        let creature = o.state.get("body_bag_of").map(|&c| c as u32);
        let coin_bag = creature.is_some_and(|c| {
            let model = crate::world::doors::get_body_bag_model_name(self.world, self.data, container, Some(c));
            model.eq_ignore_ascii_case(COIN_BAG_MODEL)
        });
        let Some(o) = self.world.get(container) else { return };
        let destroy = coin_bag || o.state.get(DESTROY_WHEN_EMPTY).copied().unwrap_or(0) != 0;
        self.set_object_interactive(container, false); // CCObject::SetObjectInteractive(0) 0x0069BA70
        if let Some(creature) = creature.filter(|&c| self.world.get(c).is_some()) {
            self.handle_emptied_body_bag(creature, coin_bag);
        }
        // The final empty check (0x0074E81E) runs after the destroy call on a container the exe still holds; the world's destroy
        // removes it at once, so the effects are removed first.
        crate::game::combat::remove_innate_type_2_effects(self, container);
        if destroy {
            self.world.destroy(container);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::math::Vec3;
    use crate::scripting::commands::Functions;
    use crate::scripting::commands::names::{
        COUNT_ITEMS_BY_TAG, GET_CURRENT_EVENT, GET_EVENT_TYPE, INT_TO_STRING, PRINT_STRING,
    };
    use crate::test_support::{creature, world};
    use crate::world::state::object::ObjectType;
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;

    /// Fixture: the appearance whose CorpseModel the test data makes a coin bag.
    const COIN_BAG_APPEARANCE: i32 = 77;
    /// Fixture: an appearance whose CorpseModel is no coin bag.
    const OTHER_APPEARANCE: i32 = 5;
    use crate::game::items::ItemTemplate;
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::Value;
    use crate::world::World;
    use crate::world::game::Data;

    /// bitm_base: row 2 a sword (does not stack), 27 arrows (99), 17 copper (1,000,000), 50 a vial.
    struct Tables;

    impl Data for Tables {
        fn m2da_int(&self, table: i32, column: &str, row: i32, _: &str) -> Option<i32> {
            (table == 6 && column.eq_ignore_ascii_case("StackSize")).then_some(match row {
                27 => 99,
                17 => 1_000_000,
                _ => 1,
            })
        }
        fn m2da_float(&self, _: i32, _: &str, _: i32, _: &str) -> Option<f32> {
            None
        }
        fn m2da_string(&self, table: i32, column: &str, row: i32, _: &str) -> Option<String> {
            // apr_base row 77's CorpseModel is a coin bag.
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
                "arrows" => (27, 99, false, 0),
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
        let ops = vec![
            int(0),
            Op::Action {
                command: GET_CURRENT_EVENT,
                args: 0,
            },
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            int(0),
            Op::Const(Value::String(Arc::from("sword"))),
            Op::SelfObject,
            Op::Action {
                command: COUNT_ITEMS_BY_TAG,
                args: 2,
            },
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
            Op::Retn,
        ];
        Table(
            [("rec".to_owned(), Arc::new(Script::assemble("rec", ops)))]
                .into_iter()
                .collect(),
        )
    }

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
        fn with<T>(&mut self, call: impl FnOnce(&mut Functions<'_>) -> T) -> (T, Vec<String>) {
            let mut f = Functions::new(&mut self.world);
            f.data = Some(&Tables);
            f.scripts = Some(&mut self.scripts);
            let answer = call(&mut f);
            (answer, std::mem::take(&mut f.log))
        }

        fn give(&mut self, to: u32, resref: &str, count: i32) -> u32 {
            self.with(|f| f.create_items(resref, to, count, "", true)).0
        }

        fn stack(&self, item: u32) -> i32 {
            self.world.get(item).unwrap().item.as_ref().unwrap().stack
        }
    }

    #[test]
    fn take_all_moves_in_order_and_each_event_finds_the_item_in_its_place() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let (a, b) = (s.give(chest, "sword", 1), s.give(chest, "sword", 1));
        // The second sword is placed before the first (both swords alike, `FindLocationFor` 0x007CA5E0), so the chest lists b, a,
        // and the hero's pack, filled in that order, lists a, b again.
        let (loot, log) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(
            loot,
            Loot {
                moved: vec![b, a],
                failed: false,
                ..Default::default()
            }
        );
        assert_eq!(s.world.get(hero).unwrap().inventory, [a, b]);
        assert!(s.world.get(chest).unwrap().inventory.is_empty());
        // Per item REMOVED (7) to the chest, each at once with the sword already out of the chest; no ADDED (6) to the hero,
        // who is outside the party (`CCCreature::OnItemAdded` 0x006A2EE0).
        let digits = |l: &String| l.chars().filter(char::is_ascii_digit).collect::<String>();
        let seen: Vec<String> = log.iter().map(digits).collect();
        assert_eq!(seen, ["7", "1", "7", "0"], "{log:?}");
    }

    #[test]
    fn looting_into_a_member_fills_the_party_backpack_against_its_size() {
        let mut s = scene();
        let (hero, chest) = (s.world.hero(), s.chest);
        let follower = s
            .world
            .add(ObjectType::Creature, "f", "f", s.world.module(), Vec3::ZERO);
        s.world.get_mut(hero).unwrap().script = "rec".into();
        s.world.get_mut(follower).unwrap().state.insert("follower_state", 2);
        // The hero carries 95 swords, the follower one more: the party's 96, whoever holds them.
        for _ in 0..BACKPACK_MAX - 1 {
            s.give(hero, "sword", 1);
        }
        s.give(follower, "sword", 1);
        assert_eq!(s.world.backpack(hero).len(), BACKPACK_MAX);
        assert_eq!(s.world.backpack(follower).len(), BACKPACK_MAX);
        assert!(s.world.get(hero).unwrap().inventory.is_empty() && s.world.get(follower).unwrap().inventory.is_empty());
        let sword = s.give(chest, "sword", 1);
        let (loot, _) = s.with(|f| acquire_all_items(f, follower, chest));
        assert_eq!(
            loot,
            Loot {
                moved: vec![],
                failed: true,
                ..Default::default()
            }
        );
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword]);
        // The size is the party's (+0x28): raised, the same take fits, into the one backpack.
        let size = BACKPACK_MAX as i32 + 1;
        s.world
            .get_mut(s.world.party())
            .unwrap()
            .state
            .insert(crate::game::items::list_item_location::MAX_SLOTS, size);
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(loot.moved, [sword]);
        assert_eq!(s.world.backpack(follower).len(), BACKPACK_MAX + 1);
        assert_eq!(
            s.world.get(sword).unwrap().item.as_ref().unwrap().owner,
            s.world.party()
        );
        // Copper goes to the one purse.
        let copper = s.give(chest, "gen_im_copper", 30);
        s.with(|f| acquire_item(f, follower, copper));
        assert_eq!(s.world.get(s.world.party()).unwrap().state["money"], 30);
    }

    #[test]
    fn a_stack_fills_to_its_maximum_and_the_rest_goes_on() {
        let mut s = scene();
        let hero = s.hero;
        let first = s.give(hero, "arrows", 1);
        let most = s.with(|f| f.max_stack(first)).0;
        s.world.get_mut(first).unwrap().item.as_mut().unwrap().stack = most - 2;
        let second = s.give(hero, "arrows", most - 1);
        let holder = s
            .world
            .add(ObjectType::Placeable, "h", "h", s.world.module(), Vec3::ZERO);
        let arriving = s.give(holder, "arrows", 5);
        // Two go on the first, one on the second, and two are left to be placed.
        assert!(!s.with(|f| f.merge_onto_stacks(hero, arriving)).0);
        let stack = |s: &Scene, i: u32| s.world.get(i).unwrap().item.as_ref().unwrap().stack;
        assert_eq!(
            (stack(&s, first), stack(&s, second), stack(&s, arriving)),
            (most, most, 2)
        );
        // What fits is used up.
        let holder = s
            .world
            .add(ObjectType::Placeable, "h", "h", s.world.module(), Vec3::ZERO);
        // A count of 1 is the template's own stack (CreateItemsFromTemplate 0x00759612): one arrow is set.
        let fits = s.give(holder, "arrows", 1);
        s.world.get_mut(fits).unwrap().item.as_mut().unwrap().stack = 1;
        s.world.get_mut(first).unwrap().item.as_mut().unwrap().stack = most - 1;
        assert!(s.with(|f| f.merge_onto_stacks(hero, fits)).0);
        assert_eq!(stack(&s, first), most);
        // An infinite stack takes all and stays as it was.
        let holder = s
            .world
            .add(ObjectType::Placeable, "h", "h", s.world.module(), Vec3::ZERO);
        let endless = s.give(holder, "arrows", 3);
        let mut infinite = s.world.get(first).unwrap().item.clone().unwrap();
        infinite.stack = most - 1;
        infinite.props.infinite = true;
        s.world.get_mut(first).unwrap().item = Some(infinite);
        assert!(s.with(|f| f.merge_onto_stacks(hero, endless)).0);
        assert_eq!(stack(&s, first), most - 1);
    }

    #[test]
    fn a_full_pack_skips_what_does_not_fit_and_merges_stacks() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let stack = s.give(hero, "arrows", 10);
        for _ in 0..BACKPACK_MAX - 1 {
            s.give(hero, "sword", 1);
        }
        assert_eq!(s.world.get(hero).unwrap().inventory.len(), BACKPACK_MAX);
        let sword = s.give(chest, "sword", 1);
        let arrows = s.give(chest, "arrows", 5);
        let vial = s.give(chest, "vial", 1);
        let copper = s.give(chest, "gen_im_copper", 250);
        let sword2 = s.give(chest, "sword", 1);
        let (loot, _log) = s.with(|f| acquire_all_items(f, hero, chest));
        // The arrows merged, the plot vial and the copper are not counted against the limit, both swords stay. The
        // hero here is no pool member, so its Inventory's owner is not the party and the copper stays a stack.
        assert_eq!(
            loot,
            Loot {
                moved: vec![arrows, vial, copper],
                failed: true,
                ..Default::default()
            }
        );
        assert_eq!(s.stack(stack), 15);
        assert!(s.world.get(arrows).is_none());
        assert_eq!(s.world.get(hero).unwrap().inventory.len(), BACKPACK_MAX + 2);
        // sword2 was placed before sword (`FindLocationFor` 0x007CA5E0: the swords are alike).
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword2, sword]);
        // Copper taken by a creature outside the party stays a copper stack (`Inventory::Add` 0x00740950).
        assert!(s.world.get(hero).unwrap().state.get("money").is_none_or(|&m| m == 0));
        assert_eq!(s.stack(copper), 250);
    }

    #[test]
    fn copper_taken_by_a_party_member_goes_to_the_purse_and_is_deleted() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        let copper = s.give(chest, "gen_im_copper", 250);
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(loot.moved, [copper]);
        assert_eq!(s.world.get(s.world.pack_of(hero)).unwrap().state["money"], 250);
        assert!(s.world.get(copper).is_none());
    }

    /// `Inventory::Add` (0x00740950): a plot item (+0x2C4 set) goes to the PlotItems before the copper test (the branch at
    /// 0x007409CA), so plot copper taken by a party member is kept as an item, not put in the purse.
    #[test]
    fn inventory_add_0x00740950_keeps_plot_copper_as_an_item() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        /// Fixture: a stack of coppers.
        const COPPERS: i32 = 250;
        let copper = s.give(chest, "gen_im_copper", COPPERS);
        s.world.get_mut(copper).unwrap().item.as_mut().unwrap().plot = true;
        s.with(|f| acquire_all_items(f, hero, chest));
        assert!(s.world.get(copper).is_some());
        assert!(s.world.backpack(s.world.pack_of(hero)).contains(&copper));
        assert!(
            s.world
                .get(s.world.pack_of(hero))
                .unwrap()
                .state
                .get("money")
                .is_none_or(|&m| m == 0)
        );
    }

    #[test]
    fn created_copper_onto_a_party_member_is_money_with_no_item_and_no_added_event() {
        // CreateItemOnObject adds through `Inventory::Add` 0x00740950 (DAOLib dev/ITEMS.md "Copper made by it", #178).
        let mut s = scene();
        let hero = s.hero;
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        let queued = s.world.queue_len();
        let id = s.give(hero, "gen_im_copper", 250);
        assert_ne!(id, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(s.world.get(s.world.pack_of(hero)).unwrap().state["money"], 250);
        assert!(s.world.get(id).is_none());
        assert!(s.world.backpack(hero).is_empty());
        assert_eq!(s.world.queue_len(), queued);
        // More than one stack (StackSize 1,000,000): the whole amount, however split.
        let id = s.give(hero, "gen_im_copper", 1_500_000);
        assert_ne!(id, crate::scripting::value::OBJECT_INVALID);
        assert_eq!(s.world.get(s.world.pack_of(hero)).unwrap().state["money"], 1_500_250);
        assert!(s.world.backpack(hero).is_empty());
    }

    /// `Inventory::Add` (0x00740950): an item neither copper nor a recipe goes on to the Backpack's Add (the slot +4
    /// call at 0x00740AAD), which places it in the pack and raises INVENTORY_ADDED; copper's branch (0x00740A56) and the
    /// recipe's (0x00740A8F) jump past it.
    #[test]
    fn inventory_add_0x00740950_places_any_other_item_and_raises_added() {
        let mut s = scene();
        let hero = s.hero;
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        s.world.truncate_queue(0);
        let sword = s.give(hero, "sword", 1);
        assert!(s.world.get(sword).is_some());
        assert!(s.world.backpack(s.world.pack_of(hero)).contains(&sword));
        assert!(
            s.world
                .pending_events()
                .iter()
                .any(|(_, q)| q.event.kind == crate::game::items::EVENT_INVENTORY_ADDED)
        );
        assert!(
            s.world
                .get(s.world.pack_of(hero))
                .unwrap()
                .state
                .get("money")
                .is_none_or(|&m| m == 0)
        );
        // Copper into the same pack raises none (the branch makes no call to the Backpack).
        s.world.truncate_queue(0);
        let copper = s.give(hero, "gen_im_copper", 4);
        assert!(s.world.get(copper).is_none());
        assert!(
            s.world
                .pending_events()
                .iter()
                .all(|(_, q)| q.event.kind != crate::game::items::EVENT_INVENTORY_ADDED)
        );
        assert_eq!(s.world.get(s.world.pack_of(hero)).unwrap().state["money"], 4);
    }

    #[test]
    fn created_copper_onto_a_creature_outside_the_pool_stays_a_stack_and_raises_no_added() {
        let mut s = scene();
        let hero = s.hero;
        let queued = s.world.queue_len();
        let id = s.give(hero, "gen_im_copper", 250);
        assert_eq!(s.world.backpack(hero), [id]);
        assert_eq!(s.stack(id), 250);
        assert!(s.world.get(hero).unwrap().state.get("money").is_none_or(|&m| m == 0));
        // The creature is outside the party: no INVENTORY_ADDED (`CCCreature::OnItemAdded` 0x006A2EE0).
        assert_eq!(s.world.queue_len(), queued);
    }

    #[test]
    fn a_recipe_into_a_party_member_is_learnt_once_and_deleted_with_no_event() {
        // `Inventory::Add` 0x00740950's base-0x6C branch, `Inventory::LearnRecipe` 0x007408B0 (#216).
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        let queued = s.world.queue_len();
        let id = s.give(hero, "recipe_5", 1);
        assert!(s.world.get(id).is_none(), "the item is deleted");
        assert!(s.world.backpack(hero).is_empty());
        assert_eq!(s.world.recipes, [5]);
        assert_eq!(s.world.queue_len(), queued, "no INVENTORY_ADDED");
        assert!(!s.world.interface.items_alert, "no Items received alert");
        // Learnt already: not appended again, and the item still goes.
        let again = s.give(hero, "recipe_5", 1);
        assert!(s.world.get(again).is_none());
        assert_eq!(s.world.recipes, [5]);
        // In the order learnt; taken from a chest the same way.
        let loot = s.give(chest, "recipe_3", 1);
        assert_eq!(
            s.world.get(chest).unwrap().inventory,
            [loot],
            "a placeable keeps it as an item"
        );
        let (taken, _) = s.with(|f| acquire_item(f, hero, loot));
        assert_eq!(taken.moved, [loot]);
        assert!(s.world.get(loot).is_none());
        assert_eq!(s.world.recipes, [5, 3]);
        assert!(s.world.backpack(hero).is_empty());
    }

    /// `ECDynArray::IndexOf` (0x00768B80) answers -1 where no element of a list that has some equals the id, and
    /// `Inventory::LearnRecipe` (0x007408B0) then appends it after those already known.
    #[test]
    fn index_of_0x00768b80_finds_no_other_id_so_a_new_recipe_is_appended() {
        let mut s = scene();
        let hero = s.hero;
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        s.world.recipes = vec![1, 2];
        let id = s.give(hero, "recipe_3", 1);
        assert!(s.world.get(id).is_none());
        assert_eq!(s.world.recipes, [1, 2, 3]);
    }

    /// `ECDynArray::IndexOf` (0x00768B80) searches the whole list from its start: an id known before the last is found,
    /// so learning it again appends nothing, and the recipe item is still taken.
    #[test]
    fn index_of_0x00768b80_finds_an_id_anywhere_in_the_list() {
        let mut s = scene();
        let hero = s.hero;
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        s.world.recipes = vec![5, 1, 2];
        let id = s.give(hero, "recipe_5", 1);
        assert!(s.world.get(id).is_none(), "the item is still deleted");
        assert!(s.world.backpack(hero).is_empty());
        assert_eq!(s.world.recipes, [5, 1, 2]);
    }

    #[test]
    fn a_recipe_into_a_creature_outside_the_pool_is_its_own_and_a_plot_recipe_is_an_item() {
        let mut s = scene();
        let hero = s.hero;
        let id = s.give(hero, "recipe_3", 1);
        assert!(s.world.get(id).is_none());
        assert_eq!(s.world.get(hero).unwrap().recipes, [3]);
        assert!(s.world.recipes.is_empty(), "not the party's");
        // A plot recipe (+0x2C4 set) goes to the plot items before the recipe test: an item.
        let queued = s.world.queue_len();
        let plot = s.give(hero, "recipe_plot", 1);
        assert_eq!(s.world.backpack(hero), [plot]);
        assert_eq!(s.world.get(hero).unwrap().recipes, [3]);
        assert_eq!(s.world.queue_len(), queued, "outside the party: no event");
    }

    /// `CCItem::CanStack` (0x00755CB0) has no identity test: a stack under its maximum says yes to itself, and the walk of
    /// `ItemLocation::Add` (0x00762240) is what skips the item's own cell, so a stack in the pack is never merged onto itself.
    #[test]
    fn can_stack_0x00755cb0_has_no_identity_test_and_add_skips_the_items_own_cell() {
        let mut s = scene();
        let hero = s.hero;
        let base = s.give(hero, "arrows", 1);
        // Under its maximum, as a stack that can take more is.
        let held = s.with(|f| f.max_stack(base)).0 - 1;
        s.world.get_mut(base).unwrap().item.as_mut().unwrap().stack = held;
        assert_eq!(s.with(|f| f.find_location_for_or_invalid(hero, base)).0, Some(base));
        assert!(!s.with(|f| f.merge_onto_stacks(hero, base)).0);
        assert_eq!(s.world.get(base).unwrap().item.as_ref().unwrap().stack, held);
    }

    #[test]
    fn stacks_merge_only_when_can_stack_says_so() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let base = s.give(hero, "arrows", 10);
        let alike = s.give(chest, "arrows", 5);
        let other = |s: &mut Scene, change: &dyn Fn(&mut crate::world::state::object::Object)| {
            // Each in a holder of its own: made into the chest it would merge onto `alike`.
            let area = s.world.get(chest).unwrap().area;
            let holder = s.world.add(ObjectType::Placeable, "h", "h", area, Vec3::ZERO);
            let item = s.give(holder, "arrows", 5);
            change(s.world.get_mut(item).unwrap());
            s.with(|f| f.find_location_for_or_invalid(hero, item)).0
        };
        // The same tag, material, ability, trade state, flags and properties: it merges (the resref is not compared).
        assert_eq!(s.with(|f| f.find_location_for_or_invalid(hero, alike)).0, Some(base));
        // A different tag (the compare is case-sensitive), material, ability, trade state or property list: it does not.
        assert_eq!(other(&mut s, &|o| o.tag = "ARROWS".into()), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().material = 3), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().ability = 7), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().trade = 1), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().damaged = true), None);
        assert_eq!(other(&mut s, &|o| o.item.as_mut().unwrap().indestructible = true), None);
        assert_eq!(
            other(&mut s, &|o| o.item.as_mut().unwrap().props.properties = vec![5]),
            None
        );
        // Another template under the same tag merges: the tag stands for it.
        assert_eq!(other(&mut s, &|o| o.resref = "other_arrows".into()), Some(base));
    }

    #[test]
    fn an_emptied_body_bag_stays_not_interactive_and_a_coin_bag_goes() {
        let mut s = scene();
        let (hero, bag) = (s.hero, s.chest);
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        s.give(bag, "sword", 1);
        s.with(|f| acquire_all_items(f, hero, bag));
        assert_eq!(s.world.get(bag).unwrap().state["interactive"], 0);
        assert_eq!(s.world.get(corpse).unwrap().state["interactive"], 0);
        // Its decay starts at once where it may decay (0x006A93F0: SetDecayDelay(0)).
        assert!(s.world.get(corpse).unwrap().creature.decay.delay_set);
        let coins = s.world.add(ObjectType::Placeable, "coins", "coins", module, Vec3::ZERO);
        let c = s.world.get_mut(coins).unwrap();
        c.state.insert(CANNOT_ADD, 1);
        c.strings.insert("model", COIN_BAG_MODEL.to_owned());
        // The coin-bag test is inside the +0x664 != -1 branch (0x0074E77C): a model name alone destroys nothing.
        s.give(coins, "arrows", 3);
        s.with(|f| acquire_all_items(f, hero, coins));
        assert!(s.world.get(coins).is_some(), "no creature linked: not a coin bag");
        let linked = s
            .world
            .add(ObjectType::Placeable, "linked", "linked", module, Vec3::ZERO);
        let c = s.world.get_mut(linked).unwrap();
        c.state.insert(CANNOT_ADD, 1);
        c.state.insert("body_bag_of", corpse as i32);
        // The name tested is the bag's corpse model (`GetBodyBagModelName` 0x0074CB80, CALL 0x0074E7A5), the test data's
        // coin bag for this appearance, not a model of its own.
        c.state
            .insert(crate::world::doors::BODY_BAG_APPEARANCE, COIN_BAG_APPEARANCE);
        s.give(linked, "arrows", 3);
        s.with(|f| acquire_all_items(f, hero, linked));
        assert!(s.world.get(linked).is_none());
        // A container that may be added to (+0x618 cleared, as OpenInventory with bCanAddItems does; the constructor's is 1,
        // `InitFields` 0x0074EC94) is not emptied.
        let open = s.world.add(ObjectType::Placeable, "open", "open", module, Vec3::ZERO);
        s.world.get_mut(open).unwrap().state.insert(CANNOT_ADD, 0);
        // CreateItemOnObject made it interactive (0x00673896); taking all from it leaves that as it is.
        s.give(open, "sword", 1);
        s.with(|f| acquire_all_items(f, hero, open));
        assert!(
            s.world
                .get(open)
                .is_some_and(|o| o.state.get("interactive").copied() == Some(1))
        );
    }

    #[test]
    fn an_emptied_body_bag_dressed_as_a_coin_bag_is_destroyed() {
        let mut s = scene();
        let hero = s.hero;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        let bag = s.world.add(ObjectType::Placeable, "bag", "bag", module, Vec3::ZERO);
        let o = s.world.get_mut(bag).unwrap();
        o.state.insert("body_bag_of", corpse as i32);
        o.state
            .insert(crate::world::doors::BODY_BAG_APPEARANCE, COIN_BAG_APPEARANCE);
        o.state.insert(CANNOT_ADD, 1);
        s.give(bag, "arrows", 3);
        s.with(|f| acquire_all_items(f, hero, bag));
        assert!(s.world.get(bag).is_none());
        // Another corpse model leaves the bag.
        let other = s.world.add(ObjectType::Placeable, "bag2", "bag2", module, Vec3::ZERO);
        let o = s.world.get_mut(other).unwrap();
        o.state.insert("body_bag_of", corpse as i32);
        o.state
            .insert(crate::world::doors::BODY_BAG_APPEARANCE, OTHER_APPEARANCE);
        o.state.insert(CANNOT_ADD, 1);
        s.give(other, "arrows", 3);
        s.with(|f| acquire_all_items(f, hero, other));
        assert!(s.world.get(other).is_some());
    }

    /// An empty, closed body bag linked to a fresh corpse, its bag (+0x790) recorded on the corpse; `coin` gives it the
    /// coin bag's corpse model.
    fn emptied_bag(s: &mut Scene, coin: bool) -> (u32, u32) {
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        let bag = s.world.add(ObjectType::Placeable, "bag", "bag", module, Vec3::ZERO);
        let o = s.world.get_mut(bag).unwrap();
        o.state.insert("body_bag_of", corpse as i32);
        o.state.insert(CANNOT_ADD, 1);
        let appearance = if coin { COIN_BAG_APPEARANCE } else { OTHER_APPEARANCE };
        o.state.insert(crate::world::doors::BODY_BAG_APPEARANCE, appearance);
        s.world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
        (corpse, bag)
    }

    /// 0x006A93F3: `RemoveInnateType2Effects` on the creature: its valid innate type-2 effect goes, one of another type stays.
    #[test]
    fn an_emptied_body_bags_creature_loses_its_innate_type_2_effects() {
        let mut s = scene();
        let (corpse, bag) = emptied_bag(&mut s, false);
        let innate = |id: i32, kind: i32| crate::game::effects::EffectData {
            id,
            kind,
            duration_type: crate::game::effects::DURATION_INNATE,
            ..Default::default()
        };
        s.world.get_mut(corpse).unwrap().effects = vec![
            innate(1, crate::game::combat::INTERACTIVE_EFFECT_TYPE),
            innate(2, crate::game::combat::INTERACTIVE_EFFECT_TYPE + 1),
        ]
        .into();
        s.with(|f| f.emptied(bag));
        let listed = &s.world.get(corpse).unwrap().effects;
        let left: Vec<i32> = listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect();
        assert_eq!(left, [2]);
    }

    /// 0x006A93F8..0x006A93FC: `SetObjectInteractive(0)` on the creature.
    #[test]
    fn an_emptied_body_bags_creature_is_made_not_interactive() {
        let mut s = scene();
        let (corpse, bag) = emptied_bag(&mut s, false);
        s.world.get_mut(corpse).unwrap().state.insert("interactive", 1);
        s.with(|f| f.emptied(bag));
        assert_eq!(s.world.get(corpse).unwrap().state["interactive"], 0);
    }

    /// 0x006A9401..0x006A9408: only for a coin bag is the creature's bag (+0x790) set to -1; an ordinary bag's link stays.
    #[test]
    fn only_a_coin_bags_creature_loses_its_link_to_the_bag() {
        let mut s = scene();
        let (corpse, bag) = emptied_bag(&mut s, true);
        s.with(|f| f.emptied(bag));
        assert!(!s.world.get(corpse).unwrap().state.contains_key("body_bag"));
        let (corpse, bag) = emptied_bag(&mut s, false);
        s.with(|f| f.emptied(bag));
        assert_eq!(s.world.get(corpse).unwrap().state["body_bag"], bag as i32);
    }

    /// 0x006A9412..0x006A9421: where `CanCorpseDecay` allows it, `SetDecayDelay(0)`: the decay starts at once.
    #[test]
    fn an_emptied_body_bags_decayable_creature_starts_decaying() {
        let mut s = scene();
        let (corpse, bag) = emptied_bag(&mut s, false);
        assert!(!s.world.get(corpse).unwrap().creature.decay.delay_set);
        s.with(|f| f.emptied(bag));
        assert!(s.world.get(corpse).unwrap().creature.decay.delay_set);
    }

    /// JZ 0x006A9426: a creature `CanCorpseDecay` refuses (a non-combatant) gets no decay delay.
    #[test]
    fn an_emptied_body_bags_creature_that_may_not_decay_gets_no_delay() {
        let mut s = scene();
        let (corpse, bag) = emptied_bag(&mut s, false);
        s.world.get_mut(corpse).unwrap().state.insert("combatant", 1);
        s.with(|f| f.emptied(bag));
        let c = s.world.get(corpse).unwrap();
        assert!(!c.creature.decay.delay_set);
        // The rest of the handling still runs.
        assert_eq!(c.state["interactive"], 0);
    }

    #[test]
    fn closing_an_empty_body_bags_panel_makes_it_not_interactive() {
        let mut s = scene();
        let bag = s.chest;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        let o = s.world.get_mut(bag).unwrap();
        o.state.insert("body_bag_of", corpse as i32);
        o.state.insert(CANNOT_ADD, 1);
        s.with(|f| close_container(f, bag));
        assert_eq!(s.world.get(bag).unwrap().state["interactive"], 0);
        // The body bag's creature is handled too (`HandleEmptiedBodyBag` 0x006A93F0).
        assert_eq!(s.world.get(corpse).unwrap().state["interactive"], 0);
    }

    #[test]
    fn closing_a_containers_panel_with_items_left_leaves_it_interactive() {
        let mut s = scene();
        let module = s.world.module();
        let full = s.world.add(ObjectType::Placeable, "full", "full", module, Vec3::ZERO);
        s.world.get_mut(full).unwrap().state.insert(CANNOT_ADD, 1);
        // CreateItemOnObject made it interactive (0x00673896); closing its panel with items left leaves that as it is.
        s.give(full, "sword", 1);
        s.with(|f| close_container(f, full));
        assert_eq!(s.world.get(full).unwrap().state.get("interactive").copied(), Some(1));
    }

    #[test]
    fn a_single_take_works_both_ways() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let (a, b) = (s.give(chest, "sword", 1), s.give(chest, "sword", 1));
        let (loot, _) = s.with(|f| acquire_item(f, hero, b));
        assert_eq!(
            loot,
            Loot {
                moved: vec![b],
                failed: false,
                sound_row: Some(ACQUIRE_ITEM_CLICK),
            }
        );
        assert_eq!(s.world.get(hero).unwrap().inventory, [b]);
        assert_eq!(s.world.get(chest).unwrap().inventory, [a]);
        let (loot, _) = s.with(|f| container_acquire_item(f, chest, b));
        assert_eq!(
            loot,
            Loot {
                moved: vec![b],
                failed: false,
                ..Default::default()
            }
        );
        // b goes back before a, the sword alike (`FindLocationFor` 0x007CA5E0).
        assert_eq!(s.world.get(chest).unwrap().inventory, [b, a]);
        assert!(s.world.get(hero).unwrap().inventory.is_empty());
        // Nothing for an item that is not there.
        assert_eq!(s.with(|f| acquire_item(f, hero, 9999)).0, Loot::default());
    }

    #[test]
    fn a_body_bags_use_moves_the_droppable_items_and_the_money_in() {
        let mut s = scene();
        let (corpse, bag) = (s.hero, s.chest);
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        let (kept, carried, worn) = (
            s.give(corpse, "sword", 1),
            s.give(corpse, "sword", 1),
            s.give(corpse, "sword", 1),
        );
        s.world.get_mut(kept).unwrap().item.as_mut().unwrap().droppable = false;
        s.world.get_mut(corpse).unwrap().state.insert("money", 130);
        s.with(|f| f.detach(worn));
        s.world.get_mut(corpse).unwrap().equipped.insert(4, worn);
        s.world.get_mut(worn).unwrap().item.as_mut().unwrap().owner = corpse;
        s.with(|f| fill_body_bag(f, bag));
        let held = s.world.get(bag).unwrap().inventory.clone();
        assert_eq!(held.len(), 3);
        // worn, added after carried, is placed before it (the swords are alike, `FindLocationFor` 0x007CA5E0).
        assert_eq!(held[..2], [worn, carried]);
        let copper = held[2];
        assert_eq!(
            (s.world.get(copper).unwrap().resref.as_str(), s.stack(copper)),
            ("gen_im_copper", 130)
        );
        assert_eq!(s.world.get(corpse).unwrap().inventory, [kept]);
        assert!(s.world.get(corpse).unwrap().equipped.is_empty());
        assert_eq!(s.world.get(corpse).unwrap().state["money"], 0);
        // Not a body bag: nothing.
        s.with(|f| fill_body_bag(f, corpse));
    }

    /// `CCCreature::MoveLootToBag` (0x006B9620) lowers a positive purse by its whole count (`Money::Subtract` 0x007CA020)
    /// once the copper item is in the bag: the creature's purse ends at 0, its change byte set (0x007CA04C).
    #[test]
    fn money_subtract_0x007ca020_empties_the_purse_moved_into_a_body_bag() {
        let mut s = scene();
        let bag = s.chest;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        s.world.set_money(corpse, 250);
        assert!(crate::game::party::member_gui_stats::take_money_changed(
            &mut s.world,
            corpse
        ));
        s.with(|f| fill_body_bag(f, bag));
        assert_eq!(s.world.money(corpse), 0);
        assert!(crate::game::party::member_gui_stats::take_money_changed(
            &mut s.world,
            corpse
        ));
        let copper = *s.world.get(bag).unwrap().inventory.last().unwrap();
        assert_eq!(s.stack(copper), 250);
    }

    /// `ScriptBackend::ForScript_MoveItemList` (0x007634B0, CALL 0x006B988B) moves the new copper as `MoveItemToSlot` moves
    /// any item, with no flags held: a bag whose `CanAdd` refuses it (full) does not get it, and the creature's money is
    /// lowered all the same (`Money::Subtract` 0x007CA020 reads nothing of the move).
    #[test]
    fn for_script_move_item_list_0x007634b0_a_full_bag_does_not_get_the_copper() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        let sword = s.give(bag, "sword", 1);
        s.world.set_max_slots(bag, 1);
        s.world.set_money(corpse, 50);
        s.with(|f| fill_body_bag(f, bag));
        assert_eq!(
            s.world.get(bag).unwrap().inventory,
            [sword],
            "no copper in the full bag"
        );
        assert_eq!(s.world.money(corpse), 0, "the money lowered all the same");
    }

    /// A fresh corpse and the scene's chest as its body bag (the bag's +0x664 linking it).
    fn corpse_and_bag(s: &mut Scene) -> (u32, u32) {
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        let bag = s.chest;
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        (corpse, bag)
    }

    /// An item made in the corpse's backpack put on it instead, in `slot` of the active set or, with `set`, of that set.
    fn wear(s: &mut Scene, corpse: u32, resref: &str, slot: i32, set: Option<i32>) -> u32 {
        let item = s.give(corpse, resref, 1);
        s.with(|f| f.detach(item));
        let c = s.world.get_mut(corpse).unwrap();
        match set {
            Some(set) => c.weapon_sets.insert((set, slot), item),
            None => c.equipped.insert(slot, item),
        };
        s.world.get_mut(item).unwrap().item.as_mut().unwrap().owner = corpse;
        item
    }

    /// 0x006B9665..0x006B9680: `DestroyMadeAmmo` (0x006A5CD0) for every weapon set below `GetSetCount` before anything
    /// moves: the made ammunition of the active set and of the other is destroyed, none of it reaches the bag.
    #[test]
    fn move_loot_to_bag_destroys_every_weapon_sets_made_ammunition_first() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        let active = wear(&mut s, corpse, "arrows", crate::game::items::SLOT_RANGEDAMMO, None);
        let other = wear(&mut s, corpse, "arrows", crate::game::items::SLOT_RANGEDAMMO, Some(1));
        for ammo in [active, other] {
            s.world.get_mut(ammo).unwrap().item.as_mut().unwrap().made = true;
        }
        s.with(|f| fill_body_bag(f, bag));
        assert!(s.world.get(active).is_none());
        assert!(s.world.get(other).is_none());
        assert!(s.world.get(bag).unwrap().inventory.is_empty());
    }

    /// 0x006B96EE..0x006B971A: each droppable item (+0x4B0) of the creature's Inventory goes into the bag, a non-droppable
    /// one stays; the walk is of a copy of the list (`Inventory::CreateIterator` 0x00740530), so the moves skip none.
    #[test]
    fn move_loot_to_bag_moves_every_droppable_pack_item_and_keeps_the_rest() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        let (a, kept, b, c) = (
            s.give(corpse, "sword", 1),
            s.give(corpse, "sword", 1),
            s.give(corpse, "arrows", 5),
            s.give(corpse, "sword", 1),
        );
        s.world.get_mut(kept).unwrap().item.as_mut().unwrap().droppable = false;
        s.with(|f| fill_body_bag(f, bag));
        let held = s.world.backpack(bag);
        assert!([a, b, c].iter().all(|i| held.contains(i)));
        assert!(!held.contains(&kept));
        assert_eq!(s.world.get(corpse).unwrap().inventory, [kept]);
    }

    /// `Inventory::CreateIterator` (0x00740530) appends the Backpack's items, then the PlotItems': with room for one more item in
    /// the bag, the sword walked first takes it and the plot vial, ahead of it in the corpse's list, does not fit.
    #[test]
    fn move_loot_to_bag_moves_plot_items_after_the_rest() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        let vial = s.give(corpse, "vial", 1);
        let sword = s.give(corpse, "sword", 1);
        let c = s.world.get_mut(corpse).unwrap();
        c.inventory = vec![vial, sword];
        s.world.set_max_slots(bag, 1);
        s.with(|f| fill_body_bag(f, bag));
        assert_eq!(s.world.backpack(bag), [sword]);
        assert_eq!(s.world.backpack(corpse), [vial]);
        // With room, the droppable plot item is moved too: no plot test (0x006B96EE reads +0x4B0 alone).
        s.world.set_max_slots(bag, BACKPACK_MAX as i32);
        s.with(|f| fill_body_bag(f, bag));
        assert!(s.world.backpack(bag).contains(&vial));
    }

    /// A creature outside the party keeps copper as a Backpack item (`Inventory::Add` 0x00740950 sends it to the Money only
    /// for the party), which the Inventory's iterator walks (0x00740566): it is moved into the bag as any other item, and with
    /// no money counted no further copper is made.
    #[test]
    fn move_loot_to_bag_moves_a_creatures_copper_item_as_any_other() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        let copper = s.give(corpse, COPPER_ITEM, 40);
        assert!(s.world.backpack(corpse).contains(&copper));
        s.with(|f| fill_body_bag(f, bag));
        assert!(s.world.backpack(corpse).is_empty());
        assert_eq!(s.world.backpack(bag), [copper]);
        assert_eq!(s.stack(copper), 40);
    }

    /// `Inventory::Remove` (0x00740300) sends an ordinary item to the Backpack's remove (slot +8, 0x007403EB): it leaves the
    /// creature's pack, the rest stays.
    #[test]
    fn inventory_remove_takes_an_ordinary_item_out_of_the_pack() {
        let mut s = scene();
        let (corpse, _) = corpse_and_bag(&mut s);
        let (sword, arrows) = (s.give(corpse, "sword", 1), s.give(corpse, "arrows", 5));
        assert_eq!(s.with(|f| f.remove_item(sword, -1)).0, 1);
        assert!(s.world.get(sword).is_none());
        assert_eq!(s.world.backpack(corpse), [arrows]);
    }

    /// A plot item (+0x2C4, tested first at 0x00740366) goes to the PlotItems' remove (0x0074038D): it leaves the pack too.
    #[test]
    fn inventory_remove_takes_a_plot_item_out_of_the_pack() {
        let mut s = scene();
        let (corpse, _) = corpse_and_bag(&mut s);
        let vial = s.give(corpse, "vial", 1);
        assert!(s.world.get(vial).unwrap().item.as_ref().unwrap().plot);
        let sword = s.give(corpse, "sword", 1);
        s.with(|f| f.remove_item(vial, -1));
        assert!(s.world.get(vial).is_none());
        assert_eq!(s.world.backpack(corpse), [sword]);
    }

    /// A copper item of a creature outside the party is its Backpack's (`Inventory::Add` 0x00740950), the holder its removal
    /// goes to (+0x4E8, `ItemLocation::Add` 0x00762240): it is taken out as an item, and the Money branch (`Money::Subtract`
    /// at 0x007403BB) never runs, so the purse is untouched.
    #[test]
    fn inventory_remove_takes_a_creatures_copper_as_an_item_and_leaves_its_purse() {
        let mut s = scene();
        let (corpse, _) = corpse_and_bag(&mut s);
        s.world.set_money(corpse, 70);
        let copper = s.give(corpse, COPPER_ITEM, 40);
        assert_eq!(s.world.money(corpse), 70);
        assert_eq!(s.with(|f| f.remove_item(copper, -1)).0, 40);
        assert!(s.world.get(copper).is_none());
        assert!(s.world.backpack(corpse).is_empty());
        assert_eq!(s.world.money(corpse), 70);
    }

    /// 0x006B976F..0x006B97FC: after the Inventory, each droppable item of the Equipment, every weapon set, goes into the bag; a
    /// non-droppable worn item stays on.
    #[test]
    fn move_loot_to_bag_moves_droppable_worn_items_of_every_set() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        let worn = wear(&mut s, corpse, "sword", crate::game::items::SLOT_MAIN, None);
        let other_set = wear(&mut s, corpse, "arrows", crate::game::items::SLOT_RANGEDAMMO, Some(1));
        let kept = wear(&mut s, corpse, "sword", crate::game::items::SLOT_MAIN, Some(1));
        s.world.get_mut(kept).unwrap().item.as_mut().unwrap().droppable = false;
        s.with(|f| fill_body_bag(f, bag));
        let held = s.world.backpack(bag);
        assert!(held.contains(&worn) && held.contains(&other_set));
        assert!(!held.contains(&kept));
        let c = s.world.get(corpse).unwrap();
        assert!(c.equipped.is_empty());
        assert_eq!(c.weapon_sets.values().copied().collect::<Vec<_>>(), [kept]);
    }

    /// JLE 0x006B984F: no money (0, or below it) makes no copper item, and the purse is left as it is.
    #[test]
    fn move_loot_to_bag_makes_no_copper_without_money() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        s.with(|f| fill_body_bag(f, bag));
        assert!(s.world.backpack(bag).is_empty());
        s.world.set_money(corpse, -5);
        s.with(|f| fill_body_bag(f, bag));
        assert!(s.world.backpack(bag).is_empty());
        assert_eq!(s.world.money(corpse), -5);
    }

    /// CALL 0x006B986F: the copper is `CreateItemsFromTemplate`'s (0x007595A0) with the empty tag, nothing set on it after, so
    /// it is the template's own item: not droppable (the template load's default).
    #[test]
    fn move_loot_to_bag_makes_the_copper_as_its_template_has_it() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        s.world.set_money(corpse, 250);
        s.with(|f| fill_body_bag(f, bag));
        let held = s.world.backpack(bag).to_vec();
        assert_eq!(held.len(), 1);
        let data = s.world.get(held[0]).unwrap().item.as_ref().unwrap();
        assert_eq!((data.stack, data.droppable, data.owner), (250, false, bag));
    }

    /// CALL 0x006B988B: the copper goes in through `MoveItemList` (0x00762D60), each item as `MoveItemToSlot` moves it, so it
    /// merges onto a copper stack the bag already holds; the purse is lowered by its whole count each time.
    #[test]
    fn move_loot_to_bag_merges_the_copper_onto_the_bags_stack() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        s.world.set_money(corpse, 250);
        s.with(|f| fill_body_bag(f, bag));
        s.world.set_money(corpse, 30);
        s.with(|f| fill_body_bag(f, bag));
        let held = s.world.backpack(bag).to_vec();
        assert_eq!(held.len(), 1);
        assert_eq!(s.stack(held[0]), 280);
        assert_eq!(s.world.money(corpse), 0);
    }

    /// The moves run under the global flags as the caller left them, none (no 0x400 set before CALL 0x006B971A): the bag's
    /// INVENTORY_ADDED is queued with int 0 at 0, and its script has not run when the fill answers.
    #[test]
    fn move_loot_to_bag_queues_the_bags_inventory_added() {
        let mut s = scene();
        let (corpse, bag) = corpse_and_bag(&mut s);
        let sword = s.give(corpse, "sword", 1);
        s.world.truncate_queue(0);
        let ((), printed) = s.with(|f| fill_body_bag(f, bag));
        assert!(printed.is_empty());
        let added: Vec<_> = s
            .world
            .pending_events()
            .iter()
            .filter(|(_, q)| q.event.kind == crate::game::items::EVENT_INVENTORY_ADDED)
            .map(|(_, q)| (q.event.target, q.event.objects.clone(), q.event.ints.clone()))
            .collect();
        assert_eq!(added, [(bag, vec![sword], vec![0])]);
    }

    #[test]
    fn a_corpse_has_a_lootable_body_bag_while_it_or_its_bag_holds_something() {
        // #238: a click on a dead darkspawn opens its bag (0x006AB100, 0x0070CAD0, 0x00712830).
        let mut s = scene();
        let bag = s.chest;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        s.world.get_mut(bag).unwrap().state.insert("interactive", 1);
        s.world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
        let vial = s.give(corpse, "sword", 1);
        // Alive: no.
        s.world.set_dead_for_test(corpse, false);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        // Dead with a droppable item: its bag.
        s.world.set_dead_for_test(corpse, true);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
        // The item moved into the bag: still the bag.
        s.with(|f| fill_body_bag(f, bag));
        assert!(s.world.backpack(bag).contains(&vial));
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
        // Emptied (taken by the hero): nothing to take, and the bag not interactive.
        let hero = s.hero;
        s.with(|f| acquire_all_items(f, hero, bag));
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        // A bag made not interactive that holds items is still offered: the test is its state's primary action
        // (0x0074C720), not the interactive flag.
        s.give(bag, "sword", 1);
        s.world.get_mut(bag).unwrap().state.insert("interactive", 0);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
        // A state with no primary action offers nothing, whatever the bag holds.
        s.world
            .get_mut(bag)
            .unwrap()
            .state
            .insert(crate::world::objects::PLACEABLE_STATE, 1);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        // No state tables, no action.
        s.world
            .get_mut(bag)
            .unwrap()
            .state
            .insert(crate::world::objects::PLACEABLE_STATE, 0);
        assert_eq!(lootable_body_bag(&s.world, None, corpse), None);
        // Not a creature: none.
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), bag), None);
    }

    /// A creature (dead as `dead` says) whose body bag is the scene's chest, linked both ways, the bag's state 0
    /// (the test controller's use) and the bag empty.
    fn corpse_with_bag(s: &mut Scene, dead: bool) -> (u32, u32) {
        let bag = s.chest;
        let module = s.world.module();
        let corpse = s.world.add(ObjectType::Creature, "dead", "dead", module, Vec3::ZERO);
        s.world.get_mut(bag).unwrap().state.insert("body_bag_of", corpse as i32);
        s.world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
        s.world.set_dead_for_test(corpse, dead);
        (corpse, bag)
    }

    /// `HasLootableBodyBag` (0x006AB100): a living creature (vtable +0x1D0 answering 0, 0x006AB10F) has none, though it has
    /// money and its bag holds an item.
    #[test]
    fn has_lootable_body_bag_0x006ab100_none_for_the_living() {
        let mut s = scene();
        let (corpse, bag) = corpse_with_bag(&mut s, false);
        s.world.set_money(corpse, 5);
        s.give(bag, "sword", 1);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        s.world.set_dead_for_test(corpse, true);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
    }

    /// `HasLootableBodyBag` (0x006AB100): a corpse whose +0x790 names no placeable (none recorded, the bag gone, or an
    /// object of another kind) has none (`GetPlaceableById` null, 0x006AB12C), loot or not.
    #[test]
    fn has_lootable_body_bag_0x006ab100_none_without_a_placeable_bag() {
        let mut s = scene();
        let (corpse, bag) = corpse_with_bag(&mut s, true);
        s.world.set_money(corpse, 5);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
        // A creature recorded as the bag.
        let hero = s.hero;
        s.world.get_mut(corpse).unwrap().state.insert("body_bag", hero as i32);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        // None recorded.
        s.world.get_mut(corpse).unwrap().state.remove("body_bag");
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        // The bag recorded but gone.
        s.world.get_mut(corpse).unwrap().state.insert("body_bag", bag as i32);
        s.world.destroy(bag);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
    }

    /// `HasLootableBodyBag` (0x006AB100): a bag whose vtable +0x100(0) (`CCPlaceable::GetAction` 0x0074C720) answers 0 offers
    /// nothing (0x006AB13F), with loot on the corpse and an item in the bag.
    #[test]
    fn has_lootable_body_bag_0x006ab100_none_where_the_bags_state_offers_no_action() {
        let mut s = scene();
        let (corpse, bag) = corpse_with_bag(&mut s, true);
        s.world.set_money(corpse, 5);
        s.give(bag, "sword", 1);
        // The test controller's state 1 has no Action0.
        s.world
            .get_mut(bag)
            .unwrap()
            .state
            .insert(crate::world::objects::PLACEABLE_STATE, 1);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        s.world
            .get_mut(bag)
            .unwrap()
            .state
            .insert(crate::world::objects::PLACEABLE_STATE, 0);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
    }

    /// `HasLootableBodyBag` (0x006AB100): the corpse's own loot (`HasLootableItems` 0x006A90D0, money or a droppable item)
    /// makes the bag lootable with the bag empty (0x006AB14F).
    #[test]
    fn has_lootable_body_bag_0x006ab100_the_corpses_loot_with_an_empty_bag() {
        let mut s = scene();
        let (corpse, bag) = corpse_with_bag(&mut s, true);
        assert!(s.world.get(bag).unwrap().inventory.is_empty());
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        s.world.set_money(corpse, 1);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
        s.world.set_money(corpse, 0);
        let sword = s.give(corpse, "sword", 1);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
        // Not droppable: no loot of its own.
        s.world.get_mut(sword).unwrap().item.as_mut().unwrap().droppable = false;
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
    }

    /// `HasLootableBodyBag` (0x006AB100): with no loot on the corpse, the bag's own inventory (+0x678, `GetItemCount`
    /// 0x006AB165) decides: an item in it is lootable, an empty one is not.
    #[test]
    fn has_lootable_body_bag_0x006ab100_the_bags_own_items_without_loot() {
        let mut s = scene();
        let (corpse, bag) = corpse_with_bag(&mut s, true);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), None);
        let sword = s.give(bag, "sword", 1);
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
        // An undroppable item counts too: the bag's count asks no predicate.
        s.world.get_mut(sword).unwrap().item.as_mut().unwrap().droppable = false;
        assert_eq!(lootable_body_bag(&s.world, Some(&Tables), corpse), Some(bag));
    }

    /// `CCCreature::HandleMessage_AcquireItemMessage` (0x006A70E0): an id that is no item (`GetItemById` null, 0x006A7137)
    /// plays no sound, moves nothing and flashes nothing.
    #[test]
    fn acquire_item_0x006a70e0_does_nothing_for_an_id_that_is_no_item() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let sword = s.give(chest, "sword", 1);
        let (loot, log) = s.with(|f| acquire_item(f, hero, 99_999));
        assert_eq!(loot, Loot::default());
        assert!(log.is_empty(), "{log:?}");
        assert!(s.world.get(hero).unwrap().inventory.is_empty());
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword]);
    }

    /// `CCCreature::HandleMessage_AcquireItemMessage` (0x006A70E0): the "Click" (row 0x12, 0x006A7164) plays for an item
    /// that exists before the move is tried, so a take that fails plays it too.
    #[test]
    fn acquire_item_0x006a70e0_plays_the_click_whether_or_not_the_move_succeeds() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let sword = s.give(chest, "sword", 1);
        let (loot, _) = s.with(|f| acquire_item(f, hero, sword));
        assert_eq!(loot.sound_row, Some(ACQUIRE_ITEM_CLICK));
        for _ in 0..BACKPACK_MAX - 1 {
            s.give(hero, "sword", 1);
        }
        let another = s.give(chest, "sword", 1);
        let (loot, _) = s.with(|f| acquire_item(f, hero, another));
        assert!(loot.failed);
        assert_eq!(
            loot.sound_row,
            Some(ACQUIRE_ITEM_CLICK),
            "0x006A7164 is before the move"
        );
    }

    /// `CCCreature::HandleMessage_AcquireItemMessage` (0x006A70E0): the item leaves whatever holds it for the receiver's
    /// backpack (`ForScript_MoveItem` 0x007633F0 on the receiver's possessor, its Inventory).
    #[test]
    fn acquire_item_0x006a70e0_moves_the_item_into_the_receivers_backpack() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let sword = s.give(chest, "sword", 1);
        let (loot, _) = s.with(|f| acquire_item(f, hero, sword));
        assert_eq!(loot.moved, [sword]);
        assert!(!loot.failed);
        assert_eq!(s.world.get(hero).unwrap().inventory, [sword]);
        assert!(s.world.get(chest).unwrap().inventory.is_empty());
        assert_eq!(s.world.get(sword).unwrap().item.as_ref().unwrap().owner, hero);
    }

    /// `ForScript_MoveItem` 0x007633F0 hands `MoveItemToSlot` (0x00763462) the item itself, with no count: the whole
    /// stack leaves the chest for the receiver, none of it left behind.
    #[test]
    fn for_script_move_item_0x007633f0_moves_the_whole_stack() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let arrows = s.give(chest, "arrows", 5);
        let before = s.stack(arrows);
        let (loot, _) = s.with(|f| acquire_item(f, hero, arrows));
        assert_eq!(loot.moved, [arrows]);
        assert!(!loot.failed);
        assert_eq!(s.world.get(hero).unwrap().inventory, [arrows]);
        assert!(s.world.get(chest).unwrap().inventory.is_empty());
        assert_eq!(s.stack(arrows), before);
    }

    /// `CCCreature::HandleMessage_AcquireItemMessage` (0x006A70E0): the move runs under the flags 0x424 (0x006A7184): the
    /// holder's INVENTORY_REMOVED runs at once with the item already gone from it, and the flags are put back after
    /// (0x006A729B).
    #[test]
    fn acquire_item_0x006a70e0_delivers_the_events_at_once_and_restores_the_flags() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let sword = s.give(chest, "sword", 1);
        let before = s.world.inventory_flags;
        let (_, log) = s.with(|f| acquire_item(f, hero, sword));
        // REMOVED (7) run on the chest, which counts no "sword" left.
        let digits = |l: &String| l.chars().filter(char::is_ascii_digit).collect::<String>();
        let seen: Vec<String> = log.iter().map(digits).collect();
        assert_eq!(seen, ["7", "0"], "{log:?}");
        assert_eq!(s.world.inventory_flags, before, "0x006A729B: the flags are restored");
    }

    /// `CCCreature::HandleMessage_AcquireItemMessage` (0x006A70E0): the 0x4 of the flags 0x424 keeps the party's "Items
    /// received" alert back (`CCParty` OnItemAdded 0x006313A0), which an add without it raises.
    #[test]
    fn acquire_item_0x006a70e0_raises_no_items_received_alert() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        s.give(hero, "arrows", 1);
        assert!(s.world.interface.items_alert, "an add without 0x4 raises it");
        s.world.interface.items_alert = false;
        let sword = s.give(chest, "sword", 1);
        let (loot, _) = s.with(|f| acquire_item(f, hero, sword));
        assert_eq!(loot.moved, [sword]);
        assert!(!s.world.interface.items_alert, "0x006A7184: 0x4 holds the alert back");
    }

    /// `CCCreature::HandleMessage_AcquireItemMessage` (0x006A70E0): a move refused by a full backpack leaves the item with
    /// its holder and is reported failed, for the host's `Inventory.FlashFullOverlay` (0x006A71C7); one that is done is not.
    #[test]
    fn acquire_item_0x006a70e0_reports_a_full_backpack_as_failed() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let fits = s.give(chest, "sword", 1);
        let (loot, _) = s.with(|f| acquire_item(f, hero, fits));
        assert!(!loot.failed, "0x006A71C7: a done move flashes nothing");
        for _ in 0..BACKPACK_MAX - 1 {
            s.give(hero, "sword", 1);
        }
        let sword = s.give(chest, "sword", 1);
        let (loot, _) = s.with(|f| acquire_item(f, hero, sword));
        assert!(loot.failed);
        assert!(loot.moved.is_empty());
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword]);
        assert_eq!(s.world.get(sword).unwrap().item.as_ref().unwrap().owner, chest);
    }

    /// `CCPlaceable::HandleMessage_AcquireItemMessage` (0x0074FCC0): a pack item dropped on the panel leaves the creature
    /// for the placeable's own inventory (`ForScript_MoveItem` 0x007633F0 on the placeable's possessor, +0x440).
    #[test]
    fn container_acquire_item_0x0074fcc0_moves_a_pack_item_into_the_placeable() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let sword = s.give(hero, "sword", 1);
        let (loot, _) = s.with(|f| container_acquire_item(f, chest, sword));
        assert_eq!(loot.moved, [sword]);
        assert!(!loot.failed);
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword]);
        assert!(s.world.get(hero).unwrap().inventory.is_empty());
        assert_eq!(s.world.get(sword).unwrap().item.as_ref().unwrap().owner, chest);
    }

    /// 0x0074FD1B: the move runs with 0x400 or'd in, so the placeable's INVENTORY_ADDED runs at once with the sword already
    /// in it; the flags are put back as they were, bits set before included (0x0074FD7E).
    #[test]
    fn container_acquire_item_0x0074fcc0_delivers_the_events_at_once_and_restores_the_flags() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let sword = s.give(hero, "sword", 1);
        s.world.inventory_flags = NO_ALERT;
        let (_, log) = s.with(|f| container_acquire_item(f, chest, sword));
        // ADDED (6) on the chest, which counts its one sword; no REMOVED from the hero, a creature outside the party.
        let digits = |l: &String| l.chars().filter(char::is_ascii_digit).collect::<String>();
        let seen: Vec<String> = log.iter().map(digits).collect();
        assert_eq!(seen, ["6", "1"], "{log:?}");
        assert_eq!(s.world.inventory_flags, NO_ALERT, "0x0074FD7E: the flags are restored");
    }

    /// 0x0074FD0B: an id naming no item skips the move: nothing moves, no event runs, the flags are untouched.
    #[test]
    fn container_acquire_item_0x0074fcc0_does_nothing_for_no_item() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let sword = s.give(hero, "sword", 1);
        let before = s.world.inventory_flags;
        let (loot, log) = s.with(|f| container_acquire_item(f, chest, 99_999));
        assert_eq!(loot, Loot::default());
        assert!(log.is_empty(), "{log:?}");
        assert!(s.world.get(chest).unwrap().inventory.is_empty());
        assert_eq!(s.world.get(hero).unwrap().inventory, [sword]);
        assert_eq!(s.world.inventory_flags, before);
    }

    /// A placeable whose backpack is full refuses the add: the item stays with its holder, nothing lost (the rollback at
    /// 0x0074FD68 has an empty list to send back).
    #[test]
    fn container_acquire_item_0x0074fcc0_leaves_a_refused_item_with_its_holder() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        for _ in 0..BACKPACK_MAX {
            s.give(chest, "sword", 1);
        }
        let sword = s.give(hero, "sword", 1);
        let (loot, _) = s.with(|f| container_acquire_item(f, chest, sword));
        assert!(loot.failed);
        assert!(loot.moved.is_empty());
        assert_eq!(s.world.get(hero).unwrap().inventory, [sword]);
        assert_eq!(s.world.get(chest).unwrap().inventory.len(), BACKPACK_MAX);
        assert_eq!(s.world.get(sword).unwrap().item.as_ref().unwrap().owner, hero);
    }

    /// 0x0074FCC0 plays no "Click" (no PlayGUISound): the container's take gives no sound row, the creature's does.
    #[test]
    fn container_acquire_item_0x0074fcc0_plays_no_click() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let sword = s.give(hero, "sword", 1);
        let (loot, _) = s.with(|f| container_acquire_item(f, chest, sword));
        assert_eq!(loot.sound_row, None);
    }

    /// 0x006A205B: a container or receiver that holds no items is a failed move, so the overlay flashes.
    #[test]
    fn acquire_all_items_0x006a1fd0_flashes_for_a_missing_possessor() {
        let (mut w, area) = world();
        let c = creature(&mut w, area, 0, Vec3::ZERO);
        let waypoint = w.add(ObjectType::Waypoint, "d", "d", area, Vec3::ZERO);
        let loot = acquire_all_items(&mut Functions::new(&mut w), c, waypoint);
        assert!(loot.failed);
        assert!(loot.moved.is_empty());
    }

    /// `MoveItemList` 0x00762D60 starts its success byte at 1, so an empty container's take is no failure: the JNZ at
    /// 0x006A205B is taken and nothing flashes.
    #[test]
    fn acquire_all_items_0x006a1fd0_does_not_flash_for_an_empty_container() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(loot, Loot::default());
    }

    /// A hero whose backpack is full, with a stack of arrows that more arrows can merge onto.
    fn full_hero_with_arrows(s: &mut Scene) {
        let hero = s.hero;
        s.give(hero, "arrows", 10);
        for _ in 0..BACKPACK_MAX - 1 {
            s.give(hero, "sword", 1);
        }
        assert_eq!(
            s.world.get(hero).unwrap().inventory.len(),
            BACKPACK_MAX,
            "fixture: the pack is full"
        );
    }

    /// `MoveItemList` 0x00762D60: a refused move does not end the list (no branch out of the loop, 0x00762E29 only clears
    /// the byte), so the arrows after the refused sword still go; the list is failed, and only what moved is listed
    /// (the append at 0x00762E41), the sword staying in the chest.
    #[test]
    fn move_item_list_0x00762d60_tries_every_item_after_a_refused_one() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        full_hero_with_arrows(&mut s);
        let sword = s.give(chest, "sword", 1);
        let arrows = s.give(chest, "arrows", 5);
        assert_eq!(
            s.world.get(chest).unwrap().inventory,
            [sword, arrows],
            "fixture: the sword is first"
        );
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(loot.moved, [arrows]);
        assert!(loot.failed);
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword]);
    }

    /// `MoveItemList` 0x00762D60: a refused move after a done one still fails the list: the byte, 1 at 0x00762DD7, is
    /// cleared by any refusal (0x00762E29) and never set again, whatever was moved before it.
    #[test]
    fn move_item_list_0x00762d60_fails_for_a_refusal_after_a_done_move() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        full_hero_with_arrows(&mut s);
        let arrows = s.give(chest, "arrows", 5);
        let sword = s.give(chest, "sword", 1);
        assert_eq!(
            s.world.get(chest).unwrap().inventory,
            [arrows, sword],
            "fixture: the arrows are first"
        );
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(loot.moved, [arrows]);
        assert!(loot.failed);
        assert_eq!(s.world.get(chest).unwrap().inventory, [sword]);
    }

    /// `ForScript_MoveAllItems` 0x00763570 moves the container's item location as its iterator walks it: a creature's is
    /// its Inventory (`CCCreature::GetItemLocation` 0x006BA800), whose iterator (0x00740530) never lists the Money, so a
    /// take of all from a creature leaves its copper with it. The copper was not in the list, so nothing was refused and
    /// the move is no failure (`MoveItemList` 0x00762D60's byte stays 1).
    #[test]
    fn for_script_move_all_items_0x00763570_leaves_a_creatures_copper_when_all_is_taken() {
        let mut s = scene();
        let hero = s.hero;
        let corpse = s
            .world
            .add(ObjectType::Creature, "corpse", "corpse", s.world.module(), Vec3::ZERO);
        let sword = s.give(corpse, "sword", 1);
        let copper = s.give(corpse, "gen_im_copper", 30);
        assert_eq!(
            s.world.get(corpse).unwrap().inventory,
            [sword, copper],
            "fixture: the creature holds both"
        );
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, corpse));
        assert_eq!(loot.moved, [sword]);
        assert!(!loot.failed);
        assert_eq!(s.world.get(corpse).unwrap().inventory, [copper]);
        assert_eq!(s.world.get(hero).unwrap().inventory, [sword]);
    }

    /// The take runs under the global flags or'd with 0x424 (0x006A2018): its 0x4 keeps back the party's "Items received"
    /// alert that a plain add into a pool member raises. The flags as they were are put back after (0x006A2118).
    #[test]
    fn acquire_all_items_0x006a1fd0_raises_no_alert_and_restores_the_flags() {
        let mut s = scene();
        let (hero, chest) = (s.hero, s.chest);
        s.world.get_mut(hero).unwrap().state.insert("follower_state", 1);
        // Without the flags, an item added to the member raises the alert.
        s.give(hero, "vial", 1);
        assert!(crate::gui::interface_queues::take_items_alert(&mut s.world));
        let sword = s.give(chest, "sword", 1);
        s.world.inventory_flags = super::super::NO_MERGE;
        let (loot, _) = s.with(|f| acquire_all_items(f, hero, chest));
        assert_eq!(loot.moved, [sword]);
        assert!(s.world.backpack(s.world.pack_of(hero)).contains(&sword));
        assert!(!crate::gui::interface_queues::take_items_alert(&mut s.world));
        assert_eq!(s.world.inventory_flags, super::super::NO_MERGE);
    }
}
