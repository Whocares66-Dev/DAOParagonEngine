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

/// CCParty::OnItemAdded (0x006313A0) gates the event and alert together under
/// 0x02, the alert alone under 0x04 and the newly acquired mark independently under 0x40.
#[test]
fn inventory_flags_control_the_event_alert_and_new_item_mark() {
    for (bits, event, alert, marked) in [
        (0, true, true, true),
        (0x02, false, false, true),
        (0x04, true, false, true),
        (0x40, true, true, false),
        (0x46, false, false, false),
    ] {
        let mut g = Bench::new();
        let (party, hero) = (g.w.party(), controlled(&g));
        let sword = g.loose("sword");
        g.w.forget_told::<crate::gui::ItemsReceived>();
        assert!(moved(&mut g, sword, party, bits));
        let want = if event { vec![(hero, sword, 0)] } else { vec![] };
        assert_eq!(queued(&g, ADDED), want, "flags {bits:#x}");
        assert_eq!(
            crate::gui::interface_queues::items_alert_told(&g.w),
            alert,
            "flags {bits:#x}"
        );
        assert_eq!(g.data(sword).newly_acquired, marked, "flags {bits:#x}");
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

const POULTICE: &str = "gen_im_qck_health_101";
const HEAL: i32 = 200_010;

fn poultice_bench() -> Bench {
    use crate::gui::explore_targeting::TARGET_SELF;
    use crate::tables::{abi_base, bitm_base};

    let mut g = Bench::new();
    g.data.ints.insert((abi_base::ID, "abilitytype".into(), HEAL), 4);
    g.data
        .ints
        .insert((abi_base::ID, "targettype".into(), HEAL), TARGET_SELF);
    g.data.ints.insert((bitm_base::ID, "stacksize".into(), 113), 99);
    g.data.items.insert(
        POULTICE.into(),
        crate::game::items::ItemTemplate {
            tag: POULTICE.into(),
            base_item: 113,
            ability: HEAL,
            stack: 1,
            ..Default::default()
        },
    );
    g
}

fn assert_can_use_poultice(g: &mut Bench, caster: u32, source: u32) {
    use crate::gui::explore_targeting::{Order, PerformAbility, handle_message_perform_ability_message};

    let result = g.with(|f| handle_message_perform_ability_message(&mut f.game, HEAL, caster, source, false, None));
    match result {
        PerformAbility::Allowed {
            order: Order::Use(target),
            ..
        } => assert_eq!(target, caster),
        PerformAbility::Refused(reason) => panic!("the poultice was refused: {reason:?}"),
        _ => panic!("the poultice should target its user"),
    }
}

#[test]
fn a_returning_companion_can_use_the_next_stack_of_poultices_from_the_quickbar() {
    use crate::game::party::membership::{ACTIVE, AVAILABLE};
    use crate::gui::quickbar::{handle_message_set_quickslot_message, quickslot_usable};
    use crate::scripting::commands::names::REMOVE_ITEM;

    let mut g = poultice_bench();
    let (hero, companion) = (g.w.hero(), g.stranger());
    crate::test_support::set_health(&mut g.w, companion, 10.0);
    g.call(hero, SET_FOLLOWER_STATE, &[O(companion), I(ACTIVE)]);
    let spare = g.create(POULTICE, hero, 100);
    let first = g.w.backpack(hero)[0];
    g.with(|f| handle_message_set_quickslot_message(&mut f.game, companion, 0, HEAL, POULTICE, POULTICE));
    assert_eq!(g.with(|f| quickslot_usable(&mut f.game, companion, 0)), Ok(()));

    // Only the last use of the first stack happens while the companion is in camp.
    g.call(hero, REMOVE_ITEM, &[O(first), I(98)]);
    g.call(hero, SET_FOLLOWER_STATE, &[O(companion), I(AVAILABLE)]);
    g.call(hero, REMOVE_ITEM, &[O(first), I(1)]);
    crate::scripting::events::dispatch(&mut g.w, &mut g.scripts, &g.data);
    assert!(g.w.item(first).is_none());
    g.call(hero, SET_FOLLOWER_STATE, &[O(companion), I(ACTIVE)]);

    let bar = &g.w.interface().quickbars[&companion];
    let source = bar.slots[&(bar.current, 0)].item(&g.w, companion);
    assert_eq!(source, spare);
    assert_can_use_poultice(&mut g, companion, source);
}

#[test]
fn the_hero_can_use_a_new_poultice_after_the_mage_used_the_last_one_in_redcliffes_fade() {
    use crate::game::party::membership::{ACTIVE, UNAVAILABLE};
    use crate::scripting::commands::names::{REMOVE_ITEM, SET_PARTY_LEADER};

    let mut g = poultice_bench();
    let (hero, mage) = (g.w.hero(), g.stranger());
    crate::test_support::set_health(&mut g.w, mage, 10.0);
    crate::test_support::set_health(&mut g.w, hero, 10.0);
    let first = g.create(POULTICE, hero, 1);

    // arl300pt_fade flag 15, Morrigan or Wynne. The party keeps its inventory.
    g.call(hero, SET_FOLLOWER_STATE, &[O(mage), I(ACTIVE)]);
    g.call(hero, SET_PARTY_LEADER, &[O(mage)]);
    g.call(hero, SET_FOLLOWER_STATE, &[O(hero), I(UNAVAILABLE)]);
    assert_eq!(controlled(&g), mage);
    assert_can_use_poultice(&mut g, mage, first);
    // ability_core removes one item on use.
    g.call(mage, REMOVE_ITEM, &[O(first), I(1)]);
    crate::scripting::events::dispatch(&mut g.w, &mut g.scripts, &g.data);
    assert!(g.w.item(first).is_none());

    // arl300pt_fade flag 14 returns control to the hero.
    g.call(mage, SET_FOLLOWER_STATE, &[O(hero), I(ACTIVE)]);
    g.call(mage, SET_PARTY_LEADER, &[O(hero)]);
    g.call(mage, SET_FOLLOWER_STATE, &[O(mage), I(UNAVAILABLE)]);
    assert_eq!(controlled(&g), hero);
    let fresh = g.create(POULTICE, hero, 1);
    assert_can_use_poultice(&mut g, hero, fresh);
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

/// JoinPartyInventory (0x006A8C10) transfers the recruit's belongings without inventory events.
/// Preserve excess items when the old inventory is deleted. Ordinary pickups still need room.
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
    assert_eq!(held(&g, party), [quiver, sword, shield]);
    assert_eq!(g.stack(quiver), 8);
    assert!(g.gone(theirs));
    assert!(held(&g, follower).is_empty());
    assert_eq!((queued(&g, ADDED).len(), queued(&g, REMOVED).len()), events);
    let chest = g.chest();
    let more = g.create("sword", chest, 1);
    assert!(crate::game::items::loot::acquire_item(&mut crate::game::Game::bare(&mut g.w), hero, more).failed);
    assert_eq!(held(&g, chest), [more]);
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
