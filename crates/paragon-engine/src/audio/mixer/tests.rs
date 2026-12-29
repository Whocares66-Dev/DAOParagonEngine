//! Mixer regression tests and shared audio test fixtures.

use super::bus::send_of;
use super::systems::{add_mode_hooks, drive, track_mode};
use super::voice::{Live, State};
use super::*;
use crate::audio::audio_device::AudioOutput;
use crate::audio::reverb::NO_SEND;
use crate::audio::soundbank::{EventRef, PcmData, SoundBank, Wave};
use bevy::prelude::*;
use bevy::tasks::AsyncComputeTaskPool;
use paragon_core::audio::event_properties::{SoundPlayParams, decibels_to_gain};
use paragon_core::audio::mixer::pause_names;
use paragon_core::audio::reverb_groups::{ReverbGroups, ReverbSend, reverb_dry, reverb_send};
use paragon_core::audio::voice;
use paragon_core::gui::GameMode;
use paragon_formats::fev;
use std::sync::Arc;
use std::time::Duration;

/// A one-wave loop with an explicit unity-gain template, playable without the game.
pub(crate) fn loop_event(path: &str) -> EventRef {
    let mut event = event_named(path, &[]);
    let project = Arc::make_mut(&mut event.fev);
    let e = &mut project.events[0].event;
    e.max_playbacks = 16;
    e.layers.push(fev::Layer {
        flags: 0,
        priority: 0,
        parameter: -1,
        envelopes: vec![],
        instances: vec![fev::Instance {
            definition: 0,
            start: 0.0,
            length: 1.0,
            loop_mode: 0,
            unknown1: 0,
            loop_count: -1,
            unknown2: [0; 4],
            unknown3: [1.0, -1.0, -1.0],
            fade_in_curve: 0,
            fade_out_curve: 0,
        }],
    });
    project.project.templates.push(fev::Template {
        play_mode: 0,
        spawn_min: 0,
        spawn_max: 0,
        max_spawned: 1,
        volume: 1.0,
        unknown1: [0; 3],
        volume_randomization: 0.0,
        pitch: 0.0,
        unknown2: [0; 3],
        pitch_randomization: 0.0,
        position_randomization: 0.0,
    });
    project.project.definitions.push(fev::SoundDefinition {
        name: "loop".into(),
        template: 0,
        entries: vec![fev::Entry {
            weight: 1,
            sound: fev::Sound::Wave {
                file: "loop.wav".into(),
                bank: "loop".into(),
                sample_index: 0,
                length_ms: 1000,
            },
        }],
    });

    event
}

pub(crate) fn cache_test_sound(mixer: &Mixer) {
    mixer.bank.cache_test_project("fixture", loop_event("fixture/loop").fev);
}

/// A mixer that plays, with no bank behind it (its voices stay loading).
pub(crate) fn test_mixer() -> Mixer {
    AsyncComputeTaskPool::get_or_init(Default::default);
    let mut m = Mixer::new(Arc::new(SoundBank::new(std::path::Path::new("."))));
    m.off = false;
    m
}

/// What to play: a wave of a bank that is not there, at full gain.
pub(crate) fn test_spec() -> VoiceSpec {
    let wave = Wave {
        bank: "none".into(),
        index: 0,
    };
    VoiceSpec::new("test", wave, 1.0)
}

/// Heard from `at`, rolled off by its own curve from 1 m to 10 m, occludable, at the scale 1.
pub(crate) fn spatial(at: Vec3) -> Spatial {
    Spatial {
        at,
        min: 1.0,
        max: 10.0,
        envelope: None,
        occludable: true,
        scale: 1.0,
        custom_rolloff: true,
        linear_rolloff: false,
        relative: false,
        cone: paragon_core::audio::voice::Cone::OMNI,
        random_offset: Vec3::ZERO,
    }
}

/// A live voice of no samples with `seconds` left from its start, at full gain.
fn sounding(_entity: Entity, seconds: f32) -> Live {
    Live {
        audio: crate::audio::mpeg_stream::WaveAudio::Pcm(Arc::new(PcmData {
            samples: Vec::new(),
            rate: 100,
            channels: 1,
            markers: Vec::new(),
        })),
        start: 0.0,
        lead: 0.0,
        controls: Arc::new(Controls::default()),
        seconds,
        age: 0.0,
        fade: 1.0,
        target: 1.0,
        rate: f32::INFINITY,
        stopping: false,
    }
}

/// A voice of the mixer that sounds, `position` seconds into a wave of `seconds`: what
/// [`Mixer::position_ms`] answers of it.
pub(crate) fn test_voice_sounding(m: &mut Mixer, entity: Entity, seconds: f32, position: f32) -> VoiceId {
    let id = m.play(test_spec());
    m.voices.get_mut(&id).unwrap().state = State::Live(Live {
        age: position,
        ..sounding(entity, seconds)
    });
    id
}

/// Promotes an existing loading voice to live for tests outside `mixer`.
pub(crate) fn make_voice_live(m: &mut Mixer, id: VoiceId, seconds: f32) {
    m.voices.get_mut(&id).unwrap().state = State::Live(sounding(Entity::PLACEHOLDER, seconds));
}

pub(crate) fn is_voice_held(m: &Mixer, id: VoiceId) -> bool {
    m.is_held(id)
}

pub(crate) fn stop_delay(mixer: &Mixer, id: VoiceId) -> Option<f32> {
    mixer.voices[&id].stop_after
}

fn voice_stream(
    samples: Vec<i16>,
    channels: u16,
    start: usize,
    lead: usize,
    looping: bool,
) -> (VoiceStream, Arc<Controls>) {
    let controls = Arc::new(Controls::default());
    controls.set(1.0, 0.5);
    let pcm = Arc::new(PcmData {
        samples,
        rate: 100,
        channels,
        markers: vec![],
    });
    let stream = VoiceStream::new(1, pcm, controls.clone(), start, lead, looping);
    (stream, controls)
}

fn render_stream(stream: &mut VoiceStream, frames: usize, out_channels: usize, rate: u32) -> (Vec<f32>, bool) {
    let mut out = vec![0.0; frames * out_channels];
    let mut reverb_in: [Vec<f32>; paragon_core::audio::reverb::INSTANCES] = std::array::from_fn(|_| vec![0.0; frames]);
    let alive = stream.mix_block(&mut out, &mut reverb_in, out_channels, rate);
    (out, alive)
}

#[test]
fn an_event_sends_to_the_listeners_reverb_unless_its_group_is_gui_music_or_master() {
    let mut g = paragon_core::audio::reverb_groups::ReverbGroups::default();
    g.set_reverb("hall", 0.0);
    g.set_reverb_presets(&["hall".into(), "cave".into(), String::new()]);
    // No preset of its own: group 1, FMOD instance 0.
    assert_eq!(send_of("bhm100/amb/wind", "", false, &g), 0);
    // A preset a group holds: that group's instance (group 2 holds "cave" after the listener's "hall"... by name).
    assert_eq!(send_of("bhm100/amb/drip", "cave", false, &g), 1);
    // A preset no group holds falls back to the listener's.
    assert_eq!(send_of("bhm100/amb/drip", "nowhere", false, &g), 0);
    // gui, music and master are dry; so is the music's voice.
    assert_eq!(send_of("glo_gui/gui/click", "", false, &g), NO_SEND);
    assert_eq!(send_of("x/music/theme", "", false, &g), NO_SEND);
    assert_eq!(send_of("x/master/y", "", false, &g), NO_SEND);
    assert_eq!(send_of("a/b/c", "", true, &g), NO_SEND);
    // audio_cat keeps its authored sends: none of ours.
    assert_eq!(send_of("audio_cat/duck", "", false, &g), NO_SEND);
}

fn test_voice(m: &mut Mixer, category: &str) -> VoiceId {
    m.play(VoiceSpec {
        category: category.into(),
        ..test_spec()
    })
}

/// `GameModePartyPicker::Enter` (0x0076CF40) shall hold `ambient` and `vfxamb_combat` (0x0076CFD5, 0x0076D00B) as
/// the switch enters the picker, and its `Leave` (0x0076BEC0) let them go (0x0076C0B8, 0x0076C0F0) as the switch
/// leaves it, at the switch; a switch between other modes shall touch neither.
#[test]
fn the_pickers_enter_and_leave_hold_and_release_its_categories_at_the_switch() {
    let mut m = test_mixer();
    let ambient = test_voice(&mut m, "ambient");
    let combat = test_voice(&mut m, "vfxamb_combat");
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    app.insert_resource(m).add_plugins(crate::modes::ModesPlugin);
    add_mode_hooks(&mut app);
    app.update();
    let held = |app: &App| {
        let m = app.world().resource::<Mixer>();
        (m.is_held(ambient), m.is_held(combat))
    };
    assert_eq!(held(&app), (false, false));
    crate::modes::enter_for_test(app.world_mut(), GameMode::Gui);
    assert_eq!(held(&app), (false, false), "another mode's switch");
    crate::modes::enter_for_test(app.world_mut(), GameMode::PartyPicker);
    assert_eq!(held(&app), (true, true), "the picker's enter");
    crate::modes::enter_for_test(app.world_mut(), GameMode::Explore);
    assert_eq!(held(&app), (false, false), "the picker's leave");
}

/// `ForScript_PlaySound` 0x005BC7F0 sets the block's volume (0x005BC8AC) and pitch offset (0x005BC8BF) on its new
/// instance before `Start` (0x005BC8FC): each voice of the instance, not yet sounding, takes the gain on its own
/// and the offset added to its own pitch; a voice of another instance is untouched.
#[test]
fn for_script_play_sound_settings_reach_only_the_new_instances_voices_before_they_sound() {
    let mut m = test_mixer();
    let a = test_voice(&mut m, "ambient");
    let b = test_voice(&mut m, "ambient");
    let other = test_voice(&mut m, "ambient");
    m.voices.get_mut(&b).unwrap().spec.gain = 0.5;
    m.voices.get_mut(&b).unwrap().spec.pitch = 0.25;
    let params = SoundPlayParams {
        volume: Some(-6.0),
        pitch_offset: Some(0.5),
    };
    m.apply_play_params(&[a, b], &params);
    let gain = decibels_to_gain(-6.0);
    assert!(matches!(m.voices[&a].state, State::Loading(_)));
    assert_eq!((m.voices[&a].spec.gain, m.voices[&a].spec.pitch), (gain, 0.5));
    assert_eq!((m.voices[&b].spec.gain, m.voices[&b].spec.pitch), (0.5 * gain, 0.75));
    assert_eq!((m.voices[&other].spec.gain, m.voices[&other].spec.pitch), (1.0, 0.0));
}

/// A block of no flags (the null block of every caller but `PlayPhaseSound`) leaves the voices as the event made
/// them.
#[test]
fn for_script_play_sound_without_settings_leaves_the_voices_as_they_are() {
    let mut m = test_mixer();
    let a = test_voice(&mut m, "ambient");
    m.apply_play_params(&[a], &SoundPlayParams::default());
    assert_eq!((m.voices[&a].spec.gain, m.voices[&a].spec.pitch), (1.0, 0.0));
}

// SetCategoryPaused 0x005B7540, 0x005B7684: the backend's category is paused whatever the name, one the instance
// walk never reaches (footsteps is neither ambient, vfxamb_combat nor VO…, 0x005B75BB) included.
// 0x005B7684: the category itself is held (the backend's), so a voice of it begun after the pause is held too,
// until resumed.
#[test]
fn set_category_paused_0x005b7540_holds_voices_begun_after_the_pause() {
    let mut m = test_mixer();
    let earlier = test_voice(&mut m, "footsteps");
    m.set_category_paused("footsteps", true);
    assert!(m.is_held(earlier));
    let later = test_voice(&mut m, "footsteps");
    assert!(m.is_held(later));
    m.set_category_paused("footsteps", false);
    assert!(!m.is_held(earlier));
    assert!(!m.is_held(later));
}

// 0x005B75A7 ambient, 0x005B75B7 vfxamb_combat and 0x005B75BB a name with VO at its start: the instances of that
// category (0x005B763C) are paused (0x005B6670) in the same call, and resumed (0x005B6690) by the call that lets it
// go. The callers' names: the party picker's (0x0076CFD5, 0x0076D00B) and the pause's speech
// (0x005D687B..0x005D68E3).
#[test]
fn set_category_paused_0x005b7540_holds_the_walked_names_instances_at_once() {
    let mut m = test_mixer();
    let names = paragon_core::audio::categories::PARTY_PICKER_CATEGORIES
        .iter()
        .chain(paragon_core::audio::categories::PAUSE_SPEECH_CATEGORIES.iter());
    for name in names {
        let v = test_voice(&mut m, &name.to_ascii_lowercase());
        m.set_category_paused(name, true);
        assert!(m.is_held(v), "{name}: held by the call");
        m.set_category_paused(name, false);
        assert!(!m.is_held(v), "{name}: let go by the call");
    }
}

// 0x005B763C: an instance whose category is another name is not touched; the backend's category holds its children
// (vfxamb_combat under vfxambient, the project's tree), not its siblings or its parent.
#[test]
fn set_category_paused_0x005b7540_holds_the_named_category_and_its_children_only() {
    let mut m = test_mixer();
    let ambient = test_voice(&mut m, "ambient");
    let speech = test_voice(&mut m, "voambient");
    let steps = test_voice(&mut m, "footsteps");
    m.set_category_paused("ambient", true);
    assert!(m.is_held(ambient) && !m.is_held(speech) && !m.is_held(steps));
    // The project's tree (`AddCategory` 0x005C4980), as `audio_categories` has it.
    m.categories.add("vfxambient", "vfxamb_combat");
    let parent = test_voice(&mut m, "vfxambient");
    let child = test_voice(&mut m, "vfxamb_combat");
    m.set_category_paused("vfxambient", true);
    assert!(
        m.is_held(parent) && m.is_held(child),
        "the parent's pause holds its child"
    );
    m.set_category_paused("vfxambient", false);
    m.set_category_paused("vfxamb_combat", true);
    assert!(
        m.is_held(child) && !m.is_held(parent),
        "the child's pause does not hold its parent"
    );
}

// 0x005B7583: with no backend (+0x90 null; here the mixer off) nothing is paused.
#[test]
fn set_category_paused_0x005b7540_with_no_backend_does_nothing() {
    let mut m = test_mixer();
    let ambient = test_voice(&mut m, "ambient");
    m.off = true;
    m.set_category_paused("ambient", true);
    assert!(!m.is_held(ambient));
    assert!(m.paused_categories.is_empty());
}

// 0x005B7684 with false, and 0x005B6690 for the walked names: a voice held since before the call sounds again, and
// the other categories held stay held.
#[test]
fn set_category_paused_0x005b7540_resuming_lets_the_held_voices_go() {
    let mut m = test_mixer();
    let ambient = test_voice(&mut m, "ambient");
    let steps = test_voice(&mut m, "footsteps");
    m.set_category_paused("ambient", true);
    m.set_category_paused("footsteps", true);
    m.set_category_paused("ambient", false);
    assert!(!m.is_held(ambient));
    assert!(m.is_held(steps), "another category's pause stands");
    m.set_category_paused("footsteps", false);
    assert!(!m.is_held(steps));
    assert!(m.paused_categories.is_empty());
}

// OnStart 0x005B9170 pauses each category of its #pause: orders; OnStop 0x005B9250 resumes them and clears the
// list. OnStart: 0x005B917A and 0x005B918F (the duck list, none or empty: the pauses follow), 0x005B9196 and
// 0x005B91A5 (the walk's bounds, Rust's slices), 0x005B91BF (the next duck); then 0x005B91C9 and 0x005B91EE (no
// categories: return), 0x005B91FB and 0x005B921A (bounds), 0x005B9242 (the next category). OnStop: the same at
// 0x005B925A, 0x005B926F, 0x005B9276, 0x005B9285, 0x005B929F (ducks) and 0x005B92AF, 0x005B92D1, 0x005B92DB,
// 0x005B92F7, 0x005B931C (categories). The ducks' half is ducking.rs's, where a duck restarts per envelope; an
// event with no `#pause:` order has no category to walk and starts and ends with nothing paused.
#[test]
fn an_event_pauses_its_categories_as_it_starts_and_gives_them_back_as_it_ends() {
    let names = [
        "music_state",
        "#pause:movement",
        "#pause:VOambient_ss, 33,0,33,-6",
        "#pause:movement",
        "#duck:music,1,1,1,-6",
    ];
    let orders = pause_names(names.into_iter());
    assert_eq!(orders, ["movement", "VOambient_ss"], "once each, the first field");
    let mut m = test_mixer();
    let quiet = test_voice(&mut m, "voambient_ss");
    let event_voice = test_voice(&mut m, "cutscene");
    m.on_start(&[event_voice], &event_named("test/pauses", &names));
    assert!(
        m.is_held(quiet),
        "0x005B9235: SetCategoryPaused(category, true) for each"
    );
    assert!(m.paused_categories.contains("movement"));
    m.end_voice(event_voice);
    assert!(!m.is_held(quiet), "0x005B930F: resumed as the instance stops");
    assert!(m.paused_categories.is_empty());
    assert!(!m.alive(event_voice));
    // No orders: no category is walked.
    let plain = test_voice(&mut m, "cutscene");
    m.on_start(&[plain], &event_named("test/plain", &[]));
    assert!(m.paused_categories.is_empty());
    m.end_voice(plain);
    assert!(m.paused_categories.is_empty());
}

