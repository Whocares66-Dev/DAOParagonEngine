use super::{
    APPEARANCES, BODY_TINT_MASKS, BODY_TINTS, Character, EFFECTS, EYE_TINTS, GENDERS, HAIR_TINTS, HEAD_TINT_MASKS,
    Head, INVENTORY_OFFHAND, ITEM_PROPERTIES, ITEMS, Item, ItemEffect, NAKED_VARIATIONS, NO_ROW, Part, Property,
    SKIN_TINTS, Slot, TATTOO_TINTS, Template, Tints, WEAPON_PARTS, Weapon, slot_of,
};
use crate::effect;
use crate::gda::{self, Cell};
use crate::m2da;

// itemprps' IPType: an effect, its VFX put on with it; and a visual effect alone (0x00759190).
const EFFECT_PROPERTY: i64 = 1;
const VFX_PROPERTY: i64 = 2;

// Base types the body's builder knows by ID (0x007480B0 and 0x007480C0).
const CLOTHING: i32 = 38;
const MASSIVE_NO_BOOTS: i32 = 22;

/// The gender whose appearance's WeaponOffset is scaled (`CMP byte ptr [EBP + 0x14], 0x2` at 0x00A66CA0): female.
pub const WEAPON_OFFSET_SCALED_GENDER: i32 = 2;
/// What a female's appearance's WeaponOffset is multiplied by: the float at 0x00C1CF34 (`FLD` at 0x00A66CA6), 0.2 as
/// DAOLib read it (dev/CHARACTERS.md, "Where a weapon hangs"; `kFemaleOffset` in its Character.cpp).
pub const FEMALE_WEAPON_OFFSET: f32 = 0.2;
/// What the chest counts where its slot's base item has no WeaponOffset cell (nothing worn there): the float at
/// 0x00C1CF30 (`FLD` at 0x00A66CB7), 0.02 as DAOLib read it (dev/CHARACTERS.md; `kNoChestOffset`), clothing's own
/// value.
pub const NO_CHEST_WEAPON_OFFSET: f32 = 0.02;

/// Part of `AnimBaseWield::AttachWeaponToNode` (0x00A66B70): the distance it pushes a
/// weapon off the body (0x00A66C4D-0x00A66D06), each argument a `WeaponOffset` cell (column 0x15A045B8), none where the
/// row has no such cell. `node` is the boolean of the node's weaponparts row (table 0x5B, `CRules::GetBool` at
/// 0x00A66C6E): unset or missing, the push is 0 whatever the rest hold (`JZ 0x00a66d0a` at 0x00A66C78). Else it is the
/// sum of `appearance`, apr_base's at the appearance's row (0 without the cell; times [`FEMALE_WEAPON_OFFSET`] for
/// gender [`WEAPON_OFFSET_SCALED_GENDER`]), `chest`, bitm_base's at the chest slot's base item
/// ([`NO_CHEST_WEAPON_OFFSET`] without the cell), and `weapon`, bitm_base's at the weapon slot's base item (0 without
/// the cell), added in the exe's order (0x00A66CFA-0x00A66D02).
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
    let equipment: Vec<_> = creature
        .equipment
        .iter()
        .filter_map(|entry| item_of(&entry.item).map(|item| (entry.inventory_slot, item)))
        .collect();
    let resolved = resolve_equipment(creature, &equipment, |id| {
        Ok::<_, std::convert::Infallible>(table_of(id))
    });
    match resolved {
        Ok(character) => character,
        Err(never) => match never {},
    }
}

