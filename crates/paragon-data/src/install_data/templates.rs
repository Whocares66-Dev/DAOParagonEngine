//! Install-backed object templates and the items they carry.

use paragon_formats::template::{InventoryEntry, Template};

/// A `.utc`'s or `.utp`'s script, VarTable, state, abilities and conversation as an area's
/// spawn reads them (templates.rs's `template_script`), with its Tag, its appearance (a creature's
/// Appearance Data/Appearance_Type, a placeable's Appearance) and its perception range
/// (ranges.gda's PrimaryRange at its PerceptionClass).
pub(super) fn object_template(
    install: &paragon_assets::Index,
    resref: &str,
) -> Option<paragon_core::world::game::ObjectTemplate> {
    let bytes = install.read(resref).ok()?;
    let creature = resref.ends_with(".utc");
    let file = Template::parse(&bytes).ok()?;
    let kind = resref.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    let t = crate::templates::script_from_template(install, &file, &kind);
    // Each kind by paragon-formats' typed view.
    let (tag, appearance) = if creature {
        let c = file.creature();
        (c.tag(), c.appearance_data().and_then(|l| l.appearance_type()))
    } else if resref.ends_with(".utp") {
        let p = file.placeable();
        (p.tag(), p.appearance().map(|v| v as i32))
    } else {
        // CreateObject's factory makes creatures and placeables only (0x006861F0).
        return None;
    };
    let appearance = appearance.unwrap_or(0);
    let mut state = t.state;
    // A placeable's BaseType, kept at its template's load in the byte +0x638 (`GetPlaceableBaseType` 0x0065EFC0).
    if !creature && let Some(base) = crate::placeable_types::base_type(install, appearance) {
        state.push(("placeable.base_type", base));
    }
    Some(paragon_core::world::game::ObjectTemplate {
        tag: tag.unwrap_or_default(),
        script: t.script,
        locals: t.locals,
        state,
        abilities: t.abilities,
        perception_range: t.perception_range,
        appearance,
        dialog: t.dialog,
        sound_set: t.sound_set,
        head_morph: t.head_morph,
    })
}

/// An item's `.uti`: its base item, material type, stack, tag, cost, flags, ability, script
/// and VarTable (its name, a LocString, is not among them).
pub(super) fn item_template(
    install: &paragon_assets::Index,
    resref: &str,
) -> Option<paragon_core::game::items::ItemTemplate> {
    let name = format!("{resref}.uti");
    let bytes = install.read_with_campaign_fallback(&name).ok()?;
    let file = Template::parse(&bytes).ok()?;
    let item = file.item();
    // `CCItem::ReadFields` (0x007572D0) reads the on-hit property's id with the default 200000 (`PUSH 0x30d40` at
    // 0x00757626) and its power with the default 0 (`PUSH 0x0` at 0x0075763D), by the labels at 0x00B1C840 and
    // 0x00B1C834, strings its code does not hold. The template is given those two defaults, for which the load adds
    // no property (0x00757657), whatever the file has (left: `make_item`'s doc,
    // crates/core/src/game/items/inventory.rs).
    let on_hit = (paragon_core::game::items::NO_ON_HIT_PROPERTY, 0);
    // Each entry's PropertyID and PropertyPower read with the default -1 (`PUSH -0x1` at 0x0075775E and 0x00757776
    // in `CCItem::ReadFields` 0x007572D0): an entry without either is passed over by the load (0x007577A0).
    let properties: Vec<(i32, i32)> = item
        .properties_list()
        .iter()
        .map(|p| (p.property_id().unwrap_or(-1), p.property_power().unwrap_or(-1)))
        .collect();
    let base_item = item.base_item().unwrap_or(0);
    let material = item.material().unwrap_or(0);
    let byte = |v: Option<u8>| i32::from(v.unwrap_or(0));
    Some(paragon_core::game::items::ItemTemplate {
        base_item,
        variation: byte(item.model_variation()),
        material,
        material_progress: item.material_progress().unwrap_or(0),
        // No item template of the install has a StackSize: one.
        stack: 1,
        tag: item.tag().unwrap_or_default(),
        cost: item.cost().unwrap_or(0),
        plot: byte(item.plot()) != 0,
        unique: byte(item.unique()) != 0,
        damaged: byte(item.damaged()) != 0,
        heraldry: byte(item.heraldry()),
        ability: item.ability_id().unwrap_or(-1),
        script: item.script().unwrap_or_default(),
        locals: crate::templates::locals_of(&item.var_table()),
        properties,
        on_hit,
        crafting_recipe: item.crafting_recipe_id().unwrap_or(0),
        sub_group: item.inv_subgroup().unwrap_or(0),
    })
}

/// A creature's `.utc` items: each Equip_ItemList entry's slot its struct ID, its set its
/// SetNumber; the ItemList's in the backpack. An entry's `.uti` is its TemplateResRef, else
/// its InventoryRes.
pub(super) fn creature_items(
    install: &paragon_assets::Index,
    resref: &str,
) -> Option<paragon_core::game::items::TemplateItems> {
    let bytes = install.read(&format!("{resref}.utc")).ok()?;
    let file = Template::parse(&bytes).ok()?;
    let creature = file.creature();
    Some(paragon_core::game::items::TemplateItems {
        equipped: template_item_list(&creature.equip_item_list(), true),
        backpack: template_item_list(&creature.item_list(), false),
    })
}

/// A placeable's `.utp` items: its ItemList, read as a creature's is (the exe's one list loader,
/// 0x00761ec0, serves both).
pub(super) fn placeable_items(
    install: &paragon_assets::Index,
    resref: &str,
) -> Vec<paragon_core::game::items::TemplateItem> {
    let Ok(bytes) = install.read(&format!("{resref}.utp")) else {
        return Vec::new();
    };
    Template::parse(&bytes).map_or_default(|file| template_item_list(&file.placeable().item_list(), false))
}

/// A creature's or placeable's list of items (`ItemList`, `Equip_ItemList`; the entry reader
/// `CCItem::LoadFromListEntry` 0x00753800: TemplateResRef, else InventoryRes, then its StackSize, Droppable and
/// Stealable 0x00753710), through the typed view: each entry's `.uti` its TemplateResRef, else its InventoryRes (no
/// creature or placeable template of the install has an InventoryRes); its slot its GFF3 struct ID, its StackSize,
/// Droppable and Stealable, and an equipped item's set its SetNumber (`LoadEquipItemList` 0x006BCC30; -1 for a carried
/// one).
fn template_item_list(entries: &[InventoryEntry<'_>], equipped: bool) -> Vec<paragon_core::game::items::TemplateItem> {
    entries
        .iter()
        .filter_map(|e| {
            let resref = e.resource().filter(|r| !r.is_empty())?;
            Some(paragon_core::game::items::TemplateItem {
                resref: resref.to_ascii_lowercase(),
                stack: e.stack_size(),
                slot: e.id() as i32,
                set: e.set_number().filter(|_| equipped).unwrap_or(-1),
                // An entry without the field leaves the item as its template made it (`CCItem::ReadEntryFields`
                // 0x00753710 reads each with the item's own as the default).
                droppable: e.droppable().map(|v| v != 0),
                stealable: e.stealable().map(|v| v != 0),
                // The schema's entry has no Infinite.
                infinite: None,
            })
        })
        .collect()
}
