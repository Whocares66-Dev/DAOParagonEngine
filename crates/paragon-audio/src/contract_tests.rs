//! The audio area's contract (scratch-tools/pages/audio.md, part 5): what a script, a player or a save can observe of
//! the sound, one test a property, at core's boundary, each naming the exe's addresses. A property marked exact is an
//! integer, a tie, a threshold or an order; one marked to a tolerance is a continuous value.

use crate::categories::{category_is_paused, duck_gain};
use crate::ducking::{CategoryDucking, Ducking, ON_CUTSCENE, ON_DEATH, ON_GAME_LOADING, ON_GAME_PAUSE};
use crate::event::{MusicOrder, music_order};
use crate::mixer::{SoundSettings, pause_names, slider_gain, voice_category_gain};
use crate::music_controller::{COMBAT_AFTER_SCENE_S, MusicController};
use crate::music_ducks::stop_sound_matches;
use crate::music_theme::{COMBAT, DEATH, MAIN, ThemeState};
use crate::music_volume_trigger::{MusicRegion, MusicRegions, MusicStateOrder, MusicVolumeTrigger};
use crate::playback_limits::{LIMITED_MIN_FADE_IN_MS, LimitOrder, limited_fade_in_ms, update_playback_limits};
use crate::reverb_groups::ReverbGroups;
use crate::reverb_regions::{AreaReverb, ReverbRegion, ReverbRegionKind};
use crate::sound_object::{ActiveOrder, SoundObjectState};
use crate::tests_support::{FakeMusicHost, at, square_at};
use crate::voice::{ambient_vo_full, refuses_ambient_vo, update_ambient_vo_count};
use paragon_math::math::{Vec2, Vec3};
use paragon_types::GameMode;

const TOLERANCE: f32 = 1e-4;

