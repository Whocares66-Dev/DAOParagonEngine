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
use crate::audio::soundbank::{EventRef, Part, parts};
use crate::scripting::ScriptWorld;
use crate::vector::{ToCore, ToGlam};
use bevy::prelude::*;
use paragon_core::audio::event::Repeat;
use paragon_core::audio::music_controller::PlayTrack;
use paragon_core::audio::music_controller::SetTheme;
use paragon_core::audio::music_controller::play_track;
use paragon_core::audio::music_controller::set_theme;
use paragon_core::audio::music_controller::set_track_clears_hand_back as clears_hand_back;
use paragon_core::audio::music_controller::set_track_is_repeat as is_repeat;
use paragon_core::audio::music_volume_trigger::MusicStateOrder;
use paragon_core::audio::music_volume_trigger::set_music_intensity;
use paragon_core::gui::GameMode;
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
    trigger: paragon_core::audio::music_volume_trigger::MusicVolumeTrigger,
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
    /// The theme as the area or the menu wrote its name (the controller's +0x1C: `music\Mage Origin`, `music/_menu`), and
    /// its project and group.
    theme: Option<String>,
    project: String,
    group: String,
    mode_seen: GameMode,
    previous_mode: GameMode,
    playing: Option<Playing>,
    /// A track waiting for a delay of one game mode.
    pending: Option<(String, f32, bool)>,
    state: i32,
    /// The state asked for and the delay left to it (the controller's +0x8C and +0x88), stored by core's
    /// `set_music_intensity`.
    state_change: Option<MusicStateOrder>,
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

/// The area shown sets the theme (section 2) and the regions that set the state; leaving the old
/// area sets the state to 0 (section 5) and leaves the theme playing: the load's reset turns the old area's sounds and music
/// off with `CCArea::SetSoundsAndMusicActive(false)`, whose music part is `MusicController::SetIntensity(0, 0)` alone
/// (0x0067C1F6), no stop of the theme. An area with no preset stops it as it is shown (`Music::ask_theme`).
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
                    paragon_core::audio::music_volume_trigger::MusicVolumeTrigger::from_file(
                        t.music.enter_state,
                        t.music.exit_state,
                        t.music.enter_delay_ms,
                        t.music.exit_delay_ms,
                    )
                },
                |m| paragon_core::audio::music_volume_trigger::MusicVolumeTrigger {
                    enter_state: m.enter_state,
                    exit_state: m.exit_state,
                    enter_delay_s: m.enter_delay_s,
                    exit_delay_s: m.exit_delay_s,
                    inside: false,
                },
            ),
        })
        .collect();
    // `CCArea::SetSoundsAndMusicActive(true)` hands the area's preset as it is to `MusicController::SetTheme` (0x0067C201).
    info!("music: area {} asks the theme {:?}", area.tag, area.music_preset);
    music.ask_theme(&area.music_preset, &mut mixer);
}

fn commands(mut reader: MessageReader<MusicCommand>, mut music: ResMut<Music>, mut mixer: ResMut<Mixer>) {
    for c in reader.read() {
        match c {
            MusicCommand::Theme(preset) => {
                info!("music: the theme {preset:?} asked");
                music.ask_theme(preset, &mut mixer);
            }
            MusicCommand::State(n) => {
                info!("music: state {n} asked");
                music.state_change = Some(MusicStateOrder {
                    state: *n,
                    delay_s: 0.0,
                });
            }
            MusicCommand::RegionState { tag, state } => {
                let music = &mut *music;
                for (i, r) in music.regions.iter_mut().enumerate() {
                    // CCArea::SetMusicVolumeStateByTag (called at 0x0065D24C) sets the states of the triggers whose tag
                    // equals the string exactly (`std::operator==`), so a region of another case is left alone.
                    if r.tag != *tag {
                        continue;
                    }
                    info!("music: region {i} ({tag}) enters at state {state}");
                    // SetMusicVolumeStateByTag (0x00799350): the state becomes EnterState; with the byte set, the enter
                    // slot runs at once.
                    if let Some(o) = r.trigger.set_state(*state) {
                        set_music_intensity(&mut music.state_change, o);
                    }
                }
            }
            MusicCommand::Track {
                name,
                return_to_main,
                delay,
            } => match play_track(music.theme.is_some(), *delay) {
                PlayTrack::Refused => info!("music: track {name} asked and refused, no theme is set"),
                PlayTrack::Now => {
                    info!("music: track {name} asked, at once");
                    music.set_track(name, *return_to_main, false);
                }
                PlayTrack::After => {
                    info!("music: track {name} asked, after {delay} s");
                    music.pending = Some((name.clone(), *delay, *return_to_main));
                }
            },
            MusicCommand::ReturnToMain => {
                if music.playing.as_ref().is_some_and(|p| p.return_to_main) {
                    info!("music: back to main");
                    music.set_track("main", false, true);
                }
            }
        }
    }
}

