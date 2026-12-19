use super::interface::{InterfaceSound, InterfaceSounds};
use super::scripts::script_requests;
use crate::audio::Speak;
use crate::audio::music::MusicCommand;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::gui::sound::SoundRequest;
use std::borrow::Cow;
use std::sync::Arc;

fn queued(sounds: &InterfaceSounds) -> Vec<InterfaceSound> {
    sounds.0.lock().unwrap().clone()
}

#[test]
fn sound_off_keeps_animation_assets_and_ui_and_script_writers_available() {
    use crate::audio::creature_sound::{ClipSound, NamedClips, ProjectileSound, StopAllSounds};
    use bevy::ecs::system::RunSystemOnce;

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()))
        .init_resource::<Assets<AnimationClip>>()
        .insert_resource(crate::settings::Settings {
            sound_off: true,
            ..default()
        })
        .add_plugins(super::GameSoundPlugin(default()));
    let world = app.world_mut();
    assert!(world.resource::<crate::audio::mixer::Mixer>().off);
    world
        .run_system_once(
            |_: NamedClips,
             _: MessageWriter<ClipSound>,
             _: MessageWriter<ProjectileSound>,
             _: MessageWriter<StopAllSounds>,
             mut music: MessageWriter<MusicCommand>,
             mut sounds: MessageWriter<SoundRequest>| {
                music.write(MusicCommand::Theme("music/_menu".into()));
                sounds.write(SoundRequest::Gui {
                    row: 1,
                    column: "Click",
                });
            },
        )
        .unwrap();
    world.resource::<InterfaceSounds>().event("gui/click");
    world.run_schedule(Last);
    assert!(queued(world.resource::<InterfaceSounds>()).is_empty());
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
        let mixer = app.world().resource::<Mixer>();
        let paths: Vec<_> = mixer
            .ducking_events()
            .iter()
            .map(|(_, e)| e.path().to_owned())
            .collect();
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
    let mixer = app.world().resource::<Mixer>();
    let paths: Vec<_> = mixer
        .ducking_events()
        .iter()
        .map(|(_, e)| e.path().to_owned())
        .collect();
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
        <AddInItem UID="active" Enabled="1" Priority="200" Format="1" ExtendedModuleUID="Single Player"><Type>1</Type></AddInItem>
        <AddInItem UID="disabled" Enabled="0" Priority="100" Format="1" ExtendedModuleUID="Single Player"><Type>1</Type></AddInItem>
        <AddInItem UID="other" Enabled="1" Priority="100" Format="1" ExtendedModuleUID="Other"><Type>1</Type></AddInItem>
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

/// A sound-set entry with one guaranteed choice. Its event plays loop.wav, without a sample named 7_m.
fn cry_app() -> (App, u32, Entity) {
    use crate::audio::{
        Pcm, RestartVoice, SpeakScratch, SpeakSet, StartVoice, VoiceAnswered, VoiceBegan, VoiceDecideSet, mixer::Mixer,
        paper_creature, sound_voices, speak,
    };
    use crate::scripting::install_data::test_table;
    use paragon_core::world::creature::set_sound_set::set_sound_set;
    use paragon_formats::gda::Cell::Int;

    let install = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-cry"), None, None).unwrap();
    install.add_virtual_file(
        "test",
        "sst_ss_a.gda",
        test_table(&["ID", "Count"], &[&[Int(1), Int(1)], &[Int(18), Int(1)]]),
    );
    install.add_virtual_file(
        "test",
        "sse_ss_a.gda",
        test_table(&["ID", "StrID"], &[&[Int(100), Int(7)], &[Int(1800), Int(7)]]),
    );
    let mut app = sound_app(Arc::new(install));
    app.init_resource::<Assets<Pcm>>()
        .add_message::<StartVoice>()
        .add_message::<RestartVoice>()
        .add_message::<VoiceBegan>()
        .add_message::<VoiceAnswered>()
        .init_resource::<SpeakScratch>()
        .add_systems(
            PostUpdate,
            (
                speak.in_set(VoiceDecideSet),
                paper_creature.pipe(sound_voices).in_set(SpeakSet).after(VoiceDecideSet),
            ),
        );
    crate::creature::face::register(&mut app);

    let mixer = app.world().resource::<Mixer>();
    crate::audio::mixer::tests::cache_test_sound(mixer);
    let mut project = mixer.bank.project("fixture").unwrap();
    let event = &mut Arc::make_mut(&mut project).events[0];
    event.path = "ss_a/VO/7_m".into();
    event.event.name = "7_m".into();
    mixer.bank.cache_test_project("ss_a", project);
    let rules = rules::rules_mut(app.world_mut());
    let hero = rules.hero();
    set_sound_set(rules, hero, "ss_a", false);
    let figure = crate::scripting::objects::spawn_drawing(app.world_mut(), hero, Transform::IDENTITY);
    (app, hero, figure)
}

