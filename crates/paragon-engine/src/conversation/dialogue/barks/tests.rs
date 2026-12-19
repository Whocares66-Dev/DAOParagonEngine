use super::*;
use crate::audio::{self, Speaking, VoiceSpeaker};
use paragon_core::conversation::file::{ConversationFile, FileLine};
use paragon_core::conversation::walk::Conversation;
use paragon_core::world::state::object::ObjectType;
use std::sync::Arc;
use std::time::Duration;

fn bark(no_vo_in_game: bool) -> (App, u32, Entity) {
    let mut app = App::new();
    let mut world = paragon_core::world::World::default();
    let area = world.add(ObjectType::Area, "area", "a", world.module(), default());
    let hero = world.hero();
    world.put_in_area(hero, area);
    let owner = world.add(ObjectType::Creature, "owner", "o", area, default());
    world
        .game_mode_controller_mut()
        .set_mode_for_test(paragon_core::gui::GameMode::Explore);
    seam::rules_into(app.world_mut(), world);
    let empty = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/empty-install");
    let index = paragon_assets::Index::build(&empty, None, None).unwrap();
    app.insert_resource(crate::world::level::Install(Arc::new(index)))
        .insert_resource(Voices(Arc::new(audio::Tone(audio::Pcm::tone(330., 1., 8000)))))
        .init_resource::<Talks>()
        .init_resource::<crate::scripting::ScriptCache>()
        .init_resource::<Time<crate::frame::Frame>>()
        .init_resource::<Assets<audio::Pcm>>()
        .add_message::<Speak>()
        .add_message::<Hush>()
        .add_message::<audio::StartVoice>()
        .add_message::<audio::RestartVoice>()
        .add_message::<audio::VoiceBegan>()
        .add_message::<audio::VoiceAnswered>()
        .add_message::<BarkText>()
        .init_resource::<audio::SpeakScratch>()
        .add_systems(Update, bark_on)
        .add_systems(
            PostUpdate,
            (audio::speak, bark_voiced, (|| None::<u32>).pipe(audio::sound_voices)).chain(),
        );
    let entity = crate::scripting::objects::spawn_drawing(app.world_mut(), owner, Transform::default());
    let file = ConversationFile {
        name: "talk".into(),
        voice_bank: "bank".into(),
        lines: vec![Some(FileLine {
            text: 7,
            inline_text: Some("Hello".into()),
            ambient: true,
            no_vo_in_game,
            ..default()
        })],
        ..default()
    };
    let mut barks = Barks::default();
    talk(app.world_mut(), |host| {
        barks
            .0
            .start_ambient(host, Conversation::open(Arc::new(file), owner, hero), 0);
    })
    .unwrap();
    assert!(barks.0.has_events());
    app.insert_resource(barks);
    (app, owner, entity)
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0) shortens the line's timer to 2 seconds only where
/// `AnimBase::PlayVoice` (0x00A5DA60) answers true; with keepPrevious it refuses a speaker still voicing, and the line
/// keeps its 7 seconds.
#[test]
fn refused_bark_keeps_seven_seconds() {
    let (mut app, owner, entity) = bark(false);
    let cry = app
        .world_mut()
        .spawn((Speaking(VoiceSlot::Bark(entity)), VoiceSpeaker(owner)))
        .id();
    app.update();
    app.world_mut().despawn(cry);
    app.world_mut()
        .resource_mut::<Time<crate::frame::Frame>>()
        .advance_by(Duration::from_secs(2));
    app.update();
    assert!(app.world().resource::<Barks>().0.entry(owner).is_some());
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0) takes `PlayVoice`'s (0x00A5DA60) answer inside its call: a voiced
/// line's 2 seconds (and its started flag) are set in the frame the line is played.
#[test]
fn a_voiced_bark_takes_its_answer_in_the_frame_it_plays() {
    let (mut app, owner, _) = bark(false);
    app.update();
    assert!(app.world().resource::<Barks>().0.entry(owner).unwrap().voiced());
}

/// PlayLine 0x006FE4A0 passes the speaker's body emitter preset to PlayVoice 0x00A5DA60.
#[test]
fn bark_uses_body_reverb() {
    let (mut app, _, entity) = bark(false);
    app.world_mut()
        .entity_mut(entity)
        .insert(audio::creature_sound::BodyReverb("cave".into()));
    app.update();
    let asks = app.world().resource::<Messages<Speak>>();
    assert_eq!(asks.get_cursor().read(asks).next().unwrap().reverb, "cave");
}