/// An event of no layers whose parameters are named `names`, in a project of its own.
pub(crate) fn event_named(path: &str, names: &[&str]) -> EventRef {
    let event = fev::Event {
        simple: true,
        name: path.rsplit('/').next().unwrap_or(path).into(),
        guid: [0; 16],
        volume: 1.0,
        pitch: 0.0,
        pitch_randomization: 0.0,
        volume_randomization: 0.0,
        priority: 0,
        max_playbacks: 1,
        unknown24: 0,
        mode: 0,
        min_distance: 1.0,
        max_distance: 10.0,
        flags2: 0,
        speakers: [1.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0],
        cone_inside: 360.0,
        cone_outside: 360.0,
        cone_outside_volume: 1.0,
        max_playbacks_behaviour: 0,
        doppler: 0.0,
        reverb_dry: 0.0,
        reverb_wet: 0.0,
        spread: 0.0,
        fade_in_ms: 0,
        fade_out_ms: 0,
        spawn_intensity: 0.0,
        spawn_intensity_randomization: 0.0,
        pan_level: 0.0,
        position_randomization: 0,
        layers: Vec::new(),
        parameters: names
            .iter()
            .map(|n| fev::Parameter {
                name: (*n).into(),
                velocity: 0.0,
                min: 0.0,
                max: 1.0,
                flags: 0,
                seek_speed: 0.0,
                unknown: [0; 2],
            })
            .collect(),
        properties: Vec::new(),
        unknown_tail: 1,
        category: "cutscene".into(),
    };
    let project = fev::Project {
        version: fev::VERSION,
        unknown: [0; 2],
        name: "test".into(),
        banks: Vec::new(),
        categories: fev::Category {
            name: "master".into(),
            volume: 1.0,
            pitch: 0.0,
            unknown: [0; 2],
            children: Vec::new(),
        },
        groups: Vec::new(),
        templates: Vec::new(),
        definitions: Vec::new(),
        reverbs: Vec::new(),
        trailer: Vec::new(),
    };
    EventRef {
        fev: Arc::new(paragon_data::sound_files::Project {
            project,
            events: vec![paragon_data::sound_files::ProjectEvent {
                path: path.into(),
                event,
            }],
        }),
        index: 0,
        asked: path.into(),
        line: None,
        source: None,
    }
}

// OnStart 0x005B9170, 0x005B917A..0x005B91BF: every `#duck:` order of the instance starts as it does
// (SoundDuck::OnStart 0x005B6240), its ducks run while it sounds, the first voice standing for the instance.
#[test]
fn on_start_0x005b9170_starts_the_events_ducks() {
    let mut m = test_mixer();
    let event = event_named(
        "x/vo/1_m",
        &["#duck:music,500,0,2000,-6", "#duck:ambient,500,0,2000,-3"],
    );
    let (a, b) = (
        test_voice(&mut m, "voconversation"),
        test_voice(&mut m, "voconversation"),
    );
    m.on_start(&[a, b], &event);
    let running: Vec<VoiceId> = m.ducking_events().iter().map(|(v, _)| *v).collect();
    assert_eq!(running, [a]);
    assert_eq!(
        m.ducking_events()[0].1.event().parameters.len(),
        2,
        "both orders, the event's own"
    );
}

// 0x005B91C1..0x005B9242: each category of the event's `#pause:` orders is paused (SetCategoryPaused(name, true)).
#[test]
fn on_start_0x005b9170_pauses_each_category_its_orders_name() {
    let mut m = test_mixer();
    let event = event_named("x/cs/score", &["#pause:movement", "volume", "#pause:VOambient,1,2"]);
    let steps = test_voice(&mut m, "movement");
    let speech = test_voice(&mut m, "voambient");
    let other = test_voice(&mut m, "footsteps");
    let v = test_voice(&mut m, "cutscene");
    m.on_start(&[v], &event);
    assert!(m.is_held(steps) && m.is_held(speech));
    assert!(!m.is_held(other), "a category no order names plays on");
}

// The list at +0x8C holds each name once (ParseEventParameters' FindOrAppend), so OnStart pauses a twice-named
// category once, and OnStop gives it back once.
#[test]
fn on_start_0x005b9170_pauses_a_category_named_twice_once() {
    let event = event_named("x/cs/score", &["#pause:movement", "#pause:movement,1"]);
    assert_eq!(pause_orders(&event), ["movement"]);
    let mut m = test_mixer();
    let v = test_voice(&mut m, "cutscene");
    m.on_start(&[v], &event);
    m.end_voice(v);
    assert!(m.paused_categories.is_empty());
}

// 0x005B918F and 0x005B91EE: an event with no orders walks two empty lists: no duck started, no category paused.
#[test]
fn on_start_0x005b9170_with_no_orders_changes_nothing() {
    let mut m = test_mixer();
    let event = event_named("glo_gui/gui/click", &["volume", "#music:"]);
    let v = test_voice(&mut m, "gui");
    m.on_start(&[v], &event);
    assert!(m.ducking_events().is_empty());
    assert!(m.paused_categories.is_empty());
}

// SoundEventInstance::Start 0x005BACD2..0x005BAD02: OnStart (the ducks, the pauses), then a non-empty track to
// PlayTrack, whoever started the event and with no voice sounding (an event out of earshot, a cut's switch event of
// no sound).
#[test]
fn a_start_runs_its_pauses_and_hands_its_track_with_or_without_a_voice() {
    let mut m = test_mixer();
    let switch = event_named("music/cutscene/switch", &["#pause:movement", "#music:stinger,1,500"]);
    m.on_start(&[], &switch);
    let orders = m.take_music_orders();
    assert_eq!(orders.len(), 1);
    assert_eq!((orders[0].track.as_str(), orders[0].return_to_main), ("stinger", true));
    assert!(m.take_music_orders().is_empty(), "each start hands its track once");
    let v = test_voice(&mut m, "cutscene");
    m.on_start(&[v], &switch);
    assert!(
        m.paused_categories.contains("movement"),
        "OnStart's pauses (0x005BACD2)"
    );
    assert_eq!(m.take_music_orders().len(), 1);
    // No order, or an empty track (0x005BACDE): nothing handed.
    let plain = event_named("glo_gui/gui/click", &["#music:", "volume"]);
    m.on_start(&[], &plain);
    assert!(m.take_music_orders().is_empty());
}

// ForScript_StopSound 0x005BA100: every voice of the event's instances, whoever started them, is stopped by its own
// fade (`Stop(false)`, PUSH 0x0 at 0x005BA1D7), not at once; another event's voice and a voice of no event play on.
#[test]
fn stop_sound_fades_every_voice_of_the_event_and_no_other() {
    /// Fixture: the voices' own fade-out, seconds.
    const FADE: f32 = 0.5;
    let mut m = test_mixer();
    let event = event_named("glo_gui/gui/click", &[]);
    let other = event_named("glo_gui/gui/hover", &[]);
    let (a, b) = (test_voice(&mut m, "gui"), test_voice(&mut m, "gui"));
    m.on_start(&[a], &event);
    m.on_start(&[b], &event);
    let c = test_voice(&mut m, "gui");
    m.on_start(&[c], &other);
    let bare = test_voice(&mut m, "gui");
    for id in [a, b, c, bare] {
        m.voices.get_mut(&id).unwrap().spec.fade_out = FADE;
    }
    m.stop_sound("glo_gui/gui/click");
    assert_eq!(m.voices[&a].stop_after, Some(FADE), "by its fade, not at once");
    assert_eq!(m.voices[&b].stop_after, Some(FADE), "every instance, not the first");
    assert_eq!(m.voices[&c].stop_after, None);
    assert_eq!(m.voices[&bare].stop_after, None);
    m.stop_sound("GLO_GUI/gui/hover");
    assert_eq!(m.voices[&c].stop_after, None, "another case stops nothing (0x005BA1B0)");
}

// 0x005BA19B: the name compared is the instance's GetEventPath (0x005B6860), the path as it was asked, not the
// bank's path: the asked string stops it, the bank's spelling does not.
#[test]
fn stop_sound_compares_the_name_the_event_was_asked_by() {
    let mut m = test_mixer();
    let mut event = event_named("glo_gui/gui/click", &[]);
    event.asked = "GLO_GUI/Gui/click".into();
    let v = test_voice(&mut m, "gui");
    m.on_start(&[v], &event);
    m.stop_sound("glo_gui/gui/click");
    assert!(
        m.voices[&v].stop_after.is_none(),
        "the bank's spelling is not the instance's name"
    );
    m.stop_sound("GLO_GUI/Gui/click");
    assert!(m.voices[&v].stop_after.is_some());
}

// Resolve 0x005BA530's fallback: a line played through a template first stops every instance named as the asked
// path (StopByPath 0x005BA100), and its own voices go by GetEventPath 0x005B6860, the template's folder as loaded
// and the line's name; another line's instance plays on.
#[test]
fn a_template_line_stops_the_asked_paths_instances_and_goes_by_its_own_name() {
    let mut m = test_mixer();
    let mut line = event_named("bank/VO/VOconversation", &[]);
    line.asked = "bank/vo/1_m".into();
    line.line = Some(paragon_core::audio::sound_manager::TemplateLine {
        template: "bank/vo/VOconversation".into(),
        index: 0,
        line: "1_m".into(),
    });
    let earlier = test_voice(&mut m, "voconversation");
    m.on_start(&[earlier], &line);
    assert_eq!(m.instances[&earlier].path, "bank/vo/1_m");
    let other = test_voice(&mut m, "voconversation");
    m.on_start(&[other], &event_named("bank/vo/2_m", &[]));
    let now = test_voice(&mut m, "voconversation");
    m.on_start(&[now], &line);
    assert!(m.voices[&earlier].stop_after.is_some(), "the line's earlier instance");
    assert!(m.voices[&now].stop_after.is_none(), "not the one starting");
    assert!(m.voices[&other].stop_after.is_none(), "another line's");
    // The line asked by its own path, `VO` and all, is not the template instance's name: nothing stops.
    line.asked = "bank/VO/1_m".into();
    let again = test_voice(&mut m, "voconversation");
    m.on_start(&[again], &line);
    assert!(m.voices[&now].stop_after.is_none());
}

// SoundEventInstance::OnStart 0x005B9170: every instance's start walks its ducks (0x005B917A..0x005B91BF,
// SoundDuck::OnStart) and then its pauses, whoever started it; OnStop 0x005B9250 lets the ducks go on to hold and
// release. So an event's `#duck:` orders run while its first voice sounds, from any start, and an event with none
// has nothing to run.
#[test]
fn every_event_started_runs_its_ducks_while_its_voice_sounds() {
    let mut m = test_mixer();
    let ducks = event_named(
        "arl100cs_sunset/score",
        &["#duck:music,1000,0,1000,-60", "#pause:movement"],
    );
    let plain = event_named("glo_gui/gui/click", &["music_state"]);
    let a = test_voice(&mut m, "cutscene");
    let b = test_voice(&mut m, "cutscene");
    m.on_start(&[a, b], &ducks);
    let c = test_voice(&mut m, "gui");
    m.on_start(&[c], &plain);
    let running: Vec<VoiceId> = m.ducking_events().iter().map(|(v, _)| *v).collect();
    assert_eq!(
        running,
        [a],
        "the first voice stands for the instance; an event with no order adds none"
    );
    assert!(
        m.paused_categories.contains("movement"),
        "the pauses follow the ducks (0x005B91C9)"
    );
    m.end_voice(a);
    assert!(
        m.ducking_events().is_empty(),
        "the voice ended: its ducks are let go to release"
    );
    assert!(m.paused_categories.is_empty());
    // Nothing started: no instance, no ducks.
    m.on_start(&[], &ducks);
    assert!(m.ducking_events().is_empty());
}

// TestOcclusion 0x005B72E8: a dormant layer that has not started has no event and is skipped; a loading or live
// spatial voice is visited so newly started spatial voices receive their initial occlusion on frame 1 before playback
// begins (preventing a 1-frame un-occluded pop).
#[test]
fn only_a_sounding_spatial_voice_is_visited_by_the_occlusion_pass() {
    let mut m = test_mixer();
    let id = test_voice(&mut m, "vfx");
    m.voices.get_mut(&id).unwrap().spec.spatial = Some(spatial(Vec3::ZERO));
    m.voices.get_mut(&id).unwrap().state = State::Dormant;
    m.on_start(&[id], &event_named("test/dormant", &[]));
    let mut seen = 0;
    m.each_spatial(&Volumes::default(), |_, _, _| seen += 1);
    assert_eq!(seen, 0, "dormant layer: no event to test (0x005B72E8)");

    let loading_id = test_voice(&mut m, "vfx");
    m.voices.get_mut(&loading_id).unwrap().spec.spatial = Some(spatial(Vec3::ZERO));
    m.on_start(&[loading_id], &event_named("test/loading", &[]));
    m.each_spatial(&Volumes::default(), |_, _, gain| {
        seen += 1;
        assert_eq!(gain, 1.0, "loading voice is tested on frame 1");
    });
    assert_eq!(seen, 1);

    let live = State::Live(Live {
        fade: 0.5,
        rate: 1.0,
        ..sounding(World::new().spawn_empty().id(), 4.0)
    });
    m.voices.get_mut(&id).unwrap().state = live;
    seen = 0;
    let mut gains_seen = Vec::new();
    m.each_spatial(&Volumes::default(), |_, _, gain| {
        seen += 1;
        gains_seen.push(gain);
    });
    assert_eq!(seen, 2);
    assert_eq!(gains_seen, [0.5, 1.0]);
}

#[test]
fn occlusion_follows_the_instance_when_a_dormant_layer_takes_over() {
    let mut m = test_mixer();
    let a = test_voice(&mut m, "vfx");
    let b = test_voice(&mut m, "vfx");
    for id in [a, b] {
        m.voices.get_mut(&id).unwrap().spec.spatial = Some(spatial(Vec3::Y));
    }
    m.voices.get_mut(&a).unwrap().state = State::Dormant;
    m.on_start(&[a, b], &event_named("test/layers", &[]));
    let mut visits = 0;
    m.each_spatial(&Volumes::default(), |_, state, _| {
        visits += 1;
        assert!(state.take_start());
        state.store(0.8);
    });
    m.voices.get_mut(&b).unwrap().state = State::Dormant;
    m.voices.get_mut(&a).unwrap().state = State::Live(sounding(Entity::PLACEHOLDER, 5.0));
    m.each_spatial(&Volumes::default(), |_, state, _| {
        visits += 1;
        assert!(!state.take_start());
        assert_eq!(state.applied(), 0.8);
    });
    assert_eq!(visits, 2);
}

// SoundEventInstance::Start 0x005BAC80: 0x005BACB7 and 0x005BAD27: an event that does not load starts nothing;
// 0x005BACDE and 0x005BACEC: a music order of the event goes to the music controller (gamesound.rs's `#music:`
// orders, which `PlayTrack` refuses without a theme); 0x005BAE2A: this mixer's play always takes the voice;
// 0x005BAE5C and 0x005BAE90 (the category's count of instances), 0x005BAEBD (the length of the event) and
// 0x005BAEEC (the result) have no part in what is heard here.
#[test]
fn a_voice_event_that_does_not_exist_starts_nothing() {
    let mut m = test_mixer();
    let l = Listener::default();
    let event = m.bank.event("none/VO/1_m");
    assert!(crate::audio::creature_sound::start_voice(&mut m, &l, event.as_ref(), Vec3::ZERO, "").is_none());
    m.off = true;
    assert!(crate::audio::creature_sound::start_voice(&mut m, &l, event.as_ref(), Vec3::ZERO, "").is_none());
}

/// SoundEventInstance::SetReverbPresetName (0x005B69A0) replaces only the receiver's preset.
#[test]
fn reverb_preset_changes_are_local_to_one_instance() {
    let mut m = test_mixer();
    let voice = test_voice(&mut m, "voconversation");
    let other = test_voice(&mut m, "voconversation");
    m.set_reverb_preset_name(other, "hall");
    for preset in ["cave", "hall", ""] {
        m.set_reverb_preset_name(voice, preset);
        assert_eq!(m.voices[&voice].spec.reverb_preset, preset);
        assert_eq!(m.voices[&other].spec.reverb_preset, "hall");
    }
}

// 0x005B69C3: the name goes to the content (slot +0x8C, its +0x70), the preset its reverb send is chosen by
// (ApplyReverbInstance 0x005C1B40, core's reverb_send): after the call the send is the group holding the new
// name's.
#[test]
fn set_reverb_preset_name_0x005b69a0_the_send_follows_the_new_name() {
    let mut g = ReverbGroups::default();
    g.set_reverb_presets(&["hall".into(), "cave".into(), String::new()]);
    let mut m = test_mixer();
    let v = test_voice(&mut m, "ambient");
    m.voices.get_mut(&v).unwrap().spec.reverb_path = "bhm100/amb/drip".into();
    let send = |m: &Mixer| {
        let s = &m.voices[&v].spec;
        reverb_send(
            &s.reverb_path,
            &s.reverb_preset,
            reverb_dry(&s.reverb_path, s.music),
            &g,
        )
    };
    m.set_reverb_preset_name(v, "cave");
    assert_eq!(send(&m), ReverbSend::Instance(1), "group 2 holds cave");
    m.set_reverb_preset_name(v, "");
    assert_eq!(send(&m), ReverbSend::Instance(0), "no preset of its own: group 1");
}

/// An app that runs the mixer's frame over `m`, as the game does.
fn driven(m: Mixer) -> App {
    let mut app = App::new();
    app.init_resource::<Time<crate::frame::Frame>>()
        .init_resource::<Listener>()
        .init_resource::<Volumes>()
        .insert_resource(m)
        .add_systems(Update, drive);
    app
}

// SoundEventInstance::IsPlaying 0x005B6560..0x005B6564, 0x005B6570: an instance with no content (+0x70 null)
// answers false and asks nothing. Here the instance without content is an id that holds no voice of the mixer.
#[test]
fn an_instance_with_no_content_is_not_playing() {
    let mut m = test_mixer();
    assert!(!m.alive(0), "nothing was started");
    // A start that takes no voice (sound off) gives its instance no content.
    m.off = true;
    let silent = test_voice(&mut m, "vfx");
    assert!(!m.alive(silent), "0x005B6570: XOR AL, AL");
    m.off = false;
    let started = test_voice(&mut m, "vfx");
    assert!(!m.alive(silent), "another instance's content is not its own");
    assert!(!m.alive(started + 1), "an id not given yet");
}

