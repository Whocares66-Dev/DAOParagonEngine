//! What is pure in resolving a character's looks (issue #392; creature/character.rs is the side that reads the install): which
//! slots a conversation's cut keeps on, and the hero's first head preset.

/// Whether a cut's actor's inventory byte keeps an inventory slot on (Actor::ClearUnmaskedSlots 0x007CD1C0): bit 1 MAIN, 2
/// OFFHAND and RANGEDAMMO, 4 CHEST, 8 HEAD, 0x10 BOOTS, 0x20 GLOVES (CAppearance::SlotOfInventorySlot 0x007480D0 has the
/// numbers); any other slot, the cloak's, stays. Each clear is `ClearInventorySlot` (0x007489C0) with no item (the `PUSH 0x0`
/// at 0x007CD1D1 and each one after), so it never gives the creature's own body tint back (0x00748A12) and an item that
/// painted the body in one of these slots would still paint it once off. That is left: no shipped item does (the templates
/// with a `BodyTintMask` are the mabari's war paints, [`body_tint_with_items`], worn in the dog's own slot, which no bit
/// here clears), so the tint the worn items give is the same before and after the clear.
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

/// Whether a creature's worn items look otherwise under the worn-set `now` than under `was` (each a cut's inventory byte,
/// [`CreatureData::cut_worn`](crate::game::combat::CreatureData::cut_worn), `None` for none, which wears everything): some slot of `slots` is worn under one and not the other.
/// `CAppearance::IsDifferentFrom` (0x00747EF0) as the release's `RebuildAppearanceFromEquipment` (0x006C1BF0 at 0x006C1D52)
/// and the bind ask it: only a look that differs is set again (SetAppearance 0x006C1400), so a bareheaded creature in a cut that
/// takes helmets off, or one released from it, is not drawn again.
pub fn wears_otherwise(slots: impl IntoIterator<Item = i32>, now: Option<i32>, was: Option<i32>) -> bool {
    let kept = |inventory: Option<i32>, slot: i32| inventory.is_none_or(|i| cut_keeps(i, slot));
    slots.into_iter().any(|slot| kept(now, slot) != kept(was, slot))
}

/// An item's body tint over a creature's (`CAppearance::SetSlotFromItem` 0x00748DA0 at 0x00748E2C: the item's `BodyTintMask` field,
/// +0x4B4, read at 0x00B1BB00, nonzero; then the appearance's BodyTint, +0x20, is the item's `BodyTint` (+0x4B8, through the appearance's BodyTint setter)
/// and its mask, +0x10, the item's, through the mask's setter). The items are the worn ones in slot order, each of the appearance's slots
/// set in turn, so the last with a mask wins. `ClearInventorySlot` (0x007489C0 at 0x00748A1B) gives both back from the saved
/// originals (+0x24, +0x14) when the item taken off has the mask, which is the creature's own `own` here, as the appearance is
/// drawn from what is worn and the creature's own values (the one painted item a creature wears, the mabari's war paint, `gen_im_spc_dog_pnt_p01`
/// to `p12`; 13 of the 1275 readable item templates have a mask).
/// `items` are each worn item's (BodyTint, BodyTintMask); the answer is the (tint, mask) to draw.
pub fn body_tint_with_items(own: (i32, i32), items: impl IntoIterator<Item = (i32, i32)>) -> (i32, i32) {
    items
        .into_iter()
        .fold(own, |drawn, item| if item.1 != 0 { item } else { drawn })
}

/// A tint block's colour where no tint file filled it: `TintBlock::TintBlock` (0x00748280) sets the eight colours from +0x3C to
/// +0xAC to (1, 1, 1, 1) (0x007482EC on), and `CCCreature::ApplyHeadMorph` (0x006BD700) loads a slot's `.tnt` only where the
/// morph names one (`TintFile::Load` 0x00749600), so an unnamed slot keeps it.
pub const TINT_BLOCK_DEFAULT_COLOUR: [f32; 4] = [1.0; 4];

/// The head morph's facial-hair meshes and the tint slot whose block colours each (`CCCreature::ApplyHeadMorph` 0x006BD700:
/// the face's part with block 10 at 0x006BDAF3, the hair's with block 11 at 0x006BDB7C), node names in lower case.
pub const FACIAL_HAIR_SLOTS: [(&str, usize); 2] = [("facem1", 10), ("hairm1", 11)];

/// `ApplyFacialHairColor` (0x006A0FA0): the value the mesh's material takes as `g_vFacialHairColour`, its tint block's vector at
/// +0x4C copied whole (0x006A103F, or set as a new parameter at 0x006A106F where the material has none). That vector is the
/// block's file's label 14000 (`TintFile::Load` 0x00749600 reads 0x36B0 into +0x4C), `file_colour` here; a slot with no file
/// keeps [`TINT_BLOCK_DEFAULT_COLOUR`]. The morph's own value on the material is replaced either way.
pub fn apply_facial_hair_color(file_colour: Option<[f32; 4]>) -> [f32; 4] {
    file_colour.unwrap_or(TINT_BLOCK_DEFAULT_COLOUR)
}

/// The tint-file labels behind the four tint block vectors `ApplyTattooTintParameters` (0x006AB170) reads, in the order it writes
/// them: the block's +0x4C, +0x5C, +0x6C and +0x3C, which `TintFile::Load` (0x00749600) fills from 0x36B0, 0x36B1, 0x36B2 and
/// 0x36B6 (0x00749709, 0x0074973C, 0x0074976F, 0x007497AA).
pub const TATTOO_TINT_LABELS: [u32; 4] = [14000, 14001, 14002, 14006];

/// `ApplyTattooTintParameters` (0x006AB170): the face part's `mml_vTattooParameters` takes the tint block's +0x4C, +0x5C, +0x6C
/// and +0x3C as its elements 1, 2, 3 and 4, each copied whole (`VectorUA4f::VectorUA4f` 0x00933D70), and each only where the
/// array already holds that element (0x006AB21B to 0x006AB269: the count against 1 to 4); a part without the parameter, or with
/// it empty, is left as it is (0x006AB204, 0x006AB20B), and element 0, the channels' intensities, is never touched. `block` is
/// the block's four vectors in that order (the file's [`TATTOO_TINT_LABELS`]; [`TINT_BLOCK_DEFAULT_COLOUR`] each where the slot
/// names no file).
pub fn apply_tattoo_tint_parameters(parameters: &mut [[f32; 4]], block: [[f32; 4]; 4]) {
    for (element, colour) in parameters.iter_mut().skip(1).zip(block) {
        *element = colour;
    }
}

/// The tint-file labels behind the four tint block values `CopyTintBlockToTintMaskColors` (0x006AB2A0) reads, in the order it
/// writes them: the alpha of the block's +0x1C and +0x2C (its floats at +0x28 and +0x38) and its +0x3C and +0x7C, which
/// `TintFile::Load` (0x00749600) fills from 0x36B8, 0x36B9, 0x36B6 and 0x36B7 (0x007496B9, 0x007496DE, 0x007497AA, 0x00749877):
/// the opacities and the tint mask's alpha channel's diffuse and specular colours, the skin's.
pub const TINT_MASK_SKIN_LABELS: [u32; 4] = [14008, 14009, 14006, 14007];

/// `CopyTintBlockToTintMaskColors` (0x006AB2A0): a part's `mml_vTintMaskColours` takes a tint block's skin, the tint mask's alpha
/// channel: element 0's alpha the block's float at +0x28 (0x006AB2C0), element 1's its float at +0x38 (0x006AB2E1), and elements 8
/// and 9 its +0x3C and +0x7C copied whole (`VectorUA4f::VectorUA4f` 0x00933D70 at 0x006AB336, 0x006AB35F); each only where the
/// array already holds that element (the count against 0, 1, 8 and 9: 0x006AB2BC, 0x006AB2D9, 0x006AB30C, 0x006AB33B), and an
/// array the part lacks is left as it is (0x006AB2AB). The rest of the array, the red, green and blue channels' colours and the
/// opacities' other components, is the part's own. `block` is the four values in that order, each the whole vector of the file's
/// label ([`TINT_MASK_SKIN_LABELS`]), of which the first two give their alpha alone. `CCCreature::CopyNeckTintToBody` (0x006B7400)
/// calls it for the head morph's skin on the chest's, gloves' and boots' nodes ([`takes_morph_skin`]).
pub fn copy_tint_block_to_tint_mask_colors(colours: &mut [[f32; 4]], block: [[f32; 4]; 4]) {
    let [diffuse_opacity, specular_opacity, alpha_diffuse, alpha_specular] = block;
    if let Some(element) = colours.get_mut(0) {
        element[3] = diffuse_opacity[3];
    }
    if let Some(element) = colours.get_mut(1) {
        element[3] = specular_opacity[3];
    }
    if let Some(element) = colours.get_mut(8) {
        *element = alpha_diffuse;
    }
    if let Some(element) = colours.get_mut(9) {
        *element = alpha_specular;
    }
}

/// The mesh nodes a model's chest slot is drawn by, in the order the exe tries them: `<chest>` is the first of these the model has
/// (`s_chestNodeNames`, three 28-byte names; ApplyMaterialOverrides 0x00A5DEC0, RemoveEquipmentPart, MML 0x006B7400).
pub const CHEST_NODES: [&str; 3] = ["ArmorM1", "RobeM1", "ClothesM1"];

/// The mesh node an appearance slot's tint block names (CAppearance::EquipmentPartName 0x00748120's table 0xC36D18: 0 `<chest>`, 1
/// GlovesM1, 2 BootsM1, 5 HelmetM1, 6 CloakM1), resolved against the model: a block names one mesh and ApplyMaterialOverrides
/// (0x00A5DEC0) tints that mesh alone, the chest's being the first of [`CHEST_NODES`] the model has. `None` where the slot names no
/// mesh or the model has none of its candidates (the exe tints nothing then).
pub fn tinted_node(slot: usize, has_node: impl Fn(&str) -> bool) -> Option<&'static str> {
    match slot {
        0 => CHEST_NODES.into_iter().find(|n| has_node(n)),
        1 => Some("GlovesM1").filter(|n| has_node(n)),
        2 => Some("BootsM1").filter(|n| has_node(n)),
        5 => Some(HELMET_NODE).filter(|n| has_node(n)),
        6 => Some("CloakM1").filter(|n| has_node(n)),
        _ => None,
    }
}

/// The slots of an appearance that carry an item's looks (`CAppearance::SetSlotHeraldry` 0x00747D90 and `SetSlotMaterialType`
/// 0x00747DD0 test `slot < 7`).
pub const APPEARANCE_SLOTS: usize = 7;

/// The "no slot" answer of `SlotOfInventorySlot` (0x007480D0, its default case) and `MaskToSlot` (0x00A66490): 0xFF.
pub const NO_SLOT: u8 = 0xFF;

/// The heraldry byte `ClearInventorySlot` writes (0x007489C0, `SetSlotHeraldry(slot, 0xFF)`).
pub const CLEARED_HERALDRY: u8 = 0xFF;

/// The heraldry byte of a slot nothing has written: what `LoadFromStruct` (0x0074A890) gives the list before it reads it
/// (`slotHeraldry = 0xFFFFFFFF`, +0x13F = 0xFFFF, +0x141 = 0xFF).
pub const UNSET_HERALDRY: u8 = UNSET_HERALDRY_WORD as u8;

/// The word `LoadFromStruct` (0x0074A890) writes as `slotHeraldry` before reading the list.
const UNSET_HERALDRY_WORD: u32 = 0xFFFF_FFFF;

/// The head-morph name `CAppearance::SaveToStruct` (0x00748E90) does not write (the wide string at 0x00B1BB38, pushed at
/// 0x00748FEB): the name `GUIPaperdoll::CommitHeadMorph` (0x00803000) gives the morph file it puts in the save's own
/// field for the hero (SavegamePlayerMorph 16950), which is not a resource to load by name.
pub const UNSAVED_MORPH_NAME: &str = "Head_Morph";

/// `CAppearance::SetMorphName` (0x00747BA0): the name an appearance keeps for its head morph (+0x1C8) is the one given,
/// cut before its first '.' where that is past the first character (`std::wstring::find('.', 0)` at 0x00747BD7, `JG`
/// at 0x00747BDE, `ECString::Left` at 0x00747BEC), so a template's `dm_camp_bodahn.mor` is kept as `dm_camp_bodahn`.
/// The template's read (`CAppearance::ReadFromGff3` 0x00748AE0, its HeadMorph at 0x00748CB9), a save's
/// (`LoadFromStruct` 0x0074A890) and the head's reset (`ResetHead` 0x0074BA60, with "") all store through it.
pub fn set_morph_name(name: &str) -> &str {
    match name.find('.') {
        Some(dot) if dot > 0 => &name[..dot],
        _ => name,
    }
}

/// The head-morph name `CAppearance::SaveToStruct` (0x00748E90) writes (GFF4 0x3FC8, 0x00748FD5 to 0x00749003): the
/// appearance's (+0x1C8), none where it is [`UNSAVED_MORPH_NAME`] exactly, in that case (0x004C0E80 at 0x00748FF2 is
/// `std::wstring::compare` over the whole of both, answering whether they differ), which leaves the field as the
/// save's making left it.
pub fn saved_morph_name(name: &str) -> Option<&str> {
    (name != UNSAVED_MORPH_NAME).then_some(name)
}

/// The material `ClearInventorySlot` writes (0x007489C0, `SetSlotMaterialType(slot, -1)`).
pub const CLEARED_MATERIAL: i32 = -1;

/// The cases of `SlotOfInventorySlot`'s switch (the jump at 0x007480D9, 0x007480D0), as (inventory slot, appearance slot): the main hand 0 to 3, the off
/// hand and the ranged ammunition 1 and 2 to 4, the chest 4 to 0, the head 5 to 5, the boots 6 to 2, the gloves 7 to 1 and the
/// cloak 8 to 6; any other inventory slot has none.
const APPEARANCE_SLOT_OF: [(i32, u8); 8] = [(0, 3), (1, 4), (2, 4), (4, 0), (5, 5), (6, 2), (7, 1), (8, 6)];

/// `CAppearance::SlotOfInventorySlot` (0x007480D0): the appearance slot an inventory slot is drawn in, [`NO_SLOT`] for none.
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

/// The per-slot values of a creature's appearance (the appearance's tint block) that its items write: the heraldry bytes
/// (+0xD3 + slot, `SetSlotHeraldry`; the list a save keeps, GFF4 0x3FC6) and the material types (+0xDC + 4 slot,
/// `SetSlotMaterialType`). A creature's template load writes a slot only through its items' equips (`SetSlotFromItem`
/// 0x00748DA0 at 0x006C1801: `LoadEquipItemList` 0x006BCC30 equips each Equip_ItemList entry); `CAppearance::ReadFromGff3` reads
/// no slot value, and `CAppearance::LoadFromCreatureTemplate` is the chargen preload's and the cutscene bind's. `None` in
/// `heraldry` where nothing has written the slot since the creature was made; a slot nothing has written holds
/// [`UNSET_MATERIAL`] in `material`.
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

/// The base item `ClearInventorySlot` writes (0x007489C0, `SetSlotBaseItem(slot, 0xFFFF)`) and `GetSlotBaseItem` answers for a slot of
/// 7 or more (0x00747CF0): none; also the value a slot holds until an equip writes it.
pub const NO_BASE_ITEM: u16 = 0xFFFF;

/// The variation `ClearInventorySlot` writes (`SetSlotVariation(slot, 0xFF)`, 0x007489C0) and `GetSlotVariation` answers for a slot of
/// 7 or more (0x00747D30). Also the value a slot holds until an equip writes it.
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
    /// The seven bytes a save writes for the heraldry list: each slot's, a slot nothing has written holding [`UNSET_HERALDRY`].
    pub fn saved_heraldry(&self) -> [u8; APPEARANCE_SLOTS] {
        self.heraldry.map(|h| h.unwrap_or(UNSET_HERALDRY))
    }

    /// `CAppearance::SetSlotHeraldry` (0x00747D90): the byte kept for a slot below 7.
    pub fn set_slot_heraldry(&mut self, slot: u8, value: u8) {
        if let Some(h) = self.heraldry.get_mut(usize::from(slot)) {
            *h = Some(value);
        }
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890), its heraldry list (GFF4 0x3FC6, 0x0074AA06 to 0x0074AA74): with the list in
    /// the save every slot is first given [`UNSET_HERALDRY`] (the stores at 0x0074AA19, 0x0074AA28 and 0x0074AA32), then each of
    /// the seven slots its byte of the list through `SetSlotHeraldry` (0x00747D90), slot `i` the list's element `i`. An empty
    /// `saved` is a save without the list: nothing is touched.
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

    /// `CAppearance::GetSlotMaterialType` (0x00747DB0): the material kept for a slot below 7, else [`NO_SLOT_MATERIAL`].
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

    /// `CAppearance::SetSlotFromItem` (0x00748DA0) for the values kept here: the item's base item (item +0x464), variation
    /// (+0x466), heraldry byte (+0x46C) and material (+0x4FC) in the appearance slot its inventory slot maps to.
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

    /// `CAppearance::ClearInventorySlot` (0x007489C0) for the values kept here: base item 0xFFFF, variation 0xFF, heraldry 0xFF and
    /// material -1.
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

/// A figure's animation scale, from its appearance's row of apr_base (CAppearance::ApplyModelScale 0x006A13C0, called at the end
/// of SetupHeadParts 0x006BFCD0, where it gets there: [`HeadPartsSetup::built`]): ModelScaleX, ModelScaleY and ModelScaleZ (0xA3977767, 0xBA8C4626, 0x91A115E5), all three or
/// none: the first column the row cannot give leaves the figure's scale as it was, (1, 1, 1) (CRules::GetFloat false). `cell`
/// reads a column of the row by name.
///
/// It is not a scale of the model. The exe hands the three to slot 0x7C of the creature's AnimBase (the call at 0x006A1444;
/// the slot is 0x00A5D330, the vftable's entry at 0x00B59618), which forwards them to slot 0x30 of the current model's
/// animatable side, `Object::SetAnimationScaleVector` 0x0054F7C0: that only stores them at the object's +0x290. No node is
/// scaled: the meshes, the nodes' rest places, the hooks, weapons and effects stay as the model's file has them, and so do
/// the walk capsule and personal space, which read other columns. What the stored vector does is [`clip_translation_scale`].
pub fn model_scale(cell: impl Fn(&str) -> Option<f32>) -> Option<[f32; 3]> {
    Some([cell("ModelScaleX")?, cell("ModelScaleY")?, cell("ModelScaleZ")?])
}

/// A figure with no animation scale stored: the object's +0x290 as its constructor leaves it (`animationScale(1.0f, 1.0f,
/// 1.0f)`, 0x0054F990's initialiser list).
pub const UNIT_ANIMATION_SCALE: [f32; 3] = [1.0, 1.0, 1.0];

