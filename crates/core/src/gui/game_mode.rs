//! The game mode: the mode controller's current mode (`GameModeController`, `app+0x114`), numbered as script.ldf's
//! `GM_*` constants number it (DAOLib dev/script_commands/game_modes.md, dev/TURN_BASED.md "The game mode's change").
//!
//! A script sees and asks for the mode as an int (GetGameMode 529, SetGameMode 530, `EVENT_TYPE_GAMEMODE_CHANGE`'s ints);
//! those edges convert with `as i32` and [`GameMode::try_from`]. Everything else holds the variant.
//!
//! The mode is also Bevy's state (`States`): the controller's switch, which stays core's rule and owns the current mode,
//! is published as `State<GameMode>` at the switch's point of the frame
//! ([`crate::game_modes::game_mode_controller::publish_switch`]), for presentation to read, with [`ExploreOrCombat`] the
//! state computed from it.

/// A game mode, `#[repr(i32)]` with script.ldf's numbers. As Bevy's state it is the controller's published view, written
/// only by [`crate::game_modes::game_mode_controller::publish_switch`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, bevy_state::state::States)]
#[repr(i32)]
pub enum GameMode {
    /// `GM_INVALID`: no mode; GetGameMode's answer with no current mode object, and the mode left before any switch.
    Invalid = -1,
    /// `GM_EXPLORE`: the mode a new world starts in.
    #[default]
    Explore = 0,
    /// `GM_COMBAT`.
    Combat = 1,
    /// `GM_DEAD`: the party is dead (`GameModeDead`, the death screen).
    Dead = 2,
    /// `GM_GUI`: a full-screen screen (`GameModeGUI`).
    Gui = 3,
    /// `GM_DIALOG`: a conversation (`GameModeDialog`), a stack mode that takes no request until it is over.
    Dialog = 4,
    /// `GM_CUTSCENE`: a script's cutscene (`GameModeCutscene`), the one mode that holds the world.
    Cutscene = 5,
    /// `GM_FLYCAM`.
    FlyCam = 6,
    /// `GM_FIXED`.
    Fixed = 7,
    /// `GM_PREGAME`: the start menu (`GameModePregame`).
    Pregame = 8,
    /// `GM_LOADING`: a load, a save or an area transition (`GameModeLoading`).
    Loading = 9,
    /// `GM_MOVIE`: a movie playing (`GameModeMovie`).
    Movie = 10,
    /// `GM_CHARGEN`: character creation and the level-up screen (`GameModeCharGen`).
    CharGen = 11,
    /// `GM_PARTYPICKER`: the party picker (`GameModePartyPicker`).
    PartyPicker = 12,
}

/// The answers a mode's vftable gives the controller and the world (the exe's mode table).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModeSlots {
    /// Slot 9 (+0x24): the take calls the mode's `AcceptData` (slot 5) with the request's data (0x00640C60). The modes that
    /// have it are the four that override `AcceptData`: a conversation (0x0068FDA0), a cutscene (0x00691D20), a load
    /// (0x006C6D90) and the start menu (0x0064CA30); every other mode has the base's (0x006942A0), which only frees the data.
    pub takes_data: bool,
    /// Slot 10 (+0x28): a base mode.
    pub base: bool,
    /// Slot 18 (+0x48): the world pass runs.
    pub world: bool,
    /// Slot 19 (+0x4C): perception runs.
    pub perceives: bool,
    /// Slot 21 (+0x54): ambient barks run.
    pub barks: bool,
}

impl GameMode {
    /// Whether the floaty layer is updated in this mode: `CClientExoApp::UpdateGUI` 0x005D5460 runs `GUIFloatyLayer::Update`
    /// after the GUI system's update unless the mode controller's current mode (+0x78) is 9, `GM_LOADING` (0x005D5492).
    pub const fn floaty_layer_updates(self) -> bool {
        !matches!(self, GameMode::Loading)
    }

    /// Every mode, in script.ldf's order.
    const ALL: [GameMode; 14] = [
        GameMode::Invalid,
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Gui,
        GameMode::Dialog,
        GameMode::Cutscene,
        GameMode::FlyCam,
        GameMode::Fixed,
        GameMode::Pregame,
        GameMode::Loading,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ];

    /// What the mode's vftable answers to the controller (the mode table, slots 9 to 21; read from the exe 2026-11-05,
    /// each row checked against the stubs 0x004137C0 true and 0x005C5E80 false). See [`ModeSlots`].
    pub const fn slots(self) -> ModeSlots {
        // takes_data, base, world, perceives, barks
        let (takes_data, base, world, perceives, barks) = match self {
            Self::Invalid => (false, false, false, false, false),
            Self::Explore | Self::Combat => (false, true, true, true, true),
            Self::Dead | Self::FlyCam => (false, true, true, false, false),
            Self::Gui => (false, false, true, false, false),
            Self::Dialog => (true, false, true, false, false),
            Self::Cutscene => (true, false, false, false, false),
            Self::Fixed => (false, true, false, false, false),
            Self::Pregame => (true, false, true, false, false),
            Self::Loading => (true, false, false, false, false),
            Self::Movie | Self::CharGen | Self::PartyPicker => (false, false, false, false, false),
        };
        ModeSlots {
            takes_data,
            base,
            world,
            perceives,
            barks,
        }
    }

