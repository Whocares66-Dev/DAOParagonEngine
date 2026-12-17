use paragon_types::GameMode;

use crate::music_ducks::stop_sound_matches;
use crate::tests_support::{Played, Source, ducking_after};

use super::envelope_tests::{envelope, released};
use super::*;

// 0x005BA1A9 and 0x005BA1B0: `std::operator==`, the same characters case and all.
#[test]
fn stop_sound_matches_a_name_exactly_and_not_another_case() {
    assert!(stop_sound_matches(ON_DEATH, ON_DEATH));
    assert!(!stop_sound_matches(ON_DEATH, &ON_DEATH.to_ascii_lowercase()));
    assert!(!stop_sound_matches(ON_DEATH, &ON_DEATH.replace('/', "\\")));
    assert!(!stop_sound_matches(ON_DEATH, ON_CUTSCENE));
}

/// Each ducking mode's event, played entering the mode and stopped leaving it: 0x005BD30D plays OnDeath entering
/// mode 2, 0x005BD3FF stops it; 0x005BD286, 0x005BD2CB play OnCutscene entering 4 or 5, 0x005BD39C, 0x005BD3CF stop
/// it; 0x005BD33E plays OnGameLoading entering 9, 0x005BD433 stops it.
#[test]
fn each_ducking_mode_plays_its_event_and_leaving_stops_it() {
    for (path, event) in [
        (&[GameMode::Combat, GameMode::Dead][..], ON_DEATH),
        (&[GameMode::Dialog], ON_CUTSCENE),
        (&[GameMode::Cutscene], ON_CUTSCENE),
        (&[GameMode::Loading], ON_GAME_LOADING),
    ] {
        let (mut d, mut p) = ducking_after(path);
        assert_eq!(p.playing(), vec![event], "{path:?}");
        p.apply(d.update_ducking(GameMode::Explore, None, 1.0));
        assert!(p.playing().is_empty(), "{path:?}");
    }
}

// 0x005BD288, 0x005BD2CD, 0x005BD39F, 0x005BD3D2: between a conversation and a cutscene OnCutscene is neither
// played nor stopped: the same instance runs on, either way.
#[test]
fn on_cutscene_runs_on_between_a_conversation_and_a_cutscene() {
    let (mut d, mut p) = ducking_after(&[GameMode::Dialog]);
    let first = p.instances.clone();
    p.apply(d.update_ducking(GameMode::Cutscene, None, 1.0));
    assert_eq!(p.instances, first);
    p.apply(d.update_ducking(GameMode::Dialog, None, 1.0));
    assert_eq!(p.instances, first);
    p.apply(d.update_ducking(GameMode::Combat, None, 1.0));
    assert!(p.playing().is_empty());
}

// The jump tables at 0x005BD618 and 0x005BD638, and 0x005BD279, 0x005BD38F for modes outside 2..9: no other mode
// has one.
#[test]
fn no_other_mode_has_a_ducking_event() {
    let others = [
        GameMode::Invalid,
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Gui,
        GameMode::FlyCam,
        GameMode::Fixed,
        GameMode::Pregame,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ];
    let mut d: Ducking<Source> = Ducking::default();
    let mut p = Played::default();
    for mode in others.into_iter().chain(others.into_iter().rev()) {
        p.apply(d.update_ducking(mode, None, 1.0));
        assert!(p.playing().is_empty(), "{mode:?}");
    }
}

// 0x005BD27F then 0x005BD395 in the one call: the mode entered plays its own and the mode left stops its own.
#[test]
fn a_change_between_two_modes_with_events_plays_one_and_stops_the_other() {
    let (_, p) = ducking_after(&[GameMode::Dead, GameMode::Loading]);
    assert_eq!(p.playing(), vec![ON_GAME_LOADING]);
    let (_, p) = ducking_after(&[GameMode::Loading, GameMode::Cutscene]);
    assert_eq!(p.playing(), vec![ON_CUTSCENE]);
    let (_, p) = ducking_after(&[GameMode::Dialog, GameMode::Dead]);
    assert_eq!(p.playing(), vec![ON_DEATH]);
}

