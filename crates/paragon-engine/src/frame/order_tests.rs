//! The frame's order for the systems that write the script world.

use super::*;

fn one_writer(_state: ResMut<paragon_core::world::ActiveHero>) {}

fn another_writer(_state: ResMut<paragon_core::world::ActiveHero>) {}

fn a_reader(_state: Res<paragon_core::world::ActiveHero>) {}

fn another_reader(_hero: Res<paragon_core::world::ActiveHero>) {}

fn other_ids(_module: ResMut<paragon_core::world::ActiveModule>, _party: ResMut<paragon_core::world::ActiveParty>) {}

fn an_exclusive_user(_world: &mut World) {}

fn a_bystander(_time: Res<Time>) {}

/// An app with the frame's order and a world `Time`.
pub(super) fn app() -> App {
    let mut app = App::new();
    app.insert_resource(Time::<()>::default()).add_plugins(FrameOrderPlugin);
    app
}

/// While two systems of a frame both use the script world, one of them at least writing it, and neither is ordered
/// against the other, the order check shall name the pair, since the exe's frame is one chain of calls in which any two
/// such have an order (`EclipseGame::Update` 0x00412EB0); two systems that only read the world make no pair.
#[test]
fn two_users_of_the_world_one_writing_with_no_order_between_them_are_found() {
    let mut writers = app();
    writers.add_systems(Update, (one_writer, another_writer));
    assert_eq!(unordered_world_writers(writers.world_mut(), Update).len(), 1);

    let mut writer_and_reader = app();
    writer_and_reader.add_systems(Update, (one_writer, a_reader));
    assert_eq!(unordered_world_writers(writer_and_reader.world_mut(), Update).len(), 1);

    let mut distinct_ids = app();
    distinct_ids.add_systems(Update, (one_writer, other_ids));
    assert!(unordered_world_writers(distinct_ids.world_mut(), Update).is_empty());

    let mut readers = app();
    readers.add_systems(Update, (a_reader, another_reader));
    assert!(unordered_world_writers(readers.world_mut(), Update).is_empty());
}

/// A host order and an animation row are rules access even in a schedule that registers no active IDs.
#[test]
fn host_orders_and_object_animation_rows_are_checked() {
    use paragon_core::animation::playing::PlayingRows;
    use paragon_core::app::host_orders::HostOrders;

    let mut app = app();
    app.add_systems(
        Update,
        (
            |_: ResMut<HostOrders>| {},
            |_: Res<HostOrders>| {},
            |_: Query<&mut PlayingRows>| {},
            |_: Query<&PlayingRows>| {},
        ),
    );
    assert_eq!(unordered_world_writers(app.world_mut(), Update).len(), 2);
}

/// While a system that calls core over the whole world (exclusive, so listed by Bevy with no component) and another
/// that uses the script world have no order between them, the order check shall name the pair, as it names two writers;
/// an exclusive system and one that uses nothing of the script world make no pair.
#[test]
fn an_exclusive_user_of_the_world_and_another_user_with_no_order_between_them_are_found() {
    let mut with_reader = app();
    with_reader.add_systems(Update, (an_exclusive_user, a_reader));
    assert_eq!(unordered_world_writers(with_reader.world_mut(), Update).len(), 1);

    let mut with_bystander = app();
    with_bystander.add_systems(
        Update,
        (an_exclusive_user, a_bystander, a_reader.after(an_exclusive_user)),
    );
    assert!(unordered_world_writers(with_bystander.world_mut(), Update).is_empty());
}

/// Where each writer of the script world has its place in the frame (the input's dispatch, the world pass, the mode's
/// update, the interface's update, or after the world pass), the order check shall find no pair.
#[test]
fn world_writers_placed_in_the_frame_are_ordered() {
    let mut app = app();
    app.add_systems(Update, one_writer.in_set(InputDispatchSet))
        .add_systems(Update, another_writer.in_set(WorldPassSet))
        .add_systems(Update, one_writer.after(WorldPassSet).before(ModeUpdateSet))
        .add_systems(Update, another_writer.in_set(ModeUpdateSet))
        .add_systems(Update, one_writer.in_set(InterfaceUpdateSet));
    let pairs = unordered_world_writers(app.world_mut(), Update);
    assert!(pairs.is_empty(), "{pairs:?}");
}

