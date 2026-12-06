//! The audio area's contract (scratch-tools/pages/audio.md, part 5): what a script, a player or a save can observe of
//! the sound, one test a property, at core's boundary, each naming the exe's addresses. A property marked exact is an
//! integer, a tie, a threshold or an order; one marked to a tolerance is a continuous value.

use crate::audio::categories::{category_is_paused, duck_gain};
use crate::audio::ducking::{CategoryDucking, Ducking, ON_CUTSCENE, ON_DEATH, ON_GAME_LOADING, ON_GAME_PAUSE};
use crate::audio::event::{MusicOrder, music_order};
use crate::audio::mixer::{SoundSettings, pause_names, slider_gain, voice_category_gain};
use crate::audio::music_controller::{COMBAT_AFTER_SCENE_S, MusicController};
use crate::audio::music_ducks::stop_sound_matches;
use crate::audio::music_theme::{COMBAT, DEATH, MAIN, ThemeState};
use crate::audio::music_volume_trigger::{MusicRegion, MusicRegions, MusicStateOrder, MusicVolumeTrigger};
use crate::audio::playback_limits::{LIMITED_MIN_FADE_IN_MS, LimitOrder, limited_fade_in_ms, update_playback_limits};
use crate::audio::reverb_groups::ReverbGroups;
use crate::audio::reverb_regions::{AreaReverb, ReverbRegion, ReverbRegionKind};
use crate::audio::sound_object::{ActiveOrder, SoundObjectState};
use crate::audio::tests_support::{FakeMusicHost, at, square_at};
use crate::audio::voice::{ambient_vo_full, refuses_ambient_vo, update_ambient_vo_count};
use crate::gui::GameMode;
use crate::math::{Vec2, Vec3};

const TOLERANCE: f32 = 1e-4;

/// The `#duck:` orders of a voice line's event (`bhm100_jowan/VO/36451_m`'s), started and stopped by its source key.
fn ducking_of(orders: &[&str]) -> (Ducking<u32>, Vec<crate::audio::ducking::DuckOrder>) {
    let orders = orders
        .iter()
        .filter_map(|name| crate::audio::ducking::parse_duck_order(name))
        .collect();
    (Ducking::default(), orders)
}

/// 1 (to a tolerance; the order of the stages exact). `#duck:music,500,0,2000,-6`: while its event plays the music
/// falls linearly to 10^(-6/20) over 0.5 s, stays until the event stops, and comes back linearly over 2 s; of two ducks
/// on a category the smaller gain stands, built again from 1 each frame; a released duck is kept until it is done
/// (`SoundDuck::Update` 0x005B6270, `OnStart` 0x005B6240, `UpdateDucking` 0x005BD220, `UpdateDucks` 0x005B90E0, the
/// manager's keeping 0x005BDB80).
#[test]
fn a_duck_lowers_its_category_while_its_event_plays_and_releases_after() {
    let (mut ducking, orders) = ducking_of(&["#duck:music,500,0,2000,-6"]);
    ducking.start(1, || orders.clone());
    let floor = 10f32.powf(-6.0 / 20.0);
    let music = |gains: &std::collections::HashMap<String, f32>| duck_gain("music", gains);
    let half = music(&ducking.step(&[1], 0.25));
    assert!(
        (half - (1.0 - (1.0 - floor) * 0.5)).abs() < TOLERANCE,
        "half the attack: {half}"
    );
    for _ in 0..4 {
        ducking.step(&[1], 0.25);
    }
    assert!(
        (music(&ducking.step(&[1], 0.25)) - floor).abs() < TOLERANCE,
        "held while it plays"
    );
    assert!(
        (music(&ducking.step(&[], 0.1)) - floor).abs() < TOLERANCE,
        "the hold of 0 ends"
    );
    let released = music(&ducking.step(&[], 1.0));
    assert!(
        (released - (floor + (1.0 - floor) * 0.5)).abs() < TOLERANCE,
        "half the release: {released}"
    );
    assert!(ducking.is_running(&1), "kept while it releases");
    ducking.step(&[], 1.5);
    assert!(!ducking.is_running(&1), "done");
    // Two ducks on one category: the smaller gain stands.
    let (mut two, _) = ducking_of(&[]);
    let deep = crate::audio::ducking::parse_duck_order("#duck:ambient,0,0,0,-20");
    let shallow = crate::audio::ducking::parse_duck_order("#duck:ambient,0,0,0,-3");
    two.start(1, || deep.into_iter().collect());
    two.start(2, || shallow.into_iter().collect());
    two.step(&[1, 2], 0.1);
    let gains = two.step(&[1, 2], 0.1);
    assert!((duck_gain("ambient", &gains) - 0.1).abs() < TOLERANCE);
}