/// Resolves a creature with its already loaded equipment, in inventory list order, and fallible worksheet lookups.
pub fn resolve_equipment<'a, E>(
    creature: &Template,
    equipment: &[(i32, Item)],
    mut table_of: impl FnMut(i64) -> Result<Option<&'a m2da::Merged>, E>,
) -> Result<Option<Character>, E> {
    let items = table_of(ITEMS)?;
    let appearances = table_of(APPEARANCES)?;
    let Some(appearance) = row_of(appearances, i64::from(creature.appearance)) else {
        return Ok(None);
    };
    let mut context = Context {
        table_of: &mut table_of,
        items,
        appearances,
        appearance: Some(appearance),
    };
    let mut character = Character {
        head_morph: creature.head_morph.clone(),
        tints: tints_of(creature, context.table_of)?,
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
        character.model = lowercase(text(context.appearances, context.appearance, "ModelName"));
    }
    if character.parts || kind == 'h' {
        character.prefix = prefix_of(&mut context, creature.gender)?;
        character.head = head_of(&mut context, creature, equipment, &character.prefix, character.parts)?;
    }
    let chest = equipped_in(equipment, Slot::Chest);
    if character.parts {
        character.body = body_of(&mut context, equipment, chest, &character.prefix)?;
    }
    character.weapons = weapons_of(&mut context, equipment, chest, creature.gender)?;
    character.item_effects = item_effects_of(&mut context, equipment)?;
    Ok(Some(character))
}

type TableLookup<'a, 'b, E> = &'b mut dyn FnMut(i64) -> Result<Option<&'a m2da::Merged>, E>;