/// CCCreature::PlaySoundSetVoice 0x0069FE50 and AnimBase::PlayVoice 0x00A5DA60 stop the old voice
/// before publishing the resolved replacement, including when the event selects a differently named wave.
#[test]
fn event_only_cry_survives_its_own_hush() {
    use crate::audio::{MixerVoice, Speaking, VoiceSlot, mixer::Mixer};
    let (mut app, creature, figure) = cry_app();
    app.world_mut().write_message(SoundRequest::SoundSet {
        creature,
        set: "ss_a".into(),
        entry: 1,
        probability: 1.0,
        force: false,
    });
    app.update();
    let world = app.world_mut();
    let mut voices = world.query::<(&Speaking, &MixerVoice)>();
    let (speaking, voice) = voices.single(world).expect("the creature keeps its new voice");
    assert_eq!(speaking.0, VoiceSlot::Bark(figure));
    let mixer = world.resource::<Mixer>();
    let [id] = voice.voices[..] else {
        panic!("expected one wave")
    };
    assert!(mixer.alive(id) && !mixer.is_stopping(id));
}

/// At 0x0069FF03 a forced line asks HasVoice, including a voice parked on
/// the face before its first audible frame. No Speaking entity exists yet.
#[test]
fn combat_death_replaces_a_dialogue_voice_waiting_for_its_face() {
    use crate::audio::{SpeakScratch, Speaking, VoiceClip, VoiceSlot, VoiceSpeaker};
    let Some(install) = crate::test_support::install() else {
        return;
    };
    let (mut app, creature, figure) = cry_app();
    app.update();
    crate::creature::face::attach_line_face(app.world_mut(), figure, &install);
    app.world_mut().resource_mut::<SpeakScratch>().parked.push(Speak {
        slot: VoiceSlot::Conversation,
        speaker: Some(creature),
        clip: VoiceClip {
            line: "36454_m".into(),
            event: None,
            seconds: 3.0,
            tone: None,
        },
        reverb: String::new(),
        keep_previous: Some(false),
        face_level: Speak::VOICE_LEVEL,
        actor_entity: None,
        cut_emitter: None,
    });
    app.world_mut().write_message(SoundRequest::SoundSet {
        creature,
        set: "ss_a".into(),
        entry: 18, // PlaySoundSet forces COMBAT DEATH even when the script does not.
        probability: 1.0,
        force: false,
    });
    app.update();
    let world = app.world_mut();
    let stops = world.resource::<Messages<paragon_core::animation::play::StopVoice>>();
    assert!(
        stops
            .get_cursor()
            .read(stops)
            .any(|s| s.object == creature && s.cancel_fade)
    );
    assert!(world.resource::<SpeakScratch>().parked.is_empty());
    assert!(world.get::<crate::creature::face::FacePlay>(figure).is_none());
    let mut voices = world.query::<(&Speaking, &VoiceSpeaker)>();
    let (slot, speaker) = voices.single(world).expect("forced cry started");
    assert_eq!((slot.0, speaker.0), (VoiceSlot::Bark(figure), creature));
}