    /// A base mode: Explore, Combat, Dead, FlyCam or Fixed (slot 10 of the mode's vftable answers true), whose request the
    /// controller files in its base slot (+0x8C) rather than on its stack (DAOLib dev/TURN_BASED.md); the others are stacked.
    pub fn is_base(self) -> bool {
        self.slots().base
    }

    /// `GameModeController::TakeRequest`'s gate (0x00640C60: 0x00640C84, 0x00640C92, 0x00640CA0, 0x00640CAE, 0x00640CC1): a request
    /// is taken when there is no current mode (`Invalid`), or the mode is a base mode (slot 10), or it is finished (slot 11,
    /// `finished`), or it is interruptible (slot 12, `interruptible`) and the request stack is not empty (`stack_waiting`).
    /// Otherwise the request waits. Slots 11 and 12 are each mode's own state, so the caller gives them: a cut's +0xCC (never
    /// interruptible, the false stub), a conversation's +0x2BC (stub), a movie's `IsFinished` (stub), a screen's
    /// byte (`GameModeGUI` 0x00718730, 0x00718740: interruptible while it is clear), the loading mode's +0x148
    /// (`IsInterruptible` 0x006C58C0; `IsFinished` 0x006C51E0), character creation's +0x86 clear (0x00719260).
    pub fn take_request(self, finished: bool, interruptible: bool, stack_waiting: bool) -> bool {
        self == Self::Invalid || self.is_base() || finished || (interruptible && stack_waiting)
    }

    /// Whether the controller's update runs the world pass (`ClientAIMaster::Update` and the objects' update,
    /// `GameModeController::Update` 0x00641F90 asks slot 18, +0x48): explore, combat, a conversation, the screens, dead, the
    /// start menu, fly-cam; not a cutscene, a load, a movie, character creation, the party picker or the fixed camera.
    pub fn runs_world(self) -> bool {
        self.slots().world
    }

    /// Whether perception runs (slot 19, +0x4C; `CCCreature::Update`'s perception, 0x006B89B0): explore and combat.
    pub fn perceives(self) -> bool {
        self.slots().perceives
    }

    /// Whether ambient barks run (slot 21, +0x54): the same two.
    pub fn ambient_barks(self) -> bool {
        self.slots().barks
    }

    /// Whether the mode's frame tail runs `LodManager::Update` (slot 17, +0x44; `GameMode::Update` 0x00694640, the test at
    /// 0x00694659 and its jump at 0x0069465D). Dialog's and Cutscene's are one body (`GameModeDialog::ShouldUpdateLod`
    /// 0x00692200, the dword at +0x44 of both vftables, 0x00B0E420 and 0x00B0E7B0): no movie plays, the renderer's movie
    /// player's `IsPlaying` (0x00468480, its byte +0x41) clear, `movie_playing` the host's answer; so a cut's movie action
    /// holds the LOD bands.
    /// Loading's (0x006C58E0, `mov al, [ecx+0x14B]`) is the mode's own byte, `loading_lod` here: cleared by its enter (0x006C5953),
    /// set by `Worker` (0x006C65C6), by `UpdateLightLoading` after `PlaceParty` (0x006C8650) and by `AreaLoadSteps` while
    /// chunks are pending (0x006C9199; DAOLib dev/LOAD_EVENTS.md). Every other mode's slot is the stub 0x004137C0, true.
    pub fn should_update_lod(self, movie_playing: bool, loading_lod: bool) -> bool {
        match self {
            Self::Dialog | Self::Cutscene => !movie_playing,
            Self::Loading => loading_lod,
            _ => true,
        }
    }

    /// Whether the mode's update reaches `CCModule::Update` (0x005FE800: the current area's update and the army's cooldowns,
    /// `ArmyControl::UpdateCooldowns` 0x006FC7B0). `GameMode::Update` (0x00694640), the tail of a mode's update, calls it where
    /// there is a module and the mode's slot 20 (+0x50) answers true (0x006946B9). Loading's slot 20 is false
    /// (`Stub::ReturnFalse` 0x005C5E80 at its vftable 0x00B108D4 + 0x50); every other mode whose update ends in
    /// `GameMode::Update` answers true (0x004137C0): Explore (vftable 0x00B16374), Combat (`GameModeCombat::Update` 0x0076E6C0
    /// is Explore's), Dead (0x00B1D734), FlyCam (0x00B1D60C), Fixed (its update is `GameMode::Update` itself), Dialog
    /// (0x00B0E3DC), Cutscene (0x00B0E76C), Pregame (0x00B06CE4), Movie (0x00B11604) and CharGen (0x00B173D4). The screens'
    /// update (`GameModeGUI::Update` 0x00717FA0) and the party picker's (0x0076C720) never call `GameMode::Update`, and with
    /// no mode there is no mode update.
    pub fn updates_module(self) -> bool {
        !matches!(self, Self::Invalid | Self::Gui | Self::Loading | Self::PartyPicker)
    }

    /// Whether the mode's camera update sets the controlled creature's resting look from the camera
    /// (`GameModeExplore::UpdateCamera` 0x0070B6C0 calls the mode's slot +0x78 at 0x0070B707): explore's slot is
    /// `UpdateLookAtOffset` (0x0070B7D0, the dword at 0x00B163EC of its vftable 0x00B16374); combat's own is a bare `RET`
    /// (0x005BDCF0, the dword at 0x00B1D914 of its vftable 0x00B1D89C), so in a fight the offset stays the (0, 0) explore's
    /// leave set (`GameModeExplore::Leave` 0x00711480) and the head does not follow the camera. No other mode has the call.
    pub fn updates_look_at_offset(self) -> bool {
        self == Self::Explore
    }

