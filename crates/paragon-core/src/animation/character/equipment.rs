/// Whether a cut's actor's inventory byte keeps an inventory slot on (Actor::ClearUnmaskedSlots 0x007CD1C0): bit 1
/// MAIN, 2 OFFHAND and RANGEDAMMO, 4 CHEST, 8 HEAD, 0x10 BOOTS, 0x20 GLOVES (CAppearance::SlotOfInventorySlot
/// 0x007480D0 has the numbers); any other slot, the cloak's, stays. Each clear is `ClearInventorySlot` (0x007489C0)
/// with no item (the `PUSH 0x0` at 0x007CD1D1 and each one after), so it never gives the creature's own body tint back
/// (0x00748A12) and an item that painted the body in one of these slots would still paint it once off. That is left: no
/// shipped item does (the templates with a `BodyTintMask` are the mabari's war paints, [`body_tint_with_items`], worn
/// in the dog's own slot, which no bit here clears), so the tint the worn items give is the same before and after the
/// clear.
pub fn cut_keeps(inventory: i32, slot: i32) -> bool {
    let bit = match slot {
        0 => 0x01,
        1 | 2 => 0x02,
        4 => 0x04,
        5 => 0x08,
        6 => 0x10,
        7 => 0x20,
        _ => return true,
    };
    inventory & bit != 0
}

/// Whether a creature's worn items look otherwise under the worn-set `now` than under `was` (each a cut's inventory
/// byte, [`CreatureData::cut_worn`](crate::game::combat::CreatureData::cut_worn), `None` for none, which wears
/// everything): some slot of `slots` is worn under one and not the other. `CAppearance::IsDifferentFrom` (0x00747EF0)
/// as the release's `RebuildAppearanceFromEquipment` (0x006C1BF0 at 0x006C1D52) and the bind ask it: only a look that
/// differs is set again (SetAppearance 0x006C1400), so a bareheaded creature in a cut that takes helmets off, or one
/// released from it, is not drawn again.
pub fn wears_otherwise(slots: impl IntoIterator<Item = i32>, now: Option<i32>, was: Option<i32>) -> bool {
    let kept = |inventory: Option<i32>, slot: i32| inventory.is_none_or(|i| cut_keeps(i, slot));
    slots.into_iter().any(|slot| kept(now, slot) != kept(was, slot))
}

/// An item's body tint over a creature's (`CAppearance::SetSlotFromItem` 0x00748DA0 at 0x00748E2C: the item's
/// `BodyTintMask` field, +0x4B4, read at 0x00B1BB00, nonzero; then the appearance's BodyTint, +0x20, is the item's
/// `BodyTint` (+0x4B8, through the appearance's BodyTint setter) and its mask, +0x10, the item's, through the mask's
/// setter). The items are the worn ones in slot order, each of the appearance's slots set in turn, so the last with a
/// mask wins. `ClearInventorySlot` (0x007489C0 at 0x00748A1B) gives both back from the saved originals (+0x24, +0x14)
/// when the item taken off has the mask, which is the creature's own `own` here, as the appearance is drawn from what
/// is worn and the creature's own values (the one painted item a creature wears, the mabari's war paint,
/// `gen_im_spc_dog_pnt_p01` to `p12`; 13 of the 1275 readable item templates have a mask). `items` are each worn item's
/// (BodyTint, BodyTintMask); the answer is the (tint, mask) to draw.
pub fn body_tint_with_items(own: (i32, i32), items: impl IntoIterator<Item = (i32, i32)>) -> (i32, i32) {
    items
        .into_iter()
        .fold(own, |drawn, item| if item.1 != 0 { item } else { drawn })
}

/// The slots of an appearance that carry an item's looks (`CAppearance::SetSlotHeraldry` 0x00747D90 and
/// `SetSlotMaterialType` 0x00747DD0 test `slot < 7`).
pub const APPEARANCE_SLOTS: usize = 7;

/// The "no slot" answer of `SlotOfInventorySlot` (0x007480D0, its default case) and `MaskToSlot` (0x00A66490): 0xFF.
pub const NO_SLOT: u8 = 0xFF;

/// The heraldry byte `ClearInventorySlot` writes (0x007489C0, `SetSlotHeraldry(slot, 0xFF)`).
pub const CLEARED_HERALDRY: u8 = 0xFF;

/// The heraldry byte of a slot nothing has written: what `LoadFromStruct` (0x0074A890) gives the list before it reads
/// it (`slotHeraldry = 0xFFFFFFFF`, +0x13F = 0xFFFF, +0x141 = 0xFF).
pub const UNSET_HERALDRY: u8 = UNSET_HERALDRY_WORD as u8;

