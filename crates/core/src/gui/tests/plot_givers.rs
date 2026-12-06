//! Tests of the plot givers and the party picker's stage and shared-character names.

use super::*;

#[test]
fn plot_givers_names_stores_and_the_party_picker() {
    let mut world = World::default();
    let hero = world.hero();
    let area = world.place(hero).unwrap().area;
    let wp = world.add(ObjectType::Waypoint, "wp", "wp", area, Vec3::ZERO);
    let store = world.add(ObjectType::Store, "st", "st", area, Vec3::ZERO);
    world.get_mut(hero).unwrap().name.text = Some("Named".into());
    let (log, _) = run(
        &mut world,
        vec![
            // SetPlotGiver(hero, 2); SetPlotGiver(wp, 1): a creature's, as 1; a waypoint's not.
            int(2),
            Op::Const(Value::Object(hero)),
            action(SET_PLOT_GIVER, 2),
            int(1),
            Op::Const(Value::Object(wp)),
            action(SET_PLOT_GIVER, 2),
            // SetLocName(hero, 1234): SetName's name gone.
            int(1234),
            Op::Const(Value::Object(hero)),
            action(SET_LOC_NAME, 2),
            // OpenStore(hero): nothing; OpenStore(store).
            Op::Const(Value::Object(hero)),
            action(OPEN_STORE, 1),
            Op::Const(Value::Object(store)),
            action(OPEN_STORE, 1),
            // SetPartyPickerStage("stage", "picker").
            s("picker"),
            s("stage"),
            action(SET_PARTY_PICKER_STAGE, 2),
            Op::Retn,
        ],
    );
    let h = world.get(hero).unwrap();
    assert!(world.standing(hero).unwrap().map_marker.plot_giver);
    assert_eq!(h.name.text.as_ref(), None);
    assert_eq!(h.name.strref.as_ref(), Some(&1234));
    assert!(!world.standing(wp).unwrap().map_marker.plot_giver);
    assert_eq!(log, ["gui: store"]);
    let ui = world.interface();
    assert_eq!(ui.store, Some(store));
    assert_eq!(
        (ui.party_picker_area.as_str(), ui.party_picker_table.as_str()),
        ("stage", "picker")
    );
}

/// Runs `SetPartyPickerStage(area, table)` on the world.
fn set_party_picker_stage(world: &mut World, area: &str, table: &str) {
    set_party_picker_stage_with(world, vec![s(table), s(area)]).unwrap();
}

/// `CCModule::SetSharedCharAreaName` (0x00652370) stores the area name in the module (+0x350, `operator=` at
/// 0x006523A3) exactly as given: case, spaces and dots kept, nothing checked. Each call overwrites the name (no test of
/// the old one): the last stored wins, and an empty name is assigned like any other, so the module's name is cleared.
#[test]
fn set_shared_char_area_name_0x00652370_stores_the_name_as_given_the_last_one_winning() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, " My_Stage.ARE ", "picker");
    assert_eq!(world.interface().party_picker_area, " My_Stage.ARE ");
    set_party_picker_stage(&mut world, "stage_a", "picker");
    set_party_picker_stage(&mut world, "stage_b", "picker");
    assert_eq!(world.interface().party_picker_area, "stage_b");
    set_party_picker_stage(&mut world, "", "picker");
    assert_eq!(world.interface().party_picker_area, "");
}

/// `CCModule::SetSharedChar2DAName` (0x006523D0) stores the table name in the module (+0x36C, `operator=` at
/// 0x00652403) exactly as given: case, spaces and dots kept, nothing checked; an empty name is assigned like any other
/// (0x00652403), clearing it at the call. The table name and the area name (+0x350) are two fields: each call writes
/// the table's alone into the table name, so the two never take each other's value.
#[test]
fn set_shared_char_2da_name_0x006523d0_stores_the_name_as_given_in_its_own_field() {
    let mut world = World::default();
    set_party_picker_stage(&mut world, "stage", " Party_Picker.GDA ");
    assert_eq!(world.interface().party_picker_table, " Party_Picker.GDA ");
    set_party_picker_stage(&mut world, "stage", "");
    assert_eq!(world.interface().party_picker_table, "");
    set_party_picker_stage(&mut world, "the_area", "the_table");
    assert_eq!(world.interface().party_picker_table, "the_table");
    assert_eq!(world.interface().party_picker_area, "the_area");
}

/// `CCModule::GetPartyPicker` (0x0062EE20) answers the module's table name (+0x36C) as last stored: the default before
/// any SetPartyPickerStage, then exactly the name `SetSharedChar2DAName` (0x006523D0) wrote, case and all, the last call
/// winning.
#[test]
fn get_party_picker_answers_the_table_name_last_stored() {
    let mut world = World::default();
    assert_eq!(
        world.interface().party_picker_table,
        crate::world::area::DEFAULT_PARTY_PICKER_NAME
    );
    set_party_picker_stage(&mut world, "stage_a", "First_Table");
    assert_eq!(world.interface().party_picker_table, "First_Table");
    set_party_picker_stage(&mut world, "stage_b", "second");
    assert_eq!(world.interface().party_picker_table, "second");
}

/// SetPartyPickerStage with the given cells pushed (two arguments): the stack left, or the run's error.
fn set_party_picker_stage_with(world: &mut World, pushed: Vec<Op>) -> Result<Vec<Value>, String> {
    call(world, pushed, SET_PARTY_PICKER_STAGE, 2)
}

/// `ScriptCommand::SETSHAREDCHARAREANAME` 0x0065F8F0: a first cell that is no string fails StackPopString (JNZ at
/// 0x0065F953 not taken), so the command answers -639 (0x0065F970) and fails the script, with neither name changed. A
/// second cell that is no string fails the second StackPopString (JNZ at 0x0065F988 not taken, the jump to
/// 0x0065F955): -639, and the area name is not set although its pop succeeded.
#[test]
fn setsharedcharareaname_0x0065f8f0_a_failed_pop_fails_and_sets_neither_name() {
    for (case, pushed) in [
        ("first pop", vec![s("new_table"), int(3)]),
        ("second pop", vec![int(3), s("new_area")]),
    ] {
        let mut world = World::default();
        set_party_picker_stage(&mut world, "old_area", "old_table");
        assert!(set_party_picker_stage_with(&mut world, pushed).is_err(), "{case}");
        assert_eq!(world.interface().party_picker_area, "old_area", "{case}");
        assert_eq!(world.interface().party_picker_table, "old_table", "{case}");
    }
}

/// The first string popped is the area name, the second the table's (0x0065F9A2 copies local 0x24, the first pop's, for
/// SetSharedCharAreaName; 0x0065F9D1 local 0x8, the second's, for SetSharedChar2DAName). A success answers 0 (XOR EAX,EAX
/// at 0x0065FA1C) and pushes nothing: the cells under the two arguments are left as they were, alone.
#[test]
fn setsharedcharareaname_0x0065f8f0_the_first_string_is_the_area_the_second_the_table_and_nothing_is_pushed() {
    let mut world = World::default();
    set_party_picker_stage_with(&mut world, vec![s("second"), s("first")]).unwrap();
    assert_eq!(world.interface().party_picker_area, "first");
    assert_eq!(world.interface().party_picker_table, "second");
    let stack = set_party_picker_stage_with(&mut world, vec![int(7), s("table"), s("area")]).unwrap();
    assert_eq!(stack, [Value::Int(7)]);
}
