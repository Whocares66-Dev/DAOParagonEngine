//! An object's own fields read from its template and from a save's struct, and written into a save's struct: what every
//! placed object's class does first, before its own fields (`CCObject::ReadFields` 0x0069AAD0,
//! `CCObject::LoadFromStruct` 0x00698ED0, `CCObject::SaveToStruct` 0x00697EE0 with `CGameObject::SaveToStruct`
//! 0x00A582C0).
//!
//! What happens, in order, as the exe has it:
//! - The save's read ([`load_from_struct`]): the position, the orientation where the struct has it, the effect list,
//!   then Active, Immortal and Plot where it has them, the script variables, the event script, the name, the tag (the
//!   template's resref where the save wrote none), the team, the interaction radius where it has it, and last the
//!   commands and the action queue.
//! - The save's write ([`save_to_struct`]): the id, the position, the orientation, the effects, Active (an object about
//!   to deactivate is written inactive), Immortal and Plot, the template's resref, the variables, the event script, the
//!   name, the tag ("" where it is the template's resref), the commands and the action queue. The team and the
//!   interaction radius are its class's to write (`CCPlaceable::SaveToStruct` 0x0074D600 sets both).
//! - The template's read ([`read_fields`]): the records' fields the template has by name, Immortal, the name and the
//!   interaction radius.
//!
//! The lists (effects, variables, commands, a placeable's items) are read and written by their own loads and writes at
//! their places, which the host hands in ([`LoadLists`], [`SaveLists`]): in family 5's pilot they stay on the save's
//! typed records. A field outside the object's records is named once, by its handle here.
//!
//! Left of `CCObject::ReadFields` (0x0069AAD0) for the template: the position and orientation (the area's instance
//! places the object), the tag, Active, the template's resref, the event script, the enabled events and the listeners,
//! GroupOverridden and GroupForceHsti, AILevel, the effects, the variables and the conversation, which the host reads
//! with the template's script and variables, and for an instance through [`World::read_instance_reactions`].

use crate::game::Game;
use crate::math::{Quat, Vec3};
use crate::save::labels;
use crate::world::World;
use crate::world::state::object::TlkString;
use crate::world::state::record::{self, Handle, Sink, Source, Width};
use crate::world::state::standing::Protection;

/// The object's id (field 23, written by `CGameObject::SaveToStruct` 0x00A582C0 with `SetInt32`; read by the area's
/// load to make the object, `CCArea::ReadFromSave` 0x006882C0).
pub const OBJECT_ID: Handle<i32> = Handle::saved(labels::OBJECT_ID, Width::I32);
/// Where it stands (field 4, +0x120): read with the current position as the default and set (`ReadVector3ById`, then
/// `SetPosition`, 0x00698F2C), written always (`SetVector3`).
pub const POSITION: Handle<Vec3> = Handle::saved(labels::POSITION, Width::Vec3);
/// How it is turned (field 5, the quaternion +0x140 whose Y axis is the orientation +0x130), read and written where the
/// struct has it.
pub const ORIENTATION: Handle<Quat> = Handle::saved(labels::ORIENTATION, Width::Quat);
/// Whether it is active (16201, +0x18A), read and written where the struct has it.
pub const ACTIVE: Handle<bool> = Handle::saved(labels::OBJECT_ACTIVE, Width::U8);
/// Its template's resref (field 3, +0x1CC): written where the struct has it; read for the tag the save wrote empty.
pub const TEMPLATE_RES_REF: Handle<String> = Handle::saved(labels::TEMPLATE_RES_REF, Width::Text);
/// Its event script (16221, +0x26C), read where the struct has it and set where it is not empty and not the one it has.
pub const EVENT_SCRIPT: Handle<String> = Handle::saved(labels::OBJECT_EVENT_SCRIPT, Width::Text);
/// Its name (+0xD4): the template's LocName (`ReadFieldCExoLocString`, then `ForScript_SetLocName`), the save's 16255
/// where the struct has it, a talk-table string.
pub const NAME: Handle<TlkString> = Handle::both("LocName", Width::Tlk, labels::OBJECT_NAME, Width::Tlk);
/// Its tag (16222, +0x1A8), written always.
pub const TAG: Handle<String> = Handle::saved(labels::OBJECT_TAG, Width::Text);
/// How near a user comes to use it (+0x3CC): the template's InteractRadius (`ReadFieldFLOAT` with the current value as
/// the default), the save's 16262 where the struct has it.
pub const INTERACTION_RADIUS: Handle<f32> = Handle::both(
    "InteractRadius",
    Width::F32,
    labels::OBJECT_INTERACTION_RADIUS,
    Width::F32,
);

