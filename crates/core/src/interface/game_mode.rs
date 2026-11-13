//! The game mode: the mode controller's current mode (`GameModeController`, `app+0x114`), numbered as script.ldf's
//! `GM_*` constants number it (DAOLib dev/script_commands/game_modes.md, dev/TURN_BASED.md "The game mode's change").
//!
//! A script sees and asks for the mode as an int (GetGameMode 529, SetGameMode 530, `EVENT_TYPE_GAMEMODE_CHANGE`'s ints);
//! those edges convert with `as i32` and [`GameMode::try_from`]. Everything else holds the variant.

/// A game mode, `#[repr(i32)]` with script.ldf's numbers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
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
    /// 0x00694659 and its jump at 0x0069465D). Dialog's (`GameModeDialog::ShouldUpdateLod` 0x00692200) is that no movie plays:
    /// the renderer's movie player's `IsPlaying` (0x00468480, its byte +0x41) clear, `movie_playing` the host's answer.
    /// Loading's (0x006C58E0, `mov al, [ecx+0x14B]`) is the mode's own byte, `loading_lod` here: cleared by its enter (0x006C5953),
    /// set by `Worker` (0x006C65C6), by `UpdateLightLoading` after `PlaceParty` (0x006C8650) and by `AreaLoadSteps` while
    /// chunks are pending (0x006C9199; DAOLib dev/LOAD_EVENTS.md). Every other mode's slot is the stub 0x004137C0, true.
    pub fn should_update_lod(self, movie_playing: bool, loading_lod: bool) -> bool {
        match self {
            Self::Dialog => !movie_playing,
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

    /// Explore or combat: the modes the game itself runs in (perception, the party's follow, the aim, the cursor, the
    /// game's own keys); not a conversation, a cutscene, a movie, a screen or the start menu.
    pub fn is_explore_or_combat(self) -> bool {
        matches!(self, Self::Explore | Self::Combat)
    }

    /// A conversation or a script's cutscene: the modes the conversation's scene is up in, which most screens wait out.
    pub fn is_dialog_or_cutscene(self) -> bool {
        matches!(self, Self::Dialog | Self::Cutscene)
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

/// `GameModeFixed::GetCameraPose` (0x0076D350): the fixed camera's place, 6 m up the z axis, and its turn as degrees
/// (yaw, pitch, roll) for `Quaternion::FromYawPitchRoll`: 0, 30, 0.
pub const fn fixed_camera_pose() -> ([f32; 3], [f32; 3]) {
    ([0.0, 0.0, 6.0], [0.0, 30.0, 0.0])
}

/// The fly camera's keys (`GameModeFlyCam::Update` 0x0076DDF0; the input numbers are the game's).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FlyCam {
    /// Input 0x22 held: the fast speed.
    pub fast: bool,
    /// Input 0x23 held: the slow speed (wins over fast, being tested after it).
    pub slow: bool,
    /// Input 0x1E held: left.
    pub left: bool,
    /// Input 0x1F held: right.
    pub right: bool,
    /// Input 0x20 held: forward.
    pub forward: bool,
    /// Input 0x21 held: back.
    pub back: bool,
}

impl FlyCam {
    /// The speed scale: 1, 22 with the fast key, 0.03 with the slow one (0x0076DDF0, 0x0076D620).
    pub fn scale(&self) -> f32 {
        if self.slow {
            0.03
        } else if self.fast {
            22.0
        } else {
            1.0
        }
    }

    /// The keys' step in the camera's own frame (x right, y forward, z 0), 15 m/s times the scale, which the update turns by the
    /// rig's orientation and adds to its position; `None` with no step key held (the update then moves nothing).
    pub fn key_step(&self, dt: f32) -> Option<[f32; 3]> {
        let d = dt * 15.0 * self.scale();
        let axis = |plus: bool, minus: bool| (if plus { d } else { 0.0 }) - (if minus { d } else { 0.0 });
        let step = [axis(self.right, self.left), axis(self.forward, self.back), 0.0];
        (step != [0.0; 3]).then_some(step)
    }

    /// The look angles after a mouse move of (`dx`, `dy`) counts (`UpdateMouseLook` 0x0076D620): each count is half a degree,
    /// the yaw falls with dx, and the pitch is held within -90 and 90.
    pub fn look(yaw: f32, pitch: f32, dx: i32, dy: i32) -> (f32, f32) {
        (yaw - dx as f32 * 0.5, (pitch - dy as f32 * 0.5).clamp(-90.0, 90.0))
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
}

/// What the movie mode asks of the host in a frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MovieStep {
    /// Nothing: the movie plays on.
    None,
    /// Start this movie (the queue's front).
    Start(String),
    /// Stop the player; the queue was empty, so the movie ducking sound (`audio_categories/ducking/OnMovie`) stops and the mode
    /// is finished (`active` false); `to_start_menu` says the one-time return to the start menu.
    Finish { to_start_menu: bool },
}

impl MovieMode {
    /// `GameModeMovie::Finish` (0x006DC040) with its queue empty clears the not-finished byte (+0x84, 0x006DC0F9): `IsFinished`
    /// (0x006DC3A0) answers true, and the controller's update (`World::tick`, CALL 0x00641F9A) takes the request waiting.
    pub fn finish(&mut self) {
        self.active = false;
    }

    /// A movie queued behind the one playing.
    pub fn queue_movie(&mut self, name: String) {
        self.queue.push_back(name);
    }

    /// One frame: `player_playing` is whether the host's player exists and still plays. While it does nothing changes; when it
    /// is done the next queued movie starts, and with none the mode finishes (as it does at once with no player, or when not
    /// active, where the update calls `Finish` all the same).
    pub fn update(&mut self, player_exists: bool, player_playing: bool) -> MovieStep {
        if self.active && player_exists {
            if player_playing {
                return MovieStep::None;
            }
            if let Some(next) = self.queue.pop_front() {
                self.current = Some(next.clone());
                return MovieStep::Start(next);
            }
        }
        // Finish (0x006DC040): the player stopped; with the queue empty the mode ends.
        self.current = None;
        if !self.queue.is_empty() {
            return MovieStep::None;
        }
        self.finish(); // CALL 0x006DC2F0 (GameModeMovie::Update)
        MovieStep::Finish {
            to_start_menu: std::mem::take(&mut self.return_to_start_menu),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::GameMode;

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
        assert!(GameMode::Dialog.slots().takes_data && !GameMode::Explore.slots().takes_data);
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

    #[test]
    fn the_fly_cam_steps_by_its_keys() {
        use super::FlyCam;
        let none = FlyCam::default();
        assert_eq!(none.key_step(0.1), None);
        let fwd = FlyCam { forward: true, ..none };
        assert_eq!(fwd.key_step(0.1), Some([0.0, 1.5, 0.0]));
        let both = FlyCam {
            forward: true,
            back: true,
            ..none
        };
        assert_eq!(both.key_step(0.1), None);
        // The slow key is tested after the fast one and wins.
        assert_eq!(
            FlyCam {
                fast: true,
                slow: true,
                ..none
            }
            .scale(),
            0.03
        );
        assert_eq!(FlyCam { fast: true, ..none }.scale(), 22.0);
        assert_eq!(FlyCam::look(10.0, 80.0, 4, -40), (8.0, 90.0));
    }

    #[test]
    fn the_movie_mode_plays_its_queue_then_finishes_once() {
        use super::{MovieMode, MovieStep};
        let mut m = MovieMode {
            active: true,
            return_to_start_menu: true,
            ..Default::default()
        };
        m.queue_movie("b".into());
        // The player has ended: the next movie starts.
        assert_eq!(m.update(true, false), MovieStep::Start("b".into()));
        assert_eq!(m.update(true, true), MovieStep::None);
        assert_eq!(m.update(true, false), MovieStep::Finish { to_start_menu: true });
        assert!(!m.active);
        // The return is made once.
        assert_eq!(m.update(false, false), MovieStep::Finish { to_start_menu: false });
    }

    #[test]
    fn the_fixed_camera_is_six_metres_up() {
        assert_eq!(super::fixed_camera_pose(), ([0.0, 0.0, 6.0], [0.0, 30.0, 0.0]));
    }
}