/// The `#duck:` orders of a voice line's event (`bhm100_jowan/VO/36451_m`'s), started and stopped by its source key.
fn ducking_of(orders: &[&str]) -> (Ducking<u32>, Vec<crate::ducking::DuckOrder>) {
    let orders = orders
        .iter()
        .filter_map(|name| crate::ducking::parse_duck_order(name))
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
    let deep = crate::ducking::parse_duck_order("#duck:ambient,0,0,0,-20");
    let shallow = crate::ducking::parse_duck_order("#duck:ambient,0,0,0,-3");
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
    assert_eq!(d.pause_changed(true, GameMode::Combat), None);
    assert_eq!(d.music.playing(), [ON_GAME_PAUSE]);
    d.pause_changed(false, GameMode::Combat);
    assert!(d.music.playing().is_empty());
    let (categories, paused) = d.pause_changed(true, GameMode::Gui).expect("the speech held");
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
    assert_eq!(crate::voice::options_gain(true, false, 10.0), 0.0, "off");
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
    use crate::sound_manager::resolves_in_its_group;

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
fn footsteps_are_spaced_and_quieted_in_stealth() {
    use crate::movement_sounds::{FOLEY_GAP_MS, STEP_GAP_MS, gap_passed};
    assert!(!gap_passed(1_000, 1_000 + STEP_GAP_MS, STEP_GAP_MS));
    assert!(gap_passed(1_000, 1_001 + STEP_GAP_MS, STEP_GAP_MS));
    assert!(gap_passed(1_000, 1_001 + FOLEY_GAP_MS, FOLEY_GAP_MS));
    let settings = SoundSettings::from_values(Some(-12.0), None, None, None, None);
    assert_eq!(settings.stealth_db, Some(-12.0));
}

/// 9 (exact). An unforced line waits while the creature's voice plays (entry 18 always forced); a line of an entry with
/// several is never the one played last from it, across a refill (0x006B5740, 0x005B8890, 0x005B8970).
#[test]
fn a_sound_set_line_is_forced_for_death_and_never_repeats() {
    use crate::sound_set::{SOUND_SET_COMBAT_DEATH, SoundSetBags, for_script_play_sound_set_gate};
    assert_eq!(for_script_play_sound_set_gate(3, false, true, "ss_x"), None);
    assert_eq!(
        for_script_play_sound_set_gate(SOUND_SET_COMBAT_DEATH, false, true, "ss_x"),
        Some(true)
    );
    let mut bags = SoundSetBags::default();
    assert!(bags.load_project("ss_x", true));
    let mut randoms = paragon_math::random::Randoms::default();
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

// Additional contracts audited against the GOG DAOrigins.exe with objdump -d
// --x86-asm-syntax=intel --start-address=... --stop-address=... . Addresses below
// refer to that binary. daodecomp's Audio, Animation/AnimBase.cpp,
// Game/CCCreature.cpp and Conversation sources were secondary references.
// FMOD's closed parameter velocity/envelope implementation is deliberately not
// claimed as a GOG contract; event_parameters tests cover the game's own rules.

/// TestOcclusion: independent gates at 0x005B7235, 0x005B7242,
/// 0x005B724C and 0x005B7256; movement's flag at 0x006AA98C..0x006AA99C.
#[test]
fn occlusion_gates_and_movement_categories_are_independent() {
    use crate::occlusion::{occlusion_passes_gates, play_movement_sound_instance};
    for enabled in [false, true] {
        for controlled in [false, true] {
            for spatial in [false, true] {
                for mode in [GameMode::Explore, GameMode::PartyPicker, GameMode::Dialog] {
                    for category in ["footsteps", "foley", "voconversation", "vonarration", "voambient"] {
                        let flag = play_movement_sound_instance(controlled, category);
                        let expected = enabled
                            && !controlled
                            && spatial
                            && mode != GameMode::PartyPicker
                            && !matches!(category, "voconversation" | "vonarration");
                        assert_eq!(occlusion_passes_gates(enabled, flag, mode, spatial), expected);
                    }
                }
            }
        }
    }
}

fn audible_ray() -> crate::occlusion::TestInputs {
    crate::occlusion::TestInputs {
        start_distance: 25.0,
        max: 20.0,
        audibility: 1.0,
        occlusion: 0.0,
        ray_length: 10.0,
        roll: 99,
    }
}

/// TestOcclusion 0x005B72BF: strict start reach; 0x005B7370: <=0.05
/// or unordered clears; 0x005B7385: only a roll above 100 skips.
#[test]
fn occlusion_start_reach_near_ray_and_roll_boundaries() {
    use crate::occlusion::{OcclusionState, Verdict};
    let mut state = OcclusionState::default();
    assert!(state.take_start());
    assert!(!state.take_start());
    let mut input = audible_ray();
    assert_eq!(state.test_occlusion(true, &input), Verdict::Query);
    input.start_distance = 25.0_f32.next_up();
    assert_eq!(state.test_occlusion(true, &input), Verdict::Return);
    assert_eq!(state.test_occlusion(false, &input), Verdict::Query);
    input.start_distance = f32::NAN;
    assert_eq!(state.test_occlusion(true, &input), Verdict::Query);
    for ray in [-1.0, 0.0, 0.05, f32::NAN] {
        input.ray_length = ray;
        input.roll = 101;
        assert_eq!(state.test_occlusion(false, &input), Verdict::Clear, "ray {ray}");
    }
    input.ray_length = 0.05_f32.next_up();
    for (roll, expected) in [(0, Verdict::Query), (100, Verdict::Query), (101, Verdict::Return)] {
        input.roll = roll;
        assert_eq!(state.test_occlusion(false, &input), expected);
    }
}

/// 0x005B72F9..0x005B7313: inaudibility includes unordered; full
/// occlusion and atStart bypass it. A skipped inaudible frame rearms snapping.
#[test]
fn an_inaudible_occlusion_test_rearms_the_next_snap() {
    use crate::occlusion::{OcclusionState, Verdict};
    for audibility in [0.0, -1.0, f32::NAN] {
        let mut state = OcclusionState::default();
        state.store(0.25);
        state.store(0.75);
        let mut input = audible_ray();
        input.audibility = audibility;
        assert_eq!(state.test_occlusion(false, &input), Verdict::Return);
        assert_eq!(state.applied(), 0.25);
        input.audibility = 1.0;
        assert_eq!(state.test_occlusion(false, &input), Verdict::Query);
        state.store(0.9);
        assert_eq!(state.applied(), 0.9);
        input.audibility = audibility;
        input.occlusion = 1.0;
        assert_eq!(state.test_occlusion(false, &input), Verdict::Query);
        input.occlusion = 0.0;
        assert_eq!(state.test_occlusion(true, &input), Verdict::Query);
    }
}

/// SmoothOcclusion 0x005B6ED2 snaps for dt<=0 or unordered;
/// 0x005B6F05/0x005B6F27 retain unordered moved values instead of snapping.
#[test]
fn occlusion_glides_both_ways_clamps_overshoot_and_snaps_without_positive_time() {
    use crate::occlusion::OcclusionState;
    for (from, target, expected) in [(0.2, 0.8, 0.5), (0.8, 0.2, 0.5)] {
        let mut state = OcclusionState::default();
        state.store(from);
        state.store(target);
        state.smooth_occlusion(0.25);
        assert!((state.applied() - expected).abs() < TOLERANCE);
        state.smooth_occlusion(10.0);
        assert_eq!(state.applied(), target);
    }
    for dt in [0.0, -1.0, f32::NAN] {
        let mut state = OcclusionState::default();
        state.store(0.1);
        state.store(0.7);
        state.smooth_occlusion(dt);
        assert_eq!(state.applied(), 0.7);
    }
    let mut state = OcclusionState::default();
    state.store(f32::NAN);
    state.store(0.5);
    state.smooth_occlusion(0.1);
    assert!(state.applied().is_nan());
    state.smooth_occlusion(0.0);
    assert_eq!(state.applied(), 0.5);
    state.store(f32::NAN);
    state.smooth_occlusion(0.25);
    assert!(
        (state.applied() - 0.8).abs() < TOLERANCE,
        "unordered target keeps the ascending step"
    );
    state.smooth_occlusion(0.0);
    assert!(state.applied().is_nan());
}

/// Query 0x00A2C9E2: strictly closer than 0.5, any earlier static;
/// 0x00A2CAAE..0x00A2CAF6: fold, saturation, and unordered final result.
#[test]
fn occluders_fold_in_order_and_static_hits_use_radial_reach() {
    use crate::occlusion::{Occluder, direct_occlusion, occluder_reach};
    let wall = |reach, low| Occluder::Static {
        reach,
        angle: 22.5,
        low,
    };
    assert_eq!(direct_occlusion(&[]), 0.0);
    assert_eq!(
        direct_occlusion(&[Occluder::Placeable(0.5), Occluder::Tree { angle: 22.5 }]),
        0.75
    );
    assert_eq!(direct_occlusion(&[wall(5.0, Some(0.0)), wall(5.5, Some(0.0))]), 0.0);
    assert_eq!(
        direct_occlusion(&[wall(5.0, Some(0.0)), wall(5.5_f32.next_down(), Some(0.0))]),
        1.0
    );
    assert_eq!(
        direct_occlusion(&[wall(5.0, Some(0.0)), wall(9.0, Some(0.0)), wall(5.1, None)]),
        1.0
    );
    assert_eq!(
        direct_occlusion(&[Occluder::Placeable(2.0), Occluder::Placeable(-8.0)]),
        1.0
    );
    assert_eq!(direct_occlusion(&[Occluder::Placeable(-0.5)]), -0.5, "no lower clamp");
    assert_eq!(direct_occlusion(&[Occluder::Other, Occluder::Placeable(f32::NAN)]), 1.0);
    assert_eq!(occluder_reach(Vec3::new(-3.0, 4.0, 0.0)), 5.0);
    assert!((direct_occlusion(&[wall(5.0, Some(50.0))]) - 0.25).abs() < TOLERANCE);
}

/// PlayAnimationEventSound 0x006B65E5..0x006B6630 and
/// 0x006B666E..0x006B667A: wrapping subtraction then unsigned strict compare.
#[test]
fn movement_gaps_keep_the_executables_unsigned_clock_wrap_behavior() {
    use crate::movement_sounds::{FOLEY_GAP_MS, STEP_GAP_MS, gap_passed, movement_sound_parameters};
    assert_eq!((STEP_GAP_MS, FOLEY_GAP_MS), (560, 260));
    for gap in [STEP_GAP_MS, FOLEY_GAP_MS] {
        assert!(!gap_passed(100, 100 + gap, gap));
        assert!(gap_passed(100, 101 + gap, gap));
        assert!(gap_passed(0, gap - 1, gap), "underflow is intentional");
        assert!(!gap_passed(0, gap, gap));
        assert!(!gap_passed(u32::MAX - 10, gap + 20, gap));
    }
    // SetParameter("walk/run") at 0x006AAA1B forwards the gait unchanged.
    for gait in [-1.0, 0.0, 0.5, 1.0, 2.0] {
        assert_eq!(movement_sound_parameters(gait), [("walk/run", gait)]);
    }
}

/// PlayMovementSoundInstance 0x006AA9A7 stops before resolve; failure
/// at 0x006AAA70 keeps no new handle. KeepClipEventHandle 0x00A60328
/// deduplicates by clip AND handle, ReleaseClipAttachments 0x00A6048F erases.
#[test]
fn movement_slot_replacement_and_clip_release_share_handles_by_clip() {
    use crate::clip_sounds::{keep_clip_event_handle, release_clip_attachments};
    use crate::movement_sounds::play_movement_sound_slot;
    use std::sync::Arc;
    let walk: Arc<str> = Arc::from("walk");
    let turn: Arc<str> = Arc::from("turn");
    let mut attached = vec![];
    let mut slot = vec![1];
    let mut stopped = vec![];
    assert!(!play_movement_sound_slot(
        &mut slot,
        &mut attached,
        &walk,
        vec![],
        &mut stopped
    ));
    assert_eq!(stopped, [1]);
    assert!(slot.is_empty() && attached.is_empty());
    assert!(play_movement_sound_slot(
        &mut slot,
        &mut attached,
        &walk,
        vec![2, 3],
        &mut stopped
    ));
    keep_clip_event_handle(&mut attached, &Arc::from("walk"), 2);
    keep_clip_event_handle(&mut attached, &turn, 2);
    assert_eq!(attached.len(), 3);
    assert!(release_clip_attachments(&mut attached, "Walk", 1.0).is_empty());
    assert_eq!(release_clip_attachments(&mut attached, "walk", 1.0), [2, 3]);
    assert_eq!(release_clip_attachments(&mut attached, "turn", 1.0), [2]);
    assert!(attached.is_empty());
}

/// GetNodeLengthByName 0x00A5EEA0 converts seconds to whole ms;
/// ReleaseClipAttachments 0x00A6043F skips stopping at <=0 but still erases.
#[test]
fn submillisecond_clips_drop_attachments_without_stopping_them() {
    use crate::clip_sounds::{keep_clip_event_handle, release_clip_attachments};
    use std::sync::Arc;
    for (length, stops) in [(-1.0, false), (0.0, false), (0.000_999, false), (0.001, true)] {
        let name: Arc<str> = Arc::from("step");
        let mut attached = vec![];
        keep_clip_event_handle(&mut attached, &name, 7);
        assert_eq!(
            release_clip_attachments(&mut attached, "step", length),
            if stops { vec![7] } else { vec![] }
        );
        assert!(attached.is_empty());
        assert!(release_clip_attachments(&mut attached, "step", 1.0).is_empty());
    }
}

/// UpdateSoundEmitters 0x006AA604..0x006AA6D4: body height fallback,
/// main-hand fallback; animation switch 0x006B6493..0x006B64DC and
/// own-path 0x006B6786..0x006B67BD: routing and independent start flags.
#[test]
fn creature_emitters_route_weapon_events_and_preserve_own_path_flags() {
    use crate::emitters::{
        body_emitter_at, emitter_start, emitters_take_reverb, plays_on_weapon_emitter, weapon_emitter_at,
    };
    let body = body_emitter_at(Vec3::new(2.0, 3.0, 4.0), Some(6.0));
    assert_eq!(body, Vec3::new(2.0, 3.0, 7.0));
    assert_eq!(body_emitter_at(Vec3::ZERO, None), Vec3::new(0.0, 0.0, 0.9));
    assert_eq!(weapon_emitter_at(body, None), body);
    assert_eq!(weapon_emitter_at(body, Some(Vec3::ZERO)), Vec3::ZERO);
    for event in 0..=29 {
        assert_eq!(
            plays_on_weapon_emitter(event),
            [1, 3, 4, 5, 6, 7, 9, 10, 19, 21].contains(&event)
        );
        for controlled in [false, true] {
            let start = emitter_start(event, controlled);
            let own_path = matches!(event, 20 | 28);
            assert_eq!(start.cutscene_scale, own_path || controlled);
            assert_eq!(start.occlusion_refused, !own_path && controlled);
        }
    }
    for has_area in [false, true] {
        for controlled in [false, true] {
            assert_eq!(emitters_take_reverb(has_area, controlled), has_area && !controlled);
        }
    }
}

/// UpdateSoundEmitters 0x006AA6F5..0x006AA729: ordered countdown<0
/// draws once, modulo 100. FMUL/FADD read widened floats at 0x00B0FC00
/// (0x3F60624DE0000000) and 0x00B0FBF8 (0x3FD3333340000000).
#[test]
fn emitter_countdown_draws_only_when_negative_and_uses_gog_constant_bits() {
    use crate::emitters::EmitterReverbCountdown;
    for draw in [0, 1, 7, 41, 99, 100, 141] {
        let mut countdown = EmitterReverbCountdown::default();
        assert!(!countdown.update(0.0, || panic!("zero must not draw")));
        assert!(countdown.update(0.01, || draw));
        let expected = (f64::from(draw % 100) * f64::from(0.002_f32) + f64::from(0.3_f32)) as f32;
        assert_eq!(countdown.0.to_bits(), expected.to_bits(), "draw {draw}");
        assert!(!countdown.update(countdown.0, || panic!("exact expiration must not draw")));
    }
    let mut countdown = EmitterReverbCountdown(f32::NAN);
    assert!(!countdown.update(0.0, || panic!("unordered must not draw")));
    assert!(countdown.0.is_nan());
}

/// AddSoundSetEntries 0x005B89B8, 0x005B89D5 and 0x005B8A23:
/// needs a project, existing bags are kept, last=-1 excluded on first fill.
/// PickRandomSoundSetEntry 0x005B8909 and 0x005B8941: empty/missing
/// bags draw nothing and an empty bag is erased on the failed pick.
#[test]
fn sound_set_bags_preserve_random_stream_and_require_an_empty_pick_before_refill() {
    use crate::sound_set::SoundSetBags;
    use paragon_math::random::Randoms;
    let mut bags = SoundSetBags::default();
    let mut rng = Randoms::default();
    let untouched = rng;
    bags.add_sound_set_entries("set", 2, &[11, 12]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut rng, "set", 2), None);
    assert_eq!(rng, untouched);
    assert!(bags.load_project("set", true));
    bags.add_sound_set_entries("set", 2, &[-1, 11]);
    bags.add_sound_set_entries("set", 2, &[99]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut rng, "set", 2), Some(11));
    bags.add_sound_set_entries("set", 2, &[12]);
    let after_one = rng;
    assert_eq!(bags.pick_random_sound_set_entry(&mut rng, "set", 2), None);
    assert_eq!(rng, after_one);
    bags.add_sound_set_entries("set", 2, &[11, 11, 12]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut rng, "set", 2), Some(12));
}

