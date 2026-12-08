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

use crate::effect;
use crate::gda::{self, Cell};
use crate::gff3;
use crate::m2da;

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

// The tables by their numbers in m2da_base, and the base types the body's builder knows by ID
// (dev/CHARACTERS.md, 0x007480B0 and 0x007480C0).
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

// itemprps' IPType: an effect, its VFX put on with it; and a visual effect alone (0x00759190).
const EFFECT_PROPERTY: i64 = 1;
const VFX_PROPERTY: i64 = 2;
const CLOTHING: i32 = 38;
const MASSIVE_NO_BOOTS: i32 = 22;

// A female's own WeaponOffset counts a fifth, and no chest counts as one of 0.02 (0x00A66B70).
const FEMALE_OFFSET: f32 = 0.2;
const NO_CHEST_OFFSET: f32 = 0.02;
const NO_OFFSET: f32 = 1e-6;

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

/// Returns the appearance slot an inventory slot's item goes in (`0x007480D0`); `None` for one that is not drawn
/// (a ring, a belt).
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
    /// Its row of `bitm_base` (table 6).
    pub base_item: i32,
    /// Its row of its base type's variation worksheet.
    pub variation: i32,
    pub material: i32,
    pub material_progress: i32,
    pub body_tint: i32,
    pub body_tint_mask: i32,
    pub tint_override: i32,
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

/// Returns what a creature template (`.utc`) says of the creature's looks, or `None` for a file that is not one.
pub fn template_of(utc: &gff3::File<'_>) -> Option<Template> {
    if utc.file_type() != "UTC" {
        return None;
    }
    let root = utc.root();
    let looks = root.child("Appearance Data")?;
    let mut creature = Template {
        appearance: whole(&looks, "Appearance_Type"),
        gender: whole(&looks, "Gender") as u8,
        head_morph: looks.text("HeadMorph").unwrap_or_default(),
        hair_color: whole(&looks, "HairColor"),
        skin_tint: whole(&looks, "SkinTint"),
        eyes_color: whole(&looks, "EyesColor"),
        body_tint: whole(&looks, "BodyTint"),
        body_tint_mask: whole(&looks, "BodyTintMask"),
        tattoo_tint: whole(&looks, "TattooTint"),
        tattoo: whole(&looks, "Tattoo"),
        head_rows: [NO_ROW; 6],
        equipment: Vec::new(),
    };
    // The head's rows (0x00748AE0): PartList's elements, at most six, each its part by its struct id and its row by
    // its PartVariation; a part none names stays NO_ROW (0xFF).
    for entry in looks.list("PartList") {
        let part = entry.id() as usize;
        if part < creature.head_rows.len() {
            creature.head_rows[part] = whole(&entry, "PartVariation") as u8;
        }
    }
    for entry in root.list("Equip_ItemList") {
        let item = entry
            .resref("TemplateResRef")
            .map_or_else(String::new, |b| String::from_utf8_lossy(b).into_owned());
        creature.equipment.push(Equipped {
            inventory_slot: entry.id() as i32,
            item,
        });
    }
    Some(creature)
}

/// Returns what an item template (`.uti`) says of the item's looks, or `None` for a file that is not one.
pub fn item_of(uti: &gff3::File<'_>) -> Option<Item> {
    if uti.file_type() != "UTI" {
        return None;
    }
    let root = uti.root();
    let properties = root
        .list("PropertiesList")
        .into_iter()
        .map(|entry| Property {
            id: whole(&entry, "PropertyID"),
            power: whole(&entry, "PropertyPower"),
        })
        .collect();
    Some(Item {
        base_item: whole(&root, "BaseItem"),
        variation: whole(&root, "ModelVariation"),
        material: whole(&root, "Material"),
        material_progress: whole(&root, "MaterialProgress"),
        body_tint: whole(&root, "BodyTint"),
        body_tint_mask: whole(&root, "BodyTintMask"),
        tint_override: whole(&root, "TintOverride"),
        properties,
    })
}

