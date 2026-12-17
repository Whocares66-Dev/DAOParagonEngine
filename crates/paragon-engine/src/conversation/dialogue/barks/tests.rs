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
