//! The game's pre-rendered movies (Bink, `.bik`; issue #94): drawn full-screen over everything, their sound through
//! Bevy's audio, Space or Escape to skip. FFmpeg's Bink decoders run in the shim (native/video.cpp, paragon-assets's
//! `Video`) on a thread of their own that hands the frames and the sound over; the frame is shown when the movie's own
//! clock reaches its time, and the sound is a stream the audio device pulls from what the thread has decoded.
//!
//! As the engine plays them (lib-agent-2's readings, DAOLib dev/ on the movie's path and player):
//! - the script command PlayMovie (173, ForScript_PlayMovie 0x006DC680) queues the name as given, extension and all, (a
//!   non-empty one) and asks for game mode 10 whatever the name (GameModeMovie: no world pass, slot 18 false, but no
//!   hold of the world clocks either: its Enter 0x006DBDA0 calls no `SetWorldClocksStopped`, so delayed events and
//!   effects' ends fall due through it; not interruptible); the queue is played one movie at a time while the mode is
//!   10 (its Update 0x006DC200), and when it is empty `Finish` (0x006DC040) ends the mode: the controller's take, the
//!   stack first, then the base slot (`MovieMode::finish` clears +0x84, the controller's update takes). A name that
//!   resolves to no file is skipped silently;
//! - a cut's APBM (type 42, field 5740) appends ".bik" to a name with no "." (0x007DCF20) and plays through the same
//!   player, the cut's clock and voices going on under it. It has no stop time (1e10 never ends it): the movie ends
//!   with itself or with the cut (0x007CE880);
//! - the interface's PlayMovie fscommand opens a Flash movie, not a Bink one: not here;
//! - the name is looked up as a bare file name among the folder sources by priority (ResolveFilePath 0x004C5950),
//!   which core's Install answers (`Index::file`): override and add-ins, then the module's, then the core package's,
//!   the current language's `locale` before `data\movies` in each (DAOLib dev/CUTSCENES.md, "A movie (.bik) as the
//!   engine plays it");
//! - the sound is Bink's own through DirectSound, at full volume and outside the music (OnMovie ducks nothing, mode 10
//!   leaves the music alone); no subtitles; each frame cleared to black with one aspect-fit, centred quad
//!   (`MoviePlayerInternal::OpenMovie` 0x00469120: the movie's aspect against the back buffer's, bars on the side that
//!   is longer, never covering: the cover flag (+0x44) is cleared by the constructor 0x00468D00 and set only by
//!   `SetCropToFill` 0x004682D0, which nothing in the exe is seen to call, so it is not kept). `Update` 0x004685A0's
//!   pacing (BinkWait, frames skipped while behind, the end clearing the playing flag) is the clock above; a cut's
//!   movie, its time the player's external clock, jumps to a key frame once a key interval behind it
//!   (`paragon_core::video::movie_player::update`), picture and sound. A looping movie (+0x46) is never opened: both
//!   `Play` callers (`GameModeMovie::StartMovie` 0x006DBEF0 at 0x006DBFB5, the cut's movie action at 0x007CE7C1)
//!   pass 0.
//!
//! The skip (SkipMovieMessage, which Paragon's input sends for Space or Escape) stops the current movie, and is refused
//! while the ini's [Movies] FirstRun is set (0x006DC130), which the start menu's mode clears (`GameModePregame::Enter`
//! 0x0064CB50 (at 0x0064CCE2)).

mod playback;
mod stream;
#[cfg(test)]
mod tests;

pub use stream::MovieSound;

use crate::audio::audio_device::AddDeviceAudio;
use bevy::prelude::*;
use paragon_core::game_modes::game_mode_controller::GameModeController;
use paragon_core::gui::{GameMode, Interface, sound::SoundRequest};
#[cfg(test)]
use paragon_core::world::World as RulesWorld;
use paragon_core::world::state::timer::WorldClock;
use playback::Active;
use std::collections::VecDeque;

pub struct VideoPlugin;

