//! Who is told when an item arrives in or leaves a holder: a placeable, the party and its controlled creature; what the
//! party's pool gains from an item; the newly-acquired mark.

use super::*;
use crate::game::effects::{DURATION_INNATE, EffectData, shimmer::TYPE_INTERACTIVE_MARKER};
use crate::game::items::can_use::NO_ITEM_ABILITY;
use crate::game::items::clear_newly_acquired;

/// `EVENT_TYPE_ABILITY_ACQUIRED` (script.ldf).
const ABILITY_ACQUIRED: i32 = 73;
/// What a weapon's alike entries share: the first stacking group of a list.
const FIRST_GROUP: f32 = 1.0;
/// A group no other entry of the fixtures has.
const OTHER_GROUP: f32 = 5.0;

/// When an item arrives in or leaves a placeable, the placeable shall be told INVENTORY_ADDED or INVENTORY_REMOVED,
/// queued, from itself with the item as object 0 and int 0 = 0. [`RaiseInventoryAddedEvent` 0x00763100 at
/// 0x007631A8..0x007631D3, `RaiseInventoryRemovedEvent` 0x00763240 called from 0x007633D8]
#[test]
fn a_placeable_is_told_of_an_item_arriving_and_leaving() {
    let mut g = Bench::new();
    let chest = g.chest();
    let sword = g.loose("sword");
    g.with(|f| crate::game::items::inventory::add_item(&mut f.game, sword, chest));
    assert_eq!(raised(&g, ADDED), [(chest, chest, sword, 0)]);
    assert_eq!(
        g.with(|f| crate::game::items::inventory::take_item(&mut f.game, sword)),
        chest
    );
    assert_eq!(raised(&g, REMOVED), [(chest, chest, sword, 0)]);
    assert_eq!(g.w.get(sword).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
}

/// One row of a reason an owner is not told: how the world is set before the arrival or the departure.
struct Silent {
    case: &'static str,
    set: fn(&mut Bench, u32, u32),
}

impl Silent {
    const fn new(case: &'static str, set: fn(&mut Bench, u32, u32)) -> Self {
        Self { case, set }
    }
}

const SILENT: [Silent; 3] = [
    Silent::new("the flag 0x2", |g, _, _| g.w.inventory_flags |= NO_EVENTS),
    Silent::new("made ammunition", |g, _, item| g.data(item).made = true),
    Silent::new("the event switched off", |g, chest, _| {
        g.w.set_event_enabled(chest, ADDED, false);
        g.w.set_event_enabled(chest, REMOVED, false);
    }),
];

/// If the flag 0x2 is held, the item is made ammunition or the owner has switched the event off, then the inventory
/// shall tell the owner nothing of an item arriving or leaving. [`RaiseInventoryAddedEvent` 0x00763100 at 0x00763123,
/// 0x00763159, 0x00763170; `RaiseInventoryRemovedEvent` 0x00763240 at 0x00763263, 0x00763299, 0x007632B0]
#[test]
fn an_owner_is_not_told_when_the_flags_the_item_or_the_owner_say_so() {
    for Silent { case, set } in SILENT {
        let mut g = Bench::new();
        let chest = g.chest();
        let arriving = g.loose("sword");
        set(&mut g, chest, arriving);
        g.with(|f| crate::game::items::inventory::add_item(&mut f.game, arriving, chest));
        assert!(held(&g, chest).contains(&arriving), "{case}");
        assert!(raised(&g, ADDED).is_empty(), "{case}");
        let mut g = Bench::new();
        let chest = g.chest();
        let leaving = g.create("sword", chest, 1);
        set(&mut g, chest, leaving);
        g.with(|f| crate::game::items::inventory::take_item(&mut f.game, leaving));
        assert!(!held(&g, chest).contains(&leaving), "{case}");
        assert!(raised(&g, REMOVED).is_empty(), "{case}");
    }
    let mut g = Bench::new();
    let chest = g.chest();
    g.w.set_event_enabled(chest, ADDED, false);
    g.w.set_event_enabled(chest, ADDED, true);
    let sword = g.loose("sword");
    g.with(|f| crate::game::items::inventory::add_item(&mut f.game, sword, chest));
    assert_eq!(raised(&g, ADDED).len(), 1, "an event switched back on is raised again");
}

/// Under the flag 0x400, the inventory shall run an owner's script inside the call that adds or removes the item, with
/// int 0 = 1, queueing nothing. [`RaiseInventoryAddedEvent` 0x00763100 at 0x00763220, 0x0076320A;
/// `RaiseInventoryRemovedEvent` 0x00763240 at 0x00763376, 0x00763360]
#[test]
fn an_owner_hears_at_once_under_the_flag_0x400() {
    let mut g = Bench::new();
    let chest = g.chest();
    g.w.get_mut(chest).unwrap().script = "rec".into();
    let robe = g.loose("robe");
    g.with(|f| {
        crate::game::items::inventory::with_flags(&mut f.game, DELIVER_NOW, |f| {
            crate::game::items::inventory::add_item(f, robe, chest)
        })
    });
    let at_once = g.heard();
    assert_eq!(
        at_once.iter().map(|h| (h.event, h.int0, h.object)).collect::<Vec<_>>(),
        [(ADDED, 1, robe)]
    );
    g.with(|f| {
        crate::game::items::inventory::with_flags(&mut f.game, DELIVER_NOW, |f| {
            crate::game::items::inventory::take_item(f, robe)
        })
    });
    let at_once = g.heard();
    assert_eq!(
        at_once.iter().map(|h| (h.event, h.int0, h.object)).collect::<Vec<_>>(),
        [(REMOVED, 1, robe)]
    );
    assert!(raised(&g, ADDED).is_empty() && raised(&g, REMOVED).is_empty());
}

/// After the world's hold ends, the inventory shall deliver a queued INVENTORY_ADDED to the owner's script with int 0 =
/// 0, none before. [`RaiseInventoryAddedEvent` 0x00763100 at 0x007631EC: `AddEventDeltaTime(0, 0, ..)`]
#[test]
fn a_queued_inventory_event_waits_while_the_world_is_held() {
    let mut g = Bench::new();
    let chest = g.chest();
    g.w.get_mut(chest).unwrap().script = "rec".into();
    let sword = g.loose("sword");
    g.with(|f| crate::game::items::inventory::add_item(&mut f.game, sword, chest));
    assert!(g.printed().is_empty(), "no script runs in the call");
    g.w.set_held(true);
    let held_log = crate::scripting::events::dispatch(&mut g.w, &mut g.scripts, None).log;
    assert!(held_log.is_empty());
    g.w.set_held(false);
    let log = crate::scripting::events::dispatch(&mut g.w, &mut g.scripts, None).log;
    let told: Vec<(i32, i32, u32)> = heard(&log).into_iter().map(|h| (h.event, h.int0, h.object)).collect();
    assert_eq!(told, [(ADDED, 0, sword)]);
}

/// When an item arrives in or leaves the party's inventory, the party shall tell INVENTORY_ADDED or INVENTORY_REMOVED to
/// the controlled creature alone, the party being no object a script runs on. [`CCParty::OnItemAdded` 0x006313A0 at
/// 0x00631415, `OnItemRemoved` 0x00631470 at 0x006314A2, the lookup failing at 0x00763145] Lodged here, the party's at
/// its rollout.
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

/// When an item arrives in or leaves a creature outside the party, the creature shall be told no INVENTORY_ADDED or
/// INVENTORY_REMOVED. [`CCCreature::OnItemAdded` 0x006A2EE0 at 0x006A2F5B, `OnItemRemoved` 0x006A2FA0]
#[test]
fn a_creature_outside_the_party_is_told_nothing() {
    let mut g = Bench::new();
    let stranger = g.stranger();
    let sword = g.create("sword", stranger, 1);
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, sword));
    assert!(raised(&g, ADDED).is_empty() && raised(&g, REMOVED).is_empty());
}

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

