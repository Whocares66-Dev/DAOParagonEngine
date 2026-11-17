//! An item as the movies read it: its name, icon and texts from its template and base item, kept once read.

use crate::conversation::dialogue::talks::Talks;
use crate::ui::gui::SharedTree;
use bevy::prelude::*;
use daolib_sys::{Item, ItemLoc, ItemText};
use paragon_core::gui::tree::Invoke;

/// What an item template (`.uti`) gives the views: its name, icon and description.
#[derive(Clone, Default)]
struct TemplateTexts {
    name: Option<String>,
    icon: String,
    description: Option<String>,
}

/// What a base item (bitm_base) gives the views: the name and icon an item without its own has, the equipment slots'
/// mask, the store panel, the slots a rune fits and its inventory size.
#[derive(Clone, Default)]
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
/// frame for every item shown), and the names of containers and stores read from their templates.
#[derive(Default)]
pub(crate) struct ItemCache {
    templates: std::collections::HashMap<String, TemplateTexts>,
    bases: std::collections::HashMap<i32, BaseTexts>,
    placed: std::collections::HashMap<String, String>,
    restriction: std::collections::HashMap<i32, bool>,
}

impl ItemCache {
    fn template(&mut self, install: &daolib_sys::Index, talks: &Talks, resref: &str) -> &TemplateTexts {
        self.templates.entry(resref.to_owned()).or_insert_with(|| {
            let file = install
                .read(&format!("{resref}.uti"))
                .ok()
                .and_then(|b| Item::parse(&b).ok());
            TemplateTexts {
                name: file
                    .as_ref()
                    .and_then(|g| talks.text_of(|strings| g.loc_text(ItemLoc::LocalizedName, strings))),
                icon: file
                    .as_ref()
                    .and_then(|g| g.text(ItemText::Icon))
                    .map(|i| i.trim_end_matches(".dds").to_owned())
                    .unwrap_or_default(),
                description: file
                    .as_ref()
                    .and_then(|g| talks.text_of(|strings| g.loc_text(ItemLoc::Description, strings))),
            }
        })
    }

    /// Whether an item property is a restriction (itemprps `IPType`, hash 0x4FE5E973).
    fn is_restriction(&mut self, install: &daolib_sys::Index, property: i32) -> bool {
        *self.restriction.entry(property).or_insert_with(|| {
            install
                .worksheet_cell_hashed(107, property, 0x4FE5_E973)
                .ok()
                .and_then(|c| c.number())
                .is_some_and(|n| n as i32 == paragon_core::game::items::can_use::RESTRICTION)
        })
    }

    fn base(&mut self, install: &daolib_sys::Index, talks: &Talks, base_item: i32) -> &BaseTexts {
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
                    &crate::scripting::install_data::InstallData::new(install, None),
                    base_item,
                ),
            }
        })
    }

    /// The name a container or store's template gives it (`.utp` LocName, `.utm` name), read once; `read` makes it from
    /// the template's bytes.
    pub(super) fn placed_name(
        &mut self,
        resref: &str,
        extension: &str,
        read: impl FnOnce(&[u8]) -> Option<String>,
        install: &daolib_sys::Index,
    ) -> String {
        self.placed
            .entry(format!("{resref}.{extension}"))
            .or_insert_with(|| {
                install
                    .read(&format!("{resref}.{extension}"))
                    .ok()
                    .and_then(|b| read(&b))
                    .unwrap_or_default()
            })
            .clone()
    }
}

/// An item as the inventory movie reads it: its name and icon from its template (`.uti`: Name, Icon), else its base item's
/// (bitm_base's NameStrRef and DefaultIcon).
pub(super) fn item_view(
    w: &paragon_core::world::World,
    install: &daolib_sys::Index,
    talks: &Talks,
    cache: &mut ItemCache,
    id: u32,
) -> Option<paragon_core::gui::tree::ItemView> {
    let o = w.get(id)?;
    let data = o.item.as_ref()?;
    let template = cache.template(install, talks, &o.resref).clone();
    let base = cache.base(install, talks, data.base_item).clone();
    let name = template.name.or(base.name).unwrap_or_else(|| o.tag.clone());
    let icon = if template.icon.is_empty() {
        base.icon
    } else {
        template.icon
    };
    let restrictions = data
        .props
        .properties
        .iter()
        .copied()
        .filter(|&p| cache.is_restriction(install, p))
        .collect();
    Some(paragon_core::gui::tree::ItemView {
        id,
        tag: o.tag.clone(),
        name,
        description: template.description.unwrap_or_default(),
        slots: base.slots,
        panel: base.panel,
        sub_group: data.sub_group,
        material: data.material,
        material_progress: data.material_progress,
        size: base.size,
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
        store_flag: data.trade,
        newly_acquired: data.newly_acquired,
        stacking_group: data.props.stacking_group as i32,
        recipe: data.props.crafting_recipe,
        group_size: 0,
        instance_key: Default::default(),
        infinite: data.props.infinite,
        rune_mask: base.rune_mask,
        runes: data
            .runes
            .iter()
            .map(|&r| item_view(w, install, talks, cache, r))
            .collect(),
    })
}

/// A quickbar slot's item that is gone, from the copies the slot keeps (its tag and template): the template's icon and
/// name, a stack of 0.
pub(super) fn gone_item_view(
    install: &daolib_sys::Index,
    talks: &Talks,
    cache: &mut ItemCache,
    id: u32,
    copy: &paragon_core::gui::quickbar::QuickSlot,
) -> paragon_core::gui::tree::ItemView {
    let template = cache.template(install, talks, &copy.template).clone();
    paragon_core::gui::tree::ItemView {
        id,
        tag: copy.tag.clone(),
        name: template.name.unwrap_or_else(|| copy.tag.clone()),
        icon: template.icon,
        stack: 0,
        ability: paragon_core::game::items::can_use::NO_ITEM_ABILITY,
        ..Default::default()
    }
}

/// A take that did not fit tells the inventory movie to flash its full overlay (`Inventory.FlashFullOverlay`, the
/// strings 0xB0F4C8 and 0xB0F4B4 sent by 0x004D20C0 from `CCCreature::HandleMessage` 0x006A1FD0 and 0x006A70E0; the
/// movie ignores the message argument). The container's own take (0x0074FCC0) sends none.
pub(super) fn flash_if_full(tree: &SharedTree, failed: bool) {
    if failed {
        tree.0
            .lock()
            .unwrap()
            .invokes
            .push(Invoke::new("inventory", "Inventory", "FlashFullOverlay"));
    }
}
