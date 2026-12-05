//! An object's record for a save: a creature's, a placeable's, a store's, with their effects, items and stats.

use crate::save::savecommand::Live;
use bevy::prelude::*;
use daolib_sys::save::{
    Quickslot, Save, SavedAppearance, SavedCreature, SavedEffect, SavedItem, SavedPlaceable, SavedQuest, SavedStore,
    Stat, Var, VarValue,
};
use paragon_core::world::World;
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::place::Place;
use paragon_core::world::state::script_variables::Locals;

/// Each live creature's looping animation as a save writes it (SavegameObjectLoopingAnimation, `CCObject::SaveToStruct`
/// 0x00697EE0, 0x00697FB2 to 0x00697FF2: its animation base's next row, +0x140), by object, as core's
/// [`KeptRows::saved`](paragon_core::animation::playing::KeptRows::saved) has it: its drawn body's next row (the rows
/// on its object, core's `World::playing_rows`), else the row kept while it has no drawing
/// ([`LoopingRows`](crate::scripting::performer::play_rows::LoopingRows)), else the pause. Laid over the records the
/// capture makes, which [`creature_of`] makes from the script world alone; a record of a creature no longer in the
/// world (an area of the save tree, one the save it came from keeps) holds its own.
pub(crate) struct LoopingNow(std::collections::HashMap<u32, i32>);

impl LoopingNow {
    pub(crate) fn of(world: &bevy::ecs::world::World) -> Self {
        let none = paragon_core::animation::playing::KeptRows::default();
        let kept = world
            .get_resource::<crate::scripting::performer::play_rows::LoopingRows>()
            .map_or(&none, |l| &l.0);
        if !crate::scripting::rules::has_rules(world) {
            return Self(Default::default());
        }
        let script = crate::scripting::rules::rules(world);
        Self(
            script
                .ids()
                .into_iter()
                .filter(|&id| script.creature(id).is_some())
                .map(|id| {
                    let drawn = script
                        .playing_rows(id)
                        .map(paragon_core::animation::playing::PlayingRows::next);
                    (id, kept.saved(id, drawn))
                })
                .collect(),
        )
    }

    /// A creature's record given its row, where it is a creature of the world.
    pub(crate) fn apply(&self, c: &mut SavedCreature) {
        if let Some(&row) = self.0.get(&c.id) {
            c.looping_animation = Some(row as u32);
        }
    }

    /// Each creature of an area's record given its row.
    pub(crate) fn apply_area(&self, area: &mut daolib_sys::save::SavedArea) {
        area.creatures.iter_mut().for_each(|c| self.apply(c));
    }

    /// The hero's, the pool's and every area's creatures given their rows.
    pub(crate) fn apply_save(&self, save: &mut Save) {
        self.apply(&mut save.hero);
        save.party.pool.iter_mut().for_each(|c| self.apply(c));
        save.areas.iter_mut().for_each(|a| self.apply_area(a));
    }
}

/// The corpse decay's total time to keep (field 16499, `Decays::saved_total`): kept where the save it came from had one.
pub(super) fn decay_total(world: &World, base: Option<&Save>) -> Option<i32> {
    let had = base.is_some_and(|b| b.campaign.creature_time_before_decay.is_some());
    world.decay.saved_total(had)
}

/// An object's variables as `ScriptVariableTable::WriteToSave` (0x00705A70) writes them (`Locals::write_to_save`). Called
/// as the exe does: `CCObject::SaveToStruct` for an object (0x006980E8), `CCArea::WriteToSave` for an area (0x00683D6A),
/// `CCModule::WriteToSave` for the module (0x005FEF26).
pub(super) fn script_variable_table_write_to_save(l: &Locals) -> Vec<Var> {
    l.write_to_save()
        .into_iter()
        .map(|(name, value)| Var {
            name,
            value: match value {
                paragon_core::world::state::script_variables::SavedVar::Int(i) => VarValue::Int(i),
                paragon_core::world::state::script_variables::SavedVar::Float(f) => VarValue::Float(f),
                paragon_core::world::state::script_variables::SavedVar::Text(t) => VarValue::Text(t),
                paragon_core::world::state::script_variables::SavedVar::Object(o) => VarValue::Object(o),
                paragon_core::world::state::script_variables::SavedVar::Resource(r) => VarValue::Resource(r),
            },
        })
        .collect()
}

pub(in crate::save) fn effects_of(effects: &paragon_core::game::effects::EffectList) -> Vec<SavedEffect> {
    paragon_data::saved_effects::saved_effects(effects)
}

/// A journal entry as `Journal::write_to_save` gives it (0x006ED770): Updated and the offer only where its list writes them.
pub(super) fn quest_of(w: &paragon_core::world::plots::journal::JournalWritten<'_>) -> SavedQuest {
    let e = w.entry;
    SavedQuest {
        resref: e.resref.clone(),
        parent: e.parent.clone(),
        group: e.group.clone(),
        completed: e.completed,
        title: e.title,
        text: e.text,
        updated: w.updated,
        area: Some(e.area.clone()).filter(|s| !s.is_empty()),
        offer_id: w.offer_id.filter(|s| !s.is_empty()).map(str::to_owned),
    }
}

/// An item as the save keeps it, at `position` (a slot and a weapon set in equipment).
fn item_of(world: &World, id: u32, position: [f32; 3]) -> Option<SavedItem> {
    let o = world.get(id)?;
    let i = o.item.as_ref()?;
    // Made ammunition is never saved (item +0x5D0): a load makes it again.
    if i.made {
        return None;
    }
    Some(SavedItem {
        id,
        template: o.resref.clone(),
        tag: o.tag.clone(),
        position,
        cost: i.value,
        base_cost: i.base_cost,
        stack: i.stack,
        ability: i.ability,
        properties: i.props.properties.clone(),
        powers: i.props.powers.clone(),
        property_effects: i.props.property_effects.clone(),
        // ItemSubitemsResRefs from the rune slots (the writer 0x00754020).
        subitems: paragon_core::game::items::saved::saved_subitems(world, &i.runes),
        crafting_recipe: i.props.crafting_recipe,
        droppable: i.droppable,
        damaged: i.damaged,
        irremovable: i.irremovable,
        indestructible: i.indestructible,
        stealable: i.stealable,
        infinite: i.props.infinite,
        plot: i.plot,
        material: i.material,
        vars: script_variable_table_write_to_save(&world.script_state(id)?.locals), // CALL 0x006980E8
        // The item's effect record (+0x158): the base writer 0x00697EE0 writes SavegameEffectList (16623) from the
        // holder's slot 2 as a creature's (DAOLib dev/SAVE_WRITER.md; #318).
        effects: effects_of(world.effects(id)?),
        // ItemPropertyVFXID (1018), one per property, and the property shown (16233, 16234): the writer 0x00754020 writes
        // them for every item.
        property_vfx: paragon_core::game::items::saved::saved_property_vfx(
            &i.property_vfx.effects,
            i.props.properties.len(),
        ),
        current_vfx: Some(i.property_vfx.current),
        current_vfx_power: Some(i.property_vfx.power),
        // The byte at +0x46C (SetItemHeraldry's low byte) as field 16237 (0x3F6D, 0x007545A4).
        heraldry: Some(i32::from(i.heraldry as u8)),
    })
}

/// A container's or backpack's items, each at Position (index, StackingGroupID, 0): the list writer (0x00761D10) writes the
/// index and the item's +0x600 over each Position (DAOLib dev/SAVES.md), the index being the writer's own (the item's place
/// in the list); only the equipment's override (0x00797490) writes a place ({0, 0, x, y}). The Position and the location a
/// list's item has are the index and the group, rounded (`ListItemLocation::PositionToLocation` 0x007CA6C0,
/// `LocationToPosition` 0x007CA730); an equipment's the slot and the weapon set (`SlotItemLocation::PositionToLocation`
/// 0x00797420).
pub(super) fn items_of(world: &World, ids: &[u32]) -> Vec<SavedItem> {
    ids.iter()
        .enumerate()
        .filter_map(|(index, id)| {
            let group = world.get(*id)?.item.as_ref()?.props.stacking_group;
            // The writer (0x00761D10) sets each element's Position from the item's location in this list
            // (the item's location found, then the location's slot 0x64 at 0x00761E83):
            // the item's index, then the group. A made item (+0x5D0, skipped at 0x00761DBD) is no item here; `item_of` drops it.
            item_of(world, *id, [index as f32, group, 0.0])
        })
        .collect()
}