/// When an item arrives in the party's inventory, the party shall immediately queue INVENTORY_ADDED to the controlled
/// creature unless the flag 0x2 is held. [`CCParty::OnItemAdded` 0x006313A0 at 0x006313E8] Lodged here, the party's at
/// its rollout.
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
/// the flag 0x2 or 0x4 is held. [`CCParty::OnItemAdded` 0x006313A0 at 0x00631421, 0x00631429] Lodged here, the party's
/// at its rollout.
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
        g.w.interface.items_alert = false;
        assert!(moved(&mut g, sword, party, bits));
        assert_eq!(g.w.interface.items_alert, alert, "{case}");
    }
}

/// When an item arrives in the party's inventory, the party shall immediately mark it newly acquired unless the flag
/// 0x40 is held, the flag 0x2 not stopping the mark. [`CCParty::OnItemAdded` 0x006313A0 at 0x00631435, 0x00631448]
/// Lodged here, the party's at its rollout.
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
/// whatever the flags. [`CCParty::OnItemAdded` 0x006313A0 at 0x006313D8] Lodged here, the party's at its rollout.
#[test]
fn an_add_that_fills_the_partys_pack_marks_it_full() {
    let mut g = Bench::new();
    let party = g.w.party();
    g.w.set_max_slots(party, 2);
    let silent = NO_EVENTS | NO_ALERT | NO_NEW_MARK;
    let (a, b) = (g.loose("sword"), g.loose("shield"));
    assert!(moved(&mut g, a, party, silent));
    assert!(!g.w.party_state.inventory_full);
    assert!(moved(&mut g, b, party, silent));
    assert!(g.w.party_state.inventory_full);
}