/// Returns a creature's models as the engine assembles them.
///
/// `item_of` resolves an item template by its resref name (without extension).
/// `table_of` resolves a merged data table by its number in `m2da_base` (2 `apr_base`, 6 `bitm_base`, 8 `vfx_base`,
/// 80 `naked_variation`, 81..=88 the tint tables, 91 `weaponparts`, 92 `gender`, 107 `itemprps`, and the variation
/// worksheets).
///
/// Returns `None` if the template's appearance has no row in `apr_base`.
pub fn resolve<'a>(
    creature: &Template,
    mut item_of: impl FnMut(&str) -> Option<Item>,
    mut table_of: impl FnMut(i64) -> Option<&'a m2da::Merged>,
) -> Option<Character> {
    let items = table_of(ITEMS);
    let appearances = table_of(APPEARANCES);
    let appearance = row_of(appearances, i64::from(creature.appearance))?;
    let mut context = Context {
        table_of: &mut table_of,
        items,
        appearances,
        appearance: Some(appearance),
    };
    let mut character = Character {
        head_morph: creature.head_morph.clone(),
        tints: tints_of(creature, context.table_of),
        ..Character::default()
    };
    let model_type = text(context.appearances, context.appearance, "ModelType");
    let kind = model_type
        .chars()
        .next()
        .and_then(|c| c.to_lowercase().next())
        .unwrap_or('\0');
    character.parts = kind == 'p';
    if !character.parts {
        character.model = text(context.appearances, context.appearance, "ModelName").to_lowercase();
    }
    if character.parts || kind == 'h' {
        character.prefix = prefix_of(&mut context, creature.gender);
        character.head = head_of(&mut context, creature, &mut item_of, &character.prefix, character.parts);
    }
    if character.parts {
        character.body = body_of(&mut context, creature, &mut item_of, &character.prefix);
    }
    character.weapons = weapons_of(&mut context, creature, &mut item_of);
    character.item_effects = item_effects_of(&mut context, creature, &mut item_of);
    Some(character)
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

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

struct Context<'a, 'b> {
    table_of: &'b mut dyn FnMut(i64) -> Option<&'a m2da::Merged>,
    items: Option<&'a m2da::Merged>,
    appearances: Option<&'a m2da::Merged>,
    appearance: Option<usize>,
}

struct Variation<'a> {
    worksheet: Option<&'a m2da::Merged>,
    row: Option<usize>,
}

fn row_of(table: Option<&m2da::Merged>, id: i64) -> Option<usize> {
    let id = i32::try_from(id).ok()?;
    table?.find_row(id)
}

fn text(table: Option<&m2da::Merged>, row: Option<usize>, column: &str) -> String {
    let (Some(table), Some(row)) = (table, row) else {
        return String::new();
    };
    let Some(col) = table.find_column(gda::hash(column)) else {
        return String::new();
    };
    match table.cell(row, col) {
        Some(Cell::Text(s)) => s,
        _ => String::new(),
    }
}

fn number(table: Option<&m2da::Merged>, row: Option<usize>, column: &str) -> f64 {
    let (Some(table), Some(row)) = (table, row) else {
        return 0.0;
    };
    let Some(col) = table.find_column(gda::hash(column)) else {
        return 0.0;
    };
    match table.cell(row, col) {
        Some(Cell::Int(n)) => n as f64,
        Some(Cell::Float(v)) => v,
        _ => 0.0,
    }
}

/// A template's or an item's numbers are of whichever width the toolset wrote.
fn whole(from: &gff3::Struct<'_>, label: &str) -> i32 {
    if let Some(v) = from.i32(label) {
        return v;
    }
    if let Some(v) = from.u32(label) {
        return v as i32;
    }
    if let Some(v) = from.u16(label) {
        return i32::from(v);
    }
    if let Some(v) = from.i16(label) {
        return i32::from(v);
    }
    if let Some(v) = from.u8(label) {
        return i32::from(v);
    }
    0
}

/// A part's name from a row of a variation worksheet (`0x00749200`): its `ModelType`, then `"_"` and its
/// `ModelSubType` if it has one, then its `ModelVariation`; empty for a row with no `ModelType`.
fn name_of(worksheet: Option<&m2da::Merged>, row: Option<usize>) -> String {
    let mut name = text(worksheet, row, "ModelType");
    if name.is_empty() {
        return name;
    }
    let sub = text(worksheet, row, "ModelSubType");
    if !sub.is_empty() {
        name.push('_');
        name.push_str(&sub);
    }
    name.push_str(&text(worksheet, row, "ModelVariation"));
    name.to_lowercase()
}

/// A part's name after its prefix and the underscore `"%hc%hc_"` ends with.
fn named(prefix: &str, name: &str) -> String {
    format!("{prefix}_{name}")
}

fn variation_of<'a>(context: &mut Context<'a, '_>, item: &Item) -> Variation<'a> {
    let base = row_of(context.items, i64::from(item.base_item));
    let sheet = number(context.items, base, "Variation_Worksheet") as i64;
    let worksheet = if base.is_some() && sheet != 0 {
        (context.table_of)(sheet)
    } else {
        None
    };
    let row = row_of(worksheet, i64::from(item.variation));
    Variation { worksheet, row }
}

