use super::builder::{Builder, Node};
use super::effects::{write_effects, write_variables};

use crate::save::item::SavedItem;
use crate::save::labels as l;

pub(super) fn write_items(b: &mut Builder, n: Node, label: u32, items: &[SavedItem]) {
    let nodes = b.alloc_struct_list(n, label, items.len());
    for (node, item) in nodes.zip(items) {
        write_item(b, node, item);
    }
}

fn write_item(b: &mut Builder, n: Node, item: &SavedItem) {
    if let Some(v) = &item.template {
        b.put_str(n, l::TEMPLATE_RES_REF, v);
    }
    if let Some(v) = item.position {
        b.put_vec3(n, l::POSITION, v);
    }
    if let Some(v) = item.id {
        b.put_u32(n, l::OBJECT_ID, v);
    }
    if let Some(v) = item.cost {
        b.put_i32(n, l::ITEM_COST, v);
    }
    if let Some(v) = item.stack {
        b.put_i32(n, l::ITEM_STACK_SIZE, v);
    }
    if let Some(v) = item.ability {
        b.put_i32(n, l::ITEM_ABILITY_ID, v);
    }
    b.put_i32_list(n, l::ITEM_PROPERTIES, &item.properties);
    b.put_i32_list(n, l::ITEM_PROPERTY_POWERS, &item.powers);
    b.put_i32_list(n, l::ITEM_PROPERTY_EFFECT_ID, &item.property_effects);
    b.put_i32_list(n, l::ITEM_PROPERTY_VFXID, &item.property_vfx);
    b.put_str_list(n, l::ITEM_SUBITEMS_RES_REFS, &item.subitems);
    if let Some(v) = item.crafting_recipe {
        b.put_i32(n, l::ITEM_CRAFTING_RECIPE_ID, v);
    }
    if let Some(v) = item.base_cost {
        b.put_i32(n, l::ITEM_BASE_COST, v);
    }
    if let Some(v) = &item.tag {
        b.put_str(n, l::OBJECT_TAG, v);
    }
    if let Some(v) = item.droppable {
        b.put_bool(n, l::ITEM_DROPPABLE, v);
    }
    if let Some(v) = item.damaged {
        b.put_u8(n, l::ITEM_DAMAGED, v);
    }
    if let Some(v) = item.irremovable {
        b.put_bool(n, l::ITEM_IRREMOVABLE, v);
    }
    if let Some(v) = item.indestructible {
        b.put_bool(n, l::ITEM_INDESTRUCTIBLE, v);
    }
    if let Some(v) = item.material {
        b.put_i32(n, l::ITEM_MATERIAL_TYPE, v);
    }
    if let Some(v) = item.stealable {
        b.put_bool(n, l::ITEM_STEALABLE, v);
    }
    b.put_opt_unset_bool(n, l::ITEM_INFINITE, item.infinite);
    b.put_opt_unset_i32(n, l::ITEM_CURRENT_VFX_PROPERTY_ID, item.current_vfx);
    b.put_opt_unset_i32(n, l::ITEM_CURRENT_VFX_PROPERTY_POWER, item.current_vfx_power);
    b.put_opt_unset_u8(n, l::LABEL_16237, item.heraldry.map(|v| v as u8));
    if let Some(v) = item.plot {
        b.put_bool(n, l::OBJECT_PLOT, v);
    }
    write_effects(b, n, &item.effects);
    write_variables(b, n, &item.vars);
}