/// When an item with an ability arrives in the party's inventory, the party shall give its pool's members that ability
/// whatever the flags, and one with no ability (200000) gives none. [`CCParty::OnItemAdded` 0x006313A0 at 0x00631460,
/// 0x0063145A] Lodged here, the party's at its rollout.
#[test]
fn an_item_arriving_in_the_party_gives_the_pool_its_ability() {
    let mut g = Bench::new();
    let (party, hero) = (g.w.party(), g.w.hero());
    let none = with_ability(&mut g, NO_ITEM_ABILITY);
    assert!(moved(&mut g, none, party, 0));
    assert!(!g.w.get(hero).unwrap().abilities.holds(NO_ITEM_ABILITY));
    assert!(
        !g.w.pending_events()
            .iter()
            .any(|(_, q)| q.event.kind == ABILITY_ACQUIRED)
    );
    let potion = with_ability(&mut g, ABILITY);
    assert!(moved(&mut g, potion, party, NO_EVENTS | NO_ALERT | NO_NEW_MARK));
    assert!(g.w.get(hero).unwrap().abilities.holds(ABILITY));
}

/// When an item with an ability leaves the party's inventory, the party shall take that ability from its pool's members;
/// an item with none takes nothing. [`CCParty::OnItemRemoved` 0x00631470 at 0x006314C4, 0x006314BE] Lodged here, the
/// party's at its rollout.
#[test]
fn an_item_leaving_the_party_takes_its_ability_from_the_pool() {
    let mut g = Bench::new();
    let (party, hero) = (g.w.party(), g.w.hero());
    let none = with_ability(&mut g, NO_ITEM_ABILITY);
    let potion = with_ability(&mut g, ABILITY);
    assert!(moved(&mut g, none, party, 0) && moved(&mut g, potion, party, 0));
    assert!(g.w.get(hero).unwrap().abilities.holds(ABILITY));
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, none));
    assert!(
        g.w.get(hero).unwrap().abilities.holds(ABILITY),
        "an item with none takes nothing"
    );
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, potion));
    assert!(!g.w.get(hero).unwrap().abilities.holds(ABILITY));
}

/// When an item with an ability arrives in the party's inventory, the party shall queue INVENTORY_ADDED to the
/// controlled creature before its ABILITY_ACQUIRED. [`CCParty::OnItemAdded` 0x006313A0: CALL 0x00631460 after CALL
/// 0x00631415] Lodged here, the party's at its rollout.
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

/// A move of an item with an ability, as the party sees it.
#[derive(Debug, Clone, Copy)]
enum Direction {
    Arrival,
    Departure,
}

/// Under the flag 0x400, the party shall run the controlled creature's script for an item with an ability before the
/// pool gains or loses that ability. [`CCParty::OnItemAdded` 0x006313A0: CALL 0x00631460 after 0x00631415;
/// `OnItemRemoved` 0x00631470: CALL 0x006314C4 after 0x006314A9] Lodged here, the party's at its rollout.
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
        g.w.get_mut(hero).unwrap().script = "has_ability".into();
        g.scripts.add("has_ability", has_ability_ops());
        if in_pack {
            g.with_tables(None, |f| {
                crate::game::items::inventory::with_flags(&mut f.game, DELIVER_NOW, |f| {
                    crate::game::items::inventory::take_item(f, potion)
                })
            });
        } else {
            assert!(g.with_tables(None, |f| crate::game::items::inventory::with_flags(
                &mut f.game,
                DELIVER_NOW,
                |f| crate::game::items::inventory::move_into(f, potion, party)
            )));
        }
        let seen: Vec<String> = g
            .printed()
            .iter()
            .map(|l| l.chars().filter(char::is_ascii_digit).collect())
            .collect();
        assert_eq!(seen, [saw], "{case:?}");
        assert_eq!(g.w.get(hero).unwrap().abilities.holds(ABILITY), !in_pack, "{case:?}");
    }
}

/// When an item merges whole onto a stack in the party's inventory, the party shall be told of the stack it went onto
/// and mark that stack newly acquired, the arriving item destroyed. [`ItemLocation::Add` 0x00762240 at 0x00762589,
/// 0x00762354] Lodged here, the party's at its rollout.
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

/// Whether the items of the newly-acquired clear are plot items.
const PLAIN_ITEMS: bool = false;
const PLOT_ITEMS: bool = true;

/// One row of the newly-acquired clear: whether the items are plot items.
struct Listed {
    case: &'static str,
    plot: bool,
}

impl Listed {
    const fn new(case: &'static str, plot: bool) -> Self {
        Self { case, plot }
    }
}