/// `CAmbientDialogManager::Update` (0x006FF570) waits at a line's end while the speaker's animation has a voice not
/// finished (`HasVoice` 0x00A5C9D0, `IsVoiceFinished` 0x00A5D440), whatever the line: a NoVOIngame line waits for the
/// speaker's cry.
#[test]
fn silent_bark_waits_for_a_sound_set_cry() {
    let (mut app, owner, entity) = bark(true);
    app.update();
    app.world_mut()
        .spawn((Speaking(VoiceSlot::Bark(entity)), VoiceSpeaker(owner)));
    app.world_mut()
        .resource_mut::<Time<crate::frame::Frame>>()
        .advance_by(Duration::from_secs(7));
    app.update();
    assert!(app.world().resource::<Barks>().0.entry(owner).is_some());
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0) adds a creature's line floaty once `PlayVoice` has answered (none
/// asked here: a NoVOIngame line), and `Update` (0x006FF570) removes it at the line's end (`RemoveFloaty` before
/// `Advance(-1)`), told to the floaty layer as they happen.
#[test]
fn a_bark_line_floaty_is_shown_and_removed_at_its_end() {
    let (mut app, _, _) = bark(true);
    let told =
        |app: &mut App| -> Vec<BarkText> { app.world_mut().resource_mut::<Messages<BarkText>>().drain().collect() };
    app.update();
    assert!(matches!(
        told(&mut app).as_slice(),
        [BarkText::Show { has_voice: false, .. }]
    ));
    app.world_mut()
        .resource_mut::<Time<crate::frame::Frame>>()
        .advance_by(Duration::from_secs(8));
    app.update();
    app.update();
    assert!(told(&mut app).iter().any(|t| matches!(t, BarkText::Remove(_))));
}

/// Minimal `.dlg` file with one ambient NPC line of strref `line_id` and `NoVOIngame = 1`.
fn ambient_dlg(line_id: u32) -> Vec<u8> {
    use paragon_formats::gff4::{LIST, Type};
    use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};

    let mut w = Writer::new("CONV", "V0.1");
    let line = w.add_template(
        "NTRY",
        &[
            Field::scalar(12201, Type::TlkString),
            Field::scalar(12207, Type::U8),
            Field::scalar(12216, Type::U8),
        ],
    );
    let root = w.root(
        "CONV",
        &[
            Field::typed(12000, Type::U32, LIST),
            Field::of_struct(12002, line, LIST),
        ],
    );
    w.numbers(root, 12000, &[0]);
    let lines = w.structs(root, 12002, 1);
    w.u32(lines[0], 12201, line_id);
    w.u8(lines[0], 12207, 1);
    w.u8(lines[0], 12216, 1);
    w.save()
}

