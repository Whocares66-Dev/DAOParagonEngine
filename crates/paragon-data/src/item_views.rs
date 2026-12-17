//! An item as the interface's movies read it, with its live name and values from the world and its icon and
//! description from the template (`.uti`) and base item (bitm_base), each read once.
//!
//! The views are what `CCItem::RegisterDataTree` (0x007546F0) publishes of an item for the inventory, store, crafting
//! and quickbar movies; the app hands them to the movies' data tree.

use crate::tables::Tables;
use crate::talk_tables::Talks;
use paragon_formats::template::Template;

/// What an item template (`.uti`) gives the views: its name, icon and description.
#[derive(Default)]
struct TemplateTexts {
    name: Option<String>,
    /// Reuse the cached text for an unchanged talk-table reference, never for a template literal.
    name_strref: Option<u32>,
    /// The template's Icon cut at its last '.', where the Icon is not empty ([`icon_stem`]).
    icon: Option<String>,
    description: Option<String>,
}

/// What a base item (bitm_base) gives the views: the name and icon an item without its own has, the equipment slots'
/// mask, the store panel, the slots a rune fits and its inventory size.
#[derive(Default)]
struct BaseTexts {
    name: Option<String>,
    icon: String,
    slots: i32,
    panel: i32,
    rune_mask: i32,
    /// `CItem::GetInventorySize` (0x00A66570), as `CCItem::RegisterDataTree` (0x007546F0) sets SizeX and SizeY from it.
    size: [i32; 2],
}

/// What the views read from the archives and the tables, kept by template and by base item (each read once, not once a
/// frame for every item shown).
#[derive(Default)]
pub struct ItemCache {
    templates: std::collections::HashMap<String, TemplateTexts>,
    bases: std::collections::HashMap<i32, BaseTexts>,
    restriction: std::collections::HashMap<i32, bool>,
    /// The icon a base item's variation names, by (base item, variation); empty where it names none.
    variation_icons: std::collections::HashMap<(i32, i32), String>,
}

/// The table of base items (bitm_base), as `CRules` numbers it.
const BASE_ITEMS: i32 = 6;

/// An item's icon (`CItem::iconName`, +0x3C of the item's data, published as the tree's `Icon`): its template's Icon,
/// cut, where the Icon is not empty (`CCItem::ReadFields` 0x007572D0 tests its size before the cut, after the variation
/// is set: an Icon that is all extension leaves the name empty), else the IconName of its variation's row in its base
/// item's Variation_Worksheet, else its base item's DefaultIcon (`Items::GetVariationNames` 0x00A665C0: the variation's
/// read at the column hash 0xBADA7B0E, the default taken while the name is still empty).
fn icon_of(template: Option<&str>, variation: &str, default: &str) -> String {
    let fallback = || if variation.is_empty() { default } else { variation };
    template.unwrap_or_else(fallback).to_owned()
}

/// A template's Icon as the item keeps it: cut at its last '.', whatever follows (`Left(rfind('.'))` in
/// `CCItem::ReadFields` 0x007572D0); whole where it has none.
fn icon_stem(icon: &str) -> &str {
    icon.rfind('.').map_or(icon, |dot| &icon[..dot])
}

impl ItemCache {
    fn ensure_template(&mut self, install: &paragon_assets::Index, talks: &Talks, resref: &str) {
        if self.templates.contains_key(resref) {
            return;
        }
        let bytes = install.read_with_campaign_fallback(&format!("{resref}.uti")).ok();
        let file = bytes.as_deref().and_then(|b| Template::parse(b).ok());
        let item = file.as_ref().map(Template::item);
        let name = item.as_ref().and_then(paragon_formats::template::Item::localized_name);
        let texts = TemplateTexts {
            name_strref: name.as_ref().filter(|n| n.strings.is_empty()).map(|n| n.strref),
            name: talks.text_of(name),
            icon: item
                .as_ref()
                .and_then(paragon_formats::template::Item::icon)
                .filter(|i| !i.is_empty())
                .map(|i| icon_stem(&i).to_owned()),
            description: item.as_ref().and_then(|g| talks.text_of(g.description())),
        };
        self.templates.insert(resref.to_owned(), texts);
    }

    /// Whether an item property is a restriction (itemprps `IPType`, hash 0x4FE5E973).
    fn is_restriction(&mut self, install: &paragon_assets::Index, property: i32) -> bool {
        *self.restriction.entry(property).or_insert_with(|| {
            install
                .worksheet_cell_hashed(107, property, 0x4FE5_E973)
                .ok()
                .and_then(|c| c.number())
                .is_some_and(|n| n as i32 == paragon_core::game::items::can_use::RESTRICTION)
        })
    }

    /// The icon a variation of a base item names (`Items::GetVariationNames` 0x00A665C0): none for variation 0 or base
    /// item 0 (the test at its head), for a base item with no Variation_Worksheet (hash 0x43B54707) or a sheet the game
    /// has not, and for a row with no IconName.
    fn ensure_variation_icon(&mut self, install: &paragon_assets::Index, base_item: i32, variation: i32) {
        self.variation_icons.entry((base_item, variation)).or_insert_with(|| {
            if variation <= 0 || base_item == 0 {
                return String::new();
            }
            install
                .worksheet_cell(BASE_ITEMS, base_item, "Variation_Worksheet")
                .ok()
                .and_then(|c| c.number())
                .and_then(|sheet| install.worksheet_cell(sheet as i32, variation, "IconName").ok())
                .and_then(|c| c.text().map(str::to_owned))
                .unwrap_or_default()
        });
    }

