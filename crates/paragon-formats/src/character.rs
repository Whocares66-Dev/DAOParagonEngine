//! A creature's models as the engine assembles them, from its template and its items through the game's data tables,
//! over bytes: a humanoid's body parts, the bare body where a slot is empty, the helmet and what it hides of the head,
//! the weapons and the nodes they hang from, or a creature's one model where it is not built from parts.
//!
//! Sources: DAOLib's reading (`src/dao/core/Character.h`, `Character.cpp`, `dev/CHARACTERS.md`) and the exe's
//! appearance and equipment builders it cites (`0x007480B0`, `0x007480C0`, `0x007480D0`, `0x007490D0`, `0x00749200`,
//! `0x0074AB40`, `0x0074B010`, `0x0074B7E0`, `0x006A6940`, `0x00A66B70`, `0x00759190`, `0x00758FD0`, `0x00674C80`).
//!
//! The head's own models (face, eyes, hair, beard, lashes) are its morph's ([`crate::morph`], the template's
//! `head_morph`); this says which of them a helmet leaves. Model names are lower case and without the level of
//! detail's `"_0"`.

mod appearance;
mod templates;
#[cfg(test)]
mod tests;

pub use self::appearance::{
    FEMALE_WEAPON_OFFSET, NO_CHEST_WEAPON_OFFSET, WEAPON_OFFSET_SCALED_GENDER, WEAPON_PUSH_TOLERANCE, resolve,
    resolve_equipment, weapon_offset,
};
pub use self::templates::{appearance_of, item_of, template_of};

use crate::effect;

/// The scripts' `INVENTORY_SLOT_*` constants, as a template's equipment list numbers its items.
pub const INVENTORY_MAIN: i32 = 0;
pub const INVENTORY_OFFHAND: i32 = 1;
pub const INVENTORY_AMMO: i32 = 2;
pub const INVENTORY_CHEST: i32 = 4;
pub const INVENTORY_HEAD: i32 = 5;
pub const INVENTORY_BOOTS: i32 = 6;
pub const INVENTORY_GLOVES: i32 = 7;
pub const INVENTORY_CLOAK: i32 = 8;

/// A head part's row that names no part.
pub const NO_ROW: u8 = 0xFF;

// The tables by their numbers in m2da_base (dev/CHARACTERS.md).
const APPEARANCES: i64 = 2;
const ITEMS: i64 = 6;
const EFFECTS: i64 = 8;
const NAKED_VARIATIONS: i64 = 80;
const HEAD_TINT_MASKS: i64 = 81;
const BODY_TINT_MASKS: i64 = 82;
const EYE_TINTS: i64 = 83;
const HAIR_TINTS: i64 = 84;
const SKIN_TINTS: i64 = 85;
const TATTOO_TINTS: i64 = 86;
const BODY_TINTS: i64 = 88;
const WEAPON_PARTS: i64 = 91;
const GENDERS: i64 = 92;
const ITEM_PROPERTIES: i64 = 107;

/// The engine's appearance slots, which the parts and weapons below are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[repr(i32)]
pub enum Slot {
    #[default]
    Chest = 0,
    Gloves = 1,
    Boots = 2,
    Main = 3,
    Offhand = 4,
    Helmet = 5,
    Cloak = 6,
}

/// `CAppearance::SlotOfInventorySlot` (0x007480D0): the appearance slot for an inventory slot,
/// or `None` for an item that is not drawn (a ring, a belt).
pub fn slot_of(inventory_slot: i32) -> Option<Slot> {
    match inventory_slot {
        INVENTORY_CHEST => Some(Slot::Chest),
        INVENTORY_GLOVES => Some(Slot::Gloves),
        INVENTORY_BOOTS => Some(Slot::Boots),
        INVENTORY_MAIN => Some(Slot::Main),
        INVENTORY_OFFHAND | INVENTORY_AMMO => Some(Slot::Offhand),
        INVENTORY_HEAD => Some(Slot::Helmet),
        INVENTORY_CLOAK => Some(Slot::Cloak),
        _ => None,
    }
}

/// One equipped entry of a creature template's `Equip_ItemList`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Equipped {
    /// The list entry's struct id (one of `INVENTORY_*`).
    pub inventory_slot: i32,
    /// The item template's (`.uti`) name, without its extension.
    pub item: String,
}