    /// Explore or combat: the modes the game itself runs in (perception, the party's follow, the aim, the cursor, the
    /// game's own keys); not a conversation, a cutscene, a movie, a screen or the start menu.
    pub fn is_explore_or_combat(self) -> bool {
        matches!(self, Self::Explore | Self::Combat)
    }

    /// A conversation or a script's cutscene: the modes the conversation's scene is up in, which most screens wait out.
    pub fn is_dialog_or_cutscene(self) -> bool {
        matches!(self, Self::Dialog | Self::Cutscene)
    }

    /// Whether a switch to this mode enters one: every mode but no mode (-1), which has no mode object, so a switch to it
    /// neither clears the camera rig's behaviours nor runs an enter (`SwitchMode` 0x00641D30: the null test at 0x00641E50,
    /// before `ClearBehaviours` 0x006C4410 at 0x00641E7E and the Enter at 0x00641E8B). Every enter runs `GameMode::Enter`
    /// (0x00694AE0), which seeds the mode's idle cursor (0x00694BD6 to 0x00694C08). The rig and the cursor are the host's,
    /// which clears and seeds them on each such switch as it is published.
    pub const fn has_enter(self) -> bool {
        !matches!(self, Self::Invalid)
    }

    /// Whether this mode's enter lets the party's members' area slots go: the dialogue mode's and the cutscene mode's,
    /// at each enter, a cut following a cut too (`CCParty::RemoveMembersAreaEntries` 0x006300B0 at `GameModeDialog::Enter`
    /// 0x0068FECB and `GameModeCutscene::Enter` 0x00692BFA). The slots are the host's
    /// ([`crate::game::move_marker::AreaSlots::remove_members_area_entries`]), let go as such a switch is published.
    pub fn releases_party_area_slots(self) -> bool {
        self.is_dialog_or_cutscene()
    }
}

/// Explore or combat ([`GameMode::is_explore_or_combat`]) as a state computed from the published mode: combat's enter is
/// explore's (`GameModeExplore::Enter` 0x0070E820, which `GameModeCombat` runs), and leaving explore for combat is
/// explore's leave, so a switch between the two runs this state's `OnExit` and `OnEnter` (`ALLOW_SAME_STATE_TRANSITIONS`,
/// Bevy's default).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ExploreOrCombat;

impl bevy_state::state::ComputedStates for ExploreOrCombat {
    type SourceStates = GameMode;

    fn compute(mode: GameMode) -> Option<Self> {
        mode.is_explore_or_combat().then_some(ExploreOrCombat)
    }
}

impl TryFrom<i32> for GameMode {
    type Error = i32;

    /// A script's mode number as its variant; a number script.ldf does not name is given back.
    fn try_from(mode: i32) -> Result<Self, i32> {
        Self::ALL.into_iter().find(|m| *m as i32 == mode).ok_or(mode)
    }
}

impl From<GameMode> for i32 {
    fn from(mode: GameMode) -> i32 {
        mode as i32
    }
}

/// What a movie mode does with its queue (`GameModeMovie::Update` 0x006DC200, `Finish` 0x006DC040, `QueueMovie` 0x006DC660):
/// the host plays the movie in [`Self::current`] and reports each frame whether its player is still going.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MovieMode {
    /// The mode is playing (+0x0 of its data): cleared by `Finish` once the queue is empty.
    pub active: bool,
    /// The movies waiting, in order.
    pub queue: std::collections::VecDeque<String>,
    /// The movie playing.
    pub current: Option<String>,
    /// `Finish` goes back to the start menu once the queue is empty, once (+0x14).
    pub return_to_start_menu: bool,
    /// The no-movies byte (+0x99): the constructor's copy (`GameModeMovie::GameModeMovie` 0x006DC5A0, at 0x006DC62D) of
    /// DragonAge.ini's `[DebugOptions] DisableMovies` (ClientOptions +0x6C4, `Options::disable_movies`), made once with the
    /// controller's modes (`GameModeController::Initialize` 0x00641870), after the options are read. While it is set
    /// `PlayMovie` (0x006DC680) and `PlayStartupMovies` (0x006DC730) do nothing.
    pub disabled: bool,
}

impl MovieMode {
    /// `GameModeMovie::Finish` (0x006DC040) with its queue empty clears the not-finished byte (+0x84, 0x006DC0F9): `IsFinished`
    /// (0x006DC3A0) answers true, and the controller's update (`World::tick`, CALL 0x00641F9A) takes the request waiting.
    pub fn finish(&mut self) {
        self.active = false;
    }

    /// `GameModeMovie::HandleMessage_SkipMovieMessage` (0x006DC130): whether a skip finishes the movie playing (`Finish`
    /// 0x006DC040, which stops it: the next queued one starts, or with none the mode ends). Refused while `[Movies] FirstRun`
    /// is set (`ClientOptions`+0x540, the JNZ at 0x006DC146; `Options::first_run`). The message is handled either way.
    pub fn handle_message_skip_movie_message(first_run: bool) -> bool {
        !first_run
    }
}

#[cfg(test)]
mod tests {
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