/// What a clip's translation keys are multiplied by, axis by axis, on a figure whose animation scale is `figure`
/// ([`model_scale`], [`UNIT_ANIMATION_SCALE`] where none was stored), `ignore_scale` being the clip file's
/// AnimationIgnoreScale (4040, read by `ModelAnimation::Load` 0x00815FB0 into the clip's +0x2F).
///
/// `ModelAnimationTree::CollectActiveClips` (0x008149D0) gives each clip it lists, on the normal, the override and the
/// additive list alike, the object's animation scale, or (1, 1, 1) where the clip's +0x2F is 1 (the test at 0x00814AC6).
/// The vector3 sampler `SampleVector3Track` (0x00811A60) ends by multiplying the key it blended by that vector, x by x,
/// y by y, z by z (`FMUL` at 0x00811AFE, 0x00811B05 and 0x00811B10), before the clips are blended with one another. The
/// rotation, float and vector4 samplers (0x008118D0, 0x00811330, 0x00811B20) are handed the same vector and never read it.
///
/// So the scale is on the sampled key alone, a delta from the node's rest: the node goes to its rest plus the scaled key.
/// Every vector3 track the model's nodes export is one (its nodes' translations, the root's among them); a rotation is not,
/// and neither is the creature's own travel, which is the `.gad`'s gob channels read by `AnimClip::GetRootTranslation`
/// (0x00A39260) under the root motion's own scale (`ai::movement::root_motion`).
pub fn clip_translation_scale(figure: [f32; 3], ignore_scale: bool) -> [f32; 3] {
    if ignore_scale { UNIT_ANIMATION_SCALE } else { figure }
}

/// A tint block's ten colours in the order `AnimBase::SetTintMaskColors` (0x00A604A0) hands them to a mesh node's
/// `mml_vTintMaskColours`: the block's +0x1C, +0x2C, +0x4C, +0x8C, +0x5C, +0x9C, +0x6C, +0xAC, +0x3C and +0x7C (its pushes
/// from 0x00A604F3 to 0x00A60579), which `TintFile::Load` (0x00749600) fills from the labels 14008, 14009, 14000, 14003,
/// 14001, 14004, 14002, 14005, 14006 and 14007: the two opacities, then the diffuse and the specular colour of the tint
/// mask's red, green, blue and alpha channels.
pub type TintColours = [[f32; 4]; 10];

/// The block `TintBlock::TintBlock` (0x00748280) makes: (0, 0, 0, 0) at +0x1C and +0x2C, the opacities, and
/// [`TINT_BLOCK_DEFAULT_COLOUR`] in the eight colours.
pub const TINT_BLOCK_DEFAULT: TintColours = {
    let mut block = [TINT_BLOCK_DEFAULT_COLOUR; 10];
    block[TINT_DIFFUSE_OPACITY] = [0.0; 4];
    block[TINT_SPECULAR_OPACITY] = [0.0; 4];
    block
};

/// The places in [`TintColours`] of a block's +0x1C and +0x2C, the diffuse and the specular opacity.
const TINT_DIFFUSE_OPACITY: usize = 0;
const TINT_SPECULAR_OPACITY: usize = 1;
/// The places in [`TintColours`] of a block's +0x3C and +0x7C, the tint mask's alpha channel's diffuse and specular
/// colour: the skin's.
const TINT_ALPHA_DIFFUSE: usize = 8;
const TINT_ALPHA_SPECULAR: usize = 9;
/// The places in [`TintColours`] of a block's +0x4C, +0x8C, +0x5C, +0x9C, +0x6C and +0xAC: the red, green and blue
/// channels' colours.
const TINT_CHANNEL_COLOURS: std::ops::Range<usize> = 2..8;

/// `TintBlock::CopySkinColor` (0x007488F0): `dst` takes `src`'s skin, the tint mask's alpha channel: the floats at +0x28
/// and +0x38 (the opacities' alpha, 0x007488F5 and 0x00748903) and the vectors at +0x3C and +0x7C whole (0x0074890D,
/// 0x00748919). The rest of `dst` stays.
pub fn copy_skin_color(dst: &mut TintColours, src: &TintColours) {
    dst[TINT_DIFFUSE_OPACITY][3] = src[TINT_DIFFUSE_OPACITY][3];
    dst[TINT_SPECULAR_OPACITY][3] = src[TINT_SPECULAR_OPACITY][3];
    dst[TINT_ALPHA_DIFFUSE] = src[TINT_ALPHA_DIFFUSE];
    dst[TINT_ALPHA_SPECULAR] = src[TINT_ALPHA_SPECULAR];
}

/// `TintBlock::CopyOtherColors` (0x00748930): `dst` takes all of `src` that is not its skin ([`copy_skin_color`]): the
/// opacities' first three floats (+0x1C to +0x24 and +0x2C to +0x34, 0x00748935 to 0x00748962) and the red, green and
/// blue channels' six colours whole (0x00748965 to 0x007489B3).
pub fn copy_other_colors(dst: &mut TintColours, src: &TintColours) {
    for opacity in [TINT_DIFFUSE_OPACITY, TINT_SPECULAR_OPACITY] {
        dst[opacity][..3].copy_from_slice(&src[opacity][..3]);
    }
    dst[TINT_CHANNEL_COLOURS].copy_from_slice(&src[TINT_CHANNEL_COLOURS]);
}

/// The tint files `CAppearance::SetupHeadParts` (0x006BFCD0) loads, each the file's colours as `TintFile::Load`
/// (0x00749600) read them, `None` where the appearance's row names no file or the file did not load (`GetFileNameFromGdaRow`
/// 0x00748860 gives the row's cell 0xABA37EA1 of the table; `LoadFromGdaRowAndMerge` 0x007499B0 and `LoadFromGdaRow`
/// 0x007498F0 leave the block as it was for an empty name, 0x00749A27 and 0x0074994B).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HeadTintFiles {
    /// The appearance's +0x20 in table 0x58 (`LoadBodyTint` 0x00749B80).
    pub body: Option<TintColours>,
    /// The appearance's +0x1C in table 0x55 (`LoadSkinTint` 0x00749B40), a row above 0 alone (its `JLE` at 0x00749B47).
    pub skin: Option<TintColours>,
    /// The appearance's +0x30 in table 0x53 (`LoadEyeTint` 0x00749BA0).
    pub eyes: Option<TintColours>,
    /// The appearance's +0x2C in table 0x54 (`LoadHairTint` 0x00749BC0).
    pub hair: Option<TintColours>,
    /// The appearance's +0x28 in table 0x56 (`LoadTattooTint` 0x00749B60).
    pub tattoo: Option<TintColours>,
}

/// The mesh node `CAppearance::SetupHeadParts` (0x006BFCD0) gives a whole model's body tint (the wide string at
/// 0x00B106B0, pushed at 0x006BFDAE).
pub const BODY_MESH_NODE: &str = "mesh1";

/// `CAppearance::HeadPartName` (0x00748160): the mesh node of a head part, 0 to 5 (`s_headPartNames` 0x00C36DE0, filled
/// by 0x00AD20C0 from the wide strings at 0x00B1BC88, 0x00B1BC78, 0x00B1BC68, 0x00B1BC58, 0x00B1BC48 and 0x00B1BC34).
pub const HEAD_PART_NAMES: [&str; 6] = ["FaceM1", "EyesM1", "HairM1", "BeardM1", "NeckM1", "LashesM1"];

/// The head parts [`setup_head_parts`] names, their places in [`HEAD_PART_NAMES`] (the bytes pushed before each
/// `HeadPartName` call: 0, 1, 2, 3 and 5; the neck, 4, is given no tint).
const HEAD_PART_FACE: usize = 0;
const HEAD_PART_EYES: usize = 1;
/// The parts that take the hair's block: the hair, the beard and the lashes (0x006C0103, 0x006C0133 and 0x006C015D; in a
/// body of parts 0x006C032B, 0x006C035B and 0x006C0385).
const HEAD_PARTS_OF_HAIR: [usize; 3] = [2, 3, 5];