    fn ensure_base(&mut self, install: &paragon_assets::Index, talks: &Talks, base_item: i32) {
        self.bases.entry(base_item).or_insert_with(|| {
            let cell = |column: &str| install.worksheet_cell(6, base_item, column).ok();
            let number = |column: &str| cell(column).and_then(|c| c.number()).map_or(0, |n| n as i32);
            BaseTexts {
                name: cell("NameStrRef")
                    .and_then(|c| c.number())
                    .and_then(|n| talks.string(n as u32)),
                icon: cell("DefaultIcon")
                    .and_then(|c| c.text().map(str::to_owned))
                    .unwrap_or_default(),
                slots: number("EquippableSlots"),
                panel: number("StorePanel"),
                rune_mask: number("RuneSlots"),
                size: paragon_core::game::items::get_inventory_size(
                    &crate::install_data::InstallData::new(install, None),
                    base_item,
                ),
            }
        });
    }
}

/// The inventory movie and its name sort read the same live Name as GetName (0x0066BBA0).
pub fn item_view(
    w: &paragon_core::world::World,
    install: &paragon_assets::Index,
    talks: &Talks,
    cache: &mut ItemCache,
    id: u32,
) -> Option<paragon_core::gui::tree::ItemView> {
    let o = w.get(id)?;
    let data = w.item(id)?;
    cache.ensure_template(install, talks, &o.resref);
    cache.ensure_base(install, talks, data.base_item);
    cache.ensure_variation_icon(install, data.base_item, data.variation);
    let restrictions = data
        .props
        .properties
        .iter()
        .copied()
        .filter(|&p| cache.is_restriction(install, p))
        .collect();
    let template = &cache.templates[o.resref.as_str()];
    let base = &cache.bases[&data.base_item];
    let variation_icon = cache.variation_icons[&(data.base_item, data.variation)].as_str();
    let name = if o.name.text.is_none() && o.name.strref.is_none() {
        template
            .name
            .as_deref()
            .or(base.name.as_deref())
            .unwrap_or(&o.tag)
            .to_owned()
    } else {
        o.name.get_text(|id| {
            if template.name_strref == Some(id) {
                template.name.clone()
            } else {
                talks.string(id)
            }
        })
    };
    let icon = icon_of(template.icon.as_deref(), variation_icon, &base.icon);
    let description = template.description.clone().unwrap_or_default();
    let slots = base.slots;
    let panel = base.panel;
    let size = base.size;
    let rune_mask = base.rune_mask;
    Some(paragon_core::gui::tree::ItemView {
        id,
        tag: o.tag.clone(),
        name,
        description,
        slots,
        panel,
        sub_group: data.sub_group,
        material: data.material,
        material_progress: data.material_progress,
        size,
        properties: data.props.properties.clone(),
        powers: data.props.powers.clone(),
        restrictions,
        indestructible: data.indestructible,
        default_ammo: data.made,
        ability: data.ability,
        irremovable: data.irremovable,
        icon,
        base_item: data.base_item,
        stack: data.stack,
        cost: data.value,
        unique: data.unique,
        damaged: data.damaged,
        plot: data.plot,
        store_flag: data.store_mark.flag(),
        newly_acquired: data.newly_acquired,
        stacking_group: data.props.stacking_group as i32,
        recipe: data.props.crafting_recipe,
        group_size: 0,
        instance_key: Default::default(),
        infinite: data.props.infinite,
        rune_mask,
        runes: data
            .runes
            .iter()
            .map(|&r| item_view(w, install, talks, cache, r))
            .collect(),
    })
}

/// A quickbar slot's item that is gone, from the copies the slot keeps (its tag and template): the template's icon and
/// name, a stack of 0.
pub fn gone_item_view(
    install: &paragon_assets::Index,
    talks: &Talks,
    cache: &mut ItemCache,
    id: u32,
    copy: &paragon_core::gui::quickbar::QuickSlot,
) -> paragon_core::gui::tree::ItemView {
    cache.ensure_template(install, talks, &copy.template);
    let template = &cache.templates[copy.template.as_str()];
    paragon_core::gui::tree::ItemView {
        id,
        tag: copy.tag.clone(),
        name: template.name.clone().unwrap_or_else(|| copy.tag.clone()),
        icon: template.icon.clone().unwrap_or_default(),
        stack: 0,
        ability: paragon_core::game::items::can_use::NO_ITEM_ABILITY,
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{icon_of, icon_stem};

    /// When an item's icon is asked, the item shall answer its template's Icon cut at its last '.', where the template
    /// names one (even one the cut leaves empty); else its variation's IconName; else its base item's DefaultIcon.
    /// [`CCItem::ReadFields` 0x007572D0; `Items::GetVariationNames` 0x00A665C0: the column hash 0xBADA7B0E, the default
    /// at 0xA980657E]
    #[test]
    fn an_items_icon_is_its_templates_then_its_variations_then_its_base_items() {
        // (case, the template's Icon, the variation's IconName, the base item's DefaultIcon, the icon)
        let cases = [
            (
                "the template's own, its extension cut",
                "ico_ring.dds",
                "ico_var",
                "ico_base",
                "ico_ring",
            ),
            (
                "cut at the last dot, whatever follows",
                "ico.ring.tga",
                "ico_var",
                "ico_base",
                "ico.ring",
            ),
            (
                "no template icon: the variation's",
                "",
                "ico_var",
                "ico_base",
                "ico_var",
            ),
            ("neither: the base item's", "", "", "ico_base", "ico_base"),
            ("none at all", "", "", "", ""),
            (
                "an Icon all extension: tested before the cut, so empty",
                ".dds",
                "ico_var",
                "ico_base",
                "",
            ),
        ];
        for (case, template, variation, default, icon) in cases {
            let template = (!template.is_empty()).then(|| icon_stem(template));
            assert_eq!(icon_of(template, variation, default), icon, "{case}");
        }
    }
}
