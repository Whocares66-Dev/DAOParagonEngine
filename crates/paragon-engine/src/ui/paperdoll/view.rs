use super::dress::{Pair, Parts, dress};
use super::target::{FigureTarget, SIZE};
use crate::render::material::character::DaoCharacter;
use crate::render::vfx::playing::VisualEffect;
use crate::ui::gui::SharedTree;
use crate::ui::portrait::{
    ClonedFrom, DisplayScale, Rig, collect_bones, copy_of, figure_camera, figure_meshes, gamma_target, light,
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
use paragon_core::gui::portrait::{FAR, FOV, NEAR, framing};
use paragon_core::world::state::object::Object;
use paragon_core::world::state::object::model_state::ModelState;
use paragon_core::world::state::object_table::Objects;
use paragon_data::tables::Tables;
use std::collections::HashMap;
use std::sync::Arc;

/// The render layer of the copy (the portraits' is 1).
pub(super) const LAYER: usize = 2;
/// Origin of the book scene, in game coordinates, apart from the level and the other offscreen scenes.
const SCENE: Vec3 = Vec3::new(1000.0, 0.0, 0.0);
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

/// A cloned weapon holder tracked for paperdoll VFX (`ui::paperdoll::vfx`).
pub(super) struct ClonedWeapon {
    pub(super) slot: i32,
    pub(super) holder: Entity,
    pub(super) effect_rows: Option<Vec<i64>>,
}

pub(super) struct Copied {
    pub(super) member: u32,
    source: Entity,
    /// The figure's mesh entities when it was copied: a different list detects any rebuild even when mesh count matches.
    mesh_entities: Vec<Entity>,
    pub(super) entity: Entity,
    dressed: bool,
    aimed: bool,
    /// Lowercased bone/node name → cloned entity, used to reset and animate the standard standing pose.
    bones: HashMap<String, Entity>,
    /// Skeleton rest pose copied from the source figure so unkeyed bones never keep an in-world pose.
    rest: Option<crate::world::level::creature_spawn::ClipRest>,
    /// Standard standing idle clip (`PAUSE_ROW`, `anim_base` row 1), played on the real clock.
    idle_clip: Option<Arc<Clip>>,
    idle_time: f32,
    /// Last gore threshold applied to the copy's character meshes.
    gore: Option<f32>,
    /// Cached `(appearance, unscaled_depth, unscaled_width, race_c)` from `apr_base` and the root `.mmh` bounding box.
    bounds: Option<(i32, f32, f32, bool)>,
    /// The effect rows the copy wears (its `PaperEffects`); none before `vfx::wear_paperdoll_effects` gave it any.
    pub(super) effect_rows: Option<Vec<i64>>,
    /// Cloned weapon holders by appearance slot (3 main hand, 4 off hand) and the built-in effect rows each wears.
    pub(super) weapon_holders: Vec<ClonedWeapon>,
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
                bones: HashMap::new(),
                rest: None,
                idle_clip: None,
                idle_time: 0.0,
                gore: None,
                bounds: None,
                effect_rows: None,
                weapon_holders: Vec::new(),
            }),
            ..Self::default()
        }
    }
}

