use super::*;
use crate::scripting::performer::tests_support::creature;
use crate::scripting::rules;
use bevy::prelude::*;
use paragon_core::game::commands::{CommandData, WAIT};
use paragon_core::math::Vec3;
use paragon_core::world::creature::setters::set_is_statue;
use paragon_core::world::state::object::ObjectType;

struct RowData;

impl paragon_core::world::game::Data for RowData {
    fn m2da_int(&self, table: i32, column: &str, row: i32, _file: &str) -> Option<i32> {
        (table == paragon_core::tables::anim_base::ID && column == "Type" && row == 50).then_some(2)
    }
}

/// Multiple plays before a deferred flush must keep every request and resume, and draw the pause speed exactly
/// as core does, including when the components do not exist at the beginning of the system.
#[test]
fn direct_row_rules_match_core_plays() {
    use bevy::ecs::system::RunSystemOnce;
    let make = || {
        let mut world = paragon_core::world::World::default();
        let object = world.add(ObjectType::Creature, "c", "", world.module(), Vec3::ZERO);
        (world, object)
    };
    let (mut expected, object) = make();
    let (made, actual_object) = make();
    assert_eq!(object, actual_object);
    let animation = || paragon_core::animation::play::Animation {
        base: true,
        has: &|_| true,
        step_ms: &|_| 1000,
    };
    let rows = [1, 50, 1, 50, 5];
    let wanted: Vec<_> = rows
        .into_iter()
        .map(|row| paragon_core::animation::play::play(&mut expected, &RowData, object, row, 1.0, -2.0, &animation()))
        .collect();
    let mut app = App::new();
    rules::rules_into(app.world_mut(), made);
    let actual = app
        .world_mut()
        .run_system_once(move |mut rules: RowRules, mut commands: Commands| {
            rows.into_iter()
                .map(|row| rules.play(&mut commands, &RowData, None, object, row, 1.0, -2.0, &animation()))
                .collect::<Vec<_>>()
        })
        .unwrap();
    assert_eq!(actual, wanted);
    let actual = rules::rules(app.world());
    assert_eq!(actual.animation_requests(object), expected.animation_requests(object));
    assert_eq!(
        actual.look_at_written(object).unwrap().resumes(),
        expected.look_at_written(object).unwrap().resumes()
    );
    assert_eq!(actual.random(), expected.random());
}

/// When a creature's command ends, its next twitch pass (`UpdateIdleTwitch` 0x006AB6E0, at its turn) shall take the
/// roll of its countdown that the end owes it (`EndShared` 0x00746900 calls `ResetTwitchCountdown` 0x006A59D0),
/// once: the pass after it owes none.
#[test]
fn a_creatures_twitch_pass_takes_the_roll_its_command_end_owes_it() {
    let install =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-twitch-install"), None, None).unwrap();
    let install = std::sync::Arc::new(install);
    let mut made = paragon_core::world::World::default();
    let area = made.add(ObjectType::Area, "a", "a", made.module(), Vec3::ZERO);
    let id = made.add(ObjectType::Creature, "c", "", area, Vec3::ZERO);
    let mut app = App::new();
    crate::scripting::rules::rules_into(app.world_mut(), made);
    app.insert_resource(crate::world::level::Install(install))
        .init_resource::<Time>()
        .add_schedule(crate::scripting::world_pass::schedule(
            crate::scripting::world_pass::CreatureTwitch,
        ))
        .add_systems(crate::scripting::world_pass::CreatureTwitch, idle_twitch);
    let creature = crate::scripting::objects::spawn_drawing(app.world_mut(), id, ());
    {
        let w = rules::rules_mut(app.world_mut());
        w.orders_mut(id).unwrap().current = Some(CommandData {
            kind: WAIT,
            ..Default::default()
        });
        w.clear_all_commands(&paragon_core::game::NoTables, id);
        assert!(w.twitch_reset_due(id), "the end owes the roll");
    }
    app.world_mut()
        .insert_resource(crate::scripting::world_pass::PassCreature {
            id,
            entity: Some(creature),
            ..Default::default()
        });
    app.world_mut()
        .run_schedule(crate::scripting::world_pass::CreatureTwitch);
    assert!(
        !rules::rules(app.world()).twitch_reset_due(id),
        "taken at the creature's twitch pass"
    );
}