/// What a creature template (`.utc`) says of how the creature looks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Template {
    /// Its row of `apr_base` (table 2).
    pub appearance: i32,
    /// `1` male, `2` female, `3` other.
    pub gender: u8,
    /// A `.mor`, with its extension; empty for none.
    pub head_morph: String,
    // Its tints and colours as written, rows of the tint tables the morph's own arrays come from.
    pub hair_color: i32,
    pub skin_tint: i32,
    pub eyes_color: i32,
    pub body_tint: i32,
    pub body_tint_mask: i32,
    pub tattoo_tint: i32,
    pub tattoo: i32,
    /// Each head part's row of its worksheet (face, eyes, hair, beard, neck, lashes), as the template's `PartList`
    /// gives them; [`NO_ROW`] for a part it does not name.
    pub head_rows: [u8; 6],
    pub equipment: Vec<Equipped>,
}

impl Default for Template {
    fn default() -> Self {
        Self {
            appearance: 0,
            gender: 1,
            head_morph: String::new(),
            hair_color: 0,
            skin_tint: 0,
            eyes_color: 0,
            body_tint: 0,
            body_tint_mask: 0,
            tattoo_tint: 0,
            tattoo: 0,
            head_rows: [NO_ROW; 6],
            equipment: Vec::new(),
        }
    }
}

/// One of an item's properties, as its template lists them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Property {
    /// Its row of `itemprps` (table 107).
    pub id: i32,
    pub power: i32,
}

/// What an item template (`.uti`) says of how the item looks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Item {
    /// The `.uti`'s name in lower case, without its extension. Empty for an item made without a template.
    pub template: String,
    /// Its row of `bitm_base` (table 6).
    pub base_item: i32,
    /// Its row of its base type's variation worksheet.
    pub variation: i32,
    pub material: i32,
    pub material_progress: i32,
    pub body_tint: i32,
    pub body_tint_mask: i32,
    pub tint_override: i32,
    pub heraldry: i32,
    /// `PropertiesList`, in its order.
    pub properties: Vec<Property>,
}

/// One of a humanoid's body parts: its model, and the item it is of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub slot: Slot,
    /// E.g. `"hm_arm_medd"`.
    pub model: String,
    /// `None` for the bare body (`naked_variation`).
    pub item: Option<Item>,
}

/// A weapon or a shield, and where on the body it hangs.
#[derive(Clone, Debug, PartialEq)]
pub struct Weapon {
    pub slot: Slot,
    /// E.g. `"w_lsw_ls03a"`.
    pub model: String,
    pub item: Item,
    /// The node it hangs from sheathed, as it is first hung: e.g. `"Prop10"`.
    pub sheathed: String,
    /// The node it hangs from drawn, as an equip event moves it: e.g. `"Prop01"`.
    pub drawn: String,
    /// How far it is moved off the body along the creature's `+Y`, where the node's `weaponparts` row asks for it
    /// (the back): `sheathed_offset` and `drawn_offset` say which; `0.0` where it is not.
    pub offset: f32,
    pub sheathed_offset: bool,
    pub drawn_offset: bool,
}

impl Default for Weapon {
    fn default() -> Self {
        Self {
            slot: Slot::Main,
            model: String::new(),
            item: Item::default(),
            sheathed: String::new(),
            drawn: String::new(),
            offset: 0.0,
            sheathed_offset: false,
            drawn_offset: false,
        }
    }
}

/// A visual effect an equipped item's property puts on it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ItemEffect {
    /// The item's inventory slot, as the template's equipment list numbers it.
    pub inventory_slot: i32,
    /// The property's row of `itemprps` (table 107).
    pub property: i32,
    /// Its VFX's row of `vfx_base` (table 8): the model, and whether it is a crust.
    pub effect: effect::Row,
}

/// What a helmet leaves of the head.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Head {
    /// `apr_base`'s `Neck_Model` with the prefix; empty for none. Always drawn, skin-tinted like the face, under the
    /// head and collar: its cap shows only where the head is gone.
    pub neck: String,
    /// Empty for none.
    pub helmet: String,
    /// The helmet's item, for its material and tint as a body part's; `None` with no helmet.
    pub helmet_item: Option<Item>,
    /// The helmet's worksheet row's `FullFace`: only the eyes are drawn.
    pub full_face: bool,
    pub face: bool,
    /// `false` under any helmet.
    pub hair: bool,
    pub beard: bool,
    pub lashes: bool,
    /// The face's, eyes', hair's and beard's models by the template's rows of `apr_base`'s
    /// `Head`/`Eyes`/`Hair`/`Beard_Worksheet`; empty where the template gives no row.
    pub face_model: String,
    pub eyes_model: String,
    pub hair_model: String,
    pub beard_model: String,
}