/// 2 (exact). The game mode's ducking events start as the mode is entered and stop as it is left, dialog and cutscene
/// one for both (`UpdateDucking` 0x005BD220); the pause in explore, combat, death, dialog and cutscene plays
/// `OnGamePause`, in the interface mode holds the speech instead (`CClientExoApp::SetPaused` 0x005D6740); a category's
/// ducking event plays while one or more of its sounds are started (0x005BAE7E, 0x005B93D0, 0x005BD4A0).
#[test]
fn the_modes_the_pause_and_a_categorys_sounds_play_their_ducking_events() {
    let cases: [(&[GameMode], &[&str], &str); 5] = [
        (&[GameMode::Explore, GameMode::Dead], &[ON_DEATH], "death"),
        (
            &[GameMode::Explore, GameMode::Dialog, GameMode::Cutscene],
            &[ON_CUTSCENE],
            "dialog into a cutscene",
        ),
        (
            &[GameMode::Cutscene, GameMode::Dialog, GameMode::Explore],
            &[],
            "out of both",
        ),
        (&[GameMode::Explore, GameMode::Loading], &[ON_GAME_LOADING], "a load"),
        (&[GameMode::Loading, GameMode::Explore], &[], "after the load"),
    ];
    for (modes, playing, case) in cases {
        let mut d: Ducking<u32> = Ducking::default();
        for &mode in modes {
            d.update_ducking(mode, None, 1.0);
        }
        assert_eq!(d.music.playing(), playing, "{case}");
    }
    let mut d: Ducking<u32> = Ducking::default();
    assert_eq!(d.set_paused(true, GameMode::Combat), None);
    assert_eq!(d.music.playing(), [ON_GAME_PAUSE]);
    d.set_paused(false, GameMode::Combat);
    assert!(d.music.playing().is_empty());
    let (categories, paused) = d.set_paused(true, GameMode::Gui).expect("the speech held");
    assert!(paused && categories.contains(&"VOconversation"));
    assert!(d.music.playing().is_empty());

    let mut categories = CategoryDucking::load([
        "audio_categories/ducking/OnDeath",
        "audio_categories/CategoryDucking/combat",
    ]);
    assert_eq!(categories.sounding().count(), 0);
    categories.started("combat");
    categories.started("combat");
    categories.stopped("combat");
    assert_eq!(
        categories.sounding().collect::<Vec<_>>(),
        ["audio_categories/CategoryDucking/combat"]
    );
    categories.stopped("combat");
    assert_eq!(categories.sounding().count(), 0, "the last sound stopped");
    categories.started("ambient");
    assert_eq!(categories.sounding().count(), 0, "a category with no ducking event");
}

/// 3 (exact). `#pause:<category>` holds that category, and the categories under it, from the event's start to its stop
/// (0x005B9170, 0x005B9250, 0x005B7540; the names once each, 0x005B9750).
#[test]
fn a_pause_order_holds_its_category_and_those_under_it() {
    let names = pause_names(
        [
            "#pause:movement",
            "#pause:footsteps",
            "#pause:movement",
            "#duck:music,1,1,1,-6",
        ]
        .into_iter(),
    );
    assert_eq!(names, ["movement", "footsteps"]);
    let held = |c: &str| names.iter().any(|n| n == c);
    assert!(category_is_paused("movement", held));
    assert!(!category_is_paused("ambient", held));
}