    /// The explore camera controller's update (its vtable +0x1C, 0x0070B6E7) is called by `GameModeExplore::UpdateCamera`
    /// (0x0070B6C0), which combat inherits. Every other mode has `GameMode::UpdateCamera` (0x006942C0), which updates the rig
    /// alone, so the explore camera runs in explore and combat only.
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

    /// `CClientExoApp::GetGameMode` (0x005D5E70) answers the controller's current mode (0x00640060 reading its +0x5C): the
    /// mode a new world starts in, then each mode a switch enters, by its script number.
    #[test]
    fn get_game_mode_0x005d5e70_answers_the_mode_the_last_switch_entered() {
        let mut world = crate::world::World::default();
        assert_eq!(i32::from(world.game_mode_controller().mode()), 0);
        world.ask_and_take(GameMode::Combat, false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
        assert_eq!(i32::from(world.game_mode_controller().mode()), 1);
        world.ask_and_take(GameMode::Explore, false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
        assert_eq!(i32::from(world.game_mode_controller().mode()), 0);
    }

    /// 0x0064006B: with no current mode object the answer is -1 (`OR EAX,0xffffffff`), GM_INVALID, which a caller reads
    /// back as [`GameMode::Invalid`].
    #[test]
    fn get_game_mode_0x005d5e70_answers_minus_one_with_no_mode() {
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
    /// `CCModule::Update` (0x006946B9), where explore's does.
    #[test]
    fn return_false_0x005c5e80_loading_updates_no_module() {
        assert!(!GameMode::Loading.updates_module());
        assert!(GameMode::Explore.updates_module());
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

    /// `Stub::ReturnFalse` (0x005C5E80) as slot 21 (+0x54, ambient barks) of every mode but explore and combat.
    #[test]
    fn return_false_0x005c5e80_only_explore_and_combat_bark() {
        let barking: Vec<_> = GameMode::ALL.into_iter().filter(|m| m.ambient_barks()).collect();
        assert_eq!(barking, [GameMode::Explore, GameMode::Combat]);
    }

    /// `Stub::ReturnFalse` (0x005C5E80) as the party picker's slot 18 (+0x48): no world pass while it is up.
    #[test]
    fn return_false_0x005c5e80_the_party_picker_runs_no_world() {
        assert!(!GameMode::PartyPicker.runs_world());
        assert!(GameMode::Explore.runs_world());
    }

    /// GameModeLoading::ShouldUpdateLod 0x006C58E0 (`MOV AL, [ECX+0x14B]; RET`): the answer is the mode's own byte as it stands.
    /// A playing movie, which decides the dialogue mode's answer (0x00692200), does not enter it.
    #[test]
    fn should_update_lod_0x006c58e0_answers_the_loading_modes_byte() {
        for movie_playing in [false, true] {
            assert!(!GameMode::Loading.should_update_lod(movie_playing, false));
            assert!(GameMode::Loading.should_update_lod(movie_playing, true));
        }
    }

    /// GameModeLoading::ShouldUpdateLod 0x006C58E0 has no store: asking leaves the gate and the load's other bytes as they
    /// were, a second ask answers the same, and the active and interruptible bytes do not enter the answer.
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
                assert_eq!(world.should_update_lod(false), gate);
                assert_eq!(world.should_update_lod(false), gate);
                let after = (
                    world.interface().loading_lod,
                    world.interface().loading,
                    world.game_mode_controller().mode(),
                );
                assert_eq!(before, after);
            }
        }
    }
}

#[cfg(test)]
// The contracts of the GUI host's frame that the core holds, through core's public API.
mod gui_host_tests {
    use crate::gui::GameMode;

    /// CClientExoApp::UpdateGUI 0x005D5460: the branch at 0x005D5492 (the mode controller's current mode, +0x78, is 9: GM_LOADING)
    /// skips the floaty layer's pass; every other mode runs it. (0x005D548C, no mode controller, is a core that always has one.)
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
}

#[cfg(test)]
// The game mode controller's switch: the requests it clears (`GameModeController::SwitchMode` 0x00641D30) and the second take
// that a request from the base slot is given once the old mode has left.
//
// The game mode controller's contracts: what a request does when it is made, and what a mode's enter or leave does.
mod game_modes_tests {

    use crate::game::effects::EffectData;
    use crate::gui::GameMode;
    use crate::gui::mode_effects::leave_resets_camera;
    use crate::math::Vec3;
    use crate::save::ask::saving_enabled;
    use crate::world::World;
    use crate::world::state::object::ObjectType;

    /// `switch_mode_clears_the_stack_for_the_pregame_mode`: 0x00641EA7, the mode 8 test, then `ClearRequests`: the
    /// requests behind the one taken are dropped at the switch.
    #[test]
    fn switch_mode_clears_the_stack_for_the_pregame_mode() {
        let mut world = World::default();
        world.ask_and_take(GameMode::Cutscene, true);
        world.ask_and_take(GameMode::Pregame, false);
        world.ask_and_take(GameMode::Movie, false);
        assert_eq!(world.game_mode_controller().requests().len(), 2);
        world.leave_cutscene();
        assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
        assert!(world.game_mode_controller().requests().is_empty());
    }

