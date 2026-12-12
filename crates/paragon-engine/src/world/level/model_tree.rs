//! A model's node tree spawned: its skeleton, mesh nodes, morph nodes' parameters, levels of detail, head parts
//! and tints.

mod materials;
mod meshes;
mod morph;
mod nodes;

pub(super) use morph::{MorphNodeParameters, MorphValue, morph_node_parameters};

use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::{DrawModel, Loader, ascii_lowercase};
use bevy::mesh::skinning::SkinnedMeshInverseBindposes;
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::sync::Arc;

/// A structural non-mesh, non-hook `'node'` already spawned on this figure, keyed by lowercase name
/// so merged equipment and head parts reuse identical hierarchy/prop/spawn nodes instead of
/// duplicating ~29 entities per part.
#[derive(Clone, Copy)]
pub(super) struct SharedNode {
    pub(super) entity: Entity,
    pub(super) parent: Entity,
    pub(super) transform: Transform,
}

/// The bones of a character's skeleton by name in lower case: what its other parts are skinned
/// to; and the vertices a head's morph places again, by mesh node name in lower case.
#[derive(Default)]
pub(super) struct Assembly<'a> {
    pub(super) bones: HashMap<String, Entity>,
    /// Structural `'node'` entities already spawned (skeleton or earlier part), by lowercase name.
    pub(super) shared_nodes: HashMap<String, SharedNode>,
    pub(super) places: HashMap<String, Vec<[f32; 4]>>,
    /// The tints by the part they colour, the model's name in lower case: the morph's tint files,
    /// for a mesh the morph gives no tint of its own.
    pub(super) tints: HashMap<String, [Vec4; 10]>,
    /// The morph's material parameters by mesh node name in lower case, in place of the .mao's.
    pub(super) parameters: HashMap<String, MorphNodeParameters>,
    /// What `CAppearance::SetupHeadParts` (0x006BFCD0, core's `setup_head_parts`) writes on the model's mesh nodes by
    /// name: tint masks and tint blocks' colours, each set on the node's material instance as it is spawned
    /// (materials.rs).
    pub(super) head_setup: paragon_core::animation::character::HeadPartsSetup,
    /// A head without a morph: a head part's mesh the setup wrote no colours on keeps its material's own
    /// `mml_vTintMaskColours` (`Loader::object_tint`), as no call of 0x006BFCD0 sets them on it.
    pub(super) morphless_head: bool,
    /// The face's tattoo colours, `mml_vTattooParameters`' vectors 1 to 4 (ApplyTattooTintParameters 0x006AB170 from
    /// the head's tint block 6: its +0x4C, +0x5C, +0x6C and +0x3C, the file's labels 14000, 14001, 14002 and 14006;
    /// white where the slot is empty; core's `apply_tattoo_tint_parameters`). `None` for a head without a morph.
    pub(super) tattoo_colours: Option<[[f32; 4]; 4]>,
    /// The facial hair colour by mesh node name in lower case (ApplyFacialHairColor 0x006A0FA0 at 0x006BDAF3 and
    /// 0x006BDB7C: FaceM1's from the head's tint file of slot 10, HairM1's from slot 11, each file's tint vector 2,
    /// white where the slot names no file; core's `apply_facial_hair_color`).
    pub(super) facial_hair: HashMap<String, Vec3>,
    /// The items' own tints by the model they colour, in lower case (character.rs).
    pub(super) item_tints: HashMap<String, ItemTint>,
    /// A weapon's heraldry texture, mml_tHeraldryMap on its materials (ApplyHeraldry 0x006A1290 -> 0x00A675D0).
    pub(super) heraldry: Option<&'a str>,
    /// A held item's tint applies across each of its model variants.
    pub(super) weapon_tint: Option<[Vec4; 10]>,
    /// The skin of a body of parts, whose alpha slot every part's tint takes: its Character.mat colours the skin the
    /// tint mask's alpha covers with it. It is the body's tint block (the template's `body_tints` row's file with its
    /// `skin_tints` row's skin over it; core's `HeadPartsSetup::parts_skin`, the builder 0x006BFCD0, 0x007494D0 ->
    /// 0x007488F0; DAOLib dev/CHARACTERS.md). None for a model of another kind, and where neither row names a file.
    pub(super) skin: Option<[Vec4; 10]>,
    /// The head morph's skin (its first tint), which takes the alpha slot of the chest's, gloves' and boots' nodes
    /// alone ([`paragon_core::animation::character::takes_morph_skin`]; 0x006B7400 -> 0x006AB2A0): the bare arms and hands. Given to every part, it painted
    /// a one-model body drawn by LerpedTint (Ch1, whose Default_Black mask has alpha 1) and the weapons the skin's
    /// colour whole: Duncan's armour white (#329).
    pub(super) morph_skin: Option<[Vec4; 10]>,
    /// The skeleton's nodes' rest places in the model, by name in lower case.
    pub(super) rest: HashMap<String, Mat4>,
    /// Each model node's parent's name, both in lower case: the tree the face player's three bind passes walk
    /// (creature/face.rs).
    pub(super) parent_of: HashMap<String, String>,
    /// Each model node's name as its model writes it, by name in lower case (the first model's to name it): the face
    /// player's bind passes look for `headBase` and `mouthBase` by the exact name (`std::operator==` 0x004C0DE0 in
    /// `Object::SetFacialAnimationPlayer` 0x0054BCC0; creature/face.rs).
    pub(super) written: HashMap<String, String>,
    /// Whether the model being spawned is one of the head's parts, whose bones' rest (with the
    /// morph's offsets) the skeleton's copies of them take: in the game a face bone rests at the
    /// head model's place, not the body's (lib-agent-2, read in play, issue #3; the body's copies
    /// of the jaw and mouth are up to 34 mm off, which pursed the lips).
    pub(super) head_part: bool,
    /// Each skeleton bone's rest translation as posed, by name in lower case: the skeleton's,
    /// a head part's over it for the face. What a clip's translations are offsets from.
    pub(super) translations: HashMap<String, Vec3>,
    /// Each skeleton bone's rest rotation as posed, by name in lower case: seeds the rest-pose
    /// baseline for additive clips targeting bones not keyed by any active base clip.
    pub(super) rotations: HashMap<String, Quat>,
    /// The morph's face bone offsets by bone name in lower case: added to the bone's rest
    /// translation (the engine's ObjectNode, lib-agent-2), in its pose and in the bind the skin is
    /// made against alike, so they move the pivots a clip turns the face about and not the
    /// vertices at rest (Morrigan's eyes, 7 mm off, sank behind her lids when only the pose had
    /// them).
    pub(super) offsets: HashMap<String, Vec3>,
    /// The head parts' own nodes by name in lower case (a jaw, the lips and lids the body does not have):
    /// the bones the face's animation moves (face.rs).
    pub(super) face_bones: HashMap<String, Entity>,
    /// The mesh nodes drawn so far (those shown: not a neck's stump), for the level of detail's choice of which are
    /// (model_lod.rs).
    pub(super) meshes: Vec<Entity>,
    /// Whether the model being spawned is a head part's lower level (model_lod.rs), whose face bones are the level 0
    /// head's (`face_bones`), so that the face's animation moves them alike.
    pub(super) lower_head: bool,
    /// True when spawning a lower LOD (`_2`/`_3`) variant for `ModelLods`, which supplies alternate
    /// meshes only and must not duplicate `CrustHook` or `WeaponTrail` components already spawned on
    /// the level-0 model.
    pub(super) lower_lod: bool,
    /// The node the model's Object tracks: the skeleton's first bone node (kind `node`) named
    /// [`ROOT_BONE`](paragon_core::rendering::scene_object::ROOT_BONE), case aside (`Object::RegisterBoneNode`
    /// 0x00546D10, called for every bone node by `ObjectNodeBoneBlueprint::Instantiate` 0x005B09A0).
    pub(super) root: Option<Entity>,
    /// Flags of the assembled figure Object, including every merged part.
    pub(super) owner_flags: Option<u32>,
    /// True when spawning a level's sky dome, whose meshes never cast shadows into the sun maps.
    pub(super) sky_dome: bool,
}