#[derive(Resource, Default)]
struct Ran(Vec<&'static str>);

fn ran(what: &'static str) -> impl Fn(ResMut<Ran>) {
    move |mut log| log.0.push(what)
}

/// When a frame runs, the interface's update shall follow the mode's update, which follows the world pass, which
/// follows the input's dispatch (`EclipseGame::Update` 0x00412EB0: `DispatchInput`, `FrameUpdate` 0x005D7560 with the
/// mode's update, 0x00712F90 and 0x00694640, then `UpdateGUI` 0x0052A470 of `UpdateFrame`), in whatever order the
/// systems were added.
#[test]
fn the_interfaces_update_follows_the_modes() {
    let mut app = app();
    app.init_resource::<Ran>()
        .add_systems(Update, ran("interface").in_set(InterfaceUpdateSet))
        .add_systems(Update, ran("mode").in_set(ModeUpdateSet))
        .add_systems(Update, ran("world").in_set(WorldPassSet))
        .add_systems(Update, ran("input").in_set(InputDispatchSet));
    app.update();
    assert_eq!(app.world().resource::<Ran>().0, ["input", "world", "mode", "interface"]);
}

/// The game's plugins built headless: every plugin main.rs adds but those that need the renderer's device, a window,
/// the audio device, the install or the network.
fn game_app() -> App {
    use crate::main_setup::plugins::{
        AudioPlugins, ConversationPlugins, InputCameraPlugins, RenderPlugins, ScriptingPlugins,
    };

    let mut app = App::new();
    app.add_plugins((
        MinimalPlugins,
        bevy::asset::AssetPlugin::default(),
        ScriptingPlugins.build().disable::<crate::mods::ModsHostPlugin>(),
        crate::world::WorldPlugin,
        crate::movement::MovementPlugin,
        crate::creature::CreaturePlugin,
        ConversationPlugins,
        InputCameraPlugins
            .build()
            .disable::<bevy::camera_controller::free_camera::FreeCameraPlugin>(),
        AudioPlugins::new(std::path::PathBuf::new())
            .build()
            .disable::<crate::audio::audio_device::AudioDevicePlugin>(),
        crate::ui::UiPlugin,
        RenderPlugins
            .build()
            .disable::<crate::render::enhancements::GraphicsEnhancementsPlugin>()
            .disable::<crate::render::gtao::GtaoPlugin>()
            .disable::<crate::render::occlusion::CreatureOcclusionPlugin>()
            .disable::<crate::render::material::DaoMaterialPlugin>()
            .disable::<crate::render::display_gamma::DisplayGammaPlugin>()
            .disable::<crate::render::bink_picture::BinkPicturePlugin>(),
        crate::modes::ModesPlugin,
    ));
    app
}

/// When the game's plugins are built headless ([`game_app`]), every schedule they fill (the main schedules, the
/// start-up ones, the state transitions' and the world pass's own) shall initialize: no system holds two parameters
/// that conflict (a `&World` beside a writer, Bevy's B0001), and no schedule's graph is refused. The game's frame is
/// built so at its first run; this builds it without one.
#[test]
fn every_frame_schedule_of_the_game_initializes() {
    let mut app = game_app();
    app.add_plugins(crate::mods::ModsHostPlugin);
    #[cfg(feature = "gui")]
    app.add_plugins(crate::ui::gui::GuiPlugin(vec![
        "startmenu2".into(),
        "load_town".into(),
        "savescreen".into(),
        "quickbar".into(),
        "portraits".into(),
        "inventory".into(),
        "chargen".into(),
        "floatylayer".into(),
        "worldmap".into(),
    ]));
    // Each schedule taken out alone (`schedule_scope`), so that a system's initialization that adds a schedule of its
    // own finds the schedules' resource in place.
    let labels: Vec<_> = app
        .world()
        .resource::<bevy::ecs::schedule::Schedules>()
        .iter()
        .map(|(_, schedule)| schedule.label())
        .collect();
    for label in labels {
        app.world_mut().schedule_scope(label, |world, schedule| {
            if let Err(error) = schedule.initialize(world) {
                panic!("the schedule {label:?} does not build: {error}");
            }
        });
    }
}

#[test]
fn post_update_has_no_unordered_world_writers() {
    let mut app = game_app();
    #[cfg(feature = "gui")]
    app.add_plugins(crate::ui::gui::GuiPlugin(Vec::new()));
    let post_pairs = unordered_world_writers(app.world_mut(), PostUpdate);
    assert!(
        post_pairs.is_empty(),
        "PostUpdate has unordered rules-world access pairs: {post_pairs:#?}"
    );
}

/// Stands for the world pass's draws (core's rules in `GameModeController::Update` 0x00641F90): a system of the pass's
/// set that takes the world's random streams.
fn a_world_pass_draw(_random: ResMut<paragon_core::random::Randoms>) {}

/// When the game's frame is built ([`game_app`]), every system that takes the world's random streams
/// (`ResMut<Randoms>`: the paperdoll's making and twitch, the controlled creature's and the picker's clones' looks, the
/// map's stamps) shall have an order against the world pass, in it or after it, as the exe's draws of the mode's update
/// and of the interface's come after `GameModeController::Update` (0x00641F90) in its frame (#577): a draw with none
/// would take its numbers before or after the pass's as the schedule's build happens to order them, and every later
/// draw of the frame with it. A system that reaches the streams through the whole world (exclusive) is the order
/// check's ([`unordered_world_writers`]).
#[test]
fn every_system_taking_the_randoms_is_ordered_against_the_world_pass() {
    let mut app = game_app();
    // Place the stand-in draw directly before `world_frame` inside `WorldPassSet` so systems chained after
    // `world_frame` within `WorldPassSet` (such as `play_rows`) are recognized as ordered while any system outside the
    // pass without an edge to `WorldPassSet` still conflicts.
    app.add_systems(
        Update,
        a_world_pass_draw
            .in_set(WorldPassSet)
            .before(crate::scripting::world_pass::world_frame),
    );
    let pass = IntoSystem::into_system(a_world_pass_draw).system_type();
    let (takers, unordered) = app.world_mut().schedule_scope(Update, |world, schedule| {
        if let Err(error) = schedule.initialize(world) {
            panic!("the schedule does not build: {error}");
        }
        let randoms = world
            .component_id::<paragon_core::random::Randoms>()
            .expect("registered by the systems that take it");
        // Each system's name, whether it is the pass's draw, and whether it takes the streams.
        let systems: bevy::platform::collections::HashMap<_, (String, bool, bool)> = schedule
            .systems_with_access()
            .expect("initialized")
            .map(|(key, system)| {
                let takes = match system.access() {
                    bevy::ecs::system::SystemAccess::Shared(access) => access.combined_access().has_write(randoms),
                    _ => false,
                };
                (key, (system.name().to_string(), system.system_type() == pass, takes))
            })
            .collect();
        let takers: Vec<String> = systems
            .values()
            .filter(|(_, is_pass, takes)| *takes && !is_pass)
            .map(|(name, ..)| name.clone())
            .collect();
        let is_pass = |key: &bevy::ecs::schedule::SystemKey| systems.get(key).is_some_and(|(_, is_pass, _)| *is_pass);
        // The other side must take the streams itself: a system reading the whole world conflicts with every write
        // but draws nothing, and is the world-writers check's, as the sentence says.
        let takes = |key: &bevy::ecs::schedule::SystemKey| systems.get(key).is_some_and(|(.., takes)| *takes);
        let name = |key: &bevy::ecs::schedule::SystemKey| systems.get(key).map_or_default(|(name, ..)| name.clone());
        let unordered: Vec<String> = schedule
            .graph()
            .conflicting_systems()
            .0
            .iter()
            .filter(|(_, _, on)| on.contains(&randoms))
            .filter_map(|(a, b, _)| match (is_pass(a), is_pass(b)) {
                (true, false) if takes(b) => Some(name(b)),
                (false, true) if takes(a) => Some(name(a)),
                _ => None,
            })
            .collect();
        (takers, unordered)
    });
    assert!(!takers.is_empty(), "the frame has systems that draw");
    assert!(
        unordered.is_empty(),
        "drawing with no order against the world pass: {unordered:?}"
    );
}

/// The camera's fade writes the same model component the LOD and placeable passes use. A schedule that builds
/// can still leave those systems unordered, so check the conflicts on the fade's typed writes.
#[test]
fn the_camera_fade_orders_its_model_writes() {
    use paragon_core::world::state::object::model_state::ModelState;

    let mut app = game_app();
    app.world_mut().schedule_scope(PostUpdate, |world, schedule| {
        schedule.initialize(world).unwrap();
        let model = world.component_id::<ModelState>().unwrap();
        let near = world.component_id::<crate::camera::near_fade::NearFade>().unwrap();
        let (fade, _) = schedule
            .systems_with_access()
            .unwrap()
            .find(|(_, system)| match system.access() {
                bevy::ecs::system::SystemAccess::Shared(access) => {
                    let access = access.combined_access();
                    access.has_write(model) && access.has_write(near)
                }
                _ => false,
            })
            .expect("the camera fade writes the model and its fade list");
        assert!(
            schedule
                .graph()
                .conflicting_systems()
                .0
                .iter()
                .all(|(a, b, on)| (*a != fade && *b != fade) || !on.contains(&model)),
            "camera fade writes must be ordered in PostUpdate"
        );
    });
}

/// Check paths in the initialized game's graph, including dependencies inherited through nested sets.
/// A topological order alone could put two unrelated systems in the desired order by chance.
fn assert_order(label: impl bevy::ecs::schedule::ScheduleLabel, edges: &[(&str, std::any::TypeId, std::any::TypeId)]) {
    use bevy::ecs::schedule::{SystemKey, SystemSetKey};
    let mut app = game_app();
    app.add_systems(Update, present.in_set(InterfacePhase::Present));
    app.world_mut().schedule_scope(label, |world, schedule| {
        schedule.initialize(world).unwrap();
        let graph = schedule.graph();
        let sets = graph
            .hierarchy()
            .clone()
            .group_by_key::<SystemSetKey, SystemKey>(0)
            .unwrap();
        let mut dependencies = sets.flatten(graph.dependency().clone(), |_, _, _, _| {});
        let paths = dependencies.analyze().unwrap();
        let key = |id, edge| {
            let mut matches = schedule
                .systems()
                .unwrap()
                .filter(|(_, system)| system.system_type() == id);
            let (key, _) = matches.next().unwrap_or_else(|| panic!("missing system for {edge}"));
            assert!(matches.next().is_none(), "ambiguous system for {edge}");
            key
        };
        let missing: Vec<_> = edges
            .iter()
            .filter_map(|&(edge, before, after)| {
                let pair = (key(before, edge), key(after, edge));
                let conflict = graph
                    .conflicting_systems()
                    .0
                    .iter()
                    .any(|&(a, b, _)| (a, b) == pair || (b, a) == pair);
                (conflict || !paths.connected().contains(&pair)).then_some(edge)
            })
            .collect();
        assert!(missing.is_empty(), "missing dependencies: {missing:?}");
    });
}

#[test]
fn update_consumers_use_correct_clock_generation() {
    use crate::render::vfx::playing::advance_effects;
    use crate::scripting::ScriptPlugin;
    let timeline = crate::conversation::cutscene::CutscenePlugin::update_system();
    let step = IntoSystem::into_system(frame_step).system_type();
    assert_order(
        Update,
        &[
            (
                "step_animation -> advance_effects",
                ScriptPlugin::step_animation_system(),
                IntoSystem::into_system(advance_effects).system_type(),
            ),
            ("timeline -> frame_step", timeline, step),
            (
                "bark_on -> frame_step",
                crate::conversation::dialogue::DialoguePlugin::bark_on_system(),
                step,
            ),
            (
                "duck -> frame_step",
                crate::audio::ducking::Ducking::duck_system(),
                step,
            ),
            ("timeline -> lod_bands", timeline, ScriptPlugin::lod_bands_system()),
        ],
    );
}

fn present() {}

/// When the game's frame is built, the camera's frame shall be the mode's update's: after the world pass, the cut's
/// step, the dialogue's update and the player's steering, and before the band pass, the roof fade's step, `FrameStep`
/// and the interface's update, so that each reads this frame's camera and the camera steps by the frame clock's step
/// of the frame before. [GameModeController::Update 0x00641F90: the world's update, the mode's, then the roof fade;
/// GameModeExplore::Update 0x00712F90: UpdatePlayerSteering before GameMode::Update 0x00694640, which opens with
/// UpdateCamera and goes on to LodManager::Update; CClientExoApp::FrameUpdate 0x005D7560: the scene camera's pose
/// after the controller's update; EclipseGame::Update 0x00412EB0: FrameStep and UpdateGUI after FrameUpdate]
#[test]
fn the_cameras_frame_is_in_the_modes_update_before_what_reads_the_camera() {
    use crate::camera::GameCameraPlugin;
    use crate::scripting::ScriptPlugin;
    let resolve = GameCameraPlugin::resolve_driver_system();
    let apply = GameCameraPlugin::apply_pose_system();
    let roofs = GameCameraPlugin::advance_roof_fade_system();
    assert_order(
        Update,
        &[
            (
                "world_frame -> resolve_driver",
                IntoSystem::into_system(crate::scripting::world_pass::world_frame).system_type(),
                resolve,
            ),
            (
                "timeline -> resolve_driver",
                crate::conversation::cutscene::CutscenePlugin::update_system(),
                resolve,
            ),
            (
                "bark_on -> resolve_driver",
                crate::conversation::dialogue::DialoguePlugin::bark_on_system(),
                resolve,
            ),
            (
                "drive_leader -> resolve_driver",
                IntoSystem::into_system(crate::movement::steer::drive_leader).system_type(),
                resolve,
            ),
            ("resolve_driver -> apply_pose", resolve, apply),
            ("apply_pose -> lod_bands", apply, ScriptPlugin::lod_bands_system()),
            ("apply_pose -> advance_roof_fade", apply, roofs),
            (
                "advance_roof_fade -> frame_step",
                roofs,
                IntoSystem::into_system(frame_step).system_type(),
            ),
            (
                "apply_pose -> present",
                apply,
                IntoSystem::into_system(present).system_type(),
            ),
        ],
    );
}

/// When the game's frame is built, the physics scene's clock shall step after the world pass, whose pause and mode
/// switch stop and start the scene, and before the placeables' shapes, which the trigger report follows.
/// [SetWorldClocksStopped 0x005D5540 from DispatchInput and SwitchMode 0x00641D30, both ahead of TickScene
/// 0x0052A090's UpdatePhysics in EclipseGame::Update 0x00412EB0]
#[test]
fn the_physics_clock_steps_after_the_world_pass_and_before_the_placeables_shapes() {
    let simulate = crate::movement::ground::PhysicsClockPlugin::simulate_system();
    assert_order(
        Update,
        &[
            (
                "world_frame -> simulate_physics",
                IntoSystem::into_system(crate::scripting::world_pass::world_frame).system_type(),
                simulate,
            ),
            (
                "simulate_physics -> placeable_shapes",
                simulate,
                IntoSystem::into_system(crate::movement::ground::placeable_shapes).system_type(),
            ),
        ],
    );
}

/// When the game's frame is built, the shapes of the placeables in the physics scene shall be written as their
/// states have them before the world pass, whose client pass and creatures read the scene, and the placeables' shapes
/// put in and taken out after it, so that a state changed after the world pass of one frame is in the scene for the
/// whole world pass of the next. [CCPlaceable::UpdateDoorCollision 0x0074E850 and SetCollisionBlocking 0x0074D350,
/// called inside the change of a placeable's state, ahead of the next GameModeController::Update 0x00641F90]
#[test]
fn the_placeables_blocking_is_written_before_the_world_pass_and_their_shapes_after_it() {
    let world_frame = IntoSystem::into_system(crate::scripting::world_pass::world_frame).system_type();
    assert_order(
        Update,
        &[
            (
                "placeable_blocking -> world_frame",
                crate::movement::ground::PhysicsClockPlugin::placeable_blocking_system(),
                world_frame,
            ),
            (
                "world_frame -> placeable_shapes",
                world_frame,
                IntoSystem::into_system(crate::movement::ground::placeable_shapes).system_type(),
            ),
        ],
    );
}

#[test]
fn pillarbox_tracks_switch_before_present() {
    let pass = IntoSystem::into_system(crate::scripting::world_pass::world_frame).system_type();
    let follow = crate::render::pillarbox::Pillarbox::follow_modes_system();
    assert_order(
        Update,
        &[
            ("world_frame -> follow_modes", pass, follow),
            (
                "follow_modes -> present",
                follow,
                IntoSystem::into_system(present).system_type(),
            ),
        ],
    );
}

#[test]
fn movie_skip_follows_bindings_in_preupdate() {
    let read = IntoSystem::into_system(crate::input::bindings::read).system_type();
    let keys = crate::ui::video::VideoPlugin::keys_system();
    assert_order(PreUpdate, &[("bindings::read -> playback::keys", read, keys)]);
}
