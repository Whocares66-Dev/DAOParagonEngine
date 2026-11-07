//! Contracts of the dialogue mode, through core's public API (the exe's address in each name).

use paragon_core::GameMode;
use paragon_core::World;

/// GameModeDialog::Leave 0x006910D0, AddKeptCreature 0x0068F820: the mode is made once (GameModeController::Initialize) and its kept
/// walkers are never cleared, so every conversation's leave answers every walker kept in any earlier one, once each.
#[test]
fn game_mode_dialog_leave_answers_every_walker_ever_kept() {
    let mut w = World::default();
    w.set_game_mode(GameMode::Explore, true);
    w.set_game_mode(GameMode::Dialog, true);
    w.keep_out.around([0.0; 3], [4.0, 2.0, 0.0]);
    // A walker 3 m from the box's edge, walking in, is held and kept (KeepWalkerOutOfConversation 0x007A3B90); held again after its
    // state left 4 it is still one entry.
    assert!(
        w.keep_out
            .keep_walker_out(true, Some(0), 7, [-3.0, 1.0], [1.0, 0.0], 1.5)
    );
    assert!(
        w.keep_out
            .keep_walker_out(true, Some(0), 7, [-3.0, 1.0], [1.0, 0.0], 1.5)
    );
    w.leave_dialogue();
    assert_eq!(w.take_released_walkers(), [7]);
    // A later conversation keeps nobody, and its leave still answers the first one's walker.
    w.set_game_mode(GameMode::Dialog, true);
    w.keep_out.around([0.0; 3], [1.0; 3]);
    w.leave_dialogue();
    assert_eq!(w.take_released_walkers(), [7]);
}

/// 0x0068D641 (`PlaceDialogueCamera`, a creature speaker's direction to its partner through `Vector3::Normalized` 0x00451A30): a
/// direction whose squared length is under 1e-6 is the unit x, so the camera stands 0.9 m along +x, swung 15 degrees. The
/// other branches: 0x0068D543 no partner (0.9 m along the speaker's facing), 0x0068D584 and 0x0068D629 a speaker that is no
/// creature (its eyes (0, 0, 1), the way to its partner 90 per cent of it, not normalised). The rest (0x0068D4CE, 0x0068D4D8,
/// 0x0068D4EE, 0x0068D772, 0x0068D77B, 0x0068D785, 0x0068D7A1) are the host's guards.
#[test]
fn game_mode_dialog_place_dialogue_camera_takes_unit_x_for_a_degenerate_direction() {
    use paragon_core::staging::dialogue_shot;
    let swing = 15f32.to_radians();
    let eyes = Some([0.0, 0.0, 1.7]);
    // The partner 0.5 mm off in x: under the threshold, the unit x whatever its direction.
    let (from, _) = dialogue_shot([0.0; 3], [0.0, 1.0, 0.0], eyes, Some([0.0005, 0.0, 0.0]));
    assert!((from[0] - 0.9 * swing.cos()).abs() < 1e-5 && (from[1] - 0.9 * swing.sin()).abs() < 1e-5);
    // The partner 2 mm off in -y: over it, normalised, so the camera stands along -y.
    let (from, _) = dialogue_shot([0.0; 3], [0.0, 1.0, 0.0], eyes, Some([0.0, -0.002, 0.0]));
    assert!(from[1] < 0.0);
    // No partner: along the facing. No creature: 90 per cent of the way, from 1 m up.
    let (from, _) = dialogue_shot([0.0; 3], [1.0, 0.0, 0.0], eyes, None);
    assert!((from[0] - 0.9 * swing.cos()).abs() < 1e-5);
    let (from, _) = dialogue_shot([0.0; 3], [1.0, 0.0, 0.0], None, Some([10.0, 0.0, 0.0]));
    assert!((from[0] - 9.0 * swing.cos()).abs() < 1e-4 && (from[2] - 1.0).abs() < 1e-6);
}

/// 0x0069465D (`GameMode::Update`): the frame tail runs `LodManager::Update` only where the mode's slot 0x44 says so: the dialogue
/// mode's while no movie plays (0x00692200), the loading mode's never (its +0xC7, 0x006C58E0), every other mode's always
/// (0x004137C0). The jumps at 0x006946AC and 0x006946B9 are the module update's gates, the exe's other slot (0x50).
#[test]
fn game_mode_update_runs_the_lod_pass_where_the_mode_says() {
    assert!(GameMode::Explore.should_update_lod(false));
    assert!(GameMode::Combat.should_update_lod(true));
    assert!(GameMode::Cutscene.should_update_lod(false));
    assert!(GameMode::Dialog.should_update_lod(false));
    assert!(!GameMode::Dialog.should_update_lod(true));
    assert!(!GameMode::Loading.should_update_lod(false));
}
