//! The module's script variables as its load declares them from the campaign's info files (`.cif`): the add-ins' that
//! extend the campaign, then the campaign's own (`CCModule::LoadCampaignCif` 0x00604E30). The files are read by
//! paragon-formats' `campaign`; the add-ins whose files are read are
//! [`crate::app::add_ins::collect_enabled_add_in_names`]'s.

use crate::scripting::value::{Engine, Value};
use crate::world::World;
use crate::world::state::script_variables::Locals;

/// A variable of a campaign file's table as `ScriptVariableTable::ReadFromListField17000` (0x00704F60) reads it, by its
/// kind: the setter it is given to and the value it is given.
#[derive(Clone, Debug, PartialEq)]
pub enum CampaignVar {
    /// Kind 1, `ForScript_SetLocalInt` (0x00703DB0).
    Int(i32),
    /// Kind 2, `ForScript_SetLocalFloat` (0x00703DF0).
    Float(f32),
    /// Kind 3, `ForScript_SetLocalString` (0x00703E30).
    String(String),
    /// Kind 4, `ForScript_SetLocalObject` (0x00703E70): OBJECT_INVALID where the file's value is no U32.
    Object(u32),
    /// Kind 6, `ForScript_SetLocalPlayer` (0x00703F50): a player's handle.
    Player(u32),
    /// Kind 12, `ForScript_SetLocalResource` (0x00704200).
    Resource(String),
}

/// `ScriptVariableTable::ReadFromListField17000` (0x00704F60) over one file's table, with the module's load's
/// arguments: create 1 and changed 0 (`ReadScriptVariablesFromCifs` 0x005FF010 and `LoadCampaignCif` 0x00604E30 both
/// pass `(reader, 1, false)`). Each variable is given to its kind's setter, which makes a name the table lacks and
/// stores the value over one it has, and leaves the record's changed byte as it is (the setters' `if (flag)`), so a
/// save writes none of them until a script sets it.
pub fn read_from_list_field_17000(locals: &mut Locals, table: &[(String, CampaignVar)]) {
    for (name, value) in table {
        let name = name.clone();
        match value {
            CampaignVar::Int(v) => _ = locals.ints.declare(name, *v),
            CampaignVar::Float(v) => _ = locals.floats.declare(name, *v),
            CampaignVar::String(v) => _ = locals.strings.declare(name, v.clone()),
            CampaignVar::Object(v) => _ = locals.objects.declare(name, *v),
            // A player is kept as the handle (core's players table keeps no changed byte: it is never saved).
            CampaignVar::Player(v) => {
                _ = locals
                    .players
                    .insert(name, Value::Engine(Engine::player(u64::from(*v))));
            }
            CampaignVar::Resource(v) => _ = locals.resources.declare(name, v.clone()),
        }
    }
}

/// The module's variables as `CCModule::LoadCampaignCif` (0x00604E30) declares them: `ReadScriptVariablesFromCifs`
/// (0x005FF010) reads the add-ins' files from the last of `add_ins` to the first (the module's `cifs`, in the order
/// `PreloadCifResources` 0x00602780 found them), then `LoadCampaignCif` reads the campaign's own table
/// (`variableTable.ReadFromListField17000(&root, 1, false)` after it), so a name in several files takes
/// the campaign's value, else the first add-in's. They become the module's locals and what it was made with
/// ([`World::insert_declared_vars`]).
pub fn declare_module_variables(
    world: &mut World,
    add_ins: &[Vec<(String, CampaignVar)>],
    campaign: &[(String, CampaignVar)],
) {
    let module = world.module();
    let Some(state) = world.script_state_mut(module) else {
        return;
    };
    for table in add_ins.iter().rev() {
        read_from_list_field_17000(&mut state.locals, table);
    }
    read_from_list_field_17000(&mut state.locals, campaign);
    let declared = state.locals.clone();
    world.insert_declared_vars(module, declared);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scripting::value::OBJECT_INVALID;

    /// The single player campaign's object variables (singleplayer.cif's ScriptVarTable: kind 4, no value).
    const OBJECTS: [&str; 9] = [
        "PARTY_BANTER_ARRAY_SLOT_1",
        "PARTY_BANTER_ARRAY_SLOT_2",
        "PARTY_BANTER_ARRAY_SLOT_3",
        "PARTY_STORE_SLOT_1",
        "PARTY_STORE_SLOT_2",
        "PARTY_STORE_SLOT_3",
        "PARTY_LEADER_STORE",
        "WORLD_MAP_CURRENT_MAP",
        "WORLD_MAP_CURRENT_LOCATION",
    ];

    fn table(vars: &[(&str, CampaignVar)]) -> Vec<(String, CampaignVar)> {
        vars.iter().map(|(n, v)| ((*n).to_owned(), v.clone())).collect()
    }

    /// When the module loads, each of the campaign's object variables shall be declared on the module as
    /// OBJECT_INVALID, its changed byte clear, and be what the module was made with. [`ReadFromListField17000`
    /// 0x00704F60: `case 4: ForScript_SetLocalObject(&key, ty == 4 ? ReadDword() : -1, create, flag)`, create 1, flag
    /// 0]
    #[test]
    fn read_from_list_field_17000_0x00704f60_declares_the_campaigns_objects_invalid() {
        let mut w = World::default();
        let objects: Vec<(String, CampaignVar)> = OBJECTS
            .iter()
            .map(|n| ((*n).to_owned(), CampaignVar::Object(OBJECT_INVALID)))
            .collect();
        declare_module_variables(&mut w, &[], &objects);
        let module = w.module();
        let locals = &w.script_state(module).expect("the module").locals;
        for name in OBJECTS {
            assert_eq!(locals.objects.get(name), Some(&OBJECT_INVALID), "{name}");
            assert!(!locals.objects.is_changed(name), "{name}: declared, not set");
        }
        let declared = w.declared_vars(module).expect("made with them");
        assert!(OBJECTS.iter().all(|n| declared.objects.contains_key(*n)));
    }

    /// When the module loads, the add-ins' files shall be read from the last to the first and the campaign's own last,
    /// so a name the campaign declares takes the campaign's value, a name only add-ins declare takes the first
    /// add-in's, and a name of one add-in alone is declared. [`ReadScriptVariablesFromCifs` 0x005FF010: `for (i =
    /// count - 1; i >= 0; --i)`; `LoadCampaignCif` 0x00604E30 reads the root after it]
    #[test]
    fn load_campaign_cif_0x00604e30_reads_the_add_ins_last_to_first_then_the_campaign() {
        let mut w = World::default();
        let first = table(&[("SHARED", CampaignVar::Int(1)), ("ADD_INS", CampaignVar::Int(1))]);
        let second = table(&[
            ("SHARED", CampaignVar::Int(2)),
            ("ADD_INS", CampaignVar::Int(2)),
            ("VAL_ROCK_NAME", CampaignVar::String("Rock".into())),
        ]);
        let campaign = table(&[("SHARED", CampaignVar::Int(3))]);
        declare_module_variables(&mut w, &[first, second], &campaign);
        let locals = &w.script_state(w.module()).expect("the module").locals;
        assert_eq!(locals.ints.get("SHARED"), Some(&3), "the campaign's own last");
        assert_eq!(
            locals.ints.get("ADD_INS"),
            Some(&1),
            "the first add-in after the second"
        );
        assert_eq!(locals.strings.get("VAL_ROCK_NAME").map(String::as_str), Some("Rock"));
        assert!(!locals.ints.is_changed("SHARED"), "no changed byte set");
    }
}
