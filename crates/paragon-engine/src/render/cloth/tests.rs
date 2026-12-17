use super::*;
use crate::world::level::LevelRoot;
use paragon_core::physics::cloth_wind::RUN_DISTANCE_SQUARED;

#[test]
#[ignore = "requires a graphics adapter and GPU cloth enabled"]
fn gpu_cloth_updates_bevy_slab_across_frames() {
    use crate::movement::ground::PhysicsStep;
    use bevy::render::{
        RenderApp, RenderPlugin,
        mesh::allocator::MeshAllocator,
        pipelined_rendering::PipelinedRenderingPlugin,
        render_resource::{BufferDescriptor, BufferUsages, CommandEncoderDescriptor, MapMode, PollType},
        renderer::{RenderDevice, RenderQueue},
    };
    use bevy::window::ExitCondition;
    use bevy::winit::WinitPlugin;

    #[derive(Resource, Default)]
    struct Steps(u32);

    let mut app = App::new();
    app.add_plugins(
        DefaultPlugins
            .set(WindowPlugin {
                primary_window: None,
                exit_condition: ExitCondition::DontExit,
                ..default()
            })
            .set(RenderPlugin {
                synchronous_pipeline_compilation: true,
                ..default()
            })
            .disable::<WinitPlugin>()
            .disable::<PipelinedRenderingPlugin>()
            .disable::<bevy::audio::AudioPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins(ClothPlugin)
    .init_resource::<Steps>()
    .add_systems(Update, |steps: Res<Steps>, mut physics: ResMut<PhysicsStep>| {
        physics.substeps = steps.0;
    });
    assert!(app.world().contains_resource::<compute::ClothComputeFrames>());
    app.finish();
    app.cleanup();

    app.world_mut().spawn((LevelRoot, Transform::IDENTITY));
    let rest = [Vec3::Z, Vec3::X + Vec3::Z, Vec3::Y];
    let mut cloth = cloth_of(&rest, vec![0, 1, 2]);
    cloth.stretching_stiffness = 0.0;
    let entity = place_cloth(&mut app, &cloth, Vec3::ZERO, InheritedVisibility::VISIBLE);
    let bone = app.world_mut().spawn(Transform::IDENTITY).id();
    app.world_mut()
        .entity_mut(entity)
        .insert((Transform::IDENTITY, ChildOf(bone)));
    let mesh = app.world().get::<ClothNode>(entity).unwrap().mesh.id();
    let original = app.world().resource::<Assets<Mesh>>().get(mesh).unwrap();
    let packed = original.create_packed_vertex_buffer_data();
    let stride = original.get_vertex_size();

    let read_mesh = |app: &App| {
        let render = app.sub_app(RenderApp).world();
        let device = render.resource::<RenderDevice>();
        let queue = render.resource::<RenderQueue>();
        let allocator = render.resource::<MeshAllocator>();
        let slab = allocator.mesh_vertex_slice(&mesh).unwrap();
        let size = packed.len() as u64;
        let readback = device.create_buffer(&BufferDescriptor {
            label: None,
            size,
            usage: BufferUsages::MAP_READ | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor::default());
        encoder.copy_buffer_to_buffer(slab.buffer, u64::from(slab.range.start) * stride, &readback, 0, size);
        let submission_index = queue.submit([encoder.finish()]);
        let slice = readback.slice(..);
        let (send, receive) = std::sync::mpsc::channel();
        slice.map_async(MapMode::Read, move |result| send.send(result).unwrap());
        device
            .poll(PollType::Wait {
                submission_index: Some(submission_index),
                timeout: None,
            })
            .unwrap();
        receive.recv().unwrap().unwrap();
        slice.get_mapped_range().unwrap().to_vec()
    };

    for _ in 0..30 {
        app.update();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let mut expected = Sheet::new(&rest, &cloth.indices, &[0, 1]);
    app.world_mut().resource_mut::<Steps>().0 = 1;
    let mut translation = Vec3::ZERO;
    for step in 0..3 {
        if step == 1 {
            translation = Vec3::X * 0.3;
            app.world_mut().get_mut::<Transform>(bone).unwrap().translation = translation;
            for pin in expected.held.iter_mut().flatten() {
                *pin += translation;
            }
        }
        app.update();
        expected.step(MAX_TIMESTEP, &Solver::of(&cloth), Vec3::ZERO);
        let gpu = read_mesh(&app);
        for (i, (position, normal)) in expected.places.iter().zip(expected.normals()).enumerate() {
            let start = i * stride as usize;
            for (j, value) in (*position - translation)
                .to_array()
                .into_iter()
                .chain(normal.to_array())
                .enumerate()
            {
                let offset = start + j * 4;
                assert!((f32::from_ne_bytes(gpu[offset..offset + 4].try_into().unwrap()) - value).abs() < 1e-5);
            }
            assert_eq!(
                gpu[start + 24..start + stride as usize],
                packed[start + 24..start + stride as usize]
            );
        }
    }

    app.world_mut().resource_mut::<Steps>().0 = 0;
    let before_pause = read_mesh(&app);
    // Re-extracting an unchanged CPU asset may upload its rest pose over the same slab range.
    app.world_mut()
        .resource_mut::<Assets<Mesh>>()
        .get_mut(mesh)
        .unwrap()
        .insert_attribute(Mesh::ATTRIBUTE_POSITION, cloth.positions.clone());
    app.update();
    assert_eq!(read_mesh(&app), before_pause);
    assert!(app.world().get::<ClothNode>(entity).unwrap().sheet.is_none());
    assert!(app.world().resource::<VertexWrites>().is_empty());
    assert_eq!(
        app.world()
            .resource::<Assets<Mesh>>()
            .get(mesh)
            .unwrap()
            .create_packed_vertex_buffer_data(),
        packed
    );
}

fn block() -> ClothWindBlock {
    // Redcliffe's (lak200d_13380.wnd, read with ghilana): response 10, limit 7, strength 0, gusts of 2 for 0.1 to
    // 0.2 s every 0.1 to 0.2 s, direction change 0.15, axis ratio (1, 1, 0.2), the wind (-0.877, -0.481, 0).
    ClothWindBlock {
        response: 10.0,
        response_limit: 7.0,
        strength: 0.0,
        gust_strength: [2.0, 2.0],
        gust_duration: [0.1, 0.2],
        gust_interval: [0.1, 0.2],
        gust_direction_change: 0.15,
        gust_axis_ratio: [1.0, 1.0, 0.2],
        world_strength: 1.0,
        world_direction: [-0.877, -0.481, 0.0],
    }
}

/// 0x0058661E: with no world wind the function returns at once; a cloth with no wind file gets no wind and nothing
/// blows on it.
#[test]
fn with_no_world_wind_nothing_is_sampled() {
    let mut app = world_with(None);
    let cloth = spawn_cloth(&mut app);
    app.update();
    assert_eq!(taken(&app, cloth), None);
}

fn banner() -> (Vec<Vec3>, Vec<u32>) {
    // 4 columns by 4 rows, 0.4 m apart, hanging down from z 0.
    let mut places = Vec::new();
    for row in 0..4 {
        for column in 0..4 {
            places.push(Vec3::new(0.0, column as f32 * 0.4 - 0.6, -(row as f32) * 0.4));
        }
    }
    let mut indices = Vec::new();
    for row in 0..3u32 {
        for column in 0..3u32 {
            let a = row * 4 + column;
            indices.extend([a, a + 1, a + 4, a + 1, a + 5, a + 4]);
        }
    }
    (places, indices)
}

fn solver() -> Solver {
    Solver {
        stretch: 1.0,
        bend: 0.1,
        damping: 0.001,
        iterations: 5,
        gravity: true,
        bending: true,
        damped: true,
        external: Vec3::ZERO,
    }
}

/// The vertices along the top of a sheet in the game's z (within 2 cm): the pins the tests hold a banner by.
pub(in crate::render::cloth) fn top_row(rest: &[Vec3]) -> Vec<usize> {
    let top = rest.iter().map(|p| p.z).fold(f32::MIN, f32::max);
    (0..rest.len()).filter(|&i| rest[i].z >= top - 0.02).collect()
}

/// The same, as the install's reader gives it.
fn read_to_object() -> Vec<paragon_assets::ClothAttachment> {
    vec![paragon_assets::ClothAttachment {
        kind: paragon_core::physics::cloth::ATTACH_TO_OBJECT,
        vertex: None,
        two_way: true,
        ..Default::default()
    }]
}

#[test]
fn a_banner_hangs_from_its_top_and_keeps_its_length() {
    let (places, indices) = banner();
    let mut sheet = Sheet::new(&places, &indices, &top_row(&places));
    for _ in 0..600 {
        sheet.step(MAX_TIMESTEP, &solver(), Vec3::ZERO);
    }
    assert_eq!(sheet.places[..4], places[..4]);
    // The bottom row hangs about 1.2 m below, stretched at most a little.
    let bottom = sheet.places[12].z;
    assert!(bottom < -1.1 && bottom > -1.4, "{bottom}");
}

/// While the wind blows, the cloth shall be pushed by the wind's vector as a whole, whichever way it faces: a wind
/// across a banner held by its top swings it out, and a cloth held nowhere is carried as far by a wind along its
/// own plane, edge-on, as by one across it.
/// [ObjectNodeCloth::Update 0x00563950: the external acceleration set at 0x00563CBA-0x00563CF2]
#[test]
fn a_wind_pushes_the_whole_cloth_whichever_way_it_faces() {
    let (places, indices) = banner();
    let blown = |held: &[usize], wind: Vec3| {
        let mut sheet = Sheet::new(&places, &indices, held);
        // Half a second of the scene's substeps.
        for _ in 0..15 {
            sheet.step(MAX_TIMESTEP, &solver(), wind);
        }
        sheet.places[15] - places[15]
    };
    // The banner lies in the plane of y and z, so x is across it and y along it.
    let (across, along) = (Vec3::new(8.0, 0.0, 0.0), Vec3::new(0.0, 8.0, 0.0));
    let swung = blown(&top_row(&places), across);
    assert!(swung.x > 0.05, "{swung}");
    // Held nowhere, every vertex takes the wind's acceleration whole: half a second of 8 m/s2 is about a metre
    // either way (the held banner's own cloth holds it back along its plane, which is no rule of the wind's).
    let (carried_across, carried_along) = (blown(&[], across), blown(&[], along));
    assert!(carried_across.x > 0.9, "{carried_across}");
    assert!(
        (carried_along.y - carried_across.x).abs() < 1e-3,
        "{carried_along} against {carried_across}"
    );
}

/// While the wind blows, the file's own external acceleration shall not act: the wind's vector is the cloth's
/// whole external acceleration. [PhysicsNxClothVariableSet<float>::Apply, parameters 12 to 14]
#[test]
fn the_files_external_acceleration_gives_way_to_the_wind() {
    let (places, indices) = banner();
    let pushed = Solver {
        external: Vec3::new(8.0, 0.0, 0.0),
        ..solver()
    };
    let mut with_file = Sheet::new(&places, &indices, &top_row(&places));
    let mut without = Sheet::new(&places, &indices, &top_row(&places));
    for _ in 0..30 {
        with_file.step(MAX_TIMESTEP, &pushed, Vec3::ZERO);
        without.step(MAX_TIMESTEP, &solver(), Vec3::ZERO);
    }
    assert_eq!(with_file.places, without.places);
}

/// An app running the cloth's update over a level root, an eye and nothing else.
fn world_with(wind: Option<ClothWindBlock>) -> App {
    let mut app = App::new();
    app.add_plugins(ClothPlugin)
        .init_resource::<Time>()
        .init_resource::<Assets<Mesh>>()
        .insert_resource(LevelClothWind(wind));
    app.world_mut().spawn((LevelRoot, GlobalTransform::IDENTITY));
    app.world_mut().spawn((Camera3d::default(), GlobalTransform::IDENTITY));
    app
}

/// A cloth node, the banner, at the root.
fn spawn_cloth(app: &mut App) -> Entity {
    let (places, indices) = banner();
    let cloth = cloth_of(&places, indices);
    app.world_mut()
        .spawn((
            ClothNode::new(&cloth, Handle::default()),
            GlobalTransform::IDENTITY,
            InheritedVisibility::VISIBLE,
        ))
        .id()
}

/// The cloth's wind as it stands.
fn wind(app: &App, cloth: Entity) -> GustTrain {
    app.world()
        .get::<ClothNode>(cloth)
        .expect("cloth")
        .wind
        .clone()
        .expect("wind")
}

fn taken(app: &App, cloth: Entity) -> Option<ClothWindBlock> {
    app.world()
        .get::<ClothNode>(cloth)
        .expect("cloth")
        .wind
        .as_ref()
        .map(|train| *train.block())
}

/// A cloth over these places and triangles, gravity on.
fn cloth_of(places: &[Vec3], indices: Vec<u32>) -> Cloth {
    Cloth {
        material: String::new(),
        stretching_stiffness: 1.0,
        bending_stiffness: 0.1,
        damping: 0.0,
        density: 1.0,
        solver_iterations: 5,
        external_acceleration: [0.0; 3],
        flags: Cloth::GRAVITY,
        positions: places.iter().map(bevy::math::Vec3::to_array).collect(),
        uvs: vec![[0.0, 0.0]; places.len()],
        indices,
        attachments: read_to_object(),
    }
}

/// A cloth node with its own mesh, placed at `at`, shown or not.
fn place_cloth(app: &mut App, cloth: &Cloth, at: Vec3, shown: InheritedVisibility) -> Entity {
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(rest_mesh(cloth));
    app.world_mut()
        .spawn((
            ClothNode::new(cloth, mesh),
            GlobalTransform::from_translation(at),
            shown,
        ))
        .id()
}

/// The banner at `at`, shown.
fn banner_at(app: &mut App, at: Vec3) -> Entity {
    let (places, indices) = banner();
    place_cloth(app, &cloth_of(&places, indices), at, InheritedVisibility::VISIBLE)
}

/// One frame of `seconds`.
fn frame(app: &mut App, seconds: f32) {
    app.world_mut()
        .resource_mut::<Time>()
        .advance_by(std::time::Duration::from_secs_f32(seconds));
    app.update();
}

/// Whether any cloth's wind has run: its first update always starts a gust, drawing from the generator.
fn wind_ran(app: &App) -> bool {
    format!("{:?}", app.world().resource::<ClothRandom>()) != format!("{:?}", ClothRandom::default())
}

/// The cloth's mesh positions, in its node's frame.
fn drawn(app: &App, cloth: Entity) -> Vec<Vec3> {
    mesh_of(app, cloth)
        .attribute(Mesh::ATTRIBUTE_POSITION)
        .expect("positions")
        .as_float3()
        .expect("float3")
        .iter()
        .map(|p| Vec3::from_array(*p))
        .collect()
}

fn moved_from_rest(app: &App, cloth: Entity) -> bool {
    let (rest, _) = banner();
    drawn(app, cloth)
        .iter()
        .zip(&rest)
        .any(|(now, was)| now.distance(*was) > 1e-3)
}

/// `set_cloth_simulation_in_tree` (0x005429E0) run once on `root` with `enable`.
fn switch_tree(app: &mut App, root: Entity, enable: bool) {
    use bevy::ecs::system::RunSystemOnce;
    app.world_mut()
        .run_system_once(move |children: Query<&Children>, mut cloths: Query<&mut ClothNode>| {
            set_cloth_simulation_in_tree(root, enable, &children, &mut cloths);
        })
        .expect("the switch runs");
}

fn simulating(app: &App, cloth: Entity) -> bool {
    app.world().get::<ClothNode>(cloth).expect("cloth").simulating()
}

/// `ObjectNodeCloth::ObjectNodeCloth` (0x00564EB0) sets the simulation byte +0x447 to 1 (0x00564FF3): a new cloth
/// simulates and steps with no switch ever given.
#[test]
fn object_node_cloth_0x00564eb0_a_new_cloth_simulates() {
    let mut app = world_with(Some(block()));
    let cloth = banner_at(&mut app, Vec3::new(50.0, 0.0, 0.0));
    assert!(simulating(&app, cloth));
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(moved_from_rest(&app, cloth));
}

/// `SetClothSimulationInTree` (0x005429E0) recurses through every child (0x00542A0F to 0x00542A3A): the root and
/// each cloth at any depth below it are switched, a cloth outside the tree is not.
#[test]
fn set_cloth_simulation_in_tree_0x005429e0_reaches_every_cloth_at_any_depth() {
    let mut app = world_with(None);
    let root = spawn_cloth(&mut app);
    let middle = app.world_mut().spawn(ChildOf(root)).id();
    let child = spawn_cloth(&mut app);
    app.world_mut().entity_mut(child).insert(ChildOf(root));
    let grandchild = spawn_cloth(&mut app);
    app.world_mut().entity_mut(grandchild).insert(ChildOf(middle));
    let outside = spawn_cloth(&mut app);
    switch_tree(&mut app, root, false);
    assert!(!simulating(&app, root), "the root itself");
    assert!(!simulating(&app, child));
    assert!(!simulating(&app, grandchild), "under a node that is no cloth");
    assert!(simulating(&app, outside));
    switch_tree(&mut app, middle, true);
    assert!(simulating(&app, grandchild));
    assert!(!simulating(&app, root), "only the subtree asked");
    assert!(!simulating(&app, child));
}

/// `ObjectNodeCloth::Update` (0x00563950): with +0x447 clear (`DisableSimulation` 0x00563590) the update leaves at
/// 0x00563AD3 before the wind and the steps, so the cloth keeps its pose and its wind does not run; switched on
/// again (`EnableSimulation` 0x00563570) it steps.
#[test]
fn object_node_cloth_0x00563950_a_cloth_switched_off_keeps_its_pose_until_switched_on() {
    let mut app = world_with(Some(block()));
    let cloth = banner_at(&mut app, Vec3::new(50.0, 0.0, 0.0));
    switch_tree(&mut app, cloth, false);
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(!wind_ran(&app));
    assert!(!moved_from_rest(&app, cloth));
    switch_tree(&mut app, cloth, true);
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(wind_ran(&app));
    assert!(moved_from_rest(&app, cloth));
}

/// 0x00563A1A-0x00563A6C: a cloth whose centre is within the run distance of the camera steps and blows.
#[test]
fn a_near_cloth_steps() {
    let mut app = world_with(Some(block()));
    let cloth = banner_at(&mut app, Vec3::new(50.0, 0.0, 0.0));
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(wind_ran(&app));
    assert!(moved_from_rest(&app, cloth));
}

/// 0x00563A63, 0x00563B8C -> 0x00563D2E: a cloth farther than the run distance does not step and keeps its pose.
#[test]
fn a_far_cloth_keeps_its_pose() {
    let mut app = world_with(Some(block()));
    let cloth = banner_at(&mut app, Vec3::new(200.0, 0.0, 0.0));
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(!wind_ran(&app));
    assert!(!moved_from_rest(&app, cloth));
}

/// Three held vertices in a row at x = `x`: a sheet whose centre is exactly (x, 0, 0).
fn bar_at(app: &mut App, x: f32) {
    let places = [Vec3::new(x, -1.0, 0.0), Vec3::new(x, 1.0, 0.0), Vec3::new(x, 0.0, 0.0)];
    place_cloth(
        app,
        &cloth_of(&places, vec![0, 1, 2]),
        Vec3::ZERO,
        InheritedVisibility::VISIBLE,
    );
}

/// 0x00563A5E: `TEST AH, 0x41` takes equal as near: a centre exactly at the limit runs, just past it does not.
#[test]
fn a_cloth_at_the_limit_runs() {
    let limit = RUN_DISTANCE_SQUARED.sqrt();
    let mut app = world_with(Some(block()));
    bar_at(&mut app, limit);
    frame(&mut app, 0.05);
    assert!(wind_ran(&app));
    let mut app = world_with(Some(block()));
    bar_at(&mut app, limit + 0.01);
    frame(&mut app, 0.05);
    assert!(!wind_ran(&app));
}

/// 0x00563A5E: an unordered compare (a NaN distance) sets C0, C2 and C3 and is taken as near.
#[test]
fn a_nan_distance_runs() {
    let mut app = world_with(Some(block()));
    put_eye(&mut app, Vec3::NAN);
    banner_at(&mut app, Vec3::new(500.0, 0.0, 0.0));
    frame(&mut app, 0.05);
    assert!(wind_ran(&app));
}

/// `GetBoundingSphere` (0x00830780): the centre is the middle of the vertices' box, not their mean. Three vertices
/// at x 0 and one at 202 put the box's middle at 101 (far) and the mean at 50.5 (near).
#[test]
fn the_centre_is_the_middle_of_the_box() {
    let places = [
        Vec3::new(0.0, -1.0, 0.0),
        Vec3::new(0.0, 1.0, 0.0),
        Vec3::new(0.0, 0.0, 0.0),
        Vec3::new(202.0, 0.0, 0.0),
    ];
    let mut app = world_with(Some(block()));
    place_cloth(
        &mut app,
        &cloth_of(&places, vec![0, 1, 2, 1, 3, 2]),
        Vec3::ZERO,
        InheritedVisibility::VISIBLE,
    );
    frame(&mut app, 0.05);
    assert!(!wind_ran(&app));
}

/// 0x00563B6A: a cloth whose object is not shown does not step, however near.
#[test]
fn a_hidden_cloth_does_not_step() {
    let mut app = world_with(Some(block()));
    let (places, indices) = banner();
    let cloth = place_cloth(
        &mut app,
        &cloth_of(&places, indices),
        Vec3::ZERO,
        InheritedVisibility::HIDDEN,
    );
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(!wind_ran(&app));
    assert!(!moved_from_rest(&app, cloth));
}

/// 0x00563BDD-0x00563C60: the wind runs once a frame on the frame's time, and the cloth is handed its vector.
#[test]
fn the_wind_runs_once_a_frame_on_the_frames_time() {
    let mut app = world_with(Some(block()));
    let cloth = banner_at(&mut app, Vec3::ZERO);
    frame(&mut app, 0.05);
    let mut once = GustTrain::new(block());
    let mut random = paragon_core::physics::cloth_wind::ClothRandom::default();
    once.update(0.05, &mut random);
    assert_eq!(wind(&app, cloth).get_wind_vector(), once.get_wind_vector());
    // The scene's substep, which the sheet is solved by, would have advanced it differently.
    let mut stepped = GustTrain::new(block());
    let mut random = paragon_core::physics::cloth_wind::ClothRandom::default();
    stepped.update(MAX_TIMESTEP, &mut random);
    assert_ne!(stepped.get_wind_vector(), once.get_wind_vector());
}

/// 0x00563C54 is past the gate: a cloth that does not run passes no time on its wind, and draws nothing.
#[test]
fn a_cloth_that_does_not_run_holds_its_wind() {
    let mut app = world_with(Some(block()));
    let cloth = banner_at(&mut app, Vec3::ZERO);
    frame(&mut app, 0.05);
    let before = wind(&app, cloth);
    let drawn_before = format!("{:?}", app.world().resource::<ClothRandom>());
    // The camera walks away: the sheet stays where it was born.
    let eye = app
        .world_mut()
        .query_filtered::<Entity, With<Camera3d>>()
        .iter(app.world())
        .next()
        .expect("camera");
    app.world_mut()
        .entity_mut(eye)
        .insert(GlobalTransform::from_translation(Vec3::new(500.0, 0.0, 0.0)));
    frame(&mut app, 0.05);
    assert_eq!(wind_of(&app, cloth), format!("{before:?}"));
    assert_eq!(format!("{:?}", app.world().resource::<ClothRandom>()), drawn_before);
}

/// Moves the eye to `at` in the game's frame (the root is the identity).
fn put_eye(app: &mut App, at: Vec3) {
    let mut cameras = app.world_mut().query_filtered::<&mut GlobalTransform, With<Camera3d>>();
    for mut eye in cameras.iter_mut(app.world_mut()) {
        *eye = GlobalTransform::from_translation(at);
    }
}

fn remove_eye(app: &mut App) {
    let mut cameras = app.world_mut().query_filtered::<Entity, With<Camera3d>>();
    let eyes: Vec<Entity> = cameras.iter(app.world()).collect();
    for eye in eyes {
        app.world_mut().despawn(eye);
    }
}

/// The cloth's wind as it stands, every field.
fn wind_of(app: &App, cloth: Entity) -> String {
    format!("{:?}", wind(app, cloth))
}

/// 0x00563A2E-0x00563A56: the squares are summed above float precision and only the sum is rounded to a float.
/// A square of 0.0175 is under half a float's step at 10000 and is lost alone; two of them together pass it.
#[test]
fn the_squares_are_summed_before_rounding() {
    let limit = RUN_DISTANCE_SQUARED.sqrt();
    let mut app = world_with(Some(block()));
    bar_at(&mut app, 0.0);
    put_eye(&mut app, Vec3::new(limit, 0.0175, 0.0));
    frame(&mut app, 0.05);
    assert!(wind_ran(&app));
    let mut app = world_with(Some(block()));
    bar_at(&mut app, 0.0);
    put_eye(&mut app, Vec3::new(limit, 0.0175, 0.0175));
    frame(&mut app, 0.05);
    assert!(!wind_ran(&app));
}

/// 0x005639EF, 0x00563A0A: with no camera the far byte is not written and the update goes on as last judged.
#[test]
fn with_no_camera_the_far_flag_is_kept() {
    // Judged far, then no camera: still far.
    let mut app = world_with(Some(block()));
    banner_at(&mut app, Vec3::new(200.0, 0.0, 0.0));
    frame(&mut app, 0.05);
    remove_eye(&mut app);
    frame(&mut app, 0.05);
    assert!(!wind_ran(&app));

    // Judged near, then no camera: still running.
    let mut app = world_with(Some(block()));
    let cloth = banner_at(&mut app, Vec3::ZERO);
    frame(&mut app, 0.05);
    let before = wind_of(&app, cloth);
    remove_eye(&mut app);
    frame(&mut app, 0.05);
    assert_ne!(wind_of(&app, cloth), before);

    // Never judged (0x0056507A leaves a new cloth not far): it runs.
    let mut app = world_with(Some(block()));
    remove_eye(&mut app);
    banner_at(&mut app, Vec3::new(200.0, 0.0, 0.0));
    frame(&mut app, 0.05);
    assert!(wind_ran(&app));
}

/// Gives the eye, at the origin looking along -z, a frustum of a quarter turn each way from a tenth of a metre on.
fn give_eye_a_frustum(app: &mut App) {
    // Bevy's own perspective projection, and the frustum it gives a camera standing unturned at the origin: the far
    // plane 1000 m out along the view.
    let projection = PerspectiveProjection {
        fov: std::f32::consts::FRAC_PI_2,
        aspect_ratio: 1.0,
        near: 0.1,
        far: 1000.0,
        ..Default::default()
    };
    let frustum = bevy::camera::CameraProjection::compute_frustum(&projection, &GlobalTransform::IDENTITY);
    let mut cameras = app.world_mut().query_filtered::<Entity, With<Camera3d>>();
    let eyes: Vec<Entity> = cameras.iter(app.world()).collect();
    for eye in eyes {
        app.world_mut().entity_mut(eye).insert(frustum);
    }
}

/// While a cloth's bounding sphere is outside the camera's frustum the cloth shall be frozen where it is, its wind
/// not advanced; while it is inside it shall step. [IGenericMeshFrustumCuller::TestNode 0x00A24930 writes the
/// cloth's gate from TestSphere; ObjectNodeCloth::Update 0x00563950 tests it at 0x00563B6A-0x00563B93]
#[test]
fn a_cloth_out_of_the_cameras_view_is_frozen() {
    // Behind the eye: frozen, its wind never run.
    let mut app = world_with(Some(block()));
    give_eye_a_frustum(&mut app);
    let behind = banner_at(&mut app, Vec3::new(0.0, 0.0, 20.0));
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(!wind_ran(&app));
    assert!(!moved_from_rest(&app, behind));

    // In front of it: it runs.
    let mut app = world_with(Some(block()));
    give_eye_a_frustum(&mut app);
    banner_at(&mut app, Vec3::new(0.0, 0.0, -20.0));
    frame(&mut app, 0.05);
    assert!(wind_ran(&app));
}

#[test]
fn opting_out_with_a_render_app_keeps_cloth_on_the_cpu() {
    use bevy::app::SubApp;
    use bevy::render::RenderApp;
    use std::ffi::OsStr;

    let mut app = world_with(Some(block()));
    app.insert_sub_app(RenderApp, SubApp::new());
    compute::install(&mut app, Some(OsStr::new("0")));
    let cloth = banner_at(&mut app, Vec3::ZERO);
    frame(&mut app, 0.05);
    frame(&mut app, 0.05);
    let node = app.world().get::<ClothNode>(cloth).unwrap();
    assert!(node.sheet.is_some());
    assert!(node.gpu_sheet.is_none());
    assert!(moved_from_rest(&app, cloth));
    assert!(!app.world().resource::<VertexWrites>().is_empty());
}

#[test]
fn default_gpu_cloth_queues_sheets_without_cpu_mesh_writes() {
    use bevy::app::SubApp;
    use bevy::render::RenderApp;

    let mut app = world_with(Some(block()));
    app.insert_sub_app(RenderApp, SubApp::new());
    compute::install(&mut app, None);
    give_eye_a_frustum(&mut app);
    let front = banner_at(&mut app, Vec3::new(0.0, 0.0, -20.0));
    let behind = banner_at(&mut app, Vec3::new(0.0, 0.0, 20.0));
    place_cloth(
        &mut app,
        &cloth_of(&[], Vec::new()),
        Vec3::ZERO,
        InheritedVisibility::VISIBLE,
    );

    frame(&mut app, 0.05);
    frame(&mut app, 0.05);
    let world = app.world();
    assert_eq!(world.resource::<compute::ClothComputeFrames>().frames.len(), 2);
    assert!(world.resource::<VertexWrites>().is_empty());
    for (entity, in_view) in [(front, true), (behind, false)] {
        let node = world.get::<ClothNode>(entity).unwrap();
        assert_eq!(node.in_view, in_view);
        assert!(node.sheet.is_none());
        assert!(node.gpu_sheet.is_some());
        assert!(!moved_from_rest(&app, entity));
    }
    assert_ne!(wind_of(&app, front), wind_of(&app, behind));
}

/// 0x00563BF8, 0x00563BFB: a running cloth with no vertices leaves before its wind: nothing is drawn.
#[test]
fn a_cloth_with_no_vertices_leaves_its_wind() {
    let mut app = world_with(Some(block()));
    let cloth = app
        .world_mut()
        .spawn((
            ClothNode::new(&cloth_of(&[], Vec::new()), Handle::default()),
            GlobalTransform::IDENTITY,
            InheritedVisibility::VISIBLE,
        ))
        .id();
    frame(&mut app, 0.05);
    let untouched = format!("{:?}", GustTrain::new(block()));
    assert_eq!(wind_of(&app, cloth), untouched);
    assert!(!wind_ran(&app));
}

/// 0x00563A6C, 0x00563B8C: the far byte is measured again each frame, so a far cloth runs once the camera is near.
#[test]
fn a_far_cloth_runs_again_once_near() {
    let mut app = world_with(Some(block()));
    let cloth = banner_at(&mut app, Vec3::new(200.0, 0.0, 0.0));
    frame(&mut app, 0.05);
    assert!(!wind_ran(&app));
    put_eye(&mut app, Vec3::new(190.0, 0.0, 0.0));
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(wind_ran(&app));
    assert!(moved_from_rest(&app, cloth));
}

/// The banner with a texture coordinate of its own at every vertex.
fn marked_banner() -> Cloth {
    let (places, indices) = banner();
    let mut cloth = cloth_of(&places, indices);
    cloth.uvs = (0..places.len())
        .map(|i| [i as f32 * 0.25, 1.0 - i as f32 * 0.5])
        .collect();
    cloth
}

/// A mesh's texture coordinate set.
fn uvs_of(mesh: &Mesh, set: bevy::mesh::MeshVertexAttribute) -> Vec<[f32; 2]> {
    match mesh.attribute(set).expect("uvs") {
        bevy::mesh::VertexAttributeValues::Float32x2(uvs) => uvs.clone(),
        other => panic!("{other:?}"),
    }
}

fn mesh_of(app: &App, cloth: Entity) -> Mesh {
    let handle = &app.world().get::<ClothNode>(cloth).expect("cloth").mesh;
    app.world()
        .resource::<Assets<Mesh>>()
        .get(handle)
        .expect("mesh")
        .clone()
}

/// 0x00565231-0x0056525A, `CreateMeshData` 0x005655AE: every texture coordinate set of the cloth's mesh is the
/// rest mesh's.
#[test]
fn every_uv_set_is_the_rest_meshs() {
    let cloth = marked_banner();
    let mesh = rest_mesh(&cloth);
    assert_eq!(uvs_of(&mesh, Mesh::ATTRIBUTE_UV_0), cloth.uvs);
    assert_eq!(uvs_of(&mesh, Mesh::ATTRIBUTE_UV_1), cloth.uvs);
}

/// 0x0056521A-0x0056522A: only the normal's slot takes the simulation's output; the cloth steps and its texture
/// coordinates stay the rest mesh's.
#[test]
fn stepping_keeps_the_uvs() {
    let mut app = world_with(Some(block()));
    let cloth = marked_banner();
    let node = place_cloth(&mut app, &cloth, Vec3::ZERO, InheritedVisibility::VISIBLE);
    for _ in 0..5 {
        frame(&mut app, 0.05);
    }
    assert!(moved_from_rest(&app, node));
    let mesh = mesh_of(&app, node);
    assert_eq!(uvs_of(&mesh, Mesh::ATTRIBUTE_UV_0), cloth.uvs);
    assert_eq!(uvs_of(&mesh, Mesh::ATTRIBUTE_UV_1), cloth.uvs);
}

/// 0x00565227 (`CreateMeshData`'s normal slot): the cloth's normals are the simulation's, those of the sheet as it
/// lies, not the rest mesh's.
#[test]
fn the_normals_are_the_simulations() {
    let mut app = world_with(Some(block()));
    let cloth = marked_banner();
    let node = place_cloth(&mut app, &cloth, Vec3::ZERO, InheritedVisibility::VISIBLE);
    for _ in 0..20 {
        frame(&mut app, 0.05);
    }
    let places = drawn(&app, node);
    let lying = Sheet::new(&places, &cloth.indices, &[]).normals();
    let mesh = mesh_of(&app, node);
    let normals = mesh
        .attribute(Mesh::ATTRIBUTE_NORMAL)
        .expect("normals")
        .as_float3()
        .expect("float3");
    let rest: Vec<[f32; 3]> = rest_mesh(&cloth)
        .attribute(Mesh::ATTRIBUTE_NORMAL)
        .expect("normals")
        .as_float3()
        .expect("float3")
        .to_vec();
    for (drawn, lies) in normals.iter().zip(&lying) {
        assert!(Vec3::from_array(*drawn).distance(*lies) < 1e-4, "{drawn:?} {lies}");
    }
    assert_ne!(normals.to_vec(), rest);
}

/// `SetWind` (0x005329C0) stores the wind as the world's (+0x4): a cloth sampling the world's wind after it takes
/// that wind's numbers.
#[test]
fn a_cloth_takes_the_wind_set_as_the_worlds() {
    let mut app = world_with(Some(block()));
    let cloth = spawn_cloth(&mut app);
    app.update();
    assert_eq!(taken(&app, cloth), Some(block()));
}

/// `SetWind` (0x005329C0) re-points every wind proxy (`UpdateWindProxies` 0x005324E0) at the new wind: what
/// samples after a later `SetWind` reads the new wind, never the one it replaced.
#[test]
fn a_later_wind_replaces_the_one_before() {
    let mut app = world_with(Some(block()));
    let first = spawn_cloth(&mut app);
    app.update();
    let next = ClothWindBlock {
        world_strength: 3.0,
        world_direction: [0.0, 1.0, 0.0],
        ..block()
    };
    app.insert_resource(LevelClothWind(Some(next)));
    app.world_mut().despawn(first);
    let second = spawn_cloth(&mut app);
    app.update();
    assert_eq!(taken(&app, second), Some(next));
}

/// A horizontal streamer (`prp_ds_banner_02_0` / `prp_ds_banner_03_0`) attached with `ATTACH_TO_OBJECT` (1)
/// to a vertical pole capsule at its right end pins ONLY the vertices inside the capsule, letting the free
/// horizontal tail droop under gravity instead of freezing the entire top edge rigid in mid-air.
#[test]
fn shape_held_vertices_pins_horizontal_streamer_only_at_pole_capsule() {
    use paragon_assets::{ClothAttachment, Node, PhysicsShape, ShapeKind};
    use paragon_core::physics::cloth::ATTACH_TO_OBJECT;

    let nodes = vec![
        Node {
            name: "GOB".into(),
            kind: paragon_assets::NodeKind::Node,
            parent: None,
            translation: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            crust_hook: None,
            mesh: None,
            trail: None,
        },
        Node {
            name: "Plane04".into(),
            kind: paragon_assets::NodeKind::Cloth,
            parent: Some(0),
            translation: [-2.7, 0.0, 2.6],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            crust_hook: None,
            mesh: None,
            trail: None,
        },
    ];
    // Vertical pole capsule on GOB at X = 0, Y = 0, Z in [0.5, 4.5] (local Y along world +Z via -90° around X).
    let rot_y_to_z = Quat::from_rotation_x(-std::f32::consts::FRAC_PI_2);
    let phy = vec![PhysicsShape {
        name: "Capsule03".into(),
        node: "GOB".into(),
        kind: ShapeKind::Capsule,
        position: [0.0, 0.0, 2.5],
        rotation: rot_y_to_z.to_array(),
        dimensions: [0.0; 3],
        radius: 0.4,
        height: 3.0,
        allow_emitter_spawn: false,
        volume: 1.0,
        mask: 0,
    }];
    // Horizontal strip in Plane04 local space: X from -2.6 (free left tip, GOB X=-5.3) to +2.6 (right end at pole, GOB X=-0.1).
    let positions = vec![
        [-2.6, 0.0, 0.1],
        [0.0, 0.0, 0.1],
        [2.6, 0.0, 0.1],
        [-2.6, 0.0, -0.1],
        [0.0, 0.0, -0.1],
        [2.6, 0.0, -0.1],
    ];
    let cloth = Cloth {
        material: String::new(),
        stretching_stiffness: 1.0,
        bending_stiffness: 0.5,
        damping: 0.1,
        density: 1.0,
        solver_iterations: 5,
        external_acceleration: [0.0; 3],
        flags: Cloth::GRAVITY | Cloth::BENDING | Cloth::DAMPING,
        positions: positions.clone(),
        uvs: vec![[0.0, 0.0]; positions.len()],
        indices: vec![0, 3, 1, 1, 3, 4, 1, 4, 2, 2, 4, 5],
        attachments: vec![ClothAttachment {
            kind: ATTACH_TO_OBJECT,
            vertex: None,
            two_way: false,
            tearable: false,
            shape: String::new(),
            local_position: None,
        }],
    };
    let shapes = cloth_shapes_for_node(&nodes, 1, &phy);
    let held = shape_held_vertices(&cloth, &shapes);
    assert_eq!(
        held,
        vec![2, 5],
        "only the right-edge vertices inside the pole capsule should be pinned"
    );

    // Stepping under gravity pulls the unpinned left tip down while the pole-attached right end stays fixed.
    let rest: Vec<Vec3> = positions.iter().map(|p| Vec3::from_array(*p)).collect();
    let mut sheet = Sheet::new(&rest, &cloth.indices, &held);
    let solver = Solver::of(&cloth);
    for _ in 0..30 {
        sheet.step(1.0 / 60.0, &solver, Vec3::ZERO);
    }
    assert!((sheet.places[2] - rest[2]).length() < 1e-5, "pole vertex stays fixed");
    assert!(
        sheet.places[0].z < rest[0].z - 0.5,
        "free left tip must droop under gravity (was {}, now {})",
        rest[0].z,
        sheet.places[0].z
    );
}

/// `ATTACH_TO_SHAPE` (2) pins only vertices inside the named `.phy` shape (Box / Sphere) and ignores other shapes.
#[test]
fn shape_held_vertices_respects_named_shape_attachment() {
    use paragon_assets::{ClothAttachment, Node, PhysicsShape, ShapeKind};
    use paragon_core::physics::cloth::ATTACH_TO_SHAPE;

    let nodes = vec![Node {
        name: "GOB".into(),
        kind: paragon_assets::NodeKind::Cloth,
        parent: None,
        translation: [0.0; 3],
        rotation: [0.0, 0.0, 0.0, 1.0],
        scale: 1.0,
        bone: None,
        crust_hook: None,
        mesh: None,
        trail: None,
    }];
    let phy = vec![
        PhysicsShape {
            name: "IgnoredSphere".into(),
            node: "GOB".into(),
            kind: ShapeKind::Sphere,
            position: [0.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            dimensions: [0.0; 3],
            radius: 0.5,
            height: 0.0,
            allow_emitter_spawn: false,
            volume: 1.0,
            mask: 0,
        },
        PhysicsShape {
            name: "AnchorBox".into(),
            node: "GOB".into(),
            kind: ShapeKind::Box,
            position: [2.0, 0.0, 0.0],
            rotation: [0.0, 0.0, 0.0, 1.0],
            dimensions: [0.25, 0.25, 0.25],
            radius: 0.0,
            height: 0.0,
            allow_emitter_spawn: false,
            volume: 1.0,
            mask: 0,
        },
    ];
    let cloth = Cloth {
        material: String::new(),
        stretching_stiffness: 1.0,
        bending_stiffness: 0.5,
        damping: 0.1,
        density: 1.0,
        solver_iterations: 5,
        external_acceleration: [0.0; 3],
        flags: Cloth::GRAVITY,
        positions: vec![[0.0, 0.0, 0.0], [2.0, 0.1, 0.0], [5.0, 0.0, 0.0]],
        uvs: vec![[0.0, 0.0]; 3],
        indices: vec![0, 1, 2],
        attachments: vec![ClothAttachment {
            kind: ATTACH_TO_SHAPE,
            vertex: None,
            two_way: false,
            tearable: false,
            shape: "anchorbox".into(),
            local_position: None,
        }],
    };
    let shapes = cloth_shapes_for_node(&nodes, 0, &phy);
    assert_eq!(shape_held_vertices(&cloth, &shapes), vec![1]);
}

/// PhysicsCloth::AttachToShapes 0x008304F0 returns at the missing name, before the later pin.
#[test]
fn clip_sites_missing_shape_ends_cloth_attachments() {
    use paragon_core::physics::cloth::{ATTACH_TO_SHAPE, ATTACH_VERTEX};
    let rest = [Vec3::Z, Vec3::X, Vec3::Y];
    let mut cloth = cloth_of(&rest, vec![0, 1, 2]);
    cloth.attachments = vec![
        paragon_assets::ClothAttachment {
            kind: ATTACH_TO_SHAPE,
            shape: "missing".into(),
            ..default()
        },
        paragon_assets::ClothAttachment {
            kind: ATTACH_VERTEX,
            vertex: Some(2),
            ..default()
        },
    ];
    let node = ClothNode::with_shape_held(&cloth, default(), shape_held_vertices(&cloth, &[]));
    assert_eq!(node.held, Vec::<usize>::new());
}

/// ObjectNodeCloth::Update 0x00563950 returns before ClothWind::Update when numIndices is zero.
#[test]
fn clip_sites_unindexed_cloth_does_not_consume_wind() {
    let mut app = world_with(Some(block()));
    let cloth = cloth_of(&[Vec3::Z, Vec3::X, Vec3::Y], Vec::new());
    place_cloth(&mut app, &cloth, Vec3::ZERO, InheritedVisibility::VISIBLE);
    frame(&mut app, 0.02);
    assert!(!wind_ran(&app));
}
