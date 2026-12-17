use super::{DistortionDraw, DistortionMaskPlugin, PathCamera, ViewMask};
use bevy::app::SubApp;
use bevy::prelude::*;
use bevy::render::RenderApp;
use bevy::render::renderer::{CurrentView, ViewQuery};

use super::MASK_CLEAR;
use super::pass::truncated;
use super::prepare::{NEUTRAL, TOLERANCE};

/// The game truncates the clear to eight bits (0x00868490). Distortion.psh treats the resulting
/// offset as neutral, with a tolerance narrower than one step.
#[test]
fn the_cleared_mask_matches_the_composite_neutral_offset() {
    assert_eq!(MASK_CLEAR, [0.5, 0.5, 0.5, 0.705]);
    let clear = truncated(MASK_CLEAR);
    assert_eq!(clear.map(|c| (c * 255.0).round() as u32), [127, 127, 127, 179]);
    assert!((NEUTRAL - 127.0 / 255.0).abs() < 1e-6);
    const { assert!(TOLERANCE < 1.0 / 255.0) };
    for offset in &clear[..2] {
        assert!((offset - NEUTRAL).abs() < TOLERANCE);
    }
    const { assert!((128.0 / 255.0 - NEUTRAL).abs() >= TOLERANCE) };
}

#[test]
fn extraction_installs_independent_slots_before_the_first_view_pass() {
    fn inspect(view: ViewQuery<&ViewMask, With<PathCamera>>, mut seen: ResMut<Seen>) {
        seen.0.push(view.entity());
    }
    #[derive(Resource, Default)]
    struct Seen(Vec<Entity>);

    let mut app = App::new();
    app.add_plugins((MinimalPlugins, AssetPlugin::default()));
    app.insert_sub_app(RenderApp, SubApp::new());
    app.add_plugins(DistortionMaskPlugin);
    let render = app.sub_app_mut(RenderApp);
    render.init_resource::<Seen>().add_systems(Update, inspect);
    let world = render.world_mut();
    let first = world.spawn(PathCamera).id();
    let second = world.spawn(PathCamera).id();
    for entity in [first, second] {
        world.insert_resource(CurrentView(entity));
        world.run_schedule(Update);
    }
    world.entity_mut(second).remove::<PathCamera>();
    world.run_schedule(Update);
    world.despawn(first);
    assert!(world.get::<ViewMask>(first).is_none());
    let replacement = world.spawn(PathCamera).id();
    world.insert_resource(CurrentView(replacement));
    world.run_schedule(Update);
    assert_eq!(world.resource::<Seen>().0, [first, second, replacement]);
}

