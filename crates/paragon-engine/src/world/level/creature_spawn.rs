//! A creature's spawn: its figure assembled from its template and looks, its weapons, and what it was drawn with.

mod appearance;
mod equipment;
mod lod;

#[cfg(feature = "gui")]
pub use appearance::creature_look_from_parts;
pub use appearance::{appearance_height, appearance_size, creature_look};
pub(crate) use equipment::WeaponBones;
pub(in crate::world::level) use equipment::spawn_weapon_holders;
pub use equipment::{MAIN_HAND_SLOT, Weapons, Wielded};

use self::appearance::{Appearance, load_appearance};
use self::equipment::draw_weapons;
use self::lod::draw_lower_lods;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::model_tree::{Assembly, spawn_draw_model, spawn_hidden_face_hooks, spawn_model_tree};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::trees::TreeSet;
use paragon_core::rendering::model_node::level_bit;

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
    /// The trees of its animation set as its model is built (`paragon_core::animation::trees::built_trees`), then the
    /// arrangements a draw, a sheathe and the combat trees put the list in (`arrangements`): the clips of the figure
    /// are made for each.
    pub(super) arrangements: [TreeSet; 5],
    /// Every bone of its figure by name in lower case ([`figure_bones`]), which its look-at's clips find theirs in
    /// (lookat.rs).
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

/// Every bone of a figure by name in lower case, for its look-at's clips: the skeleton's, and the head parts' own
/// nodes where the skeleton has none of the name. The look-at plays its part clips as nodes of the animation base
/// (`PartLookAtController::StartClips` 0x007F5A20), found in whichever trees the creature has then (a bow's, a
/// crossbow's and a staff's overlay trees bring the body's three rows, which key the chest and the lower back; a
/// creature that is no humanoid has its own tree's clips over its own model's bone names), so the bones a clip turns
/// are the ones its channels name, and no list of names chosen as the figure is built can stand for them.
fn figure_bones(skeleton: &HashMap<String, Entity>, head_parts: &HashMap<String, Entity>) -> HashMap<String, Entity> {
    let mut bones = head_parts.clone();
    bones.extend(skeleton.iter().map(|(name, &bone)| (name.clone(), bone)));
    bones
}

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
    spawn_creature_with(
        loader,
        commands,
        bindposes,
        parent,
        file,
        look,
        lighting,
        animated_by,
        false,
    )
}