/// A failed non-keeping request still stops the old voice and its face
/// (0x00A5DAD0), while a failed keeping request preserves them.
#[test]
fn failed_replacement_answers_has_voice_after_stopping_the_speaker() {
    use crate::audio::{Speaking, VoiceAnswered, VoiceClip, VoiceSlot, VoiceSpeaker};
    let (mut app, creature, figure) = cry_app();
    let old = app
        .world_mut()
        .spawn((Speaking(VoiceSlot::Bark(figure)), VoiceSpeaker(creature)))
        .id();
    let mut answers = app.world().resource::<Messages<VoiceAnswered>>().get_cursor();
    for keep in [true, false] {
        app.world_mut().write_message(Speak {
            slot: VoiceSlot::Conversation,
            speaker: Some(creature),
            clip: VoiceClip {
                line: "sample".into(),
                event: None,
                seconds: 3.0,
                tone: None,
            },
            reverb: String::new(),
            keep_previous: Some(keep),
            face_level: Speak::VOICE_LEVEL,
            actor_entity: None,
            cut_emitter: None,
        });
        app.update();
        let world = app.world();
        let answer = answers
            .read(world.resource::<Messages<VoiceAnswered>>())
            .next()
            .unwrap();
        assert!(!answer.started);
        assert_eq!(answer.has_voice, keep);
        assert_eq!(world.get_entity(old).is_ok(), keep);
    }
}

/// The unforced script gate (0x006B57AF) and PlayVoice (0x00A5DABE)
/// both require an active channel before an old voice can block a cry.
#[test]
fn unforced_cry_replaces_loading_voice_but_keeps_a_sounding_one() {
    use crate::audio::{
        MixerVoice, Speaking, VoiceSlot, VoiceSpeaker,
        mixer::{Mixer, tests},
    };
    for sounding in [false, true] {
        let (mut app, creature, figure) = cry_app();
        let world = app.world_mut();
        let mut mixer = world.resource_mut::<Mixer>();
        let id = if sounding {
            tests::test_voice_sounding(&mut mixer, figure, 2.0, 0.0)
        } else {
            mixer.play(tests::test_spec())
        };
        let old = world
            .spawn((
                Speaking(VoiceSlot::Conversation),
                VoiceSpeaker(creature),
                MixerVoice {
                    voices: vec![id],
                    speaker: Some(creature),
                    at_listener: false,
                },
            ))
            .id();
        world.write_message(SoundRequest::SoundSet {
            creature,
            set: "ss_a".into(),
            entry: 1,
            probability: 1.0,
            force: false,
        });
        app.update();
        let world = app.world_mut();
        assert_eq!(world.get_entity(old).is_ok(), sounding);
        let mut voices = world.query::<&Speaking>();
        let expected = if sounding {
            VoiceSlot::Conversation
        } else {
            VoiceSlot::Bark(figure)
        };
        assert_eq!(voices.single(world).unwrap().0, expected);
    }
}

/// BuildVoiceOverName formats the event with %d but names the face with FromUnsignedLong.
#[test]
fn high_sound_set_reference_keeps_its_signed_event_and_unsigned_face() {
    use crate::audio::{
        VoiceSource,
        mixer::tests::{event_named, test_mixer},
    };
    let mixer = test_mixer();
    let bank = &mixer.bank;
    bank.cache_test_project("ss_high", event_named("ss_high/VO/-2_f", &[]).fev);
    let voice = paragon_core::audio::sound_set::play_sound_set_voice(
        "ss_high",
        u32::MAX - 1,
        false,
        true,
        |path| bank.event(path).is_some(),
        "",
    );
    let clip = bank.sound_set_voice(bank, "ss_high", voice.name).unwrap();
    assert_eq!(clip.line, "4294967294_f");
    assert_eq!(clip.event.as_deref().unwrap().asked, "ss_high/VO/-2_f");
}

