//! Resolution-class render scaling for windowed resizing and borderless fullscreen.
//!
//! When the window's physical size exceeds the player's selected resolution class (for example, maximizing
//! an HD-configured window onto a 4K/5K macOS Retina display), the main 3D game camera and Scaleform/Ruffle
//! interface render at an aspect-preserving resolution in the selected class (`effective_render_size`), and
//! a lightweight `PresentCamera` upscales the finished frame linearly onto the primary window swapchain.
//! When the window fits within the selected resolution class, the game camera renders 1:1 directly to the
//! primary window with zero offscreen target or extra pass.

use crate::render::frame::GameFrameEffects;
use crate::render::hdr_output::HdrOutputState;
use bevy::asset::RenderAssetUsages;
use bevy::camera::{CameraUpdateSystems, ImageRenderTarget, RenderTarget};
use bevy::image::ImageSampler;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureUsages};
use bevy::render::view::Msaa;
use bevy::window::{PrimaryWindow, WindowRef};
use paragon_core::rendering::render_scale::{effective_render_size, window_to_render_point};

/// Player-selected resolution class and optional explicit `PARAGON_RENDER_SCALE` override.
#[derive(Resource, Clone, Copy, Debug, PartialEq)]
pub struct RenderResolution {
    /// Selected resolution from `PARAGON_SIZE`, `DragonAge.ini`, or Video Options (`0, 0` = unconfigured / native).
    selected: UVec2,
    /// Optional explicit scale multiplier from `PARAGON_RENDER_SCALE` (`0.25..=1.0`).
    explicit_scale: Option<f32>,
}

impl Default for RenderResolution {
    fn default() -> Self {
        Self {
            selected: UVec2::ZERO,
            explicit_scale: parse_render_scale_env(),
        }
    }
}

impl RenderResolution {
    pub fn with_selected(selected: UVec2) -> Self {
        Self {
            selected,
            explicit_scale: parse_render_scale_env(),
        }
    }

    pub fn selected(&self) -> UVec2 {
        self.selected
    }

    pub fn set_selected(&mut self, selected: UVec2) {
        if self.selected != selected {
            self.selected = selected;
        }
    }

    /// Effective internal render resolution `(width, height)` in physical pixels for `window`.
    pub fn effective_size(&self, window: &Window) -> (u32, u32) {
        let [w, h] = effective_render_size(
            [window.physical_width(), window.physical_height()],
            [self.selected.x, self.selected.y],
            self.explicit_scale,
        );
        (w, h)
    }

    /// Maps window pixels to render pixels. Ruffle's cursor interface uses doubles at both boundaries.
    pub fn window_to_render_pos(&self, window: &Window, pos: (f64, f64)) -> (f64, f64) {
        let eff = self.effective_size(window);
        let [x, y] = window_to_render_point(
            [pos.0 as f32, pos.1 as f32],
            [window.physical_width(), window.physical_height()],
            [eff.0, eff.1],
        );
        (f64::from(x), f64::from(y))
    }
}

fn parse_render_scale_env() -> Option<f32> {
    std::env::var("PARAGON_RENDER_SCALE")
        .ok()
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
}

#[derive(Component)]
struct ScaledPresentCamera;

#[derive(Component)]
struct ScaledPresentNode;

#[derive(Resource, Default)]
struct ScaledPresentState {
    image: Option<(UVec2, Handle<Image>)>,
    hdr: bool,
    camera: Option<Entity>,
    node: Option<Entity>,
    last_logged: Option<(UVec2, UVec2)>,
}

