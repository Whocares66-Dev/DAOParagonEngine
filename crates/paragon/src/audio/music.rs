//! The game's music (#30), as the engine plays it (DAOLib dev/AUDIO.md, "Music, as the engine
//! plays it", lib-agent-2's reading of the exe, 2026-10-18; section numbers below are its).
//!
//! Three layers. The area names a theme: its `MusicPreset` (`music\Mage Origin`), a project and an
//! event group of `music.fev`, set when the area is shown; the same theme as the one playing
//! changes nothing, so the music runs on across the areas of one (section 2). The game mode picks
//! the track in the theme (section 3): explore, conversation and cutscene the group's `main`,
//! combat its `combat` (six seconds of combat after a conversation, a cutscene or a menu), death its
//! `death`. A track is an event with a `music_state` parameter, set by a music region's states as
//! the party enters and leaves it, by `SetMusicIntensity`, and to 0 on leaving an area (section 5):
//! the event's layer lays one piece of music along it (the tower's at 3, the Fade's at 1), and 0
//! plays nothing, so an area's music needs a music region around the party. Between `main` and
//! `combat` the new track starts at the old one's position and 400 ms on, snapped to the next
//! marker (a sync point of the wave) within 15 s, behind a stinger (section 4).
//!
//! The menu's and the credits' themes are set by name (`MusicCommand::Theme`): the pregame mode's enter sets
//! `music/_menu` (0x0064CB50), the credits' start `music/_EndOfGameCredits` at the game's end and their end `music/_menu`
//! again (0x005BBA20, 0x005BBB00; gui_credits.rs).
//!
//! Not done: `#music:` tracks of voice lines and cutscenes (section 6), the ducking events, pausing with the game.

use crate::audio::mixer::{Listener, Mixer, VoiceId, VoiceSpec};
use crate::audio::soundbank::{EventRef, Part, Repeat, parts};
use crate::scripting::ScriptWorld;
use bevy::prelude::*;
use paragon_core::GameMode;
use std::collections::HashSet;

/// The seconds of combat after a conversation, a cutscene or the interface before its track.
const COMBAT_DELAY: f32 = 6.0;

/// What the rest of the game asks of the music.
#[derive(Message, Clone, Debug)]
pub enum MusicCommand {
    /// `SetMusicIntensity`: the `music_state` now.
    State(i32),
    /// `MusicController::SetTheme` (0x005BB510) by name, as the area's preset is set: `music/_menu`.
    #[cfg_attr(not(feature = "gui"), allow(dead_code))] // the menu's and the credits' (gui_credits.rs)
    Theme(String),
    /// `SetMusicVolumeStateByTag` (488, 0x0065D1B0): the music region of the tag gets the state as its EnterState and,
    /// with the party inside it, applies it at once with its EnterStateDelay (DAOLib dev/AUDIO.md, "Music" section 5).
    RegionState { tag: String, state: i32 },
    /// A track by name (a voice line's `#music:`), handing back to `main` when it ends if asked.
    Track {
        name: String,
        return_to_main: bool,
        delay: f32,
    },
    /// A cut's skip with no marker left (SeekToNextSkipMarker 0x007CF2E0, 0x005B73F0): a track that hands back to `main`
    /// when it ends (+0x15C) does so now, SetTrack(`main`, 0, force 1), the force clearing its flag; any other plays on.
    ReturnToMain,
}

struct Region {
    /// The trigger's index among the area's.
    index: usize,
    tag: String,
    outline: Vec<Vec2>,
    /// The trigger's states and delays and its inside byte (+0x520), `CCTriggerAudioMusicVolume`.
    trigger: paragon_core::audio::MusicVolumeTrigger,
}

struct Playing {
    name: String,
    event: EventRef,
    voice: Option<VoiceId>,
    /// The layer and instance sounding, or none where the state plays nothing.
    key: Option<(usize, usize)>,
    return_to_main: bool,
    last_entry: Option<usize>,
    /// When its voice began, and when a spawner's next wave is due (the game's clock).
    started: f32,
    respawn_at: Option<f32>,
}