/// 4 (exact). With the playing sounds of `VOambient`, `VOambient_ss` and `CRambient_ss` at `sound_settings` row 1, a
/// new ambient voice is refused at resolve; the count is of instances (0x005BA66C, the recount 0x005BDA86).
#[test]
fn an_ambient_voice_beyond_the_limit_is_refused() {
    let playing = [
        ("voambient", 1),
        ("voambient", 1),
        ("crambient_ss", 2),
        ("voconversation", 3),
    ];
    let count = update_ambient_vo_count(playing.into_iter());
    assert_eq!(count, 2);
    assert!(!ambient_vo_full(Some(3), count));
    assert!(ambient_vo_full(Some(2), count));
    assert!(refuses_ambient_vo("bhm_ss/VO/1_m", Some("VOambient"), true));
    assert!(
        !refuses_ambient_vo("bhm_ss/VO/1_m", Some("VOconversation"), true),
        "conversation is not counted"
    );
    assert!(!refuses_ambient_vo("bhm_ss/VO/1_m", Some("VOambient"), false));
}

/// 5 (exact). Of an event's instances under `UseMaxPlaybacksFix`, the nearest `max playbacks` sound; a farther one is
/// stopped once more than 0.5 beyond the last kept, and one within the count and within 1.1 x its max distance + 2
/// starts again; such a 3-D event that is not head-relative has a fade-in of at least 100 ms (0x005BBFF0, 0x005BAB36).
#[test]
fn only_the_nearest_instances_of_a_limited_event_sound() {
    let mut group = [
        at(Vec3::new(30.0, 0.0, 0.0), 2, true),
        at(Vec3::new(10.0, 0.0, 0.0), 2, false),
        at(Vec3::new(20.0, 0.0, 0.0), 2, true),
        at(Vec3::new(20.4, 0.0, 0.0), 2, true),
    ];
    let orders = update_playback_limits(&mut group, Vec3::new(0.0, 0.0, 0.0));
    // Sorted nearest first: 10 (silent: started again), 20 (kept), 20.4 (within 0.5 of the last kept: left), 30
    // (stopped).
    assert_eq!(orders, [LimitOrder::Stop(3), LimitOrder::Start(0)]);
    assert_eq!(limited_fade_in_ms(true, false, 34), LIMITED_MIN_FADE_IN_MS);
    assert_eq!(limited_fade_in_ms(false, false, 34), 34);
}

/// 6 (to a tolerance; the thresholds exact). A slider s gives its categories 0 dB above 9.99, (10 - s) x -3 dB down to
/// 0.01, silence at or below it and when off; each slider moves only its own categories (0x005BC2F0, 0x005B61B0,
/// 0x005B6110).
#[test]
fn each_volume_slider_sets_its_own_categories() {
    let cases = [
        (10.0, 1.0),
        (9.995, 1.0),
        (5.0, 10f32.powf(-15.0 / 20.0)),
        (0.01, 0.0),
        (0.0, 0.0),
    ];
    for (slider, gain) in cases {
        assert!((slider_gain(slider) - gain).abs() < TOLERANCE, "slider {slider}");
    }
    assert_eq!(crate::audio::voice::options_gain(true, false, 10.0), 0.0, "off");
    let (music, dialog, effects) = (0.25, 0.5, 0.75);
    assert_eq!(voice_category_gain(true, "music", music, dialog, effects), music);
    assert_eq!(
        voice_category_gain(false, "voconversation", music, dialog, effects),
        dialog
    );
    assert_eq!(
        voice_category_gain(false, "hespith_duck", music, dialog, effects),
        dialog
    );
    assert_eq!(voice_category_gain(false, "footsteps", music, dialog, effects), effects);
}