/// When the screen clears an item's newly-acquired mark, the inventory shall immediately clear the mark of every item of
/// its stacking group in its list, other groups and the other list keeping theirs. [`ClearNewlyAcquiredFlag` 0x00731B70
/// at 0x00731BF5, 0x00731C4D, 0x00731C9B, 0x00731CF5]
#[test]
fn clearing_newly_acquired_clears_the_items_group_in_its_own_list() {
    for Listed { case, plot } in [
        Listed::new("the backpack", PLAIN_ITEMS),
        Listed::new("the plot items", PLOT_ITEMS),
    ] {
        let mut g = Bench::new();
        let party = g.w.party();
        let make = |g: &mut Bench, resref: &str, plot: bool, group: f32| {
            let item = g.loose(resref);
            g.data(item).plot = plot;
            assert!(moved(g, item, party, 0));
            g.data(item).props.stacking_group = group;
            item
        };
        let (a, b) = (
            make(&mut g, "sword", plot, FIRST_GROUP),
            make(&mut g, "shield", plot, FIRST_GROUP),
        );
        let other_group = make(&mut g, "robe", plot, OTHER_GROUP);
        let other_list = make(&mut g, "boots", !plot, FIRST_GROUP);
        clear_newly_acquired(&mut g.w, a);
        let marks: Vec<bool> = [a, b, other_group, other_list]
            .iter()
            .map(|&i| g.data(i).newly_acquired)
            .collect();
        assert_eq!(marks, [false, false, true, true], "{case}");
    }
}

/// When the screen clears the newly-acquired mark of an item in neither list, or of one no one holds, the inventory
/// shall immediately clear that item alone, and for no item clear nothing. [`ClearNewlyAcquiredFlag` 0x00731B70 at
/// 0x00731BAC, 0x00731BC3, 0x00731C9D]
#[test]
fn clearing_newly_acquired_outside_the_lists_clears_the_item_alone() {
    let mut g = Bench::new();
    let party = g.w.party();
    let packed = g.loose("shield");
    assert!(moved(&mut g, packed, party, 0));
    let sword = g.loose("sword");
    assert!(g.equip_item(g.w.hero(), sword, MAIN, -1));
    g.data(sword).newly_acquired = true;
    let loose = g.loose("robe");
    g.data(loose).newly_acquired = true;
    clear_newly_acquired(&mut g.w, OBJECT_INVALID);
    assert!(g.data(packed).newly_acquired && g.data(sword).newly_acquired && g.data(loose).newly_acquired);
    clear_newly_acquired(&mut g.w, sword);
    clear_newly_acquired(&mut g.w, loose);
    assert!(!g.data(sword).newly_acquired && !g.data(loose).newly_acquired);
    assert!(g.data(packed).newly_acquired, "the backpack's items are untouched");
}

/// When an item leaves a placeable, the placeable shall immediately forget it as stored there, whoever stored it,
/// another item's note staying. [`CCPlaceable::OnItemRemoved` 0x0074FC60 at 0x0074FC99: `ForgetStoredItem` 0x00636250]
#[test]
fn an_item_taken_from_a_placeable_is_forgotten_as_stored() {
    let mut g = Bench::new();
    let chest = g.chest();
    let follower = g.stranger();
    let (first, second) = (g.create("sword", chest, 1), g.create("shield", chest, 1));
    let party = g.w.party();
    for (item, owner) in [(first, follower), (second, party)] {
        let stored = StoredItem {
            owner,
            slot: 0,
            weapon_set: 0,
        };
        g.w.party_state.stored_items.insert(item, stored);
    }
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, first));
    assert!(!g.w.party_state.stored_items.contains_key(&first));
    assert!(g.w.party_state.stored_items.contains_key(&second));
}

/// When the last item leaves a placeable, the placeable shall immediately lose its innate type-2 effects, and while it
/// holds an item it keeps them. [`CCPlaceable::OnItemRemoved` 0x0074FC60 at 0x0074FCA7: `HandleEmptiedContainer`
/// 0x0074E710 at 0x0074E81E]
#[test]
fn a_placeable_emptied_by_a_removal_loses_its_innate_type_2_effects() {
    let mut g = Bench::new();
    let chest = g.chest();
    let (first, second) = (g.create("sword", chest, 1), g.create("shield", chest, 1));
    let innate = |id: i32, kind: i32| EffectData {
        id,
        kind,
        duration_type: DURATION_INNATE,
        ..Default::default()
    };
    g.w.get_mut(chest).unwrap().effects = vec![
        innate(1, TYPE_INTERACTIVE_MARKER),
        innate(2, TYPE_INTERACTIVE_MARKER + 1),
    ]
    .into();
    let ids = |g: &Bench| -> Vec<i32> {
        let listed = &g.w.get(chest).unwrap().effects;
        listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect()
    };
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, first));
    assert_eq!(ids(&g), [1, 2], "still holding an item: nothing done");
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, second));
    assert_eq!(ids(&g), [2], "emptied: the innate type-2 effect removed");
}
