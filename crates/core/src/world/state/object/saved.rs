//! An object's own fields read from its template and from a save's struct, and written into a save's struct: what every
//! placed object's class does first, before its own fields (`CCObject::ReadFields` 0x0069AAD0, `CCObject::LoadFromStruct`
//! 0x00698ED0, `CCObject::SaveToStruct` 0x00697EE0 with `CGameObject::SaveToStruct` 0x00A582C0).
//!
//! What happens, in order, as the exe has it:
//! - The save's read ([`load_from_struct`]): the position, the orientation where the struct has it, the effect list, then
//!   Active, Immortal and Plot where it has them, the script variables, the event script, the name, the tag (the template's
//!   resref where the save wrote none), the team, the interaction radius where it has it, and last the commands and the
//!   action queue.
//! - The save's write ([`save_to_struct`]): the id, the position, the orientation, the effects, Active (an object about to
//!   deactivate is written inactive), Immortal and Plot, the template's resref, the variables, the event script, the name,
//!   the tag ("" where it is the template's resref), the commands and the action queue. The team and the interaction
//!   radius are its class's to write (`CCPlaceable::SaveToStruct` 0x0074D600 sets both).
//! - The template's read ([`read_fields`]): the records' fields the template has by name, Immortal, the name and the
//!   interaction radius.
//!
//! The lists (effects, variables, commands, a placeable's items) are read and written by their own loads and writes at
//! their places, which the host hands in ([`LoadLists`], [`SaveLists`]): in family 5's pilot they stay on the save's typed
//! records. A field outside the object's records is named once, by its handle here.
//!
//! Left of `CCObject::ReadFields` (0x0069AAD0) for the template: the position and orientation (the area's instance places
//! the object), the tag, Active, the template's resref, the event script, the enabled events and the listeners, GroupOverridden and
//! GroupForceHsti, AILevel, the effects, the variables and the conversation, which the host reads with the template's
//! script and variables, and for an instance through [`World::read_instance_reactions`].

use crate::save::labels;
use crate::scripting::commands::Functions;
use crate::world::World;
use crate::world::state::object::Protection;
use crate::world::state::record::{self, Handle, Sink, Source, Value, Width};

/// The object's id (field 23, written by `CGameObject::SaveToStruct` 0x00A582C0 with `SetInt32`; read by the area's
/// load to make the object, `CCArea::ReadFromSave` 0x006882C0).
pub const OBJECT_ID: Handle = Handle::saved(labels::OBJECT_ID, Width::I32);
/// Where it stands (field 4, +0x120): read with the current position as the default and set (`ReadVector3ById`, then
/// `SetPosition`, 0x00698F2C), written always (`SetVector3`).
pub const POSITION: Handle = Handle::saved(labels::POSITION, Width::Vec3);
/// How it is turned (field 5, the quaternion +0x140 whose Y axis is the orientation +0x130), read and written where the
/// struct has it.
pub const ORIENTATION: Handle = Handle::saved(labels::ORIENTATION, Width::Quat);
/// Whether it is active (16201, +0x18A), read and written where the struct has it.
pub const ACTIVE: Handle = Handle::saved(labels::OBJECT_ACTIVE, Width::U8);
/// Its template's resref (field 3, +0x1CC): written where the struct has it; read for the tag the save wrote empty.
pub const TEMPLATE_RES_REF: Handle = Handle::saved(labels::TEMPLATE_RES_REF, Width::Text);
/// Its event script (16221, +0x26C), read where the struct has it and set where it is not empty and not the one it has.
pub const EVENT_SCRIPT: Handle = Handle::saved(labels::OBJECT_EVENT_SCRIPT, Width::Text);
/// Its name (+0xD4): the template's LocName (`ReadFieldCExoLocString`, then `ForScript_SetLocName`), the save's 16255
/// where the struct has it, a talk-table string.
pub const NAME: Handle = Handle::both("LocName", Width::Tlk, labels::OBJECT_NAME, Width::Tlk);
/// Its tag (16222, +0x1A8), written always.
pub const TAG: Handle = Handle::saved(labels::OBJECT_TAG, Width::Text);
/// How near a user comes to use it (+0x3CC): the template's InteractRadius (`ReadFieldFLOAT` with the current value as
/// the default), the save's 16262 where the struct has it.
pub const INTERACTION_RADIUS: Handle = Handle::both(
    "InteractRadius",
    Width::F32,
    labels::OBJECT_INTERACTION_RADIUS,
    Width::F32,
);