/// LoadProject 0x005B9689 increments existing projects even on a failed
/// new lookup. UnloadProject 0x005B82E2..0x005B8316 drops bags only on
/// last release; CContentBank destructor clears last-played at 0x005BE0D6.
#[test]
fn sound_set_last_project_release_discards_bags_and_last_line() {
    use crate::sound_set::SoundSetBags;
    use paragon_math::random::Randoms;
    let mut bags = SoundSetBags::default();
    let mut rng = Randoms::default();
    assert!(!bags.load_project("missing", false));
    assert!(!bags.unload_project("missing"));
    assert!(bags.load_project("set", true));
    assert!(bags.load_project("set", false));
    bags.add_sound_set_entries("set", 1, &[11]);
    assert!(bags.unload_project("set"));
    assert_eq!(bags.pick_random_sound_set_entry(&mut rng, "set", 1), Some(11));
    assert!(bags.unload_project("set"));
    assert!(!bags.unload_project("set"));
    assert!(bags.load_project("set", true));
    bags.add_sound_set_entries("set", 1, &[11]);
    assert_eq!(bags.pick_random_sound_set_entry(&mut rng, "set", 1), Some(11));
}

/// ForScript_PlaySoundSet 0x006B59A6..0x006B5A74: override, bypass,
/// missing probability/modifier, unordered early return; 0x006B5A78
/// draws only after selecting a valid line and passing the probability gate.
#[test]
fn sound_set_probability_refusals_do_not_draw_but_valid_single_lines_do() {
    use crate::sound_set::{EntryTables, SoundSetBags, choose_line};
    use paragon_math::random::Randoms;
    let mut bags = SoundSetBags::default();
    let mut tables = EntryTables {
        count: 1,
        lines: vec![Some(42)],
        override_probability: 0.0,
        ignores_probabilities: false,
        type_probability: None,
        use_modifier: 1,
        modifier: None,
    };
    for probability in [0.0, -1.0, f32::NAN] {
        let mut rng = Randoms::default();
        let before = rng;
        tables.override_probability = probability;
        assert_eq!(choose_line(&mut bags, &mut rng, "unloaded", 3, &tables), None);
        assert_eq!(rng, before);
    }
    tables.override_probability = 1.0;
    let mut rng = Randoms::default();
    let mut expected = rng;
    expected.random_below(100);
    assert_eq!(choose_line(&mut bags, &mut rng, "unloaded", 3, &tables), Some(42));
    assert_eq!(rng, expected, "one-line entries need no bag or CRT draw");
    tables.override_probability = 0.0;
    tables.ignores_probabilities = true;
    assert_eq!(choose_line(&mut bags, &mut rng, "unloaded", 3, &tables), Some(42));
    tables.ignores_probabilities = false;
    tables.type_probability = Some(1.0);
    tables.modifier = Some(0.0);
    assert_eq!(choose_line(&mut bags, &mut rng, "unloaded", 3, &tables), None);
    tables.use_modifier = 0;
    assert_eq!(choose_line(&mut bags, &mut rng, "unloaded", 3, &tables), Some(42));
    tables.lines = vec![None];
    let before = rng;
    assert_eq!(choose_line(&mut bags, &mut rng, "unloaded", 3, &tables), None);
    assert_eq!(rng, before);
}