struct Context<'a, 'b, E> {
    table_of: TableLookup<'a, 'b, E>,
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

fn numeric_cell(table: Option<&m2da::Merged>, row: Option<usize>, column: &str) -> Option<f64> {
    let table = table?;
    let col = table.find_column(gda::hash(column))?;
    match table.cell(row?, col) {
        Some(Cell::Int(n)) => Some(n as f64),
        Some(Cell::Float(v)) => Some(v),
        _ => None,
    }
}

fn number(table: Option<&m2da::Merged>, row: Option<usize>, column: &str) -> f64 {
    numeric_cell(table, row, column).unwrap_or_default()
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
    lowercase(name)
}

fn lowercase(mut text: String) -> String {
    if text.is_ascii() {
        text.make_ascii_lowercase();
        text
    } else {
        text.to_lowercase()
    }
}

/// A part's name after its prefix and the underscore `"%hc%hc_"` ends with.
fn named(prefix: &str, name: &str) -> String {
    format!("{prefix}_{name}")
}

fn variation_of<'a, E>(context: &mut Context<'a, '_, E>, item: &Item) -> Result<Variation<'a>, E> {
    let base = row_of(context.items, i64::from(item.base_item));
    let sheet = number(context.items, base, "Variation_Worksheet") as i64;
    let worksheet = if base.is_some() && sheet != 0 {
        (context.table_of)(sheet)?
    } else {
        None
    };
    let row = row_of(worksheet, i64::from(item.variation));
    Ok(Variation { worksheet, row })
}

/// The prefix of a part's name (`0x00749200`): the first letter of `apr_base`'s `ModelRace`, then the first of its
/// `ModelGenderOverride` if it has one, else the gender's letter in `gender.gda` (`m`, `f`, `n`; `0x00749020`).
/// `CAppearance::SetGender` (`0x00747B50`) stores gender as 1 when it is not 1 to 3.
fn prefix_of<E>(context: &mut Context<'_, '_, E>, gender: u8) -> Result<String, E> {
    let gender = if (1..=3).contains(&gender) { gender } else { 1 };
    let race = text(context.appearances, context.appearance, "ModelRace");
    let mut letter = text(context.appearances, context.appearance, "ModelGenderOverride");
    if letter.is_empty() {
        let genders = (context.table_of)(GENDERS)?;
        letter = text(genders, row_of(genders, i64::from(gender)), "Gender");
    }
    let (Some(r), Some(l)) = (race.chars().next(), letter.chars().next()) else {
        return Ok(String::new());
    };
    Ok(lowercase(format!("{r}{l}")))
}

fn equipped_in(equipment: &[(i32, Item)], slot: Slot) -> Option<&Item> {
    // The off-hand slot is the shield's or the ammunition's (0x007480D0); an off-hand item comes first.
    let mut found = None;
    for (inventory_slot, item) in equipment {
        if slot_of(*inventory_slot) == Some(slot) && (found.is_none() || *inventory_slot == INVENTORY_OFFHAND) {
            found = Some(item);
        }
    }
    found
}

/// The chest, gloves and boots (`0x0074B7E0`): each its item's model, or the bare body's (`naked_variation`'s row of
/// the slot, `0x0074AB40`) where the slot is empty or its variation has no row; Clothing draws the chest alone,
/// Massive with no boots no boots.
fn body_of<E>(
    context: &mut Context<'_, '_, E>,
    equipment: &[(i32, Item)],
    chest: Option<&Item>,
    prefix: &str,
) -> Result<Vec<Part>, E> {
    let mut body = Vec::new();
    let slots = [Slot::Chest, Slot::Gloves, Slot::Boots];
    let count = match chest.map(|item| item.base_item) {
        Some(CLOTHING) => 1,
        Some(MASSIVE_NO_BOOTS) => 2,
        _ => slots.len(),
    };
    for &slot in &slots[..count] {
        let mut item = if slot == Slot::Chest {
            chest
        } else {
            equipped_in(equipment, slot)
        };
        let mut name = String::new();
        if let Some(worn) = item {
            let variation = variation_of(context, worn)?;
            name = name_of(variation.worksheet, variation.row);
        }
        if name.is_empty() {
            let naked = (context.table_of)(NAKED_VARIATIONS)?;
            name = name_of(naked, row_of(naked, slot as i64));
            item = None;
        }
        if !name.is_empty() {
            body.push(Part {
                slot,
                model: named(prefix, &name),
                item: item.cloned(),
            });
        }
    }
    Ok(body)
}

/// The neck and the helmet, and what the helmet leaves (`0x0074B010`). A helmet is drawn only for a humanoid of parts
/// (`ModelType` starting with `P`).
fn head_of<E>(
    context: &mut Context<'_, '_, E>,
    creature: &Template,
    equipment: &[(i32, Item)],
    prefix: &str,
    helmeted: bool,
) -> Result<Head, E> {
    let mut head = Head::default();
    let neck = text(context.appearances, context.appearance, "Neck_Model");
    if !neck.is_empty() {
        head.neck = named(prefix, &lowercase(neck));
    }
    let mut part_of = |part: usize, worksheet: &str| -> Result<String, E> {
        let row = creature.head_rows[part];
        let sheet = number(context.appearances, context.appearance, worksheet) as i64;
        let table = if row != NO_ROW && sheet != 0 {
            (context.table_of)(sheet)?
        } else {
            None
        };
        let name = name_of(table, row_of(table, i64::from(row)));
        Ok(if name.is_empty() { name } else { named(prefix, &name) })
    };
    head.face_model = part_of(0, "Head_Worksheet")?;
    head.eyes_model = part_of(1, "Eyes_Worksheet")?;
    head.hair_model = part_of(2, "Hair_Worksheet")?;
    head.beard_model = part_of(3, "Beard_Worksheet")?;

    let helmet = if helmeted {
        equipped_in(equipment, Slot::Helmet)
    } else {
        None
    };
    let Some(helmet) = helmet else {
        return Ok(head);
    };
    let variation = variation_of(context, helmet)?;
    let name = name_of(variation.worksheet, variation.row);
    if !name.is_empty() {
        head.helmet = named(prefix, &name);
    }
    head.helmet_item = Some(helmet.clone());
    head.hair = false;
    head.full_face = number(variation.worksheet, variation.row, "FullFace") != 0.0;
    if head.full_face {
        head.face = false;
        head.beard = false;
        head.lashes = false;
    }
    Ok(head)
}

/// A weapon's node, from its base type's column naming a row of `weaponparts`.
fn node_of<E>(context: &mut Context<'_, '_, E>, base: Option<usize>, column: &str) -> Result<(String, bool), E> {
    let parts = (context.table_of)(WEAPON_PARTS)?;
    let id = number(context.items, base, column) as i64;
    let row = row_of(parts, id);
    Ok((
        text(parts, row, "AttachNode"),
        number(parts, row, "WeaponOffset") != 0.0,
    ))
}

/// The weapons and shields (`0x006A6940`, `0x00A66B70`): `"w_"` and the variation's name, hung sheathed from the
/// right or left hand's `Wear` node and drawn to its `Wield` node.
fn weapons_of<E>(
    context: &mut Context<'_, '_, E>,
    equipment: &[(i32, Item)],
    chest: Option<&Item>,
    gender: u8,
) -> Result<Vec<Weapon>, E> {
    let mut weapons = Vec::new();
    let appearance = numeric_cell(context.appearances, context.appearance, "WeaponOffset").map(|v| v as f32);
    let items = context.items;
    let offset = |base| numeric_cell(items, base, "WeaponOffset").map(|v| v as f32);
    let chest = chest.and_then(|item| offset(row_of(context.items, i64::from(item.base_item))));
    for slot in [Slot::Main, Slot::Offhand] {
        let Some(item) = equipped_in(equipment, slot) else {
            continue;
        };
        let variation = variation_of(context, item)?;
        let name = name_of(variation.worksheet, variation.row);
        if name.is_empty() {
            continue;
        }
        let base = row_of(context.items, i64::from(item.base_item));
        let right = slot == Slot::Main;
        let (sheathed, sheathed_offset) = node_of(context, base, if right { "WearR" } else { "WearL" })?;
        let (drawn, drawn_offset) = node_of(context, base, if right { "WieldR" } else { "WieldL" })?;
        let mut sum = weapon_offset(
            Some(sheathed_offset || drawn_offset),
            i32::from(gender),
            appearance,
            chest,
            offset(base),
        );
        if sum.abs() <= WEAPON_PUSH_TOLERANCE {
            sum = 0.0;
        }
        weapons.push(Weapon {
            slot,
            model: format!("w_{name}"),
            item: item.clone(),
            sheathed,
            drawn,
            offset: sum,
            sheathed_offset,
            drawn_offset,
        });
    }
    Ok(weapons)
}

fn tints_of<E>(creature: &Template, table_of: TableLookup<'_, '_, E>) -> Result<Tints, E> {
    let mut file = |table: i64, row: i32, column: &str| -> Result<String, E> {
        let rows = table_of(table)?;
        Ok(text(rows, row_of(rows, i64::from(row)), column))
    };
    Ok(Tints {
        skin: file(SKIN_TINTS, creature.skin_tint, "TintFile")?,
        hair: file(HAIR_TINTS, creature.hair_color, "TintFile")?,
        eyes: file(EYE_TINTS, creature.eyes_color, "TintFile")?,
        tattoo: file(TATTOO_TINTS, creature.tattoo_tint, "TintFile")?,
        tattoo_mask: file(HEAD_TINT_MASKS, creature.tattoo, "MaskFile")?,
        body: file(BODY_TINTS, creature.body_tint, "TintFile")?,
        body_mask: file(BODY_TINT_MASKS, creature.body_tint_mask, "MaskFile")?,
    })
}

/// An equipped item's property effects (`0x00759190`, `0x00758FD0`).
fn item_effects_of<E>(context: &mut Context<'_, '_, E>, equipment: &[(i32, Item)]) -> Result<Vec<ItemEffect>, E> {
    let mut found = Vec::new();
    let properties = (context.table_of)(ITEM_PROPERTIES)?;
    let effects = (context.table_of)(EFFECTS)?;
    let (Some(properties), Some(effects)) = (properties, effects) else {
        return Ok(found);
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
    for &(inventory_slot, ref item) in equipment {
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
                add(inventory_slot, property.id, vfx);
            } else if ip_type == VFX_PROPERTY && !suppressed && property.power >= held.map_or(0, |p| p.power) {
                held = Some(property);
                held_vfx = vfx;
            }
        }
        if let Some(held) = held {
            add(inventory_slot, held.id, held_vfx);
        }
    }
    Ok(found)
}
