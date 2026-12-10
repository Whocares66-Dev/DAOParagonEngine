//! The party's requirements: its inventory. What the party does when an item arrives in or leaves its inventory (the
//! controlled creature told, the alert, the newly-acquired mark, the pack found full, the pool's item abilities:
//! `CCParty`'s `OnItemAdded` 0x006313A0 and `OnItemRemoved` 0x00631470), what a creature's pack and purse become when
//! it joins or leaves the pool (`CCCreature::ChangePartyMembership` 0x006A8C10, 0x006A29A0), and a follower's stored
//! equipment put back (`RestoreFollowerInventory` 0x00639290). The set-up is the items' bench ([`Bench`]), whose world
//! holds the party.

use crate::game::items::can_use::NO_ITEM_ABILITY;
use crate::game::items::contract_tests::equip::ACTIVE;
use crate::game::items::contract_tests::inventory::{ABILITY, controlled, held, loose_stack, moved, queued, raised};
use crate::game::items::contract_tests::{ADDED, Bench, MAIN, REMOVED, r, s};
use crate::game::items::{DELIVER_NOW, NO_ALERT, NO_EVENTS, NO_NEW_MARK};
use crate::gui::GameMode;
use crate::math::Vec3;
use crate::scripting::commands::names::{
    CREATE_ITEM_ON_OBJECT, GET_CREATURE_MONEY, HAS_ABILITY, INT_TO_STRING, PRINT_STRING, RESTORE_FOLLOWER_INVENTORY,
    SET_CREATURE_MONEY, SET_FOLLOWER_STATE, STORE_FOLLOWER_INVENTORY,
};
use crate::scripting::machine::Op;
use crate::scripting::value::Value::{Int as I, Object as O};
use crate::world::state::object::ObjectType;

/// `EVENT_TYPE_ABILITY_ACQUIRED` (script.ldf).
const ABILITY_ACQUIRED: i32 = 73;

/// Whether the event or alert is raised, and whether the mark is set.
const RAISED: bool = true;
const NOT_RAISED: bool = false;
const MARKED: bool = true;
const NOT_MARKED: bool = false;

/// One row of an arrival under global flags: the flags and whether the effect under test happens.
struct Under {
    case: &'static str,
    bits: u32,
    result: bool,
}

impl Under {
    const fn new(case: &'static str, bits: u32, result: bool) -> Self {
        Self { case, bits, result }
    }
}

/// A move of an item with an ability, as the party sees it.
#[derive(Debug, Clone, Copy)]
enum Direction {
    Arrival,
    Departure,
}

/// What an alert row makes an item on, whether the notification is suppressed, and the game's state.
#[derive(Clone, Copy)]
enum Maker {
    Member,
    Stranger,
}

const NOTIFY: i32 = 0;
const SUPPRESS: i32 = 1;
const PLAYING: bool = false;
const LOADING: bool = true;
const ALERTS: bool = true;
const NO_ALERTS: bool = false;

/// One row of the "Items received" alert: who the item is made on, bSuppressNotification, whether the game is loading,
/// and whether the alert is raised.
struct Made {
    case: &'static str,
    on: Maker,
    suppress: i32,
    loading: bool,
    alert: bool,
}

impl Made {
    const fn new(case: &'static str, on: Maker, suppress: i32, loading: bool, alert: bool) -> Self {
        Self {
            case,
            on,
            suppress,
            loading,
            alert,
        }
    }
}

const MADE: [Made; 4] = [
    Made::new("a party member", Maker::Member, NOTIFY, PLAYING, ALERTS),
    Made::new("suppressed", Maker::Member, SUPPRESS, PLAYING, NO_ALERTS),
    Made::new("outside the party", Maker::Stranger, NOTIFY, PLAYING, NO_ALERTS),
    Made::new("while loading", Maker::Member, NOTIFY, LOADING, NO_ALERTS),
];

/// An item that no one holds, of `ability`.
fn with_ability(g: &mut Bench, ability: i32) -> u32 {
    g.data
        .ints
        .insert((crate::tables::abi_base::ID, "abilitytype".into(), ability), 4);
    let item = g.loose("sword");
    g.data(item).ability = ability;
    item
}