// SoundEventInstance::IsPlaying 0x005B6566..0x005B656E: an instance with content answers what its content's slot
// +0x10 says, unchanged: true while its event plays, false once it has ended; each instance for its own content
// alone. The event here ends as the mixer's frame finds its wave does not load (the bank is not there).
#[test]
fn an_instance_with_content_plays_until_its_event_ends() {
    let mut m = test_mixer();
    let id = test_voice(&mut m, "vfx");
    assert!(m.alive(id), "started: the event plays");
    let mut app = driven(m);
    for _ in 0..5000 {
        app.update();
        if !app.world().resource::<Mixer>().alive(id) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert!(
        !app.world().resource::<Mixer>().alive(id),
        "ended: the event no longer plays"
    );
    let other = test_voice(&mut app.world_mut().resource_mut::<Mixer>(), "vfx");
    let m = app.world().resource::<Mixer>();
    assert!(m.alive(other), "each instance answers for its own event");
    assert!(!m.alive(id), "and the ended one stays ended");
}

// GetChannelGroupPositionMs 0x005BF2C0 for this mixer's one-channel group; none before the voice sounds (no
// channel).
#[test]
fn a_voice_answers_its_position_in_ms_wrapped_in_its_wave() {
    let mut m = test_mixer();
    let id = test_voice(&mut m, "music");
    assert_eq!(m.position_ms(id), None);
    let live = |age| {
        State::Live(Live {
            start: 1.0,
            age,
            rate: 1.0,
            ..sounding(World::new().spawn_empty().id(), 4.0)
        })
    };
    m.voices.get_mut(&id).unwrap().state = live(0.5);
    assert_eq!(m.position_ms(id), Some(1500));
    m.voices.get_mut(&id).unwrap().state = live(3.5);
    assert_eq!(m.position_ms(id), Some(500), "wrapped");
}

// SoundManager::Update 0x005BD970: out of a conversation or cutscene a widened sound goes back to the scale 1.
#[test]
fn a_widened_sound_goes_back_to_its_own_reach_after_the_conversation() {
    let mut m = test_mixer();
    let id = test_voice(&mut m, "vfx");
    m.voices.get_mut(&id).unwrap().spec.spatial = Some(Spatial {
        scale: 1.8,
        ..spatial(Vec3::ZERO)
    });
    let reach = |m: &Mixer| m.voices[&id].spec.spatial.as_ref().unwrap().reach();
    m.mode = GameMode::Dialog;
    m.restore_scales();
    assert!((reach(&m) - 18.0).abs() < 1e-5);
    m.mode = GameMode::Explore;
    m.restore_scales();
    assert_eq!(reach(&m), 10.0);
}

/// A voice of `category` that sounds, its entity made in the app's own world, with `seconds` of wave left to play.
fn sounding_in(app: &mut App, category: &str, seconds: f32) -> VoiceId {
    let entity = app.world_mut().spawn_empty().id();
    let mut m = app.world_mut().resource_mut::<Mixer>();
    let id = test_voice(&mut m, category);
    m.voices.get_mut(&id).unwrap().state = State::Live(sounding(entity, seconds));
    id
}

/// The gains the frame gave a sounding voice's front pair.
fn gains(app: &App, id: VoiceId) -> [f32; 2] {
    let [l, r, ..] = live(app.world().resource::<Mixer>(), id).controls.get();
    [l, r]
}

/// Exercise the real mixer with only the wave decoder and audio device replaced.
pub(crate) fn front_gains_for_voice(mixer: Mixer, id: VoiceId) -> [f32; 2] {
    let mut app = driven(mixer);
    let entity = app.world_mut().spawn_empty().id();
    app.world_mut()
        .resource_mut::<Mixer>()
        .voices
        .get_mut(&id)
        .unwrap()
        .state = State::Live(sounding(entity, 60.0));
    app.update();
    gains(&app, id)
}

#[test]
fn shipped_channel_budgets_and_event_priority_reach_the_mixer() {
    let (Some(game), Some(install)) = (crate::test_support::game(), crate::test_support::install()) else {
        return;
    };
    let settings = read_sound_settings(&install);
    assert_eq!(
        (settings.real_channels, settings.virtual_channels),
        (Some(64), Some(384))
    );
    let mut m = test_mixer();
    m.bank = Arc::new(SoundBank::new(&game));
    let event = m.bank.event("glo_fly_plc/placeables/ballista/ballista_use").unwrap();
    let voices = m.play_fev(&event, &[], EventOwner::Manager, false, |_, _| test_spec());
    assert_eq!(voices.len(), 2);
    for id in voices {
        assert_eq!(m.voices[&id].spec.priority, 141);
    }
}

#[test]
fn a_virtual_channel_advances_and_returns_when_a_louder_one_falls_silent() {
    let mut app = driven(test_mixer());
    app.world_mut().resource_mut::<Mixer>().settings.real_channels = Some(64);
    app.world_mut()
        .resource_mut::<Time<crate::frame::Frame>>()
        .advance_by(Duration::from_millis(100));
    let quiet = sounding_in(&mut app, "ambient", 10.0);
    app.world_mut()
        .resource_mut::<Mixer>()
        .ducks
        .insert("ambient".into(), 0.25);
    let loud = (0..64).map(|_| sounding_in(&mut app, "vfx", 10.0)).collect::<Vec<_>>();
    app.update();
    assert_eq!(gains(&app, quiet), [0.0; 2]);
    assert!(loud.iter().all(|&id| gains(&app, id) == [1.0; 2]));
    assert_eq!(app.world().resource::<Mixer>().position_ms(quiet), Some(100));
    app.world_mut().resource_mut::<Mixer>().set_volume(loud[0], 0.0);
    app.update();
    assert_eq!(gains(&app, loud[0]), [0.0; 2]);
    assert_eq!(gains(&app, quiet), [0.25; 2]);
    assert_eq!(app.world().resource::<Mixer>().position_ms(quiet), Some(200));
}

#[test]
fn exceeding_the_total_channel_budget_steals_the_quietest_of_the_lowest_priority() {
    let mut app = driven(test_mixer());
    app.world_mut().resource_mut::<Mixer>().settings.virtual_channels = Some(384);
    let lost = sounding_in(&mut app, "ambient", 10.0);
    let kept = sounding_in(&mut app, "ambient", 10.0);
    let speech = sounding_in(&mut app, "voconversation", 10.0);
    for _ in 0..382 {
        sounding_in(&mut app, "vfx", 10.0);
    }
    let mut m = app.world_mut().resource_mut::<Mixer>();
    for id in [lost, kept] {
        m.voices.get_mut(&id).unwrap().spec.priority = 230;
    }
    m.set_volume(lost, 0.75);
    m.set_volume(speech, 0.25);
    app.update();
    let m = app.world().resource::<Mixer>();
    assert!(!m.alive(lost));
    assert!(m.alive(kept) && m.alive(speech));
    assert_eq!(m.voices.len(), 384);
}

#[test]
fn a_virtual_decoder_skips_samples_at_pitch_and_resumes_at_its_current_frame() {
    let mut samples = vec![0; 512];
    samples.push(i16::MAX / 2);
    let (mut stream, controls) = voice_stream(samples, 1, 0, 0, false);
    controls.set_modulation(super::timeline::Modulation {
        speed: 2.0,
        ..default()
    });
    controls.set_virtual(true);
    let (out, alive) = render_stream(&mut stream, 256, 2, 100);
    assert!(alive);
    assert!(out.iter().all(|&s| s == 0.0));
    assert_eq!(stream.frame, 512);
    controls.set(1.0, 1.0);
    controls.set_virtual(false);
    let (out, alive) = render_stream(&mut stream, 2, 2, 100);
    assert!(!alive);
    assert!(out[0] > 0.0 && out[1] > 0.0);
    assert_eq!(out[2], 0.0);
    assert_eq!(out[3], 0.0);
}

/// FMOD Ex 4.24.24 measured at a right-hand emitter. Use the shipped
/// glo_fly_fs/humanoid/large/dirt pan and speaker levels with a unit-gain fixture.
#[test]
fn dirt_footstep_folds_its_centre_after_applying_the_events_3d_pan() {
    let mut mixer = test_mixer();
    let mut event = loop_event("fixture/loop");
    let design = &mut Arc::make_mut(&mut event.fev).events[0].event;
    design.mode = paragon_core::audio::event::MODE_3D;
    design.speakers = [0.708761, 0.708761, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0];
    design.pan_level = 0.7;
    mixer.bank.cache_test_project("fixture", event.fev);
    let ids = crate::audio::creature_sound::start_event(
        &mut mixer,
        &Listener::default(),
        crate::audio::creature_sound::StartEvent {
            path: "fixture/loop",
            at: Vec3::X,
            attenuated: true,
            keep: true,
            owner: EventOwner::Caller,
            cutscene_scale: false,
            values: &[],
            what: "footstep",
        },
    );
    let [left, right] = front_gains_for_voice(mixer, ids[0]);
    assert!(
        (left - 0.300351).abs() < 1e-5 && (right - 0.936958).abs() < 1e-5,
        "{left} {right}"
    );
}

#[test]
fn shipped_pan_follows_listener_distance() {
    let Some(game) = crate::test_support::game() else {
        return;
    };
    let mut mixer = test_mixer();
    mixer.bank = Arc::new(SoundBank::new(&game));
    // Both curves reach their full 3D pan at 2.5 m (0.3125 of 8 m and 0.125 of 20 m).
    for (path, base) in [
        ("global_amb_glo/fire_emitter/sfx_ext_torch_lp", 1.0),
        ("glo_fly_mv/stone_golem/smll_move", 0.7),
    ] {
        let mut listener = Listener {
            placed: true,
            ..default()
        };
        let at = Vec3::X * 1.25;
        let id = crate::audio::creature_sound::start_event(
            &mut mixer,
            &listener,
            crate::audio::creature_sound::StartEvent {
                path,
                at,
                attenuated: true,
                keep: true,
                owner: EventOwner::Caller,
                cutscene_scale: false,
                values: &[],
                what: "test",
            },
        )[0];
        mixer.voices.get_mut(&id).unwrap().state = State::Live(sounding(Entity::PLACEHOLDER, 5.0));

        // Both shipped pan envelopes author `curve = 0x1` (FMOD smoothstep Bezier `3t^2 - 2t^3`):
        // at t = 0.5 -> 0.5, at t = 1.0 -> 1.0, at t = 0.25 -> 0.15625.
        for (distance, factor) in [(1.25, 0.5), (2.5, 1.0), (0.625, 0.15625)] {
            listener.at = at - Vec3::X * distance;
            mixer.step_events(0.016, &listener, &mut Vec::new());
            let entry = &mixer.voices[&id];
            entry.mix(1.0, 0.0, &listener, None);
            let [left, right, ..] = live(&mixer, id).controls.get();
            let pan = voice::Pan {
                level: base * factor,
                ..entry.spec.pan
            };
            let source = entry.spec.spatial.as_ref().unwrap();
            let ([l, r, ..], ..) = spatial_gains(&listener, source, voice::SpeakerMode::Stereo, pan);
            assert!(
                (left - l).abs() < 1e-5 && (right - r).abs() < 1e-5,
                "{path} at {distance} m: got {left} {right}, expected {l} {r}"
            );
        }
    }
}

#[test]
fn inverse_attenuation_holds_at_max_distance_for_both_mixing_and_occlusion() {
    let s = Spatial {
        custom_rolloff: false,
        ..spatial(Vec3::Y * 30.0)
    };
    let listener = Listener::default();
    let ([l, r, ..], ..) = spatial_gains(&listener, &s, voice::SpeakerMode::Stereo, Default::default());
    assert_eq!(l, r);
    assert!((l.hypot(r) - 0.1).abs() < 1e-6);
    assert_eq!(audibility(&s, &listener, 1.0, 0.0), 0.1);
}

// SoundManager::Update 0x005BD8BB..0x005BD8C8: the manager's mode (+0x5C) is the one each call is given, whatever
// it was.
#[test]
fn update_0x005bd880_takes_the_mode_each_frame_gives() {
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    app.insert_resource(test_mixer())
        .init_resource::<Listener>()
        .add_systems(Update, track_mode);
    for mode in [GameMode::Dialog, GameMode::Cutscene, GameMode::Explore] {
        crate::scripting::rules::rules_mut(app.world_mut())
            .game_mode_controller_mut()
            .set_mode_for_test(mode);
        app.update();
        assert_eq!(app.world().resource::<Mixer>().mode, mode);
    }
}

// SoundManager::Update 0x005BD8DE: the ducks are updated before the instances are walked, so a duck that stands as
// the call begins is in the volume the walk applies in that same call (0x005BDBF2).
#[test]
fn update_0x005bd880_the_frames_ducks_reach_the_instances_it_walks() {
    let mut app = driven(test_mixer());
    let ducked = sounding_in(&mut app, "vfx", 60.0);
    let other = sounding_in(&mut app, "ambient", 60.0);
    app.world_mut().resource_mut::<Mixer>().ducks.insert("vfx".into(), 0.25);
    app.update();
    assert_eq!(gains(&app, ducked), [0.25, 0.25]);
    assert_eq!(
        gains(&app, other),
        [1.0, 1.0],
        "another category's instance is not ducked"
    );
}

// SoundManager::Update 0x005BDBF2: a playing instance has its volume applied again each call (ApplyVolumeAndPitch
// 0x005C3D10: its category's volume times its own), so a change to either is heard from the next call.
#[test]
fn update_0x005bd880_applies_a_playing_instances_volume_again_each_frame() {
    let mut app = driven(test_mixer());
    let id = sounding_in(&mut app, "vfx", 60.0);
    app.update();
    assert_eq!(gains(&app, id), [1.0, 1.0]);
    let mut m = app.world_mut().resource_mut::<Mixer>();
    m.voices.get_mut(&id).unwrap().spec.gain = 0.5;
    m.ducks.insert("vfx".into(), 0.5);
    app.update();
    assert_eq!(gains(&app, id), [0.25, 0.25], "its own volume times its category's");
    app.world_mut().resource_mut::<Mixer>().ducks.clear();
    app.update();
    assert_eq!(gains(&app, id), [0.5, 0.5]);
}

// SoundManager::Update 0x005BD8EE..0x005BDBC1: the count is zeroed and raised by one per playing instance of
// VOambient, VOambient_ss or CRambient_ss: an event of two sounds is one instance, an instance of another category
// is none.
#[test]
fn update_0x005bd880_recounts_the_ambient_vo_by_instance() {
    let mut app = driven(test_mixer());
    let (a, b) = (
        sounding_in(&mut app, voice::AMBIENT_VO[0], 60.0),
        sounding_in(&mut app, voice::AMBIENT_VO[0], 60.0),
    );
    sounding_in(&mut app, voice::AMBIENT_VO[1], 60.0);
    sounding_in(&mut app, "voconversation", 60.0);
    // Its wave is over: the walk finds it no longer playing.
    let ended = sounding_in(&mut app, voice::AMBIENT_VO[2], 0.0);
    let mut m = app.world_mut().resource_mut::<Mixer>();
    m.on_start(&[a, b], &event_named("ss_test/VO/1_m", &[]));
    let loading = test_voice(&mut m, voice::AMBIENT_VO[2]);
    m.voices.get_mut(&loading).unwrap().state =
        State::Loading(AsyncComputeTaskPool::get().spawn(std::future::pending()));
    m.ambient_vo = 9;
    app.update();
    let m = app.world().resource::<Mixer>();
    assert!(!m.alive(ended));
    assert!(m.is_loading(loading));
    assert_eq!(m.ambient_vo, 2, "only the two playing ambient instances count");
}

// SoundManager::Update 0x005BD9E4..0x005BDA0C: an instance found no longer playing gets OnStop (0x005B9250): the
// categories it paused are resumed and its ducks are let go; one that still plays keeps its pauses.
#[test]
fn update_0x005bd880_an_instance_that_stopped_playing_gets_on_stop() {
    let mut app = driven(test_mixer());
    let ending = sounding_in(&mut app, "cutscene", 0.0);
    let playing = sounding_in(&mut app, "cutscene", 60.0);
    let mut m = app.world_mut().resource_mut::<Mixer>();
    m.on_start(
        &[ending],
        &event_named("test/ending", &["#pause:movement", "#duck:music,1,1,1,-6"]),
    );
    m.on_start(&[playing], &event_named("test/playing", &["#pause:ambient"]));
    assert_eq!(m.ducking_events().len(), 1);
    app.update();
    let m = app.world().resource::<Mixer>();
    assert!(!m.alive(ending));
    assert!(!m.category_held("movement"), "0x005B930F: resumed by OnStop");
    assert!(m.ducking_events().is_empty(), "its ducks are told the instance stopped");
    assert!(m.alive(playing));
    assert!(m.category_held("ambient"), "a playing instance gets no OnStop");
}

// SoundManager::Update 0x005BD8CB: without a backend (+0x90 null; here the mixer off) no instance is walked and the
// ambient VO count is left as it was.
#[test]
fn update_0x005bd880_without_a_backend_walks_nothing() {
    let mut m = test_mixer();
    m.off = true;
    m.ambient_vo = 2;
    let mut app = driven(m);
    app.update();
    assert_eq!(app.world().resource::<Mixer>().ambient_vo, 2);
}

// A paused voice sounds nothing and keeps its place.
#[test]
fn a_paused_clip_plays_silence_and_does_not_move_on() {
    let (mut stream, controls) = voice_stream(vec![i16::MAX; 8], 1, 0, 0, false);
    controls.set_paused(true);
    let (out, alive) = render_stream(&mut stream, 3, 2, 100);
    assert!(alive);
    assert!(out.iter().all(|s| *s == 0.0));
    assert_eq!(stream.frame, 0);
}

#[test]
fn a_mono_clip_plays_to_both_sides_by_their_gains_and_ends() {
    let (mut stream, _) = voice_stream(vec![i16::MAX, i16::MAX], 1, 0, 0, false);
    let (out, alive) = render_stream(&mut stream, 3, 2, 100);
    assert!(!alive);
    assert!((out[0] - 1.0).abs() < 1e-3 && (out[1] - 0.5).abs() < 1e-3);
    assert_eq!(&out[4..], &[0.0, 0.0]);
}

/// `CContentRenderer_FMOD::Init` (0x005C54B0)'s speaker mode carried out: a stereo wave on a 5.1 voice plays six
/// channels, each speaker its side of the wave (the centre and the LFE the mean) times its gain; on stereo, two.
#[test]
fn a_clip_plays_its_layouts_channels_each_speaker_its_side_by_its_gain() {
    let controls = Arc::new(Controls::new(voice::SpeakerMode::Surround51));
    controls.set_speakers([0.5, 0.5, 0.5, 0.0, 0.25, 0.25, 0.0, 0.0]);
    let pcm = Arc::new(PcmData {
        samples: vec![i16::MAX, 0],
        rate: 100,
        channels: 2,
        markers: vec![],
    });
    let mut stream = VoiceStream::new(1, pcm, controls, 0, 0, false);
    let (out, alive) = render_stream(&mut stream, 2, 6, 100);
    assert!(!alive);
    let want = [0.5, 0.0, 0.25, 0.0, 0.25, 0.0];
    assert!(out[..6].iter().zip(want).all(|(o, w)| (o - w).abs() < 1e-3), "{out:?}");
}

#[test]
fn reverb_send_is_unpanned_mono_invariant_across_speaker_layouts() {
    use voice::SpeakerMode::{Stereo, Surround51, Surround71};
    let listener = Listener::default();
    let source = spatial(Vec3::new(3.0, 4.0, 0.0));
    let ([left, right, ..], wet, distance) = spatial_gains(&listener, &source, Stereo, Default::default());
    assert_eq!(distance, 5.0);
    assert!(right > left && left > 0.0);
    assert!(
        (left.hypot(right) - wet).abs() < 1e-5,
        "unpanned mono wet equals total 3-D attenuation"
    );
    for speakers in [Surround51, Surround71] {
        let (_, send, _) = spatial_gains(&listener, &source, speakers, Default::default());
        assert_eq!(send, wet);
    }
}

/// A spatial voice on a 5.1 voice is given its speakers' gains: one ahead is the centre's, the LFE silent.
#[test]
fn a_surround_voice_ahead_is_the_centres() {
    let mut app = driven(test_mixer());
    app.world_mut().resource_mut::<Listener>().placed = true;
    let id = app.world_mut().resource_mut::<Mixer>().play(VoiceSpec {
        spatial: Some(spatial(Vec3::new(0.0, 5.0, 0.0))),
        ..test_spec()
    });
    let entity = app.world_mut().spawn_empty().id();
    app.world_mut()
        .resource_mut::<Mixer>()
        .voices
        .get_mut(&id)
        .unwrap()
        .state = State::Live(Live {
        controls: Arc::new(Controls::new(voice::SpeakerMode::Surround51)),
        ..sounding(entity, 5.0)
    });
    app.update();
    let g = live(app.world().resource::<Mixer>(), id).controls.get();
    let loudest = (0..6).max_by(|&a, &b| g[a].total_cmp(&g[b]));
    assert_eq!((loudest, g[3]), (Some(2), 0.0), "{g:?}");
}

#[test]
fn a_clip_starts_where_asked_after_its_lead_and_a_loop_wraps() {
    let (mut stream, _) = voice_stream(vec![0, 0, i16::MAX, i16::MAX], 2, 1, 2, true);
    let (out, alive) = render_stream(&mut stream, 5, 2, 100);
    assert!(alive);
    // Two frames of silence, then frame 1, then frame 0 again.
    assert!(out[..4].iter().all(|s| *s == 0.0));
    assert!(out[4] > 0.9 && out[5] > 0.4);
    assert_eq!(out[6], 0.0);
}

// PlayMovementSoundInstance 0x006AA940: the controlled creature's footstep is refused only its occlusion test
// (+0xBD); it stays heard from its place (the body's emitter), and another creature's stays occludable.
#[test]
fn the_controlled_creatures_movement_sound_stays_3d_and_is_only_not_occluded() {
    let mut m = test_mixer();
    let mine = test_voice(&mut m, "footsteps");
    let theirs = test_voice(&mut m, "footsteps");
    let flat = test_voice(&mut m, "footsteps");
    m.voices.get_mut(&mine).unwrap().spec.spatial = Some(spatial(Vec3::new(1.0, 2.0, 0.9)));
    m.voices.get_mut(&theirs).unwrap().spec.spatial = Some(spatial(Vec3::new(5.0, 2.0, 0.9)));
    m.set_movement_instance_occludable(mine, true);
    m.set_movement_instance_occludable(theirs, false);
    m.set_movement_instance_occludable(flat, true);
    let s = m.voices[&mine].spec.spatial.as_ref().expect("still 3-D");
    assert!(!s.occludable);
    assert_eq!(s.at, Vec3::new(1.0, 2.0, 0.9), "at the body's emitter");
    assert!(m.voices[&theirs].spec.spatial.as_ref().unwrap().occludable);
    assert!(
        m.voices[&flat].spec.spatial.is_none(),
        "an event heard as it is is not made 3-D"
    );
}

use crate::audio::creature_sound::CLIP_RELEASE_FADE;

/// A sounding voice at full gain, its own fade-out `own` seconds.
fn sounding_voice(m: &mut Mixer, own: f32) -> VoiceId {
    let id = test_voice(m, "vfx");
    let e = m.voices.get_mut(&id).unwrap();
    e.spec.fade_out = own;
    e.state = State::Live(sounding(World::new().spawn_empty().id(), 60.0));
    id
}

fn live(m: &Mixer, id: VoiceId) -> &Live {
    match &m.voices[&id].state {
        State::Live(l) => l,
        _ => panic!("voice has no channel"),
    }
}

// StopEvent 0x005BE650: property 0x25 set to 0x190 ms (0x005BE671), then Event::stop(event, false) (0x005BE681):
// the event fades to silence over 400 ms and then ends.
#[test]
fn an_event_stopped_by_stop_event_fades_out_over_400_ms_and_then_ends() {
    assert_eq!(CLIP_RELEASE_FADE, 0.4, "0x190 ms");
    let mut m = test_mixer();
    let id = sounding_voice(&mut m, 2.0);
    m.fade_out(id, CLIP_RELEASE_FADE);
    let l = live(&m, id);
    assert!(l.stopping && l.target == 0.0);
    let half = voice::fade_step(l.fade, l.target, l.rate, 0.2);
    assert!((half - 0.5).abs() < 1e-5, "halfway down at 200 ms: {half}");
    let gone = voice::fade_step(half, l.target, l.rate, 0.2);
    assert_eq!(
        gone, 0.0,
        "silent at 400 ms, when the mixer's frame ends it (fade <= 0 while stopping)"
    );
}

// StopEvent sets property 0x25 before the stop: the 400 ms replaces the fade-out the event was loaded with (at
// least MIN_FADE_OUT_MS), which a plain Event::stop (Mixer::stop_event) would run.
#[test]
fn stop_events_400_ms_replaces_the_events_own_fade_out() {
    let mut m = test_mixer();
    let own = paragon_core::audio::event::fade_out_seconds(paragon_core::audio::event::MIN_FADE_OUT_MS);
    let released = sounding_voice(&mut m, own);
    let plain = sounding_voice(&mut m, own);
    m.fade_out(released, CLIP_RELEASE_FADE);
    m.stop_event(plain, false);
    assert!((live(&m, released).rate - 1.0 / CLIP_RELEASE_FADE).abs() < 1e-4);
    assert!(
        (live(&m, plain).rate - 1.0 / own).abs() < 1e-2,
        "the plain stop keeps the event's own"
    );
    let slow = sounding_voice(&mut m, 3.0);
    m.fade_out(slow, CLIP_RELEASE_FADE);
    assert!(
        (live(&m, slow).rate - 1.0 / CLIP_RELEASE_FADE).abs() < 1e-4,
        "a longer own fade-out is not used either"
    );
}

#[test]
fn clip_attachment_moves_and_releases_all_layers_from_one_handle() {
    let mut m = test_mixer();
    let a = sounding_voice(&mut m, 3.0);
    let b = sounding_voice(&mut m, 3.0);
    let other = sounding_voice(&mut m, 3.0);
    for id in [a, b, other] {
        m.voices.get_mut(&id).unwrap().spec.spatial = Some(spatial(Vec3::ZERO));
    }
    m.on_start(&[a, b], &event_named("test/layers", &["#pause:movement"]));
    m.place_event(a, Vec3::X, Some(Vec3::Y));
    m.set_reverb_preset_name(a, "hall");
    m.fade_out(a, CLIP_RELEASE_FADE);
    assert!(
        m.category_held("movement"),
        "the FMOD fade leaves instance orders active"
    );
    for id in [a, b] {
        assert_eq!(m.place_and_preset(id), Some((Some(Vec3::X), "hall".into())));
        assert_eq!(m.voices[&id].stop_after, Some(CLIP_RELEASE_FADE));
    }
    assert!(!m.is_stopping(other));
    assert_eq!(m.place_and_preset(other).unwrap().0, Some(Vec3::ZERO));
    m.end_voice(a);
    m.end_voice(b);
    assert!(!m.category_held("movement"));
}

// An event still loading when StopEvent reaches it is stopped all the same: the 400 ms is kept for its start, which
// begins it fading out at that rate.
#[test]
fn an_event_still_loading_is_stopped_with_the_400_ms_fade() {
    let mut m = test_mixer();
    let id = test_voice(&mut m, "vfx");
    assert!(matches!(m.voices[&id].state, State::Loading(_)));
    m.fade_out(id, CLIP_RELEASE_FADE);
    assert!(m.is_stopping(id));
    assert_eq!(m.voices[&id].stop_after, Some(CLIP_RELEASE_FADE));
    assert!((voice::fade_rate(m.voices[&id].stop_after, 0.0) - 1.0 / CLIP_RELEASE_FADE).abs() < 1e-4);
}

// ForScript_StopSoundObject 0x007C1FF0 stops the object's event with Stop(false) (PUSH 0x0 at 0x007C1FFC): the
// voice the app stops for it (`Mixer::stop_event`) fades out by its own fade-out, not at once.
#[test]
fn stop_sound_object_0x007c1ff0_fades_the_event_by_its_own_fade_out() {
    /// Fixture: the voice's own fade-out, seconds.
    const FADE: f32 = 0.75;
    let mut m = test_mixer();
    let id = sounding_voice(&mut m, FADE);
    m.stop_event(id, false);
    assert!(m.is_stopping(id) && m.alive(id), "fading, not cut");
    assert!((live(&m, id).rate - 1.0 / FADE).abs() < 1e-2);
}

// StopEvent 0x005BE655: a null event (an id holding no voice) is not touched and nothing is stopped.
#[test]
fn stop_event_on_no_event_stops_nothing() {
    let mut m = test_mixer();
    let other = sounding_voice(&mut m, 1.0);
    m.fade_out(other + 1, CLIP_RELEASE_FADE);
    m.fade_out(0, CLIP_RELEASE_FADE);
    assert!(!m.alive(other + 1) && !m.alive(0));
    assert!(!m.is_stopping(other), "another event plays on");
    assert_eq!(m.voices.len(), 1);
}

/// `SoundManager::UnregisterInstance` (0x005B7AC0, CALL 0x005B7AD6): the ended instance leaves the manager's list
/// (+0xA8) and the others stay. Nothing asked of it afterwards reaches it: a stop asked of the ended one stops
/// nothing, and the others play on.
#[test]
fn unregister_instance_0x005b7ac0_takes_the_ended_instance_off_the_managers_list() {
    let mut m = test_mixer();
    let [a, b, c] = std::array::from_fn(|_| test_voice(&mut m, "gui"));
    m.end_voice(b);
    assert!(!m.alive(b));
    assert!(m.alive(a) && m.alive(c));
    assert_eq!(m.voices.len(), 2);
    assert!(m.place_and_preset(b).is_none());
    m.stop_event(b, true);
    assert!(!m.is_stopping(b) && !m.is_stopping(a) && !m.is_stopping(c));
}

#[test]
fn a_shipped_time_layer_starts_after_silence_even_when_a_frame_crosses_its_whole_interval() {
    let Some(game) = crate::test_support::game() else {
        return;
    };
    let mut m = test_mixer();
    m.bank = Arc::new(SoundBank::new(&game));
    let event = m.bank.event("glo_fly_plc/placeables/ballista/ballista_use").unwrap();
    let ids = m.play_fev(&event, &[], EventOwner::Manager, false, |_, _| test_spec());
    let [early, late] = ids[..] else {
        panic!("two ballista layers")
    };
    assert!(m.is_loading(early));
    assert!(!m.is_loading(late));
    m.voices.get_mut(&early).unwrap().state = State::Dormant;
    let mut ended = Vec::new();
    m.step_events(1.0, &Listener::default(), &mut ended);
    assert!(ended.is_empty() && !m.is_loading(late));
    m.step_events(0.5, &Listener::default(), &mut ended);
    assert!(m.is_loading(late));
    m.voices.get_mut(&late).unwrap().state = State::Dormant;
    m.step_events(0.49, &Listener::default(), &mut ended);
    assert!(ended.is_empty() && !m.is_loading(late));
    m.step_events(0.01, &Listener::default(), &mut ended);
    assert_eq!(ended, ids);
}

#[test]
fn pinning_a_cutscene_transfers_the_existing_clock_to_the_manager() {
    let Some(game) = crate::test_support::game() else {
        return;
    };
    let mut m = test_mixer();
    m.bank = Arc::new(SoundBank::new(&game));
    let event = m.bank.event("glo_fly_mv/broodmother_tent/tent_mv_quick").unwrap();
    let ids = m.play_fev(&event, &[], EventOwner::Cutscene, true, |_, _| test_spec());
    let mut ended = Vec::new();
    m.step_events(0.0, &Listener::default(), &mut ended);
    let initial = m.voices[&ids[0]].modulation;
    m.step_events(3.0, &Listener::default(), &mut ended);
    let final_value = m.voices[&ids[0]].modulation;
    assert!(initial.gain > final_value.gain && initial.speed > final_value.speed);
    m.step_events(3.0, &Listener::default(), &mut ended);
    assert!(!m.is_stopping(ids[0]));
    m.pin_event(ids[0]);
    m.step_events(0.0, &Listener::default(), &mut ended);
    assert!(ids.iter().all(|&id| m.is_stopping(id)));
}

#[test]
fn decoder_updates_filter_and_pitch_on_an_already_sounding_wave() {
    let (mut stream, controls) = voice_stream([i16::MAX, -i16::MAX].repeat(512), 1, 0, 0, false);
    let (first, alive) = render_stream(&mut stream, 256, 2, 100);
    assert!(alive);
    assert!(first.iter().all(|v| v.abs() >= 0.49));
    controls.set_modulation(super::timeline::Modulation {
        speed: 0.5,
        lowpass: 1.0,
        ..Default::default()
    });
    let (filtered, alive) = render_stream(&mut stream, 256, 2, 100);
    assert!(alive);
    // Bumpless low-pass engagement starts from the last bypassed sample rather than stepping to zero,
    // then settles smoothly below 0.1 within a few time constants.
    assert!(filtered[128..].iter().all(|v| v.abs() < 0.1));
    assert_eq!(stream.frame, 384);
}

#[test]
fn action_curve_by_index_changes_a_shipped_lowpass_on_the_same_voice() {
    let Some(game) = crate::test_support::game() else {
        return;
    };
    let mut m = test_mixer();
    m.bank = Arc::new(SoundBank::new(&game));
    let event = m.bank.event("glo_fly_plc/placeable_vfx/dark_mirror").unwrap();
    let ids = m.play_fev(&event, &[], EventOwner::Cutscene, true, |_, _| test_spec());
    let mut ended = Vec::new();
    m.step_events(0.0, &Listener::default(), &mut ended);
    let id = *ids.iter().find(|id| m.voices[id].modulation.lowpass > 0.0).unwrap();
    let before = m.voices[&id].modulation.lowpass;
    // Set past the maximum. The conversion clamps to the range's end.
    m.set_cut_curves(ids[0], &[(0, 100000.0)]);
    m.step_events(0.0, &Listener::default(), &mut ended);
    assert!(m.voices[&id].modulation.lowpass < before);
    for id in ids.iter().copied() {
        m.stop_event(id, false);
        m.voices.get_mut(&id).unwrap().state = State::Dormant;
    }
    m.step_events(0.0, &Listener::default(), &mut ended);
    assert_eq!(ended, ids, "an explicit stop also cancels pending layers");
}

#[test]
fn a_time_only_instance_can_be_stopped_during_its_silent_hold() {
    let mut mixer = test_mixer();
    let event = event_named("fx/silent", &["Time"]);
    let start = |m: &mut Mixer| m.play_fev(&event, &[], EventOwner::Manager, false, |_, _| unreachable!())[0];
    let first = start(&mut mixer);
    let mut ended = Vec::new();
    mixer.step_events(0.5, &Listener::default(), &mut ended);
    assert!(mixer.alive(first) && !mixer.is_sounding(first));
    mixer.stop_sound("fx/silent");
    assert!(!mixer.alive(first));
    let second = start(&mut mixer);
    mixer.step_events(1.0, &Listener::default(), &mut ended);
    assert!(!mixer.alive(second));
}

/// Directional cone attenuation in the mixer (`spatial_gains`, `audibility`, and `Mixer::place_event`): full gain
/// inside the inner cone, linear ramp in the transition zone, `outside_volume` outside the outer cone, and `1.0` for
/// omnidirectional (360°) emitters.
#[test]
fn directional_cone_attenuates_spatial_gains_and_audibility() {
    use paragon_core::audio::voice::Cone;

    let mut s = Spatial {
        min: 10.0,
        max: 50.0,
        custom_rolloff: false,
        cone: Cone::new(60.0, 120.0, 0.25, paragon_core::math::Vec3::new(0.0, 1.0, 0.0)),
        ..spatial(Vec3::ZERO)
    };
    let listener_at = |deg: f32| {
        let rad = deg.to_radians();
        Listener {
            at: Vec3::new(rad.sin() * 5.0, rad.cos() * 5.0, 0.0),
            right: Vec3::X,
            forward: Vec3::Y,
            placed: true,
        }
    };
    // Within min distance (5 <= 10), rolloff is 1.0 so audibility reflects cone_gain directly.
    assert!(
        (audibility(&s, &listener_at(0.0), 1.0, 0.0) - 1.0).abs() < 1e-5,
        "inside cone"
    );
    assert!(
        (audibility(&s, &listener_at(45.0), 1.0, 0.0) - 0.625).abs() < 1e-5,
        "transition midpoint"
    );
    assert!(
        (audibility(&s, &listener_at(90.0), 1.0, 0.0) - 0.25).abs() < 1e-5,
        "outside cone"
    );
    assert!(
        (audibility(&s, &listener_at(180.0), 1.0, 0.0) - 0.25).abs() < 1e-5,
        "behind emitter"
    );

    let stereo = voice::SpeakerMode::Stereo;
    let ([l_in, r_in, ..], ..) = spatial_gains(&listener_at(0.0), &s, stereo, Default::default());
    let ([l_out, r_out, ..], ..) = spatial_gains(&listener_at(180.0), &s, stereo, Default::default());
    assert!(((l_out / l_in) - 0.25).abs() < 1e-5);
    assert!(((r_out / r_in) - 0.25).abs() < 1e-5);

    // Turning the emitter 180° via Mixer::place_event flips which side is inside the cone.
    let mut m = test_mixer();
    let id = m.play(VoiceSpec {
        spatial: Some(s.clone()),
        ..test_spec()
    });
    m.place_event(id, s.at, Some(Vec3::NEG_Y));
    let turned = m.voices[&id].spec.spatial.as_ref().unwrap();
    assert!((audibility(turned, &listener_at(180.0), 1.0, 0.0) - 1.0).abs() < 1e-5);
    assert!((audibility(turned, &listener_at(0.0), 1.0, 0.0) - 0.25).abs() < 1e-5);

    // Omnidirectional (360°) cone never attenuates regardless of direction.
    s.cone = Cone::OMNI;
    assert!((audibility(&s, &listener_at(180.0), 1.0, 0.0) - 1.0).abs() < 1e-5);
}

#[test]
fn dry_only_occlusion_lowpass_muffles_dry_while_leaving_wet_reverb_send_unmuffled() {
    // High-frequency 10 kHz tone at 44.1 kHz, amplitude 0.5 (well below soft-limit knee).
    let rate = 44_100u32;
    let freq = 10_000.0f32;
    let n_frames = 2048usize;
    let samples: Vec<i16> = (0..n_frames)
        .map(|i| ((std::f32::consts::TAU * freq * i as f32 / rate as f32).sin() * 0.5 * f32::from(i16::MAX)) as i16)
        .collect();
    let pcm = Arc::new(PcmData {
        samples,
        rate,
        channels: 1,
        markers: Vec::new(),
    });

    // Occluded voice: full occlusion LPF on dry path, wet send to bus 0.
    let controls = Arc::new(Controls::default());
    controls.set(1.0, 1.0);
    controls.set_wet(1.0, 0);
    controls.set_dry_lowpass(voice::occlusion_lowpass_hz(1.0));
    let mut occluded = VoiceStream::new(1, pcm.clone(), controls, 0, 0, false);
    let mut dry = vec![0.0; n_frames * 2];
    let mut reverb_in: [Vec<f32>; paragon_core::audio::reverb::INSTANCES] =
        std::array::from_fn(|_| vec![0.0; n_frames]);
    occluded.mix_block(&mut dry, &mut reverb_in, 2, rate);
    let dry_tail: Vec<f32> = dry.iter().skip(1024).step_by(2).copied().collect();
    let dry_rms = (dry_tail.iter().map(|s| s * s).sum::<f32>() / dry_tail.len() as f32).sqrt();

    // Unoccluded reference dry RMS.
    let ref_controls = Arc::new(Controls::default());
    ref_controls.set(1.0, 1.0);
    let mut unoccluded = VoiceStream::new(2, pcm.clone(), ref_controls, 0, 0, false);
    let (ref_dry, _) = render_stream(&mut unoccluded, n_frames, 2, rate);
    let ref_tail: Vec<f32> = ref_dry.iter().skip(1024).step_by(2).copied().collect();
    let ref_rms = (ref_tail.iter().map(|s| s * s).sum::<f32>() / ref_tail.len() as f32).sqrt();

    // 10 kHz tone through full-occlusion dry LPF must be heavily attenuated (>15 dB).
    assert!(
        dry_rms < ref_rms * 0.15,
        "expected strong high-frequency muffling on dry: dry_rms={dry_rms}, ref_rms={ref_rms}"
    );

    // Wet send captured in `reverb_in[0]` must stay un-muffled (matching full high-frequency energy).
    let wet_tail = &reverb_in[0][512..];
    let wet_in_rms = (wet_tail.iter().map(|s| s * s).sum::<f32>() / wet_tail.len() as f32).sqrt();
    assert!(
        wet_in_rms > dry_rms * 5.0,
        "wet reverb send must remain un-muffled: wet_in_rms={wet_in_rms}, dry_rms={dry_rms}"
    );

    // End-to-end synchronous reverb in AudioOutput produces bright wet output from the occluded voice.
    let output = AudioOutput::headless_with_format(rate, 2);
    let bright_props = paragon_core::audio::reverb::ReverbProps {
        room: 0,
        room_hf: 0,
        decay_time: 1.0,
        decay_hf_ratio: 1.0,
        reflections: 0,
        reflect_delay: 0.0,
        reverb: -10000,
        reverb_delay: 0.0,
        diffusion: 0.0,
        density: 100.0,
        hf_reference: 20_000.0,
        ..paragon_core::audio::reverb::ReverbProps::OFF
    };
    output.set_reverb_design(0, paragon_core::audio::reverb::ReverbDesign::of(&bright_props));
    let wet_only = Arc::new(Controls::default());
    wet_only.set(0.0, 0.0);
    wet_only.set_wet(1.0, 0);
    wet_only.set_dry_lowpass(voice::occlusion_lowpass_hz(1.0));
    output.add_voice(VoiceStream::new(3, pcm, wet_only, 0, 0, false));
    let wet_out = output.render_frames(n_frames);
    let wet_left: Vec<f32> = wet_out.iter().skip(1024).step_by(2).copied().collect();
    let wet_rms = (wet_left.iter().map(|s| s * s).sum::<f32>() / wet_left.len() as f32).sqrt();
    assert!(
        wet_rms > dry_rms * 3.0,
        "rendered reverb tail must remain un-muffled: wet_rms={wet_rms}, dry_rms={dry_rms}"
    );
}

#[test]
fn first_frame_occlusion_on_loading_spatial_voice_applies_immediately_without_pop() {
    let mut app = driven(test_mixer());
    let listener = Listener {
        at: Vec3::ZERO,
        right: Vec3::X,
        forward: Vec3::Y,
        placed: true,
    };
    *app.world_mut().resource_mut::<Listener>() = listener;

    let id = {
        let mut m = app.world_mut().resource_mut::<Mixer>();
        m.play(VoiceSpec {
            spatial: Some(Spatial {
                min: 10.0,
                max: 50.0,
                custom_rolloff: false,
                ..spatial(Vec3::new(0.0, 5.0, 0.0))
            }),
            ..test_spec()
        })
    };
    assert!(app.world().resource::<Mixer>().is_loading(id));

    // Frame 1 occlusion pass runs before `drive` finishes loading the voice.
    {
        let volumes = *app.world().resource::<Volumes>();
        let mut m = app.world_mut().resource_mut::<Mixer>();
        m.on_start(&[id], &event_named("test/wall", &[]));
        let mut visited = 0;
        m.each_spatial(&volumes, |_spec, state, _gain| {
            visited += 1;
            state.smooth_occlusion(0.016);
            let at_start = state.take_start();
            assert!(at_start);
            // Simulate a wall blocking 80% of direct sound.
            state.store(0.8);
        });
        assert_eq!(visited, 1);
    }

    // Now the voice finishes loading in `drive` and steps live on the same frame.
    {
        let entity = app.world_mut().spawn_empty().id();
        let mut m = app.world_mut().resource_mut::<Mixer>();
        m.voices.get_mut(&id).unwrap().state = State::Live(sounding(entity, 5.0));
    }
    app.update();

    let m = app.world().resource::<Mixer>();
    let live = live(m, id);
    let [l, r, ..] = live.controls.get();
    // Under `FMOD_INIT_SOFTWARE_OCCLUSION` (`fmodex.dll` `0x100071e4..0x10007328`), direct occlusion drives
    // `FMOD_DSP_LOWPASS_SIMPLE` (`dry_lowpass`) without multiplying dry speaker gains by `(1 - occ)`.
    assert_eq!(l, r);
    assert!((l.hypot(r) - 1.0).abs() < 1e-4, "got [{l}, {r}]");
    let expected_lp = voice::dry_lowpass_hz(0.8, 5.0);
    assert!(
        (live.controls.dry_lowpass() - expected_lp).abs() < 1e-2,
        "dry_lowpass={} expected={expected_lp}",
        live.controls.dry_lowpass()
    );
}

#[test]
fn spatial_voice_step_live_sets_dry_lowpass_from_distance_air_absorption() {
    let mut app = driven(test_mixer());
    *app.world_mut().resource_mut::<Listener>() = Listener {
        at: Vec3::ZERO,
        right: Vec3::X,
        forward: Vec3::Y,
        placed: true,
    };
    let near_id = sounding_in(&mut app, "vfx", 10.0);
    let far_id = sounding_in(&mut app, "vfx", 10.0);
    {
        let mut m = app.world_mut().resource_mut::<Mixer>();
        m.voices.get_mut(&near_id).unwrap().spec.spatial = Some(Spatial {
            min: 5.0,
            max: 100.0,
            custom_rolloff: false,
            ..spatial(Vec3::new(0.0, 8.0, 0.0))
        });
        m.voices.get_mut(&far_id).unwrap().spec.spatial = Some(Spatial {
            min: 5.0,
            max: 100.0,
            custom_rolloff: false,
            ..spatial(Vec3::new(0.0, 45.0, 0.0))
        });
    }
    app.update();
    let m = app.world().resource::<Mixer>();
    assert_eq!(live(m, near_id).controls.dry_lowpass(), 0.0, "no air absorption < 12 m");
    let expected_far = voice::air_absorption_lowpass_hz(45.0);
    assert!(expected_far > 0.0 && expected_far < 10_000.0);
    assert!((live(m, far_id).controls.dry_lowpass() - expected_far).abs() < 1e-2);
}

/// Single-pass linear resampling (`FMOD_DSP_RESAMPLER_LINEAR`) interpolates midpoints cleanly without overshoot on
/// sharp transients and handles short looping/non-looping clips safely.
#[test]
fn linear_resampling_interpolates_without_overshoot_and_handles_boundaries() {
    let rate = 100u32;
    // Step transient from -0.5 to +0.5 at half speed (0.5x -> fractional midpoints t = 0.5).
    // Linear resampling must stay strictly bounded within [-0.5, +0.5] (zero overshoot) and hit exact 0.0 midpoint.
    let half = i16::MAX / 2;
    let samples = vec![-half, -half, half, half, -half, -half];
    let (mut stream, controls) = voice_stream(samples, 1, 0, 0, false);
    controls.set(1.0, 1.0);
    controls.set_modulation(super::timeline::Modulation {
        speed: 0.5,
        ..Default::default()
    });
    let (out, _) = render_stream(&mut stream, 12, 2, rate);
    let max_amp = f32::from(half) / f32::from(i16::MAX);
    for &s in &out {
        assert!(
            s.abs() <= max_amp + 1e-5,
            "linear resampler must not overshoot sharp transients: got {s} > {max_amp}"
        );
    }
    // Frame 3 samples source position 1.5 (midpoint between -half and +half): exact 0.0.
    assert!(
        out[3 * 2].abs() < 1e-5,
        "expected exact midpoint 0.0, got {}",
        out[3 * 2]
    );

    // Edge cases: 1-frame and 2-frame clips, looping and non-looping, at non-unit speed must never panic or NaN.
    for len in [1usize, 2, 3] {
        for looping in [false, true] {
            let (mut stream, controls) = voice_stream(vec![10_000; len * 2], 2, 0, 0, looping);
            controls.set(0.5, 0.5);
            controls.set_modulation(super::timeline::Modulation {
                speed: 1.37,
                ..Default::default()
            });
            let (out, _) = render_stream(&mut stream, 16, 2, rate);
            assert!(!out.is_empty());
            assert!(out.iter().all(|s| s.is_finite()));
        }
    }
}

/// Improvement over the exe: master output applies a single C1-continuous soft limiter above 0.85 instead of hard
/// digital clipping, while keeping normal levels below 0.85 linear.
#[test]
fn master_mixer_soft_limits_hot_dry_peaks_and_stays_linear_below_knee() {
    let output = AudioOutput::headless_with_format(100, 2);
    let (stream, controls) = voice_stream(vec![i16::MAX; 8], 1, 0, 0, false);
    // Hot gain 2.0 on left (must soft-limit < 1.0 at master output), quiet gain 0.5 on right (exact 0.5).
    controls.set(2.0, 0.5);
    output.add_voice(stream);
    let out = output.render_frames(8);
    for pair in out.as_chunks::<2>().0 {
        assert!(pair[0] > 0.95 && pair[0] < 1.0, "hot left must soft-limit: {}", pair[0]);
        assert!(
            (pair[1] - 0.5).abs() < 1e-4,
            "quiet right must stay linear: {}",
            pair[1]
        );
    }
}

#[test]
fn short_sound_does_not_expire_on_loading_to_live_spawn_frame() {
    let mut app = driven(test_mixer());
    let id = {
        let mut m = app.world_mut().resource_mut::<Mixer>();
        let id = test_voice(&mut m, "gui");
        // 50 ms clip (5 samples at 100 Hz), shorter than the 100 ms frame dt below.
        let pcm = Arc::new(PcmData {
            samples: vec![1000; 5],
            rate: 100,
            channels: 1,
            markers: Vec::new(),
        });
        m.voices.get_mut(&id).unwrap().state = State::Loading(
            AsyncComputeTaskPool::get().spawn(async move { Ok(crate::audio::mpeg_stream::WaveAudio::Pcm(pcm)) }),
        );
        id
    };
    assert!(!app.world().resource::<Mixer>().is_sounding(id));
    for _ in 0..5000 {
        app.world_mut()
            .resource_mut::<Time<crate::frame::Frame>>()
            .advance_by(Duration::from_millis(100));
        app.update();
        if !app.world().resource::<Mixer>().is_loading(id) {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    let m = app.world().resource::<Mixer>();
    assert!(m.is_sounding(id), "short sound must not expire on its spawn frame");
    assert_eq!(live(m, id).age, 0.0);
    assert_eq!(live(m, id).controls.get()[..2], [1.0, 1.0]);

    // On the next 100 ms frame, age advances to 0.1 s >= 0.05 s and the sound finishes cleanly.
    app.world_mut()
        .resource_mut::<Time<crate::frame::Frame>>()
        .advance_by(Duration::from_millis(100));
    app.update();
    assert!(!app.world().resource::<Mixer>().alive(id));
}

#[test]
fn place_listener_ignores_offscreen_camera3d_without_path_camera() {
    let mut m = test_mixer();
    m.settings.listener_blend = Some(0.17);
    let mut app = App::new();
    app.insert_resource(bevy::state::state::State::new(GameMode::Explore))
        .insert_resource(m)
        .init_resource::<Listener>()
        .add_systems(Update, super::spatial::place_listener);

    // Offscreen portrait/paperdoll camera: bare Camera3d far away at (100, 0, 0).
    app.world_mut().spawn((
        Camera3d::default(),
        GlobalTransform::from_translation(crate::coords::to_bevy(Vec3::new(100.0, 0.0, 0.0))),
    ));
    app.world_mut().spawn((
        crate::movement::follow::Controlled,
        GlobalTransform::from_translation(crate::coords::to_bevy(Vec3::ZERO)),
    ));
    app.update();
    assert_eq!(
        app.world().resource::<Listener>().at,
        Vec3::ZERO,
        "offscreen Camera3d must not hijack listener placement"
    );

    // Gameplay PathCamera at (0, 10, 1.8): listener blends 0.17 from player head (0, 0, 1.8) -> (0, 1.7, 1.8).
    app.world_mut().spawn((
        Camera3d::default(),
        crate::render::render_path::PathCamera,
        GlobalTransform::from_translation(crate::coords::to_bevy(Vec3::new(0.0, 10.0, 1.8))),
    ));
    app.update();
    let listener = *app.world().resource::<Listener>();
    assert!(listener.placed);
    assert!(
        (listener.at - Vec3::new(0.0, 1.7, 1.8)).length() < 1e-4,
        "expected PathCamera blend (0, 1.7, 1.8), got {:?}",
        listener.at
    );
}

#[test]
fn faded_stops_and_end_voice_do_not_double_decrement_category_ducking() {
    use paragon_core::audio::ducking::CategoryDucking;

    const DUCK_PATH: &str = "audio_categories/CategoryDucking/cutscene";
    let mut m = test_mixer();
    m.category_ducking = CategoryDucking::load([DUCK_PATH]);
    let event = event_named("test/line", &[]);

    for kind in 0..3 {
        let v = sounding_voice(&mut m, 0.5);
        m.on_start(&[v], &event);
        assert_eq!(m.category_ducking.sounding().collect::<Vec<_>>(), [DUCK_PATH]);
        match kind {
            0 => m.stop_event(v, true),
            1 => m.stop_event(v, false),
            _ => m.stop_sound("test/line"),
        }
        assert!(m.category_ducking.sounding().next().is_none());
        // A duplicate stop while fading and final fade completion (end_voice) must not decrement again.
        m.stop_event(v, false);
        m.end_voice(v);
        assert!(m.category_ducking.sounding().next().is_none());

        let probe = sounding_voice(&mut m, 0.5);
        m.on_start(&[probe], &event);
        assert_eq!(
            m.category_ducking.sounding().collect::<Vec<_>>(),
            [DUCK_PATH],
            "stop kind {kind} must leave category count at 0, not negative"
        );
        m.end_voice(probe);
        assert!(m.category_ducking.sounding().next().is_none());
    }
}

#[test]
fn repeated_playback_limit_stops_do_not_drain_category_ducking_and_restart_restores_it() {
    use super::limits::LimitScratch;
    use paragon_core::audio::ducking::CategoryDucking;
    use paragon_core::audio::playback_limits::USE_MAX_PLAYBACKS_FIX;

    const DUCK_PATH: &str = "audio_categories/CategoryDucking/cutscene";
    let mut m = test_mixer();
    m.category_ducking = CategoryDucking::load([DUCK_PATH]);

    let mut event = event_named("test/limited_fire", &[]);
    let fev = Arc::get_mut(&mut event.fev).unwrap();
    let ev = &mut fev.events[0].event;
    ev.max_playbacks = 1;
    ev.max_distance = 20.0;
    ev.properties.push(fev::Property {
        name: USE_MAX_PLAYBACKS_FIX.into(),
        value: fev::PropertyValue::Integer(1),
    });

    let near = sounding_voice(&mut m, 0.5);
    m.voices.get_mut(&near).unwrap().spec.spatial = Some(spatial(Vec3::new(1.0, 0.0, 0.0)));
    m.on_start(&[near], &event);

    let far = sounding_voice(&mut m, 0.5);
    m.voices.get_mut(&far).unwrap().spec.spatial = Some(spatial(Vec3::new(10.0, 0.0, 0.0)));
    m.on_start(&[far], &event);

    let mut scratch = LimitScratch::default();
    for _ in 0..10 {
        m.update_playback_limits(Vec3::ZERO, &mut scratch);
    }
    assert!(!m.voices[&near].limited);
    assert!(m.voices[&far].limited);
    assert_eq!(
        m.category_ducking.sounding().collect::<Vec<_>>(),
        [DUCK_PATH],
        "near voice keeps category ducking active (count == 1, no drain)"
    );

    m.stop_event(near, false);
    m.end_voice(near);
    assert!(m.category_ducking.sounding().next().is_none());

    // Moving the listener to `far` triggers LimitOrder::Start, restoring category ducking (count 0 -> 1).
    m.update_playback_limits(Vec3::new(10.0, 0.0, 0.0), &mut scratch);
    assert!(!m.voices[&far].limited);
    assert_eq!(
        m.category_ducking.sounding().collect::<Vec<_>>(),
        [DUCK_PATH],
        "restarting limited voice must restore category ducking count"
    );

    m.end_voice(far);
    assert!(m.category_ducking.sounding().next().is_none());
}

fn ducking_app(mixer: Mixer) -> App {
    let mut app = App::new();
    let mut time = Time::<crate::frame::Frame>::default();
    time.advance_by(Duration::from_millis(16));
    app.insert_resource(time)
        .insert_resource(mixer)
        .init_resource::<Volumes>()
        .init_resource::<Listener>()
        .init_resource::<crate::audio::music::Music>();
    crate::audio::ducking::register(&mut app);
    app
}

#[test]
fn manager_pause_orders_hold_and_release_categories() {
    use crate::audio::ducking::Ducking;
    use paragon_core::audio::ducking::{ON_GAME_LOADING, ON_GAME_PAUSE};
    let mut held = Vec::new();
    for path in [ON_GAME_PAUSE, ON_GAME_LOADING] {
        let mut mixer = test_mixer();
        mixer.mode = GameMode::Explore;
        let movement = test_voice(&mut mixer, "movement");
        mixer
            .bank
            .cache_test_project("audio_categories", event_named(path, &["#pause:movement"]).fev);
        let mut app = ducking_app(mixer);
        for active in [true, true, false] {
            if path == ON_GAME_PAUSE {
                let (sound, _) = app
                    .world_mut()
                    .resource_mut::<Ducking>()
                    .0
                    .pause_changed(active, GameMode::Explore);
                app.world_mut().resource_scope(|world, mut mixer: Mut<Mixer>| {
                    if let Some(sound) = sound {
                        crate::audio::ducking::carry_out(&mut mixer, world.resource::<Listener>(), sound);
                    }
                });
            } else {
                app.world_mut().resource_mut::<Mixer>().mode =
                    if active { GameMode::Loading } else { GameMode::Explore };
            }
            app.update();
            held.push(app.world().resource::<Mixer>().is_held(movement));
        }
    }
    assert_eq!(held, [true, true, false, true, true, false]);
}

#[test]
fn stop_sound_releases_silent_and_layered_instances_of_the_same_path() {
    const DUCK_PATH: &str = "audio_categories/CategoryDucking/cutscene";
    let mut mixer = test_mixer();
    mixer.category_ducking = paragon_core::audio::ducking::CategoryDucking::load([DUCK_PATH]);
    let event = event_named("fx/hold", &["Time"]);
    let silent = mixer.play_fev(&event, &[], EventOwner::Manager, false, |_, _| unreachable!())[0];
    assert_eq!(mixer.category_ducking.sounding().next(), Some(DUCK_PATH));
    let layers = [sounding_voice(&mut mixer, 0.5), sounding_voice(&mut mixer, 0.5)];
    mixer.on_start(&layers, &event);
    mixer.stop_sound("fx/hold");
    assert!(!mixer.alive(silent));
    assert!(layers.iter().all(|&id| mixer.is_stopping(id)));
    assert!(mixer.category_ducking.sounding().next().is_none());
}

#[test]
fn silent_manager_event_applies_orders_until_stop() {
    let mut mixer = test_mixer();
    let movement = test_voice(&mut mixer, "movement");
    let event = event_named("fx/silent", &["#pause:movement", "#duck:music,1,0,1,-6"]);
    mixer.play_fev(&event, &[], EventOwner::Manager, false, |_, _| unreachable!());
    mixer.step_events(2.0, &Listener::default(), &mut Vec::new());
    let mut app = ducking_app(mixer);
    let effects = |app: &App| {
        let m = app.world().resource::<Mixer>();
        (
            m.is_held(movement),
            m.ducks.get("music").is_some_and(|gain| *gain < 0.6),
        )
    };
    app.update();
    app.update();
    assert_eq!(effects(&app), (true, true));
    app.world_mut().resource_mut::<Mixer>().stop_sound("fx/silent");
    for _ in 0..4 {
        app.update();
    }
    assert_eq!(effects(&app), (false, false));
}

#[test]
fn silent_manager_event_releases_orders_at_time_limit() {
    let mut mixer = test_mixer();
    let event = event_named("fx/timed", &["Time", "#pause:movement", "#duck:music,1,0,1,-6"]);
    let id = mixer.play_fev(&event, &[], EventOwner::Manager, false, |_, _| unreachable!())[0];
    assert!(mixer.category_held("movement"));
    assert_eq!(mixer.ducking_events()[0].0, id);
    let mut ended = Vec::new();
    mixer.step_events(1.0, &Listener::default(), &mut ended);
    for id in ended {
        mixer.end_voice(id);
    }
    assert!(!mixer.alive(id));
    assert!(!mixer.category_held("movement"));
    assert!(mixer.ducking_events().is_empty());
}

/// CClientExoApp::SetPaused (0x005D6740) handles audio in the calling mode. GameModeGUI::Enter
/// (0x007187D0) asking for the same pause again must leave speech alone.
#[test]
fn ecs_proof_explore_pause_before_gui_keeps_speech_running() {
    use crate::scripting::rules::{rules_into, rules_mut};

    let mut app = App::new();
    rules_into(app.world_mut(), paragon_core::world::World::default());
    app.insert_resource(test_mixer())
        .init_resource::<crate::audio::ducking::Ducking>()
        .add_observer(super::systems::pause_audio)
        .add_systems(Update, track_mode);
    app.update();
    let world = rules_mut(app.world_mut());
    assert_eq!(world.game_mode_controller().mode(), GameMode::Explore);
    assert!(world.set_paused(true, false));
    world.ask_gui_mode();
    world.update_game_mode(&mut paragon_core::game_modes::game_mode_controller::NoHost);
    assert_eq!(world.game_mode_controller().mode(), GameMode::Gui);
    assert!(world.interface().gui_was_paused);
    app.update();
    let mixer = app.world().resource::<Mixer>();
    assert_eq!(mixer.paused_categories, Default::default());
}

/// FrameUpdate (0x005D7560) flushes UpdateSoundListener (0x005D6610) before
/// GameModeController::Update (0x00641F90), including on a paused Explore frame.
#[test]
fn ecs_proof_client_pass_already_has_the_camera_listener() {
    use crate::scripting::world_pass::{ClientPass, ClientProjectiles, FrameSwitched, world_frame};

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, bevy::asset::AssetPlugin::default()));
    super::systems::register(&mut app);
    let mut rules = paragon_core::world::World::default();
    rules.set_paused(true, false);
    crate::scripting::rules::rules_into(app.world_mut(), rules);
    let index = paragon_assets::Index::build(&std::env::temp_dir().join("ecs-proof"), None, None).unwrap();
    app.insert_resource(crate::world::level::Install(index.into()))
        .init_resource::<Time<crate::frame::Frame>>()
        .init_resource::<crate::scripting::ScriptCache>()
        .insert_resource(bevy::prelude::State::new(GameMode::Explore))
        .insert_resource(test_mixer())
        .init_schedule(FrameSwitched)
        .init_schedule(ClientProjectiles)
        .add_systems(ClientPass, |listener: Res<Listener>| {
            assert_eq!(listener.at, Vec3::X);
        })
        .add_systems(Update, world_frame.in_set(crate::frame::WorldPassSet));
    app.world_mut().spawn((
        crate::render::render_path::PathCamera,
        GlobalTransform::from_translation(Vec3::X),
    ));
    app.world_mut().run_schedule(Update);
}

/// PlayOneShot 0x005BC7F0 and Start 0x005BAC80 keep the event. TestOcclusion 0x005B7220
/// skips a distant ray without discarding the instance or its orders.
#[test]
fn loop_walks_into_range() {
    use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF};
    let mut m = test_mixer();
    cache_test_sound(&m);
    let mut event = m.bank.event("fixture/loop").unwrap();
    let e = &mut Arc::make_mut(&mut event.fev).events[0].event;
    e.mode = MODE_3D | MODE_CUSTOM_ROLLOFF;
    e.simple = false;
    e.max_distance = 30.0;
    e.parameters = event_named("fixture/loop", &["#pause:ambient"])
        .event()
        .parameters
        .clone();
    m.bank.cache_test_project("fixture", event.fev);
    let mut listener = Listener {
        placed: true,
        ..default()
    };
    let ids = crate::audio::creature_sound::start_event(
        &mut m,
        &listener,
        crate::audio::creature_sound::StartEvent {
            path: "fixture/loop",
            at: Vec3::Y * 31.0,
            attenuated: true,
            keep: true,
            owner: EventOwner::Caller,
            cutscene_scale: false,
            values: &[],
            what: "loop",
        },
    );
    assert_eq!(ids.len(), 1);
    assert!(m.category_held("ambient"));
    let spec = &m.voices[&ids[0]].spec;
    assert!(spec.looping);
    let source = spec.spatial.as_ref().unwrap();
    assert_eq!(audibility(source, &listener, 1.0, 0.0), 0.0);
    listener.at = source.at;
    assert!(audibility(source, &listener, 1.0, 0.0) > 0.0);
}

