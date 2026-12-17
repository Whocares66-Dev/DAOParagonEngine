use super::dress::{Pair, Parts, dress};
use crate::render::material::character::DaoCharacter;
use crate::ui::portrait::{Rig, copy_of, figure_camera, figure_meshes, gamma_target, light, stand_in_light, unpadded};
use crate::vector::ToGlam;
use bevy::asset::RenderAssetUsages;
use bevy::camera::Hdr;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use bevy::render::gpu_readback::{ReadbackComplete, ReadbackOnce};
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use paragon_core::app::screenshot::{Queue, Request, Save};
use paragon_core::gui::paperdoll::{
    CHAR_GEN_SCREENSHOT_CLEAR_COLOR, CHAR_GEN_SCREENSHOT_KEEPS_ALPHA, CHAR_GEN_SCREENSHOT_SIZE,
};
use paragon_core::gui::portrait::{FAR, NEAR};

/// The render layer of the chargen screenshot's copy (the portraits' is 1, the book's paperdoll's 2).
const SCREENSHOT_LAYER: usize = 3;
/// Where the screenshot paperdoll's scene is, in the game's axes: the exe's is a scene of its own with the figure at
/// its origin; here it is a place far aside of any level, where nothing else is drawn on its layer.
const SCREENSHOT_SCENE: Vec3 = Vec3::new(3000.0, 0.0, 0.0);

/// The chargen screenshot (`GUIPaperdoll::UpdateCharGenScreenshot` 0x007C0190, core's
/// [`paragon_core::gui::paperdoll::Paperdoll::update_char_gen_screenshot`]): what the app keeps for the screenshot
/// paperdoll core holds (`Stage`'s `screenshot`).
#[derive(Resource, Default)]
pub(crate) struct CharGenScreenshot {
    /// The count of the screenshot targets named (`s_screenshotIndex` 0x00C38BE4, the function's own static).
    index: u32,
    made: Option<ScreenshotMade>,
    /// The paper creature's figure the picture was last taken of: its creature, its model's first mesh, and the count
    /// of its meshes where it has no model (as the portraits' studio knows a figure made again).
    figure: Option<(Entity, Option<Entity>, usize)>,
    copy: Option<ScreenshotCopy>,
}

/// The screenshot paperdoll's renderer: its camera, the light for the materials Bevy lights, and its target.
struct ScreenshotMade {
    camera: Entity,
    light: Entity,
    image: Handle<Image>,
}

/// The screenshot paperdoll's paper creature: a copy of the first paperdoll's figure.
struct ScreenshotCopy {
    source: Entity,
    entity: Entity,
    dressed: bool,
    materials: Vec<Handle<DaoCharacter>>,
    /// The frames it has been drawn, and those in a row with no pipeline waiting (`portrait::drawn`).
    frames: u32,
    quiet: u32,
}

impl CharGenScreenshot {
    #[cfg(feature = "remote")]
    pub(crate) fn drawn_for(&self, source: Entity) -> bool {
        self.copy
            .as_ref()
            .is_some_and(|copy| copy.source == source && crate::ui::portrait::drawn(copy.frames, copy.quiet))
    }

    /// The chargen renderer flushes its single request immediately. Its target is a padded RGBA texture,
    /// so the surface write needs a raw GPU readback rather than another camera draw.
    pub(crate) fn save(&self, commands: &mut Commands, request: Request) -> bool {
        let mut queue = Queue::default();
        queue.queue_screenshot(request);
        let image = self.made.as_ref().map(|made| &made.image);
        for save in queue.save_queued_screenshots(image) {
            // A missing paperdoll cannot substitute a screenshot of the game window.
            let Save::Surface(surface, request) = save else {
                return false;
            };
            commands.spawn(ReadbackOnce::texture(surface)).observe(
                move |event: On<ReadbackComplete>, mut commands: Commands| {
                    write_surface(&event.data, &request.path);
                    commands.entity(event.entity).try_despawn();
                },
            );
        }
        true
    }
}

/// What [`char_gen_screenshot`] reads of the figures.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct ScreenshotFigures<'w, 's> {
    children: Query<'w, 's, &'static Children>,
    cloned_from: Query<'w, 's, &'static crate::ui::portrait::ClonedFrom>,
    transforms: Query<'w, 's, &'static GlobalTransform>,
    meshes: Query<'w, 's, (), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    path_materials: Query<'w, 's, &'static crate::render::render_path::PathMaterials>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
    skins: Query<'w, 's, &'static SkinnedMesh>,
    models: crate::creature::figure::Figured<'w, 's, &'static crate::creature::model_lod::ModelLods>,
    locals: Query<'w, 's, &'static mut Transform, Without<Rig>>,
    rig: Option<Res<'w, crate::ui::portrait::PortraitRig>>,
    defaults: Option<Res<'w, crate::render::material::DefaultTextures>>,
}

