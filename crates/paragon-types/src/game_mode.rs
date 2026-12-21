//! The game mode: the mode controller's current mode (`GameModeController`, `app+0x114`), numbered as script.ldf's
//! `GM_*` constants number it (DAOLib dev/script_commands/game_modes.md, dev/TURN_BASED.md "The game mode's change").
//!
//! A script sees and asks for the mode as an int (GetGameMode 529, SetGameMode 530, `EVENT_TYPE_GAMEMODE_CHANGE`'s
//! ints); those edges convert with `as i32` and [`GameMode::try_from`]. Everything else holds the variant.
//!
//! The mode is also Bevy's state (`States`): the controller's switch, which stays core's rule and owns the current
//! mode, is published as `State<GameMode>` at the switch's point of the frame, for presentation to read, with
//! [`ExploreOrCombat`] the state computed from it.

/// A game mode, `#[repr(i32)]` with script.ldf's numbers. As Bevy's state it is the controller's published view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, bevy_state::state::States, bevy_reflect::Reflect)]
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
    /// Slot 9 (+0x24): the take calls the mode's `AcceptData` (slot 5) with the request's data (0x00640C60). The modes
    /// that have it are the four that override `AcceptData`: a conversation (0x0068FDA0), a cutscene (0x00691D20), a
    /// load (0x006C6D90) and the start menu (0x0064CA30); every other mode has the base's (0x006942A0), which only
    /// frees the data.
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
    /// Whether the mode's `Update` runs `GameMode::UpdateCamera` (`CameraRig::Update` 0x006C4C60).
    /// `GameModeGUI::Update` (0x00717FA0) and `GameModePartyPicker::Update` (0x0076C720) override
    /// `GameMode::Update` without calling the base camera update (`PartyPicker` drives its own stage
    /// camera in its running phase), and `Invalid` has no active mode object.
    pub const fn updates_camera_rig(self) -> bool {
        !matches!(self, Self::Invalid | Self::Gui | Self::PartyPicker)
    }

    /// Whether the floaty layer is updated in this mode: `CClientExoApp::UpdateGUI` 0x005D5460 runs
    /// `GUIFloatyLayer::Update` after the GUI system's update unless the mode controller's current mode (+0x78) is 9,
    /// `GM_LOADING` (0x005D5492).
    pub const fn floaty_layer_updates(self) -> bool {
        !matches!(self, Self::Loading)
    }

    /// Every mode, in script.ldf's order.
    pub const ALL: [Self; 14] = [
        Self::Invalid,
        Self::Explore,
        Self::Combat,
        Self::Dead,
        Self::Gui,
        Self::Dialog,
        Self::Cutscene,
        Self::FlyCam,
        Self::Fixed,
        Self::Pregame,
        Self::Loading,
        Self::Movie,
        Self::CharGen,
        Self::PartyPicker,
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

    /// A base mode: Explore, Combat, Dead, FlyCam or Fixed (slot 10 of the mode's vftable answers true), whose request
    /// the controller files in its base slot (+0x8C) rather than on its stack (DAOLib dev/TURN_BASED.md); the others
    /// are stacked.
    pub fn is_base(self) -> bool {
        self.slots().base
    }

    /// `GameModeController::TakeRequest`'s gate (0x00640C60: 0x00640C84, 0x00640C92, 0x00640CA0, 0x00640CAE,
    /// 0x00640CC1): a request is taken when there is no current mode (`Invalid`), or the mode is a base mode (slot 10),
    /// or it is finished (slot 11, `finished`), or it is interruptible (slot 12, `interruptible`) and the request stack
    /// is not empty (`stack_waiting`). Otherwise the request waits.
    pub fn take_request(self, finished: bool, interruptible: bool, stack_waiting: bool) -> bool {
        self == Self::Invalid || self.is_base() || finished || (interruptible && stack_waiting)
    }

    /// Whether the controller's update runs the world pass (`ClientAIMaster::Update` and the objects' update,
    /// `GameModeController::Update` 0x00641F90 asks slot 18, +0x48).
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

    /// Whether the mode's frame tail runs `LodManager::Update` (slot 17, +0x44; `GameMode::Update` 0x00694640).
    pub fn should_update_lod(self, movie_playing: bool, loading_lod: bool) -> bool {
        match self {
            Self::Dialog | Self::Cutscene => !movie_playing,
            Self::Loading => loading_lod,
            _ => true,
        }
    }

    /// Whether the mode's update reaches `CCModule::Update` (0x005FE800: the current area's update and the army's
    /// cooldowns, `ArmyControl::UpdateCooldowns` 0x006FC7B0).
    pub fn updates_module(self) -> bool {
        !matches!(self, Self::Invalid | Self::Gui | Self::Loading | Self::PartyPicker)
    }

    /// Whether the mode's camera update sets the controlled creature's resting look from the camera
    /// (`GameModeExplore::UpdateCamera` 0x0070B6C0 calls the mode's slot +0x78 at 0x0070B707).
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

    /// Whether a switch to this mode enters one: every mode but no mode (-1).
    pub const fn has_enter(self) -> bool {
        !matches!(self, Self::Invalid)
    }

    /// Whether this mode's enter lets the party's members' area slots go: the dialogue mode's and the cutscene mode's,
    /// at each enter, a cut following a cut too (`CCParty::RemoveMembersAreaEntries` 0x006300B0).
    pub fn releases_party_area_slots(self) -> bool {
        self.is_dialog_or_cutscene()
    }
}

/// Explore or combat ([`GameMode::is_explore_or_combat`]) as a state computed from the published mode.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct ExploreOrCombat;

impl bevy_state::state::ComputedStates for ExploreOrCombat {
    type SourceStates = GameMode;

    fn compute(mode: GameMode) -> Option<Self> {
        mode.is_explore_or_combat().then_some(Self)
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
    fn from(mode: GameMode) -> Self {
        mode as Self
    }
}
