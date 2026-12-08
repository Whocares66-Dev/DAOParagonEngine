use super::dress::{Pair, Parts, dress};
use super::target::{FigureTarget, SIZE};
use crate::render::frame_space::{as_stored, vanilla_gamma_enabled};
use crate::render::material::character::DaoCharacter;
use crate::ui::gui::SharedTree;
use crate::ui::portrait::{Rig, aim, copy_of, figure_camera, figure_meshes, gamma_target, light, stand_in_light};
use bevy::camera::Hdr;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::portrait::{FAR, FOV, NEAR, Pose, framing};
use paragon_data::tables::Tables;

/// The render layer of the copy (the portraits' is 1).
const LAYER: usize = 2;
/// The camera's pitch in degrees (`s_pitchDegrees` 0x00C0FD80): it looks down.
const PITCH_DEGREES: f32 = -10.0;
/// The appearance type with its own subject height (the compare with 0xE at 0x007B3B28).
const TYPE_E: i32 = 0xE;
/// The tag `UpdateCamera` compares the creature's with (`gen00fl_shale`).
const SHALE_TAG: &str = "gen00fl_shale";

/// What the view has made: the camera, its light, the node, and the copy with what it was made from.
#[derive(Resource, Default)]
pub(super) struct View {
    made: Option<Made>,
    clone: Option<Copied>,
    /// The page whose paperdoll is up: another page shown is a paperdoll made anew.
    page: Option<Screen>,
}

struct Made {
    camera: Entity,
    light: Entity,
}

struct Copied {
    member: u32,
    source: Entity,
    /// The figure's meshes when it was copied: another count is a figure built again.
    meshes: usize,
    entity: Entity,
    dressed: bool,
    aimed: bool,
    materials: Vec<Handle<DaoCharacter>>,
}

/// What the view reads of the figures (a system takes sixteen parameters).
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Figures<'w, 's> {
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    named: Query<'w, 's, (&'static Name, &'static GlobalTransform)>,
    transforms: Query<'w, 's, &'static GlobalTransform>,
    meshes: Query<'w, 's, (), With<Mesh3d>>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
    skins: Query<'w, 's, &'static SkinnedMesh>,
    models: crate::creature::figure::Figured<'w, 's, &'static crate::creature::model_lod::ModelLods>,
    locals: Query<'w, 's, &'static mut Transform, Without<Rig>>,
    rigs: Query<'w, 's, &'static mut Transform, With<Rig>>,
    rig: Option<Res<'w, crate::ui::portrait::PortraitRig>>,
    install: Res<'w, crate::world::level::Install>,
}

/// The page with a paperdoll up and the member it shows; the page's `OnShow` (the inventory's 0x00731280, the record's
/// 0x0073C1D0) makes its paperdoll anew (0x007BFE10) as the page comes up, drawing the world's random numbers. The
/// figure is [`paperdoll`]'s.
pub(super) fn show_page(
    tree: Res<SharedTree>,
    mut view: ResMut<View>,
    mut stage: ResMut<crate::ui::stage::Stage>,
    mut random: ResMut<paragon_core::random::Randoms>,
) -> (Option<Screen>, Option<u32>) {
    let (screen, member) = {
        let tree = tree.lock();
        let page =
            tree.front_end == 2 && matches!(tree.full_screens.base(), Screen::Inventory | Screen::CharacterRecord);
        (
            page.then_some(tree.full_screens.base()),
            tree.members.get(tree.selected).map(|m| m.id).filter(|_| page),
        )
    };
    if view.page != screen {
        view.page = screen;
        if screen.is_some() {
            stage.construct(|| random.crt_rand());
        }
    }
    (screen, member)
}