/// The word `LoadFromStruct` (0x0074A890) writes as `slotHeraldry` before reading the list.
const UNSET_HERALDRY_WORD: u32 = 0xFFFF_FFFF;

/// The material `ClearInventorySlot` writes (0x007489C0, `SetSlotMaterialType(slot, -1)`).
pub const CLEARED_MATERIAL: i32 = -1;

/// The cases of `SlotOfInventorySlot`'s switch (the jump at 0x007480D9, 0x007480D0), as (inventory slot, appearance
/// slot): the main hand 0 to 3, the off hand and the ranged ammunition 1 and 2 to 4, the chest 4 to 0, the head 5 to 5,
/// the boots 6 to 2, the gloves 7 to 1 and the cloak 8 to 6; any other inventory slot has none.
const APPEARANCE_SLOT_OF: [(i32, u8); 8] = [(0, 3), (1, 4), (2, 4), (4, 0), (5, 5), (6, 2), (7, 1), (8, 6)];

/// `CAppearance::SlotOfInventorySlot` (0x007480D0): the appearance slot an inventory slot is drawn in, [`NO_SLOT`] for
/// none.
pub fn slot_of_inventory_slot(inventory_slot: i32) -> u8 {
    APPEARANCE_SLOT_OF
        .iter()
        .find(|(inventory, _)| *inventory == inventory_slot)
        .map_or(NO_SLOT, |(_, appearance)| *appearance)
}

/// The slots `Items::MaskToSlot` (0x00A66490) tries: bits 0 to 0x13.
const MASK_SLOTS: u8 = 0x14;

/// `Items::MaskToSlot` (0x00A66490): the lowest slot whose bit is set in `mask`, else [`NO_SLOT`].
pub fn mask_to_slot(mask: u32) -> u8 {
    (0..MASK_SLOTS).find(|bit| mask & (1 << bit) != 0).unwrap_or(NO_SLOT)
}

/// The per-slot values of a creature's appearance (the appearance's tint block) that its items write: the heraldry
/// bytes (+0xD3 + slot, `SetSlotHeraldry`; the list a save keeps, GFF4 0x3FC6) and the material types (+0xDC + 4 slot,
/// `SetSlotMaterialType`). A creature's template load writes a slot only through its items' equips (`SetSlotFromItem`
/// 0x00748DA0 at 0x006C1801: `LoadEquipItemList` 0x006BCC30 equips each Equip_ItemList entry);
/// `CAppearance::ReadFromGff3` reads no slot value, and `CAppearance::LoadFromCreatureTemplate` is the chargen
/// preload's and the cutscene bind's. `None` in `heraldry` where nothing has written the slot since the creature was
/// made; a slot nothing has written holds [`UNSET_MATERIAL`] in `material`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotLooks {
    pub heraldry: [Option<u8>; APPEARANCE_SLOTS],
    pub material: [i32; APPEARANCE_SLOTS],
    /// Each slot's base item (`SetSlotBaseItem`, the word at +0x12A + 2 slot, read by `GetSlotBaseItem` 0x00747CF0):
    /// [`NO_BASE_ITEM`] for none.
    pub base_item: [u16; APPEARANCE_SLOTS],
    /// Each slot's variation (the byte at +0x138 + slot, `GetSlotVariation` 0x00747D30): [`NO_VARIATION`] for none.
    pub variation: [u8; APPEARANCE_SLOTS],
}

/// The base item `ClearInventorySlot` writes (0x007489C0, `SetSlotBaseItem(slot, 0xFFFF)`) and `GetSlotBaseItem`
/// answers for a slot of 7 or more (0x00747CF0): none; also the value a slot holds until an equip writes it.
pub const NO_BASE_ITEM: u16 = 0xFFFF;

/// The variation `ClearInventorySlot` writes (`SetSlotVariation(slot, 0xFF)`, 0x007489C0) and `GetSlotVariation`
/// answers for a slot of 7 or more (0x00747D30). Also the value a slot holds until an equip writes it.
pub const NO_VARIATION: u8 = 0xFF;

/// The material every slot holds when `CAppearance::CAppearance` has made it: -1, written to +0x148 to +0x160
/// (its stores to +0x148 to +0x160 follow `OR EAX,0xFFFFFFFF`; no reconciled reading of the constructor yet).
pub const UNSET_MATERIAL: i32 = -1;

/// `GetSlotMaterialType`'s answer for a slot of 7 or more (0x00747DC5: `MOV EAX,0xFF`).
pub const NO_SLOT_MATERIAL: i32 = 0xFF;

