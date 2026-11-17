//! What the owner of a place is told when an item arrives in it or leaves it.
//!
//! Every add and every removal of an item, whoever asks for it (a script, a pick-up, a loot, a store, a load), ends the
//! same way: the owner of the place is told, and what that means depends on who the owner is. This is where the
//! scripts hear of items: INVENTORY_ADDED (6) and INVENTORY_REMOVED (7), with the item as object 0.
//!
//! The owners, as the exe's possessors tell them apart (their slots 7 and 8, `OnItemAdded` and `OnItemRemoved`):
//! - **the party's shared inventory** (`CCParty::OnItemAdded` 0x006313A0, `OnItemRemoved` 0x00631470): the party is no
//!   object a script runs on, so its own event is never made (the lookup of its id fails, 0x00763145); the event goes to
//!   the controlled creature instead, never to the creature that took or gave the item. An arrival marks the pack full
//!   when its entries reach the limit, shows the "items received" notice, marks the item newly acquired, and gives the
//!   item's ability to every member of the pool; a departure takes that ability away again, after the event;
//! - **a creature's own inventory or equipment** (`CCCreature::OnItemAdded` 0x006A2EE0, `OnItemRemoved` 0x006A2FA0): the
//!   creature is told, unless it is outside the active party;
//! - **a placeable** (`CCPlaceable::OnItemAdded` 0x0074BE00, `OnItemRemoved` 0x0074FC60): told, then made interactive on
//!   an arrival; on a departure the party forgets the item as stored there, and a container left empty is dealt with;
//! - **anything else** (a store): told (`ItemPossessor::OnItemAdded` 0x00763390, `OnItemRemoved` 0x007633C0).
//!
//! The telling itself ([`Functions::raise_inventory_event`], `RaiseInventoryAddedEvent` 0x00763100,
//! `RaiseInventoryRemovedEvent` 0x00763240) is silenced by the global flag 0x2, for made ammunition, and for a recipient
//! that switched the event off. Under the flag 0x400 (the interface's take and drop, a buy, a sale) it runs the
//! recipient's script inside the call with int 0 = 1; otherwise it is queued with int 0 = 0, delivered when the world
//! next drains its events.

use super::{DELIVER_NOW, EVENT_INVENTORY_ADDED, EVENT_INVENTORY_REMOVED, NO_ALERT, NO_EVENTS, NO_NEW_MARK};
use crate::gui::GameMode;
use crate::scripting::commands::Functions;
use crate::scripting::events::{EventData, Queued, gated};
use crate::world::World;
use crate::world::state::object::ObjectType;

/// Who owns the place an item arrived in or left, as the exe's possessors tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// The party's shared inventory: every pool member's pack.
    Party,
    /// A creature's own inventory or equipment.
    Creature(u32),
    /// A placeable's repository.
    Placeable(u32),
    /// Any other possessor (a store).
    Other(u32),
}

impl Owner {
    /// The owner of the place `holder` names: the party for a pool member's pack, else the object itself.
    fn of(world: &World, holder: u32) -> Self {
        if holder == world.party() {
            return Self::Party;
        }
        match world.get(holder).map(|o| o.kind) {
            Some(ObjectType::Creature) => Self::Creature(holder),
            Some(ObjectType::Placeable) => Self::Placeable(holder),
            _ => Self::Other(holder),
        }
    }
}

/// The two inventory events of script.ldf.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum InventoryEvent {
    /// EVENT_TYPE_INVENTORY_ADDED (6).
    Added,
    /// EVENT_TYPE_INVENTORY_REMOVED (7).
    Removed,
}

impl InventoryEvent {
    /// The event's number as a script reads it.
    fn kind(self) -> i32 {
        match self {
            Self::Added => EVENT_INVENTORY_ADDED,
            Self::Removed => EVENT_INVENTORY_REMOVED,
        }
    }
}

