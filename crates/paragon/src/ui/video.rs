//! The game's pre-rendered movies (Bink, `.bik`; issue #94): drawn full-screen over everything, their sound through
//! Bevy's audio, Space or Escape to skip. FFmpeg's Bink decoders run in the shim (native/video.cpp, daolib-sys's
//! `Video`) on a thread of their own that hands the frames and the sound over; the frame is shown when the movie's own
//! clock reaches its time, and the sound is a stream the audio device pulls from what the thread has decoded.
//!
//! As the engine plays them (lib-agent-2's readings, DAOLib dev/ on the movie's path and player):
//! - the script command PlayMovie (173, ForScript_PlayMovie 0x006DC680) queues the name as given, extension and all,
//!   (a non-empty one) and asks for game mode 10 whatever the name (GameModeMovie: no world pass, slot 18 false, but no
//!   hold of the world clocks either: its Enter 0x006DBDA0 calls no `SetWorldClocksStopped`, so delayed events and effects'
//!   ends fall due through it; not interruptible); the queue is played one movie at a time while the mode is 10 (its Update
//!   0x006DC200), and when it is empty `Finish` (0x006DC040) ends the mode: the controller's take, the stack first, then the
//!   base slot (`MovieMode::finish` clears +0x84, the controller's update takes). A name that resolves to no file is skipped silently;
//! - a cut's APBM (type 42, field 5740) appends ".bik" to a name with no "." (0x007DCF20) and plays through the same
//!   player, the cut's clock and voices going on under it. It has no stop time (1e10 never ends it): the movie ends with
//!   itself or with the cut (0x007CE880);
//! - the interface's PlayMovie fscommand opens a Flash movie, not a Bink one: not here;
//! - the name is looked up as a bare file name among the folder sources by priority (ResolveFilePath 0x004C5950),
//!   which core's Install answers (`Index::file`): override and add-ins, then the module's, then the core package's,
//!   the current language's `locale` before `data\movies` in each (DAOLib dev/CUTSCENES.md, "A movie (.bik) as the
//!   engine plays it");
//! - the sound is Bink's own through DirectSound, at full volume and outside the music (OnMovie ducks nothing, mode 10
//!   leaves the music alone); no subtitles; each frame cleared to black with one aspect-fit, centred quad (`MoviePlayerInternal::OpenMovie`
//!   0x00469120: the movie's aspect against the back buffer's, bars on the side that is longer, unless `SetCropToFill` 0x004682D0 (off
//!   from the constructor, 0x00468D00) asks to cover: `Movies::set_crop_to_fill`, which nothing in the exe is seen to call). `Update` 0x004685A0's pacing (BinkWait, frames
//!   skipped while behind, the end clearing the playing flag) is the clock above; a cut's movie, its time the player's external
//!   clock, jumps to a key frame once a key interval behind it (`paragon_core::video::movie_player::update`), picture and sound. A looping movie (+0x46)
//!   is never opened: both `Play` callers (`GameModeMovie::StartMovie` 0x006DBEF0 at 0x006DBFB5, the cut's movie action at
//!   0x007CE7C1) pass 0.
//!
//! The skip (SkipMovieMessage, which Paragon's input sends for Space or Escape) stops the current movie, and is refused while
//! the ini's [Movies] FirstRun is set (0x006DC130), which the start menu's mode clears (`GameModePregame::Enter` 0x0064CB50 (at 0x0064CCE2)).

use crate::audio::audio_device::AddDeviceAudio;
use crate::scripting::rules;
use crate::world::level::Install;
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use daolib_sys::{Decoded, Video, VideoInfo};
use paragon_core::gui::GameMode;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// The sound decoded ahead, in seconds; the decoder waits when it is further on.
const SOUND_AHEAD: f32 = 1.5;

pub struct VideoPlugin;

impl Plugin for VideoPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Movies>()
            .add_device_audio::<MovieSound>()
            .add_systems(PreUpdate, keys.after(bevy::input::InputSystems))
            // The movie mode's update (`GameModeMovie::Update` 0x006DC200) plays what was queued.
            .add_systems(
                Update,
                (take, play, present).chain().in_set(crate::frame::ModeUpdateSet),
            )
            .add_systems(OnEnter(GameMode::Pregame), end_first_run);
    }
}

/// What asked for a movie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The script command PlayMovie: the game mode is 10 while the queue plays.
    Script,
    /// A cut's APBM: the cut goes on under it.
    Cutscene,
    /// The start-up list, before the start menu (the movie mode's own queue, mode 10 asked for at the start); its end goes to the start menu (`MovieMode::return_to_start_menu`).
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
    /// The picture covers the window, cropped, instead of fitting inside it with bars (`MoviePlayerInternal`+0x44, cleared by
    /// the constructor 0x00468D00, set by [`Movies::set_crop_to_fill`]); read as a movie opens (`OpenMovie` 0x00469120).
    crop_to_fill: bool,
}