/// A save element as the record keeps it: what the property's `WriteToSave` wrote (core's
/// `world::properties::save::write_to_save`), its index the list's.
fn stat_of(saved: paragon_core::world::properties::property::SavedProperty) -> Stat {
    Stat {
        property: saved.index,
        base: saved.base,
        modifier: saved.modifier,
        current: saved.current,
        regen: saved.regen,
        combat_regen: saved.combat_regen,
    }
}

/// A creature's quick bars as the writer 0x0062B1E0 puts them (`paragon_core::gui::quickbar::save_quickbars`).
pub(crate) fn quickslots_of(world: &World, id: u32) -> Vec<Quickslot> {
    paragon_core::gui::quickbar::save_quickbars(world, id)
        .into_iter()
        .map(|q| Quickslot {
            ability: q.ability,
            item_tag: q.item_tag,
            template: q.template,
            number: q.number,
            bar: q.bar,
        })
        .collect()
}

pub(super) fn creature_of(world: &World, id: u32, hero: bool, live: Live<'_>) -> Option<SavedCreature> {
    let o = world.get(id)?;
    let place = world.place(id)?;
    let appearance = world.model_state(id)?.appearance;
    let held = world.holdings(id)?;
    let standing = world.standing(id)?;
    // `CCCreature::SaveToStruct` (0x006B2470): a creature's record alone.
    let c = o.creature_data()?;
    let set = c.gear.active_weapon_set;
    let mut equipment: Vec<SavedItem> = held
        .equipped
        .iter()
        .filter_map(|(slot, item)| item_of(world, *item, [*slot as f32, set as f32, 0.0]))
        .collect();
    equipment.extend(
        held.weapon_sets
            .iter()
            .filter_map(|((s, slot), item)| item_of(world, *item, [*slot as f32, *s as f32, 0.0])),
    );
    let pooled = paragon_core::game::party::membership::pool(world).contains(&id) || id == world.hero();
    let (plot, plain): (Vec<u32>, Vec<u32>) = held
        .inventory
        .iter()
        .partition(|id| world.get(**id).and_then(|o| o.item.as_ref()).is_some_and(|i| i.plot));
    let (commands, current_command, current_subactions) = crate::save::savecommand::commands_of(world, id, live);
    let abilities = world.abilities(id)?;
    let [talents, spells, skills] = paragon_core::game::abilities::lists::saved_lists(abilities);
    // In the order switched on, as the exe keeps and saves them.
    let modal: Vec<i32> = c.modal.clone();
    // The bar shown, the lock and the auto level-up, the writer 0x0062B1E0's, with party data only.
    let quickbar = paragon_core::gui::quickbar::save_quickbars_state(world, id);
    // The properties as `CCCreatureStats::SaveToStruct` 0x0071BA40 writes them (its passives taken off for its weapon
    // condition and put on for none), then the three lists `CreatureProperties::WriteToSave` 0x00797000 fills from them.
    let own_properties = world.properties(id)?;
    let written = world.with_tables(|data| {
        paragon_core::game::abilities::passives::saved_properties(
            data.unwrap_or(&paragon_core::game::NoTables),
            abilities,
            own_properties,
        )
    });
    let properties = paragon_core::world::properties::save::write_to_save(world, &written, hero);
    Some(SavedCreature {
        plot_giver: standing.map_marker.plot_giver,
        id,
        template: c.pool.as_ref().map_or_else(|| o.resref.clone(), |p| p.name.clone()),
        tag: o.tag.clone(),
        position: place.position.to_array(),
        orientation: place.saved_rotation(o).to_array(),
        active: world.activity(id).is_some_and(|a| a.active),
        follower_state: paragon_core::game::party::membership::follower_state(world, id),
        event_script: world.script_state(id)?.script.clone(),
        name_strref: None,
        name: o.name.text.clone(),
        immortal: standing.protection.immortal != 0,
        plot: standing.protection.plot,
        // A group not given is the constructor's -1 (0x00699670, +0x3C0), as the core reads it.
        group: standing.allegiance.group,
        team: paragon_core::world::area_objects::team_id(standing),
        race: c.identity.race,
        rank: c.profile.rank,
        // `CCCreature::SaveToStruct` (0x006B2470): the importance +0xCF8 as 0x3F87 (0x006B24CB), NoPermDeath +0xBD8 as
        // 0x4060 (0x006B2F23).
        importance: c.profile.importance,
        no_perm_death: c.profile.no_permanent_death,
        // The corpse's clock (+0xC88, ms) and its body bag (+0x790), kept as the engine saves them (SAVES.md "Dead creatures").
        time_since_death: c.decay.dead_ms as i32,
        // `CCCreature::SaveToStruct` writes both fields for every creature (0x006B2F23 and the clock's beside it).
        no_perm_death_absent: false,
        time_since_death_absent: false,
        body_bag_id: c.corpse.body_bag,
        stealth: c.concealment.stealth_mode,
        items_scaled: c.items_scaled,
        can_level_up: 0,
        // The controllable byte +0x7F9 as 0x404A (0x006B28BC), as `ForScript_SetControllable` left it.
        controllable: c.control.controllable,
        interactive: paragon_core::world::interact::interactive(standing),
        trackable: c.concealment.trackable != 0,
        non_party: paragon_core::game::party::membership::is_non_party_follower(world, id),
        // The record's fields, 0, 0 and 1 for a creature with none (0x006B2470).
        follower_substate: paragon_core::game::party::follower_info::for_script_get_follower_sub_state(world, id),
        follower_locked: paragon_core::game::party::follower_info::for_script_is_follower_locked(world, id),
        follower_follow: paragon_core::game::party::follower_info::for_script_get_follow_party_leader(world, id),
        roam_radius: o.roam_radius,
        roam_center: o.roam.as_ref().map_or([0.0; 3], |r| r.position.to_array()),
        // The pool reference (+0xB60): the name (0x405E) is the resource's, with its extension, as the exe's CreatePool keeps it.
        pool_name: c.pool.as_ref().map(|p| p.name.clone()).unwrap_or_default(),
        pool_available: c.pool.as_ref().map(|p| p.available),
        has_stats: !own_properties.is_empty(),
        spells,
        talents,
        skills,
        modal_abilities: modal,
        stats: properties.own.into_iter().map(stat_of).collect(),
        heroic_stats: properties.heroic.into_iter().map(stat_of).collect(),
        // The party-wide properties (ids 2000 and up, SavegameHeroicPartyStatList 16352): the hero's record's alone.
        heroic_party_stats: properties.party.into_iter().map(stat_of).collect(),
        quickslots: quickslots_of(world, id),
        has_quickbar: quickbar.is_some(),
        current_quickbar: quickbar.map_or(0, |q| q.current),
        quickbar_locked: quickbar.is_some_and(|q| q.locked),
        auto_level_up: quickbar.map_or(0, |q| q.auto_level_up),
        module_names: String::new(),
        module_overrides: String::new(),
        appearance: SavedAppearance {
            kind: (appearance > 0).then_some(appearance),
            gender: Some(c.identity.gender),
            // The appearance's original row (+0x5A, SavegameAppearanceOriginalType 16327, written always by
            // 0x00748E90): as SetAppearanceType last made it, else the row itself. [I] That +0x5A starts as the
            // template's row (the template load's write of it is not read).
            original: c.original_appearance.or((appearance > 0).then_some(appearance)),
            // `GetCreatureGoreLevel` (0x00748F24): 0 with the client's gore option off.
            gore: world.gore_level(id),
            // 0x00748F50: the appearance's +0x5D byte.
            decapitated: c.decapitated,
            // 0x00748FD2: `GetSlotHeraldry(0..6)` into a list resized to 7.
            heraldry: c.slot_looks.saved_heraldry().iter().map(|&h| i32::from(h)).collect(),
            // 0x00748FD5 to 0x00749003: the head-morph name (+0x1C8), not written where it is "Head_Morph"; the record's
            // "" is the field as the save's making left it.
            morph_name: paragon_core::animation::character::saved_morph_name(&c.morph_name)
                .unwrap_or_default()
                .to_owned(),
        },
        equipment_set: set,
        equipment,
        // A pool member's backpack is the party's: kept once, with the party.
        backpack: if pooled { Vec::new() } else { items_of(world, &plain) },
        // A plot item of a creature (a key it carries) is in its plot list, as the party's are.
        plot_items: if pooled { Vec::new() } else { items_of(world, &plot) },
        money: 0,
        effects: effects_of(world.effects(id)?),
        vars: script_variable_table_write_to_save(&world.script_state(id)?.locals), // CALL 0x006980E8
        morph: if hero {
            crate::creature::character::hero_morph_bytes()
        } else {
            Vec::new()
        },
        // SavegamePlayerSoundSet (16951): the creature's set (+0x96C).
        sound_set: paragon_core::world::creature::set_sound_set::sound_set(world, id).to_owned(),
        // SavegameCreatureClassRankList (16464): the class list (+0x544) in its order, class and rank (`SaveSchema::AddCreatureCommonFields`
        // 0x006B7A30).
        class_ranks: world.creature(id).map_or_else(Vec::new, |o| o.class_ranks.clone()),
        commands,
        current_command,
        current_subactions,
        tactics: crate::save::savecommand::tactics_of(world, id),
        // Not laid over the file's (save_write.inc): the hero's portrait camera rides along as the save had it.
        portrait: None,
        // The next animation (+0x140, `CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2) is the drawn creature's clip
        // set's, out of the world this reads: laid over the record by [`LoopingNow`].
        looping_animation: None,
    })
}

