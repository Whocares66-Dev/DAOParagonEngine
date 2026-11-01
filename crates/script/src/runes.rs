//! An item's runes (#222, the item upgrade screen): its rune slots (the exe's +0x4BC, a vector of object ids, -1 an
//! empty slot) and the rune put in or taken out.
//!
//! Read in the GOG exe (2026-10-23, for DAOParagonEngine #222):
//! - **The slot count, 0x00753D90** (this = the item): 0 unless the item's local int keyed {0, 13} in its variables (+0x2E0,
//!   `ForScript_GetLocalInt` 0x00702E90) is not 0; then bitm_base's `RuneCount` (hash 0x017132EC) of its base item (+0x464)
//!   plus materialrules' (table 159) `RuneCount` at the row its MaterialType (+0x4FC) names in materialtypes' `Material`
//!   (0x00753C90, hash 0x56BCE3D9), below 1 none and above 4 five. That the variable is var_item's `ITEM_RUNE_ENABLED`
//!   (the only rune variable of var_item, row 12; the stores' loot code sets it, core_h.nss) is inferred.
//! - **The sizing, SetItemMaterialType 0x00756540**: after the material, the vector is resized to that count (new slots
//!   -1); the runes past a smaller count are destroyed first (their slot 0, `(1)`). The template load sets the material so
//!   (0x007572D0 -> 0x00756540 at 0x00757558); the save's load too (`MaterialType` 16230, CCItem slot 35 0x00758340),
//!   before its `ItemSubitemsResRefs` (1019) grow the vector to the list's length (-1) and make each named rune
//!   (0x00757EB0), keeping its id in its slot.
//! - **Attach, `CCItem::HandleMessage_AttachRuneToItemMessage` 0x00759B00** (the message's +4 the rune's id, +8 the slot):
//!   only into an existing empty slot; the rune is taken out of where it is (`ForScript_RemoveItem(rune, -1)`), and only if
//!   that worked: the wearer's (the item's +0x4A8 as a creature) effects of the item come off (0x00757B90), the slot takes
//!   the rune's id, the item's properties go on again (0x00759A40, the runes' with them) and its value is counted again
//!   (0x00755430).
//! - **Detach, `HandleMessage_DetachRuneFromItemMessage` 0x00759C60** (+4 the slot): only a filled slot whose rune exists,
//!   with a party: the rune goes into the party's inventory (party +0x20C, 0x00762B90, with the global flags |= 0x14 for
//!   the add), and only if that worked: the effects off, the slot -1, the properties on again, the value again.
//! - The interface sends them as `<item token>.AttachRuneToItem <rune> <slot>` and `.DetachRuneFromItem <slot>`
//!   (itemupgrade.gfx, `ItemUpgrade.AttachRune`/`DetachRune`): the item's own messages (DAOLib dev/messages.csv).
//!
//! Inferred: that the detach's add (0x00762B90 -> 0x00762010) reaches the party Inventory's `Inventory::Add` and so the
//! party's OnItemAdded (0x006313A0), whose tests are read: with the flags 0x14 it raises INVENTORY_ADDED (to the party
//! and the controlled creature; only 0x2 stops them) and not the "Items received" alert (0x4 stops it); that an item only in a
//! backpack or the other weapon set has no effects to take off or put on (0x00759A40 is taken as the worn item's).

use crate::items::EVENT_INVENTORY_REMOVED;
use crate::vm::functions::Functions;
use crate::vm::value::OBJECT_INVALID;
use crate::world::ObjectType;

const BITM_BASE: i32 = 6;
const MATERIAL_TYPES: i32 = 89;
const MATERIAL_RULES: i32 = 159;
/// The item variable the slot count asks first (inferred to be it, above).
pub const RUNE_ENABLED: &str = "ITEM_RUNE_ENABLED";