impl Movies {
    /// `MoviePlayerInternal::SetCropToFill` 0x004682D0: under the player's lock (+0x8, here the resource's exclusive borrow),
    /// the flag the next `OpenMovie` lays the picture by: cover the window rather than fit inside it. The movie already
    /// open keeps its layout.
    #[allow(dead_code)]
    pub fn set_crop_to_fill(&mut self, cover: bool) {
        self.crop_to_fill = cover; // MOV byte ptr [ESI + 0x44], CL (0x004682E9)
    }

    /// The flag [`Movies::set_crop_to_fill`] stored, which the next movie opened is laid out by.
    #[allow(dead_code)]
    pub fn crop_to_fill(&self) -> bool {
        self.crop_to_fill
    }

    pub fn push(&mut self, request: Request) {
        self.queue.push_back(request);
    }

    /// A cut's skip (`SkipCutsceneMessage`, 0x00691D60 -> 0x007CF2E0) resets its actions, which stops the movie of its APBM
    /// that plays (0x007CE880), and a movie whose start the skip passes over is never started (DAOLib dev/CUTSCENES.md, "A
    /// movie (.bik) as the engine plays it").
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
    #[cfg_attr(not(feature = "gui"), allow(dead_code))]
    pub fn busy(&self) -> bool {
        self.active.is_some() || !self.queue.is_empty()
    }

    /// The name playing, its time and its length.
    #[cfg_attr(not(feature = "remote"), allow(dead_code))]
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

/// The streamed sound of the movie playing: the decoder thread fills it, the device drains it.
struct Stream {
    samples: Mutex<VecDeque<f32>>,
    /// The movie's time, in seconds, that a jump to a key frame went to (`MoviePlayerInternal::Update` 0x004685A0, its
    /// `BinkGoto` at 0x0046874A): sound from before it is not queued. 0 with no jump made.
    skip_to: Mutex<f64>,
    done: AtomicBool,
    cancelled: AtomicBool,
    rate: u32,
    channels: u16,
}

/// The sound as an asset, for the audio player.
#[derive(Asset, TypePath, Clone)]
pub struct MovieSound(Arc<Stream>);

/// [`MovieSound`] played: what is decoded, silence where the decoder is behind, the end once it is done and drained.
pub struct MovieDecoder {
    stream: Arc<Stream>,
    chunk: Vec<f32>,
    at: usize,
    /// Samples given since the last whole frame, so silence never splits a frame.
    phase: u16,
}

impl Iterator for MovieDecoder {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        if self.at >= self.chunk.len() {
            self.chunk.clear();
            self.at = 0;
            let channels = usize::from(self.stream.channels);
            {
                let mut samples = self.stream.samples.lock().unwrap();
                let n = samples.len().min(2048 * channels) / channels * channels;
                self.chunk.extend(samples.drain(..n));
            }
            if self.chunk.is_empty() {
                if self.stream.cancelled.load(Ordering::Relaxed)
                    || (self.stream.done.load(Ordering::Relaxed) && self.stream.samples.lock().unwrap().is_empty())
                {
                    return None;
                }
                self.phase = (self.phase + 1) % self.stream.channels;
                return Some(0.0);
            }
        }
        // Silence finishes the frame it split before the sound goes on.
        if self.phase != 0 {
            self.phase = (self.phase + 1) % self.stream.channels;
            return Some(0.0);
        }
        let s = self.chunk[self.at];
        self.at += 1;
        Some(s)
    }
}

impl Source for MovieDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }

    fn channels(&self) -> ChannelCount {
        ChannelCount::new(self.stream.channels).unwrap_or(ChannelCount::MIN)
    }

    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(self.stream.rate.max(1)).unwrap_or(SampleRate::MIN)
    }

    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for MovieSound {
    type Decoder = MovieDecoder;

    fn decoder(&self) -> MovieDecoder {
        MovieDecoder {
            stream: self.0.clone(),
            chunk: Vec::new(),
            at: 0,
            phase: 0,
        }
    }
}

struct Frame {
    time: f64,
    /// Its number in the movie, 1-based as Bink counts them.
    number: u32,
    rgba: Vec<u8>,
}

/// The movie playing.
struct Active {
    request: Request,
    info: VideoInfo,
    frames: Mutex<Receiver<Frame>>,
    /// The next frame, taken ahead.
    ahead: Option<Frame>,
    stream: Option<Arc<Stream>>,
    /// Set by the thread when the movie could not be read on.
    failed: Arc<Mutex<Option<String>>>,
    image: Handle<Image>,
    node: Entity,
    picture: Entity,
    sound: Option<Entity>,
    /// Seconds into the movie; it starts at the first frame.
    clock: f32,
    /// A cut's movie: the cut it plays for, closed when that cut is gone or replaced.
    cut: Option<String>,
    /// A cut's movie: the cut's time when it began. The cut's time since is the player's external clock (+0x48, which the
    /// cut's movie action sets each step): the movie runs on its own clock (BinkWait) and jumps ahead to a key frame when
    /// it falls a key interval behind that one (`paragon_core::video::movie_player::update`).
    cut_began: Option<f32>,
    /// The file's Bink header, which the key frames come from; none where it could not be read (no jump is made).
    header: Option<paragon_core::video::movie_player::BinkHeader>,
    /// The number of the frame due next (Bink's +0xC): 1 as the movie opens, one past the frame shown (`BinkNextFrame`
    /// 0x00468759) or the key frame a jump went to (`BinkGoto` 0x0046874A), the frames before which are not shown.
    next: u32,
    started: bool,
    last_time: f64,
    ended: bool,
    /// The layout `OpenMovie` 0x00469120 chose from [`Movies::crop_to_fill`] as it opened: cover, not fit.
    cover: bool,
}