/// SoundEventInstance::Stop 0x005B9330 calls OnStop 0x005B9250 before the backend fade.
#[test]
fn stop_releases_before_tail() {
    let mut m = test_mixer();
    let event = event_named("test/fade", &["#pause:ambient", "#duck:music,1,0,50,-10"]);
    let first = sounding_voice(&mut m, 2.0);
    let second = sounding_voice(&mut m, 2.0);
    m.on_start(&[first, second], &event);
    assert!(m.category_held("ambient"));
    assert_eq!(m.ducking_events().len(), 1);
    m.stop_event(second, false);
    assert!(!m.category_held("ambient"));
    assert!(m.ducking_events().is_empty());
    for id in [first, second] {
        assert!(m.is_sounding(id) && m.is_stopping(id));
        assert_eq!(live(&m, id).rate, 0.5);
    }
}

/// UpdatePlaybackLimits 0x005BBFF0 issues Stop(false) 0x005B9330 and Start(false, false)
/// 0x005BAC80, including the track order on each restart. Ties keep the previous sort order.
#[test]
fn limit_restarts_event_orders() {
    use super::limits::LimitScratch;
    use paragon_core::audio::playback_limits::USE_MAX_PLAYBACKS_FIX;
    let mut m = test_mixer();
    let mut event = event_named(
        "test/limited",
        &["#music:stinger,1,500", "#pause:ambient", "#duck:music,1,0,1,-6"],
    );
    Arc::make_mut(&mut event.fev).events[0]
        .event
        .properties
        .push(fev::Property {
            name: USE_MAX_PLAYBACKS_FIX.into(),
            value: fev::PropertyValue::Integer(1),
        });
    let [a, b] = [0.0, 10.0].map(|x| {
        let id = sounding_voice(&mut m, 0.5);
        m.voices.get_mut(&id).unwrap().spec.spatial = Some(spatial(Vec3::X * x));
        m.on_start(&[id], &event);
        id
    });
    assert_eq!(m.take_music_orders().len(), 2);
    let mut scratch = LimitScratch::default();
    m.update_playback_limits(Vec3::X * 10.0, &mut scratch);
    assert!(m.voices[&a].limited);
    m.update_playback_limits(Vec3::X * 5.0, &mut scratch);
    assert!(m.take_music_orders().is_empty());
    m.update_playback_limits(Vec3::ZERO, &mut scratch);
    assert!(m.voices[&b].limited);
    assert_eq!(m.take_music_orders().len(), 1);
    assert_eq!(m.ducking_events().iter().map(|(v, _)| *v).collect::<Vec<_>>(), [a]);
    assert!(!m.category_held("ambient"), "OnStop clears the pause list");
}

