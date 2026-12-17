use super::stream::{Frame, MovieSound, Stream, decode, read_header};
use super::{Movies, Origin, Request, movie_playback, quad};
use crate::world::level::Install;
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::window::PrimaryWindow;
use paragon_assets::{Video, VideoInfo};
use paragon_core::gui::{GameMode, Interface};
use paragon_core::world::World as RulesWorld;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, sync_channel};
use std::sync::{Arc, Mutex};

/// The movie playing.
pub(super) struct Active {
    pub(super) request: Request,
    pub(super) info: VideoInfo,
    frames: Mutex<Receiver<Frame>>,
    /// Set once the decoder thread drops its frame sender.
    frames_disconnected: bool,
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
    pub(super) clock: f32,
    /// A cut's movie: the cut it plays for, closed when that cut is gone or replaced.
    cut: Option<String>,
    /// A cut's movie: the cut's time when it began. The cut's time since is the player's external clock (+0x48, which
    /// the cut's movie action sets each step): the movie runs on its own clock (BinkWait) and jumps ahead to a key
    /// frame when it falls a key interval behind that one (`paragon_core::video::movie_player::update`).
    cut_began: Option<f32>,
    /// The file's Bink header, which the key frames come from; none where it could not be read (no jump is made).
    header: Option<paragon_core::video::movie_player::BinkHeader>,
    /// The number of the frame due next (Bink's +0xC): 1 as the movie opens, one past the frame shown (`BinkNextFrame`
    /// 0x00468759) or the key frame a jump went to (`BinkGoto` 0x0046874A), the frames before which are not shown.
    next: u32,
    started: bool,
    last_time: f64,
    ended: bool,
}

impl Active {
    /// Pulls the next decoded frame into [`Self::ahead`] if empty, remembering disconnection
    /// without ever discarding a frame that arrived on the channel.
    pub(super) fn poll_frame(&mut self) {
        if self.ahead.is_some() || self.frames_disconnected {
            return;
        }
        match self.frames.lock().unwrap().try_recv() {
            Ok(frame) => self.ahead = Some(frame),
            Err(TryRecvError::Empty) => {}
            Err(TryRecvError::Disconnected) => self.frames_disconnected = true,
        }
    }

    #[cfg(test)]
    pub(super) fn for_test(
        info: VideoInfo,
        frames: Receiver<Frame>,
        stream: Option<Arc<Stream>>,
        image: Handle<Image>,
        node: Entity,
        picture: Entity,
    ) -> Self {
        Self {
            request: Request {
                name: "test.bik".into(),
                origin: Origin::Startup,
            },
            info,
            frames: Mutex::new(frames),
            frames_disconnected: false,
            ahead: None,
            stream,
            failed: Arc::new(Mutex::new(None)),
            image,
            node,
            picture,
            sound: None,
            clock: 0.0,
            cut: None,
            cut_began: None,
            header: None,
            next: 1,
            started: false,
            last_time: -1.0,
            ended: false,
        }
    }

    #[cfg(test)]
    pub(super) fn ended(&self) -> bool {
        self.ended
    }

    #[cfg(test)]
    pub(super) fn ahead_number(&self) -> Option<u32> {
        self.ahead.as_ref().map(|f| f.number)
    }

    #[cfg(test)]
    pub(super) fn is_disconnected(&self) -> bool {
        self.frames_disconnected
    }
}

/// `SkipMovieMessage` (Escape or Space) while a movie plays skips it, unless `[Movies] FirstRun` is set
/// (`GameModeMovie::HandleMessage_SkipMovieMessage` 0x006DC130: `Finish` only with `ClientOptions`+0x540 clear). Not a
/// cut's movie: the message is let through by the movie mode's group alone, and a cut plays its movie in cutscene mode,
/// whose skip is the cut's (cutscene.rs), which stops the movie with it.
pub(super) fn keys(
    mut keys: MessageReader<crate::input::KeyMessage>,
    mut movies: ResMut<Movies>,
    settings: Option<Res<crate::settings::Settings>>,
) {
    let asked = keys.read().any(|m| *m == crate::input::KeyMessage::SkipMovie);
    if !asked
        || movies
            .active
            .as_ref()
            .is_none_or(|a| a.request.origin == Origin::Cutscene)
    {
        return;
    }
    let first_run = *movies.first_run.get_or_insert_with(|| {
        crate::ui::options::load_from(settings.as_ref().and_then(|s| s.options_file.as_deref())).first_run()
    });
    if paragon_core::gui::MovieMode::handle_message_skip_movie_message(first_run) {
        movies.skip = true;
    }
}