/// The decoder thread: frames and sound until the movie ends or is let go.
fn decode(mut video: Video, frames: SyncSender<Frame>, stream: Arc<Stream>, failed: Arc<Mutex<Option<String>>>) {
    let info = video.info();
    let ahead = (SOUND_AHEAD * info.audio_rate as f32 * info.audio_channels.max(1) as f32) as usize;
    let mut number = 0;
    loop {
        if stream.cancelled.load(Ordering::Relaxed) {
            return;
        }
        match video.step() {
            Ok(Decoded::Frame { time, rgba }) => {
                number += 1;
                let mut frame = Frame { time, number, rgba };
                loop {
                    match frames.try_send(frame) {
                        Ok(()) => break,
                        Err(std::sync::mpsc::TrySendError::Full(f)) => {
                            if stream.cancelled.load(Ordering::Relaxed) {
                                return;
                            }
                            frame = f;
                            std::thread::sleep(Duration::from_millis(4));
                        }
                        Err(_) => return,
                    }
                }
            }
            Ok(Decoded::Audio { time, samples }) => {
                while stream.samples.lock().unwrap().len() > ahead {
                    if stream.cancelled.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(4));
                }
                // Sound a jump to a key frame went past is gone with its frames.
                if time >= 0.0 && time < *stream.skip_to.lock().unwrap() {
                    continue;
                }
                stream.samples.lock().unwrap().extend(samples);
            }
            Ok(Decoded::End) => break,
            Err(e) => {
                *failed.lock().unwrap() = Some(e);
                break;
            }
        }
    }
    stream.done.store(true, Ordering::Relaxed);
}

/// `SkipMovieMessage` (Escape or Space) while a movie plays skips it, unless `[Movies] FirstRun` is set
/// (`GameModeMovie::HandleMessage_SkipMovieMessage` 0x006DC130: `Finish` only with `ClientOptions`+0x540 clear). Not a cut's
/// movie: the message is let through by the movie mode's group alone, and a cut plays its movie in cutscene mode, whose skip
/// is the cut's (cutscene.rs), which stops the movie with it.
fn keys(mut keys: MessageReader<crate::input::KeyMessage>, mut movies: ResMut<Movies>) {
    let asked = keys.read().any(|m| *m == crate::input::KeyMessage::SkipMovie);
    if movies
        .active
        .as_ref()
        .is_none_or(|a| a.request.origin == Origin::Cutscene)
    {
        return;
    }
    let first_run = *movies
        .first_run
        .get_or_insert_with(|| crate::ui::options::load().first_run());
    if asked && paragon_core::gui::MovieMode::handle_message_skip_movie_message(first_run) {
        movies.skip = true;
    }
}

/// `GameModePregame::Enter` (0x0064CB50, at 0x0064CCE2): a FirstRun still set is cleared and the options saved (Paragon's own file:
/// `ui::options::commit`), so the next run's movies can be skipped. Run at the start menu's enter (`OnEnter`, the switch's
/// own point: crate::modes).
fn end_first_run(mut movies: ResMut<Movies>) {
    let mut options = crate::ui::options::load();
    if options.end_first_run() {
        crate::ui::options::commit(&mut options);
        info!("movies: FirstRun cleared by the start menu's mode");
    }
    movies.first_run = Some(false);
}

/// The game's start (`PlayStartupMoviesOrReturnToStartMenu` 0x005DD5A0, from `EclipseGame::InitializeGame`): the start-up list
/// ([`paragon_core::gui::panels::options::Options::startup_movies`], each name queued by `QueueMovie`) is played in the movie mode,
/// which `PlayStartupMovies` 0x006DC730 asks for with `ForScript_PlayMovie("")`, and its end (`GameModeMovie::Finish` 0x006DC040,
/// once) is `ReturnToStartMenu(0)` (0x005DD310: unpaused first, then GM_PREGAME, [`play`]); with no list the game goes straight
/// there. The menu's movie waits on the list (gui.rs `front_end`'s `movie_playing`).
///
/// Left: the three states in which the exe goes to the start menu without asking for the list, none of which Paragon has.
/// The byte at `EngineServices`+0xE4 being 1 (0x005DD5BC) is the run with no interface: `EclipseGame::IsInputSuspended`
/// 0x004028A0 reads the same byte, and with it set `CreateGUISystem` 0x004063B0 makes no GUI system and `Update` 0x00412EB0
/// dispatches no input; its constructor clears it (0x004C0080) and Paragon always has its interface. A length above 0 at
/// `EclipseGame`+0x158 (0x005DD5C9) is the name the `runcutscene` launch option stored in the string at +0x144
/// (`ProcessCommandLineOption` 0x00404B10, at 0x00404EC8). `CClientExoApp`+0x204 being 0 (0x005DD5D2) is the `autoload` or
/// `prcreboot` launch option (0x00404C79, 0x00404CA7; the constructor sets 1 at 0x005DC732). Paragon reads none of those
/// options, and its own shortcuts past the menu (main.rs) do not come here at all.
pub fn start_up(world: &mut World) {
    let names = crate::ui::options::load().startup_movies();
    start_with(world, names);
}