/// Unscaled `(depth, width)` of a whole-model creature's root `.mmh` bounding box and whether its `apr_base` row has
/// `ModelRace == "C"` (case-sensitive, matching `GUIPaperdollScene.cpp:1116` / `Core/ECString.cpp:159-164`).
/// Part-assembled (`P`) models return `(0.0, 0.0)` so humanoid framing stays unchanged.
fn appearance_box_and_race_c(install: &paragon_assets::Index, appearance: i32) -> (f32, f32, bool) {
    let table_text = |column: &str| {
        install
            .table_cell("apr_base.gda", appearance, column)
            .ok()
            .and_then(paragon_assets::Cell::into_text)
    };
    let race_c = table_text("ModelRace").is_some_and(|race| race == "C");
    let kind = paragon_core::animation::character::model_kind_of_row(appearance, || table_text("ModelType"));
    if kind == paragon_core::animation::character::MODEL_KIND_P {
        return (0.0, 0.0, race_c);
    }
    let Some(name) = table_text("ModelName")
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty())
    else {
        return (0.0, 0.0, race_c);
    };
    let lod0 = format!("{name}_0.mmh");
    let file = if install.has(&lod0) {
        lod0
    } else {
        format!("{name}.mmh")
    };
    let Some(model) = install
        .read(&file)
        .ok()
        .and_then(|bytes| paragon_assets::Model::parse(&bytes).ok())
    else {
        return (0.0, 0.0, race_c);
    };
    // Normalize homogeneous w as `ObjectBlueprint::Instantiate` (0x00568590) does.
    let corner = |[x, y, z, w]: [f32; 4]| {
        let w = if w == 0.0 { 1.0 } else { w };
        Vec3::new(x / w, y / w, z / w)
    };
    let [lo, hi] = model.bounding_box();
    let (lo, hi) = (corner(lo), corner(hi));
    let dx = hi.x - lo.x;
    let dy = hi.y - lo.y;
    (dy.abs(), dx.hypot(dy), race_c)
}

/// The copy goes, and the effects playing on it (and its cloned weapons) with it.
fn despawn_copy(commands: &mut Commands, copy: Copied, playing: &Query<(Entity, &VisualEffect)>) {
    super::vfx::end_effects_on(commands, copy.entity, playing);
    for weapon in &copy.weapon_holders {
        super::vfx::end_effects_on(commands, weapon.holder, playing);
    }
    commands.entity(copy.entity).despawn();
}