/// UpdateDucking 0x005BD220 plays OnCutscene through the same manager that
/// StopByPath 0x005BA100 walks, even when the stop is requested by a script.
#[test]
fn script_stops_mode_cutscene_duck() {
    use paragon_core::audio::ducking::ON_CUTSCENE;
    let mut m = test_mixer();
    m.mode = GameMode::Dialog;
    let event = event_named(ON_CUTSCENE, &["#duck:music,1,0,1,-20", "#pause:ambient"]);
    m.bank.cache_test_project("audio_categories", event.fev);
    let mut app = ducking_app(m);
    app.update();
    app.update();
    let mut mixer = app.world_mut().resource_mut::<Mixer>();
    assert!(mixer.ducks["music"] < 1.0);
    mixer.stop_sound(ON_CUTSCENE);
    for _ in 0..4 {
        app.update();
    }
    let mut mixer = app.world_mut().resource_mut::<Mixer>();
    assert_eq!(mixer.ducks.get("music").copied().unwrap_or(1.0), 1.0);
    mixer.mode = GameMode::Explore;
    app.update();
    app.world_mut().resource_mut::<Mixer>().mode = GameMode::Dialog;
    app.update();
    assert!(app.world().resource::<Mixer>().category_held("ambient"));
}

impl Mixer {
    /// A voice's fades and the maximum its instance is registered for the playback limits with (tests).
    pub(in crate::audio) fn registered_fades_and_limit(&self, id: VoiceId) -> (f32, f32, f32) {
        let voice = &self.voices[&id];
        (
            voice.spec.fade_in,
            voice.spec.fade_out,
            voice.limit.as_ref().unwrap().max_distance,
        )
    }