/// "has_ability"'s ops: prints whether its object has `ABILITY`.
fn has_ability_ops() -> Vec<Op> {
    vec![
        Op::Const(I(0)),
        Op::Const(I(ABILITY)),
        Op::SelfObject,
        Op::Action {
            command: HAS_ABILITY,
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
    ]
}

/// When an item arrives in or leaves the party's inventory, the party shall tell INVENTORY_ADDED or INVENTORY_REMOVED
/// to the controlled creature alone, the party being no object a script runs on. [`CCParty::OnItemAdded` 0x006313A0 at
/// 0x00631415, `OnItemRemoved` 0x00631470 at 0x006314A2, the lookup failing at 0x00763145]
#[test]
fn the_partys_inventory_events_go_to_the_controlled_creature() {
    let mut g = Bench::new();
    let (party, hero) = (g.w.party(), controlled(&g));
    let sword = g.loose("sword");
    g.with(|f| crate::game::items::inventory::add_item(&mut f.game, sword, party));
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, sword));
    assert_eq!(raised(&g, ADDED), [(hero, hero, sword, 0)]);
    assert_eq!(raised(&g, REMOVED), [(hero, hero, sword, 0)]);
}

/// When an item arrives in the party's inventory, the party shall immediately queue INVENTORY_ADDED to the controlled
/// creature unless the flag 0x2 is held. [`CCParty::OnItemAdded` 0x006313A0 at 0x006313E8]
#[test]
fn an_arrival_in_the_party_is_told_unless_the_flag_0x2() {
    for Under {
        case,
        bits,
        result: told,
    } in [
        Under::new("no flag", 0, RAISED),
        Under::new("the flag 0x2", NO_EVENTS, NOT_RAISED),
        Under::new("the flag 0x4", NO_ALERT, RAISED),
    ] {
        let mut g = Bench::new();
        let (party, hero) = (g.w.party(), controlled(&g));
        let sword = g.loose("sword");
        assert!(moved(&mut g, sword, party, bits));
        let want = if told { vec![(hero, sword, 0)] } else { vec![] };
        assert_eq!(queued(&g, ADDED), want, "{case}");
    }
}

/// When an item arrives in the party's inventory, the party shall immediately raise the "Items received" alert unless
/// the flag 0x2 or 0x4 is held. [`CCParty::OnItemAdded` 0x006313A0 at 0x00631421, 0x00631429]
#[test]
fn an_arrival_in_the_party_raises_the_alert_unless_the_flag_0x2_or_0x4() {
    for Under {
        case,
        bits,
        result: alert,
    } in [
        Under::new("no flag", 0, RAISED),
        Under::new("the flag 0x2", NO_EVENTS, NOT_RAISED),
        Under::new("the flag 0x4", NO_ALERT, NOT_RAISED),
    ] {
        let mut g = Bench::new();
        let party = g.w.party();
        let sword = g.loose("sword");
        g.w.forget_told::<crate::gui::ItemsReceived>();
        assert!(moved(&mut g, sword, party, bits));
        assert_eq!(crate::gui::interface_queues::items_alert_told(&g.w), alert, "{case}");
    }
}

/// When an item arrives in the party's inventory, the party shall immediately mark it newly acquired unless the flag
/// 0x40 is held, the flag 0x2 not stopping the mark. [`CCParty::OnItemAdded` 0x006313A0 at 0x00631435, 0x00631448]
///
#[test]
fn an_arrival_in_the_party_marks_the_item_newly_acquired_unless_the_flag_0x40() {
    for Under {
        case,
        bits,
        result: marked,
    } in [
        Under::new("no flag", 0, MARKED),
        Under::new("the flag 0x40", NO_NEW_MARK, NOT_MARKED),
        Under::new("the flag 0x2", NO_EVENTS, MARKED),
    ] {
        let mut g = Bench::new();
        let party = g.w.party();
        let sword = g.loose("sword");
        assert!(moved(&mut g, sword, party, bits));
        assert_eq!(g.data(sword).newly_acquired, marked, "{case}");
    }
}