/// What the view reads of the figures (a system takes sixteen parameters).
#[derive(bevy::ecs::system::SystemParam)]
pub(super) struct Figures<'w, 's> {
    objects: crate::scripting::ObjectDrawings<'w, 's>,
    children: Query<'w, 's, &'static Children>,
    cloned_from: Query<'w, 's, &'static ClonedFrom>,
    bone_nodes: Query<'w, 's, (&'static Name, Has<bevy::animation::AnimationTargetId>)>,
    meshes: Query<'w, 's, (), (With<Mesh3d>, Without<crate::render::vfx::start::EffectVisualMesh>)>,
    hidden: Query<'w, 's, &'static crate::creature::model_lod::NodeHidden>,
    materials: Query<'w, 's, &'static MeshMaterial3d<DaoCharacter>>,
    path_materials: Query<'w, 's, &'static crate::render::render_path::PathMaterials>,
    standards: Query<'w, 's, (), With<MeshMaterial3d<StandardMaterial>>>,
    skins: Query<'w, 's, &'static SkinnedMesh>,
    model_lods: crate::creature::figure::Figured<'w, 's, &'static crate::creature::model_lod::ModelLods>,
    weapons: crate::creature::figure::Figured<'w, 's, &'static crate::world::level::creature_spawn::Weapons>,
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
        bone_nodes,
        meshes,
        hidden,
        materials,
        path_materials,
        standards,
        skins,
        model_lods,
        weapons,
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
    let view = &mut *view;
    if let Some(made) = view.made.as_mut() {
        if made.size != desired {
            let handle = gamma_target(&mut images, desired.0, desired.1);
            target.set_figure(Some(handle.id()));
            commands
                .entity(made.camera)
                .insert(bevy::camera::RenderTarget::Image(handle.into()));
            made.size = desired;
            if let Some(copy) = view.clone.as_mut() {
                copy.aimed = false;
            }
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
        // `CommandCreateCreature::Execute` (0x007C0BF0, called with `noPoseSync = false` from
        // `GUIPaperdoll::HandleMessage(EquipmentChangedMessage)` 0x007B8880 / `RefreshSourceCreature` 0x007B8870):
        // carry the existing paperdoll's idle clip time across an equip rebuild for the same member; member switches
        // and fresh opens reset to `0.0`.
        let idle_time = view
            .clone
            .as_ref()
            .filter(|c| c.member == member)
            .map_or(0.0, |c| c.idle_time);
        if let Some(c) = view.clone.take() {
            despawn_copy(&mut commands, c, &effects);
        }
        let entity = copy_of(&mut commands, root, LAYER, SCENE, stage.turn());
        view.clone = Some(Copied {
            member,
            source: root,
            mesh_entities,
            entity,
            dressed: false,
            aimed: false,
            bones: HashMap::new(),
            rest: None,
            idle_clip: None,
            idle_time,
            gore: None,
            bounds: None,
            effect_rows: None,
            weapon_holders: Vec::new(),
        });
        info!("paperdoll: copy of {member}'s figure, {mesh_count} meshes");
        return;
    }
    let Some(copy) = view.clone.as_mut() else { return };
    // RefreshPaperCreature (0x007B8600) turns the model itself. A bone's axes depend on the skeleton
    // and the current pose (the Mabari pelvis points backwards).
    if let Ok(mut t) = locals.get_mut(copy.entity)
        && t.rotation != stage.turn()
    {
        t.rotation = stage.turn();
    }
    let entity = table.entity(member);
    let model = entity.and_then(|e| models.get(e).ok());
    let creature = entity.and_then(|e| creatures.get(e).ok());
    // Its bones need a frame to exist before they are dressed.
    if !copy.dressed {
        let Ok(cloned) = cloned_from.get(copy.entity) else {
            return;
        };
        let Some(rig) = rig.as_deref() else { return };
        copy.dressed = true;
        info!("paperdoll: copy dressed");
        let parts = Parts {
            children: &children,
            skins: &skins,
            meshes: &meshes,
            hidden: &hidden,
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
        let lights = super::scene_lights(rig, SCENE);
        copy.weapon_holders = weapons.of(root).map_or_default(|list| {
            list.0
                .iter()
                .filter_map(|w| {
                    cloned.0.get(&w.holder).map(|&holder| ClonedWeapon {
                        slot: w.slot,
                        holder,
                        effect_rows: None,
                    })
                })
                .collect()
        });
        dress(
            &mut commands,
            &parts,
            &mut characters,
            &pair,
            &cloned.0,
            |mut material| {
                light(&mut material.params, &lights);
                material
            },
        );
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
        // Clear any live in-world animation pose (mid-run, mid-swing, tilt) and pose the standard standing idle at the
        // carried clip time (`CommandCreateCreature::Execute` 0x007C0BF0 -> `SetAnimationTimeById`).
        reset_to_rest(copy.rest.as_ref(), &copy.bones, &mut locals);
        if let Some(clip) = &copy.idle_clip {
            if clip.length > 0.0 {
                copy.idle_time %= clip.length;
            } else {
                copy.idle_time = 0.0;
            }
            pose_sitter(clip, copy.idle_time, copy.rest.as_ref(), &copy.bones, &mut locals);
        }
    } else if let Some(clip) = &copy.idle_clip {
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
    if copy.aimed {
        return;
    }
    copy.aimed = true;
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
    let (raw_depth, raw_width, race_c) = match copy.bounds {
        Some((cached, depth, width, race_c)) if cached == appearance => (depth, width, race_c),
        _ => {
            let (depth, width, race_c) = appearance_box_and_race_c(&install.0, appearance);
            copy.bounds = Some((appearance, depth, width, race_c));
            (depth, width, race_c)
        }
    };
    let scale = locals.get(copy.entity).map_or(1.0, |t| t.scale.x);
    let aspect = made.size.0 as f32 / made.size.1 as f32;
    let framing = framing(
        apr_height,
        shale,
        appearance == TYPE_E,
        raw_depth * scale,
        raw_width * scale,
        race_c,
        aspect,
    );
    // The look point is half the subject up from the feet (`s_cameraHeightOffset` 0x00C38AF0 is 0 in the file); the
    // camera is `distance` back from it along the look, which points down `PITCH_DEGREES` from the figure's front.
    let centre = crate::coords::to_bevy(SCENE) + Vec3::Y * (framing.half + framing.offset);
    let back = Quat::from_rotation_x(-PITCH_DEGREES.to_radians()) * Vec3::NEG_Z;
    let place = centre + back * framing.distance;
    info!("paperdoll: camera at {place:?} on {centre:?}, {framing:?}");
    if let Ok(mut t) = rigs.get_mut(made.camera) {
        *t = Transform::from_translation(place).looking_at(centre, Vec3::Y);
    }
    if let Ok(mut t) = rigs.get_mut(made.light) {
        *t = Transform::from_translation(centre + Vec3::NEG_Z * 2.0 + Vec3::Y).looking_at(centre, Vec3::Y);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::character::base_character;
    use bevy::ecs::system::RunSystemOnce;
    use paragon_core::world::state::object::ObjectType;

    fn spawn_settled_figure(world: &mut World, member: u32, material: Handle<DaoCharacter>) -> (Entity, Entity) {
        let root = world.spawn((Transform::IDENTITY, Visibility::default())).id();
        crate::scripting::objects::draw(&mut world.entity_mut(root), member);
        let mesh = world
            .spawn((
                Mesh3d(Handle::default()),
                MeshMaterial3d(material),
                Transform::IDENTITY,
                Visibility::default(),
                ChildOf(root),
            ))
            .id();
        (root, mesh)
    }

    /// `CommandCreateCreature::Execute` (0x007C0BF0, `noPoseSync = false` from
    /// `GUIPaperdoll::HandleMessage(EquipmentChangedMessage)` 0x007B8880): rebuilding a stale paperdoll for the same
    /// member carries `idle_time` across the equip change, while switching to a different member resets `idle_time` to
    /// `0.0`.
    #[test]
    fn paperdoll_carries_idle_time_across_equip_rebuild_and_resets_on_member_switch() {
        let dir = std::env::temp_dir().join(format!("paragon-paperdoll-idle-sync-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = std::sync::Arc::new(paragon_assets::Index::build(&dir, None, None).unwrap());

        let mut rules = paragon_core::world::World::default();
        let member_a = rules.add(ObjectType::Creature, "hero", "hero", 0, paragon_core::math::Vec3::ZERO);
        let member_b = rules.add(
            ObjectType::Creature,
            "alistair",
            "alistair",
            0,
            paragon_core::math::Vec3::ZERO,
        );
        let world = rules.ecs_mut();
        world.init_resource::<View>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<DaoCharacter>>();
        world.init_resource::<FigureTarget>();
        world.init_resource::<crate::ui::stage::Stage>();
        world.insert_resource(crate::world::level::Install(install));

        let material = world.resource_mut::<Assets<DaoCharacter>>().add(base_character());
        let (root_a, mesh_a1) = spawn_settled_figure(world, member_a, material.clone());
        let _root_b = spawn_settled_figure(world, member_b, material.clone());

        // Fresh open for member A starts at idle_time 0.0.
        world
            .run_system_once_with(paperdoll, (Some(Screen::Inventory), Some(member_a)))
            .unwrap();
        let first_copy = world.resource::<View>().clone.as_ref().expect("initial copy").entity;
        assert_eq!(world.resource::<View>().clone.as_ref().unwrap().idle_time, 0.0);

        // Advance idle_time as standing animation plays, then swap member A's equipped mesh.
        world.resource_mut::<View>().clone.as_mut().unwrap().idle_time = 1.75;
        world.entity_mut(mesh_a1).despawn();
        world.spawn((
            Mesh3d(Handle::default()),
            MeshMaterial3d(material),
            Transform::IDENTITY,
            Visibility::default(),
            ChildOf(root_a),
        ));

        world
            .run_system_once_with(paperdoll, (Some(Screen::Inventory), Some(member_a)))
            .unwrap();
        let rebuilt = world.resource::<View>().clone.as_ref().expect("rebuilt copy");
        assert_ne!(rebuilt.entity, first_copy, "stale copy was replaced");
        assert_eq!(rebuilt.member, member_a);
        assert_eq!(
            rebuilt.idle_time, 1.75,
            "same-member equip rebuild must carry idle_time"
        );

        // Switching to member B resets idle_time to 0.0.
        world
            .run_system_once_with(paperdoll, (Some(Screen::Inventory), Some(member_b)))
            .unwrap();
        let switched = world.resource::<View>().clone.as_ref().expect("member B copy");
        assert_eq!(switched.member, member_b);
        assert_eq!(switched.idle_time, 0.0, "member switch must reset idle_time");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn appearance_box_reads_whole_model_bbox_and_skips_part_assembled_models() {
        use paragon_formats::gda;
        use paragon_formats::gff4::{LIST, Type};
        use paragon_formats::gff4_writer::{FieldSpec as Field, Writer};

        fn synthetic_gda(columns: &[(&str, u8)], rows: &[Vec<(&str, i32)>]) -> Vec<u8> {
            let mut w = Writer::new("G2DA", "V0.2");
            let col = w.add_template(
                "colm",
                &[Field::scalar(10001, Type::U32), Field::scalar(10999, Type::U8)],
            );
            let row_fields: Vec<Field> = columns
                .iter()
                .enumerate()
                .map(|(i, &(_, kind))| {
                    let label = 10005 + u32::try_from(i).expect("col index");
                    Field::scalar(label, if kind == 0 { Type::String } else { Type::S32 })
                })
                .collect();
            let row = w.add_template("rows", &row_fields);
            let root = w.root(
                "gtop",
                &[Field::of_struct(10002, col, LIST), Field::of_struct(10003, row, LIST)],
            );
            for (at, &(name, kind)) in w.structs(root, 10002, columns.len()).into_iter().zip(columns) {
                w.u32(at, 10001, gda::hash(name));
                w.u8(at, 10999, kind);
            }
            for (at, cells) in w.structs(root, 10003, rows.len()).into_iter().zip(rows) {
                for (i, (&(_, kind), &(text, int))) in columns.iter().zip(cells).enumerate() {
                    let label = 10005 + u32::try_from(i).expect("col index");
                    if kind == 0 {
                        w.string(at, label, text);
                    } else {
                        w.i32(at, label, int);
                    }
                }
            }
            w.save()
        }

        fn synthetic_mmh(lo: [f32; 4], hi: [f32; 4]) -> Vec<u8> {
            let mut w = Writer::new("MMH ", "V0.1");
            let bbox = w.add_template(
                "bbox",
                &[
                    Field::scalar(6000, Type::String),
                    Field::scalar(0x17A6, Type::Vector4),
                    Field::scalar(0x17A7, Type::Vector4),
                ],
            );
            let node = w.add_template(
                "node",
                &[Field::scalar(6000, Type::String), Field::of_struct(6999, bbox, LIST)],
            );
            let root = w.root(
                "mdlh",
                &[
                    Field::scalar(6000, Type::String),
                    Field::scalar(6005, Type::String),
                    Field::of_struct(6999, node, LIST),
                ],
            );
            w.string(root, 6000, "c_doga");
            w.string(root, 6005, "c_doga_0.msh");
            let top = w.structs(root, 6999, 1)[0];
            w.string(top, 6000, "Root");
            let b = w.structs(top, 6999, 1)[0];
            w.string(b, 6000, "bbox");
            w.vector4(b, 0x17A6, lo);
            w.vector4(b, 0x17A7, hi);
            w.save()
        }

        let dir = std::env::temp_dir().join(format!("paragon-paperdoll-dog-bbox-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = paragon_assets::Index::build(&dir, None, None).unwrap();
        install.add_virtual_file(
            "test",
            "apr_base.gda",
            synthetic_gda(
                &[("ID", 1), ("ModelType", 0), ("ModelName", 0), ("ModelRace", 0)],
                &[
                    vec![("", 34), ("W", 0), ("C_DOGa", 0), ("C", 0)],
                    vec![("", 35), ("W", 0), ("C_DOGa", 0), ("c", 0)],
                    vec![("", 1), ("P", 0), ("C_DOGa", 0), ("H", 0)],
                ],
            ),
        );
        install.add_virtual_file(
            "test",
            "c_doga_0.mmh",
            synthetic_mmh([-0.2833, -0.7368, 0.0001, 1.0], [0.2903, 0.7206, 1.3376, 1.0]),
        );

        let (depth, width, race_c) = appearance_box_and_race_c(&install, 34);
        assert!((depth - 1.4574).abs() < 1e-4, "depth={depth}");
        assert!((width - 1.5662).abs() < 1e-4, "width={width}");
        assert!(race_c);
        let dog = framing(1.338, false, false, depth, width, race_c, SIZE.0 as f32 / SIZE.1 as f32);
        assert!((dog.distance - 4.3866).abs() < 1e-3, "dog={dog:?}");

        let (_, _, lower_c) = appearance_box_and_race_c(&install, 35);
        assert!(!lower_c, "ModelRace comparison is case-sensitive (exact \"C\")");

        let (p_depth, p_width, p_race_c) = appearance_box_and_race_c(&install, 1);
        assert_eq!((p_depth, p_width, p_race_c), (0.0, 0.0, false));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn paperdoll_turns_figure_in_book_scene_and_frames_without_head_or_pelvis_bones() {
        let dir = std::env::temp_dir().join(format!("paragon-paperdoll-turn-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let install = std::sync::Arc::new(paragon_assets::Index::build(&dir, None, None).unwrap());

        let mut rules = paragon_core::world::World::default();
        let dog = rules.add(ObjectType::Creature, "dog", "dog", 0, paragon_core::math::Vec3::ZERO);
        let world = rules.ecs_mut();
        world.init_resource::<View>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<DaoCharacter>>();
        world.init_resource::<FigureTarget>();
        world.init_resource::<crate::ui::stage::Stage>();
        world.insert_resource(crate::world::level::Install(install));
        world.insert_resource(crate::ui::portrait::PortraitRig {
            lights: [
                (Vec3::new(1.0, 0.5, 0.25), 8.0, Vec3::new(1.0, 2.0, 3.0)),
                (Vec3::ZERO, 0.0, Vec3::ZERO),
                (Vec3::ZERO, 0.0, Vec3::ZERO),
            ],
            cube: String::new(),
        });

        let material = world.resource_mut::<Assets<DaoCharacter>>().add(base_character());
        let (_root, _mesh) = spawn_settled_figure(world, dog, material);

        // Frame 1: clone figure into SCENE at stage.turn().
        world
            .run_system_once_with(paperdoll, (Some(Screen::Inventory), Some(dog)))
            .unwrap();
        let copy_entity = world.resource::<View>().clone.as_ref().expect("copy spawned").entity;
        let expected_turn = world.resource::<crate::ui::stage::Stage>().turn();
        let copy_transform = *world.get::<Transform>(copy_entity).expect("copy transform");
        assert_eq!(copy_transform.translation, SCENE);
        assert_eq!(copy_transform.rotation, expected_turn);

        // Frame 2: dress, light from SCENE origin, and frame camera without requiring head/pelvis bones.
        world
            .run_system_once_with(paperdoll, (Some(Screen::Inventory), Some(dog)))
            .unwrap();
        let view = world.resource::<View>();
        let copy = view.clone.as_ref().expect("copy dressed");
        assert!(copy.dressed);
        assert!(copy.aimed);
        let camera_pos = world
            .get::<Transform>(view.made.as_ref().expect("camera made").camera)
            .unwrap()
            .translation;
        assert!(
            camera_pos.z < 0.0 && (camera_pos.x - crate::coords::to_bevy(SCENE).x).abs() < 1e-4,
            "camera must sit in front (-Z Bevy = +Y game) of SCENE: {camera_pos:?}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