/// What `CAppearance::SetupHeadParts` (0x006BFCD0) writes on a model's mesh nodes' material instances, in call order.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct HeadPartsSetup {
    /// Each `AnimBase::SetTintMask` (0x00A5D210, the holder's slot 0x10) call that names a file: the mesh node of that
    /// name takes the file as its `mml_tTintMask` (0x00A5D27E), a model without the node taking nothing (0x00A5D255).
    pub masks: Vec<(&'static str, String)>,
    /// Each call of the holder's slot 0x18 (0x00A5D070): the mesh nodes the name stands for ([`tint_mask_colour_nodes`])
    /// take the block as their `mml_vTintMaskColours`, all ten vectors (`AnimBase::SetTintMaskColors` 0x00A604A0).
    pub colours: Vec<(&'static str, TintColours)>,
    /// For a body of parts, the block whose skin every body part's tint block takes (`ApplySkinTintToParts` 0x007494D0
    /// at 0x006C0245, [`copy_skin_color`] into each block `BodyModels` 0x0074B7E0 made) before the blocks go to the mesh
    /// nodes they name (`AnimBase::ApplyMaterialOverrides` 0x00A5DEC0, slot 0x14, at 0x006C0256). `None` for the other
    /// kinds, whose list is empty (the vector made at 0x006BFDA9 is handed over as it is, 0x006BFDEE and 0x006BFF3E).
    pub parts_skin: Option<TintColours>,
    /// Whether the function reached its tail (0x006C041B): the model is then scaled (`ApplyModelScale` 0x006A13C0,
    /// [`model_scale`]) and its head parts shown or hidden (`UpdateHeadPartVisibility` 0x006A6B90). Not where it left
    /// at 0x006BFEA5.
    pub built: bool,
}

/// `CAppearance::SetupHeadParts` (0x006BFCD0): the tints a creature's model is given once it is loaded, by its model
/// `kind` (`GetModelKind(0)` 0x007490D0, [`get_model_kind`]).
///
/// Three blocks are made first. The body's is the body tint file whole (`TintBlock::CopyColors` 0x007481A0 copies all ten
/// vectors) with the skin tint file's skin over it ([`copy_skin_color`]); the eyes' and the hair's are their files as
/// read. A file not there leaves its block as the constructor made it ([`TINT_BLOCK_DEFAULT`]).
///
/// - [`MODEL_KIND_S`] and [`MODEL_KIND_W`], one model: [`BODY_MESH_NODE`] takes the body tint mask `body_mask` (the
///   appearance's +0x10 row's cell 0xE7B466A0 of table 0x52, `GetBodyTintMaskFile` 0x00748790; empty for none) and the
///   body's block. A model without that node (`has_node`) ends the function there: the colours' call answers false for a
///   name it does not find (0x00A5D1E3, tested at 0x006BFE76), and the model is neither scaled nor are its head parts
///   shown or hidden.
/// - [`MODEL_KIND_H`], one model with a head of parts: [`BODY_MESH_NODE`] takes the mask and the body's block only where
///   the mask names a file (0x006BFF86).
/// - [`MODEL_KIND_P`], a body of parts: the body's block is the parts' skin ([`HeadPartsSetup::parts_skin`]).
/// - Any other kind is left as it is (the `JA` at 0x006BFDD5).
///
/// A head with a morph (`has_morph`, `GetHeadMorph` 0x0074A7C0 not null at 0x006BFFDC and 0x006C02A1) is `ApplyHeadMorph`'s
/// (0x006BD700) from there. One without has its parts tinted by name ([`HEAD_PART_NAMES`]): in a body of parts the face
/// takes the body's block (0x006C02F0); in a kind H it takes the tattoo mask `tattoo_mask` (the appearance's byte +0x18
/// row's cell 0xE7B466A0 of table 0x51, `GetTattooMaskFile` 0x007486C0) and a block of the tattoo tint file's other
/// colours ([`copy_other_colors`]) only where the mask names a file (0x006C0057), and is else left with its material's own.
/// In both the eyes take the eyes' block and the hair, the beard and the lashes the hair's.
///
/// Not here: the eyes' block is also kept in the appearance (+0x6C, with the byte +0x128 set, 0x006C00FE and 0x006C010F),
/// which nothing in Paragon reads; and the holder's slot 0x0C is called with 0 and an empty name (0x006BFE14, 0x006BFF64,
/// 0x006C027C), which by its arguments is `AnimBase::SetHeraldryMap` (0x00A60D50) and does nothing for an empty name
/// (0x00A60D8A).
pub fn setup_head_parts(
    kind: u32,
    has_morph: bool,
    files: &HeadTintFiles,
    body_mask: &str,
    tattoo_mask: &str,
    has_node: impl Fn(&str) -> bool,
) -> HeadPartsSetup {
    let mut body = files.body.unwrap_or(TINT_BLOCK_DEFAULT); // CALL 0x006BFD45
    if let Some(skin) = &files.skin {
        copy_skin_color(&mut body, skin); // CALL 0x006BFD54
    }
    let eyes = files.eyes.unwrap_or(TINT_BLOCK_DEFAULT); // CALL 0x006BFD8F
    let hair = files.hair.unwrap_or(TINT_BLOCK_DEFAULT); // CALL 0x006BFD9E
    let mut setup = HeadPartsSetup::default();
    match kind {
        MODEL_KIND_S | MODEL_KIND_W => {
            if !body_mask.is_empty() {
                setup.masks.push((BODY_MESH_NODE, body_mask.to_owned())); // CALL 0x006BFE55
            }
            if !has_node(BODY_MESH_NODE) {
                return setup;
            }
            setup.colours.push((BODY_MESH_NODE, body)); // CALL 0x006BFE72
        }
        MODEL_KIND_H => {
            if !body_mask.is_empty() {
                setup.masks.push((BODY_MESH_NODE, body_mask.to_owned())); // CALL 0x006BFFAF
                setup.colours.push((BODY_MESH_NODE, body)); // CALL 0x006BFFC8
            }
            if !has_morph {
                if !tattoo_mask.is_empty() {
                    let mut tattoo = TINT_BLOCK_DEFAULT;
                    if let Some(file) = &files.tattoo {
                        copy_other_colors(&mut tattoo, file); // CALL 0x006C007F
                    }
                    let face = HEAD_PART_NAMES[HEAD_PART_FACE];
                    setup.masks.push((face, tattoo_mask.to_owned())); // CALL 0x006C009B
                    setup.colours.push((face, tattoo)); // CALL 0x006C00B4
                }
                setup.colours.push((HEAD_PART_NAMES[HEAD_PART_EYES], eyes)); // CALL 0x006C00F1
                setup
                    .colours
                    .extend(HEAD_PARTS_OF_HAIR.map(|part| (HEAD_PART_NAMES[part], hair)));
            }
        }
        MODEL_KIND_P => {
            setup.parts_skin = Some(body); // CALL 0x006C0245
            if !has_morph {
                setup.colours.push((HEAD_PART_NAMES[HEAD_PART_FACE], body)); // CALL 0x006C02F0
                setup.colours.push((HEAD_PART_NAMES[HEAD_PART_EYES], eyes)); // CALL 0x006C0319
                setup
                    .colours
                    .extend(HEAD_PARTS_OF_HAIR.map(|part| (HEAD_PART_NAMES[part], hair)));
            }
        }
        _ => return setup,
    }
    setup.built = true;
    setup
}

/// The end of a mesh node's name that makes it the first of a numbered run for [`tint_mask_colour_nodes`]: the global
/// string at 0x00C4C29C, its length at 0x00C4C360. Its characters are not in the function's code; they are taken to be
/// "M1" from what the code does with the name: it cuts the name to its length less the suffix's plus one (0x00A5D100 to
/// 0x00A5D11A) and puts the number after it, which gives the head parts' nodes ([`HEAD_PART_NAMES`]) their "FaceM1",
/// "FaceM2" only for a suffix of two characters.
const NUMBERED_MESH_SUFFIX: &str = "M1";

/// The mesh nodes a name stands for when the holder's slot 0x18 (0x00A5D070) gives it a tint block's colours. A name
/// ending in [`NUMBERED_MESH_SUFFIX`] is the first of a run: the name less its last character with 1, 2, 3 and so on
/// after it (`ECString::Left` 0x004C30F0, then the number appended, 0x004C3700), each node the model has, up to the
/// first it lacks (0x00A5D141, 0x00A5D1AA). Any other name is that node alone, or none where the model lacks it
/// (0x00A5D1D1). `has_node` is whether the model has a node of that name.
pub fn tint_mask_colour_nodes(name: &str, has_node: impl Fn(&str) -> bool) -> Vec<String> {
    if !name.ends_with(NUMBERED_MESH_SUFFIX) {
        return Some(name.to_owned()).filter(|n| has_node(n)).into_iter().collect();
    }
    let stem = &name[..name.len() - 1];
    (1u32..)
        .map(|number| format!("{stem}{number}"))
        .take_while(|node| has_node(node))
        .collect()
}

/// The gender whose appearance's WeaponOffset is scaled (`CMP byte ptr [EBP + 0x14], 0x2` at 0x00A66CA0): female.
pub const WEAPON_OFFSET_SCALED_GENDER: i32 = 2;
/// What a female's appearance's WeaponOffset is multiplied by: the float at 0x00C1CF34 (`FLD` at 0x00A66CA6), 0.2 as
/// DAOLib read it (dev/CHARACTERS.md, "Where a weapon hangs"; `kFemaleOffset` in its Character.cpp).
pub const FEMALE_WEAPON_OFFSET: f32 = 0.2;
/// What the chest counts where its slot's base item has no WeaponOffset cell (nothing worn there): the float at
/// 0x00C1CF30 (`FLD` at 0x00A66CB7), 0.02 as DAOLib read it (dev/CHARACTERS.md; `kNoChestOffset`), clothing's own value.
pub const NO_CHEST_WEAPON_OFFSET: f32 = 0.02;

/// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70), the distance it pushes a weapon off the body (0x00A66C4D-0x00A66D06),
/// each argument a `WeaponOffset` cell (column 0x15A045B8), none where the row has no such cell. `node` is the boolean of
/// the node's weaponparts row (table 0x5B, `CRules::GetBool` at 0x00A66C6E): unset or missing, the push is 0 whatever the
/// rest hold (`JZ 0x00a66d0a` at 0x00A66C78). Else it is the sum of `appearance`, apr_base's at the appearance's row (0
/// without the cell; times [`FEMALE_WEAPON_OFFSET`] for gender [`WEAPON_OFFSET_SCALED_GENDER`]), `chest`, bitm_base's at
/// the chest slot's base item ([`NO_CHEST_WEAPON_OFFSET`] without the cell), and `weapon`, bitm_base's at the weapon
/// slot's base item (0 without the cell), added in the exe's order (0x00A66CFA-0x00A66D02).
pub fn weapon_offset(
    node: Option<bool>,
    gender: i32,
    appearance: Option<f32>,
    chest: Option<f32>,
    weapon: Option<f32>,
) -> f32 {
    if node != Some(true) {
        return 0.0;
    }
    let mut appearance = appearance.unwrap_or(0.0);
    if gender == WEAPON_OFFSET_SCALED_GENDER {
        appearance *= FEMALE_WEAPON_OFFSET;
    }
    chest.unwrap_or(NO_CHEST_WEAPON_OFFSET) + appearance + weapon.unwrap_or(0.0)
}

/// The push under which a weapon sits on its node itself: the float 1e-6 at 0x00B59730, which
/// `AnimBaseWield::AttachWeaponToNode` hands `Math::IsWithinTolerance` (0x004EDDE0) at 0x00A66D21.
pub const WEAPON_PUSH_TOLERANCE: f32 = 1e-6;

/// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70), the place it attaches a weapon at: the translation in the node's own
/// frame, with no rotation added (the attach's last argument 0, 0x00A66DE6). `node` is the orientation of the body's node
/// the weaponparts row names (its vtable +0x14, 0x00A66D66), none where the body has no such node: nothing is attached
/// then, with no fallback (0x00A66C47). `creature` is the creature's orientation (`AnimBase::GetOrientation` 0x00A5CD00)
/// and `push` the distance off the body ([`weapon_offset`]). A push within [`WEAPON_PUSH_TOLERANCE`] of zero, the ends included, leaves the
/// weapon on the node (0x00A66D40); otherwise the creature's +Y (`Quaternion::GetYAxis` 0x004CBD30) is turned by the
/// node's conjugate (0x004CBCB0, 0x004CB6D0) and scaled by the push (`Vector3::Scale3` 0x008D8B00).
pub fn attach_weapon_to_node(
    node: Option<crate::math::Quat>,
    creature: crate::math::Quat,
    push: f32,
) -> Option<crate::math::Vec3> {
    let node = node?;
    // Math::IsWithinTolerance(push, 0, tolerance): 0 <= push + tolerance and push - tolerance <= 0, wider than a float.
    let (p, t) = (f64::from(push), f64::from(WEAPON_PUSH_TOLERANCE));
    if 0.0 <= p + t && p - t <= 0.0 {
        return Some(crate::math::Vec3::ZERO);
    }
    Some(node.conjugate().rotate(creature.y_axis()) * push)
}

/// The model kinds `CAppearance::GetModelKind` (0x007490D0) answers by the first letter of apr_base's `ModelType`, lowered
/// (its switch from 0x00749177: `s` 1 at 0x0074918D, `w` 2 at 0x00749194, `h` 4 at 0x0074919B, `p` 8 at 0x007491A2). `s` and
/// `w` take the row's `ModelName` whole, `h` is a hybrid, `p` a humanoid built from parts (`BuildAppearanceModel` 0x006C0DE0).
pub const MODEL_KIND_S: u32 = 1;
pub const MODEL_KIND_W: u32 = 2;
pub const MODEL_KIND_H: u32 = 4;
pub const MODEL_KIND_P: u32 = 8;

/// `CAppearance::GetModelKind(original)` (0x007490D0) for the apr_base row `row` (the appearance's +0x58, or its +0x5A with
/// `original`; the caller picks the row): row 0 is [`MODEL_KIND_S`] (0x00749117) without the table being read; else the
/// row's `ModelType` (0x5D092182) lowered (`String::ToLowerAscii` 0x004C3970), its first letter's kind, and 0 for another
/// letter, an empty cell or none (0x00749148).
pub fn get_model_kind(data: &dyn crate::world::game::Data, row: i32) -> u32 {
    model_kind_of_row(row, || data.m2da_string(crate::TABLE_APPEARANCE, "ModelType", row, ""))
}

/// [`get_model_kind`] for a caller that reads apr_base itself: `model_type` gives the row's `ModelType` cell, none where
/// the table has none, and is not asked for row 0.
pub fn model_kind_of_row(row: i32, model_type: impl FnOnce() -> Option<String>) -> u32 {
    // The row is the appearance's word, tested as one at 0x00749113.
    if row as u16 == 0 {
        return MODEL_KIND_S;
    }
    let Some(model_type) = model_type() else {
        return 0;
    };
    match model_type.chars().next().map(|c| c.to_ascii_lowercase()) {
        Some('s') => MODEL_KIND_S,
        Some('w') => MODEL_KIND_W,
        Some('h') => MODEL_KIND_H,
        Some('p') => MODEL_KIND_P,
        _ => 0,
    }
}

/// `BuildAppearanceModel` (0x006C0DE0): whether a creature of model `kind` ([`get_model_kind`]) is given a head of parts.
/// Its switch on the kind (0x006C1013, the table at 0x006C12EC) asks `CAppearance::HeadModels` (0x0074B010) and lists the
/// head's eyes and lashes for the lower levels (`model_node::LOD_UNDRAWN_HEAD_SLOTS`) for [`MODEL_KIND_H`] (0x006C10E5) and
/// [`MODEL_KIND_P`] (0x006C11BD) alone; [`MODEL_KIND_S`] and [`MODEL_KIND_W`] (0x006C101A) load the row's one model and
/// nothing over it, and `SetupHeadParts` (0x006BFCD0) only tints that model's `mesh1` for them; any other kind loads nothing.
pub fn build_appearance_model_takes_head(kind: u32) -> bool {
    matches!(kind, MODEL_KIND_H | MODEL_KIND_P)
}

/// `BuildAppearanceModel` (0x006C0DE0): whether the player character without a head morph of its own takes the morph its
/// save holds (the save's player struct's SavegamePlayerMorph, field 16950 `PUSH 0x4236` at 0x006C0EBC, loaded into the
/// appearance's head morph at 0x006C0F96): only while its appearance (+0x58) is its original one (+0x5A), the two words
/// compared at 0x006C0E93, so a shape the scripts gave it (the Fade's forms) has no saved head over it. `original` is none
/// for a creature whose original row was never set apart, which is its row itself.
pub fn build_appearance_model_takes_player_morph(appearance: i32, original: Option<i32>) -> bool {
    original.is_none_or(|original| original as u16 == appearance as u16)
}

/// The first head preset of a race (1 dwarf, 2 elf, 3 human) and gender (1 male, 2 female); empty for another.
pub fn hero_preset(race: Option<i32>, gender: Option<i32>) -> String {
    let race = match race {
        Some(1) => 'd',
        Some(2) => 'e',
        Some(3) => 'h',
        _ => return String::new(),
    };
    let gender = if gender == Some(2) { 'f' } else { 'm' };
    format!("{race}{gender}_cps_p01.mop")
}

/// m2da_base's number of the tint override table.
pub const TINT_OVERRIDE: i32 = 87;
/// m2da_base's number of the material types table.
pub use crate::game::items::MATERIAL_TYPES;

/// `TintFile::LoadMaterialTypeTint` (0x00749AE0): the tint file an item's material type gives its slot, `file` being
/// a table's TintFile cell for a row. None for row 0 (0x00749AE4), else the cell of the row of materialtypes
/// ([`MATERIAL_TYPES`], pushed at 0x00749AF2), whatever its sign; none where the cell is empty
/// (`LoadFromGdaRowAndMerge` 0x007499B0 at 0x00749A17).
pub fn load_material_type_tint(row: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    (row != 0)
        .then(|| file(MATERIAL_TYPES, row))
        .flatten()
        .filter(|f| !f.is_empty())
}

/// `TintFile::LoadTintOverride` (0x00749B10): the tint file an item's tint override gives its slot, `file` being a
/// table's TintFile cell for a row. None for row 0 (0x00749B14), else the cell of the row of tint_override
/// ([`TINT_OVERRIDE`], pushed at 0x00749B22), whatever its sign; none where the cell is empty
/// (`LoadFromGdaRowAndMerge` 0x007499B0 at 0x00749A17).
pub fn load_tint_override(row: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    (row != 0)
        .then(|| file(TINT_OVERRIDE, row))
        .flatten()
        .filter(|f| !f.is_empty())
}

/// `CAppearance::LoadSlotTints` (0x00749BE0): the tint file a slot's item is coloured with. The material's
/// ([`load_material_type_tint`]) first, then the override's ([`load_tint_override`]) over it;
/// both copy all of the colours (`TintBlock::CopyColors` 0x007481A0), so the override's file, where it has one, is the
/// one used. Cailan's armour is `tint_override_kcc`'s.
pub fn load_slot_tints(material: i32, tint_override: i32, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    load_tint_override(tint_override, &file).or_else(|| load_material_type_tint(material, &file))
}

/// m2da_base's number of the heraldry table (pushed at 0x006A12E1 for `GdaStore::FindTable`).
pub const HERALDRY: i32 = 99;

/// `AnimBaseWield::ApplyHeraldry` (0x006A1290): the heraldry texture a loaded weapon's materials take as
/// `mml_tHeraldryMap`, `file` being the heraldry table's HeraldryFile cell (column hash 0x34312823, 0x006A12FF) for a row.
/// The row is the slot's heraldry byte, whatever it is (MOVZX at 0x006A12FA: no row is skipped, 0 among them); none where
/// the cell is empty, which `SetWeaponHeraldryMap` (0x00A675D0) leaves undone (its name's length tested at 0x00A6760E), so
/// the material keeps its own map. SetWeaponHeraldryMap's two other gates are not ported, for nothing fails them: its
/// slot test (0x00A675FE, the two hands' slots 3 and 4 alone) always passes, `EquipWeaponModel` 0x006A6940's two callers
/// each walking slots 3 and 4 and no other (0x006B1A10-0x006B1B86, 0x007E396C-0x007E399A), and its weapon is there
/// (0x00A67623), ApplyHeraldry being called only once the weapon's model is loaded, as here only a found model has a part.
pub fn apply_heraldry(heraldry: u8, file: impl Fn(i32, i32) -> Option<String>) -> Option<String> {
    file(HERALDRY, i32::from(heraldry)).filter(|f| !f.is_empty())
}

/// Whether a mesh node is the neck piece's: apr_base's Neck_Model (HED_DCPa, the decapitation
/// stump, its texture a gore cap and a bloodied band) is loaded with every humanoid head, and the
/// engine hides its NeckM1..NeckM9 nodes after each head build (0x006A6B90: flag 0x400 on each
/// head part's <part>M1..M9 node, the neck's set while CAppearance+0x5D is 0; lib-agent-2,
/// 2026-10-18). Decapitation (animation event 28, 0x006AAC20, which sets +0x5D and shows the stump in place of the face,
/// eyes, hair, beard, lashes and helmet, 0x006A6CA5) is [`update_head_part_visibility`].
pub fn is_stump(node: &str) -> bool {
    node.strip_prefix("NeckM")
        .or_else(|| node.strip_prefix("neckm"))
        .is_some_and(|n| matches!(n.as_bytes(), [b'1'..=b'9']))
}

/// The neck's place in [`HEAD_PART_NAMES`], the part shown when the creature is headless and hidden when it is not (the
/// compares with 4 at 0x006A6CA7 and 0x006A6CB5).
const NECK_PART: usize = 4;
/// The node number a head part's walk stops before (the loop's `CMP ESI, 0xa` at 0x006A6CE8).
const PART_NODE_LIMIT: u32 = 10;
/// The helmet's node: `FindEquipmentPartNode` (0x006A1090) for slot 5 (pushed at 0x006A6D32), `CAppearance::EquipmentPartName`
/// 0x00748120 over `s_equipmentPartNames` 0x00C36D18 (filled by 0x00AD1FF0 from the wide string at 0x00B1BBBC).
pub const HELMET_NODE: &str = "HelmetM1";

/// `CAppearance::UpdateHeadPartVisibility` (0x006A6B90): which of a model's head nodes are hidden (the node's flag 0x400) for
/// a creature `headless` or not (the appearance's byte +0x5D at 1, read at 0x006A6BF5 and compared at 0x006A6C9C).
///
/// Each head part, 0 to 5 ([`HEAD_PART_NAMES`], `CAppearance::HeadPartName` 0x00748160), names its nodes by its name cut of its
/// last character with 1 to 9 after it (`Left` 0x004C30F0 at 0x006A6C5E, the number put after it at 0x006A6C72), the walk of a
/// part ending at the first number the model lacks (0x006A6C9A). Headless, every part's nodes are hidden but the neck's, which
/// are shown (0x006A6CAE, 0x006A6CC3); not, the neck's alone are hidden (0x006A6CBC). Then the helmet ([`HELMET_NODE`]) is hidden
/// when headless and shown when not (0x006A6D4F, 0x006A6D56).
///
/// `set(node, hidden)` gives the model's node of that name the flag, answering whether the model has the node (the model's
/// lookup, its node tree's slot 0x70 at 0x006A6C94); the exe syncs the node only where its flag changed (0x006A6CCD).
pub fn update_head_part_visibility(headless: bool, mut set: impl FnMut(&str, bool) -> bool) {
    for (part, name) in HEAD_PART_NAMES.iter().enumerate() {
        let stem = &name[..name.len() - 1];
        for number in 1..PART_NODE_LIMIT {
            if !set(&format!("{stem}{number}"), (part == NECK_PART) != headless) {
                break;
            }
        }
    }
    set(HELMET_NODE, headless);
}

/// `CCCreature::OnDecapitateEvent` (0x006AAC20), the animation event 28 (`CCCreature::OnAnimationEvent` 0x006C0BF0's case
/// 0x1C): the creature's appearance is made headless (its byte +0x5D set to 1 at 0x006AAC26,
/// [`crate::game::combat::CreatureData::decapitated`]), then its model's head parts are shown or hidden by that byte
/// ([`update_head_part_visibility`], the CALL at 0x006AAC3E over the model its slot 0x60 gives); `set` is that call's, the
/// model's node lookup. The event is a creature's: an object that is not one is left alone. The exe answers true (0x006AAC46).
pub fn on_decapitate_event(
    world: &mut crate::world::World,
    creature: u32,
    set: impl FnMut(&str, bool) -> bool,
) -> bool {
    let Some(c) = world.creature_mut(creature) else {
        return true;
    };
    c.decapitated = true;
    update_head_part_visibility(c.decapitated, set);
    true
}

/// The appearance slots `CCCreature::CopyNeckTintToBody` (0x006B7400) walks, 0 to 2 (the byte's `< 3` at 0x006B750C): the chest,
/// the gloves and the boots (`CAppearance::EquipmentPartName` 0x00748120).
const NECK_TINT_SLOTS: usize = 3;

/// `CCCreature::CopyNeckTintToBody` (0x006B7400): whether a mesh node takes the head morph's skin. The exe walks the slots below
/// [`NECK_TINT_SLOTS`], finds each one's node in the model (`FindEquipmentPartNode` 0x006A1090: the chest's the first of
/// [`CHEST_NODES`] the model has, [`tinted_node`]), and copies the skin into that node's `mml_vTintMaskColours`
/// ([`copy_tint_block_to_tint_mask_colors`] 0x006AB2A0, at 0x006B747E on the instance's own array, or at 0x006B74D3 on a copy of
/// the material's, set on the instance at 0x006B74F0); a slot the model has no node for is skipped (0x006B745C), and so is a
/// material without the parameter (0x006B74AF). `has_node` is whether the model has a node of that name.
pub fn takes_morph_skin(node: &str, has_node: impl Fn(&str) -> bool) -> bool {
    (0..NECK_TINT_SLOTS).any(|slot| tinted_node(slot, &has_node).is_some_and(|n| n.eq_ignore_ascii_case(node)))
}

/// The tint slot a head part takes by its name, as lib-agent read the slots: 0 skin (the face and
/// the neck), 2 the eyes, 3 the hair.
pub fn tint_slot(part: &str) -> Option<usize> {
    if part.contains("_har_") {
        Some(3)
    } else if part.contains("_uem_") {
        Some(2)
    } else if part.contains("_uhm_") || part.contains("_uhf_") || part.contains("_hed_") {
        Some(0)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::Vec3;

    /// A heraldry table whose rows 0 to 9 name `h<row>`, row 7 an empty cell, and other tables nothing.
    fn heraldry_files(table: i32, row: i32) -> Option<String> {
        match (table, row) {
            (HERALDRY, 7) => Some(String::new()),
            (HERALDRY, 0..=9) => Some(format!("h{row}")),
            _ => None,
        }
    }

    /// 0x006A12E1: the file is read from table 99, the heraldry table, and from no other.
    #[test]
    fn apply_heraldry_0x006a1290_reads_the_heraldry_table() {
        assert_eq!(HERALDRY, 99);
        let read = std::cell::RefCell::new(Vec::new());
        let file = apply_heraldry(3, |table, row| {
            read.borrow_mut().push((table, row));
            heraldry_files(table, row)
        });
        assert_eq!(file.as_deref(), Some("h3"));
        assert_eq!(read.into_inner(), vec![(HERALDRY, 3)]);
    }

    /// 0x006A12FA: the slot's byte is the row as it stands, row 0 read as any other.
    #[test]
    fn apply_heraldry_0x006a1290_reads_row_zero() {
        assert_eq!(apply_heraldry(0, heraldry_files).as_deref(), Some("h0"));
        assert_eq!(apply_heraldry(9, heraldry_files).as_deref(), Some("h9"));
    }

    /// 0x006A12FA (MOVZX of the argument's byte): the low byte of a heraldry past a byte picks the row, as the app passes it.
    #[test]
    fn apply_heraldry_0x006a1290_takes_the_low_byte() {
        assert_eq!(apply_heraldry(0x105_i32 as u8, heraldry_files).as_deref(), Some("h5"));
        assert_eq!(
            apply_heraldry(-1_i32 as u8, |t, r| (r == 0xFF).then(|| format!("{t}:{r}"))).as_deref(),
            Some("99:255")
        );
    }

    /// 0x00A6760E: a row whose cell is empty, or a row the table lacks, sets no map, leaving the material's own.
    #[test]
    fn apply_heraldry_0x006a1290_an_empty_cell_sets_no_map() {
        assert_eq!(apply_heraldry(7, heraldry_files), None);
        assert_eq!(apply_heraldry(200, heraldry_files), None);
    }

    /// SetWeaponHeraldryMap 0x00A675D0 (0x00A6760E): a name of no length sets nothing, whichever row held it, so the
    /// weapon's materials keep their own map.
    #[test]
    fn set_weapon_heraldry_map_0x00a675d0_an_empty_name_sets_nothing() {
        for row in [0, 3, 0xFF] {
            assert_eq!(apply_heraldry(row, |_, _| Some(String::new())), None, "row {row}");
        }
    }

    /// SetWeaponHeraldryMap 0x00A675D0 (0x00A676A1: the caller's name pushed for SetTextureParameter untouched): a name
    /// of any length is the map set, as the cell holds it: its case, its extension and a lone character kept.
    #[test]
    fn set_weapon_heraldry_map_0x00a675d0_a_name_is_set_as_it_stands() {
        for name in ["Heraldry_Lion", "w_HER_001a_0d.dds", "x", " "] {
            assert_eq!(
                apply_heraldry(4, |_, _| Some(name.to_string())).as_deref(),
                Some(name),
                "{name:?}"
            );
        }
    }

    /// A quarter turn about +Z, which takes +Y to -X.
    fn quarter_z() -> crate::math::Quat {
        let s = std::f32::consts::FRAC_1_SQRT_2;
        crate::math::Quat::from_xyzw(0.0, 0.0, s, s)
    }

    fn near(a: Vec3, b: [f32; 3]) -> bool {
        a.to_array().iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-6)
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): a node whose weaponparts row has its WeaponOffset unset, or no
    /// such row, gets no push whatever the creature wears (`JZ 0x00a66d0a` at 0x00A66C78); set, it gets the sum.
    #[test]
    fn weapon_offset_0x00a66b70_is_none_unless_the_nodes_row_asks_for_it() {
        assert_eq!(weapon_offset(Some(false), 1, Some(0.5), Some(0.25), Some(0.125)), 0.0);
        assert_eq!(weapon_offset(None, 2, Some(0.5), Some(0.25), Some(0.125)), 0.0);
        assert_ne!(weapon_offset(Some(true), 1, Some(0.5), Some(0.25), Some(0.125)), 0.0);
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): the push is the appearance's WeaponOffset, the chest's base item's
    /// and the weapon's base item's added (0x00A66CFA-0x00A66D06).
    #[test]
    fn weapon_offset_0x00a66b70_sums_the_appearances_the_chests_and_the_weapons() {
        assert_eq!(weapon_offset(Some(true), 1, Some(0.5), Some(0.25), Some(0.125)), 0.875);
        assert_eq!(weapon_offset(Some(true), 1, Some(0.5), Some(-0.25), Some(-0.25)), 0.0);
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): gender 2 counts the appearance's WeaponOffset times the float at
    /// 0x00C1CF34 and the other two whole (0x00A66CA0-0x00A66CB0); any other gender counts it whole.
    #[test]
    fn weapon_offset_0x00a66b70_scales_a_females_appearance_offset_alone() {
        let scaled = 0.5 * FEMALE_WEAPON_OFFSET;
        assert_eq!(
            weapon_offset(Some(true), WEAPON_OFFSET_SCALED_GENDER, Some(0.5), Some(0.0), Some(0.0)),
            scaled
        );
        assert_eq!(
            weapon_offset(
                Some(true),
                WEAPON_OFFSET_SCALED_GENDER,
                Some(0.0),
                Some(0.25),
                Some(0.125)
            ),
            0.375
        );
        for gender in [0, 1, 3] {
            assert_eq!(
                weapon_offset(Some(true), gender, Some(0.5), Some(0.0), Some(0.0)),
                0.5,
                "{gender}"
            );
        }
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): a chest slot with no WeaponOffset cell counts the float at
    /// 0x00C1CF30 (stored at 0x00A66CC1 before the read); the appearance and the weapon without theirs count 0
    /// (0x00A66C8A, 0x00A66CDE). A chest cell of 0 is taken as 0.
    #[test]
    fn weapon_offset_0x00a66b70_counts_no_chest_as_its_default_and_the_others_as_0() {
        assert_eq!(
            weapon_offset(Some(true), 1, Some(0.0), None, Some(0.0)),
            NO_CHEST_WEAPON_OFFSET
        );
        assert_eq!(weapon_offset(Some(true), 1, None, Some(0.25), None), 0.25);
        assert_eq!(weapon_offset(Some(true), 1, Some(0.0), Some(0.0), Some(0.0)), 0.0);
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): a body without the node the row names attaches nothing, whatever the
    /// push (`JZ 0x00a66e24` at 0x00A66C47, answering false at 0x00A66E3B), with no fallback place.
    #[test]
    fn attach_weapon_to_node_0x00a66b70_attaches_nothing_without_the_node() {
        let turn = crate::math::Quat::IDENTITY;
        assert_eq!(attach_weapon_to_node(None, turn, 0.0), None);
        assert_eq!(attach_weapon_to_node(None, turn, 0.05), None);
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): a push left at 0 (a node whose weaponparts row has no
    /// WeaponOffset, `JZ 0x00a66d0a` at 0x00A66C78) attaches the weapon on the node itself, whatever the node's turn.
    #[test]
    fn attach_weapon_to_node_0x00a66b70_puts_a_weapon_with_no_push_on_the_node() {
        let at = attach_weapon_to_node(Some(quarter_z()), crate::math::Quat::IDENTITY, 0.0);
        assert_eq!(at, Some(Vec3::ZERO));
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): a push within the tolerance of zero, the ends included
    /// (`Math::IsWithinTolerance` 0x004EDDE0, `JNZ 0x00a66dd0` at 0x00A66D40), is no push; one past it is taken whole.
    #[test]
    fn attach_weapon_to_node_0x00a66b70_takes_a_push_within_the_tolerance_as_none() {
        let turn = crate::math::Quat::IDENTITY;
        for push in [
            WEAPON_PUSH_TOLERANCE,
            -WEAPON_PUSH_TOLERANCE,
            WEAPON_PUSH_TOLERANCE / 2.0,
        ] {
            assert_eq!(
                attach_weapon_to_node(Some(turn), turn, push),
                Some(Vec3::ZERO),
                "{push}"
            );
        }
        let past = WEAPON_PUSH_TOLERANCE * 2.0;
        assert_eq!(
            attach_weapon_to_node(Some(turn), turn, past),
            Some(Vec3::new(0.0, past, 0.0))
        );
        assert_eq!(
            attach_weapon_to_node(Some(turn), turn, -past),
            Some(Vec3::new(0.0, -past, 0.0))
        );
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): the translation is the creature's +Y scaled by the push
    /// (`Vector3::Scale3` at 0x00A66DAE), where neither the node nor the creature is turned.
    #[test]
    fn attach_weapon_to_node_0x00a66b70_pushes_along_the_creatures_y_by_the_sum() {
        let turn = crate::math::Quat::IDENTITY;
        let at = attach_weapon_to_node(Some(turn), turn, 0.05).unwrap();
        assert!(near(at, [0.0, 0.05, 0.0]), "{at:?}");
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): the push is given in the node's own frame, the creature's +Y turned
    /// by the node's conjugate (0x00A66D95, 0x00A66DA0): on a node a quarter turn about +Z, whose +X lies along the
    /// creature's +Y, it is along the node's +X.
    #[test]
    fn attach_weapon_to_node_0x00a66b70_gives_the_push_in_the_nodes_frame() {
        let at = attach_weapon_to_node(Some(quarter_z()), crate::math::Quat::IDENTITY, 0.05).unwrap();
        assert!(near(at, [0.05, 0.0, 0.0]), "{at:?}");
    }

    /// `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): the axis is the creature's own +Y (`AnimBase::GetOrientation`
    /// 0x00A5CD00 into `GetYAxis` at 0x00A66D86), not the world's: a creature and its node turned alike push along the
    /// node's +Y, and a turned creature's push on an unturned node is along the node's -X.
    #[test]
    fn attach_weapon_to_node_0x00a66b70_pushes_along_the_creatures_own_y() {
        let at = attach_weapon_to_node(Some(quarter_z()), quarter_z(), 0.05).unwrap();
        assert!(near(at, [0.0, 0.05, 0.0]), "{at:?}");
        let at = attach_weapon_to_node(Some(crate::math::Quat::IDENTITY), quarter_z(), 0.05).unwrap();
        assert!(near(at, [-0.05, 0.0, 0.0]), "{at:?}");
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): with the heraldry list in the save, slot `i` takes element `i` through
    /// `SetSlotHeraldry` (0x0074AA62), over what was written there.
    #[test]
    fn load_from_struct_0x0074a890_gives_each_slot_its_list_byte() {
        let mut looks = SlotLooks::default();
        looks.set_slot_heraldry(2, 40);
        looks.load_from_struct(&[10, 11, 12, 13, 14, 15, 16]);
        assert_eq!(looks.heraldry, [10, 11, 12, 13, 14, 15, 16].map(Some));
        assert_eq!(looks.saved_heraldry(), [10, 11, 12, 13, 14, 15, 16]);
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): a saved byte of [`UNSET_HERALDRY`] makes the slot read as one nothing wrote,
    /// as the reset to 0xFF before the list (0x0074AA19 to 0x0074AA32) leaves it.
    #[test]
    fn load_from_struct_0x0074a890_unset_bytes_save_back_as_unset() {
        let mut looks = SlotLooks::default();
        looks.set_slot_heraldry(5, 3);
        looks.load_from_struct(&[UNSET_HERALDRY; APPEARANCE_SLOTS]);
        assert_eq!(looks.saved_heraldry(), [UNSET_HERALDRY; APPEARANCE_SLOTS]);
    }

    /// `CAppearance::LoadFromStruct` (0x0074A890): a save without the list (`HasField` false, 0x0074AA14) touches no slot.
    #[test]
    fn load_from_struct_0x0074a890_no_list_leaves_the_slots() {
        let mut looks = SlotLooks::default();
        looks.set_slot_heraldry(1, 8);
        let before = looks;
        looks.load_from_struct(&[]);
        assert_eq!(looks, before);
    }

    /// A part's tint mask colours, element i all i, and a block whose four vectors are 100, 200, 300 and 400 plus their
    /// component, so every value says where it came from.
    fn skin_case() -> ([[f32; 4]; 10], [[f32; 4]; 4]) {
        let colours = std::array::from_fn(|i| [i as f32; 4]);
        let block = std::array::from_fn(|v| std::array::from_fn(|c| (100 * (v + 1) + c) as f32));
        (colours, block)
    }

    /// 0x006AB2C0: element 0's alpha takes the block's +0x28, the diffuse opacity's (label 14008) fourth component; its x, y
    /// and z stay the part's.
    #[test]
    fn copy_tint_block_sets_element_zeros_alpha_to_the_diffuse_opacitys() {
        let (mut colours, block) = skin_case();
        copy_tint_block_to_tint_mask_colors(&mut colours, block);
        assert_eq!(colours[0], [0.0, 0.0, 0.0, 103.0]);
        assert_eq!(TINT_MASK_SKIN_LABELS[0], 14008);
    }

    /// 0x006AB2E1: element 1's alpha takes the block's +0x38, the specular opacity's (label 14009) fourth component.
    #[test]
    fn copy_tint_block_sets_element_ones_alpha_to_the_specular_opacitys() {
        let (mut colours, block) = skin_case();
        copy_tint_block_to_tint_mask_colors(&mut colours, block);
        assert_eq!(colours[1], [1.0, 1.0, 1.0, 203.0]);
        assert_eq!(TINT_MASK_SKIN_LABELS[1], 14009);
    }

    /// 0x006AB336: element 8 is the block's +0x3C whole, the alpha channel's diffuse colour (label 14006).
    #[test]
    fn copy_tint_block_copies_the_alpha_diffuse_into_element_eight() {
        let (mut colours, block) = skin_case();
        copy_tint_block_to_tint_mask_colors(&mut colours, block);
        assert_eq!(colours[8], block[2]);
        assert_eq!(TINT_MASK_SKIN_LABELS[2], 14006);
    }

    /// 0x006AB35F: element 9 is the block's +0x7C whole, the alpha channel's specular colour (label 14007).
    #[test]
    fn copy_tint_block_copies_the_alpha_specular_into_element_nine() {
        let (mut colours, block) = skin_case();
        copy_tint_block_to_tint_mask_colors(&mut colours, block);
        assert_eq!(colours[9], block[3]);
        assert_eq!(TINT_MASK_SKIN_LABELS[3], 14007);
    }

    /// The red, green and blue channels' colours, elements 2 to 7, are never written.
    #[test]
    fn copy_tint_block_leaves_the_colour_channels_the_parts() {
        let (mut colours, block) = skin_case();
        let before = colours;
        copy_tint_block_to_tint_mask_colors(&mut colours, block);
        assert_eq!(colours[2..8], before[2..8]);
    }

    /// The count against 0, 1, 8 and 9 (0x006AB2BC, 0x006AB2D9, 0x006AB30C, 0x006AB33B): an array of eight takes the
    /// opacities' alphas alone and stays eight long; one of nine takes element 8 too but not 9.
    #[test]
    fn copy_tint_block_writes_only_the_elements_the_array_holds() {
        let (full, block) = skin_case();
        let mut eight = full[..8].to_vec();
        copy_tint_block_to_tint_mask_colors(&mut eight, block);
        assert_eq!(eight.len(), 8);
        assert_eq!(eight[0], [0.0, 0.0, 0.0, 103.0]);
        assert_eq!(eight[1], [1.0, 1.0, 1.0, 203.0]);
        assert_eq!(eight[2..], full[2..8]);
        let mut nine = full[..9].to_vec();
        copy_tint_block_to_tint_mask_colors(&mut nine, block);
        assert_eq!(nine.len(), 9);
        assert_eq!(nine[8], block[2]);
        let mut one = full[..1].to_vec();
        copy_tint_block_to_tint_mask_colors(&mut one, block);
        assert_eq!(one, vec![[0.0, 0.0, 0.0, 103.0]]);
    }

    /// ApplySkinTintToParts (0x007494D0) copies the one skin block into every part's block in turn (0x00749510 to
    /// 0x0074955E, TintBlock::CopySkinColor 0x007488F0): every part ends up with the same skin values while keeping its
    /// own colours, and what one part held never reaches another.
    #[test]
    fn apply_skin_tint_to_parts_gives_every_part_the_same_skin_over_its_own_colours() {
        let (_, block) = skin_case();
        let mut parts: Vec<[[f32; 4]; 10]> = (0..3)
            .map(|p| std::array::from_fn(|i| [(10 * p + i) as f32; 4]))
            .collect();
        let before = parts.clone();
        for part in &mut parts {
            copy_tint_block_to_tint_mask_colors(part, block);
        }
        for (part, own) in parts.iter().zip(&before) {
            assert_eq!(part[0], [own[0][0], own[0][1], own[0][2], block[0][3]]);
            assert_eq!(part[1], [own[1][0], own[1][1], own[1][2], block[1][3]]);
            assert_eq!(part[2..8], own[2..8]);
            assert_eq!(part[8], block[2]);
            assert_eq!(part[9], block[3]);
        }
    }

    /// 0x006AB2AB: a part without the array, or with it empty, is left as it is.
    #[test]
    fn copy_tint_block_leaves_an_empty_array_empty() {
        let (_, block) = skin_case();
        let mut none: Vec<[f32; 4]> = Vec::new();
        copy_tint_block_to_tint_mask_colors(&mut none, block);
        assert!(none.is_empty());
    }

    /// A model's node lookup over a list of names, whatever their case.
    fn model(names: &'static [&'static str]) -> impl Fn(&str) -> bool {
        move |n: &str| names.iter().any(|x| x.eq_ignore_ascii_case(n))
    }

    /// Slot 0 through FindEquipmentPartNode (0x006A1090 from 0x006B7450): the chest takes the skin on the first of ArmorM1,
    /// RobeM1 and ClothesM1 the model has, and no other chest node.
    #[test]
    fn the_morph_skin_goes_to_the_first_chest_node_alone() {
        let has = model(&["ClothesM1", "RobeM1", "ArmorM1"]);
        assert!(takes_morph_skin(CHEST_NODES[0], &has));
        assert!(!takes_morph_skin(CHEST_NODES[1], &has));
        assert!(!takes_morph_skin(CHEST_NODES[2], &has));
        let has = model(&["ClothesM1", "RobeM1"]);
        assert!(takes_morph_skin("RobeM1", &has));
        assert!(!takes_morph_skin("ClothesM1", &has));
        let has = model(&["ClothesM1"]);
        assert!(takes_morph_skin("ClothesM1", &has));
    }

    /// Slots 1 and 2 (the loop to < 3, 0x006B750C): GlovesM1 and BootsM1 take the skin where the model has them.
    #[test]
    fn the_morph_skin_goes_to_the_gloves_and_boots() {
        let has = model(&["ArmorM1", "GlovesM1", "BootsM1"]);
        assert!(takes_morph_skin("GlovesM1", &has));
        assert!(takes_morph_skin("BootsM1", &has));
    }

    /// The walk stops at slot 3 (0x006B750C): the helmet, the cloak and the head's parts keep their own tint mask.
    #[test]
    fn no_node_past_the_boots_takes_the_morph_skin() {
        let has = model(&["ArmorM1", "HelmetM1", "CloakM1", "FaceM1", "HairM1", "NeckM1", "EyesM1"]);
        for node in ["HelmetM1", "CloakM1", "FaceM1", "HairM1", "NeckM1", "EyesM1"] {
            assert!(!takes_morph_skin(node, &has), "{node}");
        }
    }

    /// 0x006B745C: a slot whose node the model lacks is skipped and the walk goes on, so boots still take it with no chest
    /// and no gloves.
    #[test]
    fn a_missing_slot_does_not_stop_the_walk() {
        let has = model(&["BootsM1", "HelmetM1"]);
        assert!(takes_morph_skin("BootsM1", &has));
        assert!(!takes_morph_skin("GlovesM1", &has));
        assert!(!takes_morph_skin("ArmorM1", &has));
    }

    /// A model with none of the nodes has no node take the skin, even one asked for by a chest name.
    #[test]
    fn a_model_without_the_nodes_takes_no_morph_skin() {
        let has = model(&[]);
        for node in CHEST_NODES.into_iter().chain(["GlovesM1", "BootsM1"]) {
            assert!(!takes_morph_skin(node, &has), "{node}");
        }
    }

    /// The model's node lookup ignores case: a node written in lower case is the slot's node.
    #[test]
    fn the_morph_skin_node_matches_whatever_its_case() {
        let has = model(&["armorm1", "GLOVESM1"]);
        assert!(takes_morph_skin("ArmorM1", &has));
        assert!(takes_morph_skin("armorm1", &has));
        assert!(takes_morph_skin("glovesm1", &has));
    }

    /// 0x006B747E and 0x006B74D3: the skin goes into the instance's own array where it has one, and into a copy of the
    /// material's otherwise. Either way it is the same copy, and each array keeps its own values outside the skin.
    #[test]
    fn the_morph_skin_goes_into_whichever_array_the_node_holds() {
        let (own, block) = skin_case();
        let material: [[f32; 4]; 10] = std::array::from_fn(|i| [(i + 50) as f32; 4]);
        let mut instance = own;
        copy_tint_block_to_tint_mask_colors(&mut instance, block);
        let mut copied = material;
        copy_tint_block_to_tint_mask_colors(&mut copied, block);
        for colours in [instance, copied] {
            assert_eq!(colours[0][3], block[0][3]);
            assert_eq!(colours[1][3], block[1][3]);
            assert_eq!(colours[8], block[2]);
            assert_eq!(colours[9], block[3]);
        }
        assert_eq!(instance[2..8], own[2..8]);
        assert_eq!(copied[2..8], material[2..8]);
        assert_eq!(copied[0][..3], material[0][..3]);
    }

    /// RebuildAppearanceFromEquipment (0x006C1BF0) sets the look again (SetAppearance 0x006C1400) only where IsDifferentFrom
    /// (0x00747EF0 at 0x006C1D52) finds it changed: a creature released from a cut that took its helmet off is drawn again
    /// only if it wears a helmet; a bareheaded one, or one the cut kept everything on, is not.
    #[test]
    fn a_release_redraws_only_a_look_that_changes() {
        let helmet_off = Some(0x37);
        let everything = Some(0xFF);
        assert!(wears_otherwise([4, 5], None, helmet_off), "the helmet comes back");
        assert!(!wears_otherwise([4, 6], None, helmet_off), "bareheaded: the same look");
        assert!(
            !wears_otherwise([0, 4, 5], None, everything),
            "the cut took nothing off"
        );
        assert!(!wears_otherwise([], None, helmet_off), "nothing worn");
    }

    /// `Actor::Bind` 0x007E36B0 (0x007E3C07..0x007E3C4F): the mapped creature's look, copied and cleared of the slots the
    /// actor's inventory byte does not keep (ClearUnmaskedSlots 0x007CD1C0 at 0x007E3C29), is set on it (SetAppearance
    /// 0x006C1400) only where it differs from what it wears (IsDifferentFrom 0x00747EF0): a byte that keeps every worn slot
    /// changes nothing; one that takes the worn helmet off does.
    #[test]
    fn actor_bind_0x007e36b0_sets_the_look_only_where_the_cut_changes_it() {
        let worn = [0, 4, 5];
        assert!(!wears_otherwise(worn, Some(0x3F), None), "every slot kept");
        assert!(wears_otherwise(worn, Some(0x3F & !0x08), None), "the head taken off");
        assert!(
            !wears_otherwise([0, 4], Some(0x3F & !0x08), None),
            "no helmet worn to take off"
        );
    }

    /// IsDifferentFrom (0x00747EF0) compares the appearance's seven slots alone: an inventory slot with none
    /// (SlotOfInventorySlot 0x007480D0 answers NO_SLOT: 3, and past the cloak) never makes two looks differ, and the cloak (8),
    /// which no cut's inventory byte takes off (ClearUnmaskedSlots 0x007CD1C0), is the same under any two.
    #[test]
    fn a_slot_the_appearance_lacks_or_the_cloak_never_differs() {
        for slot in [3, 9, 10] {
            assert_eq!(slot_of_inventory_slot(slot), NO_SLOT, "{slot}");
        }
        assert!(
            !wears_otherwise([3, 8, 9, 10], None, Some(0)),
            "a cut taking everything off"
        );
        assert!(!wears_otherwise([3, 8, 9, 10], Some(0x01), Some(0x3E)));
    }

    /// The offhand (1) and the ranged ammunition (2) share appearance slot 4 (SlotOfInventorySlot 0x007480D0) and the cut's bit
    /// 0x02: either worn makes the looks differ where one byte keeps it and the other does not.
    #[test]
    fn the_offhand_and_the_ammunition_differ_on_one_bit() {
        assert_eq!(slot_of_inventory_slot(1), slot_of_inventory_slot(2));
        for slot in [1, 2] {
            assert!(wears_otherwise([slot], None, Some(0xFF & !0x02)), "{slot}");
            assert!(wears_otherwise([slot], Some(0x02), Some(0x01)), "{slot}");
            assert!(!wears_otherwise([slot], Some(0x02), Some(0x03)), "{slot}");
        }
    }

    /// Each of the main hand (bit 0x01), chest (0x04), head (0x08), boots (0x10) and gloves (0x20) is told apart by its own bit
    /// (ClearUnmaskedSlots 0x007CD1C0): a worn slot differs where its bit differs between the two bytes, and not where another
    /// slot's bit does.
    #[test]
    fn each_worn_slot_differs_on_its_own_bit() {
        for (slot, bit) in [(0, 0x01), (4, 0x04), (5, 0x08), (6, 0x10), (7, 0x20)] {
            assert!(wears_otherwise([slot], Some(bit), Some(0)), "{slot}");
            assert!(wears_otherwise([slot], Some(0x3F & !bit), Some(0x3F)), "{slot}");
            assert!(
                !wears_otherwise([slot], Some(0x3F & !bit), Some(0)),
                "{slot}: other bits only"
            );
            assert!(!wears_otherwise([slot], Some(bit), None), "{slot}: kept both ways");
        }
    }

    /// `ApplyFacialHairColor` (0x006A0FA0): the mesh's g_vFacialHairColour is its block's +0x4C, which `TintFile::Load`
    /// (0x00749600) fills with the file's label 14000, copied whole (0x006A103F), alpha included.
    #[test]
    fn apply_facial_hair_color_0x006a103f_takes_the_files_colour_whole() {
        assert_eq!(
            apply_facial_hair_color(Some([0.2, 0.3, 0.4, 0.5])),
            [0.2, 0.3, 0.4, 0.5]
        );
    }

    /// A slot no file filled keeps `TintBlock::TintBlock`'s (1, 1, 1, 1) at +0x4C (0x007482EC): the mesh is coloured white,
    /// not left black.
    #[test]
    fn apply_facial_hair_color_0x00748280_an_unnamed_slot_gives_the_blocks_white() {
        assert_eq!(apply_facial_hair_color(None), TINT_BLOCK_DEFAULT_COLOUR);
        assert_eq!(TINT_BLOCK_DEFAULT_COLOUR, [1.0; 4]);
    }

    /// The block's value is the parameter's whether the material held one (overwritten, 0x006A103F) or not (added,
    /// 0x006A106F): the answer depends on the block alone, so a morph's own colour on the material never survives, even
    /// where the slot is unnamed.
    #[test]
    fn apply_facial_hair_color_0x006a106f_the_block_replaces_the_morphs_own() {
        let morph_own = [0.0, 0.0, 0.0, 0.0];
        let block = [0.7, 0.6, 0.5, 1.0];
        assert_eq!(apply_facial_hair_color(Some(block)), block);
        assert_ne!(apply_facial_hair_color(Some(block)), morph_own);
        assert_eq!(apply_facial_hair_color(None), TINT_BLOCK_DEFAULT_COLOUR);
        assert_ne!(apply_facial_hair_color(None), morph_own);
    }

    /// `CCCreature::ApplyHeadMorph` (0x006BD700) colours the face with block 10 (0x006BDAF3) and the hair with block 11
    /// (0x006BDB7C), and no other mesh.
    #[test]
    fn apply_head_morph_0x006bdaf3_the_face_takes_block_10_and_the_hair_block_11() {
        assert_eq!(FACIAL_HAIR_SLOTS, [("facem1", 10), ("hairm1", 11)]);
    }

    /// The byte of the conversations' line cuts, 55 (0x37), takes the helmet alone off, and 255 nothing; a bit clear takes that
    /// slot off, and the cloak is no bit's (0x007CD1C0).
    #[test]
    fn a_cuts_inventory_byte_keeps_its_bits_slots_on() {
        for slot in [0, 1, 2, 4, 6, 7, 8] {
            assert!(cut_keeps(55, slot), "slot {slot}");
        }
        assert!(!cut_keeps(55, 5));
        assert!((0..10).all(|slot| cut_keeps(255, slot)));
        assert!(!cut_keeps(0xFD, 1) && !cut_keeps(0xFD, 2) && cut_keeps(0xFD, 0));
        assert!((0..10).all(|slot| cut_keeps(0, slot) == matches!(slot, 3 | 8 | 9)));
    }

    /// The inventory slots 0 to 19 a cut's inventory byte takes off, in order.
    fn cleared_by(inventory: i32) -> Vec<i32> {
        (0..20).filter(|slot| !cut_keeps(inventory, *slot)).collect()
    }

    /// 0x007CD1C8: bit 0x01 clear takes the main hand (0) off and nothing else; set keeps it.
    #[test]
    fn clear_unmasked_slots_bit_one_is_the_main_hand() {
        assert_eq!(cleared_by(0x3E), vec![0]);
        assert!(cut_keeps(0x01, 0));
    }

    /// 0x007CD1DC: bit 0x02 governs the off hand (1) and the ranged ammunition (2) together.
    #[test]
    fn clear_unmasked_slots_bit_two_is_the_off_hand_and_the_ammunition() {
        assert_eq!(cleared_by(0x3D), vec![1, 2]);
        assert!(cut_keeps(0x02, 1) && cut_keeps(0x02, 2));
    }

    /// 0x007CD1FB to 0x007CD23E: 0x04 the chest (4), 0x08 the head (5), 0x10 the boots (6), 0x20 the gloves (7), each alone.
    #[test]
    fn clear_unmasked_slots_each_armour_bit_governs_its_slot_alone() {
        for (bit, slot) in [(0x04, 4), (0x08, 5), (0x10, 6), (0x20, 7)] {
            assert_eq!(cleared_by(0x3F & !bit), vec![slot], "bit {bit:#x}");
            assert!(cut_keeps(bit, slot), "bit {bit:#x}");
        }
    }

    /// No test of the byte reaches inventory slot 3, the cloak (8) or any past it (the dog's 18 and 19 among them): they stay
    /// whatever it holds.
    #[test]
    fn clear_unmasked_slots_never_clears_slot_three_the_cloak_or_beyond() {
        for inventory in [0, 0x15, 0x2A, 0x3F] {
            for slot in [3, 8, 9, 15, 18, 19] {
                assert!(cut_keeps(inventory, slot), "{inventory:#x}: {slot}");
            }
        }
    }

    /// Only bits 0x01 to 0x20 are tested: the bits above them change nothing.
    #[test]
    fn clear_unmasked_slots_ignores_the_bits_above_0x20() {
        for inventory in [0, 0x08, 0x37, 0x3F] {
            assert_eq!(cleared_by(inventory | 0xC0), cleared_by(inventory), "{inventory:#x}");
        }
    }

    /// A byte of 0 clears slots 0, 1, 2, 4, 5, 6 and 7 alone; 0x3F, and so 0xFF, clears nothing.
    #[test]
    fn clear_unmasked_slots_zero_clears_every_maskable_slot_and_all_bits_none() {
        assert_eq!(cleared_by(0), vec![0, 1, 2, 4, 5, 6, 7]);
        assert!(cleared_by(0x3F).is_empty());
        assert!(cleared_by(0xFF).is_empty());
    }

    /// A chest block tints the first of ArmorM1, RobeM1 and ClothesM1 the model has, and a named piece only its own mesh.
    #[test]
    fn a_tint_block_names_one_mesh() {
        let has = |names: &'static [&'static str]| move |n: &str| names.contains(&n);
        assert_eq!(tinted_node(0, has(&["RobeM1", "ClothesM1"])), Some("RobeM1"));
        assert_eq!(tinted_node(0, has(&["ClothesM1", "ArmorM1"])), Some("ArmorM1"));
        assert_eq!(tinted_node(0, has(&["GlovesM1"])), None);
        assert_eq!(tinted_node(1, has(&["ArmorM1", "GlovesM1"])), Some("GlovesM1"));
        assert_eq!(tinted_node(2, has(&["GlovesM1"])), None);
        assert_eq!(tinted_node(3, has(&["GlovesM1"])), None);
    }

    /// Every equipment node a model can have, for the tests of FindEquipmentPartNode (0x006A1090).
    const EVERY_PART: [&str; 7] = [
        "ArmorM1",
        "RobeM1",
        "ClothesM1",
        "GlovesM1",
        "BootsM1",
        "HelmetM1",
        "CloakM1",
    ];

    /// With no model, or a model with no nodes, no slot finds a node (0x006A10D7, 0x006A10E2).
    #[test]
    fn find_equipment_part_node_without_nodes_finds_none() {
        for slot in 0..10 {
            assert_eq!(tinted_node(slot, |_| false), None, "slot {slot}");
        }
    }

    /// `<chest>` is the first of the chest nodes the model has, tried in table order, and the walk stops at the first it finds
    /// (0x006A1110..0x006A1132).
    #[test]
    fn find_equipment_part_node_chest_is_the_first_chest_node_the_model_has() {
        assert_eq!(tinted_node(0, |_| true), Some(CHEST_NODES[0]));
        for (i, chest) in CHEST_NODES.iter().enumerate() {
            let asked = std::cell::RefCell::new(Vec::new());
            let found = tinted_node(0, |n| {
                asked.borrow_mut().push(n.to_owned());
                CHEST_NODES[i..].contains(&n)
            });
            assert_eq!(found, Some(*chest));
            assert_eq!(
                *asked.borrow(),
                CHEST_NODES[..=i].to_vec(),
                "tried in order, stopping at the find"
            );
        }
    }

    /// A model with none of the chest nodes finds no chest, whatever other equipment nodes it has (the loop ends after three).
    #[test]
    fn find_equipment_part_node_chest_without_chest_nodes_finds_none() {
        let others = ["GlovesM1", "BootsM1", "HelmetM1", "CloakM1"];
        assert_eq!(tinted_node(0, |n| others.contains(&n)), None);
    }

    /// A named slot finds its own node where the model has it, and none where it does not (0x006A1136..0x006A1148).
    #[test]
    fn find_equipment_part_node_named_slot_finds_its_own_node() {
        for (slot, name) in [(1, "GlovesM1"), (2, "BootsM1"), (5, "HelmetM1"), (6, "CloakM1")] {
            assert_eq!(tinted_node(slot, |n| n == name), Some(name), "slot {slot}");
            assert_eq!(
                tinted_node(slot, |n| n != name && EVERY_PART.contains(&n)),
                None,
                "slot {slot}"
            );
        }
    }

    /// Slots 3 and 4, the hands, have empty entries in EquipmentPartName's table (0xC36D18): none, whatever the model has (the
    /// length test at 0x006A10F8).
    #[test]
    fn find_equipment_part_node_hand_slots_find_none() {
        for slot in [3, 4] {
            assert_eq!(tinted_node(slot, |_| true), None, "slot {slot}");
        }
    }

    /// A slot of 7 or more, compared unsigned, gets EquipmentPartName's empty string (0x00748124, 0x0074814C): none, whatever the
    /// model has.
    #[test]
    fn find_equipment_part_node_slots_past_six_find_none() {
        for slot in [7, 8, 0x7F, 0x80, 255, 256] {
            assert_eq!(tinted_node(slot, |_| true), None, "slot {slot}");
        }
    }

    /// The node found is the one the slot names, never another the model has: gloves on a model with boots alone is none.
    #[test]
    fn find_equipment_part_node_answers_only_the_slots_name() {
        assert_eq!(tinted_node(1, |n| n == "BootsM1"), None);
        for slot in 0..7 {
            let asked = std::cell::RefCell::new(Vec::new());
            let found = tinted_node(slot, |n| {
                asked.borrow_mut().push(n.to_owned());
                EVERY_PART.contains(&n)
            });
            if let Some(found) = found {
                assert!(asked.borrow().iter().any(|a| a == found), "slot {slot}");
            }
        }
    }

    /// apr_base's ModelType by row (table 2).
    fn model_types(rows: Vec<(i32, &str)>) -> crate::test_support::TableRows {
        rows.into_iter()
            .fold(crate::test_support::TableRows::default(), |t, (row, kind)| {
                t.text(crate::TABLE_APPEARANCE, "ModelType", row, kind)
            })
    }

    /// `GetModelKind` (0x007490D0): the first letter of ModelType, lowered: s 1, w 2, h 4, p 8.
    #[test]
    fn get_model_kind_0x007490d0_maps_the_first_letter() {
        let d = model_types(vec![(1, "s"), (2, "W"), (3, "hybrid"), (4, "P"), (5, "Sx")]);
        assert_eq!(get_model_kind(&d, 1), MODEL_KIND_S);
        assert_eq!(get_model_kind(&d, 2), MODEL_KIND_W);
        assert_eq!(get_model_kind(&d, 3), MODEL_KIND_H);
        assert_eq!(get_model_kind(&d, 4), MODEL_KIND_P);
        assert_eq!(get_model_kind(&d, 5), MODEL_KIND_S);
    }

    /// 0x00749117: row 0 is kind 1 whatever its cell; 0x00749148, 0x0074917D: no cell, an empty one or another letter is 0.
    #[test]
    fn get_model_kind_0x007490d0_row_0_is_kind_1_and_others_are_0() {
        let d = model_types(vec![(0, "p"), (6, ""), (7, "c")]);
        assert_eq!(get_model_kind(&d, 0), MODEL_KIND_S);
        assert_eq!(get_model_kind(&d, 6), 0);
        assert_eq!(get_model_kind(&d, 7), 0);
        assert_eq!(get_model_kind(&d, 8), 0);
    }

    /// A tint block whose forty floats all differ, and differ from another base's.
    fn block(base: f32) -> TintColours {
        std::array::from_fn(|i| {
            let v = base + i as f32;
            [v, v + 0.25, v + 0.5, v + 0.75]
        })
    }

    /// The five files, each its own block.
    fn files() -> HeadTintFiles {
        HeadTintFiles {
            body: Some(block(100.0)),
            skin: Some(block(200.0)),
            eyes: Some(block(300.0)),
            hair: Some(block(400.0)),
            tattoo: Some(block(500.0)),
        }
    }

    /// The body's block of [`files`]: the body file with the skin file's opacity alphas and alpha channel colours.
    fn body_block() -> TintColours {
        let (mut body, skin) = (block(100.0), block(200.0));
        body[0][3] = skin[0][3];
        body[1][3] = skin[1][3];
        body[8] = skin[8];
        body[9] = skin[9];
        body
    }

    fn colours_of(setup: &HeadPartsSetup, node: &str) -> Vec<TintColours> {
        setup
            .colours
            .iter()
            .filter(|(n, _)| *n == node)
            .map(|(_, b)| *b)
            .collect()
    }

    /// 0x006BFD45 and 0x006BFD54: the body's block is the body file whole (CopyColors 0x007481A0) with the skin file's skin
    /// over it (CopySkinColor 0x007488F0); a file not there leaves the constructor's block (0x00748280).
    #[test]
    fn setup_head_parts_0x006bfcd0_makes_the_bodys_block_of_the_body_file_and_the_skins_skin() {
        let has = model(&["mesh1"]);
        let setup = setup_head_parts(MODEL_KIND_S, false, &files(), "", "", &has);
        assert_eq!(colours_of(&setup, BODY_MESH_NODE), [body_block()]);
        // No body file: the default with the skin's skin.
        let skin_only = HeadTintFiles { body: None, ..files() };
        let setup = setup_head_parts(MODEL_KIND_S, false, &skin_only, "", "", &has);
        let mut expected = TINT_BLOCK_DEFAULT;
        copy_skin_color(&mut expected, &block(200.0));
        assert_eq!(colours_of(&setup, BODY_MESH_NODE), [expected]);
        // No skin file: the body file as it is. Neither: the constructor's block.
        let body_only = HeadTintFiles { skin: None, ..files() };
        let setup = setup_head_parts(MODEL_KIND_S, false, &body_only, "", "", &has);
        assert_eq!(colours_of(&setup, BODY_MESH_NODE), [block(100.0)]);
        let setup = setup_head_parts(MODEL_KIND_S, false, &HeadTintFiles::default(), "", "", &has);
        assert_eq!(colours_of(&setup, BODY_MESH_NODE), [TINT_BLOCK_DEFAULT]);
        assert_eq!(TINT_BLOCK_DEFAULT[0], [0.0; 4]);
        assert_eq!(TINT_BLOCK_DEFAULT[1], [0.0; 4]);
        assert!(TINT_BLOCK_DEFAULT[2..].iter().all(|c| *c == TINT_BLOCK_DEFAULT_COLOUR));
    }

    /// CopySkinColor (0x007488F0): the floats at +0x28 and +0x38 and the vectors at +0x3C and +0x7C, nothing else.
    #[test]
    fn copy_skin_color_0x007488f0_copies_the_opacity_alphas_and_the_alpha_channel() {
        let (mut dst, src) = (block(1.0), block(50.0));
        copy_skin_color(&mut dst, &src);
        let was = block(1.0);
        assert_eq!(dst[0], [was[0][0], was[0][1], was[0][2], src[0][3]]);
        assert_eq!(dst[1], [was[1][0], was[1][1], was[1][2], src[1][3]]);
        assert_eq!(dst[2..8], was[2..8]);
        assert_eq!(dst[8], src[8]);
        assert_eq!(dst[9], src[9]);
    }

    /// CopyOtherColors (0x00748930): the opacities' first three floats and the six channel colours; the skin stays.
    #[test]
    fn copy_other_colors_0x00748930_copies_all_but_the_skin() {
        let (mut dst, src) = (block(1.0), block(50.0));
        copy_other_colors(&mut dst, &src);
        let was = block(1.0);
        assert_eq!(dst[0], [src[0][0], src[0][1], src[0][2], was[0][3]]);
        assert_eq!(dst[1], [src[1][0], src[1][1], src[1][2], was[1][3]]);
        assert_eq!(dst[2..8], src[2..8]);
        assert_eq!(dst[8], was[8]);
        assert_eq!(dst[9], was[9]);
    }

    /// 0x006BFE55 and 0x006BFE72: a whole model's mesh1 takes the body tint mask where it names a file and the body's
    /// block; nothing else is written and no part takes a skin.
    #[test]
    fn setup_head_parts_0x006bfcd0_gives_a_whole_models_mesh1_the_mask_and_the_bodys_block() {
        let has = model(&["mesh1", "FaceM1", "EyesM1"]);
        for kind in [MODEL_KIND_S, MODEL_KIND_W] {
            let setup = setup_head_parts(kind, false, &files(), "paint_mask", "tattoo_mask", &has);
            assert_eq!(setup.masks, [(BODY_MESH_NODE, "paint_mask".to_owned())]);
            assert_eq!(setup.colours, [(BODY_MESH_NODE, body_block())]);
            assert_eq!(setup.parts_skin, None);
            assert!(setup.built);
            // An empty mask name sets no mask (0x00A5D23D); the colours are set all the same.
            let setup = setup_head_parts(kind, false, &files(), "", "", &has);
            assert!(setup.masks.is_empty());
            assert_eq!(setup.colours, [(BODY_MESH_NODE, body_block())]);
            assert!(setup.built);
        }
    }

    /// 0x006BFE76: the colours' call answers false for a model without mesh1 (0x00A5D1E3) and the function leaves before
    /// its tail.
    #[test]
    fn setup_head_parts_0x006bfcd0_leaves_a_whole_model_without_mesh1_unbuilt() {
        let has = model(&["body", "FaceM1"]);
        for kind in [MODEL_KIND_S, MODEL_KIND_W] {
            let setup = setup_head_parts(kind, false, &files(), "paint_mask", "", &has);
            assert!(setup.colours.is_empty());
            assert!(!setup.built);
        }
    }

    /// 0x006BFF86: a kind H's mesh1 takes the mask and the body's block only where the mask names a file; the tail is
    /// reached either way, whether or not the model has mesh1.
    #[test]
    fn setup_head_parts_0x006bfcd0_tints_a_kind_h_body_only_with_a_body_tint_mask() {
        let none = model(&[]);
        let setup = setup_head_parts(MODEL_KIND_H, true, &files(), "paint_mask", "", &none);
        assert_eq!(setup.masks, [(BODY_MESH_NODE, "paint_mask".to_owned())]);
        assert_eq!(setup.colours, [(BODY_MESH_NODE, body_block())]);
        assert!(setup.built);
        let setup = setup_head_parts(MODEL_KIND_H, true, &files(), "", "", &none);
        assert!(setup.masks.is_empty());
        assert!(setup.colours.is_empty());
        assert!(setup.built);
    }

    /// 0x006C0057 to 0x006C00B4: a morph-less kind H's face takes the tattoo mask and a default block with the tattoo
    /// file's other colours only where the mask names a file; else nothing is written on it.
    #[test]
    fn setup_head_parts_0x006bfcd0_tints_a_kind_h_face_only_with_a_tattoo_mask() {
        let none = model(&[]);
        let setup = setup_head_parts(MODEL_KIND_H, false, &files(), "", "tattoo_mask", &none);
        assert_eq!(setup.masks, [("FaceM1", "tattoo_mask".to_owned())]);
        let mut tattoo = TINT_BLOCK_DEFAULT;
        copy_other_colors(&mut tattoo, &block(500.0));
        assert_eq!(colours_of(&setup, "FaceM1"), [tattoo]);
        // A mask with no tattoo tint file: the constructor's block.
        let no_file = HeadTintFiles {
            tattoo: None,
            ..files()
        };
        let setup = setup_head_parts(MODEL_KIND_H, false, &no_file, "", "tattoo_mask", &none);
        assert_eq!(colours_of(&setup, "FaceM1"), [TINT_BLOCK_DEFAULT]);
        // No mask: the face keeps its material's own, whatever the tattoo tint file.
        let setup = setup_head_parts(MODEL_KIND_H, false, &files(), "", "", &none);
        assert!(setup.masks.is_empty());
        assert!(colours_of(&setup, "FaceM1").is_empty());
    }

    /// 0x006C00F1 to 0x006C0185 and 0x006C0319 to 0x006C03AD: without a morph the eyes take the eyes' block and the hair,
    /// the beard and the lashes the hair's; the neck takes none. A file not there gives the constructor's block.
    #[test]
    fn setup_head_parts_0x006bfcd0_gives_the_eyes_their_block_and_hair_beard_and_lashes_the_hairs() {
        let none = model(&[]);
        for kind in [MODEL_KIND_H, MODEL_KIND_P] {
            let setup = setup_head_parts(kind, false, &files(), "", "", &none);
            assert_eq!(colours_of(&setup, "EyesM1"), [block(300.0)], "{kind}");
            for node in ["HairM1", "BeardM1", "LashesM1"] {
                assert_eq!(colours_of(&setup, node), [block(400.0)], "{kind} {node}");
            }
            assert!(colours_of(&setup, "NeckM1").is_empty());
            let setup = setup_head_parts(kind, false, &HeadTintFiles::default(), "", "", &none);
            for node in ["EyesM1", "HairM1", "BeardM1", "LashesM1"] {
                assert_eq!(colours_of(&setup, node), [TINT_BLOCK_DEFAULT], "{kind} {node}");
            }
        }
    }

    /// 0x006C02F0: a morph-less face of a body of parts takes the body's block, and no mask is set on anything.
    #[test]
    fn setup_head_parts_0x006bfcd0_gives_a_body_of_parts_face_the_bodys_block() {
        let setup = setup_head_parts(MODEL_KIND_P, false, &files(), "paint_mask", "tattoo_mask", model(&[]));
        assert_eq!(colours_of(&setup, "FaceM1"), [body_block()]);
        assert!(colours_of(&setup, BODY_MESH_NODE).is_empty());
        assert!(setup.masks.is_empty());
        assert_eq!(setup.colours[0].0, "FaceM1");
    }

    /// 0x006C0245: a body of parts' part blocks take the body's block's skin, with a morph or without; the other kinds
    /// hand over an empty list (0x006BFDEE, 0x006BFF3E).
    #[test]
    fn setup_head_parts_0x006bfcd0_gives_only_a_body_of_parts_the_parts_skin() {
        let has = model(&["mesh1"]);
        for morph in [false, true] {
            let setup = setup_head_parts(MODEL_KIND_P, morph, &files(), "", "", &has);
            assert_eq!(setup.parts_skin, Some(body_block()));
            for kind in [MODEL_KIND_S, MODEL_KIND_W, MODEL_KIND_H] {
                assert_eq!(setup_head_parts(kind, morph, &files(), "", "", &has).parts_skin, None);
            }
        }
    }

    /// 0x006BFFE9 and 0x006C02AE: a head with a morph is ApplyHeadMorph's (0x006BD700): no head part is written by name.
    #[test]
    fn setup_head_parts_0x006bfcd0_writes_no_head_part_of_a_head_with_a_morph() {
        let none = model(&[]);
        let setup = setup_head_parts(MODEL_KIND_P, true, &files(), "paint_mask", "tattoo_mask", &none);
        assert!(setup.colours.is_empty());
        assert!(setup.masks.is_empty());
        assert!(setup.built);
        let setup = setup_head_parts(MODEL_KIND_H, true, &files(), "paint_mask", "tattoo_mask", &none);
        assert_eq!(setup.colours, [(BODY_MESH_NODE, body_block())]);
        assert_eq!(setup.masks, [(BODY_MESH_NODE, "paint_mask".to_owned())]);
    }

    /// 0x006BFDD5: a kind that is none of 1, 2, 4 and 8 writes nothing and does not reach the tail.
    #[test]
    fn setup_head_parts_0x006bfcd0_does_nothing_for_another_kind() {
        let has = model(&["mesh1", "FaceM1"]);
        for kind in [0, 3, 5, 6, 7, 9, 16] {
            let setup = setup_head_parts(kind, false, &files(), "paint_mask", "tattoo_mask", &has);
            assert_eq!(setup, HeadPartsSetup::default(), "{kind}");
            assert!(!setup.built);
        }
    }

    /// 0x006C041B: the tail, where the model is scaled (0x006A13C0) and its head parts shown or hidden (0x006A6B90), is
    /// reached by kinds H and P always and by S and W with a mesh1 node, in any letter case of the node's name as the
    /// caller's lookup has it.
    #[test]
    fn setup_head_parts_0x006bfcd0_reaches_its_tail_for_the_kinds_it_builds() {
        let none = model(&[]);
        for morph in [false, true] {
            assert!(setup_head_parts(MODEL_KIND_H, morph, &HeadTintFiles::default(), "", "", &none).built);
            assert!(setup_head_parts(MODEL_KIND_P, morph, &HeadTintFiles::default(), "", "", &none).built);
        }
        let has = model(&["mesh1"]);
        assert!(setup_head_parts(MODEL_KIND_S, false, &HeadTintFiles::default(), "", "", &has).built);
        assert!(setup_head_parts(MODEL_KIND_W, false, &HeadTintFiles::default(), "", "", &has).built);
        assert!(!setup_head_parts(MODEL_KIND_S, false, &HeadTintFiles::default(), "", "", &none).built);
    }

    /// 0x00A5D070: a name ending in the numbered suffix is the run of nodes with 1, 2, 3 after its stem, up to the first
    /// the model lacks (0x00A5D141, 0x00A5D1AA); another name is that node alone, none where the model lacks it (0x00A5D1D1).
    #[test]
    fn tint_mask_colour_nodes_0x00a5d070_walks_a_numbered_run_to_its_first_gap() {
        let has = model(&["FaceM1", "FaceM2", "FaceM4", "HairM2", "mesh1", "mesh2"]);
        assert_eq!(tint_mask_colour_nodes("FaceM1", &has), ["FaceM1", "FaceM2"]);
        // A run whose first node the model lacks is empty, whatever comes after.
        assert!(tint_mask_colour_nodes("HairM1", &has).is_empty());
        assert!(tint_mask_colour_nodes("BeardM1", &has).is_empty());
        // The body's mesh is no run.
        assert_eq!(tint_mask_colour_nodes(BODY_MESH_NODE, &has), ["mesh1"]);
        assert!(tint_mask_colour_nodes("mesh3", &has).is_empty());
    }

    /// The head parts' names each start a run for the colours' call, and the body's mesh does not.
    #[test]
    fn the_head_parts_names_are_numbered_runs() {
        let all = |_: &str| true;
        for name in HEAD_PART_NAMES {
            let stem = &name[..name.len() - 1];
            let run: Vec<String> = tint_mask_colour_nodes(name, |n| {
                n.strip_prefix(stem).is_some_and(|k| matches!(k, "1" | "2" | "3"))
            });
            assert_eq!(run, [format!("{stem}1"), format!("{stem}2"), format!("{stem}3")]);
        }
        assert_eq!(tint_mask_colour_nodes(BODY_MESH_NODE, all), ["mesh1"]);
    }

    /// `model_kind_of_row` is GetModelKind (0x007490D0) for a caller that reads the cell: row 0 is kind 1 without the cell
    /// being asked (0x00749117).
    #[test]
    fn model_kind_of_row_0x007490d0_does_not_read_the_cell_for_row_0() {
        assert_eq!(
            model_kind_of_row(0, || panic!("row 0 answers at 0x00749117, before the table")),
            MODEL_KIND_S
        );
        assert_eq!(model_kind_of_row(3, || Some("Hybrid".to_owned())), MODEL_KIND_H);
        assert_eq!(model_kind_of_row(3, || None), 0);
    }

    /// `BuildAppearanceModel` (0x006C0DE0): the switch asks for head models in its h case (0x006C10E5) and its p case
    /// (0x006C11BD) alone; s and w (0x006C101A) load one model with nothing over it, and any other kind loads nothing.
    #[test]
    fn build_appearance_model_0x006c0de0_only_h_and_p_take_a_head() {
        assert!(build_appearance_model_takes_head(MODEL_KIND_H));
        assert!(build_appearance_model_takes_head(MODEL_KIND_P));
        for kind in [0, MODEL_KIND_S, MODEL_KIND_W, 3, 5, 16] {
            assert!(!build_appearance_model_takes_head(kind), "kind {kind}");
        }
    }

    /// The kind is `GetModelKind`'s of the appearance row (CALL 0x007490D0 at 0x006C1002): row 0 is s and takes no head
    /// whatever its cell, a row of an unknown letter takes none, an h or a p row (in any case) takes one.
    #[test]
    fn build_appearance_model_0x006c0de0_takes_the_rows_kind() {
        let d = model_types(vec![(0, "p"), (1, "s"), (2, "w"), (3, "H"), (4, "p"), (5, "c")]);
        let takes = |row| build_appearance_model_takes_head(get_model_kind(&d, row));
        assert_eq!(
            [0, 1, 2, 3, 4, 5, 6].map(takes),
            [false, false, false, true, true, false, false]
        );
    }

    /// 0x006C0E8B to 0x006C0E96: the saved morph only where the appearance's word is its original's; a row the scripts
    /// changed has none, and a creature whose original was never set apart takes it.
    #[test]
    fn build_appearance_model_0x006c0de0_saved_morph_only_in_the_original_appearance() {
        assert!(build_appearance_model_takes_player_morph(3, Some(3)));
        assert!(build_appearance_model_takes_player_morph(3, None));
        assert!(!build_appearance_model_takes_player_morph(9, Some(3)));
        assert!(!build_appearance_model_takes_player_morph(0, Some(3)));
    }

    /// The two are compared as words (MOVZX of +0x58 and +0x5A at 0x006C0E8B): rows that differ above the low 16 bits are
    /// one row.
    #[test]
    fn build_appearance_model_0x006c0de0_compares_the_rows_as_words() {
        assert!(build_appearance_model_takes_player_morph(0x1_0003, Some(3)));
        assert!(!build_appearance_model_takes_player_morph(0x1_0003, Some(4)));
    }

    /// A slot below 7 keeps the byte written to it, any byte, and a later write replaces it (0x00747D9F).
    #[test]
    fn set_slot_heraldry_keeps_the_byte_for_a_slot_below_seven() {
        let mut looks = SlotLooks::default();
        for slot in 0..APPEARANCE_SLOTS as u8 {
            looks.set_slot_heraldry(slot, 20 + slot);
            assert_eq!(looks.heraldry[usize::from(slot)], Some(20 + slot), "slot {slot}");
        }
        looks.set_slot_heraldry(6, 0);
        assert_eq!(looks.heraldry[6], Some(0));
        looks.set_slot_heraldry(6, 0xFF);
        assert_eq!(looks.heraldry[6], Some(0xFF));
    }

    /// Writing one slot's heraldry leaves every other slot's heraldry, and every slot's base item, variation and material.
    #[test]
    fn set_slot_heraldry_changes_only_that_slots_heraldry() {
        let mut looks = SlotLooks::default();
        looks.set_slot_from_item(4, 12, 1, 2, 3); // the chest: appearance slot 0
        let before = looks;
        looks.set_slot_heraldry(3, 9);
        let mut want = before;
        want.heraldry[3] = Some(9);
        assert_eq!(looks, want);
    }

    /// A slot of 7 or more, compared unsigned, keeps nothing (0x00747D94, 0x00747D96).
    #[test]
    fn set_slot_heraldry_keeps_nothing_past_the_slots() {
        let mut looks = SlotLooks::default();
        looks.set_slot_heraldry(6, 1);
        let before = looks;
        for slot in [7, 8, 0x7F, 0x80, NO_SLOT] {
            looks.set_slot_heraldry(slot, 2);
            assert_eq!(looks, before, "slot {slot}");
        }
    }

    /// A slot below 7 keeps the whole int written to it, negatives and the extremes too, and a later write replaces it
    /// (0x00747DDF).
    #[test]
    fn set_slot_material_type_keeps_the_whole_int_for_a_slot_below_seven() {
        let mut looks = SlotLooks::default();
        for slot in 0..APPEARANCE_SLOTS as u8 {
            looks.set_slot_material_type(slot, 300 + i32::from(slot));
            assert_eq!(looks.get_slot_material_type(slot), 300 + i32::from(slot), "slot {slot}");
        }
        for value in [-1, -5, 0x100, i32::MIN, i32::MAX, 0] {
            looks.set_slot_material_type(6, value);
            assert_eq!(looks.material[6], value, "value {value}");
        }
    }

    /// Writing one slot's material leaves every other slot's material, and every slot's heraldry, base item and variation.
    #[test]
    fn set_slot_material_type_changes_only_that_slots_material() {
        let mut looks = SlotLooks::default();
        looks.set_slot_from_item(4, 12, 1, 2, 3); // the chest: appearance slot 0
        let before = looks;
        looks.set_slot_material_type(3, 9);
        let mut want = before;
        want.material[3] = 9;
        assert_eq!(looks, want);
    }

    /// A slot of 7 or more, compared unsigned, keeps nothing (0x00747DD4, 0x00747DD6).
    #[test]
    fn set_slot_material_type_keeps_nothing_past_the_slots() {
        let mut looks = SlotLooks::default();
        looks.set_slot_material_type(6, 1);
        let before = looks;
        for slot in [7, 8, 0x7F, 0x80, NO_SLOT] {
            looks.set_slot_material_type(slot, 2);
            assert_eq!(looks, before, "slot {slot}");
        }
    }

    /// The jump table at 0x007480D9: main hand 0 to 3, off hand 1 and ranged ammunition 2 to 4, chest 4 to 0, head 5 to 5, boots
    /// 6 to 2, gloves 7 to 1, cloak 8 to 6.
    #[test]
    fn slot_of_inventory_slot_maps_each_drawn_slot() {
        for (inventory, appearance) in [(0, 3), (1, 4), (2, 4), (4, 0), (5, 5), (6, 2), (7, 1), (8, 6)] {
            assert_eq!(
                slot_of_inventory_slot(inventory),
                appearance,
                "inventory slot {inventory}"
            );
        }
    }

    /// Inventory slot 3 is the table's default case: no appearance slot.
    #[test]
    fn slot_of_inventory_slot_has_none_for_slot_three() {
        assert_eq!(slot_of_inventory_slot(3), NO_SLOT);
    }

    /// Above 8, or negative (the unsigned `CMP EAX,8; JA` at 0x007480D4), there is no appearance slot (0x007480F5).
    #[test]
    fn slot_of_inventory_slot_has_none_past_eight_or_below_zero() {
        for inventory in [9, 10, 19, 255, 256, i32::MAX, -1, -2, -256, i32::MIN] {
            assert_eq!(slot_of_inventory_slot(inventory), NO_SLOT, "inventory slot {inventory}");
        }
    }

    /// Each answer but NO_SLOT is a slot the appearance keeps, and only the off hand and ranged ammunition share one: an equip to
    /// any drawn inventory slot writes the appearance slot it maps to.
    #[test]
    fn slot_of_inventory_slot_answers_are_kept_slots_shared_only_by_offhand_and_ammo() {
        let mut seen = [0; APPEARANCE_SLOTS];
        for inventory in 0..=8 {
            let slot = slot_of_inventory_slot(inventory);
            if slot == NO_SLOT {
                continue;
            }
            assert!(usize::from(slot) < APPEARANCE_SLOTS, "inventory slot {inventory}");
            seen[usize::from(slot)] += 1;
            let mut looks = SlotLooks::default();
            looks.set_slot_from_item(inventory, 40, 2, 3, 4);
            assert_eq!(looks.get_slot_base_item(slot), 40, "inventory slot {inventory}");
        }
        assert_eq!(seen, [1, 1, 1, 1, 2, 1, 1]);
    }

    /// 0x00A66497..0x00A664AA: the lowest set bit of 0 to 19, tried from 0 upward.
    #[test]
    fn mask_to_slot_answers_the_lowest_set_bit() {
        for bit in 0..20u8 {
            assert_eq!(mask_to_slot(1 << bit), bit, "bit {bit}");
        }
        assert_eq!(mask_to_slot(0b1010), 1);
        assert_eq!(mask_to_slot(0b1_0000_0100), 2);
        assert_eq!(mask_to_slot(0xF_FFFF), 0);
        assert_eq!(mask_to_slot((1 << 19) | (1 << 7)), 7);
    }

    /// 0x00A664AC: an empty mask has no slot.
    #[test]
    fn mask_to_slot_of_an_empty_mask_is_none() {
        assert_eq!(mask_to_slot(0), NO_SLOT);
        assert_eq!(NO_SLOT, 0xFF);
    }

    /// 0x00A664A7: bits 20 to 31 are never tested; a mask of those alone has no slot.
    #[test]
    fn mask_to_slot_ignores_bits_past_nineteen() {
        for bit in 20..32 {
            assert_eq!(mask_to_slot(1 << bit), NO_SLOT, "bit {bit}");
        }
        assert_eq!(mask_to_slot(0xFFF0_0000), NO_SLOT);
        assert_eq!(mask_to_slot(0x8000_0000), NO_SLOT);
    }

    /// Bits 20 and up never change the answer for a mask with a set bit below 20.
    #[test]
    fn mask_to_slot_high_bits_do_not_change_a_low_answer() {
        for bit in 0..20u8 {
            assert_eq!(mask_to_slot(0xFFF0_0000 | (1 << bit)), bit, "bit {bit}");
        }
        assert_eq!(mask_to_slot(u32::MAX), 0);
    }

    /// As SETITEMHERALDRY (0x0065D7D0) uses it: the mask's slot is an inventory slot, mapped by SlotOfInventorySlot; a
    /// mask with no slot, or one whose slot is not drawn (3, or past 8), maps to no appearance slot.
    #[test]
    fn mask_to_slot_feeds_slot_of_inventory_slot() {
        assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(1 << 4))), 0); // the chest
        assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot((1 << 5) | (1 << 4)))), 0);
        assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(1 << 2))), 4); // ranged ammunition
        assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(1 << 3))), NO_SLOT);
        assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(1 << 9))), NO_SLOT);
        assert_eq!(slot_of_inventory_slot(i32::from(mask_to_slot(0))), NO_SLOT);
    }

    /// Every slot written from an item, as each drawn inventory slot's equip writes it.
    fn worn_looks() -> SlotLooks {
        let mut looks = SlotLooks::default();
        for inventory in 0..=8 {
            looks.set_slot_from_item(inventory, 40 + inventory as u16, 2, 3, 4);
        }
        looks
    }

    /// 0x007489E0: the mapped slot's base item becomes none, 0xFFFF.
    #[test]
    fn clear_inventory_slot_sets_the_base_item_to_none() {
        let mut looks = worn_looks();
        looks.clear_inventory_slot(4); // the chest: appearance slot 0
        assert_eq!(looks.get_slot_base_item(0), NO_BASE_ITEM);
        assert_eq!(looks.get_slot_base_item(0), 0xFFFF);
    }

    /// 0x007489EB: the mapped slot's variation becomes 0xFF.
    #[test]
    fn clear_inventory_slot_sets_the_variation_to_none() {
        let mut looks = worn_looks();
        looks.clear_inventory_slot(5); // the head: appearance slot 5
        assert_eq!(looks.get_slot_variation(5), NO_VARIATION);
        assert_eq!(looks.get_slot_variation(5), 0xFF);
    }

    /// 0x007489F6: the mapped slot's heraldry is written as 0xFF, a written byte and not the unwritten state, so a save keeps
    /// 0xFF for it.
    #[test]
    fn clear_inventory_slot_writes_heraldry_ff() {
        let mut looks = worn_looks();
        looks.clear_inventory_slot(6); // the boots: appearance slot 2
        assert_eq!(looks.heraldry[2], Some(CLEARED_HERALDRY));
        assert_eq!(CLEARED_HERALDRY, 0xFF);
        assert_eq!(looks.saved_heraldry()[2], 0xFF);
        // A slot nothing had written is written by the clear too.
        let mut fresh = SlotLooks::default();
        fresh.clear_inventory_slot(6);
        assert_eq!(fresh.heraldry[2], Some(CLEARED_HERALDRY));
    }

    /// 0x007489FE: the mapped slot's material becomes -1.
    #[test]
    fn clear_inventory_slot_sets_the_material_to_minus_one() {
        let mut looks = worn_looks();
        looks.clear_inventory_slot(7); // the gloves: appearance slot 1
        assert_eq!(looks.get_slot_material_type(1), CLEARED_MATERIAL);
        assert_eq!(CLEARED_MATERIAL, -1);
    }

    /// Only the slot the inventory slot maps to is cleared: every other slot's values stay.
    #[test]
    fn clear_inventory_slot_clears_only_the_mapped_slot() {
        for inventory in [0, 4, 5, 6, 7, 8] {
            let slot = usize::from(slot_of_inventory_slot(inventory));
            let mut looks = worn_looks();
            let before = looks;
            looks.clear_inventory_slot(inventory);
            let mut want = before;
            want.base_item[slot] = NO_BASE_ITEM;
            want.variation[slot] = NO_VARIATION;
            want.heraldry[slot] = Some(CLEARED_HERALDRY);
            want.material[slot] = CLEARED_MATERIAL;
            assert_eq!(looks, want, "inventory slot {inventory}");
        }
    }

    /// An inventory slot with no appearance slot (3, past 8, negative: the JZ at 0x007489D3) changes nothing.
    #[test]
    fn clear_inventory_slot_without_an_appearance_slot_changes_nothing() {
        for inventory in [3, 9, 19, 255, i32::MAX, -1, i32::MIN] {
            let mut looks = worn_looks();
            let before = looks;
            looks.clear_inventory_slot(inventory);
            assert_eq!(looks, before, "inventory slot {inventory}");
        }
        let mut fresh = SlotLooks::default();
        fresh.clear_inventory_slot(3);
        assert_eq!(fresh, SlotLooks::default());
    }

    /// The off hand (1) and the ranged ammunition (2) share appearance slot 4: clearing either clears it, whichever wrote it.
    #[test]
    fn clear_inventory_slot_offhand_and_ammo_share_slot_four() {
        for (written, cleared) in [(1, 2), (2, 1), (1, 1), (2, 2)] {
            let mut looks = SlotLooks::default();
            looks.set_slot_from_item(written, 40, 2, 3, 4);
            looks.clear_inventory_slot(cleared);
            assert_eq!(looks.get_slot_base_item(4), NO_BASE_ITEM, "{written} then {cleared}");
            assert_eq!(looks.get_slot_variation(4), NO_VARIATION, "{written} then {cleared}");
            assert_eq!(looks.heraldry[4], Some(CLEARED_HERALDRY), "{written} then {cleared}");
            assert_eq!(
                looks.get_slot_material_type(4),
                CLEARED_MATERIAL,
                "{written} then {cleared}"
            );
        }
    }

    /// 0x00748A14..0x00748A2A: taking off an item with a body tint mask gives back the creature's own tint and mask; one without
    /// a mask, or no item, leaves what is drawn (the drawn tint being the worn items' over the creature's own).
    #[test]
    fn clear_inventory_slot_restores_own_body_tint_for_a_masked_item() {
        let own = (3, 2);
        let paint = (52, 7);
        let armour = (9, 0);
        // Worn: armour and paint; the paint is drawn.
        assert_eq!(body_tint_with_items(own, [armour, paint]), paint);
        // The paint taken off: the creature's own again.
        assert_eq!(body_tint_with_items(own, [armour]), own);
        // The armour taken off instead (no mask): the paint stays drawn.
        assert_eq!(body_tint_with_items(own, [paint]), paint);
        // Nothing worn: the creature's own.
        assert_eq!(body_tint_with_items(own, []), own);
    }

    #[test]
    fn a_model_scale_is_all_three_columns_or_none() {
        let row = |missing: &'static str| {
            move |c: &str| match c {
                _ if c == missing => None,
                "ModelScaleX" => Some(0.92),
                "ModelScaleY" => Some(0.93),
                _ => Some(0.94),
            }
        };
        assert_eq!(model_scale(row("")), Some([0.92, 0.93, 0.94]));
        for column in ["ModelScaleX", "ModelScaleY", "ModelScaleZ"] {
            assert_eq!(model_scale(row(column)), None, "{column}");
        }
    }

    /// While a figure has an animation scale, each clip it plays shall have its translation keys multiplied by that scale,
    /// each axis by its own column's value; a clip whose file says to ignore the scale shall play them as they are.
    /// [ApplyModelScale 0x006A13C0 to SetAnimationScaleVector 0x0054F7C0; CollectActiveClips 0x008149D0: 0x00814AC6;
    /// SampleVector3Track 0x00811A60: 0x00811AFE-0x00811B10]
    #[test]
    fn a_clips_translation_keys_take_the_figures_scale_unless_the_clip_ignores_it() {
        let row = |c: &str| match c {
            "ModelScaleX" => Some(2.0),
            "ModelScaleY" => Some(3.0),
            "ModelScaleZ" => Some(4.0),
            _ => None,
        };
        let figure = model_scale(row).unwrap();
        assert_eq!(clip_translation_scale(figure, false), [2.0, 3.0, 4.0]);
        assert_eq!(clip_translation_scale(figure, true), [1.0, 1.0, 1.0]);
        // A figure whose row gives no scale plays every clip unscaled.
        assert_eq!(clip_translation_scale(UNIT_ANIMATION_SCALE, false), [1.0, 1.0, 1.0]);
    }

    #[test]
    fn the_hero_preset_is_the_races_and_genders() {
        assert_eq!(hero_preset(Some(3), Some(2)), "hf_cps_p01.mop");
        assert_eq!(hero_preset(Some(1), None), "dm_cps_p01.mop");
        assert_eq!(hero_preset(None, Some(1)), "");
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the heraldry list is the seven `GetSlotHeraldry` bytes (0x00748FD2), a slot nothing wrote
    /// holding 0xFF (`LoadFromStruct` 0x0074A890); the gore is `GetCreatureGoreLevel`'s (0x00748F24: 0 with the client's gore option
    /// off).
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_slots_heraldry_and_the_gore_the_option_allows() {
        let (mut w, area) = crate::test_support::world();
        let c = crate::test_support::creature(&mut w, area, 0, Vec3::ZERO);
        crate::test_support::creature_data_mut(w.get_mut(c).unwrap())
            .slot_looks
            .set_slot_heraldry(3, 5);
        assert_eq!(
            crate::test_support::creature_data(w.get(c).unwrap())
                .slot_looks
                .saved_heraldry(),
            [0xFF, 0xFF, 0xFF, 5, 0xFF, 0xFF, 0xFF]
        );
        w.model_state_mut(c).unwrap().gore = 0.75;
        assert_eq!(w.gore_level(c), 0.75);
        w.interface.show_gore = false;
        assert_eq!(w.gore_level(c), 0.0, "the option off: 0");
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the head-morph name is written (0x00749003) unless it is "Head_Morph"
    /// exactly (the whole-string compare 0x004C0E80 at 0x00748FF2 answers whether the two differ, `JZ` 0x00748FF9).
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_every_morph_name_but_head_morph() {
        assert_eq!(saved_morph_name(UNSAVED_MORPH_NAME), None);
        assert_eq!(saved_morph_name("Head_Morph"), None);
        for name in [
            "",
            "dm_camp_bodahn",
            "Head_Morph0",
            "Head_Morp",
            "head_morph",
            "HEAD_MORPH",
        ] {
            assert_eq!(saved_morph_name(name), Some(name));
        }
    }

    /// The name `CAppearance::SaveToStruct` (0x00748E90) reads at +0x1C8 is as `SetMorphName` (0x00747BA0) stored it: cut
    /// before the first '.' where that is past the first character (`JG` at 0x00747BDE), else whole.
    #[test]
    fn appearance_save_to_struct_0x00748e90_the_name_it_writes_is_cut_at_its_first_dot() {
        assert_eq!(set_morph_name("dm_camp_bodahn.mor"), "dm_camp_bodahn");
        assert_eq!(set_morph_name("a.b.mor"), "a");
        assert_eq!(set_morph_name("dm_camp_bodahn"), "dm_camp_bodahn");
        assert_eq!(set_morph_name(".mor"), ".mor", "a '.' at the start cuts nothing");
        assert_eq!(set_morph_name(""), "");
        // A file named for the unsaved head is kept as that name, and so is not saved.
        assert_eq!(saved_morph_name(set_morph_name("Head_Morph.mor")), None);
    }

    /// A table of TintFile cells: (table, row, file).
    fn tint_cells(cells: &[(i32, i32, &str)]) -> impl Fn(i32, i32) -> Option<String> {
        let cells: Vec<(i32, i32, String)> = cells.iter().map(|(t, r, f)| (*t, *r, f.to_string())).collect();
        move |table, row| {
            cells
                .iter()
                .find(|(t, r, _)| (*t, *r) == (table, row))
                .map(|(_, _, f)| f.clone())
        }
    }

    /// 0x00749AE4: a material row of 0 is not looked up, whatever row 0 of materialtypes holds.
    #[test]
    fn a_material_row_of_0_gives_no_tint() {
        let looked = std::cell::Cell::new(false);
        let file = |_: i32, _: i32| {
            looked.set(true);
            Some("t_row0.tnt".to_owned())
        };
        assert_eq!(load_material_type_tint(0, file), None);
        assert!(!looked.get(), "row 0 was looked up");
    }

    /// 0x00749AF2: any other row, a negative one too, is looked up in materialtypes and its file is the slot's.
    #[test]
    fn a_material_row_other_than_0_is_looked_up_in_materialtypes() {
        let file = tint_cells(&[
            (MATERIAL_TYPES, 5, "t_iron.tnt"),
            (MATERIAL_TYPES, -3, "t_neg.tnt"),
            (TINT_OVERRIDE, 5, "t_wrong.tnt"),
        ]);
        assert_eq!(load_material_type_tint(5, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_material_type_tint(-3, &file).as_deref(), Some("t_neg.tnt"));
        assert_eq!(load_material_type_tint(6, &file), None);
    }

    /// 0x00749A17: a row whose cell is empty gives no tint.
    #[test]
    fn an_empty_material_cell_gives_no_tint() {
        let file = tint_cells(&[(MATERIAL_TYPES, 5, "")]);
        assert_eq!(load_material_type_tint(5, &file), None);
        assert_eq!(load_slot_tints(5, 0, &file), None);
    }

    /// LoadSlotTints (0x00749BE0) applies the material's tint first and the override's over it, each copying all colours
    /// (CopyColors 0x007481A0): the override's file wins where it has one, the material's stands where it has none.
    #[test]
    fn a_tint_override_replaces_the_materials_tint() {
        let file = tint_cells(&[
            (MATERIAL_TYPES, 5, "t_iron.tnt"),
            (TINT_OVERRIDE, 7, "t_kcc.tnt"),
            (TINT_OVERRIDE, 8, ""),
        ]);
        assert_eq!(load_slot_tints(5, 7, &file).as_deref(), Some("t_kcc.tnt"));
        assert_eq!(load_slot_tints(0, 7, &file).as_deref(), Some("t_kcc.tnt"));
        assert_eq!(load_slot_tints(5, 0, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(5, 8, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(5, 9, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(0, 0, &file), None);
    }

    /// 0x00749B14: a tint-override row of 0 is not looked up, whatever row 0 of tint_override holds; the material's
    /// tint stands.
    #[test]
    fn a_tint_override_row_of_0_gives_no_tint() {
        let looked = std::cell::Cell::new(false);
        let file = |table: i32, row: i32| {
            if table == TINT_OVERRIDE {
                looked.set(true);
                return Some("t_row0.tnt".to_owned());
            }
            ((table, row) == (MATERIAL_TYPES, 5)).then(|| "t_iron.tnt".to_owned())
        };
        assert_eq!(load_tint_override(0, file), None);
        assert_eq!(load_slot_tints(5, 0, file).as_deref(), Some("t_iron.tnt"));
        assert!(!looked.get(), "row 0 was looked up");
    }

    /// 0x00749B22: any other row, a negative one too, is looked up in tint_override and its file is the slot's.
    #[test]
    fn a_tint_override_row_other_than_0_is_looked_up_in_tint_override() {
        let file = tint_cells(&[
            (TINT_OVERRIDE, 7, "t_kcc.tnt"),
            (TINT_OVERRIDE, -2, "t_neg.tnt"),
            (MATERIAL_TYPES, 7, "t_wrong.tnt"),
            (MATERIAL_TYPES, 5, "t_iron.tnt"),
        ]);
        assert_eq!(load_tint_override(7, &file).as_deref(), Some("t_kcc.tnt"));
        assert_eq!(load_tint_override(-2, &file).as_deref(), Some("t_neg.tnt"));
        assert_eq!(load_tint_override(8, &file), None);
        assert_eq!(load_slot_tints(5, -2, &file).as_deref(), Some("t_neg.tnt"));
    }

    /// 0x00749A17: an override row whose cell is empty or missing gives nothing, and the material's tint stands.
    #[test]
    fn an_empty_tint_override_cell_leaves_the_materials_tint() {
        let file = tint_cells(&[(TINT_OVERRIDE, 7, ""), (MATERIAL_TYPES, 5, "t_iron.tnt")]);
        assert_eq!(load_tint_override(7, &file), None);
        assert_eq!(load_tint_override(9, &file), None);
        assert_eq!(load_slot_tints(5, 7, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(5, 9, &file).as_deref(), Some("t_iron.tnt"));
        assert_eq!(load_slot_tints(0, 7, &file), None);
    }

    /// 0x00747DBB: a slot below 7 answers the material last written to it, each slot its own, and a slot nothing has
    /// written the constructor's -1.
    #[test]
    fn get_slot_material_type_answers_the_slots_kept_material() {
        let mut looks = SlotLooks::default();
        for slot in 0..APPEARANCE_SLOTS as u8 {
            assert_eq!(looks.get_slot_material_type(slot), UNSET_MATERIAL);
        }
        looks.set_slot_material_type(0, 5);
        looks.set_slot_material_type(6, 0);
        looks.set_slot_material_type(2, 300);
        assert_eq!(looks.get_slot_material_type(0), 5);
        assert_eq!(looks.get_slot_material_type(6), 0);
        assert_eq!(looks.get_slot_material_type(2), 300);
        assert_eq!(looks.get_slot_material_type(1), UNSET_MATERIAL);
        looks.set_slot_material_type(0, 9);
        assert_eq!(looks.get_slot_material_type(0), 9, "the last write");
    }

    /// 0x00747DB4 and 0x00747DC5: a slot of 7 or more answers 0xFF, whatever the slots hold.
    #[test]
    fn get_slot_material_type_answers_0xff_for_a_slot_of_seven_or_more() {
        let mut looks = SlotLooks::default();
        looks.set_slot_material_type(7, 5);
        for slot in [7, 8, NO_SLOT, 0x80] {
            assert_eq!(looks.get_slot_material_type(slot), NO_SLOT_MATERIAL);
        }
    }

    /// The material's own mml_vTattooParameters: element i is (i, i, i, i).
    fn tattoo_parameters(count: usize) -> Vec<[f32; 4]> {
        (0..count).map(|i| [i as f32; 4]).collect()
    }

    /// The block's +0x4C, +0x5C, +0x6C and +0x3C, each with distinct components.
    const BLOCK: [[f32; 4]; 4] = [
        [0.1, 0.2, 0.3, 0.4],
        [0.5, 0.6, 0.7, 0.8],
        [1.5, 2.5, 3.5, 4.5],
        [5.0, 6.0, 7.0, 8.0],
    ];

    /// 0x006AB21B..0x006AB22F: element 1 takes the block's +0x4C whole, all four components.
    #[test]
    fn tattoo_element_one_takes_plus_4c_whole() {
        let mut p = tattoo_parameters(2);
        apply_tattoo_tint_parameters(&mut p, BLOCK);
        assert_eq!(p[1], BLOCK[0]);
    }

    /// 0x006AB234..0x006AB248: element 2 takes +0x5C.
    #[test]
    fn tattoo_element_two_takes_plus_5c() {
        let mut p = tattoo_parameters(3);
        apply_tattoo_tint_parameters(&mut p, BLOCK);
        assert_eq!(p[2], BLOCK[1]);
    }

    /// 0x006AB24D..0x006AB261: element 3 takes +0x6C.
    #[test]
    fn tattoo_element_three_takes_plus_6c() {
        let mut p = tattoo_parameters(4);
        apply_tattoo_tint_parameters(&mut p, BLOCK);
        assert_eq!(p[3], BLOCK[2]);
    }

    /// 0x006AB266..0x006AB27A: element 4 takes +0x3C, the block's fourth vector here, not a fifth after +0x6C.
    #[test]
    fn tattoo_element_four_takes_plus_3c() {
        let mut p = tattoo_parameters(5);
        apply_tattoo_tint_parameters(&mut p, BLOCK);
        assert_eq!(p, vec![[0.0; 4], BLOCK[0], BLOCK[1], BLOCK[2], BLOCK[3]]);
    }

    /// The count checks against 1 to 4: an array of 3 gets elements 1 and 2 only, and is not grown.
    #[test]
    fn a_short_tattoo_array_has_only_its_own_elements_written() {
        let mut p = tattoo_parameters(3);
        apply_tattoo_tint_parameters(&mut p, BLOCK);
        assert_eq!(p, vec![[0.0; 4], BLOCK[0], BLOCK[1]]);
        let mut one = vec![[9.0; 4]];
        apply_tattoo_tint_parameters(&mut one, BLOCK);
        assert_eq!(one, vec![[9.0; 4]], "an array of one has nothing written");
    }

    /// No At(0): element 0, the channels' intensities, keeps the material's value.
    #[test]
    fn tattoo_element_zero_keeps_its_intensities() {
        let mut p = vec![[0.25, 0.5, 0.75, 1.0]; 5];
        apply_tattoo_tint_parameters(&mut p, BLOCK);
        assert_eq!(p[0], [0.25, 0.5, 0.75, 1.0]);
    }

    /// No index above 4 is written: a longer array keeps its elements from 5 on.
    #[test]
    fn tattoo_elements_past_four_are_kept() {
        let mut p = tattoo_parameters(7);
        apply_tattoo_tint_parameters(&mut p, BLOCK);
        assert_eq!(p[1..5], BLOCK);
        assert_eq!(p[5..], [[5.0; 4], [6.0; 4]]);
    }

    /// 0x006AB204 and 0x006AB20B: no array or an empty one is left as it is.
    #[test]
    fn an_empty_tattoo_array_is_left_alone() {
        let mut p: Vec<[f32; 4]> = Vec::new();
        apply_tattoo_tint_parameters(&mut p, BLOCK);
        assert!(p.is_empty());
    }

    /// TintFile::Load (0x00749600) fills +0x4C, +0x5C, +0x6C and +0x3C from 0x36B0, 0x36B1, 0x36B2 and 0x36B6
    /// (0x00749709, 0x0074973C, 0x0074976F, 0x007497AA): the order the tattoo's elements 1 to 4 take them in.
    #[test]
    fn the_tattoo_block_vectors_are_labels_14000_14001_14002_14006() {
        assert_eq!(TATTOO_TINT_LABELS, [0x36B0, 0x36B1, 0x36B2, 0x36B6]);
    }

    /// A slot naming no file keeps TintBlock::TintBlock's (1,1,1,1) (0x00748280): the tattoo's colours are all white.
    #[test]
    fn an_unnamed_tattoo_slot_gives_white_colours() {
        let mut p = tattoo_parameters(5);
        apply_tattoo_tint_parameters(&mut p, [TINT_BLOCK_DEFAULT_COLOUR; 4]);
        assert_eq!(p[1..], [[1.0; 4]; 4]);
    }

    /// A model of named nodes with their hidden flags, looked up in any letter case as the model's slot 0x70 does: runs
    /// `update_head_part_visibility` over it and answers each node's flag afterwards, and every name the function asked for.
    fn head_visibility(nodes: &[(&str, bool)], headless: bool) -> (Vec<(String, bool)>, Vec<String>) {
        let mut model: Vec<(String, bool)> = nodes.iter().map(|&(n, h)| (n.to_owned(), h)).collect();
        let mut asked = Vec::new();
        update_head_part_visibility(headless, |name, hidden| {
            asked.push(name.to_owned());
            match model.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                Some((_, flag)) => {
                    *flag = hidden;
                    true
                }
                None => false,
            }
        });
        (model, asked)
    }

    fn hidden(model: &[(String, bool)], name: &str) -> bool {
        model.iter().find(|(n, _)| n == name).expect("the node").1
    }

    const OTHER_PARTS: [&str; 5] = ["FaceM1", "EyesM1", "HairM1", "BeardM1", "LashesM1"];

    /// 0x006A6CBC, 0x006A6CC3: not headless, the face, eyes, hair, beard and lashes are shown and the neck hidden.
    #[test]
    fn update_head_part_visibility_0x006a6b90_hides_the_neck_alone_when_not_headless() {
        let mut nodes: Vec<(&str, bool)> = OTHER_PARTS.iter().map(|&n| (n, true)).collect();
        nodes.push(("NeckM1", false));
        nodes.push(("NeckM2", false));
        let (model, _) = head_visibility(&nodes, false);
        for part in OTHER_PARTS {
            assert!(!hidden(&model, part), "{part}");
        }
        assert!(hidden(&model, "NeckM1"));
        assert!(hidden(&model, "NeckM2"));
    }

    /// 0x006A6CAE, 0x006A6CC3: headless, the face, eyes, hair, beard and lashes are hidden and the neck shown.
    #[test]
    fn update_head_part_visibility_0x006a6b90_shows_the_neck_alone_when_headless() {
        let mut nodes: Vec<(&str, bool)> = OTHER_PARTS.iter().map(|&n| (n, false)).collect();
        nodes.push(("NeckM1", true));
        nodes.push(("NeckM2", true));
        let (model, _) = head_visibility(&nodes, true);
        for part in OTHER_PARTS {
            assert!(hidden(&model, part), "{part}");
        }
        assert!(!hidden(&model, "NeckM1"));
        assert!(!hidden(&model, "NeckM2"));
    }

    /// 0x006A6C5E, 0x006A6C72, 0x006A6C9A: a part's nodes are its name without the last character with 1, 2, ... after it,
    /// and the walk stops at the first number the model lacks: FaceM3 after a missing FaceM2 is left as it was.
    #[test]
    fn update_head_part_visibility_0x006a6b90_stops_a_part_at_its_first_missing_node() {
        let (model, asked) = head_visibility(&[("FaceM1", false), ("FaceM3", false)], true);
        assert!(hidden(&model, "FaceM1"));
        assert!(!hidden(&model, "FaceM3"));
        let face: Vec<&String> = asked.iter().filter(|n| n.starts_with("FaceM")).collect();
        assert_eq!(face, ["FaceM1", "FaceM2"]);
    }

    /// 0x006A6CE8: a part's walk never goes past node 9; <part>M10 is never asked for nor touched.
    #[test]
    fn update_head_part_visibility_0x006a6b90_walks_no_further_than_node_9() {
        let names: Vec<String> = (1..=10).map(|n| format!("HairM{n}")).collect();
        let nodes: Vec<(&str, bool)> = names.iter().map(|n| (n.as_str(), false)).collect();
        let (model, asked) = head_visibility(&nodes, true);
        for n in 1..=9 {
            assert!(hidden(&model, &format!("HairM{n}")), "HairM{n}");
        }
        assert!(!hidden(&model, "HairM10"));
        assert!(!asked.iter().any(|n| n == "HairM10"));
    }

    /// 0x006A6D22: all six parts are walked in order 0 to 5 (HEAD_PART_NAMES), a part the model lacks not ending the others.
    #[test]
    fn update_head_part_visibility_0x006a6b90_walks_every_part_in_order() {
        let (model, asked) = head_visibility(&[("LashesM1", false)], true);
        assert!(
            hidden(&model, "LashesM1"),
            "the parts before it are missing, the lashes still walked"
        );
        let firsts: Vec<&String> = asked
            .iter()
            .filter(|n| n.ends_with("M1") && *n != HELMET_NODE)
            .collect();
        assert_eq!(firsts, HEAD_PART_NAMES);
    }

    /// 0x006A6D32-0x006A6D56: after the head parts, the helmet is hidden when headless and shown when not; a model without it
    /// is left as it was.
    #[test]
    fn update_head_part_visibility_0x006a6b90_hides_the_helmet_only_when_headless() {
        let (model, asked) = head_visibility(&[(HELMET_NODE, false)], true);
        assert!(hidden(&model, HELMET_NODE));
        assert_eq!(
            asked.last().map(String::as_str),
            Some(HELMET_NODE),
            "the helmet comes last"
        );
        let (model, _) = head_visibility(&[(HELMET_NODE, true)], false);
        assert!(!hidden(&model, HELMET_NODE));
        let (model, _) = head_visibility(&[("NeckM1", true)], false);
        assert_eq!(model, [("NeckM1".to_owned(), true)]);
    }

    /// 0x006A6CC8-0x006A6CCD: each node is given the state it should have, so a node already in that state stays as it is
    /// and a second run changes nothing.
    #[test]
    fn update_head_part_visibility_0x006a6b90_leaves_a_node_already_right_as_it_is() {
        let nodes = [("FaceM1", true), ("NeckM1", false), (HELMET_NODE, true)];
        let (once, _) = head_visibility(&nodes, true);
        assert_eq!(
            once,
            nodes.map(|(n, h)| (n.to_owned(), h)),
            "already headless: nothing changes"
        );
        let flags: Vec<(&str, bool)> = once.iter().map(|(n, h)| (n.as_str(), *h)).collect();
        let (twice, _) = head_visibility(&flags, true);
        assert_eq!(twice, once);
    }

    /// A world with one creature and, apart, one placeable.
    fn decapitation_world() -> (crate::world::World, u32, u32) {
        let mut w = crate::world::World::default();
        let c = w.add(
            crate::world::state::object::ObjectType::Creature,
            "c",
            "c",
            w.module(),
            Vec3::ZERO,
        );
        let p = w.add(
            crate::world::state::object::ObjectType::Placeable,
            "p",
            "p",
            w.module(),
            Vec3::ZERO,
        );
        (w, c, p)
    }

    /// Runs `on_decapitate_event` over a model of named nodes (looked up in any letter case), answering the event's answer,
    /// and the model's flags afterwards.
    fn decapitate(w: &mut crate::world::World, c: u32, nodes: &[(&str, bool)]) -> (bool, Vec<(String, bool)>) {
        let mut model: Vec<(String, bool)> = nodes.iter().map(|&(n, h)| (n.to_owned(), h)).collect();
        let answer = on_decapitate_event(w, c, |name, hidden| {
            match model.iter_mut().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
                Some((_, flag)) => {
                    *flag = hidden;
                    true
                }
                None => false,
            }
        });
        (answer, model)
    }

    /// 0x006AAC26: the event sets the appearance's byte +0x5D, and it stays set.
    #[test]
    fn on_decapitate_event_0x006aac20_sets_the_decapitated_byte() {
        let (mut w, c, _) = decapitation_world();
        assert!(!crate::test_support::creature_data(w.get(c).unwrap()).decapitated);
        decapitate(&mut w, c, &[]);
        assert!(crate::test_support::creature_data(w.get(c).unwrap()).decapitated);
    }

    /// 0x006AAC3E: the head parts are then updated as headless: face and the rest hidden, the neck stump shown, the helmet
    /// hidden.
    #[test]
    fn on_decapitate_event_0x006aac20_shows_the_stump_and_hides_the_head() {
        let (mut w, c, _) = decapitation_world();
        let mut nodes: Vec<(&str, bool)> = OTHER_PARTS.iter().map(|&n| (n, false)).collect();
        nodes.push(("NeckM1", true));
        nodes.push((HELMET_NODE, false));
        let (_, model) = decapitate(&mut w, c, &nodes);
        for part in OTHER_PARTS {
            assert!(hidden(&model, part), "{part}");
        }
        assert!(!hidden(&model, "NeckM1"));
        assert!(hidden(&model, HELMET_NODE));
    }

    /// 0x006AAC26 before 0x006AAC3E: the byte is written before the update reads it, so the byte is already set while the
    /// nodes are asked for, and a creature not headless before is drawn headless.
    #[test]
    fn on_decapitate_event_0x006aac20_sets_the_byte_before_the_update() {
        let (mut w, c, _) = decapitation_world();
        let mut seen = Vec::new();
        on_decapitate_event(&mut w, c, |_, hidden| {
            seen.push(hidden);
            false
        });
        assert_eq!(
            seen.first(),
            Some(&true),
            "the face's first node is hidden: the update reads the byte as set"
        );
        assert!(crate::test_support::creature_data(w.get(c).unwrap()).decapitated);
    }

    /// A creature already decapitated: the byte stays set and the head ends in the same headless state.
    #[test]
    fn on_decapitate_event_0x006aac20_again_changes_nothing() {
        let (mut w, c, _) = decapitation_world();
        let nodes = [("FaceM1", false), ("NeckM1", true), (HELMET_NODE, false)];
        let (_, once) = decapitate(&mut w, c, &nodes);
        let flags: Vec<(&str, bool)> = once.iter().map(|(n, h)| (n.as_str(), *h)).collect();
        let (_, twice) = decapitate(&mut w, c, &flags);
        assert_eq!(twice, once);
        assert!(crate::test_support::creature_data(w.get(c).unwrap()).decapitated);
    }

    /// 0x006AAC46: the event answers true.
    #[test]
    fn on_decapitate_event_0x006aac20_answers_true() {
        let (mut w, c, _) = decapitation_world();
        assert!(decapitate(&mut w, c, &[("FaceM1", false)]).0);
    }

    /// The event is a creature's (`CCCreature::OnAnimationEvent` 0x006C0BF0's case 0x1C): a placeable is left alone, its
    /// nodes untouched.
    #[test]
    fn on_decapitate_event_0x006aac20_leaves_what_is_not_a_creature() {
        let (mut w, _, p) = decapitation_world();
        let (_, model) = decapitate(&mut w, p, &[("FaceM1", false)]);
        assert!(!hidden(&model, "FaceM1"));
        assert!(w.creature(p).is_none_or(|c| !c.decapitated));
    }

    /// Every node is found by the model's own lookup (slot 0x70, 0x006A6C94, and 0x006A1146 for the helmet), handed the
    /// name as the exe spells it: a model whose lookup matches in any letter case has its lower-case nodes walked, each
    /// part to its end.
    #[test]
    fn update_head_part_visibility_0x006a6b90_finds_nodes_in_any_letter_case() {
        let (model, asked) = head_visibility(
            &[
                ("facem1", false),
                ("facem2", false),
                ("neckm1", true),
                ("helmetm1", false),
            ],
            true,
        );
        assert!(hidden(&model, "facem1"));
        assert!(hidden(&model, "facem2"));
        assert!(!hidden(&model, "neckm1"));
        assert!(hidden(&model, "helmetm1"));
        let face: Vec<&str> = asked
            .iter()
            .map(String::as_str)
            .filter(|n| n.starts_with("FaceM"))
            .collect();
        assert_eq!(face, ["FaceM1", "FaceM2", "FaceM3"]);
        assert!(asked.iter().any(|n| n == "NeckM2"));
        assert_eq!(asked.last().map(String::as_str), Some(HELMET_NODE));
    }
}
