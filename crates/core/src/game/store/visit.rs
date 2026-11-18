//! A visit: the store screen opened over a store by a script, and closed by the player.
//!
//! Opening changes nothing of the store: the data tree's `Store` names it, and that is the store's only "open" state. While
//! it is open every item bought or sold carries its mark, which keeps it a separate entry from the stacks it would join.
//! Closing ends the visit, in order:
//! 1. every item of the stock is unmarked, those sold to the store in this visit remembered; then every item of the party's
//!    inventory, those bought in this visit remembered;
//! 2. silently (no inventory event, no notice), the remembered bought items are all taken out, then each added again to
//!    the party's inventory with no room asked, so they merge into the stacks their mark kept them from; then the same
//!    for the remembered sold items and the stock;
//! 3. the screen lets the store go.
//!
//! The exe's: `ScriptCommand::OPENSTORE` 0x0065A8B0 and `Store::HandleMessage_OpenStoreMessage` 0x007EB9D0 ([`open`]);
//! `GUI::GUIStore::Close` 0x00729820 and `Store::HandleMessage_CloseStoreMessage` 0x007EC8B0 ([`close`]). The close's
//! telemetry of what was bought (sent only to the online service) is not part of the game.

use super::{StoreMark, get, mark_of, set_mark};
use crate::game::Game;
use crate::game::items::{NO_ALERT, NO_CAN_ADD, NO_EVENTS};
use crate::world::World;

/// The flags the close's moves run under (`g_inventoryFlags |= 6`, 0x007ECB09): no inventory events, no notice.
const SILENT: u32 = NO_EVENTS | NO_ALERT;

/// The store screen opened over `store` (`OpenStore`): the store bound to the data tree's `Store`, which the interface
/// shows full-screen. Whether it was a store; anything else is left alone.
pub fn open(world: &mut World, store: u32) -> bool {
    if get(world, store).is_none() {
        return false;
    }
    world.interface.store = Some(store);
    true
}

/// The store screen closed: the visit ended over the bound store, and the binding cleared. With no store bound the message
/// reaches nothing (`Messages::Send` 0x004D20C6) and the binding is cleared all the same.
pub fn close(game: &mut Game<'_>) {
    if let Some(store) = game.world.interface.store.take() {
        end_visit(game, store);
    }
}

/// The visit's end over one store (the close handler's rule).
fn end_visit(game: &mut Game<'_>, store: u32) {
    let party = game.world.party();
    let sold = unmark(game.world, store, StoreMark::Sold);
    let bought = unmark(game.world, party, StoreMark::Bought);
    crate::game::items::inventory::with_flags(game, SILENT, |game| {
        for (items, to) in [(bought, party), (sold, store)] {
            for &item in &items {
                crate::game::items::inventory::take_item(game, item);
            }
            for &item in &items {
                crate::game::items::inventory::with_flags(game, NO_CAN_ADD, |game| {
                    crate::game::items::add_item_to(game, item, to)
                });
            }
        }
    });
}

/// Every item `holder` has unmarked; those that had `mark`, in list order.
fn unmark(world: &mut World, holder: u32, mark: StoreMark) -> Vec<u32> {
    let items = world.backpack(holder).to_vec();
    let had: Vec<u32> = items.iter().copied().filter(|&i| mark_of(world, i) == mark).collect();
    for item in items {
        set_mark(world, item, StoreMark::Unmarked);
    }
    had
}
