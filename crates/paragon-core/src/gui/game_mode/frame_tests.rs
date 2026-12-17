use super::GameMode;

/// The explore camera controller's update (its vtable +0x1C, 0x0070B6E7) is called by
/// `GameModeExplore::UpdateCamera` (0x0070B6C0), which combat inherits. Every other mode has
/// `GameMode::UpdateCamera` (0x006942C0), which updates the rig alone, so the explore camera runs in explore and
/// combat only.
#[test]
fn update_camera_0x0070b6c0_runs_the_explore_controller_in_explore_and_combat_only() {
    let running: Vec<_> = GameMode::ALL
        .into_iter()
        .filter(|mode| mode.is_explore_or_combat())
        .collect();
    assert_eq!(running, [GameMode::Explore, GameMode::Combat]);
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

/// The script.ldf GM_* constants used by GetGameMode (529) and SetGameMode (530).
#[test]
fn game_modes_use_the_script_numbers() {
    use GameMode::*;
    for (n, mode) in [
        (-1, Invalid),
        (0, Explore),
        (1, Combat),
        (2, Dead),
        (3, Gui),
        (4, Dialog),
        (5, Cutscene),
        (6, FlyCam),
        (7, Fixed),
        (8, Pregame),
        (9, Loading),
        (10, Movie),
        (11, CharGen),
        (12, PartyPicker),
    ] {
        assert_eq!(i32::from(mode), n);
        assert_eq!(GameMode::try_from(n), Ok(mode));
    }
    assert_eq!(GameMode::try_from(13), Err(13));
    assert_eq!(GameMode::try_from(-2), Err(-2));
    assert_eq!(GameMode::default(), GameMode::Explore);
}

/// GameModeController uses these mode slots to run objects (0x00641F90), file base requests
/// (0x006414A0) and decide which requests require data (0x00640C60).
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

/// GameModeLoading::ShouldUpdateLod (0x006C58E0) reads the loading mode's gate alone.
#[test]
fn loading_lod_is_independent_of_movies_and_interruptibility() {
    for gate in [false, true] {
        for interruptible in [false, true] {
            let mut world = crate::world::World::default();
            world.begin_loading(7);
            if gate {
                world.set_loading_lod();
            }
            world.interface_mut().loading.interruptible = interruptible;
            for movie_playing in [false, true] {
                assert_eq!(
                    world.should_update_lod(movie_playing),
                    gate,
                    "gate={gate}, interruptible={interruptible}, movie={movie_playing}"
                );
            }
        }
    }
}
