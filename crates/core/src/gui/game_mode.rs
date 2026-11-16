//! The game mode: the mode controller's current mode (`GameModeController`, `app+0x114`), numbered as script.ldf's
//! `GM_*` constants number it (DAOLib dev/script_commands/game_modes.md, dev/TURN_BASED.md "The game mode's change").
//!
//! A script sees and asks for the mode as an int (GetGameMode 529, SetGameMode 530, `EVENT_TYPE_GAMEMODE_CHANGE`'s ints);
//! those edges convert with `as i32` and [`GameMode::try_from`]. Everything else holds the variant.

use crate::camera::camera_rig::Rig;
use crate::math::{Quat, Vec3};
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

/// How far up the z axis `GameModeFixed::GetCameraPose` (0x0076D350) puts the fixed camera.
const FIXED_CAMERA_HEIGHT: f32 = 6.0;
/// The pitch in degrees `GameModeFixed::GetCameraPose` (0x0076D350) gives the fixed camera.
const FIXED_CAMERA_PITCH: f32 = 30.0;

/// `GameModeFixed::GetCameraPose` (0x0076D350): the fixed camera's place, 6 m up the z axis, and its turn,
/// `Quaternion::FromYawPitchRoll` (0x004EE200, the call at 0x0076D390) of 0 yaw, 30 pitch and 0 roll in degrees.
pub fn fixed_camera_pose() -> (Vec3, Quat) {
    (
        Vec3::new(0.0, 0.0, FIXED_CAMERA_HEIGHT),
        Quat::from_yaw_pitch_roll(0.0, FIXED_CAMERA_PITCH, 0.0),
    )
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
    /// Input 0x1C (FlyCamYaw): the mouse's sideways move in counts, its `Input::IntValue` (0x008924F0).
    pub yaw: i32,
    /// Input 0x1D (FlyCamPitch): the mouse's up-and-down move in counts.
    pub pitch: i32,
    /// Input 0x24 held (FlyCamPanMode).
    pub pan: bool,
    /// Input 0x25 held (FlyCamDollyMode).
    pub dolly: bool,
    /// Input 0x26 held (FlyCamLookMode): the mouse turns the camera, before either other mode is asked.
    pub look_mode: bool,
}

/// How far the mouse's pitch half-degrees must go past 0 either way for pan or dolly mode to move the camera along y or z:
/// the doubles 0.1 at 0x00AE7D70 and -0.1 at 0x00B1D688 (`UpdateMouseLook` 0x0076D870, 0x0076D87D).
const MOUSE_MOVE_DEAD_ZONE: f64 = 0.1;

