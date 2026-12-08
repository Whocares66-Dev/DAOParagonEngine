//! Shared conversions for saved object lists and script state.

use super::effect_of;
use bevy::math::Quat;
use paragon_assets::save::{SavedEffect, SavedItem, Var, VarValue};
use paragon_core::game::{
    Game,
    items::saved::{self, Holding},
};
use paragon_core::world::World;
use paragon_core::world::state::script_variables::{Locals, SavedVar};

pub(in crate::save::savegame) fn turn_of(q: [f32; 4]) -> Quat {
    Quat::from_array(q).normalize()
}

/// Variables set over an object's (the template's, the area's): the save's win (`Locals::read_from_save`).
pub(crate) fn set_vars(over: &mut Locals, vars: &[Var]) {
    for v in vars {
        let value = match &v.value {
            VarValue::Int(i) => SavedVar::Int(*i),
            VarValue::Float(f) => SavedVar::Float(*f),
            VarValue::Text(t) => SavedVar::Text(t.clone()),
            VarValue::Object(o) => SavedVar::Object(*o),
            VarValue::Resource(r) => SavedVar::Resource(r.clone()),
        };
        over.read_from_save(&v.name, value);
    }
}

pub(in crate::save::savegame) fn apply_script_state(world: &mut World, id: u32, vars: &[Var], event_script: &str) {
    if let Some(s) = world.script_state_mut(id) {
        set_vars(&mut s.locals, vars);
        if !event_script.is_empty() {
            event_script.clone_into(&mut s.script);
        }
    }
}

pub(in crate::save::savegame) fn apply_effects(world: &mut World, id: u32, effects: &[SavedEffect], make_loaded: bool) {
    if let Some(listed) = world.effects_mut(id) {
        let list = listed.with_invalid_mut();
        list.clear();
        list.extend(effects.iter().map(effect_of));
        if make_loaded {
            paragon_core::game::effects::visuals::make_loaded(listed);
        }
    }
}

pub(in crate::save::savegame) fn item_of(i: &SavedItem) -> saved::SavedItem {
    let mut locals = Locals::default();
    set_vars(&mut locals, &i.vars);
    saved::SavedItem {
        id: i.id,
        resref: i.template.clone(),
        tag: i.tag.clone(),
        stack: i.stack,
        droppable: i.droppable,
        damaged: i.damaged,
        irremovable: i.irremovable,
        indestructible: i.indestructible,
        stealable: i.stealable,
        plot: i.plot,
        // The save's schema declares SavegameItemMaterialType for every item (`CCItem::SaveSchema`), so the field is
        // there in every item a save holds; the shim's 0 for an absent one would be a material of 0 all the same.
        material: Some(i.material),
        ability: i.ability,
        value: i.cost,
        // The shim gives the field as 0 where the save lacks it, so a 0 is taken as absent (no presence flag crosses
        // it).
        base_cost: (i.base_cost != 0).then_some(i.base_cost),
        subitems: i.subitems.clone(),
        locals,
        props: paragon_core::game::items::ItemProps {
            properties: i.properties.clone(),
            powers: i.powers.clone(),
            property_effects: i.property_effects.clone(),
            crafting_recipe: i.crafting_recipe,
            infinite: i.infinite,
            stacking_group: i.position[1],
        },
        // The item loader's base (0x00758340 -> 0x00698ED0) reads SavegameEffectList back (0x0079F220 -> 0x00A64B10):
        // the effects made with their saved ids and put in the record (0x00A64900), not applied (#318).
        effects: i.effects.iter().map(effect_of).collect(),
        property_vfx: i.property_vfx.clone(),
        current_vfx: i.current_vfx,
        current_vfx_power: i.current_vfx_power,
        heraldry: i.heraldry,
    }
}

pub(super) fn restore_item(game: &mut Game<'_>, owner: u32, item: &SavedItem, holding: Holding) {
    saved::restore_item(game, owner, &item_of(item), holding);
}
