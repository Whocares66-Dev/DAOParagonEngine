use super::dress::{Pair, Parts, dress};
use super::target::{FigureTarget, SIZE};
use crate::render::material::character::DaoCharacter;
use crate::render::vfx::playing::VisualEffect;
use crate::ui::gui::SharedTree;
use crate::ui::portrait::{
    ClonedFrom, DisplayScale, Rig, aim, collect_bones, copy_of, figure_camera, figure_meshes, gamma_target, light,
    pose_sitter, reset_to_rest, scaled_figure_size, stand_in_light,
};
use crate::world::level::creature_spawn::ClipTree;
use bevy::camera::Hdr;
use bevy::camera::visibility::RenderLayers;
use bevy::mesh::skinning::SkinnedMesh;
use bevy::prelude::*;
use paragon_assets::Clip;
use paragon_core::game::combat::CreatureData;
use paragon_core::gui::full_screen::Screen;
use paragon_core::gui::portrait::{FAR, FOV, NEAR, Pose, framing};
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;
use std::collections::HashMap;
use std::sync::Arc;

/// The render layer of the copy (the portraits' is 1).
pub(super) const LAYER: usize = 2;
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
    size: (u32, u32),
}

pub(super) struct Copied {
    pub(super) member: u32,
    source: Entity,
    /// The figure's mesh entities when it was copied: a different list detects any rebuild even when mesh count matches.
    mesh_entities: Vec<Entity>,
    pub(super) entity: Entity,
    dressed: bool,
    aimed: bool,
    materials: Vec<Handle<DaoCharacter>>,
    /// Lowercased bone/node name → cloned entity, used to reset and animate the standard standing pose.
    bones: HashMap<String, Entity>,
    /// Skeleton rest pose copied from the source figure so unkeyed bones never keep an in-world pose.
    rest: Option<crate::world::level::creature_spawn::ClipRest>,
    /// Standard standing idle clip (`PAUSE_ROW`, `anim_base` row 1), played on the real clock.
    idle_clip: Option<Arc<Clip>>,
    idle_time: f32,
    /// Last rig lights applied to `materials`, to avoid dirtying `Assets<DaoCharacter>` every frame.
    lit: Option<[(Vec3, f32, Vec3); 3]>,
    /// Last gore threshold applied to the copy's character meshes.
    gore: Option<f32>,
    /// The effect rows the copy wears (its `PaperEffects`); none before `vfx::wear_paperdoll_effects` gave it any.
    pub(super) effect_rows: Option<Vec<i64>>,
}

impl View {
    pub(super) fn active_copy_mut(&mut self) -> Option<&mut Copied> {
        self.clone.as_mut().filter(|c| c.dressed)
    }

    /// A view whose copy of `member`'s figure is `entity`, dressed and wearing no effect rows yet, as [`paperdoll`]
    /// leaves one the frame its bones exist.
    #[cfg(test)]
    pub(super) fn with_dressed_copy(member: u32, entity: Entity) -> Self {
        Self {
            clone: Some(Copied {
                member,
                source: Entity::PLACEHOLDER,
                mesh_entities: Vec::new(),
                entity,
                dressed: true,
                aimed: false,
                materials: Vec::new(),
                bones: HashMap::new(),
                rest: None,
                idle_clip: None,
                idle_time: 0.0,
                lit: None,
                gore: None,
                effect_rows: None,
            }),
            ..Self::default()
        }
    }
}

/// The copy goes, and the effects playing on it with it.
fn despawn_copy(commands: &mut Commands, copy: Copied, playing: &Query<(Entity, &VisualEffect)>) {
    super::vfx::end_effects_on(commands, copy.entity, playing);
    commands.entity(copy.entity).despawn();
}