/// Resolve 0x005BA795..0x005BA90B: lowercase folder, /vo/ past zero,
/// four templates in table order; 0x005BA895 caps tokens at 15 bytes.
#[test]
fn voice_template_lookup_orders_fallbacks_and_preserves_line_case() {
    use crate::sound_manager::{line_index, resolve_voice_template};
    let mut asked = vec![];
    let found = resolve_voice_template("BANK/Vo/Line", |path| {
        asked.push(path.to_owned());
        match path {
            "bank/vo/VOambient" => Some("other;line"),
            "bank/vo/VOambient_ss" => Some("other;;Line"),
            _ => None,
        }
    })
    .unwrap();
    assert_eq!(
        asked,
        ["bank/vo/VOconversation", "bank/vo/VOambient", "bank/vo/VOambient_ss"]
    );
    assert_eq!(
        (found.template.as_str(), found.index, found.line.as_str()),
        ("bank/vo/VOambient_ss", 2, "Line")
    );
    for path in ["line", "/vo/Line", "vo/Line", "bank/other/Line"] {
        assert!(resolve_voice_template::<&str>(path, |_| panic!("invalid folder")).is_none());
    }
    assert_eq!(line_index(";a;;b;", ""), Some(0));
    assert_eq!(line_index("1234567890123456;ok", "123456789012345"), Some(0));
    assert_eq!(line_index("1234567890123456;ok", "1234567890123456"), None);
    assert_eq!(line_index("Line;line", "line"), Some(1));
}