/// The lists of an object's save struct, each read by its own load where the object's class reads it.
pub trait LoadLists {
    /// The effect list (16623, `SEffectsHolder::ReadFromSave`, where the struct has it).
    fn effects(&mut self, game: &mut Game<'_>, id: u32);
    /// The script variables (17000, `ScriptVariableTable::ReadFromSave`, where the struct has the list).
    fn variables(&mut self, game: &mut Game<'_>, id: u32);
    /// The commands (16721, each `Command::Read`) and the action queue (16740, `CurrentActionQueue::Read`).
    fn commands(&mut self, game: &mut Game<'_>, id: u32);
    /// A placeable's items with their MaxItems (16223, 16226: its inventory's slot 0x18,
    /// `ListItemLocation::LoadItemList` 0x007CA990).
    fn items(&mut self, game: &mut Game<'_>, id: u32);
}

/// The lists of an object's save struct, each written by its own write where the object's class writes it.
pub trait SaveLists {
    /// The effect list (16623, `SEffectsHolder::WriteToSave`).
    fn effects(&mut self, world: &World, id: u32, s: &mut dyn Sink);
    /// The script variables (17000, `ScriptVariableTable::WriteToSave`).
    fn variables(&mut self, world: &World, id: u32, s: &mut dyn Sink);
    /// The commands (16721) and the action queue (16740).
    fn commands(&mut self, world: &World, id: u32, s: &mut dyn Sink);
    /// A placeable's items with their MaxItems (16223, 16226: `SaveItemList`, the inventory's slot 0x10).
    fn items(&mut self, world: &World, id: u32, s: &mut dyn Sink);
}

/// `CCObject::LoadFromStruct` (0x00698ED0): the object's own fields of a save's struct over what its template and its
/// instance gave it, in the function's order. A field the struct lacks leaves the object's own. The looping animation
/// (0x3F80) is in no object struct a placeable has (PLC1).
pub fn load_from_struct(game: &mut Game<'_>, id: u32, s: &dyn Source, lists: &mut dyn LoadLists) {
    if let Some(o) = game.world.place_mut(id) {
        o.position = POSITION.read_save(s).unwrap_or(o.position); // SetPosition, 0x00698F2C
        if let Some(rotation) = ORIENTATION.read_save(s) {
            o.load_rotation(rotation); // GetYAxis into SetOrientation, 0x00698F84
        }
    }
    lists.effects(game, id);
    let world = &mut *game.world;
    if let Some(active) = ACTIVE.read_save(s) {
        world.set_loaded_active(id, active);
    }
    // The effects' visuals, made once the effects and the activity are back.
    if let Some(effects) = world.effects_mut(id) {
        crate::game::effects::visuals::make_loaded(effects);
    }
    // Immortal stored as `!= 0`, the byte alone (no property write).
    if let Some(immortal) = Protection::IMMORTAL.read_save(s) {
        crate::world::creature::immortal::restore_immortal(world, id, i32::from(immortal != 0));
    }
    if let Some(o) = world.standing_mut(id) {
        record::read_save(&mut o.protection, s); // Plot
    }
    lists.variables(game, id);
    let world = &mut *game.world;
    if let Some(script) = EVENT_SCRIPT.read_save(s)
        && let Some(o) = world.script_state_mut(id)
    {
        o.restore_event_script(&script);
    }
    if let Some(name) = NAME.read_save(s) {
        // The class's ForScript_SetLocName with the LocString read.
        crate::world::objects::placeables::for_script_set_loc_name(world, id, name.text, name.strref);
    }
    // The tag: the save's, or where it wrote none the template's resref (0x00699366 to 0x00699377), set where it
    // differs from the object's (`SetTag` 0x00696590 at 0x0069939D).
    let tag = TAG
        .read_save(s)
        .filter(|t| !t.is_empty())
        .or_else(|| TEMPLATE_RES_REF.read_save(s))
        .unwrap_or_default();
    if world.get(id).is_some_and(|o| o.tag != tag) {
        world.retag(id, &tag);
    }
    if let Some(o) = world.standing_mut(id) {
        record::read_save(&mut o.allegiance, s); // TeamID, with the current team as the default
    }
    if let Some(o) = world.place_mut(id) {
        o.interaction_radius = INTERACTION_RADIUS.read_save(s).unwrap_or(o.interaction_radius);
    }
    // The commands and the action queue are read only in a saved game's load (the loading data's loadedFromSave,
    // `SaveMarks::loaded_from_save`): an area a list swap builds from the tree again takes none.
    if game.world.save_marks().loaded_from_save() {
        lists.commands(game, id);
    }
}

/// `CCObject::SaveToStruct` (0x00697EE0, after `CGameObject::SaveToStruct` 0x00A582C0's id): the object's own fields
/// set into a save's struct, each where the struct's template has it.
///
/// Left: the looping animation (0x3F80), in no struct a placeable has.
pub fn save_to_struct(world: &World, id: u32, s: &mut dyn Sink, lists: &mut dyn SaveLists) {
    let (Some(o), Some(place), Some(standing)) = (world.get(id), world.place(id), world.standing(id)) else {
        return;
    };
    OBJECT_ID.write_save(s, &(id as i32));
    POSITION.write_save(s, &place.position);
    ORIENTATION.write_save(s, &place.saved_rotation(o, world.placeable(id)));
    lists.effects(world, id, s);
    // An object about to deactivate is written inactive (0x00697FF8 to 0x0069800E).
    let active = world.activity(id).is_some_and(|a| a.active && !a.deactivating);
    ACTIVE.write_save(s, &active);
    record::write_save(&standing.protection, s); // Immortal's low byte and Plot
    TEMPLATE_RES_REF.write_save(s, &o.resref);
    lists.variables(world, id, s);
    if let Some(script) = world.script_state(id).and_then(|state| state.event_script_override()) {
        EVENT_SCRIPT.write_save(s, script);
    }
    NAME.write_save(s, &o.name);
    // A tag equal to the template's resref is written "" (0x00698152).
    TAG.write_save(s, &crate::game::items::saved::tag_of(&o.tag, &o.resref));
    // The commands and the action queue are written only while a save is being written (the loading data's saveStep,
    // `SaveMarks::writing`). Any other write of the tree, a list swap's, empties the struct's command list
    // (`ResizeList(0)`) and blanks its queue (`CurrentActionQueue::WriteBlank`): the lists' write is not called, and
    // the struct holds none.
    if world.save_marks().writing() {
        lists.commands(world, id, s);
    }
}

/// `CCObject::ReadFields` (0x0069AAD0), its part over the object's records: each record field the template or instance
/// has by name (GroupId, TeamId into both teams, LastHostileActor, Plot, IsDestroyable), Immortal's byte stored as
/// read, the name (`ForScript_SetLocName` with the LocString read) and the interaction radius, each read with the
/// current value as the default.
pub fn read_fields(world: &mut World, id: u32, s: &dyn Source) {
    let name = NAME.read_template(s);
    let Some(o) = world.standing_mut(id) else { return };
    record::read_template(&mut o.allegiance, s);
    record::read_template(&mut o.protection, s);
    record::read_template(&mut o.removal, s);
    o.protection.immortal = Protection::IMMORTAL.read_template(s).unwrap_or(o.protection.immortal); // 0x0069AE92
    if let Some(at) = world.place_mut(id) {
        at.interaction_radius = INTERACTION_RADIUS.read_template(s).unwrap_or(at.interaction_radius);
    }
    if let Some(name) = name {
        crate::world::objects::placeables::for_script_set_loc_name(world, id, name.text, name.strref);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::Fields;
    use crate::world::state::object::ObjectType;

    /// The lists the object's load and write handed to their own, by name, in the order reached.
    #[derive(Default)]
    struct Reached(Vec<&'static str>);

    impl LoadLists for Reached {
        fn effects(&mut self, _: &mut Game<'_>, _: u32) {
            self.0.push("effects");
        }
        fn variables(&mut self, _: &mut Game<'_>, _: u32) {
            self.0.push("variables");
        }
        fn commands(&mut self, _: &mut Game<'_>, _: u32) {
            self.0.push("commands");
        }
        fn items(&mut self, _: &mut Game<'_>, _: u32) {
            self.0.push("items");
        }
    }

    impl SaveLists for Reached {
        fn effects(&mut self, _: &World, _: u32, _: &mut dyn Sink) {
            self.0.push("effects");
        }
        fn variables(&mut self, _: &World, _: u32, _: &mut dyn Sink) {
            self.0.push("variables");
        }
        fn commands(&mut self, _: &World, _: u32, _: &mut dyn Sink) {
            self.0.push("commands");
        }
        fn items(&mut self, _: &World, _: u32, _: &mut dyn Sink) {
            self.0.push("items");
        }
    }

    /// A world with one placeable in an area.
    fn world_with_a_placeable() -> (World, u32) {
        let mut w = World::default();
        let area = w.add(ObjectType::Area, "a", "a", w.module(), Vec3::ZERO);
        let p = w.add(ObjectType::Placeable, "p", "p", area, Vec3::ZERO);
        (w, p)
    }

    /// `CCObject::LoadFromStruct` (0x00698ED0) reads the command list (16721) and the action queue (16740) only under
    /// the loading data's loadedFromSave: an object built from the tree by a list swap takes its effects and variables
    /// and no commands, and one a saved game's load builds takes its commands last.
    #[test]
    fn load_from_struct_0x00698ed0_reads_the_commands_only_in_a_saved_games_load() {
        for (from_save, reached) in [
            (false, vec!["effects", "variables"]),
            (true, vec!["effects", "variables", "commands"]),
        ] {
            let (mut w, p) = world_with_a_placeable();
            if from_save {
                w.save_marks_mut().saved_game_accepted();
            }
            let mut lists = Reached::default();
            let mut f = crate::scripting::delivery::functions(&mut w);
            load_from_struct(&mut f.game, p, &Fields::default(), &mut lists);
            assert_eq!(lists.0, reached, "from a save {from_save}");
        }
    }

    /// `CCObject::SaveToStruct` (0x00697EE0) writes the command list and the action queue only under the loading
    /// data's saveStep: a list swap's write of the tree hands no commands to the struct (the exe empties the list and
    /// blanks the queue), and a save's write hands them last.
    #[test]
    fn save_to_struct_0x00697ee0_writes_the_commands_only_while_a_save_is_written() {
        for (writing, reached) in [
            (false, vec!["effects", "variables"]),
            (true, vec!["effects", "variables", "commands"]),
        ] {
            let (mut w, p) = world_with_a_placeable();
            if writing {
                w.save_marks_mut().save_accepted();
            }
            let mut lists = Reached::default();
            save_to_struct(&w, p, &mut Fields::default(), &mut lists);
            assert_eq!(lists.0, reached, "writing {writing}");
        }
    }
}