fn create_scaled_target(images: &mut Assets<Image>, size: UVec2, output: HdrOutputState) -> Handle<Image> {
    let mut image = Image::new_uninit(
        Extent3d {
            width: size.x.max(1),
            height: size.y.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        if output.is_active() {
            output.surface_format()
        } else {
            TextureFormat::Rgba8UnormSrgb
        },
        RenderAssetUsages::RENDER_WORLD,
    );
    image.texture_descriptor.usage |=
        TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_SRC;
    image.sampler = ImageSampler::linear();
    images.add(image)
}

#[expect(clippy::too_many_arguments, reason = "Bevy system parameters")]
fn sync_scaled_render_target(
    mut commands: Commands,
    resolution: Res<RenderResolution>,
    output: Res<HdrOutputState>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut game_cameras: Query<(&mut Camera, &mut RenderTarget), (With<GameFrameEffects>, Without<ScaledPresentCamera>)>,
    mut present_cameras: Query<&mut Camera, With<ScaledPresentCamera>>,
    mut present_nodes: Query<&mut ImageNode, With<ScaledPresentNode>>,
    mut images: ResMut<Assets<Image>>,
    mut state: ResMut<ScaledPresentState>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    let win_phys = UVec2::new(window.physical_width(), window.physical_height());
    if win_phys.x == 0 || win_phys.y == 0 {
        return;
    }
    let (eff_w, eff_h) = resolution.effective_size(window);
    let eff = UVec2::new(eff_w, eff_h);
    let hdr = output.is_active();
    let scaled = eff != win_phys;

    if state.last_logged != Some((eff, win_phys)) {
        state.last_logged = Some((eff, win_phys));
        if scaled {
            info!(
                "render scale: rendering at {}x{} for {}x{} window (selected {}x{})",
                eff.x, eff.y, win_phys.x, win_phys.y, resolution.selected.x, resolution.selected.y
            );
        } else if state.image.is_some() {
            info!("render scale: native {}x{}", win_phys.x, win_phys.y);
        }
    }

    if !scaled {
        for (mut camera, mut target) in &mut game_cameras {
            if !matches!(&*target, RenderTarget::Window(WindowRef::Primary)) {
                *target = RenderTarget::Window(WindowRef::Primary);
            }
            if camera.order != 0 {
                camera.order = 0;
            }
        }
        if let Some(node) = state.node.take() {
            commands.entity(node).despawn();
        }
        if let Some(camera) = state.camera.take() {
            commands.entity(camera).despawn();
        }
        if let Some((_, handle)) = state.image.take() {
            images.remove(&handle);
        }
        return;
    }

    let any_active_game_camera = game_cameras.iter().any(|(c, _)| c.is_active);
    if !any_active_game_camera {
        if let Some(camera_entity) = state.camera
            && let Ok(mut present_cam) = present_cameras.get_mut(camera_entity)
            && present_cam.is_active
        {
            present_cam.is_active = false;
        }
        return;
    }

    let image_replaced = state.hdr != hdr || !state.image.as_ref().is_some_and(|(size, _)| *size == eff);
    let handle = if image_replaced {
        if let Some((_, old)) = state.image.take() {
            images.remove(&old);
        }
        let next = create_scaled_target(&mut images, eff, *output);
        state.hdr = hdr;
        state.image = Some((eff, next.clone()));
        next
    } else {
        state.image.as_ref().expect("scaled image present").1.clone()
    };

    // Match the logical viewport size of the window so `viewport_to_world` / `world_to_viewport`
    // continue operating directly in window logical coordinates without per-caller scale fixes.
    let target_scale = eff.x as f32 / window.width().max(1.0);
    let desired_image = ImageRenderTarget {
        handle: handle.clone(),
        scale_factor: target_scale,
    };
    for (mut camera, mut target) in &mut game_cameras {
        if !matches!(&*target, RenderTarget::Image(existing) if *existing == desired_image) {
            *target = RenderTarget::Image(desired_image.clone());
        }
        if camera.order != -1 {
            camera.order = -1;
        }
    }

    if let (Some(camera_entity), Some(node_entity)) = (state.camera, state.node) {
        if let Ok(mut present_cam) = present_cameras.get_mut(camera_entity)
            && !present_cam.is_active
        {
            present_cam.is_active = true;
        }
        if image_replaced {
            set_present_hdr(&mut commands, camera_entity, hdr);
        }
        if image_replaced && let Ok(mut img_node) = present_nodes.get_mut(node_entity) {
            img_node.image = handle;
        }
    } else {
        let camera_entity = commands
            .spawn((
                ScaledPresentCamera,
                Camera2d,
                Msaa::Off,
                Camera {
                    order: 0,
                    clear_color: ClearColorConfig::Custom(Color::BLACK),
                    ..default()
                },
            ))
            .id();
        set_present_hdr(&mut commands, camera_entity, hdr);
        let node_entity = commands
            .spawn((
                ScaledPresentNode,
                bevy::ui::UiTargetCamera(camera_entity),
                Pickable::IGNORE,
                Node {
                    position_type: PositionType::Absolute,
                    left: Val::Px(0.0),
                    top: Val::Px(0.0),
                    width: Val::Percent(100.0),
                    height: Val::Percent(100.0),
                    ..default()
                },
                ImageNode::new(handle),
            ))
            .id();
        state.camera = Some(camera_entity);
        state.node = Some(node_entity);
    }
}

fn set_present_hdr(commands: &mut Commands, camera: Entity, hdr: bool) {
    if hdr {
        commands
            .entity(camera)
            .insert((bevy::camera::Hdr, bevy::render::view::Tonemapping::None));
    } else {
        commands.entity(camera).remove::<bevy::camera::Hdr>();
    }
}

/// Bevy 0.20's camera_system reads resize and asset messages, but a programmatic resize can precede
/// winit's WindowResized in Last, and changing a RenderTarget alone does not invalidate the projection.
/// Refresh before extraction so the existing UI camera and a new present camera agree on the extent
/// of their shared window depth texture (prepare_core_2d_depth_textures keys it by target).
fn refresh_target_sizes(
    windows: Query<&Window, With<PrimaryWindow>>,
    mut cameras: Query<(&Camera, Ref<RenderTarget>, &mut Projection, Has<GameFrameEffects>)>,
) {
    let Ok(window) = windows.single() else {
        return;
    };
    for (camera, target, mut projection, game) in &mut cameras {
        let resized = matches!(&*target, RenderTarget::Window(WindowRef::Primary))
            && camera.physical_target_size() != Some(window.physical_size());
        if resized || (game && target.is_changed()) {
            projection.set_changed();
        }
    }
}

pub(super) fn register(app: &mut App) {
    app.init_resource::<RenderResolution>()
        .init_resource::<HdrOutputState>()
        .init_resource::<ScaledPresentState>()
        .add_systems(
            PostUpdate,
            (sync_scaled_render_target, refresh_target_sizes)
                .chain()
                .before(CameraUpdateSystems),
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::window::WindowResolution;

    fn test_app(selected: UVec2, window_phys: UVec2, scale_factor: f32) -> (App, Entity, Entity) {
        let mut app = App::new();
        app.init_resource::<Assets<Image>>().insert_resource(RenderResolution {
            selected,
            explicit_scale: None,
        });
        register(&mut app);
        let mut resolution = WindowResolution::new(window_phys.x, window_phys.y);
        resolution.set_scale_factor_override(Some(scale_factor));
        let window = app
            .world_mut()
            .spawn((
                Window {
                    resolution,
                    ..default()
                },
                PrimaryWindow,
            ))
            .id();
        let game_cam = app
            .world_mut()
            .spawn((
                Camera::default(),
                RenderTarget::Window(WindowRef::Primary),
                GameFrameEffects,
            ))
            .id();
        (app, window, game_cam)
    }

    #[test]
    fn programmatic_resize_updates_all_targets_before_the_window_event() {
        let native = UVec2::new(1280, 720);
        let (mut app, window, game) = test_app(native, native, 2.0);
        app.add_message::<bevy::window::WindowCreated>()
            .add_message::<bevy::window::WindowResized>()
            .add_message::<bevy::window::WindowScaleFactorChanged>()
            .add_message::<AssetEvent<Image>>()
            .init_resource::<bevy::render::texture::ManualTextureViews>()
            .add_systems(
                PostUpdate,
                bevy::render::camera::camera_system.in_set(CameraUpdateSystems),
            );
        app.world_mut().entity_mut(game).insert(Camera3d::default());
        let ui = app.world_mut().spawn(Camera2d).id();
        app.update();

        // Mutating Window.resolution directly produces no resize message before the next camera update.
        for size in [UVec2::new(1280, 960), UVec2::new(1300, 740), native] {
            app.world_mut()
                .get_mut::<Window>(window)
                .unwrap()
                .resolution
                .set_physical_resolution(size.x, size.y);
            app.update();
            let world = app.world();
            let extent = |id| world.get::<Camera>(id).unwrap().physical_target_size();
            assert_eq!(extent(ui), Some(size));
            let state = world.resource::<ScaledPresentState>();
            if size == native {
                assert!(state.camera.is_none());
                assert_eq!(extent(game), Some(native));
            } else {
                assert_eq!(extent(state.camera.unwrap()), Some(size));
                assert_eq!(extent(game), Some(state.image.as_ref().unwrap().0));
            }
        }
    }

    #[test]
    fn hdr_uses_float_through_present_and_returns_to_sdr_at_reference_white() {
        let size = UVec2::new(1280, 720);
        let (mut app, _, game) = test_app(UVec2::new(960, 540), size, 1.0);
        app.insert_resource(crate::render::hdr_output::tests::hdr_state(2.0, 80.0));
        app.update();
        let state = app.world().resource::<ScaledPresentState>();
        let present = state.camera.unwrap();
        let image = &state.image.as_ref().unwrap().1;
        assert_eq!(
            app.world()
                .resource::<Assets<Image>>()
                .get(image)
                .unwrap()
                .texture_descriptor
                .format,
            TextureFormat::Rgba16Float
        );
        assert!(app.world().get::<bevy::camera::Hdr>(present).is_some());
        assert_eq!(
            app.world().get::<bevy::render::view::Tonemapping>(present),
            Some(&bevy::render::view::Tonemapping::None)
        );
        app.insert_resource(HdrOutputState::default());
        app.update();
        assert!(app.world().get::<bevy::camera::Hdr>(present).is_none());
        let RenderTarget::Image(target) = app.world().get::<RenderTarget>(game).unwrap() else {
            panic!()
        };
        assert_eq!(
            app.world()
                .resource::<Assets<Image>>()
                .get(&target.handle)
                .unwrap()
                .texture_descriptor
                .format,
            TextureFormat::Rgba8UnormSrgb
        );
        app.world_mut().resource_mut::<RenderResolution>().set_selected(size);
        app.update();
        assert!(matches!(
            app.world().get::<RenderTarget>(game),
            Some(RenderTarget::Window(WindowRef::Primary))
        ));
    }

    #[test]
    fn sync_scales_down_on_retina_maximize_and_restores_native_for_4k_selection() {
        let (mut app, window_entity, game_cam) = test_app(UVec2::new(1920, 1080), UVec2::new(1920, 1080), 2.0);

        // 1. Window matches selected 1920x1080 -> native 1:1 with zero offscreen target or present camera.
        app.update();
        assert!(matches!(
            app.world().get::<RenderTarget>(game_cam),
            Some(RenderTarget::Window(WindowRef::Primary))
        ));
        assert_eq!(app.world().get::<Camera>(game_cam).unwrap().order, 0);
        assert!(app.world().resource::<ScaledPresentState>().camera.is_none());

        // 2. Maximize window onto 3456x2234 MacBook Retina while 1920x1080 remains selected -> HD-class 1792x1158.
        app.world_mut()
            .get_mut::<Window>(window_entity)
            .unwrap()
            .resolution
            .set_physical_resolution(3456, 2234);
        app.update();

        let target = app.world().get::<RenderTarget>(game_cam).unwrap();
        let RenderTarget::Image(img_target) = target else {
            panic!("expected offscreen Image render target when maximized past HD class");
        };
        let img = app.world().resource::<Assets<Image>>().get(&img_target.handle).unwrap();
        assert_eq!(img.texture_descriptor.size.width, 1792);
        assert_eq!(img.texture_descriptor.size.height, 1158);
        assert_eq!(app.world().get::<Camera>(game_cam).unwrap().order, -1);
        let logical_w = app.world().get::<Window>(window_entity).unwrap().width();
        assert!((1792.0 / img_target.scale_factor - logical_w).abs() < 0.01);

        let present_cam = app.world().resource::<ScaledPresentState>().camera.unwrap();
        assert_eq!(app.world().get::<Camera>(present_cam).unwrap().order, 0);
        assert_eq!(*app.world().get::<Msaa>(present_cam).unwrap(), Msaa::Off);
        assert!(app.world().resource::<ScaledPresentState>().node.is_some());

        // 3. Player selects 4K (3840x2160) -> returns to native 1:1 on the 3456x2234 Retina display and frees target.
        app.world_mut()
            .resource_mut::<RenderResolution>()
            .set_selected(UVec2::new(3840, 2160));
        app.update();

        assert!(matches!(
            app.world().get::<RenderTarget>(game_cam),
            Some(RenderTarget::Window(WindowRef::Primary))
        ));
        assert_eq!(app.world().get::<Camera>(game_cam).unwrap().order, 0);
        assert!(app.world().resource::<ScaledPresentState>().camera.is_none());
        assert!(app.world().resource::<ScaledPresentState>().node.is_none());
        assert_eq!(app.world().resource::<Assets<Image>>().len(), 0);
    }
}