    /// `switch_mode_clears_the_stack_for_a_load_but_kind_3`: 0x00641EA0, the loading mode's kind 3 skips `ClearRequests`, any other
    /// kind clears.
    #[test]
    fn switch_mode_clears_the_stack_for_a_load_but_kind_3() {
        for (kind, kept) in [(3, 1), (7, 0)] {
            let mut world = World::default();
            world.ask_and_take(GameMode::Cutscene, true);
            if kind == 3 {
                world.ask_save(crate::save::ask::SaveAsked {
                    kind: crate::save::ask::SaveKind::PostCampaign,
                    slot: 1,
                    description: String::new(),
                });
            } else {
                world.ask_area_transition("a", "w", crate::scripting::value::OBJECT_INVALID);
            }
            world.ask_and_take(GameMode::Movie, false);
            world.leave_cutscene();
            assert_eq!(world.game_mode_controller().mode(), GameMode::Loading);
            assert_eq!(world.game_mode_controller().requests().len(), kept, "kind {kind}");
        }
    }

    /// `switch_mode_takes_a_second_request_after_the_leave`: 0x00641DE9, a base-slot request with a request put on the stack by
    /// the old mode's leave is replaced by it (0x00641DF0 not taken).
    #[test]
    fn switch_mode_takes_a_second_request_after_the_leave() {
        let mut world = World::default();
        world.ask_and_take(GameMode::Dialog, true);
        world.ask_and_take(GameMode::Explore, false);
        assert!(world.game_mode_controller().requests().is_empty());
        world.leave_dialogue_with(|w| w.ask_mode(GameMode::Movie, false));
        assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
    }

    /// `GameModeController::SetGameMode` 0x006414A0 at 0x006416C4: a base mode whose no-saving byte is set (combat, dead) turns
    /// saving off when it is asked for, even while it only waits behind a full-screen screen (which leaves the flag alone).
    #[test]
    fn set_game_mode_turns_saving_off_at_the_request_of_a_no_saving_base_mode() {
        let (mut w, _) = crate::test_support::world();
        w.ask_and_take(GameMode::Explore, true);
        w.enter_gui_mode(false);
        assert!(saving_enabled(&w), "the screen leaves the flag on");
        w.ask_and_take(GameMode::Combat, false);
        assert_eq!(
            w.game_mode_controller().mode(),
            GameMode::Gui,
            "the request waits under the screen"
        );
        assert!(!saving_enabled(&w), "saving went off with the request");
    }

    /// `GameModeController::RequestCameraReset` 0x006949C0: asked by the movie mode's leave (`GameModeMovie::Leave` 0x006DBE20, the
    /// call at 0x006DBE46) and the cutscene's (its Leave), not by explore's.
    #[test]
    fn request_camera_reset_is_asked_by_the_movie_and_cutscene_leaves() {
        assert!(leave_resets_camera(GameMode::Movie));
        assert!(leave_resets_camera(GameMode::Cutscene));
        assert!(!leave_resets_camera(GameMode::Explore));
    }