/// 7 (exact). StopSound(path) stops every live sound of exactly that path (0x005BA100); a `music` event outside the
/// group `cutscene` does not play (0x005BAC30).
#[test]
fn stop_sound_takes_the_exact_path_and_music_plays_only_from_a_cutscene() {
    use crate::audio::sound_manager::resolves_in_its_group;

    assert!(stop_sound_matches("gui/click", "gui/click"));
    assert!(!stop_sound_matches("gui/Click", "gui/click"));
    assert!(resolves_in_its_group("music/cutscene/arl220_connor_intro_swt", "music"));
    assert!(!resolves_in_its_group("music/Mage Origin/main", "music"));
    assert!(resolves_in_its_group(
        "global_amb_glo/fire_emitter/amb_ext_smfire_lp",
        "ambient"
    ));
}

/// 8 (exact). A foot sounds at most once per 560 ms of real time and foley once per 260 ms; a stealthed creature's four
/// movement sounds are at `sound_settings` row 0 (-12 dB); a small or medium creature at model level 3 makes none
/// outside conversations and cutscenes (0x006B6290, 0x006A2400, 0x007C4A80).
#[test]
fn footsteps_are_spaced_quieted_in_stealth_and_dropped_at_the_far_level() {
    use crate::game::creature_update::should_play_movement_sound;

    use crate::audio::movement_sounds::{FOLEY_GAP_MS, STEP_GAP_MS, gap_passed};
    assert!(!gap_passed(1_000, 1_000 + STEP_GAP_MS, STEP_GAP_MS));
    assert!(gap_passed(1_000, 1_001 + STEP_GAP_MS, STEP_GAP_MS));
    assert!(gap_passed(1_000, 1_001 + FOLEY_GAP_MS, FOLEY_GAP_MS));
    let settings = SoundSettings::from_values(Some(-12.0), None, None, None, None);
    assert_eq!(settings.stealth_db, Some(-12.0));
    assert!(!should_play_movement_sound("Medium", 3, GameMode::Explore));
    assert!(should_play_movement_sound("Medium", 3, GameMode::Cutscene));
    assert!(should_play_movement_sound("Large", 3, GameMode::Explore));
    assert!(should_play_movement_sound("Small", 2, GameMode::Explore));
}

/// 9 (exact). An unforced line waits while the creature's voice plays (entry 18 always forced); a line of an entry with
/// several is never the one played last from it, across a refill (0x006B5740, 0x005B8890, 0x005B8970).
#[test]
fn a_sound_set_line_is_forced_for_death_and_never_repeats() {
    use crate::audio::sound_set::{SOUND_SET_COMBAT_DEATH, SoundSetBags, for_script_play_sound_set_gate};
    assert_eq!(for_script_play_sound_set_gate(3, false, true, "ss_x"), None);
    assert_eq!(
        for_script_play_sound_set_gate(SOUND_SET_COMBAT_DEATH, false, true, "ss_x"),
        Some(true)
    );
    let mut bags = SoundSetBags::default();
    assert!(bags.load_project("ss_x", true));
    let mut randoms = crate::random::Randoms::default();
    let mut last = None;
    for _ in 0..20 {
        let line = bags.pick_random_sound_set_entry(&mut randoms, "ss_x", 3).or_else(|| {
            bags.add_sound_set_entries("ss_x", 3, &[11, 12, 13]);
            bags.pick_random_sound_set_entry(&mut randoms, "ss_x", 3)
        });
        assert!(line.is_some());
        assert_ne!(line, last, "the line played last");
        last = line;
    }
}

/// A controller with the theme `music/town` loaded and at rest in the interface mode (no track asked).
fn town_controller(host: &mut FakeMusicHost) -> MusicController {
    let mut music = MusicController::default();
    music.set_theme("music\\town", host);
    for _ in 0..10 {
        music.update(GameMode::Gui, 0.1, host);
    }
    music
}