    /// Every timed event run past its time (tests).
    pub(in crate::audio) fn finish_timed_event(&mut self, listener: &Listener) {
        let mut ended = Vec::new();
        self.step_events(1.0, listener, &mut ended);
        for id in ended {
            self.end_voice(id);
        }
    }
}

/// AnimBase::SetOrientation (0x00A5CCC0) turns the speaker's +Y axis (0x007CD400), and the emitter flushes
/// that direction even when its position hasn't changed (0x005B7710).
#[test]
fn turning_actor_rotates_sound_cone() {
    use crate::audio::{MixerVoice, follow_speakers};
    use crate::vector::ToCore;

    let mut app = App::new();
    let rules = paragon_core::world::World::default();
    let speaker = rules.hero();
    crate::scripting::rules::rules_into(app.world_mut(), rules);
    let mut mixer = test_mixer();
    let mut source = spatial(Vec3::ZERO);
    source.cone = voice::Cone::new(30.0, 60.0, 0.0, voice::DEFAULT_CONE_DIRECTION);
    let id = mixer.play(VoiceSpec {
        spatial: Some(source),
        ..test_spec()
    });
    app.insert_resource(mixer).add_systems(Update, follow_speakers);
    app.world_mut().spawn(MixerVoice {
        voices: vec![id],
        speaker: Some(speaker),
        at_listener: false,
    });
    let drawing = crate::scripting::objects::spawn_drawing(app.world_mut(), speaker, GlobalTransform::IDENTITY);
    let listener = Vec3::new(0.0, 1.0, 1.8);
    let root = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    for (turn, gain) in [(Quat::from_xyzw(0.0, 0.0, 1.0, 0.0), 0.0), (Quat::IDENTITY, 1.0)] {
        app.world_mut()
            .entity_mut(drawing)
            .insert(GlobalTransform::from(Transform::from_rotation(root * turn)));
        app.update();
        let mixer = app.world().resource::<Mixer>();
        let source = mixer.voices[&id].spec.spatial.as_ref().unwrap();
        assert_eq!(voice::cone_gain(&source.cone, (source.at - listener).core()), gain);
    }
}

fn category_app(root: fev::Category, orders: &[&str]) -> App {
    let mut mixer = test_mixer();
    let mut event = event_named("audio_categories/CustomDucking/TestDuck", orders);
    Arc::make_mut(&mut event.fev).project.categories = root;
    mixer.bank.cache_test_project("audio_categories", event.fev.clone());
    mixer.play_fev(&event, &[], EventOwner::Manager, false, |_, _| unreachable!());
    let mut app = ducking_app(mixer);
    app.init_resource::<Listener>().add_systems(PostUpdate, drive);
    app
}

fn category(name: &str, volume: f32, children: Vec<fev::Category>) -> fev::Category {
    fev::Category {
        name: name.to_owned(),
        volume,
        pitch: 0.0,
        unknown: [0; 2],
        children,
    }
}

/// AddCategory (0x005C4980) supplies the direct children to SetCategory (0x005C3A80) for both
/// ApplyVolumeOptions (0x005BC2F0) and UpdateDucks (0x005B90E0).
#[test]
fn authored_category_child_inherits_controls() {
    let child = category("new_ambient", 0.5, vec![]);
    let parent = category("CRambient_ss", 0.5, vec![child]);
    let mut app = category_app(category("master", 1.0, vec![parent]), &["#duck:CRambient_ss,1,0,1,-20"]);
    app.world_mut().resource_mut::<Volumes>().dialog = 0.5;
    let id = sounding_in(&mut app, "New_Ambient", 60.0);
    app.update();
    assert_eq!(gains(&app, id), [0.5 * 0.5 * 0.5 * 0.1; 2]);
    app.world_mut()
        .resource_mut::<Mixer>()
        .set_category_paused("CRambient_ss", true);
    app.update();
    assert_eq!(
        live(app.world().resource::<Mixer>(), id).age,
        Duration::from_millis(16).as_secs_f32()
    );
}