pub(super) fn placeable_of(world: &World, id: u32, o: &Object, place: &Place, live: Live<'_>) -> SavedPlaceable {
    // The model of the JSON writer and of DAOLib's typed writer, from the placeable's records (the constructor's where none
    // is held): a `.das`'s struct is then written over by the placeable's class (paragon-data's `write_placeables`).
    let h = o.placeable.clone().unwrap_or_default();
    let standing = world.standing(id).cloned().unwrap_or_default();
    let (commands, current_command, current_subactions) = crate::save::savecommand::commands_of(world, id, live);
    SavedPlaceable {
        plot_giver: standing.map_marker.plot_giver,
        id,
        template: o.resref.clone(),
        tag: o.tag.clone(),
        position: place.position.to_array(),
        orientation: place.saved_rotation(o).to_array(),
        state: paragon_core::world::objects::placeable::state_of(o),
        useable: paragon_core::world::interact::interactive(&standing),
        active: world.activity(id).is_some_and(|a| a.active),
        immortal: standing.protection.immortal != 0,
        plot: standing.protection.plot,
        health: h.durability.health as f32,
        max_health: h.durability.max_health as f32,
        event_script: world.script_state(id).map(|s| s.script.clone()).unwrap_or_default(),
        items: items_of(world, world.holdings(id).map_or(&[][..], |h| &h.inventory[..])),
        max_items: Some(world.max_slots(id)), // CALL 0x007CA82B
        treasure_group: h.container.treasure_category,
        rank: h.container.treasure_rank,
        team: paragon_core::world::area_objects::team_id(&standing),
        pick_lock: h.lock.pick_lock,
        // SavegameObjectTrapDetected (16259), the byte at +0x5EC (DAOLib dev/SAVE_WRITER.md): kept as a flag, the
        // script's value (SetTrapDetected's, an int stored whole at +0x5EC, 0x0074FBD0) being any nonzero; the writer keeps its
        // low byte (0x0074D7D8 `MOV AL, byte ptr [EDI + 0x5ec]`), which scripts' 0 and 1 fill alike.
        trap_detected: o.placeable.as_ref().is_some_and(|p| p.trap_detected() as u8 != 0),
        // SavegameObjectDCDetectCheck / DCDisarmCheck (16260, 16261: +0x644, +0x648; DAOLib dev/SAVE_WRITER.md), written
        // wherever the struct's template has them (`CCPlaceable::SaveToStruct` 0x0074D600: `HasField` 0x004D9F90 at
        // 0x0074D7FA and 0x0074D81D), whatever value the placeable holds: 0 for one no template or save gave a trap.
        detect_check: Some(h.trap.checks.detection),
        disarm_check: Some(h.trap.checks.disarm),
        // Its name's strref (16255, `CCObject::SaveToStruct` 0x00697EE0 writes the name whole), which the load reads back.
        name_strref: o.name.strref.map(|s| s as u32),
        // IsBodyBag (0x40D9) is the flag `SetIsBodyBag` stores (+0x600, `!= 0`, 0x0074D600), whatever the link; LootableObjectId
        // (0x40DA, +0x664) is the corpse the bag holds the loot of, -1 with none.
        body_bag: h.container.is_body_bag != 0,
        lootable_object: h.container.lootable_object,
        lootable_appearance: Some(h.container.body_bag_appearance)
            .filter(|&a| a != 0)
            .and_then(|a| u16::try_from(a).ok()),
        // The object's +0x3CC, written wherever the struct has the field (`HasField` tested at 0x0074D7B3, SetFloat 0x3F86 at
        // 0x0074D7C3).
        interaction_radius: Some(place.interaction_radius),
        effects: world.effects(id).map(effects_of).unwrap_or_default(),
        vars: world
            .script_state(id)
            .map(|s| script_variable_table_write_to_save(&s.locals))
            .unwrap_or_default(), // CALL 0x006980E8
        commands,
        current_command,
        current_subactions,
        fields: None,
    }
}

