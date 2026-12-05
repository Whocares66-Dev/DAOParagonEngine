//! Who is told when an item arrives in or leaves a holder: a placeable, a creature outside the party; the newly-acquired
//! mark.

use super::*;
use crate::game::effects::{DURATION_INNATE, EffectData, shimmer::TYPE_INTERACTIVE_MARKER};
use crate::game::items::{REMOVED_EVENT_FLAG, clear_newly_acquired};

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

/// When an item arrives in or leaves an owner, the inventory shall queue the event with no target field, from the owner
/// and to it, and INVENTORY_REMOVED shall carry the flags' bit 0x20 as its flag 0 where INVENTORY_ADDED carries no flag.
/// [`RaiseInventoryAddedEvent` 0x00763100: +0x24 the owner, no +0x28, `AddEventDeltaTime(0, 0, owner, owner, 10)` at
/// 0x007631EC; `RaiseInventoryRemovedEvent` 0x00763240: `SetFlag(0, flags >> 5 & 1)` 0x00763301..0x00763311]
#[test]
fn an_inventory_event_names_no_target_and_the_removal_says_the_flags_bit_0x20() {
    // (case, the flags' bit 0x20 held, the removal's flags)
    let cases: [(&str, bool, &[i32]); 2] = [("bit 0x20 clear", false, &[0]), ("bit 0x20 set", true, &[1])];
    for (case, bit, flags) in cases {
        let mut g = Bench::new();
        let chest = g.chest();
        let sword = g.loose("sword");
        if bit {
            g.w.inventory_flags |= REMOVED_EVENT_FLAG;
        }
        g.with(|f| crate::game::items::inventory::add_item(&mut f.game, sword, chest));
        g.with(|f| crate::game::items::inventory::take_item(&mut f.game, sword));
        let told: Vec<_> =
            g.w.pending_events()
                .into_iter()
                .filter(|(_, q)| [ADDED, REMOVED].contains(&q.event.kind))
                .map(|(_, q)| (q.event.kind, q.event.target, q.event.data.flags().to_vec()))
                .collect();
        assert_eq!(
            told,
            [
                (ADDED, OBJECT_INVALID, vec![]),
                (REMOVED, OBJECT_INVALID, flags.to_vec())
            ],
            "{case}"
        );
        let entries: Vec<_> =
            g.w.write_event_queue()
                .iter()
                .filter(|e| e.data.is_some_and(|q| [ADDED, REMOVED].contains(&q.event.kind)))
                .map(|e| (e.caller, e.target))
                .collect();
        assert_eq!(
            entries,
            [(chest, chest), (chest, chest)],
            "{case}: the owner the caller and the addressee"
        );
    }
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
    g.w.script_state_mut(chest).unwrap().script = "rec".into();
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
    g.w.script_state_mut(chest).unwrap().script = "rec".into();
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
    *g.w.effects_mut(chest).unwrap() = vec![
        innate(1, TYPE_INTERACTIVE_MARKER),
        innate(2, TYPE_INTERACTIVE_MARKER + 1),
    ]
    .into();
    let ids = |g: &Bench| -> Vec<i32> {
        let listed = g.w.effects(chest).unwrap();
        listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect()
    };
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, first));
    assert_eq!(ids(&g), [1, 2], "still holding an item: nothing done");
    g.with(|f| crate::game::items::inventory::take_item(&mut f.game, second));
    assert_eq!(ids(&g), [2], "emptied: the innate type-2 effect removed");
}