// ForScript_PlaySound 0x005BC7F0 makes a new instance at each entry, its ducks its own: the earlier instance's,
// stopped by ForScript_StopSound 0x005BA100, release on beside the new one's attack, not restarted by it.
#[test]
fn a_mode_entered_again_plays_a_new_instance_beside_the_old_ones_release() {
    let (mut d, mut p) = ducking_after(&[GameMode::Dead]);
    let (first, path) = p.instances[0];
    p.apply(d.update_ducking(GameMode::Explore, None, 1.0));
    p.apply(d.update_ducking(GameMode::Dead, None, 1.0));
    assert_eq!(p.playing(), vec![ON_DEATH]);
    let (second, _) = p.instances[0];
    assert_ne!(second, first);
    // The old instance's duck in its release, the new one's fresh.
    let (old, new) = ((first, path), (second, path));
    d.running.insert(old, (false, vec![released(1.0, 0.0, 2.0, 0.5)]));
    d.running.insert(new, (true, vec![envelope(1.0, 0.0, 2.0, 0.0)]));
    // Release 0.5 + 0.5·0.5/2 = 0.625; attack 1 - 0.5·1/1 = 0.5: each on its own timer, the smaller heard.
    let gains = d.step(std::slice::from_ref(&new), 0.5);
    assert_eq!(gains.get("music"), Some(&0.5));
    // 0.75 s on: the release at 0.5 + 1.25·0.5/2 = 0.8125, still running; the attack is over, held at 0.
    let gains = d.step(&[new], 0.75);
    assert_eq!(gains.get("music"), Some(&0.0));
    assert_eq!(d.running.len(), 2);
}

// 0x005BD52E..0x005BD5D2: every category back to 1, then each instance's ducks updated by dt, the smallest winning;
// a category whose ducks are all over has none, so it is back at 1.
#[test]
fn each_frame_the_gains_come_only_from_the_ducks_stepped() {
    let mut d: Ducking<Source> = Ducking::default();
    let (a, b) = ((0, ON_DEATH), (1, ON_CUTSCENE));
    d.running.insert(a, (true, vec![envelope(1.0, 0.0, 1.0, 0.5)]));
    d.running.insert(b, (true, vec![envelope(1.0, 0.0, 1.0, 0.0)]));
    let gains = d.step(&[a, b], 0.5);
    assert_eq!(gains.get("music"), Some(&0.5), "the smaller of 0.75 and 0.5");
    // Both stopped: past the attack, through the hold, into the release, past it.
    d.step(&[], 1.0);
    d.step(&[], 0.0);
    d.step(&[], 0.0);
    let gains = d.step(&[], 2.0);
    assert_eq!(gains.get("music"), None);
    assert!(d.running.is_empty());
}

#[test]
fn continuing_sources_keep_their_attack_and_do_not_reload_orders() {
    let mut d = Ducking::default();
    let source = [(ON_DEATH, ())];
    let gains = d.step_sources(source, 0.25, |_, _| {
        vec![parse_duck_order("#duck:music,1000,0,1000,-60").unwrap()]
    });
    assert_eq!(gains.get("music"), Some(&0.75));
    let gains = d.step_sources(source, 0.25, |_, _| panic!("reloaded a running duck"));
    assert_eq!(gains.get("music"), Some(&0.5));
}

// 0x005B9170 → 0x005B6240: a source started again revives its own ducks by OnStart; a new one takes its event's
// orders.
#[test]
fn a_start_revives_the_ducks_kept_and_makes_new_ones_from_the_orders() {
    let mut d: Ducking<Source> = Ducking::default();
    let orders = || vec![parse_duck_order("#duck:music,1000,0,1000,-60").unwrap()];
    assert_eq!(d.start((0, ON_DEATH), orders), 1);
    assert!(d.is_running(&(0, ON_DEATH)) && d.is_playing(&(0, ON_DEATH)));
    d.step(&[], 1.5);
    assert!(d.is_running(&(0, ON_DEATH)) && !d.is_playing(&(0, ON_DEATH)));
    // Revived in its hold: it holds on at its gain, the orders not asked again.
    assert_eq!(d.start((0, ON_DEATH), || panic!("asked")), 1);
    assert_eq!(d.step(&[(0, ON_DEATH)], 0.5).get("music"), Some(&0.0));
}

