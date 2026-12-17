use super::*;
use crate::audio;
use paragon_core::conversation::file::{ConversationFile, FileLine};
use paragon_core::conversation::walk::Conversation;
use paragon_core::world::state::object::ObjectType;
use std::sync::Arc;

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
        .add_systems(Update, bark_on)
        .add_systems(PostUpdate, (|| None::<u32>).pipe(audio::speak));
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