/// The screenshot's target, read back, written as the picture its path's extension names (a JPG: no alpha, so the
/// transparent clear is black). The bytes are the game's gamma values as stored.
fn write_surface(padded: &[u8], path: &std::path::Path) {
    let (width, height) = CHAR_GEN_SCREENSHOT_SIZE;
    let rgba = unpadded(padded, width, height);
    if rgba.len() != width as usize * 4 * height as usize {
        warn!(
            "chargen screenshot: {} bytes read for {width} by {height}",
            padded.len()
        );
        return;
    }
    let image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::MAIN_WORLD,
    );
    let written = image
        .try_into_dynamic()
        .map_err(|e| format!("{e:?}"))
        .and_then(|picture| picture.to_rgb8().save(path).map_err(|e| e.to_string()));
    match written {
        Ok(()) => info!("chargen screenshot: {}", path.display()),
        Err(e) => warn!("chargen screenshot: {}: {e}", path.display()),
    }
}

/// Render the screenshot paperdoll returned by core (0x007C0190). Its callers are the first
/// appearance scene (0x00739D20) and the two commands that make the paper creature's figure and make it again
/// (`CommandCreateCreature::Execute` 0x007C0BF0, `CommandApplyMorph::Execute` 0x007C1390): here it runs once each
/// figure the stage makes is drawn. Core makes the screenshot paperdoll and puts its draw flag up; the app then
/// - makes the paperdoll's renderer the first time: a target of [`CHAR_GEN_SCREENSHOT_SIZE`] cleared to
///   [`CHAR_GEN_SCREENSHOT_CLEAR_COLOR`] and the scene's camera where `UpdateCamera` puts it;
/// - makes its paper creature again (`SetCreature` 0x007BC110): a copy of the stage's figure as it is drawn, at the
///   scene's origin in the second paperdoll's turn, at the clone's level of detail, its weapons shown (the creature
///   made anew comes with them shown, whatever the stage's camera has hidden), lit by the paperdoll's rig at the
///   scene's origin, in materials that keep the target's alpha ([`CHAR_GEN_SCREENSHOT_KEEPS_ALPHA`]);
/// - draws the scene while its draw flag is up and takes the flag down once it has been drawn (`RenderScene`
///   0x00527E10). The exe draws it at that frame's end; Bevy needs the frames the copy and its pipelines take
///   (`portrait::drawn`), and the camera draws those.
///
/// A paperdoll made anew holds no screenshot paperdoll: what was made for the last one goes.
///
/// Departure: the copy stands as the stage's figure stood when it was copied, where the exe's new creature starts its
/// pause (animation 1 from its first frame, 0x007BC565).
pub(crate) fn char_gen_screenshot(
    mut commands: Commands,
    mut stage: ResMut<crate::ui::stage::Stage>,
    mut screenshot: ResMut<CharGenScreenshot>,
    mut images: ResMut<Assets<Image>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    papers: Query<Entity, With<crate::world::level::figures::Paperdoll>>,
    weapons: Query<(
        &crate::world::level::creature_spawn::Weapons,
        &crate::creature::figure::FigureOf,
    )>,
    mut cameras: Query<&mut Camera>,
    (compiling, pending_assets): (
        Option<Res<crate::ui::portrait::Compiling>>,
        Option<Res<crate::world::level::pending::PendingAssets>>,
    ),
    mut random: ResMut<paragon_core::random::Randoms>,
    figures: ScreenshotFigures,
) {
    let ScreenshotFigures {
        children,
        cloned_from,
        transforms,
        meshes,
        materials,
        path_materials,
        standards,
        skins,
        models,
        locals,
        rig,
        defaults,
    } = figures;
    if stage.screenshot.is_none()
        && (screenshot.figure.is_some() || screenshot.made.is_some() || screenshot.copy.is_some())
    {
        let screenshot = &mut *screenshot;
        screenshot.figure = None;
        if let Some(made) = screenshot.made.take() {
            for e in [made.camera, made.light] {
                commands.entity(e).try_despawn();
            }
        }
        if let Some(copy) = screenshot.copy.take() {
            commands.entity(copy.entity).try_despawn();
        }
    }
    // The paper creature's figure, once it is drawn (every mesh has its material): one not yet photographed is.
    let drawn = papers.iter().next().and_then(|root| {
        let (mesh_count, settled) = figure_meshes(root, &children, &meshes, &materials, &standards);
        let model = models
            .of(root)
            .and_then(crate::creature::model_lod::ModelLods::first_mesh);
        settled.then_some((root, model, if model.is_some() { 0 } else { mesh_count }))
    });
    if let Some(figure) = drawn
        && screenshot.figure != Some(figure)
        && let Some(held) = stage.update_char_gen_screenshot(true, &mut screenshot.index, || random.crt_rand())
    {
        let doll = &held.doll;
        let screenshot = &mut *screenshot;
        screenshot.figure = Some(figure);
        let root = figure.0;
        if let Some(old) = screenshot.copy.take() {
            commands.entity(old.entity).try_despawn();
        }
        let entity = copy_of(&mut commands, root, &locals);
        let scale = locals.get(root).map_or(Vec3::ONE, |t| t.scale);
        commands.entity(entity).insert((
            Transform {
                translation: SCREENSHOT_SCENE + doll.position.glam(),
                rotation: doll.orientation.glam(),
                scale,
            },
            RenderLayers::layer(SCREENSHOT_LAYER),
        ));
        screenshot.copy = Some(ScreenshotCopy {
            source: root,
            entity,
            dressed: false,
            materials: Vec::new(),
            frames: 0,
            quiet: 0,
        });
        // The copy's entities are there from the next frame.
        return;
    }
    let Some(held) = stage.screenshot.as_ref() else {
        return;
    };
    let screenshot = &mut *screenshot;
    if screenshot.made.is_none() {
        let (width, height) = CHAR_GEN_SCREENSHOT_SIZE;
        // Read back when the picture is written.
        let handle = gamma_target(&mut images, width, height);
        let [red, green, blue, alpha] = CHAR_GEN_SCREENSHOT_CLEAR_COLOR;
        // The camera looks along its orientation's y axis, the game's z up (`UpdateCamera` hands the scene's camera
        // that orientation turned a quarter about x, 0x007B38A0's mode 0 end).
        let target = held.camera();
        let view = Transform::from_translation(crate::coords::to_bevy(SCREENSHOT_SCENE + target.place.glam()))
            .looking_to(crate::coords::to_bevy(target.orientation.y_axis().glam()), Vec3::Y);
        let camera = commands
            .spawn((
                Name::new(held.target.clone()),
                figure_camera(&handle, paragon_core::gui::paperdoll::FOV, NEAR, FAR),
                // A target `CreateRenderTarget` (0x00847330) makes is a plain texture: not multisampled.
                Msaa::Off,
                Camera {
                    order: -4,
                    // The scene is drawn only while its draw flag is up.
                    is_active: false,
                    clear_color: Color::srgba(red, green, blue, alpha).into(),
                    ..default()
                },
                Hdr,
                view,
                RenderLayers::layer(SCREENSHOT_LAYER),
            ))
            .id();
        let light_entity = commands.spawn((stand_in_light(SCREENSHOT_LAYER), view)).id();
        screenshot.made = Some(ScreenshotMade {
            camera,
            light: light_entity,
            image: handle,
        });
    }
    let mut draws = false;
    let mut drawn_once = false;
    if let Some(copy) = screenshot.copy.as_mut() {
        if transforms.get(copy.entity).is_err() {
            // The copy went with the level it stood under.
            screenshot.copy = None;
        } else if !copy.dressed {
            // Its bones need a frame to exist before they are dressed.
            if let Ok(cloned) = cloned_from.get(copy.entity) {
                copy.dressed = true;
                let parts = Parts {
                    children: &children,
                    skins: &skins,
                    meshes: &meshes,
                    materials: &materials,
                    path_materials: &path_materials,
                    models: &models,
                    default_white: defaults.as_deref().map(|d| &d.white),
                };
                let pair = Pair {
                    root: copy.source,
                    copy: copy.entity,
                    layer: SCREENSHOT_LAYER,
                };
                copy.materials = dress(
                    &mut commands,
                    &parts,
                    &mut characters,
                    &pair,
                    &cloned.0,
                    |mut material| {
                        material.state = material.state.apply_state(CHAR_GEN_SCREENSHOT_KEEPS_ALPHA);
                        material
                    },
                );
                for (wielded, figure) in &weapons {
                    if figure.0 != copy.source {
                        continue;
                    }
                    for weapon in &wielded.0 {
                        if let Some(&holder) = cloned.0.get(&weapon.holder) {
                            commands.entity(holder).insert(Visibility::Inherited);
                        }
                    }
                }
            }
        } else if held.is_active()
            && let Some(rig) = rig.as_deref()
        {
            // The paperdoll's rig is at its scene's origin (`Setup` 0x007BB890 adds it to the scene where it is made).
            let lights = rig
                .lights
                .map(|(colour, radius, at)| (crate::coords::to_bevy(SCREENSHOT_SCENE + at), radius, colour));
            for handle in &copy.materials {
                if let Some(mut material) = characters.get_mut(handle) {
                    light(&mut material.params, &lights);
                }
            }
            let assets_ready = pending_assets
                .as_deref()
                .is_none_or(crate::world::level::pending::PendingAssets::is_empty);
            if assets_ready {
                copy.frames += 1;
                copy.quiet = if compiling.as_ref().is_some_and(|c| c.waiting() == 0) {
                    copy.quiet + 1
                } else {
                    0
                };
            } else {
                copy.quiet = 0;
            }
            drawn_once = crate::ui::portrait::drawn(copy.frames, copy.quiet);
            draws = !drawn_once;
        }
    }
    if drawn_once && let Some(held) = stage.screenshot.as_mut() {
        held.clear_draw_flag();
        info!("chargen screenshot: {} drawn", held.target);
    }
    if let Some(made) = &screenshot.made
        && let Ok(mut camera) = cameras.get_mut(made.camera)
        && camera.is_active != draws
    {
        camera.is_active = draws;
    }
}