/// Frames of 100 ms in `mode` until the theme is at rest, at most 30 s.
fn settle(music: &mut MusicController, host: &mut FakeMusicHost, mode: GameMode) {
    for _ in 0..300 {
        host.tick(100);
        music.update(mode, 0.1, host);
        let theme = music.theme().expect("a theme");
        if matches!(theme.state(), ThemeState::Playing | ThemeState::Stopped) && theme.pending_track().is_empty() {
            return;
        }
    }
}

/// 10 (exact). An area's `MusicPreset` is the theme: the same name lets the music run on untouched; an empty one stops
/// it; another changes theme and the mode's track is asked again (0x0067C160, 0x005BB510, 0x005C1010).
#[test]
fn an_areas_music_preset_is_the_theme() {
    let mut host = FakeMusicHost::town();
    let mut music = town_controller(&mut host);
    settle(&mut music, &mut host, GameMode::Explore);
    assert!(host.plays(MAIN));
    let starts = host.named(MAIN).map(|e| e.starts);
    music.set_theme("music\\town", &mut host);
    settle(&mut music, &mut host, GameMode::Explore);
    assert_eq!(host.named(MAIN).map(|e| e.starts), starts, "the same theme runs on");
    music.set_theme("", &mut host);
    music.update(GameMode::Explore, 0.1, &mut host);
    assert!(!host.plays(MAIN), "an empty preset stops the music");
    assert_eq!(music.theme_name(), Some("music\\town"), "the name kept");
    music.set_theme("music/_menu", &mut host);
    settle(&mut music, &mut host, GameMode::Explore);
    assert!(host.log.contains(&"load music/_menu".to_owned()));
    assert!(host.plays(MAIN), "the mode's track asked again in the new theme");
}

/// 11 (exact). A mode change asks for its track: combat `combat` (6.0 s later coming from the interface, a conversation
/// or a cutscene, cancelled by a mode change), explore and pregame `main`, dialog and cutscene `main` unless one comes
/// from the other, dead `death`, character creation `chargen`, any other mode nothing (0x005BB630). A `#music:` order
/// asks for its track at once or after its delay, and with n above 0 hands back to `main` (0x005B9750, 0x005B70C0).
#[test]
fn the_game_mode_asks_for_its_track() {
    let cases: [(&[GameMode], &str); 9] = [
        (&[GameMode::Combat], COMBAT),
        (&[GameMode::Combat, GameMode::Explore], MAIN),
        (&[GameMode::Combat, GameMode::Pregame], MAIN),
        (&[GameMode::Combat, GameMode::Dialog], MAIN),
        (&[GameMode::Combat, GameMode::Cutscene, GameMode::Dialog], MAIN),
        (&[GameMode::Dead], DEATH),
        (&[GameMode::CharGen], "chargen"),
        (&[GameMode::Combat, GameMode::FlyCam], COMBAT),
        (&[GameMode::Combat, GameMode::Movie], COMBAT),
    ];
    for (modes, track) in cases {
        let mut host = FakeMusicHost::town();
        let mut music = town_controller(&mut host);
        settle(&mut music, &mut host, GameMode::Explore);
        for &mode in modes {
            settle(&mut music, &mut host, mode);
        }
        let current = music.theme().map(|t| t.current_track().to_owned());
        assert_eq!(current.as_deref(), Some(track), "explore then {modes:?}");
    }
    // Combat after a conversation waits six seconds of combat; a mode change in them cancels it.
    let mut host = FakeMusicHost::town();
    let mut music = town_controller(&mut host);
    settle(&mut music, &mut host, GameMode::Explore);
    music.update(GameMode::Dialog, 0.1, &mut host);
    music.update(GameMode::Combat, 0.1, &mut host);
    for _ in 0..((COMBAT_AFTER_SCENE_S / 0.1) as usize - 2) {
        music.update(GameMode::Combat, 0.1, &mut host);
    }
    assert_eq!(
        music.theme().map(super::music_theme::Theme::current_track),
        Some(MAIN),
        "not yet"
    );
    for _ in 0..80 {
        host.tick(100);
        music.update(GameMode::Combat, 0.1, &mut host);
    }
    assert_eq!(
        music.theme().map(super::music_theme::Theme::current_track),
        Some(COMBAT)
    );
    settle(&mut music, &mut host, GameMode::Dialog);
    music.update(GameMode::Combat, 0.1, &mut host);
    for _ in 0..100 {
        music.update(GameMode::Gui, 0.1, &mut host);
    }
    assert_eq!(
        music.theme().map(super::music_theme::Theme::current_track),
        Some(MAIN),
        "the wait cancelled"
    );
    // A line's `#music:bhm_mage_end,1,500`: after half a second, handing back to main.
    let order = music_order(["#music:bhm_mage_end,1,500"].into_iter()).expect("an order");
    assert_eq!(
        order,
        MusicOrder {
            track: "bhm_mage_end".to_owned(),
            return_to_main: true,
            delay: 0.5
        }
    );
    music.play_track(&order);
    music.update(GameMode::Gui, 0.4, &mut host);
    assert_eq!(
        music.theme().map(super::music_theme::Theme::pending_track),
        Some(""),
        "not before its delay"
    );
    settle(&mut music, &mut host, GameMode::Gui);
    assert_eq!(
        music.theme().map(super::music_theme::Theme::current_track),
        Some("bhm_mage_end")
    );
    assert_eq!(
        music.theme().map(super::music_theme::Theme::returns_to_main),
        Some(true)
    );
    // With no theme, a track asked for is refused.
    let mut none = MusicController::default();
    none.play_track(&order);
    none.update(GameMode::Explore, 1.0, &mut host);
    assert!(none.theme().is_none());
}

