use super::Element;
use crate::game::items::{SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO, active_set, item_props};
use crate::world::World;

pub(super) fn equipped_items(world: &World, hero: u32) -> Option<Element> {
    let active = active_set(world, hero);
    let mut equipped = Element::new("EquippedItems");
    equipped.set_attribute("ActiveSet", active);
    let held = world.holdings(hero)?;
    let worn = held.equipped.iter().map(|(&slot, &item)| (slot, item, false));
    let stored = held.weapon_sets.iter().map(|(&(_, slot), &item)| (slot, item, true));
    for (slot, item, stored) in worn.chain(stored) {
        let Some(o) = world.get(item) else { continue };
        let mut e = Element::new("Slot");
        e.set_attribute("Index", slot);
        if [SLOT_MAIN, SLOT_OFFHAND, SLOT_RANGEDAMMO].contains(&slot) {
            let set = if stored { i32::from(active == 0) } else { active };
            e.set_attribute("Set", set);
        }
        e.set_text_attribute("ResRef", o.tag.as_str());
        let stack = world.item(item).map_or(0, |i| i.stack);
        if stack > 1 {
            e.set_attribute("StackSize", stack);
        }
        let properties = item_props::item_property_ids(world, item, true);
        if !properties.is_empty() {
            let mut ids = Element::new("ItemPropertyList");
            let mut powers = Element::new("ItemPropertyPowerList");
            for (index, item_property) in properties.into_iter().enumerate() {
                let mut id = Element::new("ItemProperty");
                id.set_attribute("Index", index);
                id.set_attribute("ID", item_property);
                ids.children.push(id);
                let mut power = Element::new("ItemPropertyPower");
                power.set_attribute("Index", index);
                power.set_attribute("ID", item_props::item_property_power(world, item, item_property, true));
                powers.children.push(power);
            }
            e.children.push(ids);
            e.children.push(powers);
        }
        equipped.children.push(e);
    }
    Some(equipped)
}
