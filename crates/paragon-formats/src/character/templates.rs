use super::{Equipped, Item, NO_ROW, Property, Template};
use crate::gff3;

/// Returns what a creature template (`.utc`) says of the creature's looks, or `None` for a file that is not one.
pub fn template_of(utc: &gff3::File<'_>) -> Option<Template> {
    let mut creature = appearance_of(utc)?;
    // CAppearance::LoadFromCreatureTemplate (0x006A4F00) skips SetNumber 1.
    // LoadEquipItemList still loads both sets into the creature's inventory.
    for entry in utc.root().list("Equip_ItemList") {
        let entry = crate::template::InventoryEntry::of(entry);
        if !entry.in_starting_set() {
            continue;
        }
        if let Some(item) = entry.resource() {
            creature.equipment.push(Equipped {
                inventory_slot: entry.id() as i32,
                item,
            });
        }
    }
    Some(creature)
}

/// The creature's face and body before any equipment is applied.
pub fn appearance_of(utc: &gff3::File<'_>) -> Option<Template> {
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
        template: String::new(),
        base_item: whole(&root, "BaseItem"),
        variation: whole(&root, "ModelVariation"),
        material: whole(&root, "Material"),
        material_progress: whole(&root, "MaterialProgress"),
        body_tint: whole(&root, "BodyTint"),
        body_tint_mask: whole(&root, "BodyTintMask"),
        tint_override: whole(&root, "TintOverride"),
        heraldry: root.u8("Heraldry").map_or(0, i32::from),
        properties,
    })
}

/// Returns a creature's models as the engine assembles them.
///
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