/// What `SetPaused` gives `SoundManager::SetCategoryPaused`: the speech, in the exe's order.
const SPEECH: [&str; 3] = ["VOambient", "VOconversation", "VOnarration"];

/// `CClientExoApp::SetPaused` 0x005D6740: a pause in explore, combat, death, a conversation or a cutscene (modes 0,
/// 1, 2, 4, 5: 0x005D67FC..0x005D6812) plays one instance of OnGamePause (0x005D683C) and pauses no category.
#[test]
fn set_paused_0x005d6740_a_pause_in_the_ducking_modes_plays_on_game_pause() {
    for mode in [
        GameMode::Explore,
        GameMode::Combat,
        GameMode::Dead,
        GameMode::Dialog,
        GameMode::Cutscene,
    ] {
        let mut d: Ducking<Source> = Ducking::default();
        let mut p = Played::default();
        assert_eq!(p.paused(d.pause_changed(true, mode)), None, "{mode:?}");
        assert_eq!(p.playing(), ["audio_categories/ducking/OnGamePause"], "{mode:?}");
    }
}

/// 0x005D684E..0x005D68E3: a pause in the GUI mode (3) plays no duck and pauses the three speech categories.
#[test]
fn set_paused_0x005d6740_a_gui_pause_holds_the_speech_and_plays_no_duck() {
    let mut d: Ducking<Source> = Ducking::default();
    let mut p = Played::default();
    assert_eq!(
        p.paused(d.pause_changed(true, GameMode::Gui)),
        Some((&SPEECH[..], true))
    );
    assert!(p.playing().is_empty());
}

/// A pause in any other mode plays nothing and pauses nothing (only 0, 1, 2, 4, 5 reach 0x005D6814 and only 3
/// passes 0x005D6851), yet the pause is made: the unpause after it is a change.
#[test]
fn set_paused_0x005d6740_a_pause_in_another_mode_does_nothing_to_the_sound() {
    for mode in [
        GameMode::FlyCam,
        GameMode::Fixed,
        GameMode::Pregame,
        GameMode::Loading,
        GameMode::Movie,
        GameMode::CharGen,
        GameMode::PartyPicker,
    ] {
        let mut d: Ducking<Source> = Ducking::default();
        let mut p = Played::default();
        assert_eq!(p.paused(d.pause_changed(true, mode)), None, "{mode:?}");
        assert!(p.playing().is_empty(), "{mode:?}");
        assert_eq!(
            p.paused(d.pause_changed(false, mode)),
            Some((&SPEECH[..], false)),
            "{mode:?}"
        );
    }
}

/// Every unpause stops OnGamePause (0x005D691D) and releases the speech (0x005D6956, 0x005D698C, 0x005D69C2),
/// whatever the mode the pause began in or the mode now.
#[test]
fn set_paused_0x005d6740_every_unpause_stops_the_duck_and_releases_the_speech() {
    for (from, to) in [
        (GameMode::Explore, GameMode::Explore),
        (GameMode::Gui, GameMode::Gui),
        (GameMode::Combat, GameMode::Loading),
        (GameMode::Dialog, GameMode::Gui),
        (GameMode::Loading, GameMode::Explore),
    ] {
        let mut d: Ducking<Source> = Ducking::default();
        let mut p = Played::default();
        p.paused(d.pause_changed(true, from));
        assert_eq!(
            p.paused(d.pause_changed(false, to)),
            Some((&SPEECH[..], false)),
            "{from:?} {to:?}"
        );
        assert!(p.playing().is_empty(), "{from:?} {to:?}");
    }
}