/// The music machine.
#[derive(Resource, Default)]
pub struct Music {
    /// The theme as named by the area, `music/Mage Origin`, and its project and group.
    theme: Option<String>,
    project: String,
    group: String,
    mode_seen: GameMode,
    previous_mode: GameMode,
    playing: Option<Playing>,
    /// A track waiting for a delay of one game mode.
    pending: Option<(String, f32, bool)>,
    state: i32,
    state_change: Option<(f32, i32)>,
    regions: Vec<Region>,
    inside: HashSet<usize>,
    fading: Vec<VoiceId>,
    stinger: Option<VoiceId>,
    /// A track asked for (by name, and whether it hands back to main), taken by `follow_state`.
    wanted: Option<(String, bool)>,
    /// The voice the next track starts on a marker of.
    sync_from: Option<VoiceId>,
}

pub struct MusicPlugin;

/// The music's systems, which the ducking follows.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct MusicSystems;

impl Plugin for MusicPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Music>().add_message::<MusicCommand>().add_systems(
            Update,
            (
                area_theme,
                commands,
                regions,
                mode_track,
                pending_track,
                state_change,
                follow_state,
            )
                .chain()
                .in_set(MusicSystems),
        );
    }
}

fn normalise(preset: &str) -> Option<(String, String, String)> {
    let name = preset.replace('\\', "/");
    let (project, group) = name.split_once('/')?;
    Some((name.clone(), project.to_owned(), group.to_owned()))
}

/// The area shown sets the theme (section 2) and the regions that set the state; leaving the old
/// area sets the state to 0 (section 5).
fn area_theme(shown: Res<crate::world::level::AreaToShow>, mut music: ResMut<Music>, mut mixer: ResMut<Mixer>) {
    if !shown.is_changed() {
        return;
    }
    let Some(area) = &shown.0 else { return };
    music.state = 0;
    music.state_change = None;
    music.inside.clear();
    music.regions = area
        .triggers
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == 5 && t.outline.len() >= 3)
        .map(|(index, t)| Region {
            index,
            tag: t.placed.tag.clone(),
            outline: t.outline.clone(),
            // A save's trigger holds its delays in seconds already (0x0079AAA0 reads floats); the file's are milliseconds.
            trigger: t.saved_music.map_or_else(
                || {
                    paragon_core::audio::MusicVolumeTrigger::from_file(
                        t.music.enter_state,
                        t.music.exit_state,
                        t.music.enter_delay_ms,
                        t.music.exit_delay_ms,
                    )
                },
                |m| paragon_core::audio::MusicVolumeTrigger {
                    enter_state: m.enter_state,
                    exit_state: m.exit_state,
                    enter_delay_s: m.enter_delay_s,
                    exit_delay_s: m.exit_delay_s,
                    inside: false,
                },
            ),
        })
        .collect();
    // An empty preset has no '/': the previous theme plays on (section 7).
    let Some((name, project, group)) = normalise(&area.music_preset) else {
        info!("music: area {} names no theme; the last plays on", area.tag);
        return;
    };
    if music.theme.as_deref() == Some(name.as_str()) {
        info!("music: area {} keeps the theme {name}", area.tag);
        return;
    }
    info!("music: area {} sets the theme {name}", area.tag);
    music.set_theme(name, project, group, &mut mixer);
}

fn commands(mut reader: MessageReader<MusicCommand>, mut music: ResMut<Music>, mut mixer: ResMut<Mixer>) {
    for c in reader.read() {
        match c {
            // The same name as the theme playing changes nothing (0x004C0DE0's exact compare); a name with no `/` is
            // refused (0x005C0E20).
            MusicCommand::Theme(preset) => {
                let Some((name, project, group)) = normalise(preset) else {
                    continue;
                };
                if music.theme.as_deref() != Some(name.as_str()) {
                    info!("music: the theme {name} asked");
                    music.set_theme(name, project, group, &mut mixer);
                }
            }
            MusicCommand::State(n) => {
                info!("music: state {n} asked");
                music.state_change = Some((0.0, *n));
            }
            MusicCommand::RegionState { tag, state } => {
                let music = &mut *music;
                for (i, r) in music.regions.iter_mut().enumerate() {
                    if !r.tag.eq_ignore_ascii_case(tag) {
                        continue;
                    }
                    info!("music: region {i} ({tag}) enters at state {state}");
                    // SetMusicVolumeStateByTag (0x00799350): the state becomes EnterState; with the byte set, the enter
                    // slot runs at once.
                    if let Some(o) = r.trigger.set_state(*state) {
                        music.state_change = Some((o.delay_s, o.state));
                    }
                }
            }
            MusicCommand::Track {
                name,
                return_to_main,
                delay,
            } => {
                info!("music: track {name} asked, after {delay} s");
                music.pending = Some((name.clone(), *delay, *return_to_main));
            }
            MusicCommand::ReturnToMain => {
                if music.playing.as_ref().is_some_and(|p| p.return_to_main) {
                    info!("music: back to main");
                    music.set_track("main", false);
                }
            }
        }
    }
}