/// Start 0x005BAD48..0x005BADF1: cutscene scale gating and exceptions;
/// Update 0x005BD970 resets an altered scale outside modes 4/5.
#[test]
fn cutscene_scaling_has_exact_category_and_scale_gates() {
    use crate::sound_manager::{cutscene_start, resolves_in_its_group, scale_after_cutscene};
    for mode in [GameMode::Dialog, GameMode::Cutscene] {
        for category in ["fx", "voambient", "CRambient_ss", "dog_main", "dog_ambient"] {
            let start = cutscene_start(true, mode, category, 1.0, Some(2.0)).unwrap();
            assert!(start.cutscene_parameter);
            assert_eq!(
                start.scale,
                if matches!(category, "CRambient_ss" | "dog_main" | "dog_ambient") {
                    None
                } else {
                    Some(2.0)
                }
            );
        }
        for scale in [0.0, 2.0, f32::NAN] {
            assert!(cutscene_start(true, mode, "fx", scale, Some(2.0)).is_none());
        }
        assert!(cutscene_start(true, mode, "xVOx", 1.0, Some(2.0)).is_none());
        assert!(cutscene_start(false, mode, "fx", 1.0, Some(2.0)).is_none());
        assert_eq!(scale_after_cutscene(mode, 2.0), None);
    }
    assert_eq!(scale_after_cutscene(GameMode::Explore, 2.0), Some(1.0));
    assert_eq!(scale_after_cutscene(GameMode::Explore, 1.0), None);
    assert!(resolves_in_its_group("music/cutscene/switch", "music"));
    assert!(!resolves_in_its_group("music/Cutscene/switch", "music"));
    assert!(!resolves_in_its_group("music/cutscene/nested/switch", "music"));
    assert!(resolves_in_its_group("music/main", "Music"));
}

/// GetChannelGroupPositionMs 0x005BF313..0x005BF362: first successful
/// local channel, then recursive child order; zero is a successful position.
#[test]
fn channel_position_uses_depth_first_success_including_zero() {
    use crate::sound_manager::{ChannelGroup, channel_group_position_ms};
    let mut tree = ChannelGroup {
        channels: vec![None],
        groups: vec![
            ChannelGroup {
                channels: vec![None],
                groups: vec![ChannelGroup {
                    channels: vec![Some(0), Some(500)],
                    groups: vec![],
                }],
            },
            ChannelGroup {
                channels: vec![Some(100)],
                groups: vec![],
            },
        ],
    };
    assert_eq!(channel_group_position_ms(None), None);
    assert_eq!(channel_group_position_ms(Some(&ChannelGroup::default())), None);
    assert_eq!(channel_group_position_ms(Some(&tree)), Some(0));
    tree.channels.push(Some(700));
    assert_eq!(channel_group_position_ms(Some(&tree)), Some(700));
}

/// BuildVoiceOverName 0x007F2BEF uses signed %ld in event, while
/// 0x007F2CCC constructs the face name unsigned; female existence 0x007F2C57.
#[test]
fn voice_names_probe_only_female_variants_and_keep_signed_event_formatting() {
    use crate::voice_play::build_voice_over_name;
    let male = build_voice_over_name("bank", u32::MAX, false, |_| panic!("male does not probe"));
    assert_eq!(
        (male.event.as_str(), male.line.as_str()),
        ("bank/VO/-1_m", "4294967295_m")
    );
    for exists in [false, true] {
        let probes = std::cell::Cell::new(0);
        let voice = build_voice_over_name("bank", 42, true, |path| {
            assert_eq!(path, "bank/VO/42_f");
            probes.set(probes.get() + 1);
            exists
        });
        assert_eq!(probes.get(), 1);
        assert_eq!(voice.line, if exists { "42_f" } else { "42_m" });
    }
}

/// PlayVoice 0x00A5DAC5..0x00A5DB64: keep/refuse/resolve order;
/// emitter 0x00A5DBD7..0x00A5DC05, face sync 0x00A5DCC0..0x00A5DCFB;
/// position setter 0x00A5CD85 refuses to move a listener-bound voice.
#[test]
fn voice_replacement_face_start_and_emitter_rules_compose() {
    use crate::voice_play::{VoiceStart, play_voice, play_voice_emitter, play_voice_start, voice_follows_model};
    for keep in [false, true] {
        for playing in [false, true] {
            for resolves in [false, true] {
                let order = play_voice(keep, playing, resolves);
                let refused = keep && playing;
                assert_eq!(order.start, !refused && resolves);
                assert_eq!(order.stop_previous, !refused && (!keep || resolves));
            }
        }
    }
    for sync in [false, true] {
        assert_eq!(play_voice_start(true, sync), VoiceStart::Face { voice: sync });
        assert_eq!(play_voice_start(false, sync), VoiceStart::Now);
    }
    let position = Vec3::new(2.0, 3.0, 4.0);
    let listener = Vec3::new(8.0, 9.0, 10.0);
    assert_eq!(play_voice_emitter(position, false, listener), Vec3::new(2.0, 3.0, 5.8));
    assert_eq!(play_voice_emitter(position, true, listener), listener);
    assert!(voice_follows_model(false));
    assert!(!voice_follows_model(true));
}