/// The part of the speed scale one half-degree of mouse moves the camera in pan or dolly mode: the doubles -0.25 at
/// 0x00B1D690 and 0.25 at 0x00AE7FE8 (`UpdateMouseLook` 0x0076D85A, 0x0076D8AB).
const MOUSE_MOVE_RATE: f32 = 0.25;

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
    /// rig's orientation and adds to its position ([`Self::update`]); `None` where the step is zero, with no step key held
    /// or each held against its opposite (the update then moves nothing).
    pub fn key_step(&self, dt: f32) -> Option<Vec3> {
        let d = dt * 15.0 * self.scale();
        let axis = |plus: bool, minus: bool| (if plus { d } else { 0.0 }) - (if minus { d } else { 0.0 });
        let step = Vec3::new(axis(self.right, self.left), axis(self.forward, self.back), 0.0);
        (step != Vec3::ZERO).then_some(step)
    }

    /// The look angles after a mouse move of (`dx`, `dy`) counts (`UpdateMouseLook` 0x0076D620): each count is half a degree,
    /// the yaw falls with dx, and the pitch is held within -90 and 90.
    pub fn look(yaw: f32, pitch: f32, dx: i32, dy: i32) -> (f32, f32) {
        (yaw - dx as f32 * 0.5, (pitch - dy as f32 * 0.5).clamp(-90.0, 90.0))
    }

    /// `GameModeFlyCam::UpdateMouseLook` (0x0076D620): the mouse's share of a fly camera frame on the mode's rig. Each count
    /// of [`Self::yaw`] and [`Self::pitch`] is half a degree, negated. In look mode the rig is turned at once
    /// (`CameraRig::SetOrientation` 0x006C4EC0, rate 0) to `FromYawPitchRoll` (0x004EE200) of [`Self::look`] of its own
    /// `Quaternion::Yaw` and `Pitch` (0x004EE310, 0x004EE370). Else, in pan or dolly mode, the camera moves at once
    /// (`CameraRig::SetPosition` 0x006C45F0, no seconds) by a step in its own frame turned by its orientation
    /// (`Quaternion::RotateVector` 0x004CB6D0): along x the yaw half-degrees times -0.25 of [`Self::scale`]; with the pitch
    /// half-degrees past [`MOUSE_MOVE_DEAD_ZONE`] either way, pan mode adds them times 0.25 of the scale along y, and dolly
    /// mode (pan not held) times -0.25 of it along z. Answers whether the mouse drives the camera: true in any mode, when the
    /// exe calls the window object's (`EclipseGame`+0xC8) slot +0x34; false with none held, when it calls its slot +0x38.
    pub fn update_mouse_look(&self, rig: &mut Rig) -> bool {
        let yaw_delta = -(self.yaw as f32) * 0.5;
        let pitch_delta = -(self.pitch as f32) * 0.5;
        if self.look_mode {
            let (yaw, pitch) = Self::look(rig.orientation.yaw(), rig.orientation.pitch(), self.yaw, self.pitch);
            rig.set_orientation(Quat::from_yaw_pitch_roll(yaw, pitch, 0.0), 0.0, false);
            return true;
        }
        if !self.pan && !self.dolly {
            return false;
        }
        let rate = self.scale() * MOUSE_MOVE_RATE;
        let mut step = Vec3::new(-rate * yaw_delta, 0.0, 0.0);
        let past = f64::from(pitch_delta);
        if !(-MOUSE_MOVE_DEAD_ZONE..=MOUSE_MOVE_DEAD_ZONE).contains(&past) {
            if self.pan {
                step.y = rate * pitch_delta;
            } else {
                step.z = pitch_delta * -rate;
            }
        }
        let moved = rig.orientation.rotate(step);
        let [x, y, z, w] = rig.place;
        rig.set_position([x + moved.x, y + moved.y, z + moved.z, w], 0.0, 0);
        true
    }

    /// `GameModeFlyCam::Update` (0x0076DDF0): one frame of the fly camera on the mode's rig. `waiting` is the mode's word
    /// +0x64: while it is set nothing moves, and it is cleared in the frame the rig is found not blending its position
    /// (`CameraRig::IsPositionBlending` 0x006C3240, the store at 0x0076DE13); the keys and the mouse are first read the
    /// frame after. Otherwise the keys' step ([`Self::key_step`]), where it is not zero (`Vector3::NotEquals` 0x004D4EF0),
    /// is turned by the rig's orientation (`Quaternion::RotateVector` 0x004CB6D0) and added to its place at once
    /// (`CameraRig::SetPosition` 0x006C45F0, no seconds), and then the mouse has its share ([`Self::update_mouse_look`],
    /// the call at 0x0076DFB1), which reads the place and the turn the keys left. Answers the mouse's answer, none while
    /// waiting, when the mouse is not asked. `GameMode::Update` (0x00694640, the call at 0x0076DFCF) ends the update either
    /// way: the camera, the LOD pass and the module are the host's frame after this.
    /// Left out: `GameModeFlyCam::UpdateAnalogInput` (0x0076D950, the call at 0x0076DFC1), the gamepad's sticks through
    /// `Input::FloatValue` (0x008925B0) of inputs 0x27 to 0x2A, bound to the gamepad's words 0x40000020 to 0x40000023 alone
    /// (input/tables.rs). Paragon has no gamepad and its inputs carry no float value for a numbered input, so each reads 0,
    /// and with all four 0 that function neither turns nor moves the rig (the jumps at 0x0076DA3D, 0x0076DAAD and
    /// 0x0076DC55).
    pub fn update(&self, rig: &mut Rig, waiting: &mut bool, dt: f32) -> Option<bool> {
        if *waiting {
            if !rig.is_position_blending() {
                *waiting = false;
            }
            return None;
        }
        if let Some(step) = self.key_step(dt) {
            let moved = rig.orientation.rotate(step);
            let [x, y, z, w] = rig.place;
            rig.set_position([x + moved.x, y + moved.y, z + moved.z, w], 0.0, 0);
        }
        Some(self.update_mouse_look(rig))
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

    /// `GameModeMovie::HandleMessage_SkipMovieMessage` (0x006DC130): whether a skip finishes the movie playing (`Finish`
    /// 0x006DC040, which stops it: the next queued one starts, or with none the mode ends). Refused while `[Movies] FirstRun`
    /// is set (`ClientOptions`+0x540, the JNZ at 0x006DC146; `Options::first_run`). The message is handled either way.
    pub fn handle_message_skip_movie_message(first_run: bool) -> bool {
        !first_run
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
    use crate::math::Vec3;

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
        assert_eq!(i32::from(world.interface.game_mode), 0);
        world.switch_mode(GameMode::Combat, false);
        assert_eq!(world.interface.game_mode, GameMode::Combat);
        assert_eq!(i32::from(world.interface.game_mode), 1);
        world.switch_mode(GameMode::Explore, false);
        assert_eq!(world.interface.game_mode, GameMode::Explore);
        assert_eq!(i32::from(world.interface.game_mode), 0);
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
        assert_eq!(fwd.key_step(0.1), Some(Vec3::new(0.0, 1.5, 0.0)));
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

    /// Whether two quaternions are the same turn to within float rounding.
    fn quat_near(a: crate::math::Quat, b: crate::math::Quat) -> bool {
        [a.x - b.x, a.y - b.y, a.z - b.z, a.w - b.w]
            .iter()
            .all(|d| d.abs() < 1e-5)
    }

    /// Whether two rig places are the same to within float rounding.
    fn place_near(a: [f32; 4], b: [f32; 4]) -> bool {
        a.iter().zip(b).all(|(p, q)| (p - q).abs() < 1e-5)
    }

    /// A rig standing at (1, 2, 3) (fourth lane 7) with `orientation`.
    fn rig_at(orientation: crate::math::Quat) -> crate::camera::camera_rig::Rig {
        let mut rig = crate::camera::camera_rig::Rig::default();
        rig.place = [1.0, 2.0, 3.0, 7.0];
        rig.orientation = orientation;
        rig
    }

    /// UpdateMouseLook 0x0076D620, look mode (0x26): the rig turns at once to FromYawPitchRoll of its own yaw and pitch less
    /// half a degree per FlyCamYaw / FlyCamPitch count, roll 0; its place stays and the window's slot +0x34 is called.
    #[test]
    fn update_mouse_look_0x0076d620_look_mode_turns_the_rig_at_once() {
        use super::FlyCam;
        use crate::math::Quat;
        let start = Quat::from_yaw_pitch_roll(30.0, 10.0, 0.0);
        let mut rig = rig_at(start);
        let cam = FlyCam {
            look_mode: true,
            yaw: 20,
            pitch: -40,
            ..FlyCam::default()
        };
        assert!(cam.update_mouse_look(&mut rig));
        let want = Quat::from_yaw_pitch_roll(start.yaw() - 10.0, start.pitch() + 20.0, 0.0);
        assert!(quat_near(rig.orientation, want), "{:?}", rig.orientation);
        assert_eq!(rig.place, [1.0, 2.0, 3.0, 7.0]);
    }

    /// UpdateMouseLook 0x0076D620: look mode's pitch is held within -90 and 90 (0x0076D6EC, 0x0076D713).
    #[test]
    fn update_mouse_look_0x0076d620_look_mode_holds_the_pitch_within_90() {
        use super::FlyCam;
        use crate::math::Quat;
        for (counts, pitch) in [(-400, 90.0), (400, -90.0)] {
            let mut rig = rig_at(Quat::IDENTITY);
            let cam = FlyCam {
                look_mode: true,
                pitch: counts,
                ..FlyCam::default()
            };
            cam.update_mouse_look(&mut rig);
            let want = Quat::from_yaw_pitch_roll(0.0, pitch, 0.0);
            assert!(quat_near(rig.orientation, want), "{counts}: {:?}", rig.orientation);
        }
    }

    /// UpdateMouseLook 0x0076D620: look mode is asked first; with pan and dolly held too the camera only turns.
    #[test]
    fn update_mouse_look_0x0076d620_look_mode_wins_over_pan_and_dolly() {
        use super::FlyCam;
        use crate::math::Quat;
        let mut rig = rig_at(Quat::IDENTITY);
        let cam = FlyCam {
            look_mode: true,
            pan: true,
            dolly: true,
            yaw: 8,
            pitch: -4,
            ..FlyCam::default()
        };
        assert!(cam.update_mouse_look(&mut rig));
        assert_eq!(rig.place, [1.0, 2.0, 3.0, 7.0]);
        assert!(quat_near(rig.orientation, Quat::from_yaw_pitch_roll(-4.0, 2.0, 0.0)));
    }

    /// UpdateMouseLook 0x0076D620: with no mode held the rig is untouched and the window's slot +0x38 is called (false).
    #[test]
    fn update_mouse_look_0x0076d620_with_no_mode_held_moves_nothing() {
        use super::FlyCam;
        use crate::math::Quat;
        let mut rig = rig_at(Quat::from_rotation_z(0.5));
        let before = rig.clone();
        let cam = FlyCam {
            yaw: 8,
            pitch: -4,
            fast: true,
            ..FlyCam::default()
        };
        assert!(!cam.update_mouse_look(&mut rig));
        assert_eq!(rig, before);
    }

    /// UpdateMouseLook 0x0076D620: pan or dolly steps along the camera's x by -0.25 x scale x the yaw half-degrees (-0.5 a
    /// count): 8 counts at scale 1 is 1 m; the place is set at once and slot +0x34 is called.
    #[test]
    fn update_mouse_look_0x0076d620_pan_or_dolly_steps_x_by_the_yaw() {
        use super::FlyCam;
        use crate::math::Quat;
        for (pan, dolly) in [(true, false), (false, true)] {
            let mut rig = rig_at(Quat::IDENTITY);
            let cam = FlyCam {
                pan,
                dolly,
                yaw: 8,
                ..FlyCam::default()
            };
            assert!(cam.update_mouse_look(&mut rig));
            assert!(place_near(rig.place, [2.0, 2.0, 3.0, 7.0]), "{:?}", rig.place);
            assert!(!rig.is_position_blending());
        }
    }

    /// UpdateMouseLook 0x0076D620: the step's scale is 1, 22 with FlyCamMoveFast, 0.03 with FlyCamMoveSlow, slow winning.
    #[test]
    fn update_mouse_look_0x0076d620_scales_the_step_by_fast_and_slow() {
        use super::FlyCam;
        use crate::math::Quat;
        for (fast, slow, x) in [
            (false, false, 1.0),
            (true, false, 22.0),
            (false, true, 0.03),
            (true, true, 0.03),
        ] {
            let mut rig = rig_at(Quat::IDENTITY);
            let cam = FlyCam {
                pan: true,
                fast,
                slow,
                yaw: 8,
                ..FlyCam::default()
            };
            cam.update_mouse_look(&mut rig);
            assert!(
                place_near(rig.place, [1.0 + x, 2.0, 3.0, 7.0]),
                "{fast} {slow}: {:?}",
                rig.place
            );
        }
    }

    /// UpdateMouseLook 0x0076D620: past the 0.1 dead zone, pan moves y by 0.25 x scale x the pitch half-degrees and dolly
    /// (pan not held) moves z by -0.25 x scale x them; with no pitch neither moves.
    #[test]
    fn update_mouse_look_0x0076d620_pan_moves_y_and_dolly_z_by_the_pitch() {
        use super::{FlyCam, MOUSE_MOVE_DEAD_ZONE};
        use crate::math::Quat;
        assert_eq!(MOUSE_MOVE_DEAD_ZONE, 0.1);
        let cases = [
            (true, false, -4, [1.0, 2.5, 3.0, 7.0]),
            (false, true, -4, [1.0, 2.0, 2.5, 7.0]),
            (true, true, -4, [1.0, 2.5, 3.0, 7.0]),
            (true, false, 4, [1.0, 1.5, 3.0, 7.0]),
            (false, true, 4, [1.0, 2.0, 3.5, 7.0]),
            (true, false, 0, [1.0, 2.0, 3.0, 7.0]),
            (false, true, 0, [1.0, 2.0, 3.0, 7.0]),
        ];
        for (pan, dolly, pitch, want) in cases {
            let mut rig = rig_at(Quat::IDENTITY);
            let cam = FlyCam {
                pan,
                dolly,
                pitch,
                ..FlyCam::default()
            };
            assert!(cam.update_mouse_look(&mut rig));
            assert!(place_near(rig.place, want), "{pan} {dolly} {pitch}: {:?}", rig.place);
        }
    }

    /// UpdateMouseLook 0x0076D620: the step is turned by the rig's orientation (RotateVector 0x004CB6D0) before it is added
    /// to the place; the orientation stays. A quarter turn about z carries the x step onto y.
    #[test]
    fn update_mouse_look_0x0076d620_turns_the_step_by_the_rig() {
        use super::FlyCam;
        use crate::math::Quat;
        let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let mut rig = rig_at(turn);
        let cam = FlyCam {
            pan: true,
            yaw: 8,
            ..FlyCam::default()
        };
        assert!(cam.update_mouse_look(&mut rig));
        assert!(place_near(rig.place, [1.0, 3.0, 3.0, 7.0]), "{:?}", rig.place);
        assert_eq!(rig.orientation, turn);
    }

    /// A fly camera with every step key and pan mode held and the mouse moved: a frame that would move the rig.
    fn busy_cam() -> super::FlyCam {
        super::FlyCam {
            right: true,
            forward: true,
            pan: true,
            yaw: 8,
            pitch: -4,
            ..super::FlyCam::default()
        }
    }

    /// Update 0x0076DDF0: with the +0x64 word set and the rig blending its position (the JNZ at 0x0076DE0D), nothing is
    /// read or moved, the word stays set and the mouse is not asked.
    #[test]
    fn update_0x0076ddf0_waits_while_the_rig_blends_its_position() {
        use crate::math::Quat;
        let mut rig = rig_at(Quat::IDENTITY);
        rig.set_position([5.0, 6.0, 7.0, 7.0], 2.0, 0);
        assert!(rig.is_position_blending());
        let before = rig.clone();
        let mut waiting = true;
        assert_eq!(busy_cam().update(&mut rig, &mut waiting, 0.1), None);
        assert!(waiting);
        assert_eq!(rig, before);
    }

    /// Update 0x0076DDF0: with the word set and the rig not blending, the word is cleared (0x0076DE13) and the frame still
    /// moves nothing and asks no mouse (the JMP at 0x0076DE1A); the next frame reads the keys and the mouse.
    #[test]
    fn update_0x0076ddf0_clears_the_wait_once_the_blend_is_over_and_moves_a_frame_later() {
        use crate::math::Quat;
        let mut rig = rig_at(Quat::IDENTITY);
        let before = rig.clone();
        let mut waiting = true;
        assert_eq!(busy_cam().update(&mut rig, &mut waiting, 0.1), None);
        assert!(!waiting);
        assert_eq!(rig, before);
        assert_eq!(busy_cam().update(&mut rig, &mut waiting, 0.1), Some(true));
        assert!(!waiting);
        assert_ne!(rig.place, before.place);
    }

    /// Update 0x0076DDF0: with no step key held the step equals zero (NotEquals 0x004D4EF0 false, the JZ at 0x0076DF6F)
    /// and the rig is not touched.
    #[test]
    fn update_0x0076ddf0_with_no_step_key_moves_nothing() {
        use super::FlyCam;
        use crate::math::Quat;
        let mut rig = rig_at(Quat::IDENTITY);
        let before = rig.clone();
        let mut waiting = false;
        let cam = FlyCam {
            fast: true,
            ..FlyCam::default()
        };
        assert_eq!(cam.update(&mut rig, &mut waiting, 0.1), Some(false));
        assert_eq!(rig, before);
        assert!(!waiting);
    }

    /// Update 0x0076DDF0: each step key adds dt x 15 x scale in the camera's frame, left -x (0x0076DE9E), right +x
    /// (0x0076DED2), forward +y (0x0076DF04), back -y (0x0076DF36), z 0; the place is set at once (SetPosition 0x006C45F0
    /// with 0 seconds). A tenth of a second at scale 1 is 1.5 m.
    #[test]
    fn update_0x0076ddf0_steps_the_rig_by_its_keys_at_once() {
        use super::FlyCam;
        use crate::math::Quat;
        let none = FlyCam::default();
        let cases = [
            (FlyCam { left: true, ..none }, [-0.5, 2.0, 3.0, 7.0]),
            (FlyCam { right: true, ..none }, [2.5, 2.0, 3.0, 7.0]),
            (FlyCam { forward: true, ..none }, [1.0, 3.5, 3.0, 7.0]),
            (FlyCam { back: true, ..none }, [1.0, 0.5, 3.0, 7.0]),
            (
                FlyCam {
                    right: true,
                    back: true,
                    ..none
                },
                [2.5, 0.5, 3.0, 7.0],
            ),
        ];
        for (cam, want) in cases {
            let mut rig = rig_at(Quat::IDENTITY);
            let mut waiting = false;
            assert_eq!(cam.update(&mut rig, &mut waiting, 0.1), Some(false));
            assert!(place_near(rig.place, want), "{cam:?}: {:?}", rig.place);
            assert!(!rig.is_position_blending(), "{cam:?}");
        }
    }

    /// Update 0x0076DDF0: a key held against its opposite cancels (the one step subtracted, the other added): both pairs
    /// give a zero step and the rig is untouched; one cancelled pair leaves the other axis' step.
    #[test]
    fn update_0x0076ddf0_opposite_keys_cancel() {
        use super::FlyCam;
        use crate::math::Quat;
        let all = FlyCam {
            left: true,
            right: true,
            forward: true,
            back: true,
            ..FlyCam::default()
        };
        let mut rig = rig_at(Quat::IDENTITY);
        let before = rig.clone();
        let mut waiting = false;
        assert_eq!(all.update(&mut rig, &mut waiting, 0.1), Some(false));
        assert_eq!(rig, before);
        let forward_only = FlyCam { back: false, ..all };
        assert_eq!(forward_only.update(&mut rig, &mut waiting, 0.1), Some(false));
        assert!(place_near(rig.place, [1.0, 3.5, 3.0, 7.0]), "{:?}", rig.place);
    }

    /// Update 0x0076DDF0: the step's scale is 1, 22 with the fast key (0x22, the float at 0x00B1D69C), 0.03 with the slow
    /// key (0x23, the float at 0x00B1D698), the slow key tested after the fast one and winning (0x0076DE77).
    #[test]
    fn update_0x0076ddf0_scales_the_step_by_fast_and_slow() {
        use super::FlyCam;
        use crate::math::Quat;
        for (fast, slow, step) in [
            (false, false, 1.5),
            (true, false, 33.0),
            (false, true, 0.045),
            (true, true, 0.045),
        ] {
            let mut rig = rig_at(Quat::IDENTITY);
            let mut waiting = false;
            let cam = FlyCam {
                fast,
                slow,
                forward: true,
                ..FlyCam::default()
            };
            cam.update(&mut rig, &mut waiting, 0.1);
            assert!(
                place_near(rig.place, [1.0, 2.0 + step, 3.0, 7.0]),
                "{fast} {slow}: {:?}",
                rig.place
            );
        }
    }

    /// Update 0x0076DDF0: the keys' step is turned by the rig's orientation (RotateVector 0x004CB6D0 with rig+0x90, the
    /// call at 0x0076DF85) before it is added to the place. A quarter turn about z carries forward (+y) onto -x and right
    /// (+x) onto +y.
    #[test]
    fn update_0x0076ddf0_turns_the_step_by_the_rig() {
        use super::FlyCam;
        use crate::math::Quat;
        let turn = Quat::from_rotation_z(std::f32::consts::FRAC_PI_2);
        let none = FlyCam::default();
        for (cam, want) in [
            (FlyCam { forward: true, ..none }, [-0.5, 2.0, 3.0, 7.0]),
            (FlyCam { right: true, ..none }, [1.0, 3.5, 3.0, 7.0]),
        ] {
            let mut rig = rig_at(turn);
            let mut waiting = false;
            cam.update(&mut rig, &mut waiting, 0.1);
            assert!(place_near(rig.place, want), "{cam:?}: {:?}", rig.place);
        }
    }

    /// Update 0x0076DDF0: the mouse's share (UpdateMouseLook 0x0076D620, the call at 0x0076DFB1) runs every frame the mode
    /// is not waiting, key step or none, and its answer is the frame's: true with look, pan or dolly mode held, false with
    /// none.
    #[test]
    fn update_0x0076ddf0_asks_the_mouse_every_frame_and_gives_its_answer() {
        use super::FlyCam;
        use crate::math::Quat;
        let none = FlyCam::default();
        for forward in [false, true] {
            for (cam, want) in [
                (FlyCam { forward, ..none }, false),
                (
                    FlyCam {
                        forward,
                        look_mode: true,
                        ..none
                    },
                    true,
                ),
                (
                    FlyCam {
                        forward,
                        pan: true,
                        ..none
                    },
                    true,
                ),
                (
                    FlyCam {
                        forward,
                        dolly: true,
                        ..none
                    },
                    true,
                ),
            ] {
                let mut rig = rig_at(Quat::IDENTITY);
                let mut waiting = false;
                assert_eq!(cam.update(&mut rig, &mut waiting, 0.1), Some(want), "{cam:?}");
            }
        }
        // Look mode's turn is made in the update: 20 counts of yaw are 10 degrees off the rig's yaw.
        let mut rig = rig_at(Quat::from_yaw_pitch_roll(30.0, 0.0, 0.0));
        let cam = FlyCam {
            look_mode: true,
            yaw: 20,
            ..none
        };
        assert_eq!(cam.update(&mut rig, &mut false, 0.1), Some(true));
        assert!(
            quat_near(rig.orientation, Quat::from_yaw_pitch_roll(20.0, 0.0, 0.0)),
            "{:?}",
            rig.orientation
        );
    }

    /// Update 0x0076DDF0: the mouse's share comes after the keys' step on the same rig (0x0076DFAC then 0x0076DFB3): with
    /// right and pan held, the keys' 1.5 m and the pan's 1 m (8 yaw counts) both land along x in the one frame.
    #[test]
    fn update_0x0076ddf0_the_mouse_moves_from_where_the_keys_left_the_rig() {
        use super::FlyCam;
        use crate::math::Quat;
        let mut rig = rig_at(Quat::IDENTITY);
        let cam = FlyCam {
            right: true,
            pan: true,
            yaw: 8,
            ..FlyCam::default()
        };
        assert_eq!(cam.update(&mut rig, &mut false, 0.1), Some(true));
        assert!(place_near(rig.place, [3.5, 2.0, 3.0, 7.0]), "{:?}", rig.place);
        assert!(!rig.is_position_blending());
    }

    /// Update 0x0076DDF0: the keys move the rig and do not turn it: with step keys and no mouse mode the orientation is
    /// the one it had.
    #[test]
    fn update_0x0076ddf0_the_keys_do_not_turn_the_rig() {
        use super::FlyCam;
        use crate::math::Quat;
        let turn = Quat::from_yaw_pitch_roll(40.0, 15.0, 0.0);
        let mut rig = rig_at(turn);
        let cam = FlyCam {
            left: true,
            forward: true,
            yaw: 30,
            pitch: 30,
            ..FlyCam::default()
        };
        assert_eq!(cam.update(&mut rig, &mut false, 0.1), Some(false));
        assert_eq!(rig.orientation, turn);
        assert_ne!(rig.place, [1.0, 2.0, 3.0, 7.0]);
    }

    /// Update 0x0076DDF0: the step is dt x 15 x scale, so a frame of no time gives a zero step and moves nothing, and
    /// twice the time moves twice as far.
    #[test]
    fn update_0x0076ddf0_the_step_grows_with_the_frame_time() {
        use super::FlyCam;
        use crate::math::Quat;
        let cam = FlyCam {
            forward: true,
            ..FlyCam::default()
        };
        let mut rig = rig_at(Quat::IDENTITY);
        let before = rig.clone();
        assert_eq!(cam.update(&mut rig, &mut false, 0.0), Some(false));
        assert_eq!(rig, before);
        cam.update(&mut rig, &mut false, 0.2);
        assert!(place_near(rig.place, [1.0, 5.0, 3.0, 7.0]), "{:?}", rig.place);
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

    /// `GameModeMovie::Finish` (0x006DC040) with movies still queued (the JNZ at 0x006DC0B8) stops the player and nothing else:
    /// +0x84 stays set, the start-up list's flag (+0x98) is left, no ducking stop. `Update` (0x006DC200) calls it so when there is
    /// no player (0x006DC25E) with the queue not empty.
    #[test]
    fn movie_finish_0x006dc040_with_a_queue_left_ends_nothing() {
        use super::{MovieMode, MovieStep};
        let mut m = MovieMode {
            active: true,
            return_to_start_menu: true,
            ..Default::default()
        };
        m.queue_movie("b".into());
        assert_eq!(m.update(false, false), MovieStep::None);
        assert!(m.active, "+0x84 not cleared");
        assert!(m.return_to_start_menu, "+0x98 not touched");
        assert_eq!(m.queue, ["b"]);
    }

    /// `GameModeMovie::Finish` (0x006DC040) stops the graphics' movie player first, whatever the queue (slot +0x18 at
    /// 0x006DC091, before the queue's test at 0x006DC099): the movie playing is over with a movie still queued and with none.
    #[test]
    fn movie_finish_0x006dc040_stops_the_movie_playing_whatever_the_queue() {
        use super::MovieMode;
        for queued in [false, true] {
            let mut m = MovieMode {
                active: true,
                current: Some("a".into()),
                ..Default::default()
            };
            if queued {
                m.queue_movie("b".into());
            }
            // No player (the JZ at 0x006DC25E): `Update` calls Finish.
            m.update(false, false);
            assert_eq!(m.current, None, "queued: {queued}");
        }
    }

    /// A movie mode as `ForScript_PlayMovie` (0x006DC680) leaves it: active (+0x84 set), playing "a", `queued` behind it.
    fn playing(queued: &[&str]) -> super::MovieMode {
        let mut m = super::MovieMode {
            active: true,
            current: Some("a".into()),
            ..Default::default()
        };
        for name in queued {
            m.queue_movie((*name).into());
        }
        m
    }

    /// `GameModeMovie::Update` (0x006DC200): while the movie plays (the player's slot 0x20 true, JNZ 0x006DC27F) nothing
    /// changes: no movie started, no `Finish`.
    #[test]
    fn movie_update_0x006dc200_leaves_a_movie_playing_alone() {
        use super::MovieStep;
        let mut m = playing(&["b"]);
        let before = m.clone();
        assert_eq!(m.update(true, true), MovieStep::None);
        assert_eq!(m, before);
    }

    /// `GameModeMovie::Update` (0x006DC200): the movie over and one queued, the queue's front is taken out (RemoveAt
    /// 0x00616D90) and started (`StartMovie`, CALL 0x006DC2D6); the mode stays active and no `Finish` is called.
    #[test]
    fn movie_update_0x006dc200_starts_the_queue_front_when_the_movie_ends() {
        use super::MovieStep;
        let mut m = playing(&["b", "c"]);
        m.return_to_start_menu = true;
        assert_eq!(m.update(true, false), MovieStep::Start("b".into()));
        assert_eq!(m.current.as_deref(), Some("b"));
        assert_eq!(m.queue, ["c"]);
        assert!(m.active);
        assert!(m.return_to_start_menu, "no Finish: +0x98 untouched");
    }

    /// `GameModeMovie::Update` (0x006DC200): the movie over and the queue empty, `Finish` (CALL 0x006DC2F0) ends the mode
    /// (+0x84 cleared) and asks the start menu for the start-up list (+0x98).
    #[test]
    fn movie_update_0x006dc200_finishes_with_the_queue_empty() {
        use super::MovieStep;
        let mut m = playing(&[]);
        m.return_to_start_menu = true;
        assert_eq!(m.update(true, false), MovieStep::Finish { to_start_menu: true });
        assert!(!m.active);
        assert_eq!(m.current, None);
    }

    /// `GameModeMovie::Update` (0x006DC200) calls `Finish` at each update while the queue is empty (0x006DC2EE): a finish
    /// each frame, the start menu asked only the first time.
    #[test]
    fn movie_update_0x006dc200_finishes_at_every_update_the_start_menu_once() {
        use super::MovieStep;
        let mut m = playing(&[]);
        m.return_to_start_menu = true;
        assert_eq!(m.update(true, false), MovieStep::Finish { to_start_menu: true });
        assert_eq!(m.update(true, false), MovieStep::Finish { to_start_menu: false });
        assert_eq!(m.update(true, false), MovieStep::Finish { to_start_menu: false });
    }

    /// `GameModeMovie::Update` (0x006DC200) with +0x84 clear (JZ 0x006DC246) calls `Finish` without reading the player or
    /// the queue: a movie still playing is not left alone, and a queued one is not started.
    #[test]
    fn movie_update_0x006dc200_not_active_goes_straight_to_finish() {
        use super::MovieStep;
        let mut m = playing(&[]);
        m.active = false;
        assert_eq!(m.update(true, true), MovieStep::Finish { to_start_menu: false });
        let mut m = playing(&["b"]);
        m.active = false;
        // Finish with the queue not empty (JNZ 0x006DC0B8) stops the player only: nothing starts, nothing ends.
        assert_eq!(m.update(true, true), MovieStep::None);
        assert_eq!(m.queue, ["b"]);
        assert_eq!(m.current, None);
    }

    /// `HandleMessage_SkipMovieMessage` (0x006DC130) with `[Movies] FirstRun` clear (+0x540 zero) calls `Finish`
    /// (0x006DC14A): the movie playing stops and, with the queue empty, the mode ends.
    #[test]
    fn skip_movie_message_0x006dc130_finishes_with_first_run_clear() {
        use super::{MovieMode, MovieStep};
        assert!(MovieMode::handle_message_skip_movie_message(false));
        // The skip stops the player; the queue being empty, the mode's next update finishes it.
        let mut m = MovieMode {
            active: true,
            current: Some("a".into()),
            ..Default::default()
        };
        assert_eq!(m.update(true, false), MovieStep::Finish { to_start_menu: false });
        assert!(!m.active);
    }

    /// With movies queued behind it, a skip's `Finish` stops only the one playing: the next one starts.
    #[test]
    fn skip_movie_message_0x006dc130_with_a_queue_starts_the_next() {
        use super::{MovieMode, MovieStep};
        assert!(MovieMode::handle_message_skip_movie_message(false));
        let mut m = MovieMode {
            active: true,
            current: Some("a".into()),
            ..Default::default()
        };
        m.queue_movie("b".into());
        assert_eq!(m.update(true, false), MovieStep::Start("b".into()));
        assert!(m.active);
    }

    /// With `[Movies] FirstRun` set (the JNZ at 0x006DC146 taken) the skip calls nothing: the movie plays on.
    #[test]
    fn skip_movie_message_0x006dc130_is_refused_while_first_run_is_set() {
        use super::{MovieMode, MovieStep};
        assert!(!MovieMode::handle_message_skip_movie_message(true));
        let mut m = MovieMode {
            active: true,
            current: Some("a".into()),
            ..Default::default()
        };
        assert_eq!(m.update(true, true), MovieStep::None);
        assert!(m.active);
    }

    /// GameModeFixed::GetCameraPose 0x0076D350: the position is (0, 0, 6), the 6.0 at 0x00AFED38 on z (0x0076D36C).
    #[test]
    fn get_camera_pose_0x0076d350_puts_the_camera_six_metres_up_z() {
        assert_eq!(super::fixed_camera_pose().0, Vec3::new(0.0, 0.0, 6.0));
    }

    /// GameModeFixed::GetCameraPose 0x0076D350: the orientation is FromYawPitchRoll (0x004EE200) of yaw 0, pitch 30, roll 0.
    #[test]
    fn get_camera_pose_0x0076d350_turns_by_from_yaw_pitch_roll_of_pitch_30() {
        assert_eq!(
            super::fixed_camera_pose().1,
            crate::math::Quat::from_yaw_pitch_roll(0.0, 30.0, 0.0)
        );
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
                world.interface.loading.interruptible = interruptible;
                let before = (
                    world.interface.loading_lod,
                    world.interface.loading,
                    world.interface.game_mode,
                );
                assert_eq!(world.should_update_lod(false), gate);
                assert_eq!(world.should_update_lod(false), gate);
                let after = (
                    world.interface.loading_lod,
                    world.interface.loading,
                    world.interface.game_mode,
                );
                assert_eq!(before, after);
            }
        }
    }

    /// The 30 goes in FromYawPitchRoll's pitch slot, a turn about x: a half angle of 15 degrees in x and w, no y or z.
    #[test]
    fn get_camera_pose_0x0076d350_pitch_is_a_turn_about_x() {
        let q = super::fixed_camera_pose().1;
        let half = 15.0_f32.to_radians();
        assert!((q.x - half.sin()).abs() < 1e-5, "{q:?}");
        assert!(q.y.abs() < 1e-6 && q.z.abs() < 1e-6, "{q:?}");
        assert!((q.w - half.cos()).abs() < 1e-5, "{q:?}");
    }

    /// GameModeFixed::GetCameraPose 0x0076D350 never reads `this`: every call gives the same pose.
    #[test]
    fn get_camera_pose_0x0076d350_is_the_same_every_call() {
        assert_eq!(super::fixed_camera_pose(), super::fixed_camera_pose());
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
    use crate::game_modes::screens::saving_enabled;
    use crate::gui::mode_effects::leave_resets_camera;
    use crate::math::Vec3;
    use crate::{
        game::effects::EffectData,
        gui::GameMode,
        world::{ObjectType, World},
    };

    /// `switch_mode_clears_the_stack_for_the_pregame_mode`: 0x00641EA7, the mode 8 test, then `ClearRequests`: the
    /// requests behind the one taken are dropped at the switch.
    #[test]
    fn switch_mode_clears_the_stack_for_the_pregame_mode() {
        let mut world = World::default();
        world.switch_mode(GameMode::Cutscene, true);
        world.switch_mode(GameMode::Pregame, false);
        world.switch_mode(GameMode::Movie, false);
        assert_eq!(world.interface.mode_requests.len(), 2);
        world.leave_cutscene();
        assert_eq!(world.interface.game_mode, GameMode::Pregame);
        assert!(world.interface.mode_requests.is_empty());
    }

    /// `switch_mode_clears_the_stack_for_a_load_but_kind_3`: 0x00641EA0, the loading mode's kind 3 skips `ClearRequests`, any other
    /// kind clears.
    #[test]
    fn switch_mode_clears_the_stack_for_a_load_but_kind_3() {
        for (kind, kept) in [(3, 1), (7, 0)] {
            let mut world = World::default();
            world.switch_mode(GameMode::Cutscene, true);
            world.switch_mode(GameMode::Loading, false);
            world.switch_mode(GameMode::Movie, false);
            world.interface.loading_kind = kind;
            world.leave_cutscene();
            assert_eq!(world.interface.game_mode, GameMode::Loading);
            assert_eq!(world.interface.mode_requests.len(), kept, "kind {kind}");
        }
    }

    /// `switch_mode_takes_a_second_request_after_the_leave`: 0x00641DE9, a base-slot request with a request put on the stack by
    /// the old mode's leave is replaced by it (0x00641DF0 not taken).
    #[test]
    fn switch_mode_takes_a_second_request_after_the_leave() {
        let mut world = World::default();
        world.switch_mode(GameMode::Dialog, true);
        world.switch_mode(GameMode::Explore, false);
        assert!(world.interface.mode_requests.is_empty());
        world.leave_dialogue_with(|w| w.switch_mode(GameMode::Movie, false));
        assert_eq!(world.interface.game_mode, GameMode::Movie);
    }

    /// `GameModeController::SetGameMode` 0x006414A0 at 0x006416C4: a base mode whose no-saving byte is set (combat, dead) turns
    /// saving off when it is asked for, even while it only waits behind a full-screen screen (which leaves the flag alone).
    #[test]
    fn set_game_mode_turns_saving_off_at_the_request_of_a_no_saving_base_mode() {
        let (mut w, _) = crate::test_support::world();
        w.switch_mode(GameMode::Explore, true);
        w.enter_gui_mode(false);
        assert!(saving_enabled(&w), "the screen leaves the flag on");
        w.switch_mode(GameMode::Combat, false);
        assert_eq!(
            w.interface.game_mode,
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
            engine: crate::game::effects::EngineArguments {
                ints: vec![0, 0, 77],
                ..Default::default()
            },
            ..EffectData::default()
        };
        let live = crate::test_support::creature(&mut w, area, 1, Vec3::ZERO);
        // A lootable corpse: its slot 0x94 (`CCCreature::ShouldShowInteractiveEffect` 0x006BA840) answers true.
        let prop = w.add(ObjectType::Creature, "dead", "dead", area, Vec3::ZERO);
        w.set_dead_for_test(prop, true);
        w.set_money(prop, 5);
        w.get_mut(live).unwrap().effects.push(effect(false));
        w.get_mut(prop).unwrap().effects.extend([effect(false), effect(true)]);
        w.switch_mode(GameMode::Explore, true);
        w.switch_mode(GameMode::Dialog, true);
        assert!(
            !w.get(live).unwrap().effects[0].visual_stopped,
            "a live creature keeps its visual"
        );
        let stopped: Vec<bool> = w.get(prop).unwrap().effects.iter().map(|e| e.visual_stopped).collect();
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
        w.get_mut(prop).unwrap().effects.push(EffectData {
            kind: 2,
            engine: crate::game::effects::EngineArguments {
                ints: vec![0, 0, 77],
                ..Default::default()
            },
            ..EffectData::default()
        });
        w.switch_mode(GameMode::Explore, true);
        assert!(!w.get(prop).unwrap().effects[0].visual_stopped);
        w.switch_mode(GameMode::Cutscene, true);
        assert!(w.get(prop).unwrap().effects[0].visual_stopped);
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
        world.interface.set_game_mode(GameMode::Combat, false);
        assert_eq!(world.interface.game_mode, GameMode::Explore);
        world.tick(1.0);
        assert_eq!(world.interface.game_mode, GameMode::Combat);
        assert!(!world.interface.base_force && !world.interface.base_pending);
        // An unforced request for the current mode is dropped, a forced one is taken (0x00640D3E, 0x00640D45).
        world.interface.set_game_mode(GameMode::Combat, false);
        world.tick(2.0);
        assert!(world.next_due_to().is_some(), "the first switch's event");
        assert!(world.next_due_to().is_none());
        world.interface.set_game_mode(GameMode::Combat, true);
        world.tick(3.0);
        assert!(world.next_due_to().is_some());
    }

    /// `take_request_waits_under_a_mode_that_takes_none`: 0x00640CAE and 0x00640CC1, a request made under a cutscene waits across
    /// updates, and is taken when the cutscene finishes; under a screen (interruptible) a stack request is taken at once.
    #[test]
    fn take_request_waits_under_a_mode_that_takes_none() {
        let mut world = World::default();
        world.switch_mode(GameMode::Cutscene, true);
        world.interface.set_game_mode(GameMode::Movie, false);
        world.tick(1.0);
        world.tick(2.0);
        assert_eq!(world.interface.game_mode, GameMode::Cutscene);
        assert_eq!(world.interface.mode_requests.len(), 1);
        world.leave_cutscene();
        assert_eq!(world.interface.game_mode, GameMode::Movie);

        let mut world = World::default();
        world.enter_gui_mode(false);
        world.interface.set_game_mode(GameMode::Combat, false);
        world.tick(1.0);
        assert_eq!(
            world.interface.game_mode,
            GameMode::Gui,
            "a base request waits for the screen to close"
        );
        world.interface.set_game_mode(GameMode::Movie, false);
        world.tick(2.0);
        assert_eq!(
            world.interface.game_mode,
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
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        assert_eq!(world.interface.game_mode, GameMode::Explore, "filed, not switched");
        world.tick(1.0);
        assert_eq!(world.interface.game_mode, GameMode::PartyPicker);

        let mut world = World::default();
        world.enter_gui_mode(false);
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        assert_eq!(world.interface.game_mode, GameMode::Gui);
        world.tick(1.0);
        assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
        assert_eq!(world.interface.previous_game_mode, GameMode::Gui);

        let mut world = World::default();
        world.switch_mode(GameMode::Dialog, true);
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        assert_eq!(
            world.interface.game_mode,
            GameMode::Dialog,
            "a conversation takes no request"
        );

        // The start menu is interruptible (GameModePregame vftable 0x00B06CE4, slot 12 +0x30 = 0x004137C0, `MOV AL,1; RET`).
        let mut world = World::default();
        world.switch_mode(GameMode::Pregame, true);
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
    }

    /// `GameModePartyPicker::IsFinished` 0x0076AAB0 (`MOV AL, [ECX + 0x98]`, slot 11) answers false while +0x98 is clear, as the
    /// mode is entered; its slots 10 and 12 are the false stub, so a request filed while the picker is up (a script's
    /// SetGameMode, 0x0065E511) waits and the mode stays the picker (`TakeRequest` 0x00640C60).
    #[test]
    fn party_picker_is_finished_0x0076aab0_clear_byte_holds_requests() {
        let mut world = World::default();
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
        assert!(!world.interface.picker_finished, "the mode is entered with +0x98 clear");
        assert!(!world.interface.takes_request_now(), "nothing waits yet");
        world.interface.set_game_mode(GameMode::Gui, false);
        assert!(!world.interface.takes_request_now(), "+0x98 clear: IsFinished false");
        world.tick(2.0);
        world.tick(3.0);
        assert_eq!(world.interface.game_mode, GameMode::PartyPicker, "the take waits");
        assert!(world.mode_request_waits(GameMode::Gui));
    }

    /// `GameModeGUI::IsFinished` 0x00718730 (`ADD ECX, 0x84`, then `MOV AL, [ECX + 0xC]` at 0x00838210) answers false while
    /// the screen is open: the screen mode is no base mode and, with nothing on the stack, its interruptible slot (0x00718740)
    /// opens nothing, so a base request is filed in the base slot and waits there across the controller's updates.
    #[test]
    fn gui_is_finished_0x00718730_open_screen_holds_a_base_request() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        assert_eq!(world.interface.game_mode, GameMode::Gui);
        world.interface.set_game_mode(GameMode::Combat, false);
        assert!(!world.interface.takes_base_request_now(), "open: IsFinished false");
        world.tick(1.0);
        world.tick(2.0);
        assert_eq!(world.interface.game_mode, GameMode::Gui, "the base request waits");
        assert_eq!(world.interface.base_mode, GameMode::Combat, "filed in the base slot");
    }

    /// Once the screen closes (the byte set at 0x00717BA0, so `IsFinished` 0x00718730 answers true) the controller leaves
    /// the screen mode for the standing base slot: the base request filed while it was open becomes the mode.
    #[test]
    fn gui_is_finished_0x00718730_closed_screen_takes_the_base_slot() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        world.interface.set_game_mode(GameMode::Combat, false);
        world.tick(1.0);
        world.leave_gui_mode();
        assert_eq!(world.interface.game_mode, GameMode::Combat);
        assert_eq!(world.interface.previous_game_mode, GameMode::Gui);

        let mut world = World::default();
        world.enter_gui_mode(false);
        world.leave_gui_mode();
        assert_eq!(
            world.interface.game_mode,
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
        world.interface.set_game_mode(GameMode::Combat, false);
        let first = world.interface.takes_base_request_now();
        let second = world.interface.takes_base_request_now();
        assert_eq!(first, second);
        assert!(!first);
        assert_eq!(world.interface.game_mode, GameMode::Gui);
        assert_eq!(world.interface.base_mode, GameMode::Combat);
        assert!(world.interface.base_pending, "the request still waits");
    }

    /// `GameModeGUI::IsInterruptible` 0x00718740 (`NEG AL; SBB EAX,EAX; ADD EAX,1` on the byte +0x84+0xC) answers true
    /// while the screen is open, so with a request on the stack the take's gate opens (0x00640CAE): the request filed
    /// under the screen is taken at the next update, the screen's mode the one left.
    #[test]
    fn gui_is_interruptible_0x00718740_open_screen_takes_a_stack_request() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        assert_eq!(world.interface.game_mode, GameMode::Gui, "filed, not switched");
        assert!(
            world.interface.takes_request_now(),
            "open and a request waiting: the gate opens"
        );
        world.tick(1.0);
        assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
        assert_eq!(world.interface.previous_game_mode, GameMode::Gui);
    }

    /// Interruptible opens the take only through the stack (0x00640CC1): with the stack empty the open screen, neither
    /// finished nor a base mode, shuts the gate and a base request waits in the base slot.
    #[test]
    fn gui_is_interruptible_0x00718740_opens_nothing_with_the_stack_empty() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        assert!(!world.interface.takes_request_now(), "nothing on the stack");
        world.interface.set_game_mode(GameMode::Combat, false);
        assert!(
            world.interface.mode_requests.is_empty(),
            "a base request is not stacked"
        );
        assert!(!world.interface.takes_request_now());
        assert!(!world.interface.takes_base_request_now());
        world.tick(1.0);
        assert_eq!(world.interface.game_mode, GameMode::Gui);
        assert_eq!(world.interface.base_mode, GameMode::Combat);
    }

    /// `IsInterruptible` 0x00718740 only reads the byte (0x00838210): asking twice answers the same and leaves the mode,
    /// the base slot and the stack as they were.
    #[test]
    fn gui_is_interruptible_0x00718740_read_changes_nothing() {
        let mut world = World::default();
        world.enter_gui_mode(false);
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        let base = world.interface.base_mode;
        let first = world.interface.takes_request_now();
        let second = world.interface.takes_request_now();
        assert!(first);
        assert_eq!(first, second);
        assert_eq!(world.interface.game_mode, GameMode::Gui);
        assert_eq!(world.interface.base_mode, base);
        assert_eq!(world.interface.mode_requests.len(), 1);
        assert_eq!(world.interface.mode_requests[0].mode, GameMode::PartyPicker);
    }

    /// Once the closing step has set +0x98 (`GameModePartyPicker::Update` 0x0076C720), `IsFinished` 0x0076AAB0 answers true and
    /// the controller's take (0x00640C60) leaves the picker: a waiting stack request is taken before the base slot, and with
    /// nothing on the stack the base slot's standing explore is taken back.
    #[test]
    fn party_picker_is_finished_0x0076aab0_set_byte_takes_the_stack_then_the_base() {
        let mut world = World::default();
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        world.interface.set_game_mode(GameMode::Gui, false);
        world.tick(2.0);
        assert_eq!(world.interface.game_mode, GameMode::PartyPicker);
        world.interface.finish_party_picker();
        assert!(world.interface.picker_finished);
        assert!(world.interface.takes_request_now(), "+0x98 set: IsFinished true");
        world.tick(3.0);
        assert_eq!(
            world.interface.game_mode,
            GameMode::Gui,
            "the stack's request is taken before the base slot's explore"
        );
        assert!(!world.mode_request_waits(GameMode::Gui));

        let mut world = World::default();
        world.interface.set_game_mode(GameMode::PartyPicker, false);
        world.tick(1.0);
        world.interface.finish_party_picker();
        world.tick(2.0);
        assert_eq!(
            world.interface.game_mode,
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
        world.interface.play_movie();
        world.tick(1.0);
        assert_eq!(world.interface.game_mode, GameMode::Movie);
        world.return_to_start_menu(false);
        world.tick(world.now);
        assert_eq!(
            world.interface.game_mode,
            GameMode::Movie,
            "+0x84 still set: IsFinished 0x006DC3A0 false"
        );
        // The start-up list's Finish: +0x84 cleared (0x006DC0F9), then `ReturnToStartMenu(0)` (0x006DC111).
        world.interface.movie.return_to_start_menu = true;
        world.finish_movie();
        world.tick(world.now);
        assert_eq!(world.interface.game_mode, GameMode::Pregame);
        let mut told = Vec::new();
        while let Some((_, q)) = world.next_due_to() {
            told.push(q.event.ints);
        }
        assert_eq!(
            told.last(),
            Some(&vec![GameMode::Pregame as i32, GameMode::Movie as i32])
        );
    }
}