#[test]
#[ignore = "requires a graphics adapter for two offscreen views"]
fn prepared_masks_follow_view_targets_and_release_after_120_empty_frames() {
    use super::prepare::PreparedMask;
    use crate::render::material::distortion::{DaoDistortion, DaoDistortionParams, DistortionKind};
    use bevy::camera::{Hdr, RenderTarget};
    use bevy::ecs::system::RunSystemOnce;
    use bevy::render::{
        RenderPlugin,
        pipelined_rendering::PipelinedRenderingPlugin,
        render_resource::TextureFormat,
        sync_world::RenderEntity,
        view::{ExtractedView, Msaa, ViewTarget},
    };
    use bevy::window::ExitCondition;

    fn target(app: &mut App, width: u32) -> RenderTarget {
        let image = Image::new_target_texture(width, 32, TextureFormat::Rgba8UnormSrgb, None);
        RenderTarget::Image(app.world_mut().resource_mut::<Assets<Image>>().add(image).into())
    }
    fn prepared(app: &App, camera: Entity) -> Option<&PreparedMask> {
        let render = app.world().get::<RenderEntity>(camera)?.id();
        app.sub_app(RenderApp).world().get::<ViewMask>(render)?.0.as_ref()
    }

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
            .disable::<bevy::winit::WinitPlugin>()
            .disable::<PipelinedRenderingPlugin>()
            .disable::<bevy::audio::AudioPlugin>()
            .disable::<bevy::gilrs::GilrsPlugin>(),
    )
    .add_plugins(DistortionMaskPlugin);
    // The mask pass reads the scene attachments even without the full game compositor.
    app.sub_app_mut(RenderApp)
        .init_resource::<crate::render::draw_order::composite::Views>();
    app.finish();
    app.cleanup();

    let mut cameras = [Entity::PLACEHOLDER; 2];
    for (i, camera) in cameras.iter_mut().enumerate() {
        let output = target(&mut app, 32);
        *camera = app
            .world_mut()
            .spawn((
                Camera3d::default(),
                Transform::from_xyz(0.0, 0.0, 4.0),
                Camera {
                    order: i as isize,
                    ..default()
                },
                output,
                Msaa::Off,
            ))
            .id();
    }
    let [a, b] = cameras;
    let image = app.world_mut().resource_mut::<Assets<Image>>().add(Image::default());
    let material = app
        .world_mut()
        .resource_mut::<Assets<DaoDistortion>>()
        .add(DaoDistortion {
            params: DaoDistortionParams {
                params: Vec4::ONE,
                contact_sheet: Vec4::ONE,
            },
            kind: DistortionKind::Geometry,
            distortion: image.clone(),
            modifiers: image,
        });
    let mesh = Mesh::from(Cuboid::default()).with_generated_tangents().unwrap();
    let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(mesh);
    let part = app.world_mut().spawn(Mesh3d(mesh)).id();
    let wider = target(&mut app, 64);
    // Warm the shared GPU assets only. Neither view has a mask yet.
    for _ in 0..3 {
        app.update();
    }
    for camera in cameras {
        app.world_mut().entity_mut(camera).insert(PathCamera);
    }
    app.world_mut()
        .entity_mut(part)
        .insert(DistortionDraw(material.clone()));
    app.update();
    let first = prepared(&app, a).unwrap();
    let second = prepared(&app, b).unwrap();
    assert_eq!((first.draws.len(), second.draws.len()), (1, 1));
    let (original, other) = (first.copy.id(), second.copy.id());
    assert_ne!(original, other);

    app.world_mut().entity_mut(a).insert(wider);
    // A handle swap alone does not invalidate Bevy's computed camera projection.
    app.world_mut().get_mut::<Projection>(a).unwrap().set_changed();
    app.update();
    assert_eq!(
        app.world().get::<Camera>(a).unwrap().physical_target_size(),
        Some(UVec2::new(64, 32))
    );
    let resized = prepared(&app, a).unwrap();
    assert_eq!(resized.size.width, 64);
    assert_ne!(resized.copy.id(), original);
    let resized_id = resized.copy.id();
    app.world_mut().entity_mut(a).insert(Msaa::Sample4);
    app.update();
    let sampled = prepared(&app, a).unwrap();
    assert_eq!(sampled.samples, 4);
    assert_ne!(sampled.copy.id(), resized_id);
    let sampled_id = sampled.copy.id();
    app.world_mut().entity_mut(a).insert(Hdr);
    app.update();
    let hdr = prepared(&app, a).unwrap();
    assert_ne!(hdr.copy.id(), sampled_id);
    // Apply the game's 8x choice with this adapter's actual fallback, leaving the second view alone.
    let selected = app
        .world_mut()
        .run_system_once(|msaa: crate::render::render_path::GameMsaa| {
            let options = paragon_core::gui::panels::options::Options::from_texts(
                Some("[VideoOptions]\nAntialiasingLevel=8\n"),
                None,
            );
            msaa.select(&options)
        })
        .unwrap();
    app.world_mut().entity_mut(a).insert(selected);
    app.update();
    assert_eq!(prepared(&app, a).unwrap().samples, selected.samples());
    assert_eq!(other, prepared(&app, b).unwrap().copy.id());
    app.world_mut().entity_mut(a).remove::<PathCamera>();
    app.update();
    assert!(prepared(&app, a).is_none());

    app.world_mut().entity_mut(part).remove::<DistortionDraw>();
    for _ in 0..119 {
        app.update();
    }
    let idle = prepared(&app, b).unwrap();
    assert_eq!(idle.copy.id(), other);
    assert!(idle.draws.is_empty());
    app.update();
    assert!(prepared(&app, b).is_none());
    app.world_mut().entity_mut(part).insert(DistortionDraw(material));
    app.update();
    let active = prepared(&app, b).unwrap();
    assert_ne!(active.copy.id(), other);
    assert_eq!(active.draws.len(), 1);

    // Simulate an inactive render view with its entity and camera still present.
    let entity = app.world().get::<RenderEntity>(b).unwrap().id();
    let render = app.sub_app_mut(RenderApp).world_mut();
    let target = render.entity_mut(entity).take::<ViewTarget>().unwrap();
    render.run_system_once(super::prepare_masks).unwrap();
    assert!(render.get::<ViewMask>(entity).unwrap().0.is_none());
    render.entity_mut(entity).insert(target);
    render.run_system_once(super::prepare_masks).unwrap();
    assert!(render.get::<ViewMask>(entity).unwrap().0.is_some());
    render.entity_mut(entity).remove::<ExtractedView>();
    render.run_system_once(super::prepare_masks).unwrap();
    assert!(render.get::<ViewMask>(entity).unwrap().0.is_none());
}