/// A store as the engine writes it (STO1, `Store::SaveToStruct` 0x007EB510) and reads it (`Store::LoadFromStruct` 0x007EB7F0): its
/// markdown (16150, +0x464), markup (16151, +0x454), gold (16152, +0x474) and most it pays (16153, +0x478), its buy lists in
/// their order (16154 +0x480, 16155 +0x490), and its stock with the repository's MaxItems (16156). Its variables are not
/// saved (the struct has none), nor its items' trade state (item +0x5C0).
pub(super) fn store_of(world: &World, id: u32, o: &Object, place: &Place) -> SavedStore {
    let d = o
        .store
        .as_ref()
        .map(paragon_core::game::store::Store::fields)
        .unwrap_or_default();
    let rows = |l: &[i32]| l.iter().map(|r| *r as u32).collect();
    SavedStore {
        id,
        template: o.resref.clone(),
        tag: o.tag.clone(),
        position: place.position.to_array(),
        event_script: world.script_state(id).map(|s| s.script.clone()).unwrap_or_default(),
        markup: d.markup,
        markdown: d.markdown,
        gold: d.money,
        max_buy_price: d.max_buy_price,
        will_not_buy: rows(&d.will_not_buy),
        will_only_buy: rows(&d.will_only_buy),
        items: items_of(world, world.holdings(id).map_or(&[][..], |h| &h.inventory[..])),
        // The repository's own save (+0x444's slot 0x10 at 0x007EB6DF, `ListItemLocation::SaveItemList` 0x007CA810) writes
        // its MaxItems (16226, 0x007CA840) after the list: a store's -1 unless a script set it.
        max_items: Some(world.max_slots(id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::save::capture::tests_support::party_world;
    use crate::save::capture::tests_support::written;
    use crate::save::savegame;
    use crate::vector::ToCore;
    use daolib_sys::save::SavedArea;
    use paragon_core::world::state::object::ObjectType;

    /// `ScriptVariableTable::WriteToSave` (0x00705A70) writes a variable only when its changed byte is set, and only the five
    /// types of `GetSaveLabelForType` (0x007024A0): a variable never set stays out, and a player or item-property variable is
    /// not written at all, however it was set. Written into an original's format and read back, a creature's list is exactly those.
    #[test]
    fn only_changed_variables_of_the_five_types_are_written() {
        use paragon_core::scripting::value::Value;
        let mut l = Locals::default();
        l.ints.declare("DECLARED".into(), 5);
        l.floats.insert("F".into(), 1.5);
        l.strings.insert("S".into(), "x".into());
        l.objects.insert("O".into(), 7);
        l.resources.insert("R".into(), "res".into());
        l.players.insert("P".into(), Value::Int(1));
        l.item_properties.insert("IP".into(), Value::Int(2));
        l.set_int("SET", 3);
        let vars = script_variable_table_write_to_save(&l);
        let names: Vec<&str> = vars.iter().map(|v| v.name.as_str()).collect();
        assert_eq!(
            names,
            ["F", "O", "R", "S", "SET"],
            "DECLARED was never set; P and IP are not of the five types, so nothing writes them"
        );

        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.hero = SavedCreature {
            id: 4,
            template: "default_player".into(),
            tag: "player".into(),
            active: true,
            ..Default::default()
        };
        save.areas.push(SavedArea {
            tag: "bhn100ar_castle_cousland".into(),
            id: 9,
            creatures: vec![SavedCreature {
                id: 11,
                template: "gen00fl_alistair".into(),
                vars: vars.clone(),
                ..Default::default()
            }],
            placeables: vec![SavedPlaceable {
                id: 12,
                template: "plc_x".into(),
                vars: vars.clone(),
                ..Default::default()
            }],
            vars: vars.clone(),
            ..Default::default()
        });
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let written = save.write_original(&blank).expect("written");
        let back = paragon_data::savegame::parse(&written.bytes).expect("reads");
        let area = back.area("bhn100ar_castle_cousland").expect("the area reads back");
        let mut got: Vec<_> = area.creatures[0].vars.clone();
        got.sort_by(|a, b| a.name.cmp(&b.name));
        assert_eq!(got, vars);
        assert_eq!(area.placeables[0].vars.len(), vars.len());
        assert_eq!(area.vars.len(), vars.len());
    }

    /// The decay's total is kept where the save the game came from had one (`Decays::saved_total`'s `had`).
    #[test]
    fn the_decay_total_is_kept_where_the_base_save_had_one() {
        let world = World::default();
        let mut base = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        assert_eq!(decay_total(&world, None), None);
        assert_eq!(decay_total(&world, Some(&base)), None);
        base.campaign.creature_time_before_decay = Some(60_000);
        assert_eq!(decay_total(&world, Some(&base)), Some(60_000));
    }

    /// A save writes each creature's looping animation, its animation base's next row (`CCObject::SaveToStruct`
    /// 0x00697EE0, 0x00697FB2, #571): a drawn creature's from its body, one not drawn from the row kept for it (a pool
    /// member out of the party, given its row back by the load), one with neither the pause a base starts with
    /// (0x00A60B50); a record of a creature no longer in the world keeps its own.
    #[test]
    fn save_to_struct_0x00697ee0_writes_each_creatures_next_row() {
        const SITTING: i32 = 912;
        const SAVED_BEFORE: u32 = 802;
        const GONE: u32 = 0x00FF_FFFF;
        let (script, ids) = party_world(&[("drawn", 0), ("kept", 0), ("neither", 0)]);
        let (drawn, kept, neither) = (ids[0], ids[1], ids[2]);
        assert!(script.get(GONE).is_none(), "an id no object of the world has");
        let mut ecs = bevy::ecs::world::World::new();
        crate::scripting::rules::rules_into(&mut ecs, script);
        let mut rows = paragon_core::animation::playing::KeptRows::default();
        rows.keep(kept, SITTING);
        ecs.insert_resource(crate::scripting::performer::play_rows::LoopingRows(rows));
        let mut set = crate::creature::clipset::ClipSet::new();
        let mut recorded = paragon_core::animation::playing::PlayingRows::default();
        let mut player = bevy::animation::AnimationPlayer::default();
        let node = bevy::animation::graph::AnimationNodeIndex::new(1);
        set.load_saved(&mut recorded, &mut player, SITTING, node, std::time::Duration::ZERO);
        crate::scripting::objects::spawn_drawing(&mut ecs, drawn, (set, recorded));
        let record = |id| SavedCreature {
            id,
            looping_animation: Some(SAVED_BEFORE),
            ..Default::default()
        };
        let mut area = SavedArea {
            creatures: [drawn, kept, neither, GONE].into_iter().map(record).collect(),
            ..Default::default()
        };
        LoopingNow::of(&ecs).apply_area(&mut area);
        let pause = paragon_core::animation::playing::PAUSE as u32;
        assert_eq!(
            area.creatures.iter().map(|c| c.looping_animation).collect::<Vec<_>>(),
            [
                Some(SITTING as u32),
                Some(SITTING as u32),
                Some(pause),
                Some(SAVED_BEFORE)
            ]
        );
    }

    /// A creature's looping animation is written into its struct, the hero's, a pool member's and an area creature's
    /// alike (`CCObject::SaveToStruct` 0x00697EE0 at 0x00697FB2, where the template has the field), and read back from
    /// each by a load (`CCObject::LoadFromStruct` 0x00698ED0, which the hero's and the pool's loads reach too, #571).
    #[test]
    fn the_looping_animation_is_written_and_read_back_for_the_hero_the_pool_and_an_area() {
        const SITTING: u32 = 912;
        let mut save = Save::from_parts(
            Default::default(),
            Default::default(),
            Default::default(),
            Vec::new(),
            Vec::new(),
            0,
            0,
        );
        save.hero = SavedCreature {
            id: 4,
            template: "default_player".into(),
            tag: "player".into(),
            active: true,
            looping_animation: Some(SITTING),
            ..Default::default()
        };
        save.party.pool.push(SavedCreature {
            id: 5,
            template: "gen00fl_alistair".into(),
            looping_animation: Some(SITTING),
            ..Default::default()
        });
        save.areas.push(SavedArea {
            tag: "bhn100ar_castle_cousland".into(),
            id: 9,
            creatures: vec![SavedCreature {
                id: 11,
                template: "gen00fl_dog".into(),
                looping_animation: Some(SITTING),
                ..Default::default()
            }],
            ..Default::default()
        });
        let blank = daolib_sys::save::blank().expect("core makes a blank");
        let written = save.write_original(&blank).expect("written");
        let bytes = paragon_data::fields::write_looping_animations(&written.bytes, &save).expect("laid over");
        let back = paragon_data::savegame::parse(&bytes).expect("reads");
        let area = back.area("bhn100ar_castle_cousland").expect("the area reads back");
        assert_eq!(back.hero.looping_animation, Some(SITTING), "the hero");
        assert_eq!(
            back.party.pool.iter().map(|c| c.looping_animation).collect::<Vec<_>>(),
            [Some(SITTING)],
            "the pool"
        );
        assert_eq!(area.creatures[0].looping_animation, Some(SITTING), "an area's creature");
    }

    /// A follower's locked flag, sub-state and follow flag come back from its record, after the follower state's restore has
    /// cleared them.
    #[test]
    fn a_followers_locked_substate_and_follow_flags_come_back() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst100ar",
            "tst100ar",
            2,
            paragon_core::math::Vec3::ZERO,
        );
        paragon_core::game::party::membership::adopt_party(&mut world, area);
        let id = world.add(
            ObjectType::Creature,
            "sten",
            "sten",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        paragon_core::game::party::membership::set_follower_state(&mut world, id, 1);
        let saved = SavedCreature {
            follower_state: 1,
            follower_locked: true,
            follower_substate: 3,
            follower_follow: false,
            ..Default::default()
        };
        {
            let mut f = paragon_core::scripting::delivery::functions(&mut world);
            savegame::saved_objects::apply_creature(&mut f, id, &saved);
        }
        let again = creature_of(&world, id, false, &|_, _| None).expect("captured");
        assert!(again.follower_locked && !again.follower_follow);
        assert_eq!(again.follower_substate, 3);
    }

    /// A Paragon save from before the state was kept wrote a bool: true reads as ACTIVE.
    /// A creature alone in an empty world, changed by `set`, as `creature_of` saves its appearance.
    fn saved_appearance(set: impl FnOnce(&mut World, u32)) -> SavedAppearance {
        let mut world = World::default();
        let c = world.add(
            paragon_core::world::state::object::ObjectType::Creature,
            "c",
            "c",
            u32::MAX,
            paragon_core::math::Vec3::ZERO,
        );
        set(&mut world, c);
        creature_of(&world, c, false, &|_, _| None)
            .expect("creature")
            .appearance
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the appearance type (0x3FC1) is the appearance's row (+0x58, 0x00748EAC).
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_appearance_row() {
        let saved = saved_appearance(|w, c| w.model_state_mut(c).unwrap().appearance = 27);
        assert_eq!(saved.kind, Some(27));
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the original type (0x3FC7) is the appearance's original row (+0x5A,
    /// 0x00748ED5): the one kept when the type was changed, else the row itself.
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_original_row() {
        let changed = saved_appearance(|w, c| {
            w.model_state_mut(c).unwrap().appearance = 40;
            let o = w.get_mut(c).unwrap();
            o.creature_data_mut().unwrap().original_appearance = Some(27);
        });
        assert_eq!((changed.kind, changed.original), (Some(40), Some(27)));
        let own = saved_appearance(|w, c| w.model_state_mut(c).unwrap().appearance = 27);
        assert_eq!(own.original, Some(27));
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the gender (0x3FC2) is the appearance's byte (+0x50, 0x00748EFE).
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_gender() {
        let saved = saved_appearance(|w, c| w.get_mut(c).unwrap().creature_data_mut().unwrap().identity.gender = 2);
        assert_eq!(saved.gender, Some(2));
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the gore (0x3FC4) is `GetCreatureGoreLevel`'s answer (0x00748F28): the
    /// creature's gore, 0 with the client's gore option off.
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_gore_level() {
        let shown = saved_appearance(|w, c| {
            w.interface.show_gore = true;
            w.set_gore(c, 0.5);
        });
        assert_eq!(shown.gore, 0.5);
        let off = saved_appearance(|w, c| {
            w.interface.show_gore = false;
            w.set_gore(c, 0.5);
        });
        assert_eq!(off.gore, 0.0);
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the decapitated byte (0x3FC5) is the appearance's (+0x5D, 0x00748F52).
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_decapitated_byte() {
        assert!(
            saved_appearance(|w, c| w.get_mut(c).unwrap().creature_data_mut().unwrap().decapitated = true).decapitated
        );
        assert!(!saved_appearance(|_, _| ()).decapitated);
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the heraldry list (0x3FC6) is resized to 7 (0x00748F99) and element `i` is
    /// slot `i`'s `GetSlotHeraldry` byte (0x00748FA6 to 0x00748FD2), a slot nothing wrote holding 0xFF.
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_seven_heraldry_bytes_in_slot_order() {
        let saved = saved_appearance(|w, c| {
            let looks = &mut w.get_mut(c).unwrap().creature_data_mut().unwrap().slot_looks;
            looks.set_slot_heraldry(0, 9);
            looks.set_slot_heraldry(6, 4);
        });
        assert_eq!(saved.heraldry, [9, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 4]);
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): the head-morph name (0x3FC8) is the appearance's (+0x1C8, 0x00749003) where
    /// it is not exactly "Head_Morph": an empty one, a template's, one that only begins with it and one in another case.
    #[test]
    fn appearance_save_to_struct_0x00748e90_writes_the_head_morph_name() {
        for name in ["", "dm_camp_bodahn", "Head_Morph3", "head_morph"] {
            let saved = saved_appearance(|w, c| {
                w.get_mut(c).unwrap().creature_data_mut().unwrap().morph_name = name.to_owned()
            });
            assert_eq!(saved.morph_name, name);
        }
    }

    /// `CAppearance::SaveToStruct` (0x00748E90): a head-morph name of exactly "Head_Morph" is not written (0x00748FF2 to
    /// 0x00748FF9), so the field is the empty one the save was made with.
    #[test]
    fn appearance_save_to_struct_0x00748e90_does_not_write_the_name_head_morph() {
        let saved = saved_appearance(|w, c| {
            w.get_mut(c).unwrap().creature_data_mut().unwrap().morph_name =
                paragon_core::animation::character::UNSAVED_MORPH_NAME.to_owned();
        });
        assert_eq!(saved.morph_name, "");
    }

    /// The engine's made ammunition is never written (item +0x5D0), a real item in the same slot is.
    #[test]
    fn made_ammunition_is_not_saved() {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::items::ItemTemplate;
        use paragon_core::world::state::object::ObjectType;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
        let mut item = |made: bool, slot: i32| {
            let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
            let mut data = ItemData::of(&ItemTemplate::default());
            data.made = made;
            world.get_mut(id).unwrap().item = Some(data);
            world.holdings_mut(c).unwrap().equipped.insert(slot, id);
        };
        item(true, 2);
        item(false, 0);
        let saved = creature_of(&world, c, false, &|_, _| None).expect("creature");
        assert_eq!(saved.equipment.len(), 1);
        assert_eq!(saved.equipment[0].position[0], 0.0);
    }

    /// A creature with an item in `slot` of the active set (the creature's `weapon_set` `active`) and one in `stowed_slot` of
    /// the other set; the saved equipment by item id.
    fn saved_equipment(active: i32, slot: i32, stowed_slot: i32) -> (u32, u32, Vec<SavedItem>) {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::items::ItemTemplate;
        use paragon_core::world::state::object::ObjectType;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
        let mut item = || {
            let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
            world.get_mut(id).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
            id
        };
        let worn = item();
        let stowed = item();
        world
            .get_mut(c)
            .unwrap()
            .creature_data_mut()
            .unwrap()
            .gear
            .active_weapon_set = active;
        let o = world.holdings_mut(c).unwrap();
        o.equipped.insert(slot, worn);
        o.weapon_sets.insert((1 - active, stowed_slot), stowed);
        let saved = creature_of(&world, c, false, &|_, _| None).expect("creature");
        (worn, stowed, saved.equipment)
    }

    fn position_of(equipment: &[SavedItem], id: u32) -> [f32; 3] {
        equipment.iter().find(|i| i.id == id).expect("saved").position
    }

    /// 0x00797497, 0x007974B1: an equipped item's Position x is its slot.
    #[test]
    fn location_to_position_0x00797490_x_is_the_slot() {
        let (worn, stowed, equipment) = saved_equipment(0, 4, 9);
        assert_eq!(position_of(&equipment, worn)[0], 4.0);
        assert_eq!(position_of(&equipment, stowed)[0], 9.0);
    }

    /// 0x007974B3, 0x007974BF: its Position y is its own weapon set: the stowed set's item is saved with that set, not the
    /// active one.
    #[test]
    fn location_to_position_0x007974bf_y_is_the_items_own_weapon_set() {
        for active in [0, 1] {
            let (worn, stowed, equipment) = saved_equipment(active, 0, 1);
            assert_eq!(position_of(&equipment, worn)[1], active as f32, "active set {active}");
            assert_eq!(
                position_of(&equipment, stowed)[1],
                (1 - active) as f32,
                "active set {active}"
            );
        }
    }

    /// 0x007974C2: its Position z is 0.
    #[test]
    fn location_to_position_0x007974c2_z_is_zero() {
        let (worn, stowed, equipment) = saved_equipment(1, 3, 2);
        assert_eq!(position_of(&equipment, worn)[2], 0.0);
        assert_eq!(position_of(&equipment, stowed)[2], 0.0);
    }

    /// `PositionToLocation` (0x00797420) reads the Position written back as the same slot and set.
    #[test]
    fn location_to_position_0x00797490_reads_back_through_position_to_location_0x00797420() {
        let (worn, stowed, equipment) = saved_equipment(1, 5, 7);
        let back = |id: u32| {
            let p = position_of(&equipment, id);
            paragon_core::game::items::saved::position_to_location(paragon_core::math::Vec2::new(p[0], p[1]))
        };
        assert_eq!(back(worn), (5, 1));
        assert_eq!(back(stowed), (7, 0));
    }

    /// A container's or backpack's list is written with each item's Position x its place in the list (`ItemLocation::SaveItemList`
    /// 0x00761D10 at 0x00761E83), so a diff of the save against the engine's shows the same places.
    #[test]
    fn a_backpacks_items_are_saved_at_their_index_in_the_list() {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::items::ItemTemplate;
        use paragon_core::world::state::object::ObjectType;
        let mut world = World::default();
        let c = world.add(ObjectType::Creature, "c", "c", u32::MAX, paragon_core::math::Vec3::ZERO);
        let ids: Vec<u32> = (0..3)
            .map(|_| {
                let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
                world.get_mut(id).unwrap().item = Some(ItemData::of(&ItemTemplate::default()));
                id
            })
            .collect();
        world.holdings_mut(c).unwrap().inventory = ids.clone();
        let saved = items_of(&world, &ids);
        let xs: Vec<f32> = saved.iter().map(|i| i.position[0]).collect();
        let indices: Vec<f32> = (0..ids.len()).map(|i| i as f32).collect();
        assert_eq!(xs, indices);
    }

    /// Items for a list location, each (made, stacking group), in the order given.
    fn list_items(world: &mut World, items: &[(bool, f32)]) -> Vec<u32> {
        use paragon_core::game::items::ItemData;
        use paragon_core::game::items::ItemTemplate;
        use paragon_core::world::state::object::ObjectType;
        items
            .iter()
            .map(|&(made, group)| {
                let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
                let mut data = ItemData::of(&ItemTemplate::default());
                data.made = made;
                data.props.stacking_group = group;
                world.get_mut(id).unwrap().item = Some(data);
                id
            })
            .collect()
    }

    /// `ItemLocation::SaveItemList` (0x00761D10): the location's items in its order, each once (the loop 0x00761D86 on),
    /// whatever their ids' order.
    #[test]
    fn a_lists_items_are_saved_in_the_locations_order() {
        let mut world = World::default();
        let mut ids = list_items(&mut world, &[(false, 0.0); 3]);
        ids.reverse();
        let saved: Vec<u32> = items_of(&world, &ids).iter().map(|i| i.id).collect();
        assert_eq!(saved, ids);
    }

    /// A made item (+0x5D0, 0x00761DBD) is not in the saved list.
    #[test]
    fn a_made_item_is_left_out_of_the_list() {
        let mut world = World::default();
        let ids = list_items(&mut world, &[(false, 0.0), (true, 0.0), (false, 0.0)]);
        let saved: Vec<u32> = items_of(&world, &ids).iter().map(|i| i.id).collect();
        assert_eq!(saved, [ids[0], ids[2]]);
    }

    /// The Position x is the item's place in the location (0x007612E0, then 0x007CA730 at 0x00761E83), a made item before it
    /// counted: the item after a made one is at 2, not 1.
    #[test]
    fn the_position_index_counts_the_made_items_before_it() {
        let mut world = World::default();
        let ids = list_items(&mut world, &[(false, 0.0), (true, 0.0), (false, 0.0)]);
        let xs: Vec<f32> = items_of(&world, &ids).iter().map(|i| i.position[0]).collect();
        assert_eq!(xs, [0.0, 2.0]);
    }

    /// A list location's Position is (index, stacking group, 0) (0x007CA730), set over the item's own (0x00761E90).
    #[test]
    fn the_position_is_the_index_the_stacking_group_and_zero() {
        let mut world = World::default();
        let ids = list_items(&mut world, &[(false, 7.0), (false, 3.0)]);
        let positions: Vec<[f32; 3]> = items_of(&world, &ids).iter().map(|i| i.position).collect();
        assert_eq!(positions, [[0.0, 7.0, 0.0], [1.0, 3.0, 0.0]]);
    }

    /// A corpse's clock and body bag, a bag's corpse and its loot, and the hostility of a group above 8 come back
    /// from what is captured (#186).
    #[test]
    fn a_body_bag_its_corpse_and_the_groups_round_trip() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let corpse = world.add(
            ObjectType::Creature,
            "dead_one",
            "tst_corpse",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        let bag = world.add(
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        world
            .get_mut(corpse)
            .unwrap()
            .creature_data_mut()
            .unwrap()
            .corpse
            .body_bag = Some(bag);
        world
            .get_mut(corpse)
            .unwrap()
            .creature_data_mut()
            .unwrap()
            .decay
            .dead_ms = 45_000.0;
        if let Some(h) = world.get_mut(bag).unwrap().placeable.as_mut() {
            h.container.lootable_object = Some(corpse);
        }
        if let Some(h) = world.get_mut(bag).unwrap().placeable.as_mut() {
            h.container.is_body_bag = 1;
        }
        world.set_hostile(18, 0, true);
        world.set_hostile(18, 4, true);

        let creature = creature_of(&world, corpse, false, &|_, _| None).unwrap();
        assert_eq!((creature.body_bag_id, creature.time_since_death), (Some(bag), 45_000));
        let placeable = placeable_of(
            &world,
            bag,
            world.get(bag).unwrap(),
            world.place(bag).unwrap(),
            &|_, _| None,
        );
        assert!(placeable.body_bag);
        assert_eq!(placeable.lootable_object, Some(corpse));

        let mut fresh = World::default();
        let area = fresh.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let corpse = fresh.add_as(
            Some(corpse),
            ObjectType::Creature,
            "dead_one",
            "tst_corpse",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        let bag = fresh.add_as(
            Some(bag),
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        {
            let mut f = paragon_core::scripting::delivery::functions(&mut fresh);
            savegame::saved_objects::apply_creature(&mut f, corpse, &creature);
            savegame::saved_objects::apply_placeable(&mut f, bag, &placeable);
        }
        let c = fresh.get(corpse).unwrap();
        assert_eq!(c.creature_data().unwrap().corpse.body_bag, Some(bag));
        assert_eq!(c.creature_data().unwrap().decay.dead_ms, 45_000.0);
        assert_eq!(
            fresh
                .get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .and_then(|h| h.container.lootable_object.map(|o| o as i32))
                .as_ref(),
            Some(&(corpse as i32))
        );

        let groups = world.saved_hostility_rows();
        let hostile_to = |a: i32| groups.iter().find(|(g, _)| *g == a).map(|(_, h)| h.clone()).unwrap();
        assert_eq!(hostile_to(18), vec![0, 4]);
        assert!(!hostile_to(0).contains(&18) && groups.iter().all(|(g, _)| *g != 4));
    }

    /// A bag whose corpse has decayed keeps the corpse's appearance (+0x668, LootableCreatureAppearanceType) through a save:
    /// what names the model it is drawn and met by once loaded.
    #[test]
    fn a_decayed_bag_keeps_its_corpse_appearance() {
        /// Fixture: the appearance the decayed bag keeps.
        const KEPT: i32 = 3;
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let bag = world.add(
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            area,
            Vec3::new(1.0, 2.0, 0.0).core(),
        );
        if let Some(h) = world.get_mut(bag).unwrap().placeable.as_mut() {
            h.container.body_bag_appearance = KEPT;
        }
        let placeable = placeable_of(
            &world,
            bag,
            world.get(bag).unwrap(),
            world.place(bag).unwrap(),
            &|_, _| None,
        );
        assert_eq!(placeable.lootable_appearance, Some(3));

        let mut fresh = World::default();
        let area = fresh.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let bag = fresh.add_as(
            Some(bag),
            ObjectType::Placeable,
            "gen_ip_bodybag",
            "gen_ip_bodybag",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        {
            let mut f = paragon_core::scripting::delivery::functions(&mut fresh);
            savegame::saved_objects::apply_placeable(&mut f, bag, &placeable);
        }
        assert_eq!(
            fresh
                .get(bag)
                .unwrap()
                .placeable
                .as_ref()
                .map(|h| h.container.body_bag_appearance)
                .as_ref(),
            Some(&KEPT)
        );
    }

    /// An item in no area with three properties, which `set` changes; its record as `CCItem::SaveToStruct` (0x00754020)
    /// writes it.
    fn item_written(set: impl FnOnce(&mut paragon_core::game::items::ItemData)) -> SavedItem {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Item,
            "it",
            "gen_im_it",
            u32::MAX,
            paragon_core::math::Vec3::ZERO,
        );
        let mut data = paragon_core::game::items::ItemData::of(&paragon_core::game::items::ItemTemplate {
            stack: 1,
            ..paragon_core::game::items::ItemTemplate::default()
        });
        data.props.properties = vec![10, 11, 12];
        data.props.powers = vec![1, 2, 3];
        data.props.property_effects = vec![-1, 70, -1];
        set(&mut data);
        world.get_mut(id).unwrap().item = Some(data);
        item_of(&world, id, [0.0; 3]).expect("item")
    }

    /// `CCItem::SaveToStruct` (0x00754020): the object's own record comes first (CCObject::SaveToStruct 0x00697EE0, called at
    /// 0x0075406C), so an item's changed script variable is in its record.
    #[test]
    fn save_to_struct_0x00754020_writes_the_objects_own_record() {
        let mut world = World::default();
        let id = world.add(
            ObjectType::Item,
            "it",
            "gen_im_it",
            u32::MAX,
            paragon_core::math::Vec3::ZERO,
        );
        world.get_mut(id).unwrap().item = Some(paragon_core::game::items::ItemData::of(
            &paragon_core::game::items::ItemTemplate {
                stack: 1,
                ..paragon_core::game::items::ItemTemplate::default()
            },
        ));
        world.script_state_mut(id).unwrap().locals.set_int("SET", 3);
        let saved = item_of(&world, id, [0.0; 3]).expect("item");
        assert_eq!(saved.vars.iter().map(|v| v.name.as_str()).collect::<Vec<_>>(), ["SET"]);
    }

    /// `CCItem::SaveToStruct` (0x00754020): ItemProperties, their powers, their effect ids and their visual ids are each
    /// written with one entry per property (all four resized to the property count, 0x0075431B to 0x0075433E), in the list's
    /// order (the loop 0x00754360 to 0x00754436); a property with no visual writes -1.
    #[test]
    fn save_to_struct_0x00754020_writes_the_property_lists_one_entry_per_property() {
        let saved = item_written(|d| d.property_vfx.effects = vec![5]);
        assert_eq!(saved.properties, [10, 11, 12]);
        assert_eq!(saved.powers, [1, 2, 3]);
        assert_eq!(saved.property_effects, [-1, 70, -1]);
        assert_eq!(saved.property_vfx, [5, -1, -1]);
    }

    /// `CCItem::SaveToStruct` (0x00754020): the shown on-hit property (+0x6D8) and its power (+0x6DC) are written as 16233
    /// (0x0075445E) and 16234 (0x00754481).
    #[test]
    fn save_to_struct_0x00754020_writes_the_shown_on_hit_visual_and_its_power() {
        let saved = item_written(|d| {
            d.property_vfx.current = 11;
            d.property_vfx.power = 2;
        });
        assert_eq!((saved.current_vfx, saved.current_vfx_power), (Some(11), Some(2)));
    }

    /// `CCItem::SaveToStruct` (0x00754020): the heraldry field 16237 is the byte at +0x46C (MOV CL,byte ptr [EBP+0x46C] at
    /// 0x007545A6, SetUInt8 at 0x007545BC): a heraldry past a byte writes its low byte.
    #[test]
    fn save_to_struct_0x00754020_writes_the_heraldry_low_byte() {
        assert_eq!(item_written(|d| d.heraldry = 0x1_07).heraldry, Some(7));
        assert_eq!(item_written(|d| d.heraldry = 9).heraldry, Some(9));
    }

    /// `CCItem::SaveToStruct` (0x00754020): the stack size (0x3EA) is the item's current stack (+0x5F0, 0x007540DA).
    #[test]
    fn save_to_struct_0x00754020_writes_the_current_stack() {
        assert_eq!(item_written(|d| d.stack = 4).stack, 4);
    }

    /// A plain item object.
    fn plain_item(world: &mut World) -> u32 {
        let id = world.add(ObjectType::Item, "i", "i", u32::MAX, paragon_core::math::Vec3::ZERO);
        world.get_mut(id).unwrap().item = Some(paragon_core::game::items::ItemData::of(
            &paragon_core::game::items::ItemTemplate::default(),
        ));
        id
    }

    /// 0x006B249F: with no struct nothing is written; Paragon's like is a creature that is not there, which gets no record.
    #[test]
    fn save_to_struct_0x006b2470_writes_nothing_for_no_creature() {
        let world = World::default();
        assert!(creature_of(&world, 0x7FFF_0000, false, &|_, _| None).is_none());
    }

    /// 0x006B24A8: the object's own part (`CCObject::SaveToStruct` 0x00697EE0) is in the record: its id, tag and place.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_objects_own_fields() {
        let mut id = 0;
        let saved = written(|w, c| {
            id = c;
            w.place_mut(c).unwrap().position = paragon_core::math::Vec3::new(1.0, 2.0, 3.0);
        });
        assert_eq!(
            (saved.id, saved.tag.as_str(), saved.position),
            (id, "c", [1.0, 2.0, 3.0])
        );
    }

    /// 0x006B24CB: the importance (+0xCF8) is written as it stands, not as 0.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_importance() {
        let saved = written(|w, c| {
            w.get_mut(c).unwrap().creature_data_mut().unwrap().profile.importance = 1;
        });
        assert_eq!(saved.importance, 1);
        assert_eq!(written(|_, _| {}).importance, 0);
    }

    /// 0x006B25AE: a creature outside the party pool writes follower state 0, whatever a pool member writes.
    #[test]
    fn save_to_struct_0x006b2470_writes_follower_state_0_outside_the_pool() {
        assert_eq!(written(|_, _| {}).follower_state, 0);
        let (world, ids) = party_world(&[("sten", 2)]);
        let member = creature_of(&world, ids[0], false, &|_, _| None).expect("sten");
        assert_eq!(member.follower_state, 2);
    }

    /// 0x006B25CF: the non-party byte is `IsNonPartyFollower`'s answer.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_non_party_byte() {
        assert!(!written(|_, _| {}).non_party);
        let saved = written(|w, c| {
            assert!(paragon_core::game::party::membership::add_non_party_follower(w, c));
        });
        assert!(saved.non_party);
    }

    /// 0x006B268C to 0x006B26BB: with no follower entry the sub-state is 0, locked 0 and follow 1.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_follower_defaults_without_an_entry() {
        let saved = written(|_, _| {});
        assert_eq!(
            (saved.follower_substate, saved.follower_locked, saved.follower_follow),
            (0, false, true)
        );
    }

    /// 0x006B275A, 0x006B276D: the group (+0x3C0) and team (+0x3C4) as they stand.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_group_and_team() {
        let saved = written(|w, c| {
            let s = w.standing_mut(c).unwrap();
            s.allegiance.group = 5;
            s.allegiance.team = 9;
        });
        assert_eq!((saved.group, saved.team), (5, 9));
    }

    /// 0x006B2F23: NoPermDeath (+0xBD8) is the creature's own byte.
    #[test]
    fn save_to_struct_0x006b2470_writes_no_perm_death() {
        assert!(!written(|_, _| {}).no_perm_death);
        let saved = written(|w, c| {
            w.get_mut(c)
                .unwrap()
                .creature_data_mut()
                .unwrap()
                .profile
                .no_permanent_death = true;
        });
        assert!(saved.no_perm_death);
    }

    /// 0x006B28BC: the controllable byte (+0x7F9) as `ForScript_SetControllable` left it; a creature never set is controllable.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_controllable_byte() {
        assert!(written(|_, _| {}).controllable);
        let saved = written(|w, c| paragon_core::game::party::selection::for_script_set_controllable(w, c, false));
        assert!(!saved.controllable);
    }

    /// 0x006B2926 to 0x006B29CA: one element per class of the list, in its order, with its class and rank.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_class_ranks_in_order() {
        let saved = written(|w, c| {
            paragon_core::world::creature::setters::set_class_rank(w, c, 4, 2);
            paragon_core::world::creature::setters::set_class_rank(w, c, 1, 7);
        });
        assert_eq!(saved.class_ranks, vec![(4, 2), (1, 7)]);
    }

    /// 0x006B29F6: the backpack is written for a creature whose follower state is 0; a pool member's is the party's.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_backpack_only_outside_the_pool() {
        let saved = written(|w, c| {
            let i = plain_item(w);
            w.holdings_mut(c).unwrap().inventory = vec![i];
        });
        assert_eq!(saved.backpack.len(), 1);
        let (mut world, ids) = party_world(&[("sten", 1)]);
        let i = plain_item(&mut world);
        world.holdings_mut(ids[0]).unwrap().inventory = vec![i];
        let member = creature_of(&world, ids[0], false, &|_, _| None).expect("sten");
        assert!(member.backpack.is_empty());
    }

    /// 0x006B2A20, 0x006B2F46: the corpse's bag (+0x790) and its time since death (+0xC88).
    #[test]
    fn save_to_struct_0x006b2470_writes_the_body_bag_and_time_since_death() {
        let saved = written(|w, c| {
            let o = w.get_mut(c).unwrap();
            o.creature_data_mut().unwrap().corpse.body_bag = Some(42_u32);
            o.creature_data_mut().unwrap().decay.dead_ms = 1500.0;
        });
        assert_eq!((saved.body_bag_id, saved.time_since_death), (Some(42), 1500));
    }

    /// 0x006B2E3C, 0x006B2E5F: the roam radius and centre.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_roam_radius_and_centre() {
        let saved = written(|w, c| {
            let o = w.get_mut(c).unwrap();
            o.roam_radius = 6.0;
            o.roam = Some(paragon_core::game::commands::Location {
                area: 0,
                position: paragon_core::math::Vec3::new(4.0, 5.0, 0.0),
                facing: 0.0,
                orientation: None,
            });
        });
        assert_eq!((saved.roam_radius, saved.roam_center), (6.0, [4.0, 5.0, 0.0]));
    }

    /// 0x006B2EB7, 0x006B2EF8: the pool reference's name and its available byte.
    #[test]
    fn save_to_struct_0x006b2470_writes_the_pool_reference() {
        let saved = written(|w, c| {
            w.ensure_pool_ref(c, "wolf.utc");
            w.set_pool_available(c, false);
        });
        assert_eq!(
            (saved.pool_name.as_str(), saved.pool_available),
            ("wolf.utc", Some(false))
        );
    }

    /// 0x006B2ADC: the player sound set (+0x96C).
    #[test]
    fn save_to_struct_0x006b2470_writes_the_sound_set() {
        let saved = written(|w, c| paragon_core::world::creature::set_sound_set::set_sound_set(w, c, "ss_test", false));
        assert_eq!(saved.sound_set, "ss_test");
    }

    /// 0x006B285A, 0x006B283F: stealth (+0xB94) and ItemsScaled (+0xCC4).
    #[test]
    fn save_to_struct_0x006b2470_writes_stealth_and_items_scaled() {
        let saved = written(|w, c| {
            let o = w.get_mut(c).unwrap();
            o.creature_data_mut().unwrap().concealment.stealth_mode = 1;
            o.creature_data_mut().unwrap().items_scaled = true;
        });
        assert_eq!((saved.stealth, saved.items_scaled), (1, true));
    }

    /// When a placeable is saved, the save shall write its trap's two checks whether or not anything gave it a trap, 0 for
    /// one nothing gave. [`CCPlaceable::SaveToStruct` 0x0074D600: `HasField` 0x004D9F90 at 0x0074D7FA and 0x0074D81D, the
    /// SetInt32 of +0x644 at 0x0074D811 and of +0x648 at 0x0074D834]
    #[test]
    fn a_placeable_with_no_trap_still_writes_its_traps_checks() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = world.add(
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        let saved = placeable_of(
            &world,
            chest,
            world.get(chest).unwrap(),
            world.place(chest).unwrap(),
            &|_, _| None,
        );
        assert_eq!((saved.detect_check, saved.disarm_check), (Some(0), Some(0)));
    }

    /// A trap found (+0x5EC) is saved and given back by a load.
    #[test]
    fn a_detected_trap_survives_a_save() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = world.add(
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        assert!(
            !placeable_of(
                &world,
                chest,
                world.get(chest).unwrap(),
                world.place(chest).unwrap(),
                &|_, _| None
            )
            .trap_detected
        );
        world
            .get_mut(chest)
            .unwrap()
            .placeable
            .as_mut()
            .unwrap()
            .load_trap_detected(1);
        let placeable = placeable_of(
            &world,
            chest,
            world.get(chest).unwrap(),
            world.place(chest).unwrap(),
            &|_, _| None,
        );
        assert!(placeable.trap_detected);

        let mut fresh = World::default();
        let area = fresh.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = fresh.add_as(
            Some(chest),
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        {
            let mut f = paragon_core::scripting::delivery::functions(&mut fresh);
            savegame::saved_objects::apply_placeable(&mut f, chest, &placeable);
        }
        assert_eq!(fresh.get(chest).unwrap().placeable.as_ref().unwrap().trap_detected(), 1);
    }

    #[test]
    fn a_placeables_lock_rank_treasure_and_maximum_health_survive_a_save() {
        let mut world = World::default();
        let area = world.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = world.add(
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        const KEPT: [(&str, i32); 6] = [
            ("placeable.trap.checks.detection", 30),
            ("placeable.trap.checks.disarm", 35),
            ("placeable.durability.max_health", 40),
            ("placeable.container.treasure_rank", 2),
            ("placeable.container.treasure_category", 7),
            ("placeable.lock.pick_lock", 25),
        ];
        let chest_o = world.get_mut(chest).unwrap();
        for (key, v) in KEPT {
            chest_o.set_field(key, paragon_core::world::state::record::Value::Int(v));
        }
        if let Some(h) = chest_o.placeable.as_mut() {
            h.durability.health = 10;
        }
        let placeable = placeable_of(
            &world,
            chest,
            world.get(chest).unwrap(),
            world.place(chest).unwrap(),
            &|_, _| None,
        );

        let mut fresh = World::default();
        let area = fresh.add(
            ObjectType::Area,
            "tst_area",
            "tst_area",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let chest = fresh.add_as(
            Some(chest),
            ObjectType::Placeable,
            "chest",
            "chest",
            area,
            paragon_core::math::Vec3::ZERO,
        );
        if let Some(h) = fresh.get_mut(chest).unwrap().placeable.as_mut() {
            h.lock.pick_lock = 10_000;
        }
        {
            let mut f = paragon_core::scripting::delivery::functions(&mut fresh);
            savegame::saved_objects::apply_placeable(&mut f, chest, &placeable);
        }
        let kept = fresh.get(chest).unwrap();
        for (key, value) in KEPT {
            assert_eq!(kept.field(key).and_then(|v| v.word()), Some(value), "{key}");
        }
        assert_eq!(
            kept.field("placeable.durability.health").and_then(|v| v.word()),
            Some(10)
        );
    }
}