impl Default for Head {
    fn default() -> Self {
        Self {
            neck: String::new(),
            helmet: String::new(),
            helmet_item: None,
            full_face: false,
            face: true,
            hair: true,
            beard: true,
            lashes: true,
            face_model: String::new(),
            eyes_model: String::new(),
            hair_model: String::new(),
            beard_model: String::new(),
        }
    }
}

/// The tint files the template's tint fields name, each its row's file in its tint table, as the table writes it
/// (`"Blue.tnt"`, `"CN_HED_HLKa_0t.dds"`); empty for row 0 (`INVALID`), a row the table has not, or one with none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tints {
    /// `SkinTint`'s row of `skin_tints` (85).
    pub skin: String,
    /// `HairColor`'s of `hair_tints` (84).
    pub hair: String,
    /// `EyesColor`'s of `eye_tints` (83).
    pub eyes: String,
    /// `TattooTint`'s of `tattoo_tints` (86).
    pub tattoo: String,
    /// `Tattoo`'s of `head_tint_masks` (81), a mask texture.
    pub tattoo_mask: String,
    /// `BodyTint`'s of `body_tints` (88).
    pub body: String,
    /// `BodyTintMask`'s of `body_tint_masks` (82), a mask texture.
    pub body_mask: String,
}

/// A creature's resolved models, head, tints, weapons and item property effects.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Character {
    /// `true` for a humanoid whose body is built from parts (`apr_base`'s `ModelType` starting with `P`); `false` for
    /// a body of one model: `H` (which has a head of parts), `S` or `W`.
    pub parts: bool,
    /// A body of one model's: `apr_base`'s `ModelName`.
    pub model: String,
    /// Race and gender letters before a part's name: `"hm"`; for `P` and `H`.
    pub prefix: String,
    /// Chest, gloves and boots, as many as are drawn; `P` only.
    pub body: Vec<Part>,
    pub weapons: Vec<Weapon>,
    pub head: Head,
    /// The template's `HeadMorph`.
    pub head_morph: String,
    /// Resolved tint files (for a creature of one model too).
    pub tints: Tints,
    /// Every equipped item's property effects, in the equipment list's order, then the properties'; in any slot, so a
    /// ring's or Shale's crystals' as well as a weapon's.
    pub item_effects: Vec<ItemEffect>,
}

/// Returns the kind of a model type (`apr_base`'s `ModelType`) by its first letter in any case:
/// `s` -> 1, `w` -> 2, `h` -> 4, `p` -> 8; `0` for any other.
pub fn model_kind(model_type: &str) -> u8 {
    let Some(first) = model_type.chars().next() else {
        return 0;
    };
    match first.to_ascii_lowercase() {
        's' => 1,
        'w' => 2,
        'h' => 4,
        'p' => 8,
        _ => 0,
    }
}

/// Returns the kinds a creature can take: those of the model type it was first made with and every lower one
/// (`S` -> 1, `W` -> 3, `H` -> 7, `P` -> 15). A later appearance does not change it.
pub fn kind_mask(model_type: &str) -> u8 {
    let kind = model_kind(model_type);
    if kind == 0 { 0 } else { (kind << 1) - 1 }
}

/// Returns `true` if a creature with `mask` may take an appearance of `model_type`, as `SetAppearanceType`
/// (`0x00674C80`) allows it: a humanoid (15) may become a bear (`S` or `W`); a beast may not become a humanoid.
pub fn can_take_appearance(mask: u8, model_type: &str) -> bool {
    (mask & model_kind(model_type)) != 0
}

/// Returns the eyes' model a full-face helmet swaps in: a `'2'` before its last character,
/// `"cn_eye_glka"` becoming `"cn_eye_glk2a"`.
pub fn full_face_eyes(eyes: &str) -> String {
    let Some((last_idx, last_char)) = eyes.char_indices().next_back() else {
        return String::new();
    };
    let mut swapped = String::with_capacity(eyes.len() + 1);
    swapped.push_str(&eyes[..last_idx]);
    swapped.push('2');
    swapped.push(last_char);
    swapped
}