/// TestDuck's sixth field (`ParseEventParameters` `0x005B9750`) is in raw FMOD pitch units
/// (`FMOD_EVENT_PITCHUNITS_RAW`: `1.0 = 4.0` octaves; `fmod_event.dll` `0x1000f850`) and reaches the playing instance
/// through `SoundDuck::Update` (`0x005B6270`) and `ApplyVolumeAndPitch` (`0x005C3D10`).
#[test]
fn testduck_changes_footstep_pitch() {
    let root = category("master", 1.0, vec![category("footsteps", 1.0, vec![])]);
    let mut app = category_app(root, &["#duck:footsteps,1,1,1,-20,-0.2"]);
    let id = sounding_in(&mut app, "footsteps", 60.0);
    app.update();
    assert_eq!(gains(&app, id), [0.1; 2]);
    let expected_speed = f64::from(-0.2_f32 * paragon_core::audio::event::OCTAVES_PER_PITCH_UNIT).exp2() as f32;
    let live_voice = live(app.world().resource::<Mixer>(), id);
    assert!((live_voice.controls.speed() - expected_speed).abs() < 1e-6);
    assert_eq!(live_voice.age, Duration::from_millis(16).as_secs_f32() * expected_speed);
}

/// Authored FEV `reverb_wet` (`FMOD_EVENTPROPERTY_REVERBWETLEVEL`) scales the wet reverb send while leaving dry
/// speaker gains unchanged (`-60 dB` is completely dry).
#[test]
fn fev_reverb_wet_scales_reverb_send_while_preserving_dry_gain() {
    for (db, expected_wet) in [(0.0, 1.0), (-20.0, 0.1), (-60.0, 0.0)] {
        let mut mixer = test_mixer();
        cache_test_sound(&mixer);
        let mut event = mixer.bank.event("fixture/loop").unwrap();
        Arc::make_mut(&mut event.fev).events[0].event.reverb_wet = db;
        let id = mixer.play_fev(&event, &[], EventOwner::Caller, false, |_, _| test_spec())[0];
        let mut app = driven(mixer);
        let mut reverb_state = crate::audio::ambience::ListenerReverbState::default();
        reverb_state.groups.set_reverb_channel_group_preset(1, "hall", 0.0);
        app.insert_resource(reverb_state);
        let entity = app.world_mut().spawn_empty().id();
        app.world_mut()
            .resource_mut::<Mixer>()
            .voices
            .get_mut(&id)
            .unwrap()
            .state = State::Live(sounding(entity, 60.0));
        app.update();
        let m = app.world().resource::<Mixer>();
        let live = live(m, id);
        let [l, r, ..] = live.controls.get();
        assert!((l - 1.0).abs() < 1e-5 && (r - 1.0).abs() < 1e-5, "dry gain at {db} dB");
        let (wet, send) = live.controls.wet();
        assert_ne!(send, NO_SEND);
        assert!(
            (wet - expected_wet).abs() < 1e-5,
            "wet send at {db} dB: got {wet}, expected {expected_wet}"
        );
    }
}

/// FEV event-level and sound-definition template randomization vary gain, pitch, and spatial offset within FMOD Ex
/// bounds while leaving `Spatial::at` intact, and spawning templates refresh template randomization per wave.
#[test]
fn fev_event_and_template_randomization_vary_gain_pitch_and_position() {
    let mut mixer = test_mixer();
    let mut event = loop_event("fx/rand");
    let proj = Arc::make_mut(&mut event.fev);
    let e = &mut proj.events[0].event;
    e.simple = false;
    e.volume_randomization = 0.5;
    e.pitch_randomization = 0.05;
    e.position_randomization = 4;
    e.layers[0].instances[0].unknown1 = 1;
    let tpl = &mut proj.project.templates[0];
    tpl.spawn_min = 100;
    tpl.spawn_max = 100;
    tpl.unknown1[0] = 1;
    tpl.volume_randomization = 0.5;
    tpl.unknown2[0] = 1;
    tpl.pitch_randomization = 0.05;
    tpl.position_randomization = 2.0;

    let mut samples = Vec::new();
    for _ in 0..8 {
        let id = mixer.play_fev(&event, &[], EventOwner::Caller, true, |_, _| VoiceSpec {
            spatial: Some(spatial(Vec3::new(10.0, 20.0, 0.0))),
            ..test_spec()
        })[0];
        let entry = &mixer.voices[&id];
        let s = entry.spec.spatial.as_ref().unwrap();
        assert_eq!(s.at, Vec3::new(10.0, 20.0, 0.0));
        assert!((0.25..=1.0).contains(&entry.random_gain), "{}", entry.random_gain);
        assert!((-0.4..=0.4).contains(&entry.random_pitch), "{}", entry.random_pitch);
        assert!(s.random_offset.x.abs() <= 6.0 && s.random_offset.y.abs() <= 6.0 && s.random_offset.z.abs() <= 6.0);
        samples.push((entry.random_gain, entry.random_pitch, s.random_offset));
    }
    assert!(
        samples.windows(2).any(|w| w[0] != w[1]),
        "repeated plays must randomize gain, pitch, and offset"
    );

    // Triggering a respawn refreshes template randomization while keeping `at` untouched.
    let id = mixer.play_fev(&event, &[], EventOwner::Caller, true, |_, _| VoiceSpec {
        spatial: Some(spatial(Vec3::new(5.0, 5.0, 0.0))),
        ..test_spec()
    })[0];
    let first = (
        mixer.voices[&id].random_gain,
        mixer.voices[&id].random_pitch,
        mixer.voices[&id].spec.spatial.as_ref().unwrap().random_offset,
    );
    mixer.voices.get_mut(&id).unwrap().state = State::Dormant;
    let mut ended = Vec::new();
    mixer.step_events(0.05, &Listener::default(), &mut ended);
    mixer.step_events(0.15, &Listener::default(), &mut ended);
    assert!(mixer.is_loading(id));
    let second = (
        mixer.voices[&id].random_gain,
        mixer.voices[&id].random_pitch,
        mixer.voices[&id].spec.spatial.as_ref().unwrap().random_offset,
    );
    assert_ne!(first, second);
    assert_eq!(
        mixer.voices[&id].spec.spatial.as_ref().unwrap().at,
        Vec3::new(5.0, 5.0, 0.0)
    );

    // Verify random_pitch reaches the live decoder speed control.
    let expected_speed = f64::from(mixer.voices[&id].random_pitch).exp2() as f32;
    let mut app = driven(mixer);
    let entity = app.world_mut().spawn_empty().id();
    app.world_mut()
        .resource_mut::<Mixer>()
        .voices
        .get_mut(&id)
        .unwrap()
        .state = State::Live(sounding(entity, 60.0));
    app.update();
    let actual_speed = live(app.world().resource::<Mixer>(), id).controls.speed();
    assert!((actual_speed - expected_speed).abs() < 1e-5);
}