/// 12 (exact). SetMusicIntensity, a music region's enter or exit, and SetMusicVolumeStateByTag on a region the
/// controlled creature is in set `music_state` after the delay, the last writer replacing what waits; the delay does
/// not run while loading, and a region's exit does nothing while loading (0x005B6CD0, 0x005BB630, 0x00799380,
/// 0x00799A80, 0x00799350).
#[test]
fn music_state_takes_the_last_writer_after_its_delay() {
    let mut host = FakeMusicHost::town();
    let mut music = town_controller(&mut host);
    let main_state = |host: &mut FakeMusicHost| host.named(MAIN).and_then(|e| e.music_state);
    music.set_intensity(MusicStateOrder { state: 4, delay_s: 1.0 });
    music.set_intensity(MusicStateOrder { state: 2, delay_s: 0.5 });
    music.update(GameMode::Loading, 1.0, &mut host);
    assert_ne!(main_state(&mut host), Some(2.0), "not while loading");
    music.update(GameMode::Gui, 0.3, &mut host);
    assert_ne!(main_state(&mut host), Some(2.0), "before its delay");
    music.update(GameMode::Gui, 0.3, &mut host);
    assert_eq!(main_state(&mut host), Some(2.0), "the last writer");

    let region = MusicRegion {
        index: 7,
        tag: "tower_music".to_owned(),
        outline: square_at(0.0, 0.0, 5.0),
        trigger: MusicVolumeTrigger::from_file(3, 1, 0, 0),
    };
    let mut regions = MusicRegions::new(vec![region]);
    regions.cross(Vec2::new(0.0, 0.0), GameMode::Explore, &mut music);
    music.update(GameMode::Gui, 0.1, &mut host);
    assert_eq!(main_state(&mut host), Some(3.0), "entered");
    regions.set_state_by_tag("tower_music", 6, &mut music);
    music.update(GameMode::Gui, 0.1, &mut host);
    assert_eq!(
        main_state(&mut host),
        Some(6.0),
        "the region's state by tag, the creature inside"
    );
    regions.cross(Vec2::new(20.0, 0.0), GameMode::Loading, &mut music);
    music.update(GameMode::Gui, 0.1, &mut host);
    assert_eq!(main_state(&mut host), Some(6.0), "an exit while loading does nothing");
    regions.set_state_by_tag("tower_music", 5, &mut music);
    music.update(GameMode::Gui, 0.1, &mut host);
    assert_eq!(main_state(&mut host), Some(5.0), "still inside after the lost exit");
}