impl Functions<'_> {
    /// How many rune slots an item has now (0x00753D90).
    pub(crate) fn rune_slot_count(&self, item: u32) -> usize {
        let Some(o) = self.world.get(item) else { return 0 };
        let Some(i) = o.item.as_ref() else { return 0 };
        if o.locals.ints.get(RUNE_ENABLED).copied().unwrap_or(0) == 0 {
            return 0;
        }
        let Some(data) = self.data else { return 0 };
        let base = data.m2da_int(BITM_BASE, "RuneCount", i.base_item, "").unwrap_or(0);
        let material = data.m2da_int(MATERIAL_TYPES, "Material", i.material, "").unwrap_or(0);
        let rules = data.m2da_int(MATERIAL_RULES, "RuneCount", material, "").unwrap_or(0);
        usize::try_from((base + rules).clamp(0, 5)).unwrap_or(0)
    }

    /// The rune slots sized to the count, as the material's setter does (0x00756540): the runes past it destroyed.
    pub(crate) fn fit_runes(&mut self, item: u32) {
        let n = self.rune_slot_count(item);
        let Some(i) = self.item_mut(item) else { return };
        if i.runes.len() == n {
            return;
        }
        let gone: Vec<u32> = i
            .runes
            .iter()
            .skip(n)
            .copied()
            .filter(|r| *r != OBJECT_INVALID)
            .collect();
        i.runes.resize(n, OBJECT_INVALID);
        for r in gone {
            self.world.destroy(r);
        }
    }

    /// A save's runes (`ItemSubitemsResRefs`, 0x00758340): the slots grown to the list's length, each named rune made
    /// from its template into its slot.
    pub(crate) fn restore_runes(&mut self, item: u32, resrefs: &[String]) {
        if let Some(i) = self.item_mut(item)
            && i.runes.len() < resrefs.len()
        {
            i.runes.resize(resrefs.len(), OBJECT_INVALID);
        }
        for (slot, resref) in resrefs.iter().enumerate() {
            if resref.is_empty() {
                continue;
            }
            if let Some(rune) = self.make_item(resref)
                && let Some(i) = self.item_mut(item)
            {
                i.runes[slot] = rune;
            }
        }
    }

    /// The creature wearing an item whose effects a rune's change takes off and puts on again.
    fn rune_wearer(&self, item: u32) -> Option<u32> {
        let owner = self.item(item)?.owner;
        let o = self.world.get(owner)?;
        (o.kind == ObjectType::Creature && o.equipped.values().any(|i| *i == item)).then_some(owner)
    }

    /// A rune's change on an item: the wearer's effects of it off, the slot set, the properties on again.
    fn set_rune(&mut self, item: u32, slot: usize, rune: u32) {
        let wearer = self.rune_wearer(item);
        if let Some(w) = wearer {
            self.unapply_item_properties(w, item);
        }
        if let Some(i) = self.item_mut(item) {
            i.runes[slot] = rune;
        }
        if let Some(w) = wearer {
            self.apply_item_properties(w, item);
        }
    }
}

/// `<item>.AttachRuneToItem <rune> <slot>` (0x00759B00): the rune out of the backpack into an empty slot. Whether it was.
pub fn attach_rune(f: &mut Functions<'_>, item: u32, rune: u32, slot: usize) -> bool {
    let empty = f
        .item(item)
        .and_then(|i| i.runes.get(slot))
        .is_some_and(|r| *r == OBJECT_INVALID);
    if !empty || rune == item || f.item(rune).is_none() {
        return false;
    }
    // ForScript_RemoveItem(rune, -1): out of its holder, the holder told.
    let holder = f.item(rune).map_or(OBJECT_INVALID, |i| i.owner);
    let (owner, _) = f.detach(rune);
    if owner == OBJECT_INVALID && holder != OBJECT_INVALID {
        return false;
    }
    if owner != OBJECT_INVALID {
        f.inventory_event(EVENT_INVENTORY_REMOVED, owner, rune);
    }
    f.set_rune(item, slot, rune);
    true
}

/// `<item>.DetachRuneFromItem <slot>` (0x00759C60): a slot's rune back into the party's inventory. Whether it was.
pub fn detach_rune(f: &mut Functions<'_>, item: u32, slot: usize) -> bool {
    let Some(rune) = f.item(item).and_then(|i| i.runes.get(slot)).copied() else {
        return false;
    };
    let party = f.world.party();
    if rune == OBJECT_INVALID || f.world.get(rune).is_none() || f.world.get(party).is_none() {
        return false;
    }
    // The add (0x00762B90: the flags |= 8 around 0x00762010 into the party's Inventory, party +0x20C) under the flags
    // |= 0x14 (0x00759D3E): 0x10 skips CanAdd, and 0x4 is the "Items received" alert's skip in the party's
    // OnItemAdded (0x006313A0, 0x0063141A); its INVENTORY_ADDED to the party and the controlled creature are tested
    // on 0x2 alone (0x006313AA: ItemPossessor::OnItemAdded 0x00763390 -> 0x00763100, which returns at 0x00763123; 0x00631415), so they are raised, queued
    // (no 0x400). That 0x00762010 reaches `Inventory::Add` and the Backpack's OnItemAdded is [I] (not followed).
    let flags = f.world.inventory_flags;
    f.world.inventory_flags |= 0x14;
    f.add_item(rune, party, false);
    f.world.inventory_flags = flags;
    f.set_rune(item, slot, OBJECT_INVALID);
    true
}