/// Native FMOD Ex `max_playbacks` / `max_playbacks_behaviour` applies to all events with `max_playbacks > 0` even
/// without `UseMaxPlaybacksFix`.
#[test]
fn native_max_playbacks_enforces_stealing_and_just_fail_without_fix_property() {
    use paragon_core::audio::event::MODE_3D;

    let make = |behaviour: u32| {
        let mut event = loop_event("fx/limited");
        let e = &mut Arc::make_mut(&mut event.fev).events[0].event;
        e.max_playbacks = 2;
        e.max_playbacks_behaviour = behaviour;
        e.mode = MODE_3D;
        e.min_distance = 1.0;
        e.max_distance = 20.0;
        event
    };

    // StealOldest (1)
    let mut m = test_mixer();
    let ev = make(1);
    let a = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let b = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let c = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    assert!(m.is_stopping(a) && !m.is_stopping(b) && !m.is_stopping(c));

    // StealNewest (2)
    let mut m = test_mixer();
    let ev = make(2);
    let a = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let b = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let c = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    assert!(!m.is_stopping(a) && m.is_stopping(b) && !m.is_stopping(c));

    // StealQuietest (3)
    let mut m = test_mixer();
    let ev = make(3);
    let near = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let far = m.play_fev(&ev, &[("(distance)", 15.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let mid = m.play_fev(&ev, &[("(distance)", 4.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    assert!(!m.is_stopping(near) && m.is_stopping(far) && !m.is_stopping(mid));

    // JustFail (4)
    let mut m = test_mixer();
    let ev = make(4);
    let a = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let b = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let c = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    });
    assert!(c.is_empty() && !m.is_stopping(a) && !m.is_stopping(b));

    // JustFailIfQuietest (5)
    let mut m = test_mixer();
    let ev = make(5);
    let near = m.play_fev(&ev, &[("(distance)", 1.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let mid = m.play_fev(&ev, &[("(distance)", 5.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    })[0];
    let quieter = m.play_fev(&ev, &[("(distance)", 15.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    });
    assert!(quieter.is_empty() && !m.is_stopping(near) && !m.is_stopping(mid));
    let louder = m.play_fev(&ev, &[("(distance)", 2.0)], EventOwner::Manager, false, |_, _| {
        test_spec()
    });
    assert_eq!(louder.len(), 1);
    assert!(!m.is_stopping(near) && m.is_stopping(mid) && !m.is_stopping(louder[0]));
}

/// `Template.max_spawned` lets a `Repeat::Spawn` definition overlap up to `max_spawned` concurrent waves and stops
/// spawning once all slots are busy.
#[test]
fn template_max_spawned_allows_overlapping_waves_up_to_cap() {
    let mut mixer = test_mixer();
    let mut event = loop_event("amb/forest");
    let proj = Arc::make_mut(&mut event.fev);
    let e = &mut proj.events[0].event;
    e.simple = false;
    e.layers[0].instances[0].unknown1 = 1;
    let tpl = &mut proj.project.templates[0];
    tpl.spawn_min = 100;
    tpl.spawn_max = 100;
    tpl.max_spawned = 3;

    let ids = mixer.play_fev(&event, &[], EventOwner::Caller, true, |_, _| test_spec());
    assert_eq!(ids.len(), 3);
    let active = |m: &Mixer| ids.iter().filter(|&&id| m.is_loading(id)).count();
    assert_eq!(active(&mixer), 1);

    let mut ended = Vec::new();
    mixer.step_events(0.1, &Listener::default(), &mut ended);
    assert_eq!(active(&mixer), 2);
    mixer.step_events(0.1, &Listener::default(), &mut ended);
    assert_eq!(active(&mixer), 3);
    mixer.step_events(0.2, &Listener::default(), &mut ended);
    assert_eq!(active(&mixer), 3);
    assert!(ended.is_empty());
}

/// `EclipseGame::InitializeSound` (0x00404260): `AudioOptions.SoundDisabled = 1` mutes movie audio alongside SFX,
/// music, and dialog.
#[test]
fn sound_disabled_mutes_movie_sound_in_volumes() {
    use paragon_core::gui::panels::options::Options;

    let mut options = Options::from_texts(None, None);
    assert!(Volumes::from_options(&options).movie_sound);
    options.set("AudioOptions.SoundDisabled", "1");
    let muted = Volumes::from_options(&options);
    assert!(!muted.movie_sound);
    assert_eq!((muted.effects, muted.music, muted.dialog), (0.0, 0.0, 0.0));
}

/// `Settings::Reset` (0x005B8DF0) and `Settings::Load` (0x005B5F20): when `sound_settings` row 20 is absent,
/// `limit_surround_51` defaults to `true`; an explicit row 20 of `0` clears it.
#[test]
fn read_sound_settings_defaults_limit_surround_51_true_when_row_20_absent() {
    use crate::scripting::install_data::test_table;
    use paragon_formats::gda::Cell::{Float, Int, Text};

    let dir = std::env::temp_dir().join(format!("paragon-sound-settings-row20-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let index = paragon_assets::Index::build(&dir, None, None).unwrap();
    assert!(read_sound_settings(&index).limit_surround_51);

    index.add_virtual_file(
        "test",
        "m2da_base.gda",
        test_table(&["ID", "Worksheet"], &[&[Int(273), Text("sound_settings".into())]]),
    );
    index.add_virtual_file(
        "test",
        "sound_settings.gda",
        test_table(&["ID", "Value"], &[&[Int(20), Float(0.0)]]),
    );
    assert!(!read_sound_settings(&index).limit_surround_51);
    let _ = std::fs::remove_dir_all(&dir);
}

/// `SoundManager::SyncProjects` (0x005B8630): ducking reloads `audio_categories.fev` category volumes and hierarchy
/// whenever `mixer.bank` is replaced on a campaign switch.
#[test]
fn ducking_reloads_audio_categories_when_mixer_bank_changes() {
    let bank_with_volume = |vol: f32| {
        let bank = Arc::new(SoundBank::new(std::path::Path::new("")));
        let mut project = event_named("audio_categories/CustomDucking/Placeholder", &[]).fev;
        Arc::make_mut(&mut project).project.categories =
            category("master", 1.0, vec![category("footsteps", vol, vec![])]);
        bank.cache_test_project("audio_categories", project);
        bank
    };

    let mut mixer = test_mixer();
    mixer.bank = bank_with_volume(0.5);
    let mut app = ducking_app(mixer);
    app.update();
    assert_eq!(
        app.world().resource::<Mixer>().category_volumes.get("footsteps"),
        Some(&0.5)
    );

    {
        let mut mixer = app.world_mut().resource_mut::<Mixer>();
        mixer.bank = bank_with_volume(0.25);
        mixer.bank_generation += 1;
    }
    app.update();
    assert_eq!(
        app.world().resource::<Mixer>().category_volumes.get("footsteps"),
        Some(&0.25)
    );
}

/// `SoundManager::Update` (0x005BD970) resets `"cutscene"` on 2-D events too, and `SetEventProperties` (0x005BEC30)
/// preserves authored `min_distance` values down to `0.0` without clamping to `1.0`.
#[test]
fn restore_scales_resets_2d_cutscene_parameter_and_preserves_sub_1m_min_distance() {
    use paragon_core::audio::event::MODE_3D;

    let mut mixer = test_mixer();
    mixer.mode = GameMode::Cutscene;

    // 2-D event with a `"cutscene"` parameter.
    let mut ev2d = loop_event("fx/two_d");
    {
        let e = &mut Arc::make_mut(&mut ev2d.fev).events[0].event;
        e.mode = 0;
        e.parameters = event_named("fx/two_d", &["cutscene"]).event().parameters.clone();
    }
    mixer.bank.cache_test_project("fx", ev2d.fev);
    let ids = crate::audio::creature_sound::start_event(
        &mut mixer,
        &Listener::default(),
        crate::audio::creature_sound::StartEvent {
            path: "fx/two_d",
            at: Vec3::ZERO,
            attenuated: true,
            keep: false,
            owner: EventOwner::Manager,
            cutscene_scale: true,
            values: &[],
            what: "test",
        },
    );
    let id = ids[0];
    assert_eq!(mixer.timelines[&id].parameter_value("cutscene"), Some(1.0));
    mixer.mode = GameMode::Explore;
    mixer.restore_scales();
    assert_eq!(mixer.timelines[&id].parameter_value("cutscene"), Some(0.0));

    // 3-D event with `min_distance = 0.25`.
    let mut ev3d = loop_event("near/three_d");
    {
        let e = &mut Arc::make_mut(&mut ev3d.fev).events[0].event;
        e.mode = MODE_3D;
        e.min_distance = 0.25;
        e.max_distance = 10.0;
    }
    mixer.bank.cache_test_project("near", ev3d.fev);
    let ids = crate::audio::creature_sound::start_event(
        &mut mixer,
        &Listener::default(),
        crate::audio::creature_sound::StartEvent {
            path: "near/three_d",
            at: Vec3::X,
            attenuated: true,
            keep: false,
            owner: EventOwner::Manager,
            cutscene_scale: false,
            values: &[],
            what: "test",
        },
    );
    let min = mixer.voices[&ids[0]].spec.spatial.as_ref().unwrap().min;
    assert_eq!(min, 0.25);
}

/// Pre-`FrameStep` audio delta snapshots let `Update` and `PostUpdate` audio systems consume the identical frame delta,
/// while falling back to `Time<Frame>::delta_secs()` in standalone tests where `ModeUpdateSet` has not run.
#[test]
fn sound_frame_dt_uses_snapshot_or_falls_back_to_frame_time() {
    let mut time = Time::<crate::frame::Frame>::default();
    time.advance_by(Duration::from_millis(25));
    assert!((SoundFrameDt::delta_secs(None, &time) - 0.025).abs() < 1e-6);
    assert!((SoundFrameDt::delta_secs(Some(&SoundFrameDt(None)), &time) - 0.025).abs() < 1e-6);
    assert!((SoundFrameDt::delta_secs(Some(&SoundFrameDt(Some(0.04))), &time) - 0.04).abs() < 1e-6);
}

/// `CContent_FMOD::LoadEvent` (`0x005C3390`, `DAODecomp/src/Audio/CContent_FMOD.cpp:2647`) and
/// `SoundManager::Start` (`SoundManager.cpp:2033`): child FEV categories stored as `"parent/child"` resolve to their
/// leaf names so child and parent ducks, pauses, and `cutscene_start` exclusions match.
#[test]
fn child_category_paths_resolve_to_leaf_names_for_ducks_pauses_and_cutscene_start() {
    use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF};

    let tree = category(
        "master",
        1.0,
        vec![
            category("vfxambient", 1.0, vec![category("vfxamb_combat", 1.0, vec![])]),
            category("dog_main", 1.0, vec![category("dog_ambient", 1.0, vec![])]),
        ],
    );

    // 1. `"vfxambient/vfxamb_combat"` resolves to `"vfxamb_combat"`: ducked by OnCombatMusic (`vfxamb_combat`) and by
    //    parent `vfxambient` ducks, paused by both, and widened by `cutscene_start`.
    for duck_order in ["#duck:vfxamb_combat,1,1,1,-20", "#duck:vfxambient,1,1,1,-20"] {
        let mut app = category_app(tree.clone(), &[duck_order]);
        let id = {
            let mut mixer = app.world_mut().resource_mut::<Mixer>();
            mixer.mode = GameMode::Cutscene;
            mixer.settings.conversation_scale = Some(2.0);
            let mut ev = loop_event("fx/torch");
            {
                let e = &mut Arc::make_mut(&mut ev.fev).events[0].event;
                e.mode = MODE_3D | MODE_CUSTOM_ROLLOFF;
                e.category = "vfxambient/vfxamb_combat".into();
            }
            mixer.bank.cache_test_project("fx", ev.fev);
            let id = crate::audio::creature_sound::start_event(
                &mut mixer,
                &Listener::default(),
                crate::audio::creature_sound::StartEvent {
                    path: "fx/torch",
                    at: Vec3::ZERO,
                    attenuated: true,
                    keep: true,
                    owner: EventOwner::Manager,
                    cutscene_scale: true,
                    values: &[],
                    what: "test",
                },
            )[0];
            assert_eq!(mixer.voices[&id].spec.category, "vfxamb_combat");
            assert_eq!(mixer.voices[&id].spec.spatial.as_ref().unwrap().scale, 2.0);
            mixer.voices.get_mut(&id).unwrap().state = State::Live(sounding(Entity::PLACEHOLDER, 60.0));
            id
        };
        app.update();
        assert_eq!(gains(&app, id), [0.1; 2], "duck order {duck_order} must reach leaf");
    }

    // 2. `"dog_main/dog_ambient"` resolves to `"dog_ambient"`: ducked by OnCutscene (`dog_ambient` and parent
    //    `dog_main`) and NOT widened by `cutscene_start` (`SoundManager.cpp:2033`).
    for duck_order in ["#duck:dog_ambient,1,1,1,-20", "#duck:dog_main,1,1,1,-20"] {
        let mut app = category_app(tree.clone(), &[duck_order]);
        let id = {
            let mut mixer = app.world_mut().resource_mut::<Mixer>();
            mixer.mode = GameMode::Cutscene;
            mixer.settings.conversation_scale = Some(2.0);
            let mut ev = loop_event("dog/pant");
            {
                let e = &mut Arc::make_mut(&mut ev.fev).events[0].event;
                e.mode = MODE_3D | MODE_CUSTOM_ROLLOFF;
                e.category = "dog_main/dog_ambient".into();
            }
            mixer.bank.cache_test_project("dog", ev.fev);
            let id = crate::audio::creature_sound::start_event(
                &mut mixer,
                &Listener::default(),
                crate::audio::creature_sound::StartEvent {
                    path: "dog/pant",
                    at: Vec3::ZERO,
                    attenuated: true,
                    keep: true,
                    owner: EventOwner::Manager,
                    cutscene_scale: true,
                    values: &[],
                    what: "test",
                },
            )[0];
            assert_eq!(mixer.voices[&id].spec.category, "dog_ambient");
            assert_eq!(
                mixer.voices[&id].spec.spatial.as_ref().unwrap().scale,
                1.0,
                "dog_ambient must not be widened by cutscene_start"
            );
            mixer.voices.get_mut(&id).unwrap().state = State::Live(sounding(Entity::PLACEHOLDER, 60.0));
            id
        };
        app.update();
        assert_eq!(
            gains(&app, id),
            [0.1; 2],
            "duck order {duck_order} must reach dog_ambient"
        );
    }
}

/// `CContent_FMOD::ApplyVolumeAndPitch` (`0x005C3D10`) and `fmod_event.dll` (`0x1000f850`, `0x10011b7f..0x10011bad`,
/// `0x1002eb1e..0x1002eb71`): `spec.pitch` and `duck_pitch` are in raw FMOD pitch units (`1.0 = 4.0` octaves), while
/// `random_pitch` is already stored in octaves and must not be multiplied by `4.0` a second time.
#[test]
fn raw_fmod_pitch_scales_four_octaves_per_unit_without_double_scaling_randomization() {
    // 1. Raw `spec.pitch = +0.25` (+1 octave) yields 2.0x playback speed.
    let mut mixer = test_mixer();
    let mut ev = loop_event("pitch/plus_octave");
    Arc::make_mut(&mut ev.fev).events[0].event.pitch = 0.25;
    mixer.bank.cache_test_project("pitch", ev.fev);
    let id = crate::audio::creature_sound::start_event(
        &mut mixer,
        &Listener::default(),
        crate::audio::creature_sound::StartEvent {
            path: "pitch/plus_octave",
            at: Vec3::ZERO,
            attenuated: false,
            keep: true,
            owner: EventOwner::Manager,
            cutscene_scale: false,
            values: &[],
            what: "test",
        },
    )[0];
    assert_eq!(mixer.voices[&id].spec.pitch, 0.25);
    let mut app = driven(mixer);
    app.world_mut()
        .resource_mut::<Mixer>()
        .voices
        .get_mut(&id)
        .unwrap()
        .state = State::Live(sounding(Entity::PLACEHOLDER, 60.0));
    app.update();
    let speed = live(app.world().resource::<Mixer>(), id).controls.speed();
    assert!(
        (speed - 2.0).abs() < 1e-6,
        "raw +0.25 pitch must be 2.0x speed, got {speed}"
    );

    // 2. Event + template raw pitch (+0.125 + +0.125 = +0.25 raw = +1.0 octave) combined with `random_pitch` (+0.5
    //    octaves) yields 2^1.5, proving `random_pitch` is not multiplied by 4 a second time.
    let mut mixer = test_mixer();
    let mut ev = loop_event("pitch/event_plus_template");
    {
        let proj = Arc::make_mut(&mut ev.fev);
        proj.events[0].event.pitch = 0.125;
        proj.project.templates[0].pitch = 0.125;
    }
    mixer.bank.cache_test_project("pitch", ev.fev);
    let id = crate::audio::creature_sound::start_event(
        &mut mixer,
        &Listener::default(),
        crate::audio::creature_sound::StartEvent {
            path: "pitch/event_plus_template",
            at: Vec3::ZERO,
            attenuated: false,
            keep: true,
            owner: EventOwner::Manager,
            cutscene_scale: false,
            values: &[],
            what: "test",
        },
    )[0];
    mixer.voices.get_mut(&id).unwrap().random_pitch = 0.5;
    let mut app = driven(mixer);
    app.world_mut()
        .resource_mut::<Mixer>()
        .voices
        .get_mut(&id)
        .unwrap()
        .state = State::Live(sounding(Entity::PLACEHOLDER, 60.0));
    app.update();
    let speed = live(app.world().resource::<Mixer>(), id).controls.speed();
    let expected = 2.0_f32.powf(1.5);
    assert!(
        (speed - expected).abs() < 1e-5,
        "raw 0.25 (+1 oct) + random 0.5 oct must be {expected}, got {speed}"
    );

    // 3. Raw duck pitch `-0.2` yields `2^(-0.8)` speed (Storm of the Century pitch duck).
    let root = category("master", 1.0, vec![category("vfx", 1.0, vec![])]);
    let mut app = category_app(root, &["#duck:vfx,1,1,1,0,-0.2"]);
    let id = sounding_in(&mut app, "vfx", 60.0);
    app.update();
    let speed = live(app.world().resource::<Mixer>(), id).controls.speed();
    let expected = 2.0_f32.powf(-0.8);
    assert!(
        (speed - expected).abs() < 1e-6,
        "raw -0.2 duck pitch must yield 2^(-0.8) = {expected}, got {speed}"
    );
}

/// A live non-looping sound driven by a hardware audio stream must not end early when main-thread `live.age` exceeds
/// `live.seconds` (e.g. during a frame hitch); it stays alive until the audio thread marks `controls.is_finished()`.
#[test]
fn non_looping_voice_with_hardware_clock_waits_for_audio_thread_completion() {
    let mut mixer = test_mixer();
    let id = mixer.play(test_spec());
    let live_state = sounding(Entity::PLACEHOLDER, 0.01);
    let controls = live_state.controls.clone();
    mixer.voices.get_mut(&id).unwrap().state = State::Live(live_state);
    let listener = Listener::default();
    let volumes = Volumes::default();
    let ducks = Default::default();
    let pitches = Default::default();
    let category_volumes = Default::default();
    let paused = Default::default();
    let tree = Default::default();
    let frame = super::voice::CategoryFrame {
        ducks: &ducks,
        pitches: &pitches,
        volumes: &category_volumes,
        paused: &paused,
        tree: &tree,
    };

    // Advance well past `live.seconds` (0.01 s): while `controls.is_finished()` is false the voice remains live.
    let step = mixer
        .voices
        .get_mut(&id)
        .unwrap()
        .step_live(id, 0.5, 0.0, &listener, &volumes, &frame, true);
    assert!(
        matches!(step, super::voice::Step::Playing(_)),
        "voice must not be cut off early while hardware stream is still playing"
    );

    // Once the audio thread marks the wave finished, `step_live` ends the voice cleanly.
    controls.mark_finished();
    let step = mixer
        .voices
        .get_mut(&id)
        .unwrap()
        .step_live(id, 0.016, 0.0, &listener, &volumes, &frame, true);
    assert!(
        matches!(step, super::voice::Step::Ended),
        "voice must end once audio thread reports finished"
    );
}

/// Regression test for #660 (`mnp100cs_loghain_event_1` / `mnp100cs_loghain_event_3`):
/// `VOconversation` cutscene lines (`cutscene_loghain_1/VO/233639_m`, etc.) use `MODE_3D | MODE_CUSTOM_ROLLOFF`
/// with a `(distance)` parameter `[0, 30]` and a flat `1.0` volume envelope, while their `MASTER` actor can sit
/// beyond 30 m from the cutscene camera (31.9 m in `loghain_event_1`, 819 m in `loghain_event_3`). FMOD clamps
/// `(distance)` to `[min, max]` (`fmod_event.dll` `0x1001d160`) and evaluates the distance envelope at `1.0`
/// (`0x10009770`, `0x1000f338`), so the voice must start loading, stay audible, and stay un-muffled.
#[test]
fn custom_rolloff_vo_with_nonzero_floor_plays_and_stays_audible_past_max_distance() {
    use paragon_core::audio::event::{MODE_3D, MODE_CUSTOM_ROLLOFF};
    use paragon_formats::fev;

    let mut mixer = test_mixer();
    cache_test_sound(&mixer);
    let mut ev = loop_event("cutscene_loghain_1/VO/233639_m");
    {
        let params = event_named("cutscene_loghain_1/VO/233639_m", &["(distance)"])
            .event()
            .parameters
            .clone();
        let e = &mut Arc::make_mut(&mut ev.fev).events[0].event;
        e.parameters = params;
        e.category = "VOconversation".into();
        e.mode = MODE_3D | MODE_CUSTOM_ROLLOFF;
        e.min_distance = 0.0;
        e.max_distance = 30.0;
        e.pan_level = 0.0;
        e.parameters[0].min = 0.0;
        e.parameters[0].max = 30.0;
        e.layers[0].parameter = 0;
        e.layers[0].instances[0].start = 0.0;
        e.layers[0].instances[0].length = 1.0;
        e.layers[0].envelopes.push(fev::Envelope {
            parameter: -1,
            dsp: String::new(),
            unknown1: 0,
            flags: 0x0c,
            unknown2: 0,
            points: vec![
                fev::EnvelopePoint {
                    x: 0.0,
                    y: 1.0,
                    curve: 1,
                },
                fev::EnvelopePoint {
                    x: 1.0,
                    y: 1.0,
                    curve: 1,
                },
            ],
            unknown3: [0, 0],
        });
    }

    // Listener at 819 m from actor (matches mnp100cs_loghain_event_3's CamAnora -> MASTER distance).
    let listener = Listener {
        at: Vec3::new(819.0, 0.0, 0.0),
        right: Vec3::X,
        forward: Vec3::Y,
        placed: true,
    };
    let ids = crate::audio::creature_sound::start_voice(&mut mixer, &listener, Some(&ev), Vec3::ZERO, "")
        .expect("voice past 30 m must still start");
    let id = ids[0];
    assert!(
        mixer.is_loading(id),
        "clamped (distance) parameter must keep full-range [0, 1] layer active and start loading"
    );
    let source = mixer.voices[&id].spec.spatial.as_ref().expect("3D spatial voice");
    assert!(!source.occludable, "VOconversation must remain non-occludable");
    assert_eq!(
        audibility(source, &listener, 1.0, 0.0),
        1.0,
        "flat 1.0 custom-rolloff volume envelope must remain full gain beyond 30 m"
    );

    // Drive once as a live voice to confirm non-occludable dialogue isn't air-absorbed at 819 m.
    let mut app = driven(mixer);
    *app.world_mut().resource_mut::<Listener>() = listener;
    let entity = app.world_mut().spawn_empty().id();
    app.world_mut()
        .resource_mut::<Mixer>()
        .voices
        .get_mut(&id)
        .unwrap()
        .state = State::Live(sounding(entity, 5.0));
    app.update();
    let m = app.world().resource::<Mixer>();
    assert_eq!(
        live(m, id).controls.dry_lowpass(),
        0.0,
        "non-occludable VOconversation must not be muffled by distance air absorption"
    );
    let [l, r, ..] = live(m, id).controls.get();
    assert!(l > 0.5 && r > 0.5, "expected audible stereo output, got [{l}, {r}]");
}

/// Regression test for #673 (`gwb110_flash4_final_fight/VO/370007_m`): a demon's line is two one-shot layers, the
/// second over the whole of `demon_spacialize`, a parameter that starts again every 10 s (velocity 0.1, flags 8).
/// FMOD starts a one-shot once, and again only after an update that finds the parameter outside its interval and not
/// across it (`fmod_event.dll` `0x100186a6..0x100186c8`, `0x100189c9..0x100189d5`), which an interval as long as the
/// range never gives: the line plays once and its instance ends.
#[test]
fn a_one_shot_over_a_whole_looping_parameter_plays_once_and_ends() {
    let (mut mixer, id) = one_shot_on_a_looping_parameter(0.0, 1.0);
    let mut ended = Vec::new();
    let mut starts = 0;
    for _ in 0..250 {
        mixer.step_events(0.1, &Listener::default(), &mut ended);
        if mixer
            .voices
            .get(&id)
            .is_some_and(|v| !matches!(v.state, State::Dormant))
        {
            starts += 1;
            // Its wave has played out.
            mixer.voices.get_mut(&id).unwrap().state = State::Dormant;
        }
    }
    assert_eq!(starts, 1, "the wrap must not start the line again");
    assert!(ended.contains(&id), "nothing more can play: the instance ends");
}

/// A one-shot over part of a looping parameter (`tower_level_3/sfx_hugefoot_sgl`'s `ogre on/off`) is armed again while
/// the parameter is outside its interval, and starts once in each cycle (`fmod_event.dll` `0x100186a6..0x100186c8`).
#[test]
fn a_one_shot_over_part_of_a_looping_parameter_starts_once_each_cycle() {
    let (mut mixer, id) = one_shot_on_a_looping_parameter(0.25, 0.5);
    let mut ended = Vec::new();
    let mut starts = 0;
    // Two and a half cycles of 10 s.
    for _ in 0..250 {
        mixer.step_events(0.1, &Listener::default(), &mut ended);
        if !matches!(mixer.voices[&id].state, State::Dormant) {
            starts += 1;
            mixer.voices.get_mut(&id).unwrap().state = State::Dormant;
        }
    }
    assert_eq!(starts, 3);
    assert!(ended.is_empty(), "the next cycle plays it again");
}

/// `SoundManager::Update` (0x005BD880, 0x005BDA13..0x005BDB10): an instance the manager owns is deleted at its first
/// silent frame, whatever its parameters may still bring, so a cut's line let go to play out (`~ActionSpeakLine`
/// 0x007D9760, `PinProject` 0x005BAF30) is never spoken again (#673).
#[test]
fn a_line_let_go_by_its_cut_ends_at_its_first_silence() {
    let (mut mixer, id) = one_shot_on_a_looping_parameter(0.0, 0.5);
    let mut ended = Vec::new();
    mixer.step_events(1.0, &Listener::default(), &mut ended);
    mixer.pin_event(id);
    mixer.step_events(1.0, &Listener::default(), &mut ended);
    assert!(ended.is_empty(), "it plays out");
    mixer.voices.get_mut(&id).unwrap().state = State::Dormant;
    mixer.step_events(0.1, &Listener::default(), &mut ended);
    assert_eq!(ended, [id]);
}

/// `SoundManager::Update` (0x005BD880, 0x005BDA34..0x005BDA50): an instance that has not sounded yet is given 2 s.
#[test]
fn a_managers_instance_never_heard_is_deleted_after_two_seconds() {
    let (mut mixer, id) = one_shot_on_a_looping_parameter(0.9, 0.1);
    mixer.pin_event(id);
    let mut ended = Vec::new();
    mixer.step_events(1.9, &Listener::default(), &mut ended);
    assert!(ended.is_empty());
    mixer.step_events(0.1, &Listener::default(), &mut ended);
    assert_eq!(ended, [id]);
}

/// An event of one one-shot layer over `[start, start + length]` of a parameter that covers its range every 10 s and
/// starts again.
fn one_shot_on_a_looping_parameter(start: f32, length: f32) -> (Mixer, VoiceId) {
    use paragon_core::audio::event_parameters::PARAMETER_LOOPS;

    let mut mixer = test_mixer();
    cache_test_sound(&mixer);
    let mut event = loop_event("fixture/loop");
    let parameters = event_named("fixture/loop", &["demon_spacialize"])
        .event()
        .parameters
        .clone();
    let design = &mut Arc::make_mut(&mut event.fev).events[0].event;
    design.parameters = parameters;
    design.parameters[0].velocity = 0.1;
    design.parameters[0].flags = PARAMETER_LOOPS;
    design.layers[0].parameter = 0;
    let instance = &mut design.layers[0].instances[0];
    instance.start = start;
    instance.length = length;
    instance.unknown1 = 1;
    let ids = mixer.play_fev(&event, &[], EventOwner::Caller, true, |_, _| test_spec());
    let id = ids[0];
    (mixer, id)
}