/// The block's appearance slot names its mesh (ApplyMaterialOverrides 0x00A5DEC0).
#[derive(Clone, Copy)]
pub(super) struct ItemTint {
    pub(super) colours: [Vec4; 10],
    pub(super) slot: Option<usize>,
}

impl Assembly<'_> {
    pub(super) fn set_item_tint(&mut self, model: &str, tint: ItemTint) {
        self.item_tints
            .entry_ref(model)
            .and_modify(|current| {
                current.colours = tint.colours;
                current.slot = tint.slot.or(current.slot);
            })
            .or_insert(tint);
    }
}

/// A model's node tree spawned under `parent`, skinned where its mesh nodes use bones: each such
/// node's SkinnedMesh takes the nodes of the bones it uses as its joints, in its list's order
/// (its chunk's blend indices count in it), and for each the bone's rest place in the model
/// inverted times the mesh node's (its vertices being in the mesh node's space). The model's rest
/// pose is its nodes' own transforms (the .mmh has no bind pose of its own; ghilana's glTF export
/// takes the same). Returns how many meshes it drew.
///
/// For a character, the first model spawned (`skeleton`) gives the bones, which the clips drive
/// (`animated_by`) and `assembly` keeps by name; a later part's bones of the same names are the
/// skeleton's own (lib-agent: the parts are skinned to the same bone names), its other nodes (a
/// head's face bones) spawned under them, so all of it follows the skeleton. A mesh node the morph
/// names gets the morph's vertices.
pub(super) fn spawn_model_tree(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    parent: Entity,
    file: &str,
    lighting: &ObjectLighting,
    animated_by: Option<Entity>,
    assembly: &mut Assembly,
    skeleton: bool,
) -> usize {
    spawn_draw_model(
        loader,
        commands,
        bindposes,
        parent,
        file,
        lighting,
        animated_by,
        assembly,
        skeleton,
        None,
    )
}