/// A trigger volume holds a point by `CCTrigger::ContainsPoint` 0x00799130.
pub(crate) fn inside(p: Vec2, outline: &[Vec2]) -> bool {
    paragon_core::world::interact::contains_point(p.core(), &outline.iter().map(|v| v.core()).collect::<Vec<_>>())
}

/// The controlled creature's crossing of the music regions: entering sets the state to the
/// region's EnterState after its delay, leaving to its ExitState (section 5).
///
/// The enter and leave are `CCTriggerAudioMusicVolume`'s slots +0x1E4 (0x00799380) and +0x1E8 (0x00799A80), core's
/// `MusicVolumeTrigger`: a leave while the game is loading (mode 9) is not applied, and the region stays held. The leave
/// is not asked again, so the exit state is lost and the byte stays set, which is what `SetMusicVolumeStateByTag`
/// (0x00799350) tests to apply a state at once. Each order a slot gives goes to `SoundManager::SetMusicIntensity`
/// (0x005B6E80), core's `set_music_intensity`: the state and its delay stored on the controller, the last writer
/// winning, with a theme or without one.
fn regions(
    mut music: ResMut<Music>,
    listener: Res<Listener>,
    world: Res<ScriptWorld>,
    player: Query<&GlobalTransform, With<crate::movement::follow::Controlled>>,
    mut seen: Local<u64>,
) {
    // `CCParty::SetSelection` (0x006368F0) calls the slot 0x1E8 (leave, with 1) of each trigger the old first creature holds
    // (0x00636A1B) and the slot 0x1E4 (enter, with 1) of each the new one does (0x00636B05); the music volumes among them
    // act. The creature the selection now has is the world's, so its place is read there, whether the follow has marked it
    // yet or not.
    let w = &world.0;
    let switched = std::mem::replace(&mut *seen, w.party_state.selection_serial) != w.party_state.selection_serial;
    if music.regions.is_empty() || !listener.placed {
        return;
    }
    let at = if let Some(c) = switched
        .then(|| w.get(paragon_core::game::party::selection::controlled(w)))
        .flatten()
    {
        c.position.glam()
    } else {
        player
            .single()
            .map_or(listener.at, |p| crate::audio::mixer::to_game(p.translation()))
    };
    let here = at.truncate();
    let now: HashSet<usize> = music
        .regions
        .iter()
        .enumerate()
        .filter(|(_, r)| inside(here, &r.outline))
        .map(|(i, _)| i)
        .collect();
    let mut before = music.inside.clone();
    let mode = world.0.game_mode_controller.mode();
    if switched {
        // The old creature's regions all leave (0x00636A1B), then the new one's all enter (0x00636B05), those they share
        // too: the states are set in that order, the last winning.
        let mut left: Vec<usize> = before.iter().copied().collect();
        left.sort_unstable();
        for i in left {
            if let Some(o) = music.regions[i].trigger.leave(true, mode) {
                info!(
                    "music: the selection left region {i}: state {} after {} s",
                    o.state, o.delay_s
                );
                set_music_intensity(&mut music.state_change, o);
            }
        }
        before.clear();
    }
    // Only the controlled creature's crossing (the player here) reaches the slots, which ask it themselves.
    for &i in now.difference(&before) {
        if let Some(o) = music.regions[i].trigger.enter(true) {
            info!("music: entered region {i}: state {} after {} s", o.state, o.delay_s);
            set_music_intensity(&mut music.state_change, o);
        }
    }
    for &i in before.difference(&now) {
        if let Some(o) = music.regions[i].trigger.leave(true, mode) {
            info!("music: left region {i}: state {} after {} s", o.state, o.delay_s);
            set_music_intensity(&mut music.state_change, o);
        }
    }
    music.inside = now;
}