/// When an add leaves the party's backpack at or above its limit, the party shall immediately mark the pack full,
/// whatever the flags. [`CCParty::OnItemAdded` 0x006313A0 at 0x006313D8]
#[test]
fn an_add_that_fills_the_partys_pack_marks_it_full() {
    let mut g = Bench::new();
    let party = g.w.party();
    g.w.set_max_slots(party, 2);
    let silent = NO_EVENTS | NO_ALERT | NO_NEW_MARK;
    let (a, b) = (g.loose("sword"), g.loose("shield"));
    assert!(moved(&mut g, a, party, silent));
    assert!(!g.w.party_state().inventory_full);
    assert!(moved(&mut g, b, party, silent));
    assert!(g.w.party_state().inventory_full);
}

/// When an item with an ability arrives in the party's inventory, the party shall give its pool's members that ability
/// whatever the flags, and one with no ability (200000) gives none. [`CCParty::OnItemAdded` 0x006313A0 at 0x00631460,
/// 0x0063145A]
#[test]
fn an_item_arriving_in_the_party_gives_the_pool_its_ability() {
    let mut g = Bench::new();
    let (party, hero) = (g.w.party(), g.w.hero());
    let none = with_ability(&mut g, NO_ITEM_ABILITY);
    assert!(moved(&mut g, none, party, 0));
    assert!(!g.w.abilities(hero).unwrap().holds(NO_ITEM_ABILITY));
    assert!(
        !g.w.pending_events()
            .iter()
            .any(|(_, q)| q.event.kind == ABILITY_ACQUIRED)
    );
    let potion = with_ability(&mut g, ABILITY);
    assert!(moved(&mut g, potion, party, NO_EVENTS | NO_ALERT | NO_NEW_MARK));
    assert!(g.w.abilities(hero).unwrap().holds(ABILITY));
}

/// When an item with an ability leaves the party's inventory, the party shall take that ability from its pool's
/// members; an item with none takes nothing. [`CCParty::OnItemRemoved` 0x00631470 at 0x006314C4, 0x006314BE]
#[test]
fn an_item_leaving_the_party_takes_its_ability_from_the_pool() {
    let mut g = Bench::new();
    let (party, hero) = (g.w.party(), g.w.hero());
    let none = with_ability(&mut g, NO_ITEM_ABILITY);
    let potion = with_ability(&mut g, ABILITY);
    assert!(moved(&mut g, none, party, 0) && moved(&mut g, potion, party, 0));
    assert!(g.w.abilities(hero).unwrap().holds(ABILITY));
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, none));
    assert!(
        g.w.abilities(hero).unwrap().holds(ABILITY),
        "an item with none takes nothing"
    );
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, potion));
    assert!(!g.w.abilities(hero).unwrap().holds(ABILITY));
}

/// When an item with an ability arrives in the party's inventory, the party shall queue INVENTORY_ADDED to the
/// controlled creature before its ABILITY_ACQUIRED. [`CCParty::OnItemAdded` 0x006313A0: CALL 0x00631460 after CALL
/// 0x00631415]
#[test]
fn inventory_added_is_queued_before_ability_acquired() {
    let mut g = Bench::new();
    let (party, hero) = (g.w.party(), controlled(&g));
    let potion = with_ability(&mut g, ABILITY);
    assert!(moved(&mut g, potion, party, 0));
    let kinds: Vec<i32> =
        g.w.pending_events()
            .into_iter()
            .filter(|(to, q)| *to == hero && [ADDED, ABILITY_ACQUIRED].contains(&q.event.kind))
            .map(|(_, q)| q.event.kind)
            .collect();
    assert_eq!(kinds, [ADDED, ABILITY_ACQUIRED]);
}