/// Conversation::BuildVoiceOverName 0x007F2B70 chooses the female suffix only when EventExists
/// 0x005BBBD0 finds its path or a listing in a VO template.
#[test]
fn orphan_female_wave_uses_male_event() {
    use crate::audio::{VoiceSource, mixer::tests::event_named, soundbank::SoundBank};
    use paragon_formats::fsb;
    use std::fs;

    let game = std::env::temp_dir().join(format!("paragon-orphan-vo-{}", std::process::id()));
    let folder = game.join("packages/core/override");
    write_audio(&folder, "orphan", 3);
    let path = folder.join("orphan.FsB");
    let mut bytes = fs::read(&path).unwrap();
    let header_end = fsb::HEADER_SIZE + fsb::SAMPLE_HEADER_SIZE;
    let mut female = bytes[fsb::HEADER_SIZE..header_end].to_vec();
    female[4] = b'f';
    female[32..36].copy_from_slice(&500u32.to_le_bytes());
    bytes.splice(header_end..header_end, female);
    bytes.extend([0; 32]);
    bytes[4..8].copy_from_slice(&2u32.to_le_bytes());
    bytes[8..12].copy_from_slice(&(2 * fsb::SAMPLE_HEADER_SIZE as u32).to_le_bytes());
    bytes[12..16].copy_from_slice(&64u32.to_le_bytes());
    fs::write(path, bytes).unwrap();
    let bank = SoundBank::new(&game);
    bank.cache_test_project("orphan", event_named("orphan/VO/7_m", &[]).fev);
    assert!(bank.bank("orphan").unwrap().find("7_f").is_some());
    let clip = bank.voice("orphan", 7, true).unwrap();
    fs::remove_dir_all(&game).unwrap();
    assert_eq!((clip.line.as_str(), clip.seconds), ("7_m", 3.0));
    assert_eq!(clip.event.as_deref().unwrap().asked, "orphan/VO/7_m");
}

/// ActionSound::Stop (0x007CD2D0) calls SoundEventInstance::Stop (0x005B9330) with immediate set,
/// even for an event authored to fade for two seconds.
#[test]
fn seek_immediately_stops_action_sound() {
    use super::cutscene::{CutsceneVoices, cutscene_sounds};
    use crate::audio::mixer::{
        Listener, Mixer, VoiceSpec,
        tests::{stop_delay, test_mixer, test_spec},
    };
    use crate::conversation::cutscene::{CutsceneSound, Cutscenes};
    use std::collections::HashMap;

    let mut mixer = test_mixer();
    let id = mixer.play(VoiceSpec {
        fade_out: 2.0,
        ..test_spec()
    });
    let mut app = App::new();
    app.insert_resource(mixer)
        .init_resource::<Listener>()
        .init_resource::<Cutscenes>()
        .insert_resource(CutsceneVoices(HashMap::from([((0, 1), id)])))
        .add_message::<CutsceneSound>()
        .add_systems(Update, cutscene_sounds);
    app.world_mut().write_message(CutsceneSound::StopAll);
    app.update();
    assert_eq!(stop_delay(app.world().resource::<Mixer>(), id), Some(0.0));
}

/// GUIManager::PlayGUISound (0x00522C30) and StopGUISound (0x00522DC0) both test the cell's length.
/// Whitespace names a path of its own. Only an empty cell falls back to the loop in row zero.
#[cfg(feature = "gui")]
#[test]
fn gui_stop_uses_play_lookup() {
    use super::interface::interface_sounds;
    use crate::audio::mixer::{
        Mixer,
        tests::{event_named, test_mixer, test_spec},
    };
    use crate::scripting::install_data::test_table;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_formats::gda::Cell::{Int, Text};

    let install = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-gui-stop"), None, None).unwrap();
    install.add_virtual_file(
        "test",
        "sound_gui.gda",
        test_table(
            &["ID", "Click"],
            &[
                &[Int(0), Text("gui/loop".into())],
                &[Int(1), Text(" \t ".into())],
                &[Int(2), Text(String::new())],
            ],
        ),
    );
    let mut mixer = test_mixer();
    let mut spec = test_spec();
    spec.looping = true;
    let id = mixer.play(spec);
    mixer.on_start(&[id], &event_named("gui/loop", &[]));
    let mut world = World::new();
    world.insert_resource(crate::world::level::Install(Arc::new(install)));
    world.insert_resource(mixer);
    world.init_resource::<crate::audio::mixer::Listener>();
    world.init_resource::<InterfaceSounds>();
    world.resource::<InterfaceSounds>().stop(1, "Click");
    world.run_system_once(interface_sounds).unwrap();
    assert!(!world.resource::<Mixer>().is_stopping(id));
    world.resource::<InterfaceSounds>().stop(2, " \tCLICK ");
    world.run_system_once(interface_sounds).unwrap();
    assert!(world.resource::<Mixer>().is_stopping(id));
}

