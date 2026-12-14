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

fn sound_app(install: Arc<paragon_assets::Index>) -> App {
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
    app
}

#[test]
fn interface_and_engine_requests_start_separate_manager_events() {
    use crate::audio::mixer::{Mixer, tests::event_named};
    use crate::conversation::cutscene::{CutsceneSound, Cutscenes};
    use crate::scripting::install_data::test_table;
    use paragon_formats::gda::Cell::{Int, Text};
    let install =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-interface-events"), None, None).unwrap();
    install.add_virtual_file(
        "test",
        "sound_gui.gda",
        test_table(&["ID", "Click"], &[&[Int(1), Text("gui/click".into())]]),
    );
    let mut app = sound_app(Arc::new(install));
    app.init_resource::<Cutscenes>()
        .init_resource::<super::cutscene::CutsceneVoices>()
        .add_message::<CutsceneSound>()
        .add_systems(
            Update,
            (super::interface::interface_sounds, super::cutscene::cutscene_sounds)
                .chain()
                .after(script_requests),
        );
    let world = app.world_mut();
    for name in ["script", "gui", "cut", "direct"] {
        let event = event_named(&format!("{name}/click"), &["#duck:music,1,0,1,-6"]);
        world.resource::<Mixer>().bank.cache_test_project(name, event.fev);
    }
    let sounds = world.resource::<InterfaceSounds>();
    sounds.event("direct/click");
    sounds.push(1, "Click");
    world.write_message(SoundRequest::Engine("script/click"));
    world.write_message(CutsceneSound::Engine { path: "cut/click" });
    world.write_message(CutsceneSound::StopAll);
    for _ in 0..2 {
        app.update();
        let mut mixer = app.world_mut().resource_mut::<Mixer>();
        let paths: Vec<_> = mixer.ducking_events().iter().map(|(_, event)| event.path()).collect();
        assert_eq!(paths, ["script/click", "direct/click", "gui/click", "cut/click"]);
    }
}