/// The track by the game mode (section 3).
fn mode_track(world: Res<ScriptWorld>, mut music: ResMut<Music>) {
    if music.theme.is_none() {
        return;
    }
    let mode = world.0.game_mode_controller.mode();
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
        music.set_track(t, false, false);
    }
}

/// A track pending a delay (a mode change cancelled it).
fn pending_track(time: Res<Time>, mut music: ResMut<Music>) {
    let Some((name, mut left, back)) = music.pending.take() else {
        return;
    };
    left -= time.delta_secs();
    if left <= 0.0 {
        music.set_track(&name, back, false);
    } else {
        music.pending = Some((name, left, back));
    }
}

/// A `music_state` waiting out its delay.
///
/// The delay counts down unless the mode is loading (MusicController::Update 0x005BB630: "unless the mode is 9"), so a
/// value asked for during a load waits for its end.
fn state_change(time: Res<Time>, world: Res<ScriptWorld>, mut music: ResMut<Music>) {
    if world.0.game_mode_controller.mode() == GameMode::Loading {
        return;
    }
    let Some(MusicStateOrder {
        state: value,
        delay_s: mut left,
    }) = music.state_change.take()
    else {
        return;
    };
    left -= time.delta_secs();
    if left <= 0.0 {
        if value != music.state {
            info!("music: music_state {} -> {value}", music.state);
        }
        music.state = value;
    } else {
        music.state_change = Some(MusicStateOrder {
            state: value,
            delay_s: left,
        });
    }
}

impl Music {
    /// The music regions' states as they stand, by the trigger's index among the area's, for a save
    /// (`CCTriggerAudioMusicVolume`'s writer 0x00799FA0: both states and both delays, in seconds).
    pub fn saved_regions(&self) -> Vec<(usize, paragon_core::audio::music_volume_trigger::MusicVolumeTrigger)> {
        self.regions.iter().map(|r| (r.index, r.trigger)).collect()
    }

    /// The track sounding (its name, `main`, `combat`), for the music's ducking events (0x005BCCD0).
    pub fn sounding_track(&self, mixer: &Mixer) -> Option<&str> {
        let p = self.playing.as_ref()?;
        p.voice.filter(|&v| mixer.alive(v)).map(|_| p.name.as_str())
    }

    /// `MusicController::SetTheme` (0x005BB510) with a name as it is written, an area's preset or the menu's: core's
    /// `set_theme` on the name kept. An empty name stops the theme and keeps its name, so the same theme asked for next
    /// is the one kept and stays silent until the mode asks for a track; the name kept changes nothing; a name the
    /// content refuses has the mode's track applied again (+0x54 = -1, 0x005BB5EE) and nothing else; one it takes is
    /// the theme from here.
    fn ask_theme(&mut self, name: &str, mixer: &mut Mixer) {
        match set_theme(self.theme.as_deref(), name) {
            SetTheme::Stop => self.stop_theme(mixer),
            SetTheme::Same => {}
            SetTheme::Refused => self.mode_seen = GameMode::Invalid,
            SetTheme::Taken { project, group } => self.set_theme(name.to_owned(), project, group, mixer),
        }
    }

    /// `MusicController::StopTheme` (0x005B7080), as `SetTheme` calls it with 0 (0x005BB60D): nothing with no theme set
    /// yet (+0x58 null, 0x005B708E), else the wrapper's stop (0x005B6DA0, `MusicThemeWrapper::Stop` in the exe's ledger;
    /// its code is not at hand, and `CMusicThemeContent_FMOD::Stop` 0x005C1010 is taken as its target: the content's one
    /// stop, of the one argument `StopTheme` passes on). That stops the theme's events, not at once (`StopAllEvents(0)`
    /// 0x005C1015, FMOD's `Event::stop(false)` 0x005BFEB7: over their own fade), forgets the track asked for (+0xD8,
    /// 0x005C102F) and leaves the content stopped (+0x128 = 1) with its theme still loaded, where a track asked for
    /// starts as it does while one plays (`Update` 0x005C4B10, cases 1 and 8 together).
    ///
    /// A stopped track that hands back to `main` (+0x15C) still does: the content's update, in the stopped state too,
    /// asks `main` once that track's event sounds no more. Here it is asked at the stop, not at the fade's end.
    fn stop_theme(&mut self, mixer: &mut Mixer) {
        if self.theme.is_none() {
            return;
        }
        self.wanted = None;
        if let Some(p) = self.playing.take() {
            if let Some(v) = p.voice {
                // The event's own fade, which the bank holds in milliseconds.
                let fade = std::time::Duration::from_millis(u64::from(p.event.event().fade_out_ms));
                mixer.fade_out(v, fade.as_secs_f32());
                self.fading.push(v);
            }
            if p.return_to_main {
                self.wanted = Some(("main".into(), false));
            }
        }
    }