/// UpdateSoundListener 0x005D663C..0x005D66CD: mode gates, missing
/// camera/creature and unclamped row-17 blend; SetListenerPosition 0x005B6390.
#[test]
fn listener_modes_missing_inputs_and_extrapolating_blend() {
    use crate::listener::{ListenerPlace, update_sound_listener};
    let camera_position = Vec3::new(10.0, 20.0, 9.8);
    let camera = Some(camera_position);
    let player = Some(Vec3::new(0.0, 0.0, 0.0));
    for mode in [GameMode::Loading, GameMode::Pregame, GameMode::Invalid] {
        assert_eq!(
            update_sound_listener(mode, camera, player, Some(Vec3::new(1.0, 1.0, 1.0)), Some(0.5)),
            ListenerPlace::At(Vec3::ZERO)
        );
    }
    for mode in [GameMode::Dialog, GameMode::Cutscene] {
        assert_eq!(
            update_sound_listener(mode, camera, player, None, Some(0.5)),
            ListenerPlace::Keep
        );
        assert_eq!(
            update_sound_listener(mode, None, None, camera, None),
            ListenerPlace::At(camera_position)
        );
    }
    for mode in [GameMode::FlyCam, GameMode::PartyPicker] {
        assert_eq!(
            update_sound_listener(mode, camera, player, None, Some(0.0)),
            ListenerPlace::At(camera_position)
        );
    }
    assert_eq!(
        update_sound_listener(GameMode::Explore, None, player, None, Some(0.5)),
        ListenerPlace::At(Vec3::ZERO)
    );
    assert_eq!(
        update_sound_listener(GameMode::Explore, camera, None, None, Some(0.5)),
        ListenerPlace::At(camera_position)
    );
    assert_eq!(
        update_sound_listener(GameMode::Explore, camera, player, None, None),
        ListenerPlace::At(camera_position)
    );
    for (blend, expected) in [
        (0.0, Vec3::new(0.0, 0.0, 1.8)),
        (1.0, camera_position),
        (2.0, Vec3::new(20.0, 40.0, 17.8)),
    ] {
        let ListenerPlace::At(actual) = update_sound_listener(GameMode::Explore, camera, player, None, Some(blend))
        else {
            panic!("placed")
        };
        assert!((actual - expected).length() < TOLERANCE);
    }
}

/// GetNearestPointOnOutline 0x00798DE0..0x00798FC0: closing edge,
/// clamped projection, degenerate NaN rejection, strict 10000 search limit.
#[test]
fn pannable_outline_projection_closes_edges_and_rejects_degenerate_candidates() {
    use crate::sound_object_pannable::{audio_volume_radius, get_nearest_point_on_outline};
    let triangle = [Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0), Vec3::new(0.0, 10.0, 0.0)];
    assert_eq!(
        get_nearest_point_on_outline(&triangle, Vec3::new(-2.0, 5.0, 0.0)),
        Vec3::new(0.0, 5.0, 0.0)
    );
    assert_eq!(get_nearest_point_on_outline(&[], Vec3::new(1.0, 1.0, 1.0)), Vec3::ZERO);
    assert_eq!(
        get_nearest_point_on_outline(&[Vec3::new(1.0, 1.0, 1.0)], Vec3::new(1.0, 1.0, 1.0)),
        Vec3::ZERO
    );
    let edge = [Vec3::new(1.0, 0.0, 0.0), Vec3::new(2.0, 0.0, 0.0)];
    assert_eq!(
        get_nearest_point_on_outline(&edge, Vec3::new(1.5, 0.0, 0.0)),
        Vec3::new(1.5, 0.0, 0.0)
    );
    assert_eq!(
        get_nearest_point_on_outline(&edge, Vec3::new(10_002.0, 0.0, 0.0)),
        Vec3::ZERO
    );
    assert_eq!(audio_volume_radius(Vec3::ZERO, &[]), 4.0);
    assert_eq!(audio_volume_radius(Vec3::ZERO, &[Vec3::new(3.0, 4.0, 0.0)]), 9.0);
}