/// The prefix of a part's name (`0x00749200`): the first letter of `apr_base`'s `ModelRace`, then the first of its
/// `ModelGenderOverride` if it has one, else the gender's letter in `gender.gda` (`m`, `f`, `n`; `0x00749020`).
/// `CAppearance::SetGender` (`0x00747B50`) stores gender as 1 when it is not 1 to 3.
fn prefix_of(context: &mut Context<'_, '_>, gender: u8) -> String {
    let gender = if (1..=3).contains(&gender) { gender } else { 1 };
    let race = text(context.appearances, context.appearance, "ModelRace");
    let mut letter = text(context.appearances, context.appearance, "ModelGenderOverride");
    if letter.is_empty() {
        let genders = (context.table_of)(GENDERS);
        letter = text(genders, row_of(genders, i64::from(gender)), "Gender");
    }
    let (Some(r), Some(l)) = (race.chars().next(), letter.chars().next()) else {
        return String::new();
    };
    let mut out = String::new();
    out.push(r);
    out.push(l);
    out.to_lowercase()
}

fn equipped_in(creature: &Template, item_of: &mut dyn FnMut(&str) -> Option<Item>, slot: Slot) -> Option<Item> {
    // The off-hand slot is the shield's or the ammunition's (0x007480D0); an off-hand item comes first.
    let mut found = None;
    for equipped in &creature.equipment {
        if slot_of(equipped.inventory_slot) != Some(slot) {
            continue;
        }
        let item = item_of(&equipped.item);
        if item.is_some() && (found.is_none() || equipped.inventory_slot == INVENTORY_OFFHAND) {
            found = item;
        }
    }
    found
}

/// The chest, gloves and boots (`0x0074B7E0`): each its item's model, or the bare body's (`naked_variation`'s row of
/// the slot, `0x0074AB40`) where the slot is empty or its variation has no row; Clothing draws the chest alone,
/// Massive with no boots no boots.
fn body_of(
    context: &mut Context<'_, '_>,
    creature: &Template,
    item_of: &mut dyn FnMut(&str) -> Option<Item>,
    prefix: &str,
) -> Vec<Part> {
    let mut body = Vec::new();
    let chest = equipped_in(creature, item_of, Slot::Chest);
    let chest_base = chest.as_ref().map_or(0, |c| c.base_item);
    let naked = (context.table_of)(NAKED_VARIATIONS);
    for slot in [Slot::Chest, Slot::Gloves, Slot::Boots] {
        if (chest_base == CLOTHING && slot != Slot::Chest) || (chest_base == MASSIVE_NO_BOOTS && slot == Slot::Boots) {
            continue;
        }
        let item = if slot == Slot::Chest {
            chest.clone()
        } else {
            equipped_in(creature, item_of, slot)
        };
        let variation = if let Some(it) = item.as_ref() {
            variation_of(context, it)
        } else {
            Variation {
                worksheet: None,
                row: None,
            }
        };
        let mut name = name_of(variation.worksheet, variation.row);
        let bare = name.is_empty();
        if bare {
            name = name_of(naked, row_of(naked, slot as i64));
        }
        if !name.is_empty() {
            body.push(Part {
                slot,
                model: named(prefix, &name),
                item: if bare { None } else { item },
            });
        }
    }
    body
}

/// The neck and the helmet, and what the helmet leaves (`0x0074B010`). A helmet is drawn only for a humanoid of parts
/// (`ModelType` starting with `P`).
fn head_of(
    context: &mut Context<'_, '_>,
    creature: &Template,
    item_of: &mut dyn FnMut(&str) -> Option<Item>,
    prefix: &str,
    helmeted: bool,
) -> Head {
    let mut head = Head::default();
    let neck = text(context.appearances, context.appearance, "Neck_Model");
    if !neck.is_empty() {
        head.neck = named(prefix, &neck.to_lowercase());
    }
    let mut part_of = |part: usize, worksheet: &str| {
        let row = creature.head_rows[part];
        let sheet = number(context.appearances, context.appearance, worksheet) as i64;
        let table = if row != NO_ROW && sheet != 0 {
            (context.table_of)(sheet)
        } else {
            None
        };
        let name = name_of(table, row_of(table, i64::from(row)));
        if name.is_empty() { name } else { named(prefix, &name) }
    };
    head.face_model = part_of(0, "Head_Worksheet");
    head.eyes_model = part_of(1, "Eyes_Worksheet");
    head.hair_model = part_of(2, "Hair_Worksheet");
    head.beard_model = part_of(3, "Beard_Worksheet");

    let helmet = if helmeted {
        equipped_in(creature, item_of, Slot::Helmet)
    } else {
        None
    };
    let Some(helmet) = helmet else {
        return head;
    };
    let variation = variation_of(context, &helmet);
    let name = name_of(variation.worksheet, variation.row);
    if !name.is_empty() {
        head.helmet = named(prefix, &name);
    }
    head.helmet_item = Some(helmet);
    head.hair = false;
    head.full_face = number(variation.worksheet, variation.row, "FullFace") != 0.0;
    if head.full_face {
        head.face = false;
        head.beard = false;
        head.lashes = false;
    }
    head
}