pub(super) fn spawn_draw_model(
    loader: &mut Loader,
    commands: &mut Commands,
    bindposes: &mut Assets<SkinnedMeshInverseBindposes>,
    parent: Entity,
    file: &str,
    lighting: &ObjectLighting,
    animated_by: Option<Entity>,
    assembly: &mut Assembly,
    skeleton: bool,
    model: Option<&DrawModel>,
) -> usize {
    let _phase = paragon_assets::profile::phase("spawn_model_tree (self)");
    let loaded;
    let model = if let Some(model) = model {
        model
    } else {
        loaded = loader.draw_model(file);
        let Some(model) = loaded.as_deref() else { return 0 };
        model
    };
    let nodes = {
        let _phase = paragon_assets::profile::phase("model nodes/bones (shim)");
        model.nodes()
    };
    // Its crust hooks' ids (MMHNodeCrustHookID), where it has any: what a crust effect's own hooks
    // follow (vfx.rs). The model reader doesn't give them; core's effect reader reads any model.
    // Lower LOD files (`_2`, `_3`) supply alternate meshes only and must not duplicate the level-0
    // model's crust hooks.
    let effect = if !assembly.lower_lod && nodes.iter().any(|n| n.kind == "crst") {
        loader
            .install
            .read(&format!("{}.mmh", ascii_lowercase(file)))
            .and_then(|bytes| paragon_assets::Effect::parse(&bytes))
            .ok()
    } else {
        None
    };

    let owner_flags = assembly.owner_flags.unwrap_or_else(|| model.owner_flags(loader));
    let spawned = nodes::spawn_nodes(
        commands,
        parent,
        animated_by,
        assembly,
        skeleton,
        nodes,
        effect.as_ref(),
    );
    let mut drawn_meshes = std::mem::take(&mut assembly.meshes);
    let drawn = meshes::spawn_meshes(
        loader,
        commands,
        bindposes,
        file,
        lighting,
        assembly,
        &mut drawn_meshes,
        model,
        &spawned,
        owner_flags,
    );
    assembly.meshes = drawn_meshes;
    drawn
}

/// Whether a part's file at a level of detail can be drawn as the game draws it: each of its meshes' materials drawn by
/// a family the vanilla path has (the Ch2 family, Face2.psh, Hair2.psh); a part with one that is not is drawn with its
/// level 0 file at every distance.
pub(super) fn drawable_lod(loader: &mut Loader, file: &str) -> Option<Arc<DrawModel>> {
    let model = loader.draw_model(file)?;
    model
        .nodes()
        .iter()
        .filter_map(|n| n.mesh.as_ref())
        .all(|mesh| {
            let lower = ascii_lowercase(&mesh.material);
            let key = lower.strip_suffix(".mao").unwrap_or(&lower);
            loader.object(key).is_none_or(|o| {
                !matches!(o.vertex_shader.as_str(), "char2.vsh" | "hair2.vsh")
                    || paragon_core::rendering::material_instance::character_variant(&o.pixel_shader).is_some()
                    || matches!(o.pixel_shader.as_str(), "face2.psh" | "hair2.psh")
            })
        })
        .then_some(model)
}

/// Lowercase a node without allocating a temporary for each mixed-case name.
fn node_key<'a>(name: &'a str, scratch: &'a mut String) -> &'a str {
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        name.clone_into(scratch);
        scratch.make_ascii_lowercase();
        scratch
    } else {
        name
    }
}