/// Pannable AIUpdate 0x007C2F13 increments before loading/reach gates;
/// inside 0x007C2FEF positions without a draw, 0x007C3027 waits >=0.06,
/// 0x007C307F requires strictly >0.25 movement, 0x007C30FC rearms to 0.06.
#[test]
fn pannable_ticks_gate_draws_and_place_at_listener_height() {
    use crate::sound_object_pannable::{Pannable, PannableOrder, PannableRegion};
    let outline = [Vec3::ZERO, Vec3::new(10.0, 0.0, 0.0)];
    let region = PannableRegion {
        at: Vec3::ZERO,
        radius: 10.0,
        outline: &outline,
    };
    let mut state = Pannable::default();
    assert_eq!(
        state.ai_update(
            0.01,
            GameMode::Loading,
            Vec3::new(1.0, 1.0, 1.0),
            region,
            10.0,
            false,
            || panic!("loading")
        ),
        None
    );
    assert_eq!(state.timer, 0.01);
    let listener = Vec3::new(5.0, 2.0, 3.0);
    assert_eq!(
        state.ai_update(0.0, GameMode::Explore, listener, region, 10.0, true, || panic!(
            "inside"
        )),
        Some(PannableOrder::Position(listener))
    );
    assert_eq!(state.listener_at, Vec3::ZERO);
    assert_eq!(
        state.ai_update(
            0.0,
            GameMode::Explore,
            Vec3::new(100.0, 0.0, 0.0),
            region,
            10.0,
            false,
            || panic!("out of reach")
        ),
        None
    );
    let order = state.ai_update(0.05, GameMode::Explore, listener, region, 10.0, false, || 99);
    assert_eq!(
        order,
        Some(PannableOrder::Panned {
            position: Vec3::new(5.0, 0.0, 3.0),
            orientation: Vec3::new(0.0, 1.0, 0.0)
        })
    );
    assert_eq!(state.listener_at, listener);
    assert_eq!(state.timer, 0.06);
    let mut draws = 0;
    assert_eq!(
        state.ai_update(0.0, GameMode::Explore, listener, region, 10.0, false, || {
            draws += 1;
            0
        }),
        None
    );
    assert_eq!(draws, 1, "a successful placing leaves the timer due immediately");
    assert_eq!(state.timer, -0.005);
    state.timer = 0.06;
    assert_eq!(
        state.ai_update(
            0.0,
            GameMode::Explore,
            listener + Vec3::new(0.25, 0.0, 0.0),
            region,
            10.0,
            false,
            || 0
        ),
        None
    );
    assert_eq!(state.listener_at, listener);
}

/// SetPreset 0x005C26FA..0x005C275C starts a fade even when applied
/// immediately; UpdateFade 0x005C09C9..0x005C0A10 uses fixed 0.33, and
/// the ordered gate at 0x005C09B0 skips a NaN remaining value next frame.
#[test]
fn reverb_fades_restart_even_for_same_name_and_ignore_requested_duration() {
    use crate::reverb_groups::{ReverbApply, ReverbGroups};
    for time in [-1.0, f32::NAN, 0.0, 9.0] {
        let mut groups = ReverbGroups::default();
        assert_eq!(groups.set_reverb_channel_group_preset(0, "hall", time), None);
        assert_eq!(groups.set_reverb_channel_group_preset(4, "hall", time), None);
        let apply = if time == 0.0 {
            ReverbApply::Now
        } else {
            ReverbApply::Fade
        };
        assert_eq!(groups.set_reverb_channel_group_preset(1, "hall", time), Some(apply));
        let sent = groups.update_fade(0.165);
        assert_eq!(sent, [(1, 0.5)]);
        groups.set_reverb_channel_group_preset(1, "hall", time);
        assert_eq!(groups.last_set(1).count, 2);
        assert_eq!(groups.fade_progress(1), Some(0.0));
        assert_eq!(groups.update_fade(1.0), [(1, 1.0)]);
        assert!(groups.update_fade(0.1).is_empty());
    }
    let mut groups = ReverbGroups::default();
    groups.set_reverb_channel_group_preset(1, "hall", 1.0);
    assert!(groups.update_fade(f32::NAN)[0].1.is_nan());
    assert!(groups.update_fade(0.1).is_empty());
}

/// SetReverb 0x005C35F0 swaps the old primary into a matching slave
/// with -1; SetReverbPresets 0x005C37F0 clears missing names. ApplyReverbInstance
/// 0x005C1B40 preserves audio_cat paths before dry/default/preset routing.
#[test]
fn reverb_group_swaps_preserve_event_send_routing() {
    use crate::reverb_groups::{ReverbApply, ReverbSend, reverb_dry, reverb_send};
    let mut groups = ReverbGroups::default();
    groups.set_reverb_presets(&["outside".into(), "hall".into(), "closet".into(), "ignored".into()]);
    assert_eq!(
        reverb_send("bank/fx/fire", "hall", false, &groups),
        ReverbSend::Instance(1)
    );
    groups.set_reverb("hall", 0.0);
    assert_eq!(
        (groups.name(1), groups.name(2), groups.name(3)),
        ("hall", "outside", "closet")
    );
    assert_eq!(groups.last_set(1).apply, Some(ReverbApply::Now));
    assert_eq!(groups.last_set(2).apply, Some(ReverbApply::Fade));
    assert_eq!(
        reverb_send("bank/fx/fire", "outside", false, &groups),
        ReverbSend::Instance(1)
    );
    assert_eq!(
        reverb_send("bank/fx/fire", "missing", false, &groups),
        ReverbSend::Instance(0)
    );
    assert_eq!(reverb_send("bank/fx/fire", "", false, &groups), ReverbSend::Instance(0));
    assert_eq!(
        reverb_send("audio_categories/duck", "hall", true, &groups),
        ReverbSend::Authored
    );
    assert_eq!(reverb_send("bank/fx/fire", "hall", true, &groups), ReverbSend::Dry);
    for parent in ["gui", "music", "master"] {
        assert!(reverb_dry(&format!("bank/{parent}/event"), false));
    }
    assert!(!reverb_dry("bank/GUI/event", false));
    assert!(reverb_dry("bank/fx/event", true));
    groups.set_reverb_presets(&["only".into()]);
    assert_eq!((groups.name(1), groups.name(2), groups.name(3)), ("only", "", ""));
}