pub(super) fn spawn_creature_with(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    parent: Entity,
    file: &str,
    look: Option<&paragon_assets::Look>,
    lighting: &ObjectLighting,
    animated_by: Option<Entity>,
    skip_vfx_meshes: bool,
) -> Creature {
    let _phase = paragon_assets::profile::phase("spawn_creature (self)");
    let mut assembly = Assembly {
        skip_vfx_meshes,
        ..Assembly::default()
    };
    let Appearance {
        models,
        appearance,
        gender,
        hand_bases,
        weapons,
        body,
        lod_undrawn,
        hidden_face,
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
    // Each mesh drawn and the levels of detail it is drawn at (model_lod.rs).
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
        let start = lods.len();
        lods.extend(assembly.meshes.drain(..).map(|mesh| (mesh, 0)));
        let base = start..lods.len();
        // The part's files at levels 2 and 3, each spawned as a part over the skeleton's bones, its meshes drawn at
        // the levels it serves. A head part's lower files take the morph as its level 0 file does, by mesh node name
        // (`Assembly::parameters`, `places`): in the engine a morph node's material parameters are set on the node at
        // every level (0x005696E0, from ObjectNodeMesh's slot 20, 0x0055B540), but its vertices only where their count
        // is the mesh's (0x0057D430: the node's count against the chunk's +0x4C), which a lower head's never is
        // (Morrigan's FaceM1: 2280 in hf_genfl_morrigan.mor, 594 in hf_uhm_basa_2), so a head further off has its
        // model's own shape and the morph's textures, tints and bone offsets. The lower file's face bones are the
        // level 0 head's: the engine loads the lower head anew with its own rest, taken here to be the level 0 head's
        // (inferred, #169).
        draw_lower_lods(
            loader,
            &lod_undrawn,
            model,
            base,
            &mut lods,
            |loader, file, drawable, lods| {
                let model_key = paragon_formats::ascii_lowercase(model);
                let file_key = paragon_formats::ascii_lowercase(file);
                if let Some(tint) = assembly.item_tints.get(model_key.as_ref()).copied() {
                    assembly.set_item_tint(file_key.as_ref(), tint);
                }
                if let Some(tint) = assembly.tints.get(model_key.as_ref()).copied() {
                    assembly.tints.entry_ref(file_key.as_ref()).insert(tint);
                }
                assembly.head_part = false;
                assembly.lower_head = i >= body;
                assembly.lower_lod = true;
                drawn += spawn_draw_model(
                    loader,
                    commands,
                    bindposes,
                    body_node,
                    file,
                    lighting,
                    animated_by,
                    &mut assembly,
                    false,
                    Some(drawable),
                );
                assembly.lower_lod = false;
                assembly.lower_head = false;
                lods.extend(assembly.meshes.drain(..).map(|mesh| (mesh, 0)));
            },
        );
    }
    // Improvement over the exe (#628): the hooks a full-face helmet takes away with the face, for effects alone.
    if let Some(face) = hidden_face.and_then(|face| loader.model(&face)) {
        let has_hook = |id| {
            models.iter().any(|model| {
                loader
                    .model(model)
                    .is_some_and(|model| model.nodes().iter().any(|node| node.crust_hook == Some(id)))
            })
        };
        spawn_hidden_face_hooks(commands, body_node, &assembly, &face.nodes(), has_hook);
    }
    // The body's one Object: the skeleton's model with every other part merged into it, the head's among them (the head
    // base node is the Object's own, `Object::RegisterBoneNode` 0x00546D10), lit as one figure (render/lights.rs).
    if let Some(bounds) = bounds {
        commands.entity(body_node).insert(crate::render::lights::FigureObject {
            bounds,
            root: assembly.root,
        });
    }

    let body_mesh_count = lods.len();
    let weapon_bones = WeaponBones::from_assembly(&assembly);
    let (arrangements, weapon_drawn) = draw_weapons(
        loader,
        commands,
        bindposes,
        body_node,
        file,
        hand_bases,
        lighting,
        &weapon_bones,
        appearance,
        gender,
        weapons,
        &mut lods,
    );
    drawn += weapon_drawn;
    // Drawn at level 0 until the first choice; the other levels' meshes hidden.
    for &(mesh, levels) in &lods {
        if levels & level_bit(0) == 0 {
            commands.entity(mesh).insert(Visibility::Hidden);
        }
    }
    commands.entity(body_node).insert((
        weapon_bones,
        crate::creature::model_lod::ModelLods::with_body_count(lods, body_mesh_count),
    ));
    let look_bones = figure_bones(&assembly.bones, &assembly.face_bones);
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
        arrangements,
        look_bones,
        face,
    }
}

#[cfg(test)]
mod figure_bones_tests {
    use super::figure_bones;
    use bevy::platform::collections::HashMap;
    use bevy::prelude::*;

    fn by_name<const N: usize>(bones: [(&str, Entity); N]) -> HashMap<String, Entity> {
        bones.into_iter().map(|(name, bone)| (name.to_owned(), bone)).collect()
    }

    /// When a figure is built, its look-at shall be handed every bone of the figure by name, whatever the names are,
    /// the skeleton's own bone before a head part's node of the same name. [PartLookAtController::StartClips
    /// 0x007F5A20 plays the part clips as nodes of the animation base, over the model's own nodes]
    #[test]
    fn the_look_at_is_handed_every_bone_of_the_figure_the_skeletons_first() {
        let mut world = World::new();
        let mut bone = || world.spawn_empty().id();
        let (head, chest, tail, head_of_part, jaw) = (bone(), bone(), bone(), bone(), bone());
        let skeleton = by_name([("head", head), ("chest", chest), ("tail_01", tail)]);
        let head_parts = by_name([("head", head_of_part), ("jaw", jaw)]);
        let bones = figure_bones(&skeleton, &head_parts);
        assert_eq!(bones.len(), 4);
        assert_eq!(bones.get("head"), Some(&head), "the skeleton's own bone");
        assert_eq!(bones.get("chest"), Some(&chest));
        // A bone no humanoid has: a creature's own look clips key their own model's names.
        assert_eq!(bones.get("tail_01"), Some(&tail));
        assert_eq!(bones.get("jaw"), Some(&jaw), "a head part's own node");
    }
}