impl Functions<'_> {
    /// The owner of the place `to` names told that `item` arrived (the possessor's slot 7). `item` is what the place now
    /// holds of it: the item placed, or the stack it merged into whole. An add that put nothing in the place (the rest of a
    /// part merge refused) tells nobody (the jump to 0x007625AD past the tail), so its caller does not call this.
    pub(crate) fn tell_owner_added(&mut self, to: u32, item: u32) {
        let holder = self.world.pack_of(to);
        match Owner::of(self.world, holder) {
            Owner::Party => self.party_item_added(item),
            Owner::Creature(creature) => {
                // `CCCreature::OnItemAdded` 0x006A2EE0: the flag 0x2 OR'd in (0x006A2F5B) for a creature outside the active
                // party, so the base call raises nothing.
                if crate::world::creature::item_events::raises_item_added(self.world, creature) {
                    self.raise_inventory_event(InventoryEvent::Added, creature, item);
                }
            }
            Owner::Placeable(placeable) => {
                self.raise_inventory_event(InventoryEvent::Added, placeable, item);
                self.placeable_on_item_added(placeable); // 0x0074BE00 after the base call
            }
            Owner::Other(owner) => self.raise_inventory_event(InventoryEvent::Added, owner, item),
        }
    }

    /// The owner `from` told that `item` left it (the possessor's slot 8). The item is already out of its place.
    pub(crate) fn tell_owner_removed(&mut self, from: u32, item: u32) {
        match Owner::of(self.world, from) {
            Owner::Party => {
                // `CCParty::OnItemRemoved` (0x00631470): the event first (CALL 0x006314A9), then the ability taken from the
                // members (CALL 0x006314C4), so a handler run at once still sees it.
                self.raise_to_controlled(InventoryEvent::Removed, item);
                super::inventory::forget_party_item_ability(self.world, from, item);
            }
            Owner::Creature(creature) => {
                // `CCCreature::OnItemRemoved` 0x006A2FA0: silenced for a creature outside the party.
                if crate::world::creature::item_events::raises_item_removed(self.world, creature) {
                    self.raise_inventory_event(InventoryEvent::Removed, creature, item);
                }
            }
            Owner::Placeable(placeable) => {
                self.raise_inventory_event(InventoryEvent::Removed, placeable, item);
                // `CCPlaceable::OnItemRemoved` 0x0074FC60: the party forgets the item as stored there (`ForgetStoredItem`
                // 0x00636250), then the emptied-container check (0x0074E710).
                crate::game::party::stored_items::forget_stored_item(self.world, item);
                self.emptied(placeable);
            }
            Owner::Other(owner) => self.raise_inventory_event(InventoryEvent::Removed, owner, item),
        }
    }

    /// `CCParty::OnItemAdded` (0x006313A0), in its order: the pack full once its entries reach the limit (0x006313DA, whatever
    /// the flags); unless the flag 0x2, the event to the controlled creature and, unless 0x4 too, the "items received" notice
    /// (shown only outside the loading mode, 0x00629620); unless 0x40, the item marked newly acquired (0x00631448); last, the
    /// item's ability to every member of the pool (`AddItemAbilityToMembers`, CALL 0x00631460), so a handler run at once does
    /// not see it yet.
    fn party_item_added(&mut self, item: u32) {
        let party = self.world.party();
        if self.world.backpack_entries(party) as i32 >= self.world.max_slots(party) {
            self.world.party_state.inventory_full = true;
        }
        let flags = self.world.inventory_flags;
        if flags & NO_EVENTS == 0 {
            self.raise_to_controlled(InventoryEvent::Added, item);
            if flags & NO_ALERT == 0 && self.world.game_mode_controller.mode() != GameMode::Loading {
                self.world.interface.items_alert = true;
            }
        }
        if flags & NO_NEW_MARK == 0
            && let Some(i) = self.item_mut(item)
        {
            i.newly_acquired = true;
        }
        crate::game::party::item_abilities::on_item_added(self.world, item);
    }

    /// The party's event, which goes to the controlled creature in its place (`GetControlledCreatureId`, then
    /// `RaiseInventoryAddedEvent` on that creature's possessor, 0x00631415); none with no controlled creature.
    fn raise_to_controlled(&mut self, event: InventoryEvent, item: u32) {
        let controlled = crate::game::party::selection::controlled(self.world);
        if self
            .world
            .get(controlled)
            .is_some_and(|o| o.kind == ObjectType::Creature)
        {
            self.raise_inventory_event(event, controlled, item);
        }
    }

    /// INVENTORY_ADDED or INVENTORY_REMOVED to `recipient` with `item` as object 0 (`RaiseInventoryAddedEvent` 0x00763100,
    /// `RaiseInventoryRemovedEvent` 0x00763240): none under the flag 0x2, for made ammunition (+0x5D0), or to a recipient
    /// that is gone or switched the event off (`IsEventEnabled`, the delivery's gate). Under the flag 0x400 the recipient's
    /// script runs inside the call (`AIMaster::DeliverNow` 0x0064AD80) with int 0 = 1; otherwise the event is queued for
    /// now with int 0 = 0 (`AddEventDeltaTime(0, 0, owner, owner, 10)`, 0x007631EC) and waits while the world is held.
    ///
    /// The removal also writes the flags' bit 0x20 into the event's flag 0 (0x00763301..0x00763311); an event here carries
    /// no flag list, and no script command reads one.
    pub(crate) fn raise_inventory_event(&mut self, event: InventoryEvent, recipient: u32, item: u32) {
        let flags = self.world.inventory_flags;
        let kind = event.kind();
        if flags & NO_EVENTS != 0
            || self.is_made(item)
            || self.world.get(recipient).is_none()
            || gated(self.world, recipient, kind)
        {
            return;
        }
        let now = flags & DELIVER_NOW != 0;
        let mut e = EventData::new(kind);
        e.creator = recipient;
        e.target = recipient;
        e.objects = vec![item];
        e.ints = vec![i32::from(now)];
        if now {
            if let Err(error) = self.run_on_object(recipient, e) {
                self.log.push(format!("event {kind} of {recipient}: {error}"));
            }
        } else {
            let at = self.world.now;
            self.world.queue_delayed(Queued {
                at,
                event: e,
                script: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::items::{DELIVER_NOW, ItemData, ItemTemplate};
    use crate::math::Vec3;
    use crate::scripting::commands::names::{
        COUNT_ITEMS_BY_TAG, GET_CURRENT_EVENT, GET_EVENT_INTEGER, GET_EVENT_TYPE, INT_TO_STRING, PRINT_STRING,
    };
    use crate::scripting::events::Scripts;
    use crate::scripting::machine::{Op, Script};
    use crate::scripting::value::{OBJECT_INVALID, Value};
    use std::sync::Arc;

    /// A chest in its own area, its script "rec", and an item tagged "gem" in it (`held`) or in no place.
    fn chest_and_gem(held: bool) -> (World, u32, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let chest = w.add(ObjectType::Placeable, "chest", "chest", area, Vec3::ZERO);
        w.get_mut(chest).unwrap().script = "rec".into();
        let gem = gem(&mut w, area, if held { chest } else { OBJECT_INVALID });
        (w, chest, gem)
    }

    /// One more "gem", in `holder`'s list (none for OBJECT_INVALID).
    fn gem(w: &mut World, area: u32, holder: u32) -> u32 {
        let gem = w.add(ObjectType::Item, "gem", "gem", area, Vec3::ZERO);
        let mut data = ItemData::of(&ItemTemplate::default());
        data.owner = holder;
        w.get_mut(gem).unwrap().item = Some(data);
        if let Some(h) = w.get_mut(holder) {
            h.inventory.push(gem);
        }
        gem
    }

    /// "rec": prints its event's type, the event's int 0, and how many "gem" items its object holds.
    struct Recorder(Arc<Script>);

    impl Scripts for Recorder {
        fn load(&mut self, name: &str) -> Option<Arc<Script>> {
            (name == "rec").then(|| self.0.clone())
        }
    }

    fn recorder() -> Recorder {
        let print = [
            Op::Action {
                command: INT_TO_STRING,
                args: 1,
            },
            Op::Action {
                command: PRINT_STRING,
                args: 2,
            },
        ];
        let current = Op::Action {
            command: GET_CURRENT_EVENT,
            args: 0,
        };
        let mut ops = vec![
            Op::Const(Value::Int(0)),
            current.clone(),
            Op::Action {
                command: GET_EVENT_TYPE,
                args: 1,
            },
        ];
        ops.extend(print.clone());
        ops.extend([
            Op::Const(Value::Int(0)),
            Op::Const(Value::Int(0)),
            current,
            Op::Action {
                command: GET_EVENT_INTEGER,
                args: 2,
            },
        ]);
        ops.extend(print.clone());
        ops.extend([
            Op::Const(Value::Int(0)),
            Op::Const(Value::String(Arc::from("gem"))),
            Op::SelfObject,
            Op::Action {
                command: COUNT_ITEMS_BY_TAG,
                args: 2,
            },
        ]);
        ops.extend(print);
        ops.push(Op::Retn);
        Recorder(Arc::new(Script::assemble("rec", ops)))
    }

    /// The digits of each line a run printed.
    fn digits(log: &[String]) -> Vec<String> {
        log.iter()
            .map(|l| l.chars().filter(char::is_ascii_digit).collect())
            .collect()
    }

    /// The inventory events queued: (to whom, its number, creator, object 0, int 0).
    fn queued(w: &World) -> Vec<(u32, i32, u32, u32, i32)> {
        w.pending_events()
            .into_iter()
            .filter(|(_, q)| [EVENT_INVENTORY_ADDED, EVENT_INVENTORY_REMOVED].contains(&q.event.kind))
            .map(|(to, q)| {
                let object = q.event.objects.first().copied().unwrap_or(OBJECT_INVALID);
                let int0 = q.event.ints.first().copied().unwrap_or(-1);
                (to, q.event.kind, q.event.creator, object, int0)
            })
            .collect()
    }

    /// The chest's arrival and departure, the gem placed and then taken out (the add's tail and the removal's).
    fn arrive(f: &mut Functions<'_>, chest: u32, gem: u32) {
        f.add_item(gem, chest);
    }

    fn leave(f: &mut Functions<'_>, _: u32, gem: u32) {
        f.take_item(gem);
    }

    /// A placeable is told of an item arriving and of one leaving with the item as object 0, queued with int 0 = 0, from
    /// itself (`RaiseInventoryAddedEvent` 0x00763100: the type at 0x007631A8, the creator at 0x007631AF, object 0 at
    /// 0x007631BC, int 0 at 0x007631D3; `RaiseInventoryRemovedEvent` 0x00763240 the same, called from 0x007633D8). The item is
    /// in no place after its removal (0x007633C8-0x007633D0).
    #[test]
    fn a_placeable_is_told_of_an_item_arriving_and_leaving() {
        let (mut w, chest, gem) = chest_and_gem(false);
        arrive(&mut Functions::new(&mut w), chest, gem);
        assert_eq!(queued(&w), [(chest, EVENT_INVENTORY_ADDED, chest, gem, 0)]);
        let (mut w, chest, gem) = chest_and_gem(true);
        assert_eq!(Functions::new(&mut w).take_item(gem), chest);
        assert_eq!(queued(&w), [(chest, EVENT_INVENTORY_REMOVED, chest, gem, 0)]);
        assert_eq!(w.get(gem).unwrap().item.as_ref().unwrap().owner, OBJECT_INVALID);
        assert!(!w.get(chest).unwrap().inventory.contains(&gem));
    }

    /// Nobody is told under the flag 0x2 (the TESTs at 0x00763123 and 0x00763263), of made ammunition (+0x5D0, the JNZs at
    /// 0x00763170 and 0x007632B0), or by an owner that switched the event off (`IsEventEnabled`, 0x00763159 and
    /// 0x00763299); the item still arrives or leaves. An event switched back on is raised again.
    #[test]
    fn an_owner_is_not_told_when_the_flags_the_item_or_the_owner_say_so() {
        type Step = fn(&mut Functions<'_>, u32, u32);
        let cases: [(&str, fn(&mut World, u32, u32)); 3] = [
            ("the flag 0x2", |w, _, _| w.inventory_flags |= NO_EVENTS),
            ("made ammunition", |w, _, gem| {
                w.get_mut(gem).unwrap().item.as_mut().unwrap().made = true
            }),
            ("the event switched off", |w, chest, _| {
                w.set_event_enabled(chest, EVENT_INVENTORY_ADDED, false);
                w.set_event_enabled(chest, EVENT_INVENTORY_REMOVED, false);
            }),
        ];
        for (case, change) in cases {
            for (held, step, now_held) in [(false, arrive as Step, true), (true, leave as Step, false)] {
                let (mut w, chest, gem) = chest_and_gem(held);
                change(&mut w, chest, gem);
                step(&mut Functions::new(&mut w), chest, gem);
                assert_eq!(queued(&w), [], "{case}");
                assert_eq!(w.get(chest).unwrap().inventory.contains(&gem), now_held, "{case}");
            }
        }
        let (mut w, chest, gem) = chest_and_gem(false);
        w.set_event_enabled(chest, EVENT_INVENTORY_ADDED, false);
        w.set_event_enabled(chest, EVENT_INVENTORY_ADDED, true);
        arrive(&mut Functions::new(&mut w), chest, gem);
        assert_eq!(queued(&w).len(), 1, "switched back on");
    }

    /// Under the flag 0x400 the owner's script runs inside the call (`DeliverNow`, 0x00763220 and 0x00763376) with int 0 = 1
    /// (0x0076320A, 0x00763360), and nothing is queued. A departure is told after the item has left (0x007633D0 before
    /// 0x007633D8), so the handler counts it gone.
    #[test]
    fn an_owner_hears_at_once_under_the_flag_0x400() {
        let cases: [(&str, bool, fn(&mut Functions<'_>, u32, u32), [&str; 3]); 2] = [
            ("an arrival", false, arrive, ["6", "1", "1"]),
            ("a departure", true, leave, ["7", "1", "0"]),
        ];
        for (case, held, step, printed) in cases {
            let (mut w, chest, gem) = chest_and_gem(held);
            let mut scripts = recorder();
            let mut f = Functions::new(&mut w);
            f.scripts = Some(&mut scripts);
            f.with_flags(DELIVER_NOW, |f| step(f, chest, gem));
            assert_eq!(digits(&f.log), printed, "{case}: {:?}", f.log);
            drop(f);
            assert_eq!(queued(&w), [], "{case}");
        }
    }

    /// Without the flag 0x400 the event is queued (`AddEventDeltaTime(0, 0, ..)` 0x007631EC): no script runs in the call, and
    /// only the world's drain delivers it, so it waits while the world is held and runs once the hold ends.
    #[test]
    fn a_queued_inventory_event_waits_while_the_world_is_held() {
        let (mut w, chest, gem) = chest_and_gem(false);
        let mut scripts = recorder();
        let mut f = Functions::new(&mut w);
        f.scripts = Some(&mut scripts);
        arrive(&mut f, chest, gem);
        assert!(f.log.is_empty(), "{:?}", f.log);
        drop(f);
        w.set_held(true);
        let held = crate::scripting::events::dispatch(&mut w, &mut scripts, None);
        assert!(held.log.is_empty(), "{:?}", held.log);
        assert_eq!(queued(&w).len(), 1);
        w.set_held(false);
        let done = crate::scripting::events::dispatch(&mut w, &mut scripts, None);
        assert_eq!(digits(&done.log), ["6", "0", "1"]);
        assert_eq!(queued(&w), []);
    }

    /// The party's events go to the controlled creature alone: the party is no object a script runs on (its id's lookup fails,
    /// 0x00763145) and `CCParty::OnItemAdded` and `OnItemRemoved` raise the event again on the controlled creature's possessor
    /// (0x00631415, 0x006314A2).
    #[test]
    fn the_partys_inventory_events_go_to_the_controlled_creature() {
        let (mut w, _) = crate::test_support::world();
        let (party, controlled) = (w.party(), crate::game::party::selection::controlled(&w));
        assert_ne!(controlled, OBJECT_INVALID);
        let gem = gem(&mut w, OBJECT_INVALID, OBJECT_INVALID);
        Functions::new(&mut w).add_item(gem, party);
        Functions::new(&mut w).take_item(gem);
        let to: Vec<(u32, i32)> = queued(&w).into_iter().map(|e| (e.0, e.1)).collect();
        assert_eq!(
            to,
            [
                (controlled, EVENT_INVENTORY_ADDED),
                (controlled, EVENT_INVENTORY_REMOVED)
            ]
        );
    }

    /// `CCPlaceable::OnItemRemoved` (0x0074FC60) has the party forget the item taken out (`ForgetStoredItem` 0x00636250, given
    /// the item's id alone, PUSH EAX at 0x0074FC99): its entry goes whoever stored it, another item's stays.
    #[test]
    fn an_item_taken_from_a_placeable_is_forgotten_as_stored_there() {
        let (mut w, chest, first) = chest_and_gem(true);
        let area = w.get(chest).unwrap().area;
        let second = gem(&mut w, area, chest);
        let follower = w.add(ObjectType::Creature, "f", "f", area, Vec3::ZERO);
        let party = w.party();
        for (item, owner) in [(first, follower), (second, party)] {
            let stored = crate::game::party::stored_items::StoredItem {
                owner,
                slot: 0,
                weapon_set: 0,
            };
            w.party_state.stored_items.insert(item, stored);
        }
        Functions::new(&mut w).take_item(first);
        assert!(
            !w.party_state.stored_items.contains_key(&first),
            "a follower's entry goes"
        );
        assert!(
            w.party_state.stored_items.contains_key(&second),
            "another item's entry stays"
        );
    }

    /// After a removal the emptied-container check runs (`HandleEmptiedContainer` 0x0074E710, CALL at 0x0074FCA7): a chest
    /// left empty, with no +0x618 flag, has its innate type-2 effects removed (0x0074E81E); while it still holds an item it is
    /// left as it was.
    #[test]
    fn a_placeable_emptied_by_a_removal_is_dealt_with() {
        let (mut w, chest, first) = chest_and_gem(true);
        let area = w.get(chest).unwrap().area;
        let second = gem(&mut w, area, chest);
        let innate = |id: i32, kind: i32| crate::game::effects::EffectData {
            id,
            kind,
            duration_type: crate::game::effects::DURATION_INNATE,
            ..Default::default()
        };
        w.get_mut(chest).unwrap().effects = vec![
            innate(1, crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER),
            innate(2, crate::game::effects::shimmer::TYPE_INTERACTIVE_MARKER + 1),
        ]
        .into();
        let ids = |w: &World| {
            let listed = &w.get(chest).unwrap().effects;
            listed.iter().filter(|e| !e.invalid).map(|e| e.id).collect::<Vec<i32>>()
        };
        Functions::new(&mut w).take_item(first);
        assert_eq!(ids(&w), [1, 2], "still holding an item: nothing done");
        Functions::new(&mut w).take_item(second);
        assert_eq!(ids(&w), [2], "emptied: the innate type-2 effect removed");
    }
}