/// 13 (exact). The listener's point (not a creature) entering a reverb region cross-fades its reverb to the region's;
/// leaving, to the newest region still holding it, else the area's own; an area made current sets its own at once; a
/// sound elsewhere is in the preset of the smallest region holding its own place (0x00682020, 0x0079B3D0, 0x0079AB70,
/// 0x006880E0, 0x0067DCB0).
#[test]
fn the_listeners_reverb_follows_its_point() {
    let region = |id, preset: &str, x, half| ReverbRegion {
        id,
        kind: ReverbRegionKind::Reverb,
        preset: preset.to_owned(),
        outline: square_at(x, 0.0, half),
    };
    let mut area = AreaReverb::new(
        "outside",
        vec![region(1, "hall", 0.0, 10.0), region(2, "closet", 4.0, 2.0)],
    );
    let mut groups = ReverbGroups::default();
    area.make_current(&mut groups);
    assert_eq!(
        (groups.name(1), groups.name(2)),
        ("outside", "closet"),
        "equal tallies in name order"
    );
    for (x, heard) in [(0.0, "hall"), (4.0, "closet"), (0.0, "hall"), (40.0, "outside")] {
        area.update_at_listener(Vec2::new(x, 0.0), &mut groups);
        assert_eq!(groups.name(1), heard, "the listener at {x}");
    }
    assert_eq!(area.preset_at(Vec2::new(4.0, 0.0)), "closet");
}

/// 14 (exact). An active sound object starts at its first tick after its area's load and outside loading;
/// StopSoundObject silences it until its next tick, `SetActive(false)` until activated again (0x007C2150, 0x007C2190,
/// 0x007C1FF0, 0x007C20F0).
#[test]
fn an_active_sound_object_plays_from_its_first_tick() {
    let mut object = SoundObjectState {
        active: true,
        ..SoundObjectState::default()
    };
    object.set_in_world(true);
    object.has_instance = true;
    assert!(!object.ai_update_plays(GameMode::Loading));
    assert!(object.ai_update_plays(GameMode::Explore));
    object.play_sound_object();
    assert!(!object.ai_update_plays(GameMode::Explore), "playing");
    object.stop_sound_object();
    assert!(
        object.ai_update_plays(GameMode::Explore),
        "a stop lasts until the next tick"
    );
    assert_eq!(object.set_active(false), Some(ActiveOrder::Stop));
    assert!(!object.ai_update_plays(GameMode::Explore));
    assert_eq!(object.set_active(true), Some(ActiveOrder::Play));
}

/// 15 (exact). A save keeps a music region's two states and two delays, not whether the controlled creature is inside;
/// nothing of the controller: after a load the theme comes from the area and the state from the regions entered
/// (0x00799FA0, 0x0079AAA0; no method of `MusicController` takes a save).
#[test]
fn a_save_keeps_the_regions_states_and_nothing_of_the_music() {
    let mut music = MusicController::default();
    let saved = MusicVolumeTrigger {
        enter_state: 4,
        exit_state: 2,
        enter_delay_s: 1.5,
        exit_delay_s: 0.25,
        inside: false,
    };
    let mut regions = MusicRegions::new(vec![MusicRegion {
        index: 3,
        tag: "r".to_owned(),
        outline: square_at(0.0, 0.0, 5.0),
        trigger: saved,
    }]);
    assert_eq!(regions.saved(), [(3, saved)]);
    // Loaded, it holds no one: a state set by tag waits for an enter.
    let mut host = FakeMusicHost::town();
    music.set_theme("music/town", &mut host);
    regions.set_state_by_tag("r", 7, &mut music);
    regions.cross(Vec2::new(0.0, 0.0), GameMode::Explore, &mut music);
    for _ in 0..30 {
        music.update(GameMode::Gui, 0.1, &mut host);
    }
    assert_eq!(host.named(MAIN).and_then(|e| e.music_state), Some(7.0));
}