impl Plugin for VideoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Movies>()
            .add_device_audio::<MovieSound>()
            .add_systems(PreUpdate, playback::keys.after(crate::input::InputSet::Read))
            // The movie mode's update (`GameModeMovie::Update` 0x006DC200) plays what was queued.
            .add_systems(
                Update,
                (playback::take, playback::play, playback::present)
                    .chain()
                    .in_set(crate::frame::ModeUpdateSet),
            )
            .add_systems(OnEnter(GameMode::Pregame), playback::end_first_run);
    }
}

/// What asked for a movie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The script command PlayMovie: the game mode is 10 while the queue plays.
    Script,
    /// A cut's APBM: the cut goes on under it.
    Cutscene,
    /// The start-up list, before the start menu (the movie mode's own queue, mode 10 asked for at the start); its end
    /// goes to the start menu (`MovieMode::return_to_start_menu`).
    Startup,
}

/// A movie wanted.
#[derive(Clone, Debug)]
pub struct Request {
    pub name: String,
    pub origin: Origin,
}

/// Movies queued and the one playing.
#[derive(Resource, Default)]
pub struct Movies {
    queue: VecDeque<Request>,
    active: Option<Active>,
    /// A skip asked for from outside (the remote control).
    pub skip: bool,
    /// `[Movies] FirstRun` as the options have it, read once (`Options::first_run`).
    first_run: Option<bool>,
    /// What the engine was told of the last movie, for the log and the remote control.
    pub last: Option<String>,
}

impl Movies {
    pub fn push(&mut self, request: Request) {
        self.queue.push_back(request);
    }

    /// A cut's skip (`SkipCutsceneMessage`, 0x00691D60 -> 0x007CF2E0) resets its actions, which stops the movie of its
    /// APBM that plays (0x007CE880), and a movie whose start the skip passes over is never started (DAOLib
    /// dev/CUTSCENES.md, "A movie (.bik) as the engine plays it").
    pub fn skip_cut(&mut self) {
        if self
            .active
            .as_ref()
            .is_some_and(|a| a.request.origin == Origin::Cutscene)
        {
            self.skip = true;
        }
        self.queue.retain(|r| r.origin != Origin::Cutscene);
    }

    /// A movie plays (the movie player's `IsPlaying`, 0x00468480): the one on the screen, not those queued.
    pub fn playing(&self) -> bool {
        self.active.is_some()
    }

    /// A movie plays or waits to.
    #[cfg(any(feature = "gui", test))]
    pub fn busy(&self) -> bool {
        self.active.is_some() || !self.queue.is_empty()
    }

    /// The name playing, its time and its length.
    #[cfg(any(feature = "remote", test))]
    pub fn status(&self) -> Option<(String, f32, f32, usize)> {
        self.active.as_ref().map(|a| {
            (
                a.request.name.clone(),
                a.clock,
                a.info.duration as f32,
                self.queue.len(),
            )
        })
    }
}

/// The game's start (`PlayStartupMoviesOrReturnToStartMenu` 0x005DD5A0, from `EclipseGame::InitializeGame`): the
/// start-up list ([`paragon_core::gui::panels::options::Options::startup_movies`], each name queued by `QueueMovie`) is
/// played in the movie mode, which `PlayStartupMovies` 0x006DC730 asks for with `ForScript_PlayMovie("")`, and its end
/// (`GameModeMovie::Finish` 0x006DC040, once) is `ReturnToStartMenu(0)` (0x005DD310: unpaused first, then GM_PREGAME,
/// `playback::play`); with no list the game goes straight there. The menu's movie waits on the list (gui.rs
/// `front_end`'s `movie_playing`).
///
/// Left: the three states in which the exe goes to the start menu without asking for the list, none of which Paragon
/// has. The byte at `EngineServices`+0xE4 being 1 (0x005DD5BC) is the run with no interface:
/// `EclipseGame::IsInputSuspended` 0x004028A0 reads the same byte, and with it set `CreateGUISystem` 0x004063B0 makes
/// no GUI system and `Update` 0x00412EB0 dispatches no input; its constructor clears it (0x004C0080) and Paragon always
/// has its interface. A length above 0 at `EclipseGame`+0x158 (0x005DD5C9) is the name the `runcutscene` launch option
/// stored in the string at +0x144 (`ProcessCommandLineOption` 0x00404B10, at 0x00404EC8). `CClientExoApp`+0x204 being 0
/// (0x005DD5D2) is the `autoload` or `prcreboot` launch option (0x00404C79, 0x00404CA7; the constructor sets 1 at
/// 0x005DC732). Paragon reads none of those options, and its own shortcuts past the menu (main.rs) do not come here at
/// all.
pub fn start_up(world: &mut World) {
    let names = crate::ui::options::load_from(crate::settings::Settings::in_world(world).options_file.as_deref())
        .startup_movies();
    start_with(world, names);
}

