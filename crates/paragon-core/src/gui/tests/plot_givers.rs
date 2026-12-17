//! Tests of the plot givers and the party picker's stage and shared-character names.

use super::*;

#[test]
fn plot_givers_names_and_stores() {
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
            Op::Retn,
        ],
    );
    let h = world.get(hero).unwrap();
    assert!(world.standing(hero).unwrap().map_marker.plot_giver);
    assert_eq!(h.name.text.as_ref(), None);
    assert_eq!(h.name.strref.as_ref(), Some(&1234));
    assert!(!world.standing(wp).unwrap().map_marker.plot_giver);
    assert_eq!(log, ["gui: store"]);
    assert_eq!(world.interface().store, Some(store));
}

/// SetPartyPickerStage (0x0065F8F0) writes area (0x00652370) and table (0x006523D0)
/// independently, verbatim, including empty strings. GetPartyPicker (0x0062EE20)
/// starts with SharedCharacterStage's g_partyPickerName.
#[test]
fn set_party_picker_stage_replaces_both_names_verbatim_and_pushes_nothing() {
    let mut world = World::default();
    assert_eq!(world.interface().party_picker_table, "partypicker");
    for (area, table) in [
        (" My_Stage.ARE ", "picker"),
        ("stage_a", "picker"),
        ("stage_b", "picker"),
        ("", "picker"),
        ("stage", " Party_Picker.GDA "),
        ("stage", ""),
        ("the_area", "the_table"),
        ("stage_a", "First_Table"),
        ("stage_b", "second"),
        ("first", "second"),
        ("area", "table"),
    ] {
        let stack = set_party_picker_stage_with(&mut world, vec![int(7), s(table), s(area)]).unwrap();
        assert_eq!(stack, [I(7)]);
        let ui = world.interface();
        assert_eq!(
            (ui.party_picker_area.as_str(), ui.party_picker_table.as_str()),
            (area, table)
        );
    }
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
        set_party_picker_stage_with(&mut world, vec![s("old_table"), s("old_area")]).unwrap();
        assert!(set_party_picker_stage_with(&mut world, pushed).is_err(), "{case}");
        assert_eq!(world.interface().party_picker_area, "old_area", "{case}");
        assert_eq!(world.interface().party_picker_table, "old_table", "{case}");
    }
}