pub(crate) fn inside(p: Vec2, outline: &[Vec2]) -> bool {
    let mut odd = false;
    let n = outline.len();
    for i in 0..n {
        let (a, b) = (outline[i], outline[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
    }
    odd
}

/// The controlled creature's crossing of the music regions: entering sets the state to the
/// region's EnterState after its delay, leaving to its ExitState (section 5).
///
/// The enter and leave are `CCTriggerAudioMusicVolume`'s slots +0x1E4 (0x00799380) and +0x1E8 (0x00799A80), core's
/// `MusicVolumeTrigger`: a leave while the game is loading (mode 9) is not applied, and the region stays held. The leave
/// is not asked again, so the exit state is lost and the byte stays set, which is what `SetMusicVolumeStateByTag`
/// (0x00799350) tests to apply a state at once. `SetMusicIntensity` (0x005B6E80) is `MusicCommand::State`: the state and
/// its delay stored on the theme (the last writer wins), nothing where no theme plays.
fn regions(
    mut music: ResMut<Music>,
    listener: Res<Listener>,
    world: Res<ScriptWorld>,
    player: Query<&GlobalTransform, With<crate::movement::follow::Controlled>>,
) {
    if music.regions.is_empty() || !listener.placed {
        return;
    }
    let at = player
        .single()
        .map_or(listener.at, |p| crate::audio::mixer::to_game(p.translation()));
    let here = at.truncate();
    let now: HashSet<usize> = music
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| inside(here, &r.outline))
        .map(|(i, _)| i)
        .collect();
    let before = music.inside.clone();
    let mode = world.0.interface.game_mode;
    // Only the controlled creature's crossing (the player here) reaches the slots, which ask it themselves.
    for &i in now.difference(&before) {
        if let Some(o) = music.regions[i].trigger.enter(true) {
            info!("music: entered region {i}: state {} after {} s", o.state, o.delay_s);
            music.state_change = Some((o.delay_s, o.state));
        }
    }
    for &i in before.difference(&now) {
        if let Some(o) = music.regions[i].trigger.leave(true, mode) {
            info!("music: left region {i}: state {} after {} s", o.state, o.delay_s);
            music.state_change = Some((o.delay_s, o.state));
        }
    }
    music.inside = now;
}

/// The track by the game mode (section 3).
fn mode_track(world: Res<ScriptWorld>, mut music: ResMut<Music>) {
    if music.theme.is_none() {
        return;
    }
    let mode = world.0.interface.game_mode;
    if mode == music.mode_seen {
        return;
    }
    let previous = music.mode_seen;
    music.previous_mode = previous;
    music.mode_seen = mode;
    music.pending = None;
    let track = match mode {
        GameMode::Combat => {
            if matches!(previous, GameMode::Gui | GameMode::Dialog | GameMode::Cutscene) {
                // From the interface, a conversation or a cutscene: after a delay of one mode.
                music.pending = Some(("combat".into(), COMBAT_DELAY, false));
                None
            } else {
                Some("combat")
            }
        }
        GameMode::Explore | GameMode::Pregame => Some("main"),
        GameMode::Dialog if previous != GameMode::Cutscene => Some("main"),
        GameMode::Cutscene if previous != GameMode::Dialog => Some("main"),
        GameMode::Dead => Some("death"),
        GameMode::CharGen => Some("chargen"),
        _ => None,
    };
    if let Some(t) = track {
        music.set_track(t, false);
    }
}

/// A track pending a delay (a mode change cancelled it).
fn pending_track(time: Res<Time>, mut music: ResMut<Music>) {
    let Some((name, mut left, back)) = music.pending.take() else {
        return;
    };
    left -= time.delta_secs();
    if left <= 0.0 {
        music.set_track(&name, back);
    } else {
        music.pending = Some((name, left, back));
    }
}

/// A `music_state` waiting out its delay.
///
/// The delay counts down unless the mode is loading (MusicController::Update 0x005BB630: "unless the mode is 9"), so a
/// value asked for during a load waits for its end.
fn state_change(time: Res<Time>, world: Res<ScriptWorld>, mut music: ResMut<Music>) {
    if world.0.interface.game_mode == GameMode::Loading {
        return;
    }
    let Some((mut left, value)) = music.state_change.take() else {
        return;
    };
    left -= time.delta_secs();
    if left <= 0.0 {
        if value != music.state {
            info!("music: music_state {} -> {value}", music.state);
        }
        music.state = value;
    } else {
        music.state_change = Some((left, value));
    }
}

impl Music {
    /// The music regions' states as they stand, by the trigger's index among the area's, for a save
    /// (`CCTriggerAudioMusicVolume`'s writer 0x00799FA0: both states and both delays, in seconds).
    pub fn saved_regions(&self) -> Vec<(usize, paragon_core::audio::MusicVolumeTrigger)> {
        self.regions.iter().map(|r| (r.index, r.trigger)).collect()
    }

    /// The track sounding (its name, `main`, `combat`), for the music's ducking events (0x005BCCD0).
    pub fn sounding_track(&self, mixer: &Mixer) -> Option<&str> {
        let p = self.playing.as_ref()?;
        p.voice.filter(|&v| mixer.alive(v)).map(|_| p.name.as_str())
    }

    /// A new theme (section 2): the old track fades out over its own fade, and the mode's track is applied again at the
    /// next update (+0x54 = -1).
    fn set_theme(&mut self, name: String, project: String, group: String, mixer: &mut Mixer) {
        if let Some(p) = self.playing.take()
            && let Some(v) = p.voice
        {
            mixer.fade_out(v, p.event.event().fade_out_ms as f32 / 1000.0);
        }
        self.pending = None;
        self.theme = Some(name);
        self.project = project;
        self.group = group;
        self.mode_seen = GameMode::Invalid;
    }

    /// Switches to a track of the theme (section 4): the old fades out over its own fade, a stinger
    /// plays on a change between `main` and `combat`, and the new starts where the old was.
    fn set_track(&mut self, name: &str, return_to_main: bool) {
        // The mixer is the system's; this only notes the wish, which `follow_state` acts on.
        if self.playing.as_ref().is_some_and(|p| p.name.eq_ignore_ascii_case(name)) {
            return;
        }
        self.wanted = Some((name.to_owned(), return_to_main));
    }
}

/// Starts the track wanted and keeps the voice to the state: the piece laid at the state's value.
fn follow_state(
    mut music: ResMut<Music>,
    mut mixer: ResMut<Mixer>,
    mut ducking: ResMut<crate::audio::ducking::DuckingVoices>,
    time: Res<Time>,
) {
    let _phase = daolib_sys::profile::phase("sys music::follow_state");
    let now = time.elapsed_secs();
    if music.theme.is_none() {
        return;
    }
    let mixer = &mut *mixer;
    let music = &mut *music;
    if let Some((name, back)) = music.wanted.take() {
        let path = format!("{}/{}/{}", music.project, music.group, name);
        match mixer.bank.event(&path) {
            // The game's switch fails as well and the track playing plays on (0x005C2D00: no preloaded `combat`, or
            // no event of the name): the Redcliffe night's theme has no `combat`, its `main` at music_state 1 being
            // the battle's music (da_m_arl_village_c).
            None => info!("music: the theme has no track {name} ({path}); the track playing plays on"),
            Some(event) => {
                let old = music.playing.take();
                let old_voice = old.as_ref().and_then(|o| o.voice);
                let old_name = old.as_ref().map(|o| o.name.clone());
                let from_main_or_combat = old_name
                    .as_deref()
                    .is_some_and(|n| n.eq_ignore_ascii_case("main") || n.eq_ignore_ascii_case("combat"));
                if let (Some(o), Some(v)) = (&old, old_voice) {
                    mixer.fade_out(v, o.event.event().fade_out_ms as f32 / 1000.0);
                    music.fading.push(v);
                }
                // The stinger: combat has from_main's, main (leaving combat) to_main's, death to_death.
                if old.is_some() {
                    let stinger = match name.to_ascii_lowercase().as_str() {
                        "combat" => Some("from_main"),
                        "main" if old_name.as_deref().is_some_and(|n| n.eq_ignore_ascii_case("combat")) => {
                            Some("to_main")
                        }
                        "death" => Some("to_death"),
                        _ => None,
                    };
                    if let Some(s) = stinger {
                        let sp = format!("{}/{}/stingers/{s}", music.project, music.group);
                        if let Some(ev) = mixer.bank.event(&sp)
                            && let Some(p) = parts(&ev, &[]).first()
                            && let Some(i) = p.pick(None)
                        {
                            if let Some(old) = music.stinger.take() {
                                mixer.stop(old);
                            }
                            let mut spec =
                                VoiceSpec::new(format!("{sp} [{}]", p.entries[i].2), p.entries[i].0.clone(), p.gain);
                            spec.music = true;
                            spec.category = ev.event().category.to_ascii_lowercase();
                            let v = mixer.play(spec);
                            music.stinger = Some(v);
                            ducking.push(&[v], &ev);
                        }
                    }
                }
                info!("music: track {name} ({})", event.path());
                music.sync_from =
                    if from_main_or_combat && matches!(name.to_ascii_lowercase().as_str(), "main" | "combat") {
                        old_voice
                    } else {
                        None
                    };
                music.playing = Some(Playing {
                    name,
                    event,
                    voice: None,
                    key: None,
                    return_to_main: back,
                    last_entry: None,
                    started: now,
                    respawn_at: None,
                });
            }
        }
    }
    music.fading.retain(|&v| mixer.alive(v));
    let state = music.state;
    let Some(p) = &mut music.playing else { return };
    let ps = parts(&p.event, &[("music_state", state as f32)]);
    let part: Option<&Part> = ps.first();
    let key = part.map(|p| (p.layer, p.instance));
    if let Some(v) = p.voice
        && !mixer.alive(v)
    {
        // The voice ended: a track that does not loop is over, and hands back to main if it was asked.
        p.voice = None;
        if let Some(Repeat::Spawn { min_ms, max_ms }) = part.map(|x| x.repeat) {
            // A spawner: the next wave is due its interval after the last began, or at once if that is past.
            let wait =
                (min_ms as f32 + crate::audio::soundbank::rand() * max_ms.saturating_sub(min_ms) as f32) / 1000.0;
            p.respawn_at = Some((p.started + wait).max(now));
            info!(
                "music: {} plays again in {:.0} s",
                p.name,
                p.respawn_at.unwrap_or(now) - now
            );
        } else if part.is_some_and(|x| x.repeat != Repeat::Loop) {
            let back = p.return_to_main;
            if back {
                music.wanted = Some(("main".into(), false));
            } else {
                // It plays no more until the mode asks for another track.
                p.key = Some((usize::MAX, 0));
            }
            return;
        }
    }
    if p.voice.is_none() && p.respawn_at.is_some_and(|t| now >= t) {
        p.respawn_at = None;
        p.key = None;
    }
    if key == p.key {
        return;
    }
    // The state moved the layer to another piece (or to none): the old fades out, the new in.
    let fade_out = p.event.event().fade_out_ms as f32 / 1000.0;
    if let Some(v) = p.voice.take() {
        mixer.fade_out(v, fade_out);
        music.fading.push(v);
    }
    p.key = key;
    let Some(part) = part else {
        info!("music: {} plays nothing at music_state {state}", p.name);
        return;
    };
    let Some(i) = part.pick(p.last_entry) else { return };
    p.last_entry = Some(i);
    let (wave, _, file) = &part.entries[i];
    let mut spec = VoiceSpec::new(format!("music {} [{file}]", p.event.path()), wave.clone(), part.gain);
    spec.music = true;
    spec.category = p.event.event().category.to_ascii_lowercase();
    spec.looping = part.repeat == Repeat::Loop;
    spec.fade_in = p.event.event().fade_in_ms as f32 / 1000.0;
    spec.pitch = part.pitch;
    spec.sync = music.sync_from.take();
    p.voice = Some(mixer.play(spec));
    p.started = now;
    p.respawn_at = None;
}