/// A weapon's node, from its base type's column naming a row of `weaponparts`.
fn node_of(context: &mut Context<'_, '_>, base: Option<usize>, column: &str) -> (String, bool) {
    let parts = (context.table_of)(WEAPON_PARTS);
    let id = number(context.items, base, column) as i64;
    let row = row_of(parts, id);
    (
        text(parts, row, "AttachNode"),
        number(parts, row, "WeaponOffset") != 0.0,
    )
}

/// The weapons and shields (`0x006A6940`, `0x00A66B70`): `"w_"` and the variation's name, hung sheathed from the
/// right or left hand's `Wear` node and drawn to its `Wield` node.
fn weapons_of(
    context: &mut Context<'_, '_>,
    creature: &Template,
    item_of: &mut dyn FnMut(&str) -> Option<Item>,
) -> Vec<Weapon> {
    let mut weapons = Vec::new();
    let chest = equipped_in(creature, item_of, Slot::Chest);
    let mut offset = number(context.appearances, context.appearance, "WeaponOffset") as f32;
    if creature.gender == 2 {
        offset *= FEMALE_OFFSET;
    }
    offset += chest.as_ref().map_or(NO_CHEST_OFFSET, |c| {
        number(
            context.items,
            row_of(context.items, i64::from(c.base_item)),
            "WeaponOffset",
        ) as f32
    });
    for slot in [Slot::Main, Slot::Offhand] {
        let Some(item) = equipped_in(creature, item_of, slot) else {
            continue;
        };
        let variation = variation_of(context, &item);
        let name = name_of(variation.worksheet, variation.row);
        if name.is_empty() {
            continue;
        }
        let base = row_of(context.items, i64::from(item.base_item));
        let right = slot == Slot::Main;
        let (sheathed, sheathed_offset) = node_of(context, base, if right { "WearR" } else { "WearL" });
        let (drawn, drawn_offset) = node_of(context, base, if right { "WieldR" } else { "WieldL" });
        let mut sum = offset + number(context.items, base, "WeaponOffset") as f32;
        if sum.abs() <= NO_OFFSET {
            sum = 0.0;
        }
        weapons.push(Weapon {
            slot,
            model: format!("w_{name}"),
            item,
            sheathed,
            drawn,
            offset: sum,
            sheathed_offset,
            drawn_offset,
        });
    }
    weapons
}

fn tints_of<'a>(creature: &Template, table_of: &mut dyn FnMut(i64) -> Option<&'a m2da::Merged>) -> Tints {
    let mut file = |table: i64, row: i32, column: &str| {
        let rows = table_of(table);
        text(rows, row_of(rows, i64::from(row)), column)
    };
    Tints {
        skin: file(SKIN_TINTS, creature.skin_tint, "TintFile"),
        hair: file(HAIR_TINTS, creature.hair_color, "TintFile"),
        eyes: file(EYE_TINTS, creature.eyes_color, "TintFile"),
        tattoo: file(TATTOO_TINTS, creature.tattoo_tint, "TintFile"),
        tattoo_mask: file(HEAD_TINT_MASKS, creature.tattoo, "MaskFile"),
        body: file(BODY_TINTS, creature.body_tint, "TintFile"),
        body_mask: file(BODY_TINT_MASKS, creature.body_tint_mask, "MaskFile"),
    }
}

