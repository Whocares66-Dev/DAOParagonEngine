use super::GameMode;

/// While the game is in combat mode, the camera's update shall not set the controlled creature's resting look; in
/// explore mode it shall, and in no other mode. [UpdateCamera 0x0070B6C0: 0x0070B707; the vftables' slots
/// 0x00B163EC and 0x00B1D914]
#[test]
fn the_resting_look_follows_the_camera_in_explore_and_not_in_combat() {
    for n in -1..=12 {
        let mode = GameMode::try_from(n).unwrap();
        assert_eq!(mode.updates_look_at_offset(), mode == GameMode::Explore, "{mode:?}");
    }
    assert!(!GameMode::Combat.updates_look_at_offset());
}

/// The explore camera controller's update (its vtable +0x1C, 0x0070B6E7) is called by
/// `GameModeExplore::UpdateCamera` (0x0070B6C0), which combat inherits. Every other mode has
/// `GameMode::UpdateCamera` (0x006942C0), which updates the rig alone, so the explore camera runs in explore and
/// combat only.
#[test]
fn update_camera_0x0070b6c0_runs_the_explore_controller_in_explore_and_combat_only() {
    for n in -1..=12 {
        let mode = GameMode::try_from(n).unwrap();
        assert_eq!(
            mode.is_explore_or_combat(),
            matches!(mode, GameMode::Explore | GameMode::Combat),
            "{mode:?}"
        );
    }
}