/// Part of `GameModePregame::Enter` (0x0064CB50, at 0x0064CCE2): a FirstRun still set is cleared and the options saved
/// (Paragon's own file: `ui::options::commit`), so the next run's movies can be skipped. Run at the start menu's enter
/// (`OnEnter`, the switch's own point: crate::modes).
pub(super) fn save_first_run_cleared(mut movies: ResMut<Movies>, settings: Option<Res<crate::settings::Settings>>) {
    let path = settings.as_ref().and_then(|s| s.options_file.as_deref());
    let mut options = crate::ui::options::load_from(path);
    if options.end_first_run() {
        crate::ui::options::commit_to(&mut options, path);
        info!("movies: FirstRun cleared by the start menu's mode");
    }
    movies.first_run = Some(false);
}

/// The script's queue (`GameModeMovie::QueueMovie` 0x006DC660 queues at once, whatever the mode; the mode's Update
/// plays it). Drained every frame, nearly always empty.
pub(super) fn take(mut movies: ResMut<Movies>, mut interface: ResMut<Interface>) {
    if interface.movies.is_empty() {
        return;
    }
    for name in interface.movies.drain(..) {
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
        commands.entity(sound).try_despawn();
    }
    commands.entity(done.node).try_despawn();
    done.request.name
}

/// What [`play`] reads and changes of the app.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct PlayFrame<'w, 's> {
    commands: Commands<'w, 's>,
    install: Res<'w, Install>,
    movies: ResMut<'w, Movies>,
    images: ResMut<'w, Assets<Image>>,
    cutscenes: Res<'w, crate::conversation::cutscene::Cutscenes>,
    audio_output: Option<Res<'w, crate::audio::audio_device::AudioOutput>>,
}

/// Updates movie playback using direct ECS parameters. The rare return to the start menu uses core's
/// pause and mode-request API after the playback commands have been applied.
pub(super) fn play(
    mut frame: PlayFrame,
    mode: Res<paragon_core::game_modes::game_mode_controller::GameModeController>,
    mut interface: ResMut<Interface>,
    mut sounds: MessageWriter<paragon_core::gui::sound::SoundRequest>,
) {
    let movie_mode = mode.mode() == GameMode::Movie;
    if play_movies(&mut frame, movie_mode) {
        sounds.write(paragon_core::gui::sound::SoundRequest::Stop {
            event: paragon_core::audio::ducking::ON_MOVIE.into(),
        });
        interface.movie.finish();
        if std::mem::take(&mut interface.movie.return_to_start_menu) {
            // Unpausing goes through core's training-mode gate and can refresh its popup.
            frame
                .commands
                .queue(|world: &mut World| RulesWorld::from_ecs_mut(world).return_to_start_menu(false));
        }
    }
}

/// [`play`]'s movies: the one playing ended, the next begun; whether the mode is over (`Finish` 0x006DC040 asked).
fn play_movies(frame: &mut PlayFrame, movie_mode: bool) -> bool {
    let PlayFrame {
        commands,
        install,
        movies,
        images,
        cutscenes,
        audio_output,
    } = frame;
    if movies.active.is_none() && movies.queue.is_empty() && !movies.skip && !movie_mode {
        return false;
    }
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
            movies.last = Some(stop(commands, done));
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
        let audio_available = audio_output.as_ref().is_some_and(|o| o.available());
        let stream = Arc::new(Stream {
            samples: Mutex::new(VecDeque::new()),
            skip_to: Mutex::new(0.0),
            done: AtomicBool::new(false),
            cancelled: AtomicBool::new(false),
            audio_available: AtomicBool::new(audio_available),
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
            frames_disconnected: false,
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
        });
    }
    // `Finish` (0x006DC040) with the queue empty: the mode is over (+0x84 cleared, `IsFinished` 0x006DC3A0) and the
    // controller takes the next, the stack first, then the base slot. A PlayMovie with an empty name asks the mode with
    // nothing queued, which ends so at its first update. The world's clock runs on through the mode: only its pass is
    // skipped (`World::update_held`), so a delayed event or an effect's end due meanwhile comes at the first pass
    // after.
    let script_left = movies
        .active
        .iter()
        .map(|a| &a.request)
        .chain(&movies.queue)
        .any(|r| matches!(r.origin, Origin::Script | Origin::Startup));
    movie_mode && !script_left
}