#[test]
fn interface_sounds_resolve_dlc_extension_rows_from_merged_sound_gui() {
    use crate::audio::mixer::{Mixer, tests::event_named};
    use crate::scripting::install_data::test_table;
    use paragon_formats::gda::Cell::{Int, Text};

    let dir = std::env::temp_dir().join(format!("paragon_sound_gui_merge_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("packages/core/data")).unwrap();

    let install = paragon_assets::Index::build(&dir, None, None).unwrap();
    install.add_virtual_file(
        "base",
        "m2da_base.gda",
        test_table(&["ID", "Worksheet"], &[&[Int(152), Text("sound_gui".into())]]),
    );
    install.add_virtual_file(
        "base",
        "sound_gui.gda",
        test_table(&["ID", "Click"], &[&[Int(1), Text("gui/base".into())]]),
    );
    install.add_virtual_file(
        "ep1",
        "sound_gui_gxa.gda",
        test_table(&["ID", "Click"], &[&[Int(20000), Text("gui/rune_craft".into())]]),
    );

    let mut app = sound_app(Arc::new(install));
    app.add_systems(Update, super::interface::interface_sounds.after(script_requests));
    let event = event_named("gui/rune_craft", &["#duck:music,1,0,1,-6"]);
    app.world()
        .resource::<Mixer>()
        .bank
        .cache_test_project("gui", event.fev);
    app.world().resource::<InterfaceSounds>().push(20000, "Click");
    app.update();
    let mut mixer = app.world_mut().resource_mut::<Mixer>();
    let paths: Vec<_> = mixer.ducking_events().iter().map(|(_, e)| e.path()).collect();
    assert_eq!(paths, ["gui/rune_craft"]);

    let _ = std::fs::remove_dir_all(&dir);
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
    let mut app = sound_app(install);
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

/// Minimal FEV1 project and FSB4 bank. The marker identifies both the project and the length of line 7.
fn write_audio(folder: &std::path::Path, name: &str, seconds: u32) {
    use paragon_formats::{fev, fsb};
    use std::fs;
    fs::create_dir_all(folder).unwrap();
    let mut project = b"FEV1".to_vec();
    project.extend(fev::VERSION.to_le_bytes());
    project.extend([0; 8]);
    let label = format!("source{seconds}\0");
    project.extend((label.len() as u32).to_le_bytes());
    project.extend(label.as_bytes());
    project.extend(0u32.to_le_bytes());
    project.extend(7u32.to_le_bytes());
    project.extend(b"master\0");
    project.extend(1.0f32.to_le_bytes());
    project.extend([0; 32]);
    fs::write(folder.join(format!("{name}.FeV")), project).unwrap();

    let mut bank = b"FSB4".to_vec();
    bank.extend(1u32.to_le_bytes());
    bank.extend((fsb::SAMPLE_HEADER_SIZE as u32).to_le_bytes());
    bank.extend(32u32.to_le_bytes());
    bank.extend(fsb::VERSION.to_le_bytes());
    bank.extend(fsb::bank_mode::MPEG_PADDED.to_le_bytes());
    bank.extend([0; 24]);
    let mut sample = [0u8; fsb::SAMPLE_HEADER_SIZE];
    sample[..2].copy_from_slice(&(fsb::SAMPLE_HEADER_SIZE as u16).to_le_bytes());
    sample[2..9].copy_from_slice(b"7_m.wav");
    sample[32..36].copy_from_slice(&(seconds * 100).to_le_bytes());
    sample[36..40].copy_from_slice(&32u32.to_le_bytes());
    sample[48..52].copy_from_slice(&fsb::mode::MPEG.to_le_bytes());
    sample[52..56].copy_from_slice(&100i32.to_le_bytes());
    sample[62..64].copy_from_slice(&1u16.to_le_bytes());
    bank.extend(sample);
    bank.extend([0; 32]);
    fs::write(folder.join(format!("{name}.FsB")), bank).unwrap();
}

#[test]
fn audio_banks_follow_active_install_sources() {
    use crate::audio::{Voices, mixer::Mixer, soundbank::SoundBank};
    use crate::world::level::Install;
    use std::fs;
    let root = std::env::temp_dir().join(format!("paragon-bank-order-{}", std::process::id()));
    let game = root.join("game");
    let docs = root.join("docs");
    let overlay = root.join("mod");
    fs::create_dir_all(docs.join("Settings")).unwrap();
    fs::write(
        docs.join("Settings/AddIns.xml"),
        br#"<AddInsList>
        <AddInItem UID="active" Enabled="1" Priority="200" ExtendedModuleUID="Single Player"/>
        <AddInItem UID="disabled" Enabled="0" Priority="100" ExtendedModuleUID="Single Player"/>
        <AddInItem UID="other" Enabled="1" Priority="100" ExtendedModuleUID="Other"/>
    </AddInsList>"#,
    )
    .unwrap();
    let names = ["BaSe", "DlC", "MoD", "GaMe", "UsEr"];
    for (source, first, marker) in [
        (game.join("packages/core"), 0, 1),
        (game.join("AddIns/disabled/module"), 0, 8),
        (game.join("AddIns/other/module"), 0, 9),
        (game.join("AddIns/active/module"), 0, 7),
        (docs.join("aDdInS/Active/Module"), 1, 2),
    ] {
        for name in &names[first..] {
            write_audio(&source.join("Audio/Sound"), name, marker);
            write_audio(
                &source.join(format!("Audio/VO/{}/vo", paragon_assets::voice())),
                &format!("vo{name}"),
                marker,
            );
        }
    }
    for (path, first, marker) in [
        (overlay.clone(), 2, 3),
        (game.join("packages/core/override"), 3, 4),
        (docs.join("packages/core/override/sub"), 4, 5),
    ] {
        for name in &names[first..] {
            write_audio(&path, name, marker);
            write_audio(&path, &format!("vo{name}"), marker);
        }
    }
    let campaign = "Single Player";
    let index = Arc::new(paragon_assets::Index::build_for_campaign(&game, Some(&docs), None, campaign).unwrap());
    index.add_override_folder("test", &overlay);
    // Verify the install selected readable fixtures before exercising playback and VO timing.
    for (name, marker) in names.iter().zip(1..=5) {
        let project = index.file(&format!("{name}.fev")).unwrap();
        let parsed = paragon_formats::fev::Project::parse(&fs::read(project).unwrap()).unwrap();
        assert_eq!(parsed.name, format!("source{marker}"));
        let path = index.file(&format!("vo{name}.fsb")).unwrap();
        let sample = paragon_data::sound_files::Bank::open(&path).unwrap();
        assert_eq!(sample.bank.samples[0].frames, marker * 100);
    }
    let bank = SoundBank::for_campaign(&game, campaign, index.packages());
    let voices = Voices::for_campaign(&game, crate::settings::Voice::Install, campaign, index.packages());
    let mut app = App::new();
    app.insert_resource(Install(index.clone()))
        .insert_resource(Mixer::with_sound_off(Arc::new(bank), false))
        .insert_resource(voices)
        .add_systems(First, super::read_sound_settings);
    app.update();
    let bank = &app.world().resource::<Mixer>().bank;
    let voices = &app.world().resource::<Voices>().0;
    let selected = |name: &str| {
        let vo = format!("vo{name}");
        (
            bank.project(name).map(|p| p.project.name.clone()),
            bank.bank(name)
                .map(|b| paragon_data::sound_files::seconds(&b.bank.samples[0])),
            voices.voice(&vo, 7, false).map(|clip| clip.seconds),
        )
    };
    let expected = |n: u32| (Some(format!("source{n}")), Some(n as f32), Some(n as f32));
    let actual = names.map(|name| selected(&name.to_ascii_lowercase()));
    assert_eq!(actual, [1, 2, 3, 4, 5].map(expected));
    index.remove_mod_overlays("test");
    assert_eq!(selected("mod"), expected(2));
    let next = paragon_assets::Index::build_for_campaign(&game, Some(&docs), None, "Other").unwrap();
    app.insert_resource(Install(Arc::new(next)));
    app.update();
    let bank = &app.world().resource::<Mixer>().bank;
    assert_eq!(bank.project("dlc").unwrap().project.name, "source9");
    let voices = app.world().resource::<Voices>();
    assert_eq!(voices.voice("vodlc", 7, false).unwrap().seconds, 9.0);
    fs::remove_dir_all(root).unwrap();
}