/// RebuildReverbPresetList 0x006867D3/0x006867E7 weights 1/0.15,
/// caps at three. GetReverbPresetAtPoint 0x0067DDD4 keeps first equal,
/// ignores unordered and rectangles >=9,999,999; includes sounds regions.
#[test]
fn reverb_region_ranking_and_point_selection_have_distinct_rules() {
    use crate::reverb_regions::{reverb_preset_at, reverb_preset_at_point};
    let region = |id, kind, preset: &str| ReverbRegion {
        id,
        kind,
        preset: preset.into(),
        outline: square_at(0.0, 0.0, 2.0),
    };
    let area = AreaReverb::new(
        "outside",
        vec![
            region(1, ReverbRegionKind::Reverb, "z"),
            region(2, ReverbRegionKind::Reverb, "a"),
            region(3, ReverbRegionKind::Sounds, "sound"),
            region(4, ReverbRegionKind::Reverb, ""),
            region(5, ReverbRegionKind::Reverb, "outside"),
        ],
    );
    assert_eq!(area.presets(), ["outside", "a", "z"]);
    assert_eq!(
        reverb_preset_at("own", [("a", true, 2.0, 3.0), ("b", true, 3.0, 2.0)]),
        "a"
    );
    assert_eq!(
        reverb_preset_at(
            "own",
            [
                ("nan", true, f32::NAN, 1.0),
                ("limit", true, 9_999_999.0, 1.0),
                ("absent", false, 0.0, 0.0)
            ]
        ),
        "own"
    );
    let big = square_at(0.0, 0.0, 5.0);
    let small = square_at(0.0, 0.0, 1.0);
    assert_eq!(
        reverb_preset_at_point(
            "own",
            [
                (2, small.as_slice(), "music"),
                (3, big.as_slice(), "hall"),
                (4, small.as_slice(), "sound")
            ],
            Vec2::ZERO
        ),
        "sound"
    );
}

/// UpdateTriggersAtListener 0x00682020 enters before exiting;
/// OnEnter 0x0079B3D0 pushes; OnExit 0x0079AB70 restores newest survivor.
#[test]
fn reverb_region_crossings_do_not_reenter_held_regions_or_restore_an_exited_one() {
    let region = |id, preset: &str, x| ReverbRegion {
        id,
        kind: ReverbRegionKind::Reverb,
        preset: preset.into(),
        outline: square_at(x, 0.0, 3.0),
    };
    let mut area = AreaReverb::new("outside", vec![region(1, "left", 0.0), region(2, "right", 4.0)]);
    let mut groups = ReverbGroups::default();
    area.make_current(&mut groups);
    for (x, stack, preset) in [
        (0.0, vec![1], "left"),
        (2.0, vec![1, 2], "right"),
        (4.0, vec![2], "right"),
        (20.0, vec![], "outside"),
    ] {
        area.update_at_listener(Vec2::new(x, 0.0), &mut groups);
        assert_eq!(area.stack(), stack);
        assert_eq!(groups.name(1), preset);
        let sets = groups.last_set(1);
        area.update_at_listener(Vec2::new(x, 0.0), &mut groups);
        assert_eq!(groups.last_set(1), sets, "stationary listener does not restart fade");
    }
    area.update_at_listener(Vec2::ZERO, &mut groups);
    area.update_at_listener(Vec2::new(4.0, 0.0), &mut groups);
    assert_eq!(area.stack(), [2], "enter right before removing left");
    assert_eq!(groups.name(1), "right");
}

/// ActionSound::Update 0x007D3193..0x007D31CF: normalize in double,
/// round once, clamp maximum then minimum, leave unordered unchanged.
#[test]
fn cutscene_parameter_curve_clamps_in_executable_order() {
    use crate::event_parameters::cut_curve_value;
    for (curve, expected) in [
        (-200.0, 0.0),
        (-100.0, 0.0),
        (-50.0, 0.5),
        (0.0, 1.0),
        (100.0, 1.0),
        (f32::INFINITY, 1.0),
        (f32::NEG_INFINITY, 0.0),
    ] {
        assert_eq!(cut_curve_value(curve, 0.0, 1.0), expected);
    }
    assert_eq!(cut_curve_value(-50.0, 0.8, 0.2), 0.8, "minimum clamp runs last");
    assert!(cut_curve_value(f32::NAN, 0.0, 1.0).is_nan());
    assert_eq!(cut_curve_value(-50.0, f32::NAN, f32::NAN), 0.5);
}

/// SoundManager::Update 0x005BDA82 keeps silent instances strictly
/// before range end; 0x005BDB57..0x005BDB6A stops playing at max+3
/// in double, including equality but excluding unordered.
#[test]
fn time_parameter_lifetime_uses_distinct_silent_and_playing_boundaries() {
    use crate::event_parameters::{keeps_silent_instance, stops_playing_instance};
    for (seconds, keep, stop) in [
        (4.0_f32.next_down(), true, false),
        (4.0, false, false),
        (7.0_f32.next_down(), false, false),
        (7.0, false, true),
        (f32::NAN, false, false),
    ] {
        assert_eq!(keeps_silent_instance(seconds, Some(4.0)), keep);
        assert_eq!(stops_playing_instance(seconds, Some(4.0)), stop);
        assert!(!keeps_silent_instance(seconds, None));
        assert!(!stops_playing_instance(seconds, None));
        assert!(!keeps_silent_instance(seconds, Some(f32::NAN)));
        assert!(!stops_playing_instance(seconds, Some(f32::NAN)));
    }
    // At 2^25 the f32 sum would round max+3 up to max+4. The binary
    // compares the unrounded double sum, so this still stops only at +4.
    let max = 33_554_432.0_f32;
    assert!(!stops_playing_instance(max, Some(max)));
    assert!(stops_playing_instance(max.next_up(), Some(max)));
}

/// SetSoundMaterials 0x006A0C8B..0x006A0CA9: signed comparisons keep
/// 10..13, 16..18 and 23..25; every other material becomes Flesh (16).
#[test]
fn movement_armour_materials_keep_only_the_supported_table_rows() {
    use crate::movement_sounds::clamp_armour;
    for material in (0..=30).chain([i32::MIN, -1, i32::MAX]) {
        let expected = if [10, 11, 12, 13, 16, 17, 18, 23, 24, 25].contains(&material) {
            material
        } else {
            16
        };
        assert_eq!(clamp_armour(material), expected, "material {material}");
    }
}