/// The picture of the movie's clock, and the sound started with it; the picture fitted to the window.
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct PresentAudio<'w> {
    sounds: ResMut<'w, Assets<MovieSound>>,
    volumes: Option<Res<'w, crate::audio::mixer::Volumes>>,
    output: Option<Res<'w, crate::audio::audio_device::AudioOutput>>,
}

/// The picture of the movie's clock, and the sound started with it; the picture fitted to the window.
pub(super) fn present(
    mut commands: Commands,
    time: Res<Time<Real>>,
    mut movies: ResMut<Movies>,
    mut images: ResMut<Assets<Image>>,
    mut audio: PresentAudio,
    cutscenes: Res<crate::conversation::cutscene::Cutscenes>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut nodes: Query<&mut Node>,
) {
    if !movies.playing() {
        return;
    }
    let Some(active) = movies.active.as_mut() else { return };
    let audio_available = audio.output.as_ref().is_some_and(|o| o.available());
    if let Some(stream) = &active.stream {
        let was_available = stream.audio_available.swap(audio_available, Ordering::Relaxed);
        if !audio_available {
            stream.samples.lock().unwrap().clear();
            let mut skip_to = stream.skip_to.lock().unwrap();
            *skip_to = skip_to.max(f64::from(active.clock));
        } else if !was_available {
            let mut skip_to = stream.skip_to.lock().unwrap();
            *skip_to = skip_to.max(f64::from(active.clock));
        }
    }
    let cut_t = cutscenes
        .playing
        .as_ref()
        .filter(|_| active.request.origin == Origin::Cutscene)
        .map(|p| p.player.time());
    active.poll_frame();
    if active.started {
        // The movie's own pace (BinkWait 0x00468680), a cut's as any other.
        active.clock += time.delta_secs();
    } else {
        // Starts with the first frame decoded, the sound with it.
        if active.ahead.is_none() {
            if active.frames_disconnected {
                // Decoder ended before producing a picture: finish instead of waiting forever.
                active.ended = true;
            }
            return;
        }
        active.started = true;
        active.cut_began = cut_t;
        if let Some(stream) = active.stream.clone()
            && active.info.audio_rate > 0
        {
            let handle = audio.sounds.add(MovieSound(stream));
            // The sound's switch as the options have it when the movie opens (`ApplyVolume` 0x00468270 in the open).
            let sound = audio.volumes.as_ref().is_none_or(|v| v.movie_sound);
            active.sound = Some(commands.spawn((AudioPlayer(handle), movie_playback(sound))).id());
        }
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
        active.poll_frame();
    }
    if let Some(frame) = show {
        active.next = frame.number + 1; // BinkNextFrame (0x00468759)
        // Not the last frame (0x004686FC), a movie a key interval behind its external clock goes to the key frame past
        // where it should be (0x00468727..0x0046874A): that frame is the one due next, at its time, and the frames and
        // the sound before it are passed over (`BinkGoto` moves the whole movie, its sound with its picture).
        if let Some(header) = &active.header
            && let Some(key) = paragon_core::video::movie_player::update(header, external, next, frame.number)
        {
            let at = (key - 1) as f32 * header.frame_rate_div as f32 / header.frame_rate.max(1) as f32;
            if let Some(stream) = &active.stream {
                // What is queued begins at the movie's time; what the thread decodes after is dropped up to the key
                // frame's.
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
    // Check once more for disconnection without dropping a newly arrived frame.
    active.poll_frame();
    // The movie is over when the frames are, and its sound (while an audio output is available).
    let audio_done = !audio_available
        || active
            .stream
            .as_ref()
            .is_none_or(|s| s.done.load(Ordering::Relaxed) && s.samples.lock().unwrap().is_empty());
    if active.ahead.is_none()
        && active.frames_disconnected
        && f64::from(active.clock) >= active.last_time + step
        && audio_done
    {
        active.ended = true;
    }
    if let Ok(window) = windows.single()
        && let Ok(mut node) = nodes.get_mut(active.picture)
    {
        let (fw, fh) = quad(
            (window.width(), window.height()),
            (active.info.width, active.info.height),
        );
        let (width, height) = (Val::Px(fw), Val::Px(fh));
        if node.width != width || node.height != height {
            node.width = width;
            node.height = height;
        }
    }
}