    /// `GameModes::ClearType2EffectVisualsInArea` 0x007F2FF0: a conversation's enter stops the visuals of the valid type 2
    /// effects of what its slot 0x94 answers for (0x007F30A1); a live creature keeps its own, and an invalid effect is not matched
    /// (`InvalidWordIs`).
    #[test]
    fn clear_type_2_effect_visuals_spares_a_live_creature_and_an_invalid_effect() {
        let (mut w, area) = crate::test_support::world();
        let effect = |invalid| EffectData {
            kind: 2,
            invalid,
            // Its visual made (the row in engine int 2, `ApplyVisualEffect` 0x007A00A0): only a made one is stopped (0x007A0162).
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

    /// `GameModeCutscene::Enter` (0x00692980) has the area's type 2 effects' visuals stopped too (`ClearType2EffectVisualsInArea`
    /// 0x007F2FF0, the CALL at 0x00692BFF), as the conversation's enter does.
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

    /// `GameModeCutscene::Enter` 0x00692980 (at 0x006929F4) and `Leave` 0x00692450 call `ShowRoofsForScene` with false, then
    /// true; the dialogue mode's enter calls none and puts no input group (its `BeginConversation` 0x006913E0 does both, at
    /// the first line shown), and its leave (0x006910D0) gives the roofs back and takes the group only under its `began` byte.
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
        w.modes.dialog.began = true;
        w.input_mut().modes.activate(Slot::GameMode, Group::GameModeDialog);
        w.leave_dialogue();
        assert_eq!(w.take_told::<ShowRoofsForScene>(), [shown(true)]);
        assert!(!w.modes.dialog.began);
        assert_ne!(w.input().modes.slot(Slot::GameMode), Some(Group::GameModeDialog.into()));
    }

    /// `MovementController::DirectionToTarget` 0x00A63770, at 0x00A637E2 (`Vector3::Normalized`): a creature on its aim point,
    /// closer than a squared length of 1e-6 in all three axes, faces +x; a delta over it faces its own direction, a nearly
    /// vertical one by its plane part.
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

    /// `GameModePregame::MakeCreditsFileName` 0x0064CD70: the name lowercased (A to Z only, 0x0064CE01), its spaces removed
    /// (0x0064CE49), then `_`, the language and `.cre`.
    #[test]
    fn make_credits_file_name_lowercases_and_closes_up_the_name() {
        use crate::gui::mode_effects::credits_file_name;
        assert_eq!(credits_file_name("Dao", "en-us"), "dao_en-us.cre");
        assert_eq!(
            credits_file_name("Awakening Credits", "de-de"),
            "awakeningcredits_de-de.cre"
        );
        assert_eq!(credits_file_name("dao", ""), "dao_.cre");
    }

    /// `take_request_gate_waits_under_a_mode_that_takes_none`: 0x00640CAE and 0x00640CC1, a request is taken with no mode, under a
    /// base mode, under a finished mode, and under an interruptible mode only with the stack not empty.
    #[test]
    fn take_request_gate_waits_under_a_mode_that_takes_none() {
        assert!(GameMode::Invalid.take_request(false, false, false));
        assert!(GameMode::Explore.take_request(false, false, false));
        assert!(GameMode::Combat.take_request(false, false, false));
        assert!(GameMode::Cutscene.take_request(true, false, false));
        assert!(!GameMode::Cutscene.take_request(false, false, true));
        assert!(!GameMode::Dialog.take_request(false, false, true));
        assert!(GameMode::Gui.take_request(false, true, true));
        assert!(!GameMode::Gui.take_request(false, true, false));
        assert!(GameMode::Gui.take_request(true, false, false));
    }

    /// `set_game_mode_files_and_the_update_takes`: 0x006414A0 files a base request and switches nothing; the update's take
    /// (0x00640C60) acts on it at the next tick, 0x00641EB7 zeroing the slot's force once taken.
    #[test]
    fn set_game_mode_files_and_the_update_takes() {
        let mut world = World::default();
        world.set_game_mode(GameMode::Combat, false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
        assert!(!world.game_mode_controller().base_request_force());
        // An unforced request for the current mode is dropped, a forced one is taken (0x00640D3E, 0x00640D45).
        world.set_game_mode(GameMode::Combat, false);
        world.tick(2.0);
        assert!(world.next_given_to().is_some(), "the first switch's event");
        assert!(world.next_given_to().is_none());
        world.set_game_mode(GameMode::Combat, true);
        world.tick(3.0);
        assert!(world.next_given_to().is_some());
    }

    /// `take_request_waits_under_a_mode_that_takes_none`: 0x00640CAE and 0x00640CC1, a request made under a cutscene waits across
    /// updates, and is taken when the cutscene finishes; under a screen (interruptible) a stack request is taken at once.
    #[test]
    fn take_request_waits_under_a_mode_that_takes_none() {
        let mut world = World::default();
        world.ask_and_take(GameMode::Cutscene, true);
        world.set_game_mode(GameMode::Movie, false);
        world.tick(1.0);
        world.tick(2.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Cutscene);
        assert_eq!(world.game_mode_controller().requests().len(), 1);
        world.leave_cutscene();
        assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);

        let mut world = World::default();
        world.enter_gui_mode(false);
        world.set_game_mode(GameMode::Combat, false);
        world.tick(1.0);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Gui,
            "a base request waits for the screen to close"
        );
        world.set_game_mode(GameMode::Movie, false);
        world.tick(2.0);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Movie,
            "a stack request interrupts the screen"
        );
    }

    /// Fixture: the base game's credits file in the entries' list.
    const FIXTURE_BASE_FILE: &str = "dao_en-us.cre";

    /// Fixture: an add-in's credits file in the entries' list.
    const FIXTURE_ADDIN_FILE: &str = "awakening_en-us.cre";

    /// Fixture: the options' language.
    const FIXTURE_LANGUAGE: &str = "en-us";

    /// Fixture: the base entry's title.
    const FIXTURE_BASE_TITLE: &str = "Dragon Age: Origins";

    /// `RefreshCreditEntriesMessage` 0x0064D7A0: the base entry first, then each add-in of the manager's list with a credits
    /// resource, in the list's order (the loop 0x0064D920 to 0x0064DA4E, `HasResource` 0x004C5E40 tested at 0x0064D99E); an
    /// add-in without one adds none, and its name is lowercased with its spaces removed for the file.
    #[test]
    fn handle_message_refresh_credit_entries_message_0x0064d7a0_lists_base_then_add_ins_with_credits() {
        use crate::gui::mode_effects::handle_message_refresh_credit_entries_message;
        let add_ins = [
            ("PRC_CP1_Cailan", "Cailan"),
            ("Without Credits", "None"),
            ("Awakening", "Awakening"),
        ];
        let has = |file: &str| file == "prc_cp1_cailan_en-us.cre" || file == FIXTURE_ADDIN_FILE;
        let entries =
            handle_message_refresh_credit_entries_message(FIXTURE_BASE_TITLE, &add_ins, FIXTURE_LANGUAGE, has);
        let got: Vec<(&str, &str)> = entries
            .iter()
            .map(|e| (e.title.as_str(), e.file_name.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                (FIXTURE_BASE_TITLE, FIXTURE_BASE_FILE),
                ("Cailan", "prc_cp1_cailan_en-us.cre"),
                ("Awakening", FIXTURE_ADDIN_FILE),
            ]
        );
        let alone = handle_message_refresh_credit_entries_message(FIXTURE_BASE_TITLE, &[], FIXTURE_LANGUAGE, |_| true);
        assert_eq!(alone.len(), 1, "no add-ins: the base game's entry alone");
    }

