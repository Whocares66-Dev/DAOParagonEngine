use super::interface::{InterfaceSound, InterfaceSounds};
use super::scripts::script_requests;
use crate::audio::Speak;
use crate::audio::music::MusicCommand;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::audio::sound_set::ProjectStep;
use paragon_core::gui::sound::SoundRequest;
use std::borrow::Cow;
use std::sync::Arc;

fn queued(sounds: &InterfaceSounds) -> Vec<InterfaceSound> {
    sounds.0.lock().unwrap().clone()
}

/// `GUI::GUIManager::PlaySound` 0x00522BF0 calls the backend's PlaySound (0x005BC7F0) on each call, and that makes
/// a new instance each time (0x005BC83A): two calls of the same path are two plays, neither taking the other's
/// place.
#[test]
fn play_sound_0x00522bf0_plays_a_new_instance_each_call() {
    let sounds = InterfaceSounds::default();
    sounds.event("gui/click");
    sounds.event("gui/click");
    assert_eq!(
        queued(&sounds),
        vec![
            InterfaceSound::Event("gui/click".to_owned()),
            InterfaceSound::Event("gui/click".to_owned()),
        ]
    );
}

/// The position, flag and settings are 0 (0x00522BF4 to 0x00522BF8): the path, exactly as given, is all that is
/// handed on; no place for it, and no row or column read from it.
#[test]
fn play_sound_0x00522bf0_hands_on_only_the_path_as_given() {
    let sounds = InterfaceSounds::default();
    sounds.event(" 43 Click ");
    assert_eq!(queued(&sounds), vec![InterfaceSound::Event(" 43 Click ".to_owned())]);
}

/// While the game is paused (`Time<Virtual>` paused: no fixed step runs, so Bevy keeps every message written until
/// the pause ends), a sound a rule asked for in a frame (the party's selection's click, `PlayGUISound(0x2B,
/// "Click")` of `CCParty::SetSelection` 0x006368F0) shall be played in that frame, and not again in the frames the
/// pause goes on.
#[test]
fn a_sound_asked_while_paused_is_played_once_in_the_frame_asked() {
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    app.add_plugins(bevy::time::TimePlugin)
        .insert_resource(crate::audio::mixer::tests::test_mixer())
        .insert_resource(crate::world::level::Install(install))
        .insert_resource(crate::audio::Voices(Arc::new(crate::audio::Silent)))
        .init_resource::<crate::audio::mixer::Listener>()
        .init_resource::<crate::audio::ambience::Ambience>()
        .init_resource::<InterfaceSounds>()
        .add_message::<MusicCommand>()
        .add_message::<Speak>()
        .add_message::<crate::audio::Hush>()
        .add_message::<crate::audio::CancelFadeOut>()
        .add_message::<ProjectStep>()
        .add_message::<SoundRequest>()
        .add_systems(Update, script_requests);
    app.world_mut().resource_mut::<Time<Virtual>>().pause();
    let click = SoundRequest::Gui {
        row: 0x2B,
        column: "Click",
    };
    app.world_mut().write_message(click);
    let sounds = app.world().resource::<InterfaceSounds>().clone();
    let played = vec![InterfaceSound::Play(0x2B, Cow::Borrowed("Click"))];
    app.update();
    assert_eq!(queued(&sounds), played, "played in the frame asked");
    app.update();
    app.update();
    assert_eq!(
        app.world().resource::<Messages<SoundRequest>>().len(),
        1,
        "the pause keeps the message"
    );
    assert_eq!(queued(&sounds), played, "not played again");
}