fn start_with(world: &mut World, names: Vec<String>) {
    if names.is_empty() {
        info!("start-up movies: none");
        rules::rules_mut(world).return_to_start_menu(false);
        return;
    }
    let mut movies = world.resource_mut::<Movies>();
    for name in names {
        movies.push(Request {
            name,
            origin: Origin::Startup,
        });
    }
    let script = rules::rules_mut(world);
    // The list's end goes to the start menu, once (`GameModeMovie` +0x98, set by `PlayStartupMovies` 0x006DC730).
    script.interface.movie.return_to_start_menu = true;
    // Filed as ForScript_PlayMovie files it for PlayStartupMovies (the CALL at 0x006DC835 to 0x006DC680).
    script.play_movie(); // CALL 0x006DC6D0, then +0x84 set (0x006DC713)
}

/// The script's queue (`GameModeMovie::QueueMovie` 0x006DC660 queues at once, whatever the mode; the mode's Update plays it).
/// Drained every frame, nearly always empty: the take is the host's own bookkeeping, not a change of the world's
/// (`redraw_changed` and `redraw_worn` wait on one).
fn take(mut movies: ResMut<Movies>, mut state: rules::StateMut) {
    for name in std::mem::take(&mut state.bypass_change_detection().interface.movies) {
        movies.push(Request {
            name,
            origin: Origin::Script,
        });
    }
}