/// The statue byte a test's script sets in the next frame.
#[derive(Resource, Default)]
struct Asked(Option<bool>);

/// When a script makes a creature a statue in a frame, its drawing shall be marked a statue by that frame's end;
/// made a creature again in a later frame, it shall be unmarked by that frame's end. [`CCCreature::SetIsStatue`
/// 0x0069F4A0: the clips paused at 0x0069F4C9, unpaused at 0x0069F515, inside the call]
#[test]
fn a_statue_change_reaches_the_body_in_the_frame_it_is_made() {
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let (entity, id) = creature(&mut app);
    let ask = move |world: &mut World| {
        if let Some(statue) = world.resource_mut::<Asked>().0.take() {
            set_is_statue(rules::rules_mut(world), &paragon_core::game::NoTables, id, statue);
        }
    };
    app.add_message::<PlayRow>()
        .init_resource::<Asked>()
        .add_systems(Update, (ask, statues, freeze_statues).chain());
    app.update();
    assert!(app.world().get::<Statue>(entity).is_none(), "nothing asked");
    app.world_mut().resource_mut::<Asked>().0 = Some(true);
    app.update();
    assert!(app.world().get::<Statue>(entity).is_some(), "made a statue");
    app.update();
    assert!(
        app.world().get::<Statue>(entity).is_some(),
        "still a statue, nothing asked again"
    );
    app.world_mut().resource_mut::<Asked>().0 = Some(false);
    app.update();
    assert!(app.world().get::<Statue>(entity).is_none(), "a creature again");
}

/// Kept rows belonging to undrawn creatures must not mark [`LoopingRows`] changed when drawn creatures take none.
#[test]
fn give_kept_rows_does_not_dirty_resource_without_taking() {
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let (_entity, id) = creature(&mut app);
    let mut kept = LoopingRows::default();
    kept.0.keep(id + 999, 42);
    app.insert_resource(kept).add_systems(Update, give_kept_rows);
    app.update();
    let changed_before = app.world().get_resource_ref::<LoopingRows>().unwrap().last_changed();
    app.update();
    let changed_after = app.world().get_resource_ref::<LoopingRows>().unwrap().last_changed();
    assert_eq!(changed_before, changed_after);
}

/// Empty or inactive [`paragon_core::animation::play::Requests`] queues must not be spuriously marked changed.
#[test]
fn animation_requests_does_not_dirty_empty_queue() {
    let install =
        paragon_assets::Index::build(&std::env::temp_dir().join("paragon-empty-requests-install"), None, None).unwrap();
    let mut app = App::new();
    rules::rules_into(app.world_mut(), paragon_core::world::World::default());
    let (drawing, _id) = creature(&mut app);
    let object_entity = app.world().get::<crate::scripting::Draws>(drawing).unwrap().0;
    app.world_mut().entity_mut(drawing).insert((
        AnimationGraphHandle::default(),
        crate::world::level::ClipRest(
            bevy::platform::collections::HashMap::default(),
            bevy::prelude::Vec3::ONE,
            bevy::platform::collections::HashMap::default(),
        ),
        crate::world::level::ClipTree {
            appearance: 0,
            gender: 0,
        },
    ));
    app.world_mut()
        .entity_mut(object_entity)
        .insert(paragon_core::animation::play::Requests::default());
    app.insert_resource(crate::world::level::Install(std::sync::Arc::new(install)))
        .init_resource::<Time>()
        .init_resource::<Assets<AnimationGraph>>()
        .init_resource::<Assets<AnimationClip>>()
        .init_resource::<crate::audio::creature_sound::ClipNames>()
        .init_resource::<crate::creature::anim::ClipCache>()
        .add_systems(Update, animation_requests);
    app.update();
    let changed_before = app
        .world()
        .entity(object_entity)
        .get_ref::<paragon_core::animation::play::Requests>()
        .unwrap()
        .last_changed();
    app.update();
    let changed_after = app
        .world()
        .entity(object_entity)
        .get_ref::<paragon_core::animation::play::Requests>()
        .unwrap()
        .last_changed();
    assert_eq!(changed_before, changed_after);
}