/// Under the flag 0x400, the party shall run the controlled creature's script for an item with an ability before the
/// pool gains or loses that ability. [`CCParty::OnItemAdded` 0x006313A0: CALL 0x00631460 after 0x00631415;
/// `OnItemRemoved` 0x00631470: CALL 0x006314C4 after 0x006314A9]
#[test]
fn an_event_delivered_at_once_runs_before_the_ability_changes() {
    for case in [Direction::Arrival, Direction::Departure] {
        // The script sees the ability absent at an arrival and present at a departure.
        let (in_pack, saw) = match case {
            Direction::Arrival => (false, "0"),
            Direction::Departure => (true, "1"),
        };
        let mut g = Bench::new();
        let (party, hero) = (g.w.party(), controlled(&g));
        let potion = with_ability(&mut g, ABILITY);
        if in_pack {
            assert!(moved(&mut g, potion, party, NO_EVENTS | NO_ALERT | NO_NEW_MARK));
        }
        g.w.script_state_mut(hero).unwrap().script = "has_ability".into();
        g.scripts.add("has_ability", has_ability_ops());
        // The ability's abi_base row, an item's ability, which HasAbility asks for (0x00669AB0).
        let rows =
            crate::test_support::TableRows::default().int(crate::tables::abi_base::ID, "AbilityType", ABILITY, 4);
        if in_pack {
            g.with_tables(Some(&rows), |f| {
                crate::game::items::inventory::with_flags(&mut f.game, DELIVER_NOW, |f| {
                    crate::game::items::inventory::take_item(f, potion)
                })
            });
        } else {
            assert!(
                g.with_tables(Some(&rows), |f| crate::game::items::inventory::with_flags(
                    &mut f.game,
                    DELIVER_NOW,
                    |f| crate::game::items::inventory::move_into(f, potion, party)
                ))
            );
        }
        let seen: Vec<String> = g
            .printed()
            .iter()
            .map(|l| l.chars().filter(char::is_ascii_digit).collect())
            .collect();
        assert_eq!(seen, [saw], "{case:?}");
        assert_eq!(g.w.abilities(hero).unwrap().holds(ABILITY), !in_pack, "{case:?}");
    }
}

/// When an item merges whole onto a stack in the party's inventory, the party shall be told of the stack it went onto
/// and mark that stack newly acquired, the arriving item destroyed. [`ItemLocation::Add` 0x00762240 at 0x00762589,
/// 0x00762354]
#[test]
fn an_item_merged_in_the_party_is_told_as_the_stack_it_went_onto() {
    let mut g = Bench::new();
    let (party, hero) = (g.w.party(), controlled(&g));
    let stack = loose_stack(&mut g, "arrows", 3);
    assert!(moved(&mut g, stack, party, NO_EVENTS | NO_NEW_MARK));
    assert!(!g.data(stack).newly_acquired);
    let arriving = loose_stack(&mut g, "arrows", 2);
    assert!(moved(&mut g, arriving, party, 0));
    assert!(g.gone(arriving));
    assert_eq!(g.stack(stack), 5);
    assert_eq!(queued(&g, ADDED), [(hero, stack, 0)]);
    assert!(g.data(stack).newly_acquired);
}

/// When CreateItemOnObject is run on a party member, the party shall immediately raise the "Items received" alert
/// unless the notification is suppressed or the game is loading. [`CCParty::OnItemAdded` 0x006313A0, 0x00629620;
/// `CREATEITEMONOBJECT` 0x00673630]
#[test]
fn items_made_for_the_party_raise_the_alert_unless_suppressed_or_loading() {
    for Made {
        case,
        on,
        suppress,
        loading,
        alert,
    } in MADE
    {
        let mut g = Bench::new();
        let hero = g.w.hero();
        let to = match on {
            Maker::Member => hero,
            Maker::Stranger => g.stranger(),
        };
        if loading {
            g.w.game_mode_controller_mut().set_mode_for_test(GameMode::Loading);
        }
        g.w.forget_told::<crate::gui::ItemsReceived>();
        g.call(
            hero,
            CREATE_ITEM_ON_OBJECT,
            &[r("boots"), O(to), I(1), s(""), I(suppress), I(1)],
        );
        assert_eq!(crate::gui::interface_queues::items_alert_told(&g.w), alert, "{case}");
    }
}