fn blank(info: &VideoInfo) -> Image {
    let mut image = Image::new_fill(
        Extent3d {
            width: info.width.max(1),
            height: info.height.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        &[0, 0, 0, 255],
        TextureFormat::Rgba8UnormSrgb,
        default(),
    );
    image.sampler = ImageSampler::linear();
    image
}

/// The movie file's Bink header (what `BinkOpen` reads for the player): its fixed part, then as much more as it says it holds.
fn read_header(path: &std::path::Path) -> Option<paragon_core::video::movie_player::BinkHeader> {
    use paragon_core::video::movie_player::{BINK_HEADER_LEN, BinkHeader};
    use std::io::Read;
    let mut file = std::fs::File::open(path).ok()?;
    let mut bytes = vec![0; BINK_HEADER_LEN];
    file.read_exact(&mut bytes).ok()?;
    let len = BinkHeader::len(&bytes)?;
    // A header longer than its file is not one.
    if len as u64 > file.metadata().ok()?.len() {
        return None;
    }
    bytes.resize(len, 0);
    file.read_exact(&mut bytes[BINK_HEADER_LEN..]).ok()?;
    BinkHeader::parse(&bytes)
}

/// Ends the movie playing: its thread told, its sound and picture gone.
fn stop(commands: &mut Commands, done: Active) -> String {
    if let Some(stream) = &done.stream {
        stream.cancelled.store(true, Ordering::Relaxed);
    }
    if let Some(sound) = done.sound {
        commands.entity(sound).despawn();
    }
    commands.entity(done.node).despawn();
    done.request.name
}

/// What [`play`] reads and changes of the app.
#[derive(bevy::ecs::system::SystemParam)]
struct PlayFrame<'w, 's> {
    commands: Commands<'w, 's>,
    install: Res<'w, Install>,
    movies: ResMut<'w, Movies>,
    images: ResMut<'w, Assets<Image>>,
    cutscenes: Res<'w, crate::conversation::cutscene::Cutscenes>,
}

/// The movie mode's update (`GameModeMovie::Update` 0x006DC200): the movie playing ended where it is over, the next one
/// begun, and the mode finished with the queue empty. Exclusive: the finish is the rules' world's (`Finish` 0x006DC040 asks
/// the start menu, which reads the module); the mode is read first, the movies played, then the finish made.
fn play(world: &mut World, frame: &mut bevy::ecs::system::SystemState<PlayFrame>) {
    if !rules::has_rules(world) {
        return;
    }
    // A script's movie plays only in its mode (`GameModeMovie::Update` 0x006DC200 pops the queue): one asked under a cut or a
    // conversation waits for the mode, which waits on the controller's stack.
    let movie_mode = rules::rules(world).game_mode_controller.mode() == GameMode::Movie;
    let Ok(params) = frame.get_mut(world) else {
        return;
    };
    let finished = play_movies(params, movie_mode);
    frame.apply(world);
    if finished {
        // The OnMovie ducking stopped, +0x84 cleared, and the start-up list's start menu asked for once; the request is taken
        // by the controller's update (CALL 0x00641F9A, `World::tick`).
        rules::rules_mut(world).finish_movie(); // CALL 0x006DC040 at 0x006DC2F0
    }
}

/// [`play`]'s movies: the one playing ended, the next begun; whether the mode is over (`Finish` 0x006DC040 asked).
fn play_movies(frame: PlayFrame, movie_mode: bool) -> bool {
    let PlayFrame {
        mut commands,
        install,
        mut movies,
        mut images,
        cutscenes,
    } = frame;
    // The one playing ends: asked, its movie over, or its cut gone past its stop.
    let skip = std::mem::take(&mut movies.skip);
    if let Some(active) = movies.active.as_mut() {
        let failed = active.failed.lock().unwrap().take();
        if let Some(e) = &failed {
            warn!("movie {}: {e}", active.request.name);
        }
        // A cut's movie is closed with its cut, or when another cut takes its place.
        let cut_over = active.request.origin == Origin::Cutscene
            && cutscenes.playing.as_ref().map(|p| &p.name) != active.cut.as_ref();
        if skip || cut_over || active.ended || failed.is_some() {
            let why = if skip {
                "skipped"
            } else if cut_over {
                "with its cut"
            } else {
                "ended"
            };
            info!("movie {} {why} at {:.2} s", active.request.name, active.clock);
            let done = movies.active.take().unwrap();
            movies.last = Some(stop(&mut commands, done));
        }
    }
    while movies.active.is_none() {
        if movies
            .queue
            .front()
            .is_some_and(|r| matches!(r.origin, Origin::Script | Origin::Startup) && !movie_mode)
        {
            break;
        }
        let Some(next) = movies.queue.pop_front() else { break };
        // A cut's movie whose cut is gone is not played.
        if next.origin == Origin::Cutscene && cutscenes.playing.is_none() {
            continue;
        }
        let Some(path) = install.0.file(&next.name.to_ascii_lowercase()) else {
            debug!("movie {}: no such file, skipped", next.name);
            continue;
        };
        let video = match Video::open(&path) {
            Ok(v) => v,
            Err(e) => {
                warn!("movie {} ({}): {e}", next.name, path.display());
                continue;
            }
        };
        let info = video.info();
        info!(
            "movie {} ({}): {}x{}, {:.1} s, {:.2} fps, sound {} Hz x {}",
            next.name,
            path.display(),
            info.width,
            info.height,
            info.duration,
            info.fps,
            info.audio_rate,
            info.audio_channels
        );
        let (frames_tx, frames) = sync_channel::<Frame>(6);
        let failed = Arc::new(Mutex::new(None));
        let stream = Arc::new(Stream {
            samples: Mutex::new(VecDeque::new()),
            skip_to: Mutex::new(0.0),
            done: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            rate: info.audio_rate.max(1),
            channels: info.audio_channels.max(1) as u16,
        });
        let (thread_stream, thread_failed) = (stream.clone(), failed.clone());
        if std::thread::Builder::new()
            .name("movie".into())
            .spawn(move || decode(video, frames_tx, thread_stream, thread_failed))
            .is_err()
        {
            warn!("movie {}: no thread", next.name);
            continue;
        }
        let image = images.add(blank(&info));
        // Over the world, under the interface's movies, as the game draws them (0x0052A600); black round the picture.
        let mut picture = Entity::PLACEHOLDER;
        let node = commands
            .spawn((
                Node {
                    position_type: PositionType::Absolute,
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    justify_content: JustifyContent::Center,
                    align_items: AlignItems::Center,
                    ..default()
                },
                BackgroundColor(Color::BLACK),
                GlobalZIndex(i32::MAX - 10),
            ))
            .with_children(|parent| {
                picture = parent
                    .spawn((
                        ImageNode::new(image.clone()),
                        Node {
                            width: Val::Px(1.0),
                            height: Val::Px(1.0),
                            ..default()
                        },
                    ))
                    .id();
            })
            .id();
        let cut = cutscenes
            .playing
            .as_ref()
            .filter(|_| next.origin == Origin::Cutscene)
            .map(|p| p.name.clone());
        movies.active = Some(Active {
            request: next,
            info,
            frames: Mutex::new(frames),
            ahead: None,
            stream: Some(stream),
            failed,
            image,
            node,
            picture,
            sound: None,
            clock: 0.0,
            cut,
            cut_began: None,
            header: read_header(&path),
            next: 1,
            started: false,
            last_time: -1.0,
            ended: false,
            cover: movies.crop_to_fill, // CMP byte ptr [ESI + 0x44], 0x0 (0x0046925D, 0x00469270)
        });
    }
    // `Finish` (0x006DC040) with the queue empty: the mode is over (+0x84 cleared, `IsFinished` 0x006DC3A0) and the controller
    // takes the next, the stack first, then the base slot. A PlayMovie with an empty name asks the mode with nothing queued,
    // which ends so at its first update. The world's clock runs on through the mode: only its pass is skipped
    // (`World::update_held`), so a delayed event or an effect's end due meanwhile comes at the first pass after.
    let script_left = movies
        .active
        .iter()
        .map(|a| &a.request)
        .chain(&movies.queue)
        .any(|r| matches!(r.origin, Origin::Script | Origin::Startup));
    movie_mode && !script_left
}

/// The picture of the movie's clock, and the sound started with it; the picture fitted to the window.
fn present(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut movies: ResMut<Movies>,
    mut images: ResMut<Assets<Image>>,
    mut sounds: ResMut<Assets<MovieSound>>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    volumes: Option<Res<crate::audio::mixer::Volumes>>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut nodes: Query<&mut Node>,
) {
    let Some(active) = movies.active.as_mut() else { return };
    let cut_t = cutscenes
        .playing
        .as_ref()
        .filter(|_| active.request.origin == Origin::Cutscene)
        .map(|p| p.player.time());
    if active.ahead.is_none()
        && let Ok(f) = active.frames.lock().unwrap().try_recv()
    {
        active.ahead = Some(f);
    }
    if !active.started {
        // Starts with the first frame decoded, the sound with it.
        if active.ahead.is_none() {
            return;
        }
        active.started = true;
        active.cut_began = cut_t;
        if let Some(stream) = active.stream.clone()
            && active.info.audio_rate > 0
        {
            let handle = sounds.add(MovieSound(stream));
            // The sound's switch as the options have it when the movie opens (`ApplyVolume` 0x00468270 in the open).
            let sound = volumes.as_ref().is_none_or(|v| v.movie_sound);
            active.sound = Some(commands.spawn((AudioPlayer(handle), movie_playback(sound))).id());
        }
    } else {
        // The movie's own pace (BinkWait 0x00468680), a cut's as any other.
        active.clock += time.delta_secs();
    }
    // The external clock (+0x48): a cut's time since its movie began, 0 for any other (`Play` 0x00469390 clears it).
    let external = cut_t.zip(active.cut_began).map_or(0.0, |(t, began)| t - began);
    // The frame due as the step begins (Bink's +0xC before `BinkDoFrame`).
    let next = active.next;
    // The latest frame whose time has come is the one shown; those a jump went past are not.
    let step = if active.info.fps > 0.0 {
        1.0 / active.info.fps
    } else {
        1.0 / 30.0
    };
    let mut show = None;
    while let Some(frame) = active.ahead.take() {
        let at = if frame.time >= 0.0 {
            frame.time
        } else {
            active.last_time + step
        };
        let passed = frame.number < next;
        if !passed && at > f64::from(active.clock) {
            active.ahead = Some(Frame { time: at, ..frame });
            break;
        }
        active.last_time = at;
        if !passed {
            show = Some(frame);
        }
        if let Ok(f) = active.frames.lock().unwrap().try_recv() {
            active.ahead = Some(f);
        }
    }
    if let Some(frame) = show {
        active.next = frame.number + 1; // BinkNextFrame (0x00468759)
        // Not the last frame (0x004686FC), a movie a key interval behind its external clock goes to the key frame past
        // where it should be (0x00468727..0x0046874A): that frame is the one due next, at its time, and the frames and the
        // sound before it are passed over (`BinkGoto` moves the whole movie, its sound with its picture).
        if let Some(header) = &active.header
            && let Some(key) = paragon_core::video::movie_player::update(header, external, next, frame.number)
        {
            let at = (key - 1) as f32 * header.frame_rate_div as f32 / header.frame_rate.max(1) as f32;
            if let Some(stream) = &active.stream {
                // What is queued begins at the movie's time; what the thread decodes after is dropped up to the key frame's.
                *stream.skip_to.lock().unwrap() = f64::from(at);
                let gone = ((at - active.clock).max(0.0) * stream.rate as f32) as usize * usize::from(stream.channels);
                let mut samples = stream.samples.lock().unwrap();
                let gone = gone.min(samples.len());
                samples.drain(..gone);
            }
            active.next = key; // BinkGoto (0x0046874A)
            active.clock = active.clock.max(at);
        }
        if let Some(mut image) = images.get_mut(&active.image) {
            image.data = Some(frame.rgba);
        }
    }
    // The movie is over when the frames are, and its sound.
    if active.ahead.is_none()
        && matches!(
            active.frames.lock().unwrap().try_recv(),
            Err(TryRecvError::Disconnected)
        )
        && f64::from(active.clock) >= active.last_time + step
        && active
            .stream
            .as_ref()
            .is_none_or(|s| s.done.load(Ordering::Relaxed) && s.samples.lock().unwrap().is_empty())
    {
        active.ended = true;
    }
    if let Ok(window) = windows.single()
        && let Ok(mut node) = nodes.get_mut(active.picture)
    {
        let (fw, fh) = quad(
            (window.width(), window.height()),
            (active.info.width, active.info.height),
            active.cover,
        );
        node.width = Val::Px(fw);
        node.height = Val::Px(fh);
    }
}

/// How a movie's sound plays (`ApplyVolume` 0x00468270, on each movie as it opens): with the sound on (+0x54, which the
/// constructor `MoviePlayerInternal::MoviePlayerInternal` 0x00468D00 sets at 0x00468D87 and the audio options keep,
/// [`paragon_core::video::movie_player::sound_enabled`]) at Bink's full volume (+0x50 = 0x8000 at 0x00468D7D), with it off
/// at volume 0; let go with the movie.
pub fn movie_playback(sound: bool) -> PlaybackSettings {
    PlaybackSettings {
        muted: !sound,
        ..PlaybackSettings::DESPAWN
    }
}

/// The picture's size in a window, centred (`OpenMovie` 0x00469120): the window's aspect against the movie's. A window
/// wider than the movie gives bars at the sides and a narrower one gives bars above and below, unless it covers
/// ([`Movies::crop_to_fill`]), when the branches swap and the picture overflows the window, cropped. With the aspects
/// equal neither holds (the else branch: full width).
pub fn quad(window: (f32, f32), movie: (u32, u32), cover: bool) -> (f32, f32) {
    let (w, h) = window;
    let aspect = movie.0 as f32 / movie.1.max(1) as f32;
    let ratio = (w / h.max(1.0)) / aspect;
    if (ratio > 1.0 && !cover) || (ratio < 1.0 && cover) {
        (h * aspect, h)
    } else {
        (w, w / aspect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The constructor 0x00468D00 clears +0x44: a new player fits, bars at the sides of a wider window and above and
    /// below in a narrower one.
    #[test]
    fn a_new_player_fits_with_bars() {
        let movies = Movies::default();
        assert!(!movies.crop_to_fill());
        let cover = movies.crop_to_fill();
        assert_eq!(quad((200.0, 100.0), (100, 100), cover), (100.0, 100.0));
        assert_eq!(quad((100.0, 200.0), (100, 100), cover), (100.0, 100.0));
    }

    /// The constructor 0x00468D00 clears the playing byte +0x45 (0x00468D74): a new player plays nothing (IsPlaying
    /// 0x00468480 false) and has nothing waiting.
    #[test]
    fn a_new_player_plays_nothing() {
        let movies = Movies::default();
        assert!(!movies.playing());
        assert!(!movies.busy());
        assert!(movies.status().is_none());
    }

    /// The constructor 0x00468D00 enables the sound (+0x54 = 1) at Bink's full volume (+0x50 = 0x8000), which
    /// ApplyVolume 0x00468270 sets: a movie's sound plays unmuted, unpaused, at volume 1.
    #[test]
    fn a_new_players_sound_is_on_at_full_volume() {
        let settings = movie_playback(true);
        assert!(!settings.muted);
        assert!(!settings.paused);
        assert_eq!(settings.volume, bevy::audio::Volume::Linear(1.0));
    }

    /// ApplyVolume 0x00468270 with the sound off (+0x54 clear, the sound effects disabled or at 0): the movie is silent.
    #[test]
    fn a_movie_opened_with_the_sound_off_is_silent() {
        assert!(movie_playback(false).muted);
    }

    /// SetCropToFill(true) stores +0x44 (0x004682E9): the next movie covers, full width in a wider window, full height in
    /// a narrower one, overflowing.
    #[test]
    fn crop_to_fill_covers_the_window() {
        let mut movies = Movies::default();
        movies.set_crop_to_fill(true);
        assert!(movies.crop_to_fill());
        let cover = movies.crop_to_fill();
        assert_eq!(quad((200.0, 100.0), (100, 100), cover), (200.0, 200.0));
        assert_eq!(quad((100.0, 200.0), (100, 100), cover), (200.0, 200.0));
    }

    /// SetCropToFill(false) after true stores false: the next movie fits again.
    #[test]
    fn crop_to_fill_off_again_fits() {
        let mut movies = Movies::default();
        movies.set_crop_to_fill(true);
        movies.set_crop_to_fill(false);
        assert!(!movies.crop_to_fill());
        assert_eq!(quad((200.0, 100.0), (100, 100), movies.crop_to_fill()), (100.0, 100.0));
        assert_eq!(quad((100.0, 200.0), (100, 100), movies.crop_to_fill()), (100.0, 100.0));
    }

    /// The store touches only the flag: no movie is opened, closed or skipped by it; `OpenMovie` 0x00469120 is the only
    /// reader of +0x44, so a movie already playing keeps the layout it opened with.
    #[test]
    fn crop_to_fill_only_stores_the_flag() {
        let mut movies = Movies::default();
        movies.push(Request {
            name: "a.bik".into(),
            origin: Origin::Script,
        });
        movies.set_crop_to_fill(true);
        assert!(!movies.playing());
        assert!(movies.busy(), "the queue is left as it was");
        assert!(!movies.skip);
        assert!(movies.crop_to_fill());
    }

    /// OpenMovie 0x00469120, the buffer wider than the movie (r = 1.5) and no crop: the buffer's height tall, the height
    /// times the movie's aspect wide (+0x30 = W/mw/r, +0x34 = H/mh), the bars at the sides each (W - W/r)/2 (+0x38).
    #[test]
    fn a_wider_window_gives_bars_at_the_sides() {
        let (w, h) = quad((300.0, 100.0), (200, 100), false);
        assert_eq!((w, h), (200.0, 100.0));
        assert_eq!((300.0 - w) / 2.0, 50.0, "each side's bar");
    }

    /// The buffer narrower than the movie (r = 0.5) and no crop: full width, the width over the movie's aspect tall
    /// (+0x30 = W/mw, +0x34 = H/mh*r), the bars above and below each (H - H*r)/2 (+0x3C).
    #[test]
    fn a_narrower_window_gives_bars_above_and_below() {
        let (w, h) = quad((100.0, 100.0), (200, 100), false);
        assert_eq!((w, h), (100.0, 50.0));
        assert_eq!((100.0 - h) / 2.0, 25.0, "each bar above and below");
    }

    /// Crop-to-fill swaps the branches (0x0046925D, 0x00469270): a narrower buffer gets the full-height picture overflowing
    /// at the sides, and a wider one the full-width picture overflowing above and below.
    #[test]
    fn crop_to_fill_swaps_the_branches() {
        assert_eq!(quad((100.0, 100.0), (200, 100), true), (200.0, 100.0));
        assert_eq!(quad((300.0, 100.0), (200, 100), true), (300.0, 150.0));
    }

    /// The aspects equal: neither branch's condition holds (0x0046925D, 0x00469270), the else branch's full window either way.
    #[test]
    fn equal_aspects_fill_the_window_either_way() {
        assert_eq!(quad((160.0, 90.0), (16, 9), false), (160.0, 90.0));
        assert_eq!(quad((160.0, 90.0), (16, 9), true), (160.0, 90.0));
    }
}

#[cfg(test)]
mod start_tests {
    use super::*;

    fn app() -> App {
        let mut app = App::new();
        app.init_resource::<Movies>();
        rules::rules_into(app.world_mut(), paragon_core::world::World::default());
        app
    }

    /// With no start-up list (`PlayStartupMovies` 0x006DC730 answers false: nothing queued) the game goes straight to the start
    /// menu (`PlayStartupMoviesOrReturnToStartMenu` 0x005DD5A0, the CALL at 0x005DD5EA): `ReturnToStartMenu(0)` 0x005DD310,
    /// unpaused first (`SetPaused(0, 0)` at 0x005DD34A), then GM_PREGAME filed unforced with the scene -1, no credits
    /// (0x005DD4F4), and no movie mode asked for.
    #[test]
    fn no_list_goes_to_the_start_menu_unpaused() {
        let mut app = app();
        rules::rules_mut(app.world_mut()).set_paused(true);
        let before = rules::rules(app.world()).game_mode_controller.mode();
        start_with(app.world_mut(), Vec::new());
        {
            let world = rules::rules(app.world());
            assert!(!world.paused(), "unpaused before the request");
            assert_eq!(world.interface.pregame_scene, -1);
            assert_eq!(
                world.game_mode_controller.mode(),
                before,
                "filed, not switched (0x005DD51F)"
            );
            assert_eq!(world.game_mode_controller.requests().len(), 1);
            assert_eq!(world.game_mode_controller.requests()[0].mode, GameMode::Pregame);
            assert!(!world.game_mode_controller.requests()[0].force);
            assert!(!world.interface.movie.active);
        }
        assert!(app.world().resource::<Movies>().queue.is_empty());
        assert!(!rules::rules(app.world()).interface.movie.return_to_start_menu);
        // The controller's update takes it (0x00641F9A).
        rules::rules_mut(app.world_mut()).tick(0.0);
        let world = rules::rules(app.world());
        assert_eq!(world.game_mode_controller.mode(), GameMode::Pregame);
        assert!(!world.paused());
    }

    /// The list is played in the movie mode (mode 10 asked for at the start) and ends at the start menu, once
    /// (`GameModeMovie::Finish` 0x006DC040 clears +0x14 as it calls `ReturnToStartMenu(0)`).
    /// `PlayStartupMoviesOrReturnToStartMenu` (0x005DD5A0) returns with no start menu asked for when `PlayStartupMovies` answers
    /// true (the JNZ at 0x005DD5E4): the names queued in their order (0x006DC7E7) and mode 10 filed (`ForScript_PlayMovie`,
    /// 0x006DC835), not GM_PREGAME.
    #[test]
    fn the_list_is_asked_in_mode_ten_and_marks_its_end_for_the_start_menu() {
        let mut app = app();
        start_with(app.world_mut(), vec!["a.bik".into(), "b.bik".into()]);
        {
            let world = rules::rules(app.world());
            assert!(
                world
                    .game_mode_controller
                    .requests()
                    .iter()
                    .all(|r| r.mode == GameMode::Movie),
                "PlayStartupMovies answering true skips ReturnToStartMenu (JNZ 0x005DD5E4)"
            );
            assert_eq!(world.game_mode_controller.requests().len(), 1);
            assert!(world.interface.movie.active, "+0x84 set (0x006DC713)");
        }
        // Filed (0x006DC6D0); the controller's update takes it (0x00641F9A).
        rules::rules_mut(app.world_mut()).tick(0.0);
        assert_eq!(rules::rules(app.world()).game_mode_controller.mode(), GameMode::Movie);
        let movies = app.world().resource::<Movies>();
        let names: Vec<&str> = movies.queue.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["a.bik", "b.bik"]);
        assert!(movies.queue.iter().all(|r| r.origin == Origin::Startup));
        assert!(rules::rules(app.world()).interface.movie.return_to_start_menu);
    }
}