    /// `GameModePregame::HandleMessage_ShowCreditsMessage` 0x0064D050: the entry n names the credits, the chargen flag is
    /// n != 0 (0x0064D0A2), and n at or past the entries' size, or negative (unsigned `JAE` at 0x0064D09F), does nothing.
    #[test]
    fn handle_message_show_credits_message_takes_entry_n_or_nothing() {
        use crate::gui::mode_effects::{CreditEntry, handle_message_show_credits_message};
        let entry = |file: &str| CreditEntry {
            title: String::new(),
            file_name: file.into(),
        };
        let entries = [entry(FIXTURE_BASE_FILE), entry(FIXTURE_ADDIN_FILE)];
        assert_eq!(
            handle_message_show_credits_message(&entries, 0),
            Some((FIXTURE_BASE_FILE, false))
        );
        assert_eq!(
            handle_message_show_credits_message(&entries, 1),
            Some((FIXTURE_ADDIN_FILE, true))
        );
        assert_eq!(handle_message_show_credits_message(&entries, 2), None);
        assert_eq!(handle_message_show_credits_message(&entries, -1), None);
        assert_eq!(handle_message_show_credits_message(&[], 0), None);
    }

    /// `ShowPartyPickerMessage`'s handler 0x007183A0 files `SetGameMode(12, 0, 0)` (CALL 0x007183B1): filed, nothing switched; the
    /// controller's update takes it (CALL 0x00641F9A) from a base mode and from a screen, the screen's mode left first, and under a
    /// conversation it waits until the conversation ends (0x00640CAE). The take is `TakeRequest` 0x00640C60, whose gate (0x00640C84,
    /// 0x00640CC1) asks the current mode: a base mode takes it; a cutscene (`IsFinished` 0x006922D0), a movie (0x006DC3A0) and the
    /// loading mode (0x006C51E0, 0x006C58C0) answer from their state; a screen is interruptible while open (0x00718740) and finished (0x00718730) once closed;
    /// character creation's slots (0x00719260, 0x00719250) are the host's.
    #[test]
    fn set_game_mode_0x006414a0_files_the_picker_and_the_update_takes_it() {
        let mut world = World::default();
        world.set_game_mode(GameMode::PartyPicker, false);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Explore,
            "filed, not switched"
        );
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);

        let mut world = World::default();
        world.enter_gui_mode(false);
        world.set_game_mode(GameMode::PartyPicker, false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
        assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);

        let mut world = World::default();
        world.ask_and_take(GameMode::Dialog, true);
        world.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Dialog,
            "a conversation takes no request"
        );

        // The start menu is interruptible (GameModePregame vftable 0x00B06CE4, slot 12 +0x30 = 0x004137C0, `MOV AL,1; RET`).
        let mut world = World::default();
        world.ask_and_take(GameMode::Pregame, true);
        world.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
    }

    /// `GameModePartyPicker::IsFinished` 0x0076AAB0 (`MOV AL, [ECX + 0x98]`, slot 11) answers false while +0x98 is clear, as the
    /// mode is entered; its slots 10 and 12 are the false stub, so a request filed while the picker is up (a script's
    /// SetGameMode, 0x0065E511) waits and the mode stays the picker (`TakeRequest` 0x00640C60).
    #[test]
    fn party_picker_is_finished_0x0076aab0_clear_byte_holds_requests() {
        let mut world = World::default();
        world.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
        assert!(
            !world.interface().picker_finished,
            "the mode is entered with +0x98 clear"
        );
        assert!(!world.takes_request_now(), "nothing waits yet");
        world.set_game_mode(GameMode::Gui, false);
        assert!(!world.takes_request_now(), "+0x98 clear: IsFinished false");
        world.tick(2.0);
        world.tick(3.0);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::PartyPicker,
            "the take waits"
        );
        assert!(!world.takes_request_now(), "the request still waits");
    }

    /// `GameModeGUI::IsFinished` 0x00718730 (`ADD ECX, 0x84`, then `MOV AL, [ECX + 0xC]` at 0x00838210) answers false while
    /// the screen is open: the screen mode is no base mode and, with nothing on the stack, its interruptible slot (0x00718740)
    /// opens nothing, so a base request is filed in the base slot and waits there across the controller's updates.
    #[test]
    fn gui_is_finished_0x00718730_open_screen_holds_a_base_request() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
        world.set_game_mode(GameMode::Combat, false);
        assert!(!world.takes_base_request_now(), "open: IsFinished false");
        world.tick(1.0);
        world.tick(2.0);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Gui,
            "the base request waits"
        );
        assert_eq!(
            world.game_mode_controller().base_request_mode(),
            GameMode::Combat,
            "filed in the base slot"
        );
    }

    /// Once the screen closes (the byte set at 0x00717BA0, so `IsFinished` 0x00718730 answers true) the controller leaves
    /// the screen mode for the standing base slot: the base request filed while it was open becomes the mode.
    #[test]
    fn gui_is_finished_0x00718730_closed_screen_takes_the_base_slot() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        world.set_game_mode(GameMode::Combat, false);
        world.tick(1.0);
        world.leave_gui_mode();
        assert_eq!(world.game_mode_controller().mode(), GameMode::Combat);
        assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);

        let mut world = World::default();
        world.enter_gui_mode(false);
        world.leave_gui_mode();
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Explore,
            "the base the screen was entered from"
        );
    }

    /// `IsFinished` 0x00718730 is a byte load with no store (0x00838210): asking twice answers the same and leaves the mode
    /// and the base slot as they were.
    #[test]
    fn gui_is_finished_0x00718730_read_changes_nothing() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        world.set_game_mode(GameMode::Combat, false);
        let first = world.takes_base_request_now();
        let second = world.takes_base_request_now();
        assert_eq!(first, second);
        assert!(!first);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
        assert_eq!(
            world.game_mode_controller().base_request_mode(),
            GameMode::Combat,
            "the request still waits"
        );
    }

    /// `GameModeGUI::IsInterruptible` 0x00718740 (`NEG AL; SBB EAX,EAX; ADD EAX,1` on the byte +0x84+0xC) answers true
    /// while the screen is open, so with a request on the stack the take's gate opens (0x00640CAE): the request filed
    /// under the screen is taken at the next update, the screen's mode the one left.
    #[test]
    fn gui_is_interruptible_0x00718740_open_screen_takes_a_stack_request() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        world.set_game_mode(GameMode::PartyPicker, false);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Gui,
            "filed, not switched"
        );
        assert!(world.takes_request_now(), "open and a request waiting: the gate opens");
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
        assert_eq!(world.game_mode_controller().previous_mode(), GameMode::Gui);
    }

    /// Interruptible opens the take only through the stack (0x00640CC1): with the stack empty the open screen, neither
    /// finished nor a base mode, shuts the gate and a base request waits in the base slot.
    #[test]
    fn gui_is_interruptible_0x00718740_opens_nothing_with_the_stack_empty() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        assert!(!world.takes_request_now(), "nothing on the stack");
        world.set_game_mode(GameMode::Combat, false);
        assert!(
            world.game_mode_controller().requests().is_empty(),
            "a base request is not stacked"
        );
        assert!(!world.takes_request_now());
        assert!(!world.takes_base_request_now());
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
        assert_eq!(world.game_mode_controller().base_request_mode(), GameMode::Combat);
    }

    /// `IsInterruptible` 0x00718740 only reads the byte (0x00838210): asking twice answers the same and leaves the mode,
    /// the base slot and the stack as they were.
    #[test]
    fn gui_is_interruptible_0x00718740_read_changes_nothing() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        world.set_game_mode(GameMode::PartyPicker, false);
        let base = world.game_mode_controller().base_request_mode();
        let first = world.takes_request_now();
        let second = world.takes_request_now();
        assert!(first);
        assert_eq!(first, second);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
        assert_eq!(world.game_mode_controller().base_request_mode(), base);
        assert_eq!(world.game_mode_controller().requests().len(), 1);
        assert_eq!(world.game_mode_controller().requests()[0].mode, GameMode::PartyPicker);
    }

    /// Once the closing step has set +0x98 (`GameModePartyPicker::Update` 0x0076C720), `IsFinished` 0x0076AAB0 answers true and
    /// the controller's take (0x00640C60) leaves the picker: a waiting stack request is taken before the base slot, and with
    /// nothing on the stack the base slot's standing explore is taken back.
    #[test]
    fn party_picker_is_finished_0x0076aab0_set_byte_takes_the_stack_then_the_base() {
        let mut world = World::default();
        world.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        world.set_game_mode(GameMode::Gui, false);
        world.tick(2.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::PartyPicker);
        world.finish_party_picker();
        assert!(world.interface().picker_finished);
        assert!(world.takes_request_now(), "+0x98 set: IsFinished true");
        world.tick(3.0);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Gui,
            "the stack's request is taken before the base slot's explore"
        );

        let mut world = World::default();
        world.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        world.finish_party_picker();
        world.tick(2.0);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Explore,
            "an empty stack falls back to the base slot"
        );
    }

    /// `GameModeMovie::Finish` 0x006DC040 clears +0x84 (0x006DC0F9) before `ReturnToStartMenu(0)` files GM_PREGAME (0x005DD51F): a
    /// movie playing (+0x84 set by `ForScript_PlayMovie`, 0x006DC713) takes no request; once finished, the controller's update takes
    /// it straight, with no stop at the standing base mode between (one event 60, Movie to Pregame).
    #[test]
    fn movie_finish_clears_the_byte_then_the_update_takes_the_start_menu() {
        let mut world = World::default();
        world.play_movie("");
        world.tick(1.0);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Movie);
        world.return_to_start_menu(false);
        world.tick(world.clock().now);
        assert_eq!(
            world.game_mode_controller().mode(),
            GameMode::Movie,
            "+0x84 still set: IsFinished 0x006DC3A0 false"
        );
        // The start-up list's Finish: +0x84 cleared (0x006DC0F9), then `ReturnToStartMenu(0)` (0x006DC111).
        world.interface_mut().movie.return_to_start_menu = true;
        world.finish_movie();
        world.tick(world.clock().now);
        assert_eq!(world.game_mode_controller().mode(), GameMode::Pregame);
        let mut told = Vec::new();
        while let Some((_, q)) = world.next_given_to() {
            told.push(q.event.data.ints().to_vec());
        }
        assert_eq!(
            told.last(),
            Some(&vec![GameMode::Pregame as i32, GameMode::Movie as i32])
        );
    }

    /// 0x0069465D (`GameMode::Update`): the frame tail runs `LodManager::Update` only where the mode's slot 0x44 says so: the dialogue
    /// and cutscene modes' while no movie plays (both vftables' slot is 0x00692200: 0x00B0E420, 0x00B0E7B0), the loading mode's
    /// by its byte +0x14B (0x006C58E0), every other mode's always (0x004137C0). The jumps at 0x006946AC and 0x006946B9 are the module update's gates, the exe's other slot (0x50).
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
}
