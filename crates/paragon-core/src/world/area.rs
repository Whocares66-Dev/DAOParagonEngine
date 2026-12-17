//! An area's load as rules on plain data (issue #392), moved out of the app's world/area.rs and level.rs's
//! `spawn_area`: how an area's VarTables and instance fields become the script world's locals and states, and how the
//! area, its triggers, waypoints and stores and sound objects become objects of the script world. The app reads the
//! files (`.are`, templates), draws what is placed and applies a save's overlay; this is the script world's side of it.

mod appearance;
pub mod creature_tree;
mod instance;
mod load;
mod placed_objects;

pub use appearance::{
    AprBaseSize, FEMALE_GENDER, PRESET_HEIGHT, PRESET_RADIUS, apr_base_height, height_column, height_from_apr_base,
    is_female, size_from_apr_base,
};
pub(crate) use instance::within_tolerance;
pub use instance::{
    CreatureTemplateBytes, InstanceReactions, InstanceValues, creature_template_state, instance_state,
    load_template_dialog, names, saved_placeable_rooms, template_name,
};
pub use load::{
    AREALOAD_POSTLOADEXIT, AREALOAD_PRELOADEXIT, AREALOAD_SPECIAL, AreaLoadStep, AreaLoadSteps,
    DEFAULT_CHAR_STAGE_NAME, DEFAULT_PARTY_PICKER_NAME, MODULE_GETCHARSTAGE, MODULE_LOAD, MODULE_START,
    SAVED_LOAD_STEP, area_load_special_event, area_load_steps, default_char_stage_names, enter_area, module_events_due,
    send_module_events,
};
pub(crate) use load::{area_load_drained, area_load_finish};
pub use placed_objects::{
    MUSIC_REGION, REVERB_REGION, SOUNDS_REGION, SoundObject, TemplateLocals, TriggerObject, add_area_object, add_sound,
    add_store, add_trigger, add_waypoint, on_area_trigger_list, trigger_kind, trigger_save_label, trigger_type_of,
};

use crate::world::state::script_variables::Locals;

/// A VarTable text's type for a resource (`GetLocalResource`'s); any other is a string's (3).
pub const RESOURCE_TEXT: u8 = 12;

/// The changed flag `ScriptVariableTable::ReadFromGff3` (0x00704240) is given for an area's own VarTable: 0, pushed by
/// `CCArea::ReadFromSave` at 0x00688323 (the module's loader pushes the same at 0x00602451). No variable's changed byte
/// is set, so a save writes none of them until a script sets it.
pub const AREA_VARS_CHANGED: bool = false;

/// The changed flag `ScriptVariableTable::ReadFromGff3` (0x00704240) is given for an `.are` instance's VarTable.
/// `CCObject::ReadFields` passes `(flags & 1) != 1` (0x0069B1DC..0x0069B1E6), and every instance loader calls the field
/// reader with flags 2: a creature's at 0x006ABFBD, a placeable's at 0x0074F0F4, a trigger's at 0x0079A362, a store's
/// at 0x007EB948 and a waypoint's (`CCWayPoint::Load`, the call at 0x007C457E). So each variable the instance has is
/// stored with its changed byte set, and the next save writes it. A template's load passes flags 1 or 9 (`LEA [reg*8 +
/// 1]`: 0x0074C0BB, 0x006A286B, 0x00799DC5, 0x007EB4A3), which leaves the bytes clear:
/// [`crate::world::state::script_variables::Vars::declare`].
pub const INSTANCE_VARS_CHANGED: bool = true;

/// `ScriptVariableTable::ReadFromGff3` (0x00704240) for an area file's or an `.are` instance's VarTable, laid over what
/// the locals have: each entry is stored through its type's setter with create 1 (pushed by every caller: 0x00688325,
/// 0x0069B1E7, 0x00602453), so a name the locals lack is made and one they have takes the value; `changed` is the
/// caller's flag ([`AREA_VARS_CHANGED`], [`INSTANCE_VARS_CHANGED`]), which sets the record's changed byte when it is 1
/// and leaves the byte as it is when 0 (the setters' `CMP byte [ESP + 0x10], 0`, as 0x00703DC5). `texts` are (name,
/// type, text): type 12 a resource (0x0070473F), any other a string (type 3, 0x0070448A).
///
/// The entries come sorted by the kind of their `Value` field, not by `Type` (the jump table at 0x00704416): in the
/// shipped files the two agree, every Value an Int for Type 1, a Float for 2 and a String for 3 and 12 (DAOLib's
/// `core::area::Variables`, all 297 areas surveyed 2026-10-17).
///
/// Left: the other types the switch reads. An object (4, declared as -1 at 0x00704520) is declared for a template
/// (`paragon_formats::template::Variable::Object`), and no `.are` VarTable holds one (the same survey). A location (5),
/// an event (8), a command (9), an effect (10) and an item property (11) read a `Value` struct: no template of the
/// install has a struct under a VarTable entry (DAOLib's dev/gff3_schema_ut{c,i,p,m,t}.csv list `VarTable[]` with Name,
/// Type and Value alone, where a struct's fields are listed under its own path), and no area has one. A player (6, a
/// DWORD) is in no area either; a template kind's `Type` takes at most five values in those tables, the five read here.
pub fn set_vars(
    locals: &mut Locals,
    ints: &[(String, i64)],
    floats: &[(String, f32)],
    texts: &[(String, u8, String)],
    changed: bool,
) {
    for (name, value) in ints {
        locals.ints.set_local(name.clone(), *value as i32, changed); // CALL 0x00703DB0 at 0x00704442
    }
    for (name, value) in floats {
        locals.floats.set_local(name.clone(), *value, changed); // CALL 0x00703DF0 at 0x00704480
    }
    for (name, kind, value) in texts {
        if *kind == RESOURCE_TEXT {
            locals.resources.set_local(name.clone(), value.clone(), changed); // CALL 0x00704200 at 0x007047CF
        } else {
            locals.strings.set_local(name.clone(), value.clone(), changed); // CALL 0x00703E30 at 0x00704511
        }
    }
}

/// The area object's variables as the area is made with them, before a save's are laid over: the `.are`'s whole
/// VarTable (AREA_PARTY_CAMP, PARTY_PICKER_ENABLED, ...) and AREA_ID (its row of areadata.gda, which the engine reads
/// when the area loads, 0x00688340).
pub fn declared_locals(
    ints: &[(String, i64)],
    floats: &[(String, f32)],
    texts: &[(String, u8, String)],
    area_id: Option<i32>,
) -> Locals {
    let mut l = Locals::default();
    set_vars(&mut l, ints, floats, texts, AREA_VARS_CHANGED);
    if let Some(n) = area_id {
        l.ints.declare("AREA_ID".into(), n);
    }
    l
}

#[cfg(test)]
mod tests;