    /// A theme the content takes (`CMusicThemeContent_FMOD::SetTheme` 0x005C0E20, section 2): the old track fades out
    /// over its own fade, and the mode's track is applied again at the next update (+0x54 = -1). The content changes
    /// nothing where the name, each `\` a `/`, is its theme's already (0x005C0EE1): the track plays on.
    fn set_theme(&mut self, name: String, project: String, group: String, mixer: &mut Mixer) {
        if (self.project != project || self.group != group)
            && let Some(p) = self.playing.take()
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

    /// `CMusicThemeContent_FMOD::SetTrack` (0x005BFDF0): the track is asked for, and `follow_state` switches to it. A repeat of
    /// the track playing, with none other asked for, changes nothing (0x005BFE26); else the playing track's hand-back flag
    /// (+0x15C) is cleared when the request is forced or is `death` (0x005BFE3F), and the track asked for, with its own flag
    /// (+0x15D), replaces any asked for before (0x005BFE5C).
    fn set_track(&mut self, name: &str, return_to_main: bool, force: bool) {
        // The mixer is the system's; this only notes the wish, which `follow_state` acts on.
        let current = self.playing.as_ref().map(|p| p.name.as_str());
        if is_repeat(self.wanted.is_some(), current, self.sounding_a_track(), name) {
            return;
        }
        if clears_hand_back(force, name)
            && let Some(p) = &mut self.playing
        {
            p.return_to_main = false;
        }
        self.wanted = Some((name.to_owned(), return_to_main));
    }

    /// Whether the track playing is in the state the exe calls 8, playing (0x005BFE26: `+0x128 == 8`): this machine switches
    /// at once, so it is one that has begun and is not over (a track that ended, which plays nothing more, is the exe's state 1).
    fn sounding_a_track(&self) -> bool {
        self.playing.as_ref().is_some_and(|p| p.key != Some((usize::MAX, 0)))
    }
}

/// Starts the track wanted and keeps the voice to the state: the piece laid at the state's value.
fn follow_state(mut music: ResMut<Music>, mut mixer: ResMut<Mixer>, time: Res<Time>) {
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
                            mixer.on_start(&[v], &ev);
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
            let wait = Repeat::spawn_wait(min_ms, max_ms, crate::audio::soundbank::rand());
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
    let voice = mixer.play(spec);
    mixer.start_pauses(&[voice], &p.event);
    p.voice = Some(voice);
    p.started = now;
    p.respawn_at = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    // 0x005BFE5C: a track asked for replaces the one asked for before, with its own flag (+0x15D); and with no theme the
    // controller's PlayTrack never reached it.
    #[test]
    fn a_track_asked_for_replaces_the_one_asked_for_before() {
        let mut m = Music::default();
        m.set_track("combat", false, false);
        m.set_track("bhm_mage_end", true, false);
        assert_eq!(m.wanted, Some(("bhm_mage_end".to_owned(), true)));
        // Forced and `death` change which flag the playing track has, not what is asked for.
        m.set_track("death", false, false);
        assert_eq!(m.wanted, Some(("death".to_owned(), false)));
    }

    fn mixer() -> Mixer {
        Mixer::new(std::sync::Arc::new(crate::audio::soundbank::SoundBank::new(
            std::path::Path::new("."),
        )))
    }

    /// A track playing by the name given, of an event of no layers, handing back to `main` as asked.
    fn playing(name: &str, return_to_main: bool) -> Playing {
        let event = daolib_sys::FevEvent {
            path: name.into(),
            category: "music".into(),
            volume: 1.0,
            pitch: 0.0,
            pitch_randomization: 0.0,
            volume_randomization: 0.0,
            max_playbacks: 1,
            mode: 0,
            min_distance: 1.0,
            max_distance: 10.0,
            cone_inside: 360.0,
            cone_outside: 360.0,
            cone_outside_volume: 1.0,
            fade_in_ms: 0,
            fade_out_ms: 0,
            simple: true,
            parameters: Vec::new(),
            layers: Vec::new(),
        };
        Playing {
            name: name.into(),
            event: EventRef {
                fev: std::sync::Arc::new(daolib_sys::Fev {
                    name: "test".into(),
                    banks: Vec::new(),
                    events: vec![event],
                    definitions: Vec::new(),
                    reverbs: Vec::new(),
                    group_properties: Vec::new(),
                }),
                index: 0,
                asked: name.into(),
            },
            voice: None,
            key: None,
            return_to_main,
            last_entry: None,
            started: 0.0,
            respawn_at: None,
        }
    }

    /// The music as it stands after one `ReturnToMain` (ReturnToMainIfFlagged 0x005B73F0, then SetTrack 0x005B7110).
    fn after_return_to_main(music: Music) -> Music {
        let mut app = App::new();
        app.add_message::<MusicCommand>()
            .insert_resource(music)
            .insert_resource(mixer())
            .add_systems(Update, commands);
        app.world_mut().write_message(MusicCommand::ReturnToMain);
        app.update();
        app.world_mut().remove_resource::<Music>().expect("the music stays")
    }

    // MusicController::SetTrack 0x005B7110: with a theme (+0x58 set) the call goes on to the theme's SetTrack (0x005B7117,
    // 0x005B6D40, the content's 0x005BFDF0) with what ReturnToMainIfFlagged passes, `main`, no hand-back, force 1: `main` is
    // asked for and the force clears the playing track's hand-back flag (+0x15C, 0x005BFE3F).
    #[test]
    fn with_a_theme_the_track_goes_on_to_the_themes_set_track_forced() {
        let m = after_return_to_main(Music {
            theme: Some("music/town".into()),
            playing: Some(playing("bhm_mage_end", true)),
            ..Default::default()
        });
        assert_eq!(m.wanted, Some(("main".to_owned(), false)));
        assert!(
            !m.playing
                .as_ref()
                .expect("the track plays on until main starts")
                .return_to_main
        );
    }

    // ReturnToMainIfFlagged JZ 0x005B7424: with the playing track's hand-back flag (+0x15C) clear nothing is asked for, and
    // a track asked for before stays asked for.
    #[test]
    fn a_track_that_does_not_hand_back_plays_on() {
        let m = after_return_to_main(Music {
            theme: Some("music/town".into()),
            playing: Some(playing("combat", false)),
            wanted: Some(("death".to_owned(), false)),
            ..Default::default()
        });
        assert_eq!(m.wanted, Some(("death".to_owned(), false)));
        assert_eq!(m.playing.as_ref().map(|p| p.name.as_str()), Some("combat"));
    }

    // GetReturnToMainOnEnd reads +0x15C (0x005C3A50), the playing track's flag, not the one of the track asked for (+0x15D):
    // a hand-back track asked for and not yet started does not return to `main`.
    #[test]
    fn only_the_playing_tracks_hand_back_flag_counts() {
        let m = after_return_to_main(Music {
            theme: Some("music/town".into()),
            playing: Some(playing("combat", false)),
            wanted: Some(("bhm_mage_end".to_owned(), true)),
            ..Default::default()
        });
        assert_eq!(m.wanted, Some(("bhm_mage_end".to_owned(), true)));
    }

    // 0x005B7115 to 0x005B711C: with no theme (+0x58 null) nothing is asked for, and no track is set.
    #[test]
    fn with_no_theme_no_track_is_asked_for() {
        let m = after_return_to_main(Music::default());
        assert_eq!(m.wanted, None);
        assert!(m.playing.is_none());
    }

    // MusicController::SetTheme 0x005BB5D2 and 0x005BB5EE: a theme taken is kept as it is written (+0x1C) and the mode's
    // track is applied again (+0x54 = -1); its project and group are the content's (0x005C0F2E, 0x005C0F5D).
    #[test]
    fn a_theme_taken_is_kept_as_written_and_the_modes_track_is_due_again() {
        let (mut m, mut mx) = (Music::default(), mixer());
        m.mode_seen = GameMode::Explore;
        m.ask_theme("music\\town", &mut mx);
        assert_eq!(m.theme.as_deref(), Some("music\\town"));
        assert_eq!((m.project.as_str(), m.group.as_str()), ("music", "town"));
        assert_eq!(m.mode_seen, GameMode::Invalid);
        // The same name again (0x005BB5A5): nothing, the mode not due again.
        m.mode_seen = GameMode::Explore;
        m.ask_theme("music\\town", &mut mx);
        assert_eq!(m.mode_seen, GameMode::Explore);
    }

    // 0x005BB60B: an empty name stops the theme (StopTheme 0x005B7080; the content's Stop forgets the track asked for,
    // 0x005C102F) and writes neither the kept name (+0x1C) nor the mode applied (+0x54), so the same theme asked for
    // next changes nothing (0x005BB5A5).
    #[test]
    fn an_empty_theme_name_stops_the_theme_and_keeps_its_name() {
        let (mut m, mut mx) = (Music::default(), mixer());
        m.ask_theme("music/town", &mut mx);
        m.mode_seen = GameMode::Explore;
        m.set_track("combat", false, false);
        m.ask_theme("", &mut mx);
        assert_eq!(m.wanted, None);
        assert!(m.playing.is_none());
        assert_eq!(m.theme.as_deref(), Some("music/town"));
        assert_eq!(m.mode_seen, GameMode::Explore);
        m.ask_theme("music/town", &mut mx);
        assert_eq!(m.mode_seen, GameMode::Explore);
    }

    // StopTheme 0x005B708E: with no theme set yet (+0x58 null) the stop does nothing.
    #[test]
    fn an_empty_theme_name_before_any_theme_does_nothing() {
        let (mut m, mut mx) = (Music::default(), mixer());
        m.set_track("combat", false, false);
        m.ask_theme("", &mut mx);
        assert_eq!(m.theme, None);
        assert_eq!(m.wanted, Some(("combat".to_owned(), false)));
    }

    // JZ at 0x005BB5BB then 0x005BB5EE: a name the content refuses leaves the kept name and has the mode's track applied
    // again (+0x54 = -1).
    #[test]
    fn a_theme_name_refused_keeps_the_theme_and_the_modes_track_is_due_again() {
        let (mut m, mut mx) = (Music::default(), mixer());
        m.ask_theme("music/town", &mut mx);
        m.mode_seen = GameMode::Explore;
        m.ask_theme("camp", &mut mx);
        assert_eq!(m.theme.as_deref(), Some("music/town"));
        assert_eq!((m.project.as_str(), m.group.as_str()), ("music", "town"));
        assert_eq!(m.mode_seen, GameMode::Invalid);
    }

    /// The music regions of an area made from a whole save holding one music region (class 5) with the given music fields,
    /// as the area shown gives them to the music: the save's load (`overlay_area`) and then `area_theme`.
    fn regions_loaded(music: Option<daolib_sys::save::SavedMusic>) -> Vec<Region> {
        use bevy::ecs::system::RunSystemOnce;
        let saved = daolib_sys::save::SavedArea {
            whole: true,
            triggers: vec![daolib_sys::save::SavedTrigger {
                tag: "music_region".into(),
                position: [10.0, 20.0, 0.0],
                orientation: [0.0, 0.0, 0.0, 1.0],
                active: true,
                trigger_type: Some(5),
                geometry: vec![[-1.0, -1.0, 0.0], [1.0, -1.0, 0.0], [0.0, 1.0, 0.0]],
                music,
                ..Default::default()
            }],
            ..Default::default()
        };
        let mut area = crate::world::area::Area::default();
        crate::save::savegame::area_overlay::overlay_area(&mut area, &saved, 1);
        let mut world = World::new();
        world.insert_resource(crate::world::level::AreaToShow(Some(area)));
        world.insert_resource(Music::default());
        world.insert_resource(Mixer::new(std::sync::Arc::new(
            crate::audio::soundbank::SoundBank::new(std::path::Path::new(".")),
        )));
        world.run_system_once(area_theme).expect("the system runs");
        std::mem::take(&mut world.resource_mut::<Music>().regions)
    }

    // CCTriggerAudioMusicVolume::LoadFromStruct 0x0079AAA0: 16113 (`PUSH 0x3ef1` at 0x0079AABC) is stored at +0x510, the
    // enter state, and 16114 (`PUSH 0x3ef2` at 0x0079AAD5) at +0x514, the exit state.
    #[test]
    fn a_saved_music_region_takes_its_states_each_from_its_own_field() {
        let regions = regions_loaded(Some(daolib_sys::save::SavedMusic {
            enter_state: 4,
            exit_state: 2,
            enter_delay_s: 0.0,
            exit_delay_s: 0.0,
        }));
        assert_eq!(regions.len(), 1);
        let t = regions[0].trigger;
        assert_eq!((t.enter_state, t.exit_state), (4, 2));
    }

    // 0x0079AAA0: 16115 (`PUSH 0x3ef3` at 0x0079AAFA) is stored as the float it is at +0x518, the enter delay, and 16116
    // (`PUSH 0x3ef4` at 0x0079AB1D) at +0x51C, the exit delay (`FSTP float` at 0x0079AB0C and 0x0079AB29): seconds, with
    // none of the .are's milliseconds, so a delay under a millisecond stays.
    #[test]
    fn a_saved_music_region_takes_its_delays_as_the_saves_floats_in_seconds() {
        let regions = regions_loaded(Some(daolib_sys::save::SavedMusic {
            enter_state: 0,
            exit_state: 0,
            enter_delay_s: 1.5,
            exit_delay_s: 0.000_25,
        }));
        let mut t = regions[0].trigger;
        assert_eq!(t.enter_delay_s.to_bits(), 1.5_f32.to_bits());
        assert_eq!(t.exit_delay_s.to_bits(), 0.000_25_f32.to_bits());
        // Each delay goes with its own state's order.
        assert_eq!(t.enter(true).map(|o| o.delay_s), Some(1.5));
        assert_eq!(t.leave(true, GameMode::Explore).map(|o| o.delay_s), Some(0.000_25));
    }

    // 0x0079AAA0: each read's default is 0 (`MOV dword ptr [ESP + 0x14],0x0` at 0x0079AAC3 and 0x0079AAE2, `FLDZ` at
    // 0x0079AAEF and 0x0079AB12), so a field the save lacks loads as 0, each apart from the others.
    #[test]
    fn a_music_field_the_save_lacks_loads_as_zero() {
        // None of the four: all 0.
        let regions = regions_loaded(None);
        assert_eq!(regions.len(), 1);
        let t = regions[0].trigger;
        assert_eq!((t.enter_state, t.exit_state), (0, 0));
        assert_eq!((t.enter_delay_s.to_bits(), t.exit_delay_s.to_bits()), (0, 0));
        // The exit state alone: the other three are 0.
        let regions = regions_loaded(Some(daolib_sys::save::SavedMusic {
            exit_state: 6,
            ..Default::default()
        }));
        let t = regions[0].trigger;
        assert_eq!((t.enter_state, t.exit_state), (0, 6));
        assert_eq!((t.enter_delay_s.to_bits(), t.exit_delay_s.to_bits()), (0, 0));
        // The enter delay alone.
        let regions = regions_loaded(Some(daolib_sys::save::SavedMusic {
            enter_delay_s: 2.0,
            ..Default::default()
        }));
        let t = regions[0].trigger;
        assert_eq!(
            (t.enter_state, t.exit_state, t.enter_delay_s, t.exit_delay_s),
            (0, 0, 2.0, 0.0)
        );
    }

    // 0x0079AAB2: `CCTrigger::LoadFromStruct` 0x0079A7E0 runs first on the same struct, so the region has the saved
    // trigger's tag and its outline, each saved point plus its place, beside its music fields.
    #[test]
    fn a_saved_music_region_keeps_the_base_triggers_outline_and_tag() {
        let regions = regions_loaded(Some(daolib_sys::save::SavedMusic {
            enter_state: 4,
            ..Default::default()
        }));
        let r = &regions[0];
        assert_eq!(r.tag, "music_region");
        assert_eq!(
            r.outline,
            [Vec2::new(9.0, 19.0), Vec2::new(11.0, 19.0), Vec2::new(10.0, 21.0)]
        );
        assert_eq!(r.trigger.enter_state, 4);
    }

    // 0x0079AAA0 writes +0x510 to +0x51C and not the inside byte (+0x520): a region just loaded is not held, so a state set
    // on it by tag (0x00799350) is stored and asks nothing until the party enters.
    #[test]
    fn a_music_region_just_loaded_from_a_save_is_not_held() {
        let regions = regions_loaded(Some(daolib_sys::save::SavedMusic {
            enter_state: 4,
            exit_state: 2,
            enter_delay_s: 1.5,
            exit_delay_s: 0.25,
        }));
        let mut t = regions[0].trigger;
        assert!(!t.inside);
        assert_eq!(t.set_state(7), None);
        assert_eq!(
            t.enter(true),
            Some(paragon_core::audio::music_volume_trigger::MusicStateOrder { state: 7, delay_s: 1.5 })
        );
    }
}