impl Default for SlotLooks {
    fn default() -> Self {
        Self {
            heraldry: [None; APPEARANCE_SLOTS],
            material: [UNSET_MATERIAL; APPEARANCE_SLOTS],
            base_item: [NO_BASE_ITEM; APPEARANCE_SLOTS],
            variation: [NO_VARIATION; APPEARANCE_SLOTS],
        }
    }
}

impl SlotLooks {
    /// The seven bytes a save writes for the heraldry list: each slot's, a slot nothing has written holding
    /// [`UNSET_HERALDRY`].
    pub fn saved_heraldry(&self) -> [u8; APPEARANCE_SLOTS] {
        self.heraldry.map(|h| h.unwrap_or(UNSET_HERALDRY))
    }

    /// `CAppearance::SetSlotHeraldry` (0x00747D90): the byte kept for a slot below 7.
    pub fn set_slot_heraldry(&mut self, slot: u8, value: u8) {
        if let Some(h) = self.heraldry.get_mut(usize::from(slot)) {
            *h = Some(value);
        }
    }

    /// Part of `CAppearance::LoadFromStruct` (0x0074A890): its heraldry list (GFF4 0x3FC6, 0x0074AA06 to 0x0074AA74),
    /// whose port is paragon-data's creature reader: with the list in the save every slot is first given
    /// [`UNSET_HERALDRY`] (the stores at 0x0074AA19, 0x0074AA28 and 0x0074AA32), then each of the seven slots its byte of
    /// the list through `SetSlotHeraldry` (0x00747D90), slot `i` the list's element `i`. An empty `saved` is a save
    /// without the list: nothing is touched.
    pub fn load_from_struct(&mut self, saved: &[u8]) {
        if saved.is_empty() {
            return;
        }
        self.heraldry = [Some(UNSET_HERALDRY); APPEARANCE_SLOTS];
        for (slot, &byte) in (0..APPEARANCE_SLOTS as u8).zip(saved) {
            self.set_slot_heraldry(slot, byte); // CALL 0x0074AA62
        }
    }

    /// `CAppearance::SetSlotMaterialType` (0x00747DD0): the material kept for a slot below 7.
    pub fn set_slot_material_type(&mut self, slot: u8, value: i32) {
        if let Some(m) = self.material.get_mut(usize::from(slot)) {
            *m = value;
        }
    }

    /// `CAppearance::GetSlotMaterialType` (0x00747DB0): the material kept for a slot below 7, else
    /// [`NO_SLOT_MATERIAL`].
    pub fn get_slot_material_type(&self, slot: u8) -> i32 {
        self.material
            .get(usize::from(slot))
            .copied()
            .unwrap_or(NO_SLOT_MATERIAL)
    }

    /// `CAppearance::GetSlotBaseItem` (0x00747CF0): the base item kept for a slot below 7, else [`NO_BASE_ITEM`].
    pub fn get_slot_base_item(&self, slot: u8) -> u16 {
        self.base_item.get(usize::from(slot)).copied().unwrap_or(NO_BASE_ITEM)
    }

    /// `CAppearance::GetSlotVariation` (0x00747D30): the variation kept for a slot below 7, else [`NO_VARIATION`].
    pub fn get_slot_variation(&self, slot: u8) -> u8 {
        self.variation.get(usize::from(slot)).copied().unwrap_or(NO_VARIATION)
    }

    /// `CAppearance::SetSlotFromItem` (0x00748DA0) for the values kept here: the item's base item (item +0x464),
    /// variation (+0x466), heraldry byte (+0x46C) and material (+0x4FC) in the appearance slot its inventory slot maps
    /// to.
    pub fn set_slot_from_item(
        &mut self,
        inventory_slot: i32,
        base_item: u16,
        variation: u8,
        heraldry: u8,
        material: i32,
    ) {
        let slot = slot_of_inventory_slot(inventory_slot);
        if slot != NO_SLOT {
            self.base_item[usize::from(slot)] = base_item;
            self.variation[usize::from(slot)] = variation;
            self.set_slot_heraldry(slot, heraldry);
            self.set_slot_material_type(slot, material);
        }
    }

    /// `CAppearance::ClearInventorySlot` (0x007489C0) for the values kept here: base item 0xFFFF, variation 0xFF,
    /// heraldry 0xFF and material -1.
    pub fn clear_inventory_slot(&mut self, inventory_slot: i32) {
        let slot = slot_of_inventory_slot(inventory_slot);
        if slot != NO_SLOT {
            self.base_item[usize::from(slot)] = NO_BASE_ITEM;
            self.variation[usize::from(slot)] = NO_VARIATION;
            self.set_slot_heraldry(slot, CLEARED_HERALDRY);
            self.set_slot_material_type(slot, CLEARED_MATERIAL);
        }
    }
}
