//! The game's pre-rendered movies (Bink, `.bik`; issue #94): drawn full-screen over everything, their sound through
//! Bevy's audio, Space or Escape to skip. FFmpeg's Bink decoders run in the shim (native/video.cpp, daolib-sys's
//! `Video`) on a thread of their own that hands the frames and the sound over; the frame is shown when the movie's own
//! clock reaches its time, and the sound is a stream the audio device pulls from what the thread has decoded.
//!
//! As the engine plays them (lib-agent-2's readings, DAOLib dev/ on the movie's path and player):
//! - the script command PlayMovie (173, ForScript_PlayMovie 0x006DC680) queues the name as given, extension and all,
//!   and asks for game mode 10 (GameModeMovie: the world frozen, not interruptible); the queue is played one movie at a
//!   time and the mode before comes back when it is empty. A name that resolves to no file is skipped silently;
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
//!   from the constructor, 0x00468D00) asks to cover; Paragon's player never covers). `Update` 0x004685A0's pacing (BinkWait, frames
//!   skipped while behind, a looping movie back to its first key frame, the end clearing the playing flag) is the clock above.
//!
//! Not read: the skip key (SkipMovieMessage stops the current movie, refused while the ini's [Movies] FirstRun is 1;
//! Space and Escape are taken here).

use crate::audio::audio_device::AddDeviceAudio;
use crate::scripting::ScriptWorld;
use crate::world::level::Install;
use bevy::audio::{ChannelCount, Decodable, SampleRate, Source};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use daolib_sys::{Decoded, Video, VideoInfo};
use paragon_core::GameMode;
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
            .add_systems(Update, (take, play, present).chain());
    }
}

/// What asked for a movie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The script command PlayMovie: the game mode is 10 while the queue plays.
    Script,
    /// A cut's APBM: the cut goes on under it.
    Cutscene,
    /// The start-up list, before the start menu: no mode is asked for, and the world is not frozen.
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
    /// The game mode before a script's movie, to be put back.
    return_mode: Option<GameMode>,
    /// The world's clock was stopped for a script's movie (mode 10 freezes the world).
    froze: bool,
    /// What the engine was told of the last movie, for the log and the remote control.
    pub last: Option<String>,
}

impl Movies {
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
    /// A cut's movie: the cut's time when it began. Its clock is then the cut's (the player's external clock, +0x48),
    /// so it keeps with the cut's voices through slow frames and pauses; any other runs on its own (BinkWait).
    cut_began: Option<f32>,
    started: bool,
    last_time: f64,
    ended: bool,
}