/// When a creature joins the party's pool, the party shall immediately move its backpack into the party's, its money
/// into the purse and leave its own inventory empty. [`CCCreature::ChangePartyMembership` 0x006A8C10, 0x006A29A0]
#[test]
fn a_creature_joining_the_pool_moves_its_pack_and_money_into_the_partys() {
    let mut g = Bench::new();
    let (hero, follower, party) = (g.w.hero(), g.stranger(), g.w.party());
    let mine = g.create("robe", hero, 1);
    let spare = g.create("shield", follower, 1);
    let plot = g.create("sword", follower, 1);
    g.data(plot).plot = true;
    g.call(hero, SET_CREATURE_MONEY, &[I(7500), O(hero), I(0)]);
    g.call(hero, SET_CREATURE_MONEY, &[I(40), O(follower), I(0)]);
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(2)]);
    assert!(held(&g, follower).is_empty());
    assert_eq!(held(&g, party), [mine, spare, plot]);
    assert_eq!(g.w.item(spare).unwrap().owner, party);
    assert_eq!(g.w.money(party), 7540);
    assert_eq!(g.w.holdings(follower).unwrap().purse.money, 0);
    assert_eq!(g.call(hero, GET_CREATURE_MONEY, &[O(follower)]), [I(7540)]);
}

/// When a creature leaves the party's pool, the party shall immediately leave everything with the party and give it an
/// empty inventory. [`CCCreature::ChangePartyMembership` 0x006A29A0: a new empty Inventory]
#[test]
fn a_creature_leaving_the_pool_leaves_everything_with_the_party() {
    let mut g = Bench::new();
    let (hero, follower) = (g.w.hero(), g.stranger());
    let mine = g.create("robe", hero, 1);
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(2)]);
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(0)]);
    assert_eq!(g.w.backpack(hero), [mine]);
    assert!(g.w.backpack(follower).is_empty());
    assert_eq!(g.call(hero, GET_CREATURE_MONEY, &[O(follower)]), [I(0)]);
}

/// When a creature joins the party's pool, the party shall immediately merge its stacks onto the party's, keep the
/// party's limit and delete what fits nowhere, raising no inventory event. [`CCCreature::ChangePartyMembership`
/// 0x006A8C10: the old Inventory deleted at 0x006A8CCF]
#[test]
fn a_pool_join_merges_stacks_keeps_the_limit_and_raises_no_event() {
    let mut g = Bench::new();
    let (hero, follower, party) = (g.w.hero(), g.stranger(), g.w.party());
    let quiver = g.create("arrows", hero, 5);
    let theirs = g.create("arrows", follower, 3);
    let (sword, shield) = (g.create("sword", follower, 1), g.create("shield", follower, 1));
    g.w.set_max_slots(party, 2);
    let events = (queued(&g, ADDED).len(), queued(&g, REMOVED).len());
    g.call(hero, SET_FOLLOWER_STATE, &[O(follower), I(1)]);
    assert_eq!(held(&g, party), [quiver, sword]);
    assert_eq!(g.stack(quiver), 8);
    assert!(g.gone(theirs));
    assert!(held(&g, follower).is_empty() && !held(&g, party).contains(&shield));
    assert_eq!((queued(&g, ADDED).len(), queued(&g, REMOVED).len()), events);
}

/// When a script restores a follower's inventory, the creature shall immediately hold each item it wore in its slot
/// again. [`RestoreFollowerInventory` 0x00639290, `StoreFollowerInventory` 0x00638EB0, `ForgetStoredItem` 0x00636250]
/// The party then forgets the stored item.
#[test]
fn a_followers_stored_equipment_goes_back_to_its_slot_and_is_then_forgotten() {
    let mut b = Bench::new();
    let c = b.stranger();
    let chest = b.w.add(ObjectType::Placeable, "chest", "chest", b.area, Vec3::ZERO);
    let sword = b.loose("sword");
    assert!(b.equip(c, sword, MAIN, ACTIVE));
    b.call(c, STORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert!(b.w.holdings(chest).unwrap().inventory.contains(&sword));
    assert_eq!(b.w.party_state().stored_items.get(&sword).map(|s| s.owner), Some(c));
    b.call(c, RESTORE_FOLLOWER_INVENTORY, &[O(c), O(chest)]);
    assert_eq!(b.slot(c, MAIN), Some(sword));
    assert!(b.w.party_state().stored_items.is_empty());
}