fn start_with(world: &mut World, names: Vec<String>) {
    world
        .run_system_cached_with(queue_startup, names)
        .expect("startup movie resources");
}

fn queue_startup(
    In(names): In<Vec<String>>,
    mut movies: ResMut<Movies>,
    mut interface: ResMut<Interface>,
    mut modes: ResMut<GameModeController>,
    clock: Res<WorldClock>,
    mut sounds: MessageWriter<SoundRequest>,
    mut commands: Commands,
) {
    if names.is_empty() || interface.movie.disabled {
        info!("start-up movies: none");
        if clock.paused() {
            // Core owns the pause flag and its tutorial and clock side effects.
            commands.queue(|world: &mut World| {
                paragon_core::world::World::from_ecs_mut(world).return_to_start_menu(false);
            });
            return;
        }
        modes.set_game_mode(
            GameMode::Pregame,
            false,
            Some(paragon_core::gui::ModeData::Pregame(paragon_core::gui::PregameData {
                scene: -1,
                popup: None,
                credits_module: None,
            })),
        );
        return;
    }
    interface.movie.return_to_start_menu = true;
    if modes.set_game_mode(GameMode::Movie, false, None) {
        interface.saving_flag = false;
    }
    sounds.write(SoundRequest::Engine(paragon_core::audio::ducking::ON_MOVIE));
    interface.movie.active = true;
    for name in names {
        movies.push(Request {
            name,
            origin: Origin::Startup,
        });
    }
}

/// How a movie's sound plays (`ApplyVolume` 0x00468270, on each movie as it opens): with the sound on (+0x54, which the
/// constructor `MoviePlayerInternal::MoviePlayerInternal` 0x00468D00 sets at 0x00468D87 and the audio options keep,
/// [`paragon_core::video::movie_player::sound_enabled`]) at Bink's full volume (+0x50 = 0x8000 at 0x00468D7D), with it
/// off at volume 0; let go with the movie.
pub fn movie_playback(sound: bool) -> PlaybackSettings {
    PlaybackSettings {
        muted: !sound,
        ..PlaybackSettings::DESPAWN
    }
}

/// The picture's size in a window, centred (`OpenMovie` 0x00469120): the window's aspect against the movie's. A window
/// wider than the movie gives bars at the sides and a narrower one gives bars above and below; the cover flag +0x44
/// that would swap the branches (0x0046925D, 0x00469270) is never set. With the aspects equal neither holds (the else
/// branch: full width).
pub fn quad(window: (f32, f32), movie: (u32, u32)) -> (f32, f32) {
    let (w, h) = window;
    let aspect = movie.0 as f32 / movie.1.max(1) as f32;
    let ratio = (w / h.max(1.0)) / aspect;
    if ratio > 1.0 { (h * aspect, h) } else { (w, w / aspect) }
}

#[cfg(test)]
impl VideoPlugin {
    pub(crate) fn keys_system() -> std::any::TypeId {
        IntoSystem::into_system(playback::keys).system_type()
    }
}
