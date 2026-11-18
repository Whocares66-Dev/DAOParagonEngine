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
        let holder = self.game.world.pack_of(to);
        match Owner::of(self.game.world, holder) {
            Owner::Party => self.party_item_added(item),
            Owner::Creature(creature) => {
                // `CCCreature::OnItemAdded` 0x006A2EE0: the flag 0x2 OR'd in (0x006A2F5B) for a creature outside the active
                // party, so the base call raises nothing.
                if crate::world::creature::item_events::raises_item_added(self.game.world, creature) {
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
        match Owner::of(self.game.world, from) {
            Owner::Party => {
                // `CCParty::OnItemRemoved` (0x00631470): the event first (CALL 0x006314A9), then the ability taken from the
                // members (CALL 0x006314C4), so a handler run at once still sees it.
                self.raise_to_controlled(InventoryEvent::Removed, item);
                super::inventory::forget_party_item_ability(self.game.world, from, item);
            }
            Owner::Creature(creature) => {
                // `CCCreature::OnItemRemoved` 0x006A2FA0: silenced for a creature outside the party.
                if crate::world::creature::item_events::raises_item_removed(self.game.world, creature) {
                    self.raise_inventory_event(InventoryEvent::Removed, creature, item);
                }
            }
            Owner::Placeable(placeable) => {
                self.raise_inventory_event(InventoryEvent::Removed, placeable, item);
                // `CCPlaceable::OnItemRemoved` 0x0074FC60: the party forgets the item as stored there (`ForgetStoredItem`
                // 0x00636250), then the emptied-container check (0x0074E710).
                crate::game::party::stored_items::forget_stored_item(self.game.world, item);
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
        let party = self.game.world.party();
        if self.game.world.backpack_entries(party) as i32 >= self.game.world.max_slots(party) {
            self.game.world.party_state.inventory_full = true;
        }
        let flags = self.game.world.inventory_flags;
        if flags & NO_EVENTS == 0 {
            self.raise_to_controlled(InventoryEvent::Added, item);
            if flags & NO_ALERT == 0 && self.game.world.game_mode_controller.mode() != GameMode::Loading {
                self.game.world.interface.items_alert = true;
            }
        }
        if flags & NO_NEW_MARK == 0
            && let Some(i) = crate::game::items::inventory::item_mut(self.game.world, item)
        {
            i.newly_acquired = true;
        }
        crate::game::party::item_abilities::on_item_added(self.game.world, item);
    }

    /// The party's event, which goes to the controlled creature in its place (`GetControlledCreatureId`, then
    /// `RaiseInventoryAddedEvent` on that creature's possessor, 0x00631415); none with no controlled creature.
    fn raise_to_controlled(&mut self, event: InventoryEvent, item: u32) {
        let controlled = crate::game::party::selection::controlled(self.game.world);
        if self
            .game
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
        let flags = self.game.world.inventory_flags;
        let kind = event.kind();
        if flags & NO_EVENTS != 0
            || self.is_made(item)
            || self.game.world.get(recipient).is_none()
            || gated(self.game.world, recipient, kind)
        {
            return;
        }
        let now = flags & DELIVER_NOW != 0;
        let mut e = EventData::new(kind);
        e.creator = recipient;
        e.target = recipient;
        e.data.set_objects(vec![item]);
        e.data.set_ints(vec![i32::from(now)]);
        if now {
            if let Err(error) = self.run_on_object(recipient, e) {
                self.game.print(format!("event {kind} of {recipient}: {error}"));
            }
        } else {
            let at = self.game.world.now;
            self.game.world.queue_delayed(Queued {
                at,
                event: e,
                script: None,
            });
        }
    }
}

#[cfg(test)]
mod tests {}
