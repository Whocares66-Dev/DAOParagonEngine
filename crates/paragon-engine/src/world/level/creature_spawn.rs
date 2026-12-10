//! A creature's spawn: its figure assembled from its template and looks, its weapons, and what it was drawn with.

mod appearance;
mod equipment;

pub use appearance::{appearance_height, appearance_size, creature_look, creature_look_from_parts};
pub use equipment::{MAIN_HAND_SLOT, Weapons, Wielded};

use self::appearance::{Appearance, load_appearance};
use self::equipment::draw_weapons;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::model_tree::{Assembly, spawn_model_tree};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::trees::TreeSet;

pub(super) struct Creature {
    /// Its figure's entity (`figure::FigureOf`): what holds entities of its parts is a component of it.
    pub(super) figure: Entity,
    /// Its models, the skeleton first.
    pub(super) models: Vec<String>,
    /// Its row of apr_base, when it is a template.
    pub(super) appearance: Option<i32>,
    /// 1 male, 2 female, 3 other.
    pub(super) gender: i32,
    pub(super) drawn: usize,
    /// Its skeleton's rest translations as posed (the face's the head's), for its clips.
    pub(super) rest: bevy::platform::collections::HashMap<String, Vec3>,
    /// Its skeleton's rest rotations as posed, for additive clips' rest-pose baseline.
    pub(super) rest_rotations: bevy::platform::collections::HashMap<String, Quat>,
    /// Its animation scale (apr_base's ModelScaleX/Y/Z, core's `animation::character::model_scale`; `Vec3::ONE` where
    /// the row gives none or its head was not built): what its clips' translation keys are multiplied by
    /// (`anim::bevy_clip_scaled`).
    pub(super) animation_scale: Vec3,
    /// The model-space bind places of the nodes `CCCreature::EyesLocal` reads
    /// (`paragon_core::game_modes::staging::EYE_NODES`), by name in lower case.
    pub(super) bind: bevy::platform::collections::HashMap<String, Vec3>,
    /// The weapon set record its weapons make (`CCCombatData` +0x1C, `weapon_record`).
    pub(super) record: paragon_core::game::combat::combat_data::WeaponSet,
    /// The trees of its animation set as its model is built (`paragon_core::animation::trees::built_trees`), then the
    /// arrangements a draw, a sheathe and the combat trees put the list in (`arrangements`): the clips of the figure
    /// are made for each.
    pub(super) arrangements: [TreeSet; 5],
    /// The bones its look-at turns (lookat.rs), by name in lower case.
    pub(super) look_bones: HashMap<String, Entity>,
    /// Its face's animation: the actor its head names and the bones that actor moves (face.rs).
    pub(super) face: Option<crate::creature::face::FaceRig>,
}

/// The appearance a creature was drawn with (apr_base's row; 0 for a model alone).
#[derive(Component)]
pub struct DrawnAs(pub i32);

/// What a creature's animations are looked up by (core's anb::ClipOf over its appearance's trees), kept
/// for the clips its commands ask for after it is drawn (scripting/performer.rs's `fetch_clips`).
#[derive(Component, Clone, Copy)]
pub struct ClipTree {
    pub appearance: i32,
    pub gender: i32,
}

/// The model-space bind places of a creature's eye nodes and head, by name in lower case (the blueprint's matrices that
/// `CCCreature::EyesLocal` 0x006A1BF0 reads through the node's slot 0x24, `GetBindMatrices` 0x0055DD70), from the
/// nodes' rest.
#[derive(Component, Clone, Default)]
pub struct EyeBind(pub bevy::platform::collections::HashMap<String, Vec3>);

/// A creature's skeleton's rest translations as posed (`.0`), animation scale (`.1`), and rest
/// rotations as posed (`.2`), by node in lower case: `.0` and `.1` supply non-additive translation
/// deltas (`anim::bevy_clip_scaled`); `.0` and `.2` seed the rest-pose baseline for additive clips
/// targeting bones that no active base clip keys.
#[derive(Component, Clone)]
pub struct ClipRest(
    pub bevy::platform::collections::HashMap<String, Vec3>,
    pub Vec3,
    pub bevy::platform::collections::HashMap<String, Quat>,
);

pub(super) fn spawn_creature(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    parent: Entity,
    file: &str,
    look: Option<&paragon_assets::Look>,
    lighting: &ObjectLighting,
    animated_by: Option<Entity>,
) -> Creature {
    let _phase = paragon_assets::profile::phase("spawn_creature (self)");
    let mut assembly = Assembly::default();
    let Appearance {
        models,
        appearance,
        gender,
        weapons,
        body,
        animation_scale,
    } = load_appearance(loader, file, look, &mut assembly);
    let body_node = commands
        .spawn((
            Name::new("body"),
            Transform::default(),
            Visibility::default(),
            crate::creature::tilt::Body::default(),
            crate::creature::figure::FigureOf(parent),
            ChildOf(parent),
        ))
        .id();
    let bounds = loader.object_bounds(&models);
    assembly.owner_flags = bounds.as_ref().map(|bounds| bounds.flags);
    let mut drawn = 0;
    // All max-LOD (LOD0) meshes drawn for this figure (model_lod.rs).
    let mut lods = Vec::with_capacity(models.len() + weapons.len());
    for (i, model) in models.iter().enumerate() {
        // Its physics file, for the effects whose particles are born on the creature (vfx.rs).
        commands.spawn((
            crate::creature::model_parts::PhysicsPart {
                model: model.clone(),
                scope: body_node,
                order: i as u32,
                item: false,
            },
            ChildOf(body_node),
        ));
        assembly.head_part = i >= body;
        drawn += spawn_model_tree(
            loader,
            commands,
            bindposes,
            body_node,
            model,
            lighting,
            animated_by,
            &mut assembly,
            i == 0,
        );
        lods.append(&mut assembly.meshes);
    }
    // The body's one Object: the skeleton's model with every other part merged into it, the head's among them (the head
    // base node is the Object's own, `Object::RegisterBoneNode` 0x00546D10), lit as one figure (render/lights.rs).
    if let Some(bounds) = bounds {
        commands.entity(body_node).insert(crate::render::lights::FigureObject {
            bounds,
            root: assembly.root,
        });
    }

    let (record, arrangements, weapon_drawn) = draw_weapons(
        loader, commands, bindposes, body_node, file, look, lighting, &assembly, appearance, gender, weapons, &mut lods,
    );
    drawn += weapon_drawn;
    commands
        .entity(body_node)
        .insert(crate::creature::model_lod::ModelLods::new(lods));
    let look_bones = crate::creature::lookat::BONES
        .iter()
        .filter_map(|n| assembly.bones.get(*n).map(|e| ((*n).to_owned(), *e)))
        .collect();
    assembly.bones.extend(assembly.face_bones);
    let face = crate::creature::face::rig(
        loader.install,
        &models,
        &assembly.bones,
        &assembly.parent_of,
        &assembly.written,
    );
    Creature {
        figure: body_node,
        models,
        appearance,
        gender,
        drawn,
        bind: paragon_core::game_modes::staging::EYE_NODES
            .iter()
            .filter_map(|name| Some((name.to_string(), assembly.rest.get(*name)?.w_axis.truncate())))
            .collect(),
        rest: assembly.translations,
        rest_rotations: assembly.rotations,
        animation_scale,
        record,
        arrangements,
        look_bones,
        face,
    }
}