/// `restore_barks` drains teardown events (hushing and removing stale floaties for pre-load barks) and `bark_on`
/// runs when `saved` is non-empty so restored barks start on the next running Explore frame without needing an
/// unrelated bark or clear (0x006FED90, 0x006FF570).
#[test]
fn saved_barks_restore_on_next_explore_frame_and_clear_stale_shown() {
    use crate::save::savegame::LoadedGame;
    use paragon_formats::{
        save::{Save, SavedBark},
        talk_tables, tlk,
    };

    let (mut app, owner, _) = bark(true);
    let mut tables = talk_tables::TalkTables::new();
    tables.push(talk_tables::Entry {
        name: "test".into(),
        file: "test".into(),
        female: false,
        table: Arc::new(tlk::Table::parse(tlk::encode(&[(42, Some("Saved bark."))])).unwrap()),
    });
    app.insert_resource(Talks::from_tables(tables))
        .add_message::<crate::audio::CancelFadeOut>()
        .add_systems(Update, restore_barks.before(bark_on));
    app.world()
        .resource::<crate::world::level::Install>()
        .0
        .add_virtual_file("test", "saved_bark.dlg", ambient_dlg(42));
    // Run one frame so the pre-load bark spawns its `Bark` entity and floaty.
    app.update();
    let old_bark = app
        .world_mut()
        .query_filtered::<Entity, With<Bark>>()
        .single(app.world())
        .unwrap();
    app.world_mut().resource_mut::<Messages<Hush>>().clear();
    app.world_mut().resource_mut::<Messages<BarkText>>().clear();

    let mut save = Save::default();
    save.campaign.ambient_dialogs.push(SavedBark {
        owner,
        speaker: owner,
        conversation: "saved_bark.dlg".into(),
        line: 42,
    });
    app.insert_resource(LoadedGame {
        name: "slot".into(),
        save: Arc::new(save),
        raw: None,
    });
    app.update();

    let hushes: Vec<_> = app
        .world_mut()
        .resource_mut::<Messages<Hush>>()
        .drain()
        .map(|Hush(slot)| slot)
        .collect();
    assert!(
        hushes.contains(&VoiceSlot::Bark(old_bark)),
        "restore_barks must hush despawned pre-load bark voice"
    );
    let texts: Vec<_> = app.world_mut().resource_mut::<Messages<BarkText>>().drain().collect();
    assert!(
        texts.iter().any(|t| matches!(t, BarkText::Remove(e) if *e == old_bark)),
        "restore_barks must remove stale floaty for despawned bark"
    );
    assert!(
        !app.world().resource::<Barks>().0.has_saved(),
        "bark_on must not skip update while saved barks are pending"
    );
    assert!(
        app.world().resource::<Barks>().0.entry(owner).is_some(),
        "saved bark must restore into active ambient entries"
    );
}

/// Returning from a non-bark mode (e.g. Dialog) to Explore while empty must still tick `bark_on` once so
/// `gate_was_shut` resets cleanly instead of staying stuck.
#[test]
fn gate_was_shut_resets_when_returning_to_explore_while_empty() {
    use paragon_core::game_modes::game_mode_controller::GameModeController;
    use paragon_core::gui::GameMode;

    let (mut app, _, _) = bark(true);
    app.world_mut().resource_mut::<Barks>().0 = AmbientDialogs::default();
    app.world_mut()
        .resource_mut::<GameModeController>()
        .set_mode_for_test(GameMode::Dialog);
    app.update();
    assert!(app.world().resource::<Barks>().0.gate_was_shut());

    app.world_mut()
        .resource_mut::<GameModeController>()
        .set_mode_for_test(GameMode::Explore);
    app.update();
    assert!(!app.world().resource::<Barks>().0.gate_was_shut());
}

/// `CAmbientDialogManager::PlayLine` (0x006FE4A0) sends raw localized text to Flash `FloatyLayer` (which handles
/// `<emp>`, `<desc>`, and `<Key/>` markup), while Paragon's fallback Bevy `Text` keeps stripped `plain_line`.
#[test]
fn bark_text_show_preserves_raw_markup_while_fallback_text_strips_it() {
    const RAW: &str = "<emp>Watch</emp> <desc>out!</desc>";
    for no_vo_in_game in [true, false] {
        let (mut app, owner, _) = bark(no_vo_in_game);
        let hero = seam::rules(app.world()).hero();
        let file = ConversationFile {
            name: "markup".into(),
            voice_bank: "bank".into(),
            lines: vec![Some(FileLine {
                text: 7,
                inline_text: Some(RAW.into()),
                ambient: true,
                no_vo_in_game,
                ..default()
            })],
            ..default()
        };
        let mut barks = Barks::default();
        talk(app.world_mut(), |host| {
            barks
                .0
                .start_ambient(host, Conversation::open(Arc::new(file), owner, hero), 0);
        })
        .unwrap();
        app.insert_resource(barks);
        app.update();

        let shown: Vec<_> = app
            .world_mut()
            .resource_mut::<Messages<BarkText>>()
            .drain()
            .filter_map(|m| match m {
                BarkText::Show { text, .. } => Some(text),
                BarkText::Remove(_) => None,
            })
            .collect();
        assert_eq!(shown, [RAW], "no_vo_in_game = {no_vo_in_game}");
        let fallback = app
            .world_mut()
            .query_filtered::<&Text, With<Bark>>()
            .single(app.world())
            .unwrap()
            .0
            .clone();
        assert_eq!(fallback, "Watch out!", "no_vo_in_game = {no_vo_in_game}");
    }
}