pub(super) fn paperdoll(
    In((screen, member)): In<(Option<Screen>, Option<u32>)>,
    mut commands: Commands,
    mut view: ResMut<View>,
    mut images: ResMut<Assets<Image>>,
    mut characters: ResMut<Assets<DaoCharacter>>,
    target: Res<FigureTarget>,
    stage: Res<crate::ui::stage::Stage>,
    rules: crate::scripting::rules::Rules,
    figures: Figures,
) {
    let page = screen.is_some();
    if !page {
        // No page with a paperdoll up: nothing is kept (the record's Close 0x0073BF30 deletes its paperdoll and its
        // show 0x0073C1D0 makes it anew; `UpdatePaperdoll` 0x0073BF60, the per-frame `GUIPaperdoll::Update`, is this
        // system's frame).
        if view.made.is_some() || view.clone.is_some() {
            target.set_figure(None);
            if let Some(made) = view.made.take() {
                for e in [made.camera, made.light] {
                    commands.entity(e).despawn();
                }
            }
            if let Some(c) = view.clone.take() {
                commands.entity(c.entity).despawn();
            }
        }
        return;
    }
    let Figures {
        objects,
        children,
        named,
        transforms,
        meshes,
        materials,
        standards,
        skins,
        models,
        locals,
        mut rigs,
        rig,
        install,
    } = figures;
    // The camera and its light, made once; the camera's image is copied into the movies' texture (`copy_figure`).
    if view.made.is_none() {
        let handle = gamma_target(&mut images, SIZE.0, SIZE.1);
        target.set_figure(Some(handle.id()));
        let camera = commands
            .spawn((
                figure_camera(&handle, FOV, NEAR, FAR),
                Camera {
                    order: -3,
                    clear_color: as_stored(Color::BLACK).into(),
                    ..default()
                },
                Transform::default(),
                RenderLayers::layer(LAYER),
                Rig,
            ))
            .insert_if(Hdr, || !vanilla_gamma_enabled())
            .id();
        let light_entity = commands.spawn((stand_in_light(LAYER), Transform::default(), Rig)).id();
        view.made = Some(Made {
            camera,
            light: light_entity,
        });
    }
    let view = &mut *view;
    let made = view.made.as_ref().expect("made above");
    // The figure of the member, and whether it is built (every mesh has its material). With no member selected (nobody
    // controlled) or no figure, the window is the camera's clear, not the green of the movie's picture (inferred: the
    // engine's paperdoll target with nothing in it was not read).
    let Some((member, root)) = member.and_then(|m| objects.entity(m).map(|e| (m, e))) else {
        if let Some(c) = view.clone.take() {
            commands.entity(c.entity).despawn();
        }
        return;
    };
    let (mesh_count, settled) = figure_meshes(root, &children, &meshes, &materials, &standards);
    let stale = view
        .clone
        .as_ref()
        .is_none_or(|c| c.member != member || c.source != root || c.meshes != mesh_count);
    if stale && settled {
        if let Some(c) = view.clone.take() {
            commands.entity(c.entity).despawn();
        }
        let entity = copy_of(&mut commands, root, &locals);
        commands.entity(entity).insert(RenderLayers::layer(LAYER));
        view.clone = Some(Copied {
            member,
            source: root,
            meshes: mesh_count,
            entity,
            dressed: false,
            aimed: false,
            materials: Vec::new(),
        });
        info!("paperdoll: copy of {member}'s figure, {mesh_count} meshes");
        return;
    }
    let Some(copy) = view.clone.as_mut() else { return };
    // Its bones need a frame to exist before they are dressed.
    if !copy.dressed {
        if children.iter_descendants(copy.entity).count() < children.iter_descendants(root).count() {
            return;
        }
        copy.dressed = true;
        info!("paperdoll: copy dressed");
        let parts = Parts {
            children: &children,
            skins: &skins,
            meshes: &meshes,
            materials: &materials,
            models: &models,
        };
        let pair = Pair {
            root,
            copy: copy.entity,
            layer: LAYER,
        };
        (_, copy.materials) = dress(&mut commands, &parts, &mut characters, &pair, |material| material);
        return;
    }
    // The camera in front of the figure, looking at the middle of its height; the figure's turn (the constructor's 30
    // degrees, 0x007BFE10, then the buttons' and the drag's) is taken as the camera's about it.
    let pose = Pose {
        pitch: 0.0,
        rotation: stage.yaw(),
        distance: 0.0,
        z: 0.0,
        x: 0.0,
        light: Pose::DEFAULT.light,
        expression: 0.0,
        tint: 1,
    };
    let Some(rig) = rig.as_deref() else { return };
    let Some(a) = aim(copy.entity, &pose, rig, &children, &named, &transforms) else {
        if !copy.aimed {
            debug!("paperdoll: no head to aim at yet");
        }
        return;
    };
    let origin = transforms
        .get(copy.entity)
        .map_or(Vec3::ZERO, GlobalTransform::translation);
    let who = rules.get(member);
    let gender = paragon_core::world::creature::appearance::gender(rules.creature(member));
    let appearance = rules.model_state(member).map_or(0, |m| m.appearance);
    // The height the member's appearance keeps (core's `appearance::height`: what its sizing stored); a member never
    // sized reads its row's at its gender.
    let stored = rules.creature(member).and_then(|c| c.appearance_height);
    let apr_height = stored.unwrap_or_else(|| {
        paragon_core::world::area::height_from_apr_base(
            |column| {
                install
                    .0
                    .table_number("apr_base.gda", appearance, column)
                    .ok()
                    .map(|h| h as f32)
            },
            gender,
        )
    });
    let shale = who.is_some_and(|o| o.tag.eq_ignore_ascii_case(SHALE_TAG));
    let framing = framing(apr_height, shale, appearance == TYPE_E);
    // The look point is half the subject up from the feet (`s_cameraHeightOffset` 0x00C38AF0 is 0 in the file); the
    // camera is `distance` back from it along the look, which points down `PITCH_DEGREES` from the figure's front.
    let centre = origin + a.up * (framing.half + framing.offset);
    let back = a.direction * PITCH_DEGREES.to_radians().cos() - a.up * PITCH_DEGREES.to_radians().sin();
    let place = centre + back * framing.distance;
    if !copy.aimed {
        copy.aimed = true;
        info!("paperdoll: camera at {place:?} on {centre:?}, {framing:?}");
    }
    let camera_transform = Transform::from_translation(place).looking_at(centre, a.up);
    if let Ok(mut t) = rigs.get_mut(made.camera)
        && *t != camera_transform
    {
        *t = camera_transform;
    }
    let light_transform = Transform::from_translation(centre + a.direction * 2.0 + a.up).looking_at(centre, a.up);
    if let Ok(mut t) = rigs.get_mut(made.light)
        && *t != light_transform
    {
        *t = light_transform;
    }
    for handle in &copy.materials {
        if let Some(mut material) = characters.get_mut(handle) {
            light(&mut material.params, &a.lights);
        }
    }
}