/// CCCreature::PlaySoundSet 0x006B5740 uses the current project before ForScript_SetSoundSet
/// 0x006BD0E0 can unload it. Set B has no matching entry.
#[test]
fn play_a_then_assign_b_same_tick() {
    use crate::audio::mixer::Mixer;
    use paragon_core::game_modes::chargen::sound_set_messages::{
        handle_message_set_sound_set, handle_message_test_sound_set,
    };
    let (mut app, hero, _) = cry_app();
    let mixer = app.world().resource::<Mixer>();
    let event = crate::audio::mixer::tests::event_named("ss_a/VO/7_m", &["#music:from_a,1,0"]);
    let mut project = mixer.bank.project("ss_a").unwrap();
    Arc::make_mut(&mut project).events[0].event.parameters = event.event().parameters.clone();
    mixer.bank.cache_test_project("ss_a", project);
    let world = rules::rules_mut(app.world_mut());
    let mut paper = world.creature(hero).unwrap().voice.clone();
    assert!(handle_message_test_sound_set(world, true, Some(&paper), 1));
    assert!(handle_message_set_sound_set(world, true, Some(&mut paper), "ss_b"));
    app.update();
    let orders = app.world_mut().resource_mut::<Mixer>().take_music_orders();
    assert_eq!(
        orders.iter().map(|order| order.track.as_str()).collect::<Vec<_>>(),
        ["from_a"]
    );
}

/// Part of `CCPlaceable::PlayOpenContainerSound` (0x0074C2B0): `interface_sounds` consumes
/// `Interface::open_container_sound`, playing it once when `open_container` is active and discarding any stale
/// path if the container closed before the sound system ran.
#[test]
fn open_container_sound_plays_when_container_open_and_drops_when_closed() {
    use super::interface::interface_sounds;
    use crate::audio::mixer::{Mixer, tests::event_named};
    use paragon_core::gui::Interface;

    let install =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-open-container"), None, None).unwrap();
    let mut app = sound_app(Arc::new(install));
    app.add_systems(Update, interface_sounds);
    let event = event_named("plc/open", &["#duck:music,1,0,1,-6"]);
    app.world()
        .resource::<Mixer>()
        .bank
        .cache_test_project("plc", event.fev);

    // Closed container: stale sound is cleared without playing.
    app.world_mut().resource_mut::<Interface>().open_container_sound = Some("plc/open".into());
    app.update();
    assert!(app.world().resource::<Interface>().open_container_sound.is_none());
    assert!(app.world().resource::<Mixer>().ducking_events().is_empty());

    // Open container: sound plays once and is cleared so subsequent frames do not replay it.
    {
        let mut ui = app.world_mut().resource_mut::<Interface>();
        ui.open_container = Some(42);
        ui.open_container_sound = Some("plc/open".into());
    }
    app.update();
    assert!(app.world().resource::<Interface>().open_container_sound.is_none());
    let paths: Vec<_> = app
        .world()
        .resource::<Mixer>()
        .ducking_events()
        .iter()
        .map(|(_, e)| e.path().to_owned())
        .collect();
    assert_eq!(paths, ["plc/open"]);

    // Second frame with nothing queued does not replay or dirty `Interface`.
    app.update();
    assert_eq!(app.world().resource::<Mixer>().ducking_events().len(), 1);
}

mod pinned;