/// What the view reads of the figures (a system takes sixteen parameters).
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Figures<'w, 's> {
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    cloned_from: Query<'w, 's, &'static ClonedFrom>,
    named: Query<'w, 's, (&'static Name, &'static GlobalTransform)>,
    bone_nodes: Query<'w, 's, (&'static Name, Has<bevy::animation::AnimationTargetId>)>,
    transforms: Query<'w, 's, &'static GlobalTransform>,
    meshes: Query<'w, 's, (), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    path_materials: Query<'w, 's, &'static crate::render::render_path::PathMaterials>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
    skins: Query<'w, 's, &'static SkinnedMesh>,
    model_lods: crate::creature::figure::Figured<'w, 's, &'static crate::creature::model_lod::ModelLods>,
    rests: Query<'w, 's, &'static crate::world::level::creature_spawn::ClipRest>,
    clip_trees: Query<'w, 's, &'static ClipTree>,
    effects: Query<'w, 's, (Entity, &'static VisualEffect)>,
    locals: Query<'w, 's, &'static mut Transform, Without<Rig>>,
    rigs: Query<'w, 's, &'static mut Transform, With<Rig>>,
    rig: Option<Res<'w, crate::ui::portrait::PortraitRig>>,
    defaults: Option<Res<'w, crate::render::material::DefaultTextures>>,
    real_time: Option<Res<'w, Time<Real>>>,
    interface: Option<Res<'w, paragon_core::gui::Interface>>,
    install: Res<'w, crate::world::level::Install>,
    display_scale: DisplayScale<'w, 's>,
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
        let base = tree.full_screens.base();
        // `GUIInventory::OnShow` (0x00731280) skips creating the paperdoll when showing a container loot pane, and
        // both Inventory and CharacterRecord follow `GUI.SelectedChar` (`screens_creature`) including summons/outsiders.
        let page = tree.front_end == 2
            && (base == Screen::CharacterRecord || (base == Screen::Inventory && tree.container.is_none()));
        (page.then_some(base), tree.screens_creature().filter(|_| page))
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
    table: Res<Objects>,
    kinds: Query<&Object>,
    models: Query<&ModelState>,
    creatures: Query<&CreatureData>,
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
                despawn_copy(&mut commands, c, &figures.effects);
            }
        }
        return;
    }
    let Figures {
        objects,
        children,
        cloned_from,
        named,
        bone_nodes,
        transforms,
        meshes,
        materials,
        path_materials,
        standards,
        skins,
        model_lods,
        rests,
        clip_trees,
        effects,
        mut locals,
        mut rigs,
        rig,
        defaults,
        real_time,
        interface,
        install,
        display_scale,
    } = figures;
    // Match the bound movie texture's physical pixel size (or scale vanilla 270×459 by the current UI scale factor).
    let desired = target
        .bound_size()
        .unwrap_or_else(|| scaled_figure_size(SIZE, display_scale.factor()));
    // The camera and its light, made once; the camera's image is copied into the movies' texture (`copy_figure`).
    if let Some(made) = view.made.as_mut() {
        if made.size != desired {
            let handle = gamma_target(&mut images, desired.0, desired.1);
            target.set_figure(Some(handle.id()));
            commands
                .entity(made.camera)
                .insert(bevy::camera::RenderTarget::Image(handle.into()));
            made.size = desired;
        }
    } else {
        let handle = gamma_target(&mut images, desired.0, desired.1);
        target.set_figure(Some(handle.id()));
        let camera = commands
            .spawn((
                figure_camera(&handle, FOV, NEAR, FAR),
                Camera {
                    order: -3,
                    clear_color: Color::BLACK.into(),
                    ..default()
                },
                Hdr,
                Transform::default(),
                RenderLayers::layer(LAYER),
                Rig,
            ))
            .id();
        let light_entity = commands.spawn((stand_in_light(LAYER), Transform::default(), Rig)).id();
        view.made = Some(Made {
            camera,
            light: light_entity,
            size: desired,
        });
    }
    let view = &mut *view;
    let made = view.made.as_ref().expect("made above");
    // The figure of the member, and whether it is built (every mesh has its material). With no member selected (nobody
    // controlled) or no figure, the window is the camera's clear, not the green of the movie's picture (inferred: the
    // engine's paperdoll target with nothing in it was not read).
    let Some((member, root)) = member.and_then(|m| objects.entity(m).map(|e| (m, e))) else {
        if let Some(c) = view.clone.take() {
            despawn_copy(&mut commands, c, &effects);
        }
        return;
    };
    if view.clone.as_ref().is_some_and(|c| c.member != member)
        && let Some(c) = view.clone.take()
    {
        despawn_copy(&mut commands, c, &effects);
    }
    let (mesh_count, settled) = figure_meshes(root, &children, &meshes, &materials, &standards);
    let mesh_entities: Vec<Entity> = children
        .iter_descendants(root)
        .filter(|&e| meshes.contains(e))
        .collect();
    let stale = view
        .clone
        .as_ref()
        .is_none_or(|c| c.member != member || c.source != root || c.mesh_entities != mesh_entities);
    if stale && settled {
        if let Some(c) = view.clone.take() {
            despawn_copy(&mut commands, c, &effects);
        }
        let entity = copy_of(&mut commands, root, &locals);
        commands.entity(entity).insert(RenderLayers::layer(LAYER));
        view.clone = Some(Copied {
            member,
            source: root,
            mesh_entities,
            entity,
            dressed: false,
            aimed: false,
            materials: Vec::new(),
            bones: HashMap::new(),
            rest: None,
            idle_clip: None,
            idle_time: 0.0,
            lit: None,
            gore: None,
            effect_rows: None,
        });
        info!("paperdoll: copy of {member}'s figure, {mesh_count} meshes");
        return;
    }
    let Some(copy) = view.clone.as_mut() else { return };
    let entity = table.entity(member);
    let model = entity.and_then(|e| models.get(e).ok());
    let creature = entity.and_then(|e| creatures.get(e).ok());
    // Its bones need a frame to exist before they are dressed.
    if !copy.dressed {
        let Ok(cloned) = cloned_from.get(copy.entity) else {
            return;
        };
        copy.dressed = true;
        info!("paperdoll: copy dressed");
        let parts = Parts {
            children: &children,
            skins: &skins,
            meshes: &meshes,
            materials: &materials,
            path_materials: &path_materials,
            models: &model_lods,
            default_white: defaults.as_deref().map(|d| &d.white),
        };
        let pair = Pair {
            root,
            copy: copy.entity,
            layer: LAYER,
        };
        copy.materials = dress(&mut commands, &parts, &mut characters, &pair, &cloned.0, |material| {
            material
        });
        copy.bones = collect_bones(copy.entity, &children, &bone_nodes);
        copy.rest = rests.get(root).ok().cloned();
        let (appearance, gender) = clip_trees.get(root).ok().map_or_else(
            || {
                (
                    model.map_or(0, |m| m.appearance),
                    paragon_core::world::creature::appearance::gender(creature),
                )
            },
            |t| (t.appearance, t.gender),
        );
        // The copy is its figure's model again: the tree the figure is drawn by is the copy's, which is where the
        // start of the effects it wears reads its appearance (`start_paperdoll_effects`).
        commands.entity(copy.entity).insert(ClipTree { appearance, gender });
        copy.idle_clip = install
            .0
            .anim_clip(appearance, gender, crate::creature::clipset::PAUSE_ROW)
            .and_then(|file| paragon_data::animation_clips::read_clip(&install.0, &file).ok());
        // Clear any live in-world animation pose (mid-run, mid-swing, tilt) and pose the standard standing idle.
        reset_to_rest(copy.rest.as_ref(), &copy.bones, &mut locals);
        if let Some(clip) = &copy.idle_clip {
            pose_sitter(clip, 0.0, copy.rest.as_ref(), &copy.bones, &mut locals);
        }
        return;
    }
    if let Some(clip) = &copy.idle_clip {
        let dt = real_time.as_deref().map_or(0.0, Time::delta_secs);
        if clip.length > 0.0 {
            copy.idle_time = (copy.idle_time + dt) % clip.length;
        }
        pose_sitter(clip, copy.idle_time, copy.rest.as_ref(), &copy.bones, &mut locals);
    }
    // Mirror the creature's live gore level onto the paperdoll clone (`RefreshPaperCreature` / `ApplyGoreLevel`).
    let show_gore = interface.as_deref().is_none_or(|i| i.show_gore);
    let wanted_gore = paragon_core::world::creature::gore::threshold(show_gore, model.map_or(0.0, |m| m.gore));
    if copy.gore != Some(wanted_gore) {
        crate::creature::gore::set_model_gore_threshold(
            &mut commands,
            copy.entity,
            wanted_gore,
            &children,
            &path_materials,
        );
        copy.gore = Some(wanted_gore);
    }
    // The camera in front of the figure, looking at the middle of its height; the figure's turn (the constructor's 30
    // degrees, 0x007BFE10, then the buttons' and the drag's) is taken as the camera's about it.
    let pose = Pose {
        pitch: 0.0,
        rotation: stage.orientation.yaw(),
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
    let who = entity.and_then(|e| kinds.get(e).ok());
    let gender = paragon_core::world::creature::appearance::gender(creature);
    let appearance = model.map_or(0, |m| m.appearance);
    // The height the member's appearance keeps (core's `appearance::height`: what its sizing stored); a member never
    // sized reads its row's at its gender.
    let stored = creature.and_then(|c| c.appearance_height);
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
    if copy.lit != Some(a.lights) {
        copy.lit = Some(a.lights);
        for handle in &copy.materials {
            if let Some(mut material) = characters.get_mut(handle) {
                light(&mut material.params, &a.lights);
            }
        }
    }
}