/// `CClientExoApp::GetGameMode` (0x005D5E70) answers the controller's current mode (0x00640060 reading its +0x5C):
/// the mode a new world starts in, then each mode a switch enters, by its script number. 0x0064006B: with no
/// current mode object the answer is -1 (`OR EAX,0xffffffff`), GM_INVALID, which a caller reads back as
/// [`GameMode::Invalid`].
#[test]
fn get_game_mode_0x005d5e70_answers_the_mode_the_last_switch_entered_or_minus_one() {
    let mut world = crate::world::World::default();
    assert_eq!(i32::from(world.game_mode_controller().mode()), 0);
    world.ask_and_take(GameMode::Combat, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
    assert_eq!(i32::from(world.game_mode_controller().mode()), 1);
    world.ask_and_take(GameMode::Explore, false);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert_eq!(i32::from(world.game_mode_controller().mode()), 0);
    assert_eq!(i32::from(GameMode::Invalid), -1);
    assert_eq!(GameMode::try_from(-1), Ok(GameMode::Invalid));
}

#[test]
fn a_mode_goes_to_its_number_and_back() {
    for (n, mode) in (-1..=12).zip(GameMode::ALL) {
        assert_eq!(mode as i32, n);
        assert_eq!(i32::from(mode), n);
        assert_eq!(GameMode::try_from(n), Ok(mode));
    }
    assert_eq!(GameMode::try_from(13), Err(13));
    assert_eq!(GameMode::try_from(-2), Err(-2));
    assert_eq!(GameMode::default(), GameMode::Explore);
}

#[test]
fn the_modes_slots_are_the_exes() {
    let world: Vec<_> = GameMode::ALL.into_iter().filter(|m| m.runs_world()).collect();
    assert_eq!(
        world,
        [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::Gui,
            GameMode::Dialog,
            GameMode::FlyCam,
            GameMode::Pregame
        ]
    );
    assert!(!GameMode::Cutscene.runs_world() && !GameMode::Loading.runs_world());
    let perceiving: Vec<_> = GameMode::ALL.into_iter().filter(|m| m.perceives()).collect();
    assert_eq!(perceiving, [GameMode::Explore, GameMode::Combat]);
    let base: Vec<_> = GameMode::ALL.into_iter().filter(|m| m.is_base()).collect();
    assert_eq!(
        base,
        [
            GameMode::Explore,
            GameMode::Combat,
            GameMode::Dead,
            GameMode::FlyCam,
            GameMode::Fixed
        ]
    );
    let taking: Vec<_> = GameMode::ALL.into_iter().filter(|m| m.slots().takes_data).collect();
    assert_eq!(
        taking,
        [
            GameMode::Dialog,
            GameMode::Cutscene,
            GameMode::Pregame,
            GameMode::Loading
        ]
    );
}

/// `Stub::ReturnFalse` (0x005C5E80) as Loading's slot 20 (vftable 0x00B108D4 + 0x50): its update does not reach
/// `CCModule::Update` (0x006946B9), where explore's does; as slot 21 (+0x54, ambient barks) of every mode but
/// explore and combat; as the party picker's slot 18 (+0x48): no world pass while it is up.
#[test]
fn return_false_0x005c5e80_loading_updates_no_module_only_explore_and_combat_bark_the_picker_runs_no_world() {
    assert!(!GameMode::Loading.updates_module());
    assert!(GameMode::Explore.updates_module());
    let barking: Vec<_> = GameMode::ALL.into_iter().filter(|m| m.ambient_barks()).collect();
    assert_eq!(barking, [GameMode::Explore, GameMode::Combat]);
    assert!(!GameMode::PartyPicker.runs_world());
    assert!(GameMode::Explore.runs_world());
}

/// `Stub::ReturnFalse` (0x005C5E80) as slots 10 (base) and 12 (interruptible) of the cutscene (0x00B0E76C), movie
/// (0x00B11604) and dialog (0x00B0E3DC) modes: unfinished, they take no request even with one waiting on the stack.
#[test]
fn return_false_0x005c5e80_a_cut_a_movie_or_a_conversation_takes_no_request() {
    for mode in [GameMode::Cutscene, GameMode::Movie, GameMode::Dialog] {
        assert!(!mode.is_base(), "{mode:?}");
        assert!(!mode.take_request(false, false, true), "{mode:?}");
        assert!(mode.take_request(true, false, true), "{mode:?} takes it once finished");
    }
}

/// GameModeLoading::ShouldUpdateLod 0x006C58E0 (`MOV AL, [ECX+0x14B]; RET`): the answer is the mode's own byte as
/// it stands. A playing movie, which decides the dialogue mode's answer (0x00692200), does not enter it.
#[test]
fn should_update_lod_0x006c58e0_answers_the_loading_modes_byte() {
    for movie_playing in [false, true] {
        assert!(!GameMode::Loading.should_update_lod(movie_playing, false));
        assert!(GameMode::Loading.should_update_lod(movie_playing, true));
    }
}

/// GameModeLoading::ShouldUpdateLod 0x006C58E0 has no store: asking leaves the gate and the load's other bytes as
/// they were, a second ask answers the same, and the active and interruptible bytes do not enter the answer.
#[test]
fn should_update_lod_0x006c58e0_reads_only_its_byte_and_writes_nothing() {
    for gate in [false, true] {
        for interruptible in [false, true] {
            let mut world = crate::world::World::default();
            world.begin_loading(7);
            if gate {
                world.set_loading_lod();
            }
            world.interface_mut().loading.interruptible = interruptible;
            let before = (
                world.interface().loading_lod,
                world.interface().loading,
                world.game_mode_controller().mode(),
            );
            for ask in ["first", "second"] {
                assert_eq!(
                    world.should_update_lod(false),
                    gate,
                    "gate {gate}, interruptible {interruptible}, {ask} ask"
                );
            }
            let after = (
                world.interface().loading_lod,
                world.interface().loading,
                world.game_mode_controller().mode(),
            );
            assert_eq!(before, after, "gate {gate}, interruptible {interruptible}");
        }
    }
}

/// GM_LOADING) skips the floaty layer's pass; every other mode runs it. (0x005D548C, no mode controller, is a core
/// that always has one.)
#[test]
fn update_gui_0x005d5460() {
    assert_eq!(GameMode::Loading as i32, 9);
    assert!(!GameMode::Loading.floaty_layer_updates());
    for mode in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::Pregame,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ] {
        assert!(mode.floaty_layer_updates(), "{mode:?}");
    }
}

/// 0x0069465D (`GameMode::Update`): the frame tail runs `LodManager::Update` only where the mode's slot 0x44 says
/// so: the dialogue and cutscene modes' while no movie plays (both vftables' slot is 0x00692200: 0x00B0E420,
/// 0x00B0E7B0), the loading mode's by its byte +0x14B (0x006C58E0), every other mode's always (0x004137C0). The
/// jumps at 0x006946AC and 0x006946B9 are the module update's gates, the exe's other slot (0x50).
#[test]
fn game_mode_update_runs_the_lod_pass_where_the_mode_says() {
    use crate::gui::GameMode;
    assert!(GameMode::Explore.should_update_lod(false, false));
    assert!(GameMode::Combat.should_update_lod(true, false));
    for scene in [GameMode::Dialog, GameMode::Cutscene] {
        assert!(scene.should_update_lod(false, false), "{scene:?}");
        assert!(
            !scene.should_update_lod(true, false),
            "{scene:?}: a movie playing holds the LOD bands"
        );
    }
    // The loading mode's is its own byte, off until a load step sets it.
    assert!(!GameMode::Loading.should_update_lod(false, false));
    assert!(GameMode::Loading.should_update_lod(false, true));
}
