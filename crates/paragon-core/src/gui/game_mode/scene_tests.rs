use crate::game::effects::EffectData;
use crate::gui::{GameMode, mode_effects::leave_resets_camera};
use crate::math::Vec3;
use crate::world::{World, state::object::ObjectType};

/// `GameModeController::RequestCameraReset` 0x006949C0: asked by the movie mode's leave (`GameModeMovie::Leave`
/// 0x006DBE20, the call at 0x006DBE46) and the cutscene's (its Leave), not by explore's.
#[test]
fn request_camera_reset_is_asked_by_the_movie_and_cutscene_leaves() {
    assert!(leave_resets_camera(GameMode::Movie));
    assert!(leave_resets_camera(GameMode::Cutscene));
    assert!(!leave_resets_camera(GameMode::Explore));
}

/// `GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0: a conversation's enter stops the visuals of the valid
/// type 2 effects of what its slot 0x94 answers for (0x007F30A1); a live creature keeps its own, and an invalid
/// effect is not matched (`InvalidWordIs`).
#[test]
fn clear_type_2_effect_visuals_spares_a_live_creature_and_an_invalid_effect() {
    let (mut w, area) = crate::test_support::world();
    let effect = |invalid| EffectData {
        kind: 2,
        invalid,
        // Its visual made (the row in engine int 2, `ApplyVisualEffect` 0x007A00A0): only a made one is stopped
        // (0x007A0162).
        engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![0, 0, 77],
            ..Default::default()
        }),
        visual: crate::game::effects::Visual::Made,
        ..EffectData::default()
    };
    let live = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
    // A lootable corpse: its slot 0x94 (`CCCreature::ShouldShowInteractiveEffect` 0x006BA840) answers true.
    let prop = w.add(ObjectType::Creature, "dead", "dead", area, Vec3::ZERO);
    w.set_dead_for_test(prop, true);
    w.set_money(prop, 5);
    w.effects_mut(live).unwrap().push(effect(false));
    w.effects_mut(prop).unwrap().extend([effect(false), effect(true)]);
    w.ask_and_take(GameMode::Explore, true);
    w.ask_and_take(GameMode::Dialog, true);
    assert!(
        w.effects(live).unwrap()[0].visual.is_made(),
        "a live creature keeps its visual"
    );
    let stopped: Vec<bool> = w.effects(prop).unwrap().iter().map(|e| !e.visual.is_made()).collect();
    assert_eq!(stopped, [true, false], "only the valid effect's visual stops");
}

/// `GameModeCutscene::Enter` (0x00692980) has the area's type 2 effects' visuals stopped too
/// (`ClearType2EffectVisualsInArea` 0x007F2FF0, the CALL at 0x00692BFF), as the conversation's enter does.
#[test]
fn enter_0x00692980_stops_the_areas_type_2_effect_visuals() {
    let (mut w, area) = crate::test_support::world();
    // A lootable corpse: its slot 0x94 (`CCCreature::ShouldShowInteractiveEffect` 0x006BA840) answers true.
    let prop = w.add(ObjectType::Creature, "dead", "dead", area, Vec3::ZERO);
    w.set_dead_for_test(prop, true);
    w.set_money(prop, 5);
    w.effects_mut(prop).unwrap().push(EffectData {
        kind: 2,
        engine: crate::game::data_arrays::DataArrays::from(crate::game::data_arrays::Lists {
            ints: vec![0, 0, 77],
            ..Default::default()
        }),
        visual: crate::game::effects::Visual::Made,
        ..EffectData::default()
    });
    w.ask_and_take(GameMode::Explore, true);
    assert!(w.effects(prop).unwrap()[0].visual.is_made());
    w.ask_and_take(GameMode::Cutscene, true);
    assert!(!w.effects(prop).unwrap()[0].visual.is_made());
}

/// `GameModeCutscene::Enter` 0x00692980 (at 0x006929F4) and `Leave` 0x00692450 call `ShowRoofsForScene` with false,
/// then true; the dialogue mode's enter calls none and puts no input group (its `BeginConversation` 0x006913E0 does
/// both, at the first line shown), and its leave (0x006910D0) gives the roofs back and takes the group only under
/// its `began` byte.
#[test]
fn the_scene_modes_show_the_roofs_where_the_exe_calls_it() {
    use crate::game_modes::roof_fade::ShowRoofsForScene;
    use crate::input::{modes::Slot, tables::Group};
    let shown = |restore| ShowRoofsForScene { restore };
    let mut w = World::default();
    w.ask_and_take(GameMode::Cutscene, true);
    assert_eq!(w.take_told::<ShowRoofsForScene>(), [shown(false)]);
    w.leave_cutscene();
    assert_eq!(w.take_told::<ShowRoofsForScene>(), [shown(true)]);
    w.ask_and_take(GameMode::Dialog, true);
    assert!(w.take_told::<ShowRoofsForScene>().is_empty(), "the enter shows none");
    assert_eq!(w.input().modes.slot(Slot::GameMode), None, "nor puts the group");
    w.leave_dialogue();
    assert!(
        w.take_told::<ShowRoofsForScene>().is_empty(),
        "a conversation that never began"
    );
    w.ask_and_take(GameMode::Dialog, true);
    // As `BeginConversation` leaves the mode.
    w.mode_states_mut().dialog.began = true;
    w.input_mut().modes.activate(Slot::GameMode, Group::GameModeDialog);
    w.leave_dialogue();
    assert_eq!(w.take_told::<ShowRoofsForScene>(), [shown(true)]);
    assert!(!w.mode_states().dialog.began);
    assert_ne!(w.input().modes.slot(Slot::GameMode), Some(Group::GameModeDialog.into()));
}

/// `MovementController::DirectionToTarget` 0x00A63770, at 0x00A637E2 (`Vector3::Normalized`): a creature on its aim
/// point, closer than a squared length of 1e-6 in all three axes, faces +x; a delta over it faces its own
/// direction, a nearly vertical one by its plane part.
#[test]
fn direction_to_target_faces_plus_x_only_below_a_squared_millionth_in_three_axes() {
    use crate::ai::strafe::direction_to_target;
    assert_eq!(direction_to_target(Vec3::ZERO, Vec3::ZERO), Vec3::X);
    assert_eq!(direction_to_target(Vec3::ZERO, Vec3::new(0.0005, 0.0, 0.0005)), Vec3::X);
    assert_eq!(
        direction_to_target(Vec3::ZERO, Vec3::new(0.0, 2.0, 0.0)),
        Vec3::Y,
        "along +y"
    );
    assert_eq!(
        direction_to_target(Vec3::ZERO, Vec3::new(0.0, 0.0001, 3.0)).to_angle(),
        0.0,
        "a delta nearly vertical keeps its plane direction"
    );
}