/// An equipped item's property effects (`0x00759190`, `0x00758FD0`).
fn item_effects_of(
    context: &mut Context<'_, '_>,
    creature: &Template,
    item_of: &mut dyn FnMut(&str) -> Option<Item>,
) -> Vec<ItemEffect> {
    let mut found = Vec::new();
    let properties = (context.table_of)(ITEM_PROPERTIES);
    let effects = (context.table_of)(EFFECTS);
    let (Some(properties), Some(effects)) = (properties, effects) else {
        return found;
    };
    let mut add = |slot: i32, property: i32, vfx: i64| {
        if let Some(row) = i32::try_from(vfx).ok().and_then(|id| effect::row_of(effects, id)) {
            found.push(ItemEffect {
                inventory_slot: slot,
                property,
                effect: row,
            });
        }
    };
    for equipped in &creature.equipment {
        let Some(item) = item_of(&equipped.item) else {
            continue;
        };
        let suppressed = number(
            context.items,
            row_of(context.items, i64::from(item.base_item)),
            "SuppressPropertyVFX",
        ) != 0.0;
        let mut held: Option<Property> = None;
        let mut held_vfx: i64 = 0;
        for &property in &item.properties {
            let row = row_of(Some(properties), i64::from(property.id));
            let ip_type = number(Some(properties), row, "IPType") as i64;
            let vfx = number(Some(properties), row, "VFX") as i64;
            if vfx == 0 {
                continue;
            }
            if ip_type == EFFECT_PROPERTY {
                add(equipped.inventory_slot, property.id, vfx);
            } else if ip_type == VFX_PROPERTY && !suppressed && property.power >= held.map_or(0, |p| p.power) {
                held = Some(property);
                held_vfx = vfx;
            }
        }
        if let Some(held) = held {
            add(equipped.inventory_slot, held.id, held_vfx);
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::Arc;

    use super::*;
    use crate::gda::Table;
    use crate::gda::tests::{V, table_bytes};
    use crate::gff3::Type;

    const HEADER_SIZE: usize = 56;
    const STRUCT_SIZE: usize = 12;
    const FIELD_SIZE: usize = 12;
    const LABEL_SIZE: usize = 16;

    type FieldOf = (&'static str, Type, u32);

    fn gff3_file(
        magic: [u8; 8],
        structs: &[(u32, Vec<u32>)],
        fields: &[FieldOf],
        data: &[u8],
        lists: &[u8],
    ) -> Vec<u8> {
        let mut labels: Vec<&str> = Vec::new();
        let mut field_bytes = Vec::new();
        for (label, kind, word) in fields {
            let index = labels.iter().position(|l| l == label).unwrap_or_else(|| {
                labels.push(*label);
                labels.len() - 1
            });
            field_bytes.extend_from_slice(&(*kind as u32).to_le_bytes());
            field_bytes.extend_from_slice(&(index as u32).to_le_bytes());
            field_bytes.extend_from_slice(&word.to_le_bytes());
        }
        let mut label_bytes = Vec::new();
        for label in &labels {
            let mut padded = [0u8; LABEL_SIZE];
            padded[..label.len()].copy_from_slice(label.as_bytes());
            label_bytes.extend_from_slice(&padded);
        }
        let (mut struct_bytes, mut indices) = (Vec::new(), Vec::new());
        for (id, of) in structs {
            struct_bytes.extend_from_slice(&id.to_le_bytes());
            let word = if of.len() == 1 { of[0] } else { indices.len() as u32 };
            if of.len() != 1 {
                for index in of {
                    indices.extend_from_slice(&index.to_le_bytes());
                }
            }
            struct_bytes.extend_from_slice(&word.to_le_bytes());
            struct_bytes.extend_from_slice(&(of.len() as u32).to_le_bytes());
        }
        let parts: [(&[u8], usize); 6] = [
            (struct_bytes.as_slice(), STRUCT_SIZE),
            (field_bytes.as_slice(), FIELD_SIZE),
            (label_bytes.as_slice(), LABEL_SIZE),
            (data, 1),
            (indices.as_slice(), 1),
            (lists, 1),
        ];
        let mut out = magic.to_vec();
        let mut at = HEADER_SIZE;
        for (part, entry) in &parts {
            out.extend_from_slice(&(at as u32).to_le_bytes());
            out.extend_from_slice(&((part.len() / entry) as u32).to_le_bytes());
            at += part.len();
        }
        for (part, _) in &parts {
            out.extend_from_slice(part);
        }
        out
    }

    fn merged_table(columns: &[&str], rows: &[Vec<V>]) -> m2da::Merged {
        let table = Arc::new(Table::parse(table_bytes(columns, rows)).unwrap());
        let mut merged = m2da::Merged::new("test_");
        merged.add_part(table);
        merged
    }

    fn push_resref(data: &mut Vec<u8>, s: &str) -> u32 {
        let offset = data.len() as u32;
        data.push(s.len() as u8);
        data.extend_from_slice(s.as_bytes());
        offset
    }

    fn push_list(lists: &mut Vec<u8>, items: &[u32]) -> u32 {
        let offset = lists.len() as u32;
        lists.extend_from_slice(&(items.len() as u32).to_le_bytes());
        for item in items {
            lists.extend_from_slice(&item.to_le_bytes());
        }
        offset
    }

    #[test]
    fn slot_mapping_and_model_kind_helpers() {
        assert_eq!(slot_of(INVENTORY_MAIN), Some(Slot::Main));
        assert_eq!(slot_of(INVENTORY_OFFHAND), Some(Slot::Offhand));
        assert_eq!(slot_of(INVENTORY_AMMO), Some(Slot::Offhand));
        assert_eq!(slot_of(INVENTORY_CHEST), Some(Slot::Chest));
        assert_eq!(slot_of(INVENTORY_HEAD), Some(Slot::Helmet));
        assert_eq!(slot_of(INVENTORY_BOOTS), Some(Slot::Boots));
        assert_eq!(slot_of(INVENTORY_GLOVES), Some(Slot::Gloves));
        assert_eq!(slot_of(INVENTORY_CLOAK), Some(Slot::Cloak));
        assert_eq!(slot_of(9), None);

        assert_eq!(model_kind("S"), 1);
        assert_eq!(model_kind("w"), 2);
        assert_eq!(model_kind("H"), 4);
        assert_eq!(model_kind("Parts"), 8);
        assert_eq!(model_kind(""), 0);
        assert_eq!(model_kind("X"), 0);

        assert_eq!(kind_mask("S"), 1);
        assert_eq!(kind_mask("W"), 3);
        assert_eq!(kind_mask("H"), 7);
        assert_eq!(kind_mask("P"), 15);
        assert_eq!(kind_mask(""), 0);

        assert!(can_take_appearance(kind_mask("P"), "S"));
        assert!(can_take_appearance(kind_mask("P"), "P"));
        assert!(!can_take_appearance(kind_mask("S"), "P"));
        assert!(!can_take_appearance(kind_mask("W"), "H"));

        assert_eq!(full_face_eyes("cn_eye_glka"), "cn_eye_glk2a");
        assert_eq!(full_face_eyes("a"), "2a");
        assert_eq!(full_face_eyes(""), "");
    }

    #[test]
    fn reads_utc_template_and_uti_item() {
        let mut data = Vec::new();
        let morph_off = push_resref(&mut data, "hm_hero.mor");
        let sword_off = push_resref(&mut data, "gen_im_wep_lsw");
        let mut lists = Vec::new();
        let part_list_off = push_list(&mut lists, &[2, 3]);
        let equip_list_off = push_list(&mut lists, &[4]);

        let utc_bytes = gff3_file(
            *b"UTC V3.2",
            &[
                (0xFFFF_FFFF, vec![0, 1]),
                (0, vec![2, 3, 4, 5, 6, 7]),
                (0, vec![8]), // face row
                (2, vec![9]), // hair row
                (INVENTORY_MAIN as u32, vec![10]),
            ],
            &[
                ("Appearance Data", Type::Struct, 1),
                ("Equip_ItemList", Type::List, equip_list_off),
                ("Appearance_Type", Type::Word, 33),
                ("Gender", Type::Byte, 2),
                ("HeadMorph", Type::ResRef, morph_off),
                ("EyesColor", Type::Int, 3),
                ("SkinTint", Type::Int, 1),
                ("PartList", Type::List, part_list_off),
                ("PartVariation", Type::Byte, 4),
                ("PartVariation", Type::Byte, 7),
                ("TemplateResRef", Type::ResRef, sword_off),
            ],
            &data,
            &lists,
        );
        let utc = gff3::File::parse(&utc_bytes).unwrap();
        let tmpl = template_of(&utc).expect("template");
        assert_eq!(tmpl.appearance, 33);
        assert_eq!(tmpl.gender, 2);
        assert_eq!(tmpl.head_morph, "hm_hero.mor");
        assert_eq!(tmpl.eyes_color, 3);
        assert_eq!(tmpl.skin_tint, 1);
        assert_eq!(tmpl.head_rows, [4, NO_ROW, 7, NO_ROW, NO_ROW, NO_ROW]);
        assert_eq!(
            tmpl.equipment,
            vec![Equipped {
                inventory_slot: INVENTORY_MAIN,
                item: "gen_im_wep_lsw".into(),
            }]
        );
        assert!(item_of(&utc).is_none());

        let mut uti_lists = Vec::new();
        let props_off = push_list(&mut uti_lists, &[1]);
        let uti_bytes = gff3_file(
            *b"UTI V3.2",
            &[(0xFFFF_FFFF, vec![0, 1, 2, 3, 4]), (0, vec![5, 6])],
            &[
                ("BaseItem", Type::Int, 10),
                ("ModelVariation", Type::Byte, 5),
                ("Material", Type::Int, 2),
                ("TintOverride", Type::Int, 9),
                ("PropertiesList", Type::List, props_off),
                ("PropertyID", Type::Int, 1001),
                ("PropertyPower", Type::Int, 3),
            ],
            &[],
            &uti_lists,
        );
        let uti = gff3::File::parse(&uti_bytes).unwrap();
        let item = item_of(&uti).expect("item");
        assert_eq!(item.base_item, 10);
        assert_eq!(item.variation, 5);
        assert_eq!(item.material, 2);
        assert_eq!(item.tint_override, 9);
        assert_eq!(item.properties, vec![Property { id: 1001, power: 3 }]);
        assert!(template_of(&uti).is_none());
    }

    #[test]
    fn resolves_humanoid_body_head_weapons_tints_and_effects() {
        let mut tables: HashMap<i64, m2da::Merged> = HashMap::new();
        tables.insert(
            APPEARANCES,
            merged_table(
                &[
                    "ID",
                    "ModelType",
                    "ModelName",
                    "ModelRace",
                    "ModelGenderOverride",
                    "Neck_Model",
                    "Head_Worksheet",
                    "Eyes_Worksheet",
                    "Hair_Worksheet",
                    "Beard_Worksheet",
                    "WeaponOffset",
                ],
                &[
                    vec![
                        V::I(1),
                        V::S("P"),
                        V::S(""),
                        V::S("Human"),
                        V::S(""),
                        V::S("NCK_BasA"),
                        V::I(200),
                        V::I(201),
                        V::I(0),
                        V::I(0),
                        V::F(0.1),
                    ],
                    vec![
                        V::I(2),
                        V::S("H"),
                        V::S("CN_BDY_HrlA"),
                        V::S("Creature"),
                        V::S("N"),
                        V::S("NCK_HrlA"),
                        V::I(200),
                        V::I(0),
                        V::I(0),
                        V::I(0),
                        V::F(0.0),
                    ],
                ],
            ),
        );
        tables.insert(
            GENDERS,
            merged_table(&["ID", "Gender"], &[vec![V::I(1), V::S("M")], vec![V::I(2), V::S("F")]]),
        );
        tables.insert(
            ITEMS,
            merged_table(
                &[
                    "ID",
                    "Variation_Worksheet",
                    "WearR",
                    "WieldR",
                    "WearL",
                    "WieldL",
                    "WeaponOffset",
                    "SuppressPropertyVFX",
                ],
                &[
                    vec![
                        V::I(10),
                        V::I(300),
                        V::I(0),
                        V::I(0),
                        V::I(0),
                        V::I(0),
                        V::F(0.05),
                        V::I(0),
                    ],
                    vec![
                        V::I(11),
                        V::I(301),
                        V::I(0),
                        V::I(0),
                        V::I(0),
                        V::I(0),
                        V::F(0.0),
                        V::I(0),
                    ],
                    vec![
                        V::I(12),
                        V::I(302),
                        V::I(1),
                        V::I(2),
                        V::I(0),
                        V::I(0),
                        V::F(0.01),
                        V::I(0),
                    ],
                ],
            ),
        );
        tables.insert(
            NAKED_VARIATIONS,
            merged_table(
                &["ID", "ModelType", "ModelSubType", "ModelVariation"],
                &[
                    vec![V::I(0), V::S("ARM"), V::S("NKD"), V::S("a")],
                    vec![V::I(1), V::S("GLV"), V::S("NKD"), V::S("a")],
                    vec![V::I(2), V::S("BOO"), V::S("NKD"), V::S("a")],
                ],
            ),
        );
        tables.insert(
            WEAPON_PARTS,
            merged_table(
                &["ID", "AttachNode", "WeaponOffset"],
                &[
                    vec![V::I(1), V::S("Prop10"), V::I(1)],
                    vec![V::I(2), V::S("Prop01"), V::I(0)],
                ],
            ),
        );
        tables.insert(
            200,
            merged_table(
                &["ID", "ModelType", "ModelSubType", "ModelVariation"],
                &[vec![V::I(1), V::S("UHM"), V::S("Bas"), V::S("a")]],
            ),
        );
        tables.insert(
            201,
            merged_table(
                &["ID", "ModelType", "ModelSubType", "ModelVariation"],
                &[vec![V::I(2), V::S("EYE"), V::S("Bas"), V::S("a")]],
            ),
        );
        tables.insert(
            300,
            merged_table(
                &["ID", "ModelType", "ModelSubType", "ModelVariation"],
                &[vec![V::I(1), V::S("ARM"), V::S("Med"), V::S("d")]],
            ),
        );
        tables.insert(
            301,
            merged_table(
                &["ID", "ModelType", "ModelSubType", "ModelVariation", "FullFace"],
                &[vec![V::I(1), V::S("HLM"), V::S("Hvy"), V::S("a"), V::I(1)]],
            ),
        );
        tables.insert(
            302,
            merged_table(
                &["ID", "ModelType", "ModelSubType", "ModelVariation"],
                &[vec![V::I(3), V::S("LSW"), V::S("LS03"), V::S("a")]],
            ),
        );
        tables.insert(
            EYE_TINTS,
            merged_table(&["ID", "TintFile"], &[vec![V::I(3), V::S("Blue.tnt")]]),
        );
        tables.insert(
            ITEM_PROPERTIES,
            merged_table(
                &["ID", "IPType", "VFX"],
                &[
                    vec![V::I(100), V::I(1), V::I(50)],
                    vec![V::I(200), V::I(2), V::I(51)],
                    vec![V::I(201), V::I(2), V::I(52)],
                ],
            ),
        );
        tables.insert(
            EFFECTS,
            merged_table(
                &["ID", "Label", "ModelName1", "CrustEffect"],
                &[
                    vec![V::I(50), V::S("fire"), V::S("fxe_fire"), V::I(1)],
                    vec![V::I(51), V::S("ice_lo"), V::S("fxe_ice1"), V::I(0)],
                    vec![V::I(52), V::S("ice_hi"), V::S("fxe_ice2"), V::I(0)],
                ],
            ),
        );

        let mut items_by_name = HashMap::new();
        items_by_name.insert(
            "chest_armor",
            Item {
                base_item: 10,
                variation: 1,
                ..Item::default()
            },
        );
        items_by_name.insert(
            "full_helm",
            Item {
                base_item: 11,
                variation: 1,
                ..Item::default()
            },
        );
        items_by_name.insert(
            "longsword",
            Item {
                base_item: 12,
                variation: 3,
                properties: vec![
                    Property { id: 100, power: 1 },
                    Property { id: 200, power: 2 },
                    Property { id: 201, power: 2 }, // equal power replaces held VFX
                ],
                ..Item::default()
            },
        );

        let mut creature = Template {
            appearance: 1,
            gender: 2,
            eyes_color: 3,
            head_morph: "hf_hero.mor".into(),
            equipment: vec![
                Equipped {
                    inventory_slot: INVENTORY_CHEST,
                    item: "chest_armor".into(),
                },
                Equipped {
                    inventory_slot: INVENTORY_HEAD,
                    item: "full_helm".into(),
                },
                Equipped {
                    inventory_slot: INVENTORY_MAIN,
                    item: "longsword".into(),
                },
            ],
            ..Template::default()
        };
        creature.head_rows[0] = 1;
        creature.head_rows[1] = 2;

        let resolved =
            resolve(&creature, |name| items_by_name.get(name).cloned(), |id| tables.get(&id)).expect("resolved");

        assert!(resolved.parts);
        assert_eq!(resolved.prefix, "hf");
        assert_eq!(resolved.head_morph, "hf_hero.mor");
        assert_eq!(resolved.tints.eyes, "Blue.tnt");

        // Chest uses equipped item; gloves and boots fall back to naked_variation.
        assert_eq!(resolved.body.len(), 3);
        assert_eq!(resolved.body[0].model, "hf_arm_medd");
        assert!(resolved.body[0].item.is_some());
        assert_eq!(resolved.body[1].model, "hf_glv_nkda");
        assert!(resolved.body[1].item.is_none());
        assert_eq!(resolved.body[2].model, "hf_boo_nkda");
        assert!(resolved.body[2].item.is_none());

        // Full-face helmet hides face, hair, beard, lashes.
        assert_eq!(resolved.head.neck, "hf_nck_basa");
        assert_eq!(resolved.head.face_model, "hf_uhm_basa");
        assert_eq!(resolved.head.eyes_model, "hf_eye_basa");
        assert_eq!(resolved.head.helmet, "hf_hlm_hvya");
        assert!(resolved.head.helmet_item.is_some());
        assert!(resolved.head.full_face);
        assert!(!resolved.head.face);
        assert!(!resolved.head.hair);
        assert!(!resolved.head.beard);
        assert!(!resolved.head.lashes);

        // Female offset: 0.1 * 0.2 + 0.05 (chest) + 0.01 (weapon) = 0.08.
        assert_eq!(resolved.weapons.len(), 1);
        let w = &resolved.weapons[0];
        assert_eq!(w.model, "w_lsw_ls03a");
        assert_eq!(w.sheathed, "Prop10");
        assert_eq!(w.drawn, "Prop01");
        assert!(w.sheathed_offset);
        assert!(!w.drawn_offset);
        assert!((w.offset - 0.08).abs() < 1e-6);

        // Effects: IPType 1 (50) + highest/latest IPType 2 (52).
        assert_eq!(resolved.item_effects.len(), 2);
        assert_eq!(resolved.item_effects[0].property, 100);
        assert_eq!(resolved.item_effects[0].effect.id, 50);
        assert!(resolved.item_effects[0].effect.crust);
        assert_eq!(resolved.item_effects[1].property, 201);
        assert_eq!(resolved.item_effects[1].effect.id, 52);

        // Type H creature: single body model, head of parts, no helmet, no body parts.
        let h_creature = Template {
            appearance: 2,
            gender: 1,
            head_rows: [1, NO_ROW, NO_ROW, NO_ROW, NO_ROW, NO_ROW],
            equipment: vec![Equipped {
                inventory_slot: INVENTORY_HEAD,
                item: "full_helm".into(),
            }],
            ..Template::default()
        };
        let h_resolved = resolve(
            &h_creature,
            |name| items_by_name.get(name).cloned(),
            |id| tables.get(&id),
        )
        .expect("H resolved");
        assert!(!h_resolved.parts);
        assert_eq!(h_resolved.model, "cn_bdy_hrla");
        assert_eq!(h_resolved.prefix, "cn");
        assert!(h_resolved.body.is_empty());
        assert_eq!(h_resolved.head.neck, "cn_nck_hrla");
        assert_eq!(h_resolved.head.face_model, "cn_uhm_basa");
        assert!(h_resolved.head.helmet.is_empty());
        assert!(h_resolved.head.hair);
    }
}