/// The decoder thread: frames and sound until the movie ends or is let go.
fn decode(mut video: Video, frames: SyncSender<Frame>, stream: Arc<Stream>, failed: Arc<Mutex<Option<String>>>) {
    let info = video.info();
    let ahead = (SOUND_AHEAD * info.audio_rate as f32 * info.audio_channels.max(1) as f32) as usize;
    loop {
        if stream.cancelled.load(Ordering::Relaxed) {
            return;
        }
        match video.step() {
            Ok(Decoded::Frame { time, rgba }) => {
                let mut frame = Frame { time, rgba };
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
            Ok(Decoded::Audio { samples, .. }) => {
                while stream.samples.lock().unwrap().len() > ahead {
                    if stream.cancelled.load(Ordering::Relaxed) {
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(4));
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

/// `SkipMovieMessage` (Escape or Space) while a movie plays skips it. Not a cut's movie: the message is let through by
/// the movie mode's group alone (0x006DC130), and a cut plays its movie in cutscene mode, whose skip is the cut's
/// (cutscene.rs), which stops the movie with it.
fn keys(mut keys: MessageReader<crate::input::KeyMessage>, mut movies: ResMut<Movies>) {
    let asked = keys.read().any(|m| *m == crate::input::KeyMessage::SkipMovie);
    if movies
        .active
        .as_ref()
        .is_none_or(|a| a.request.origin == Origin::Cutscene)
    {
        return;
    }
    if asked {
        movies.skip = true;
    }
}

/// The start-up list (0x005DD5A0, 0x006DC730, each by `GetStartupMovie` 0x006DBFE0; DAOLib dev/CUTSCENES.md): `[Movies] 0` to `9` of DragonAge.ini queued, names
/// as given and `(UNASSIGNED)` left out, unless `DisableIntroMovies` is set. Played before the start menu (the menu's movie
/// waits on them, gui.rs). Not modelled: the skip refused while `FirstRun` is 1, and FirstRun's clearing (the ini is not
/// written).
pub fn startup_movies(world: &mut World) {
    let options = crate::ui::options::load();
    let value = |key: &str| options.get(&["Movies", key]);
    if value("DisableIntroMovies").is_some_and(|v| v.trim() != "0") {
        info!("start-up movies: DisableIntroMovies is set");
        return;
    }
    let mut movies = world.resource_mut::<Movies>();
    for n in 0..10 {
        let Some(name) = value(&n.to_string()).filter(|v| !v.trim().is_empty() && v.trim() != "(UNASSIGNED)") else {
            continue;
        };
        movies.push(Request {
            name: name.trim().to_owned(),
            origin: Origin::Startup,
        });
    }
}

/// The requests of the script's queue and the interface.
fn take(mut movies: ResMut<Movies>, mut world: ResMut<ScriptWorld>) {
    // A script's cutscene takes no request until it ends, a conversation none until it is over: the movie mode's request
    // waits on the controller's stack and is taken as the cut or the conversation is left (World::set_game_mode; DAOLib
    // dev/CUTSCENES.md "Who takes it"; GameModeDialog's slots 10 to 12, #251), and the movies with it.
    if world.0.mode_request_waits(GameMode::Movie) {
        return;
    }
    let queued = std::mem::take(&mut world.0.interface.movies);
    if !queued.is_empty() && movies.return_mode.is_none() {
        // The movie mode was asked: the mode left is the one to go back to (not the movie mode itself, nor a cut or a
        // conversation that has ended into it: the controller's base slot then).
        let left = world.0.interface.previous_game_mode;
        movies.return_mode = Some(
            if matches!(left, GameMode::Movie | GameMode::Cutscene | GameMode::Dialog) {
                world.0.interface.base_mode
            } else {
                left
            },
        );
    }
    for name in queued {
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

#[allow(clippy::too_many_arguments)]
fn play(
    mut commands: Commands,
    install: Res<Install>,
    mut movies: ResMut<Movies>,
    mut images: ResMut<Assets<Image>>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    mut world: ResMut<ScriptWorld>,
    mut clock: ResMut<Time<Virtual>>,
) {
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
            started: false,
            last_time: -1.0,
            ended: false,
        });
    }
    // The world is frozen while a script's movie plays (mode 10's slots 18 and 19).
    let script_movie = movies
        .active
        .as_ref()
        .is_some_and(|a| a.request.origin == Origin::Script);
    if script_movie && !clock.is_paused() {
        clock.pause();
        movies.froze = true;
    } else if !script_movie && std::mem::take(&mut movies.froze) {
        clock.unpause();
    }
    // The mode back once a script's queue is played out.
    if movies.active.is_none()
        && movies.queue.is_empty()
        && let Some(mode) = movies.return_mode.take()
        && world.0.interface.game_mode == GameMode::Movie
    {
        world.0.set_game_mode(mode, false);
    }
}

/// The picture of the movie's clock, and the sound started with it; the picture fitted to the window.
#[allow(clippy::too_many_arguments)]
fn present(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut movies: ResMut<Movies>,
    mut images: ResMut<Assets<Image>>,
    mut sounds: ResMut<Assets<MovieSound>>,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut nodes: Query<&mut Node>,
) {
    let Some(active) = movies.active.as_mut() else { return };
    let cut_t = cutscenes
        .playing
        .as_ref()
        .filter(|_| active.request.origin == Origin::Cutscene)
        .map(|p| p.t);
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
            active.sound = Some(commands.spawn((AudioPlayer(handle), PlaybackSettings::DESPAWN)).id());
        }
    } else if let Some((t, began)) = cut_t.zip(active.cut_began) {
        active.clock = (t - began).max(active.clock);
    } else {
        active.clock += time.delta_secs();
    }
    // The latest frame whose time has come is the one shown.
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
        if at > f64::from(active.clock) {
            active.ahead = Some(Frame { time: at, ..frame });
            break;
        }
        active.last_time = at;
        show = Some(frame);
        if let Ok(f) = active.frames.lock().unwrap().try_recv() {
            active.ahead = Some(f);
        }
    }
    if let Some(frame) = show
        && let Some(mut image) = images.get_mut(&active.image)
    {
        image.data = Some(frame.rgba);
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
    // Fitted to the window.
    if let Ok(window) = windows.single()
        && let Ok(mut node) = nodes.get_mut(active.picture)
    {
        let (w, h) = (window.width(), window.height());
        let aspect = active.info.width as f32 / active.info.height.max(1) as f32;
        let (fw, fh) = if w / h.max(1.0) > aspect {
            (h * aspect, h)
        } else {
            (w, w / aspect)
        };
        node.width = Val::Px(fw);
        node.height = Val::Px(fh);
    }
}
