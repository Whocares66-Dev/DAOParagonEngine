use super::*;
use crate::audio::mixer::{EventOwner, Mixer, tests::event_named, tests::test_spec};
use crate::audio::{Pcm, Tone, Voices};
use crate::scripting::install_data::test_table;
use paragon_core::random::Randoms;
use paragon_core::world::creature::set_sound_set::set_sound_set;
use paragon_core::world::state::object::ObjectType;
use paragon_formats::gda::Cell::Int;

const SET: &str = "ss_shared";

fn draw(app: &mut App, creature: u32) -> String {
    // Identical draws from a fresh bag would give the same line.
    app.insert_resource(Randoms::default());
    app.world_mut().write_message(SoundRequest::SoundSet {
        creature,
        set: SET.into(),
        entry: 1,
        probability: 1.0,
        force: true,
    });
    app.update();
    app.world_mut()
        .resource_mut::<Messages<Speak>>()
        .drain()
        .next()
        .unwrap()
        .clip
        .line
}

/// ActionSound::~ActionSound (0x007D91A0) pins its surviving event (0x005BAF30). The creature's unload
/// (0x005B82A0) leaves the shared project's bag intact until the instance too lets it go (0x005BA350).
#[test]
fn pinned_project_preserves_sound_set_bag() {
    let install = paragon_assets::Index::build(&std::env::temp_dir().join("paragon-pin-project"), None, None).unwrap();
    install.add_virtual_file(
        "test",
        "sst_ss_shared.gda",
        test_table(&["ID", "Count"], &[&[Int(1), Int(2)]]),
    );
    install.add_virtual_file(
        "test",
        "sse_ss_shared.gda",
        test_table(&["ID", "StrID"], &[&[Int(100), Int(7)], &[Int(101), Int(8)]]),
    );
    let mut app = sound_app(Arc::new(install));
    app.insert_resource(Voices(Arc::new(Tone(Pcm::tone(330.0, 0.1, 24000)))));
    let mut event = event_named("ss_shared/cutscene/ring", &["time"]);
    for path in ["ss_shared/VO/7_m", "ss_shared/VO/8_m"] {
        Arc::make_mut(&mut event.fev)
            .events
            .push(event_named(path, &[]).fev.events[0].clone());
    }
    app.world()
        .resource::<Mixer>()
        .bank
        .cache_test_project(SET, event.fev.clone());
    let world = rules::rules_mut(app.world_mut());
    let creature = world.add(
        ObjectType::Creature,
        "speaker",
        "",
        world.module(),
        paragon_core::math::Vec3::ZERO,
    );
    set_sound_set(world, creature, SET, false);
    crate::scripting::objects::spawn_drawing(app.world_mut(), creature, Transform::default());
    let first = draw(&mut app, creature);
    let mut mixer = app.world_mut().resource_mut::<Mixer>();
    let ids = mixer.play_fev(&event, &[], EventOwner::Cutscene, true, |_, _| test_spec());
    mixer.pin_event(ids[0]);
    let reassign = |app: &mut App| {
        let world = rules::rules_mut(app.world_mut());
        set_sound_set(world, creature, "", false);
        set_sound_set(world, creature, SET, false);
        draw(app, creature)
    };
    assert_ne!(first, reassign(&mut app), "one line remained in the pinned project");
    app.world_mut().resource_mut::<Mixer>().stop_event(ids[0], false);
    assert_eq!(first, reassign(&mut app), "the final release discards the old bag");
}