/// The lists of an object's save struct, each read by its own load where the object's class reads it.
pub trait LoadLists {
    /// The effect list (16623, `SEffectsHolder::ReadFromSave`, where the struct has it).
    fn effects(&mut self, f: &mut Functions<'_>, id: u32);
    /// The script variables (17000, `ScriptVariableTable::ReadFromSave`, where the struct has the list).
    fn variables(&mut self, f: &mut Functions<'_>, id: u32);
    /// The commands (16721, each `Command::Read`) and the action queue (16740, `CurrentActionQueue::Read`).
    fn commands(&mut self, f: &mut Functions<'_>, id: u32);
    /// A placeable's items with their MaxItems (16223, 16226: its inventory's slot 0x18, `ListItemLocation::LoadItemList`
    /// 0x007CA990).
    fn items(&mut self, f: &mut Functions<'_>, id: u32);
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
pub fn load_from_struct(f: &mut Functions<'_>, id: u32, s: &dyn Source, lists: &mut dyn LoadLists) {
    if let Some(o) = f.game.world.get_mut(id) {
        if let Some(&[x, y, z]) = POSITION.read_save(s).as_ref().and_then(Value::as_floats) {
            o.position = crate::math::Vec3::new(x, y, z); // SetPosition, 0x00698F2C
        }
        if let Some(&[x, y, z, w]) = ORIENTATION.read_save(s).as_ref().and_then(Value::as_floats) {
            o.load_rotation(crate::math::Quat::from_array([x, y, z, w])); // GetYAxis into SetOrientation, 0x00698F84
        }
    }
    lists.effects(f, id);
    let world = &mut *f.game.world;
    if let Some(active) = ACTIVE.read_save(s).as_ref().and_then(Value::as_flag)
        && let Some(o) = world.get_mut(id)
    {
        o.set_loaded_active(active);
    }
    // The effects' visuals, made once the effects and the activity are back.
    if let Some(o) = world.get_mut(id) {
        crate::game::effects::visuals::make_loaded(o);
    }
    // Immortal stored as `!= 0`, the byte alone (no property write).
    if let Some(immortal) = Protection::IMMORTAL.read_save(s).as_ref().and_then(Value::as_flag) {
        crate::world::creature::immortal::restore_immortal(world, id, i32::from(immortal));
    }
    if let Some(o) = world.get_mut(id) {
        record::read_save(&mut o.protection, s); // Plot
    }
    lists.variables(f, id);
    let world = &mut *f.game.world;
    if let Some(script) = EVENT_SCRIPT.read_save(s)
        && let Some(o) = world.get_mut(id)
        && let Some(script) = script.as_text().filter(|t| !t.is_empty() && *t != o.script)
    {
        o.script = script.to_owned(); // 0x00699177, 0x0069919B
    }
    if let Some(Value::Tlk(name)) = NAME.read_save(s) {
        // The class's ForScript_SetLocName with the LocString read.
        crate::world::objects::placeables::for_script_set_loc_name(world, id, name.text, name.strref);
    }
    // The tag: the save's, or where it wrote none the template's resref (0x00699366 to 0x00699377), set where it differs
    // from the object's (`SetTag` 0x00696590 at 0x0069939D).
    let tag = TAG
        .read_save(s)
        .and_then(|t| t.as_text().map(str::to_owned))
        .unwrap_or_default();
    let tag = if tag.is_empty() {
        TEMPLATE_RES_REF
            .read_save(s)
            .and_then(|t| t.as_text().map(str::to_owned))
            .unwrap_or_default()
    } else {
        tag
    };
    if world.get(id).is_some_and(|o| o.tag != tag) {
        world.retag(id, &tag);
    }
    if let Some(o) = world.get_mut(id) {
        record::read_save(&mut o.allegiance, s); // TeamID, with the current team as the default
        if let Some(radius) = INTERACTION_RADIUS.read_save(s).as_ref().and_then(Value::as_float) {
            o.interaction_radius = radius;
        }
    }
    lists.commands(f, id);
}

/// `CCObject::SaveToStruct` (0x00697EE0, after `CGameObject::SaveToStruct` 0x00A582C0's id): the object's own fields
/// set into a save's struct, each where the struct's template has it.
///
/// Left: the looping animation (0x3F80), in no struct a placeable has; the event script's set byte (+0x288), which the exe
/// tests before writing the script: Paragon keeps no such byte, and writes the script the object has.
pub fn save_to_struct(world: &World, id: u32, s: &mut dyn Sink, lists: &mut dyn SaveLists) {
    let Some(o) = world.get(id) else { return };
    OBJECT_ID.write_save(s, &Value::Int(id as i32));
    POSITION.write_save(s, &Value::Floats(o.position.to_array().to_vec()));
    ORIENTATION.write_save(s, &Value::Floats(o.saved_rotation().to_array().to_vec()));
    lists.effects(world, id, s);
    // An object about to deactivate is written inactive (0x00697FF8 to 0x0069800E).
    ACTIVE.write_save(s, &Value::Flag(o.active && !o.deactivating));
    record::write_save(&o.protection, s); // Immortal's low byte and Plot
    TEMPLATE_RES_REF.write_save(s, &Value::Text(o.resref.clone()));
    lists.variables(world, id, s);
    EVENT_SCRIPT.write_save(s, &Value::Text(o.script.clone()));
    NAME.write_save(s, &Value::Tlk(o.name.clone()));
    // A tag equal to the template's resref is written "" (0x00698152).
    TAG.write_save(s, &Value::Text(crate::game::items::saved::tag_of(&o.tag, &o.resref)));
    lists.commands(world, id, s);
}

/// `CCObject::ReadFields` (0x0069AAD0), its part over the object's records: each record field the template or instance
/// has by name (GroupId, TeamId into both teams, LastHostileActor, Plot, IsDestroyable), Immortal's byte stored as read,
/// the name (`ForScript_SetLocName` with the LocString read) and the interaction radius, each read with the current
/// value as the default.
pub fn read_fields(world: &mut World, id: u32, s: &dyn Source) {
    let immortal = Protection::IMMORTAL.read_template(s).and_then(|v| v.as_int());
    let name = NAME.read_template(s);
    let Some(o) = world.get_mut(id) else { return };
    record::read_template(&mut o.allegiance, s);
    record::read_template(&mut o.protection, s);
    record::read_template(&mut o.removal, s);
    if let Some(immortal) = immortal {
        o.protection.immortal = immortal; // 0x0069AE92
    }
    if let Some(radius) = INTERACTION_RADIUS.read_template(s).as_ref().and_then(Value::as_float) {
        o.interaction_radius = radius;
    }
    if let Some(Value::Tlk(name)) = name {
        crate::world::objects::placeables::for_script_set_loc_name(world, id, name.text, name.strref);
    }
}