/// The duck is the change's: a pause begun in explore keeps OnGamePause, the same instance, through a screen opened
/// over it (whose own SetPaused(1) changes nothing, 0x005D677A) and back, until the unpause; a pause begun in the
/// GUI mode starts none when the mode is explore again.
#[test]
fn set_paused_0x005d6740_the_duck_lasts_from_its_pause_to_the_unpause() {
    let mut d: Ducking<Source> = Ducking::default();
    let mut p = Played::default();
    p.paused(d.pause_changed(true, GameMode::Explore));
    let instances = p.instances.clone();
    assert_eq!(
        p.paused(d.pause_changed(true, GameMode::Gui)),
        None,
        "the speech is not held: no change"
    );
    p.apply(d.update_ducking(GameMode::Gui, None, 1.0));
    assert_eq!(p.paused(d.pause_changed(true, GameMode::Explore)), None);
    p.apply(d.update_ducking(GameMode::Explore, None, 1.0));
    assert_eq!(p.instances, instances);
    p.paused(d.pause_changed(false, GameMode::Gui));
    assert!(p.playing().is_empty());

    let mut d: Ducking<Source> = Ducking::default();

    let mut p = Played::default();
    p.paused(d.pause_changed(true, GameMode::Gui));
    assert_eq!(p.paused(d.pause_changed(true, GameMode::Explore)), None);
    assert!(p.playing().is_empty());
}

/// 0x005D677A: asking for the pause as it is touches no sound: an unpause of a running game releases nothing and
/// stops nothing, a second pause plays no second instance and holds the speech no second time.
#[test]
fn set_paused_0x005d6740_no_change_touches_no_sound() {
    let mut d: Ducking<Source> = Ducking::default();
    let mut p = Played::default();
    assert_eq!(p.paused(d.pause_changed(false, GameMode::Gui)), None);
    assert!(p.playing().is_empty());
    p.paused(d.pause_changed(true, GameMode::Explore));
    assert_eq!(p.paused(d.pause_changed(true, GameMode::Explore)), None);
    assert_eq!(p.playing().len(), 1);

    let mut d: Ducking<Source> = Ducking::default();

    let mut p = Played::default();
    p.paused(d.pause_changed(true, GameMode::Gui));
    assert_eq!(p.paused(d.pause_changed(true, GameMode::Gui)), None);
}

/// ForScript_PlaySound (0x005BC7F0, called at 0x005D683C) makes a new instance at each pause, with its own ducks:
/// the pause after an unpause is not the instance the unpause stopped.
#[test]
fn set_paused_0x005d6740_each_pause_plays_a_new_instance() {
    let mut d: Ducking<Source> = Ducking::default();
    let mut p = Played::default();
    p.paused(d.pause_changed(true, GameMode::Combat));
    let first = p.instances.clone();
    p.paused(d.pause_changed(false, GameMode::Combat));
    p.paused(d.pause_changed(true, GameMode::Combat));
    assert_eq!(p.playing(), [ON_GAME_PAUSE]);
    assert_ne!(p.instances, first);
}

/// ForScript_StopSound (0x005BA100, called at 0x005D691D) is asked for OnGamePause alone: the modes' own events
/// (`UpdateDucking` 0x005BD220) play on through the unpause, and a mode's change stops no OnGamePause.
#[test]
fn set_paused_0x005d6740_the_unpause_stops_only_on_game_pause() {
    let mut d: Ducking<Source> = Ducking::default();
    let mut p = Played::default();
    p.paused(d.pause_changed(true, GameMode::Explore));
    p.apply(d.update_ducking(GameMode::Dead, None, 1.0));
    assert_eq!(p.playing(), [ON_GAME_PAUSE, ON_DEATH]);
    p.apply(d.update_ducking(GameMode::Loading, None, 1.0));
    assert_eq!(p.playing(), [ON_GAME_PAUSE, ON_GAME_LOADING]);
    p.paused(d.pause_changed(false, GameMode::Loading));
    assert_eq!(p.playing(), [ON_GAME_LOADING]);
}
