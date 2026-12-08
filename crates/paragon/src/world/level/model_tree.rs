//! A model's node tree spawned: its skeleton, mesh nodes, morph nodes' parameters, levels of detail, head parts
//! and tints.

use crate::convert;
use crate::render::frame_space::{srgb_to_linear_rgb, vanilla_gamma_enabled};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::figure_materials::tint_mask_in_mode;
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::{Loader, ascii_lowercase};
use crate::world::level::mesh::apply_morph_vertices;
use crate::world::level::quat;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_core::animation::character::{
    TINT_BLOCK_DEFAULT_COLOUR, TINT_MASK_SKIN_LABELS, copy_tint_block_to_tint_mask_colors, is_stump, takes_morph_skin,
};
use paragon_core::rendering::material_instance::ParameterKind;
use std::borrow::Cow;

/// The bones of a character's skeleton by name in lower case: what its other parts are skinned
/// to; and the vertices a head's morph places again, by mesh node name in lower case.
#[derive(Default)]
pub(super) struct Assembly<'a> {
    pub(super) bones: HashMap<String, Entity>,
    pub(super) places: HashMap<String, Vec<[f32; 4]>>,
    /// The tints by the part they colour, the model's name in lower case: the morph's tint files,
    /// for a mesh the morph gives no tint of its own.
    pub(super) tints: HashMap<String, [Vec4; 10]>,
    /// The morph's material parameters by mesh node name in lower case, in place of the .mao's.
    pub(super) parameters: HashMap<String, MorphNodeParameters>,
    /// What `CAppearance::SetupHeadParts` (0x006BFCD0, core's `setup_head_parts`) writes on the model's mesh nodes by
    /// name: tint masks and tint blocks' colours, each set on the node's material instance as it is spawned
    /// ([`setup_head_parts_on_node`]).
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
    pub(super) item_tints: HashMap<String, [Vec4; 10]>,
    /// The appearance slot an item's tint block is, by model, where it names one mesh (ApplyMaterialOverrides
    /// 0x00A5DEC0).
    pub(super) item_slots: HashMap<String, usize>,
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
    /// alone ([`takes_morph_skin`]; 0x006B7400 -> 0x006AB2A0): the bare arms and hands. Given to every part, it painted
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
    /// The node the model's Object tracks: the skeleton's first bone node (kind `node`) named
    /// [`ROOT_BONE`](paragon_core::rendering::scene_object::ROOT_BONE), case aside (`Object::RegisterBoneNode`
    /// 0x00546D10, called for every bone node by `ObjectNodeBoneBlueprint::Instantiate` 0x005B09A0).
    pub(super) root: Option<Entity>,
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
    let _phase = paragon_assets::profile::phase("spawn_model_tree (self)");
    let Some(model) = loader.draw_model(file) else {
        return 0;
    };
    let nodes = {
        let _phase = paragon_assets::profile::phase("model nodes/bones (shim)");
        model.nodes()
    };
    // Its crust hooks' ids (MMHNodeCrustHookID), where it has any: what a crust effect's own hooks
    // follow (vfx.rs). The model reader doesn't give them; core's effect reader reads any model.
    let effect = if nodes.iter().any(|n| n.kind == "crst") {
        loader
            .install
            .read(&format!("{}.mmh", ascii_lowercase(file)))
            .and_then(|bytes| paragon_assets::Effect::parse(&bytes))
            .ok()
    } else {
        None
    };
    // The model's Object is flagged 0x10000 by any prop-class mesh, and the area's ambient reaches all of its meshes.
    let owner_prop = model.owner_prop(loader);
    let flagged = (lighting.owner_prop != owner_prop).then(|| ObjectLighting {
        lamps: lighting.lamps.clone(),
        ambient: lighting.ambient,
        probe: lighting.probe,
        owner_prop,
    });
    let lighting = flagged.as_ref().unwrap_or(lighting);
    let file_key = ascii_lowercase(file);
    let part_tint = assembly.tints.get(file_key.as_ref());
    let item_tint = assembly.item_tints.get(file_key.as_ref());
    let item_slot = item_tint.and_then(|_| assembly.item_slots.get(file_key.as_ref()).copied());
    let has_node = |name: &str| nodes.iter().any(|x| x.name.eq_ignore_ascii_case(name));
    let mut spawned: Vec<(Entity, Mat4)> = Vec::with_capacity(nodes.len());
    for node in nodes {
        let local = Transform {
            translation: Vec3::from_array(node.translation),
            rotation: quat(node.rotation),
            scale: Vec3::splat(node.scale),
        };
        let key = ascii_lowercase(&node.name);
        let key = key.as_ref();
        assembly.written.entry_ref(key).or_insert_with(|| node.name.clone());
        if let Some(p) = node.parent {
            assembly
                .parent_of
                .entry_ref(key)
                .or_insert_with(|| nodes[p].name.to_ascii_lowercase());
        }
        // The skin is bound to the bones' rest with the morph's offsets (the engine's rest, which
        // its skinning inverts), so an offset moves the pivot a clip turns a bone about, not the
        // vertices at rest: the morph's vertices are already where the face is.
        let posed = Transform {
            translation: local.translation + assembly.offsets.get(key).copied().unwrap_or_default(),
            ..local
        };
        let rest = node.parent.map_or(Mat4::IDENTITY, |p| spawned[p].1) * posed.to_matrix();
        if assembly.lower_head
            && node.bone.is_some()
            && let Some(&shared) = assembly.face_bones.get(key)
        {
            spawned.push((shared, rest));
            continue;
        }
        if !skeleton
            && node.bone.is_some()
            && let Some(&shared) = assembly.bones.get(key)
        {
            // A head part's bone rests where the head model has it, the morph's offset added.
            if assembly.head_part {
                commands.entity(shared).insert(posed);
                assembly.translations.entry_ref(key).insert(posed.translation);
            }
            spawned.push((shared, rest));
            continue;
        }
        let up = node
            .parent
            .and_then(|p| spawned.get(p))
            .map_or(parent, |&(entity, _)| entity);
        let visibility = if is_stump(&node.name) {
            Visibility::Hidden
        } else {
            Visibility::default()
        };
        let mut entity = commands.spawn((Name::new(node.name.clone()), posed, visibility, ChildOf(up)));
        if let Some(hook) = effect.as_ref().and_then(|e| e.items.get(spawned.len())?.crust_hook) {
            entity.insert(crate::creature::model_parts::CrustHook(hook));
        }
        // A weapon trail node's streak (trails.rs).
        if let Some(trail) = &node.trail {
            entity.insert(crate::render::trails::WeaponTrail::new(trail, parent));
        }
        // A node a clip can drive: its target by its name in lower case, as the clips name nodes.
        if skeleton && let Some(player) = animated_by {
            entity.insert((
                crate::creature::anim::target_of(&node.name),
                bevy::animation::AnimatedBy(player),
            ));
        }
        if assembly.head_part {
            assembly.face_bones.entry_ref(key).insert(entity.id());
        }
        if skeleton {
            if assembly.root.is_none()
                && node.kind == "node"
                && node
                    .name
                    .eq_ignore_ascii_case(paragon_core::rendering::scene_object::ROOT_BONE)
            {
                assembly.root = Some(entity.id());
            }
            assembly.translations.entry_ref(key).insert(posed.translation);
            assembly.rest.entry_ref(key).insert(rest);
            assembly.bones.entry_ref(key).insert(entity.id());
        }
        spawned.push((entity.id(), rest));
    }
    let mut drawn = 0;
    for (i, (node, &(mesh_entity, mesh_rest))) in nodes.iter().zip(&spawned).enumerate() {
        if node.kind == "nclt"
            && let Some(cloth) = model.source.cloth(i)
        {
            if loader.spawn_cloth(&mut commands.entity(mesh_entity), &cloth, lighting) {
                drawn += 1;
            }
            continue;
        }
        let Some(mesh) = &node.mesh else { continue };
        let Some((mut handle, _, _)) = loader.chunk(&model.mesh_file, &mesh.chunk, false) else {
            continue;
        };
        // The morph put on the mesh node (`apply_morph`, ObjectNodeMesh::ApplyMorph 0x0055B540, in its mode 0: a figure
        // is spawned anew, not unmorphed): its own parameters on the node's material instance (`apply_material_params`
        // 0x005696E0), and its places for the node where it has them, where they fit its chunk.
        let node_key = ascii_lowercase(&node.name);
        let node_key = node_key.as_ref();
        let mut own = assembly
            .parameters
            .get(node_key)
            .map_or_else(Cow::default, Cow::Borrowed);
        // The head's setup writes its tint mask and colours over the morph's parameters.
        let (setup_mask, setup_colours) =
            setup_head_parts_on_node(&assembly.head_setup, &node.name, has_node, &mut own);
        if !assembly.places.is_empty()
            && let Some(original) = loader.meshes.get(&handle)
            && let Some(morphed) = apply_morph_vertices(&assembly.places, node_key, original)
        {
            handle = loader.meshes.add(morphed);
        }
        // Char2.vsh (the Ch2 family, Character.mat's L2 and L3 semantics) skins by the first two of a vertex's four
        // bones only, their weights over their own sum (char2.vsh.asm lines 47-60: `mad r0.xyz, v3.x, r2, r1` over
        // v3.y's bone, then `rcp` of v3.x + v3.y); Char1.vsh takes all four.
        let skinned = !mesh.bones_used.is_empty();
        if skinned {
            if loader.skins_two_bones(&mesh.material) {
                handle = loader.two_bone(&handle);
            }
        } else {
            handle = loader.unskinned(&handle);
        }
        // A skinned mesh's bounds by its bones as they are posed (DynamicSkinnedMeshBounds, below), not its rest's:
        // with the rest's, a figure lying down (a corpse, the hero abed in a cut) lost its head to the frustum's
        // culling, the head's box standing 1.6 m over the creature's place while the clip had laid it on the floor
        // (#224).
        if skinned
            && loader
                .meshes
                .get(&handle)
                .is_some_and(|m| m.skinned_mesh_bounds().is_none())
            && let Some(mut skinned) = loader.meshes.get_mut(&handle)
            && let Err(e) = skinned.generate_skinned_mesh_bounds()
        {
            warn!("{file} {}: no skinned bounds: {e}", node.name);
        }
        drawn += 1;
        if !is_stump(&node.name) {
            assembly.meshes.push(mesh_entity);
        }
        let mut materials = loader.materials(&mesh.material, None, lighting);
        // A part's tint, on its face- and hair-shader surfaces: their colour baked into a texture
        // for the stand-in material both paths draw them with, until those families are ported.
        // The morph's own parameters for the mesh node (`own`, above) come first (its tint array is the toolset's
        // baking of the tint files, alpha's pair the skin's), the part's tint file after.
        // The map visits Vector4Array before Vector4, so the array wins when both have this name.
        let vector = |name: &str| {
            own.iter().find_map(|((kind, key), value)| match value {
                MorphValue::Vectors(v)
                    if matches!(kind, ParameterKind::Vector4Array | ParameterKind::Vector4) && key == name =>
                {
                    Some(v.as_slice())
                }
                _ => None,
            })
        };
        let tint = vector("mml_vtintmaskcolours")
            .map(convert::tint_of)
            .or(part_tint.copied())
            .or_else(|| {
                // A morph-less head's part the setup wrote no colours on (a kind H's face with no tattoo): its
                // material's own.
                (assembly.morphless_head && is_head_part_node(&node.name, has_node))
                    .then(|| loader.object_tint(&mesh.material))
                    .flatten()
            });
        if let Some(tint) = tint
            && let Some(tinted) = loader.tinted_material(
                &mesh.material,
                &convert::FaceLook {
                    tint,
                    facial_hair_colour: assembly
                        .facial_hair
                        .get(node_key)
                        .copied()
                        .or_else(|| {
                            vector("g_vfacialhaircolour")
                                .and_then(|v| v.first())
                                .map(|v| Vec3::new(v[0], v[1], v[2]))
                        })
                        .unwrap_or(Vec3::ZERO),
                    facial_hair_weights: {
                        let weights = vector("g_vfacialhairweights").unwrap_or_default();
                        std::array::from_fn(|i| weights.get(i).map_or(Vec4::ZERO, |v| Vec4::from_array(*v)))
                    },
                    age: {
                        let weights = vector("mml_fageblendweight").unwrap_or_default();
                        std::array::from_fn(|i| weights.get(i).map_or(Vec4::ZERO, |v| Vec4::from_array(*v)))
                    },
                    tattoo: {
                        let vectors = vector("mml_vtattooparameters").unwrap_or_default();
                        let mut parameters = [[0.0; 4]; 5];
                        let len = vectors.len().min(parameters.len());
                        parameters[..len].copy_from_slice(&vectors[..len]);
                        if let Some(block) = assembly.tattoo_colours
                            && node.name.eq_ignore_ascii_case("facem1")
                        {
                            paragon_core::animation::character::apply_tattoo_tint_parameters(
                                &mut parameters[..len],
                                block,
                            );
                        }
                        parameters.map(Vec4::from_array)
                    },
                },
                &own,
                lighting,
            )
        {
            materials.vanilla = Vanilla::Character(tinted);
        } else if let Vanilla::Character(made) = &materials.vanilla
            && let item = item_tint.filter(|_| tint_block_names(item_slot, nodes, &node.name)).or(assembly.weapon_tint.as_ref())
            && let skin = assembly.morph_skin.filter(|_| takes_morph_skin(&node.name, has_node)).or(assembly.skin)
            // The colours the head's setup gave the node (a whole model's `mesh1`, its body's block), set after any
            // item's block (the slot 0x18 call follows ApplyMaterialOverrides').
            && let setup_tint = tint.filter(|_| setup_colours)
            && (item.is_some()
                || skin.is_some()
                || assembly.heraldry.is_some()
                || setup_tint.is_some()
                || setup_mask.is_some())
            && let Some(mut tinted) = loader.characters.get(made).cloned()
        {
            // The tint mask the setup gave the node (AnimBase::SetTintMask 0x00A5D210); a file the install lacks
            // leaves the material's.
            if let Some(mask) = setup_mask
                && let Some(image) = loader.material_texture(&mesh.material, "mml_ttintmask", mask)
            {
                tinted.tint_mask = image;
            }
            let skin = skin.map(|skin| {
                TINT_MASK_SKIN_LABELS
                    .map(|label| convert::tint_label(&skin, label).map_or(TINT_BLOCK_DEFAULT_COLOUR, |v| v.to_array()))
            });
            tinted.params.tint_mask = equipment_tint_mask(
                tinted.params.tint_mask,
                setup_tint.or(item.copied()),
                skin,
                vanilla_gamma_enabled(),
            );
            // Read by Weapon1.psh alone (`character_material`); a heraldry row with no texture leaves the material's.
            if let Some(name) = assembly.heraldry
                && let Some(map) = loader.material_texture(&mesh.material, "mml_theraldrymap", name)
            {
                tinted.noise = map;
            }
            materials.vanilla = Vanilla::Character(loader.characters.add(tinted));
        }
        let mut face_head = None;
        let mut edges = Vec::new();
        if let Vanilla::Character(material) = &materials.vanilla
            && let Some(character) = loader.characters.get(material)
        {
            let variant = character.params.variant.x;
            // Face0.psh shadows about the head bone. Face2.psh (family.x 1) has no self-shadow.
            if variant == 4.0 && character.params.family.x == 0.0 {
                face_head = assembly
                    .bones
                    .get("head")
                    .map(|&head| crate::render::material::character::FaceHead {
                        head,
                        material: material.clone(),
                    });
            }
            // HairAlpha.mat's later passes draw the same mesh as children of the first.
            if variant == f32::from(paragon_core::rendering::material_instance::HAIR_VARIANT) {
                let later = loader.later_passes(&mesh.material);
                edges = loader.hair_passes(material, &later);
            }
            // Only body shaders read gore by model-space coordinates. The face uses UVs.
            if !matches!(variant as u8, 3 | 4 | 6 | 7 | 8) {
                handle = loader.gore_coordinates(&handle);
            }
        }
        let skin = skinned.then(|| {
            let bones = model.bones();
            let mut joints = Vec::with_capacity(mesh.bones_used.len());
            let mut inverse = Vec::with_capacity(mesh.bones_used.len());
            for &bone in &mesh.bones_used {
                let joint = usize::try_from(bone)
                    .ok()
                    .and_then(|b| bones.get(b).copied().flatten())
                    .unwrap_or(i);
                let (entity, rest) = spawned[joint];
                joints.push(entity);
                inverse.push(rest.inverse() * mesh_rest);
            }
            SkinnedMesh {
                inverse_bindposes: bindposes.add(SkinnedMeshInverseBindposes::from(inverse)),
                joints,
            }
        });
        let edge_mesh = (!edges.is_empty()).then(|| handle.clone());
        let mut entity = commands.entity(mesh_entity);
        entity.insert((Mesh3d(handle), materials));
        if paragon_core::rendering::shadow_partition::casts_into_sun_maps(
            paragon_core::rendering::shadow_partition::CasterSource::Model,
            mesh.casts_shadow,
        ) {
            entity.insert(crate::render::shadow::CastsShadow);
        }
        if mesh.cut_away {
            entity.insert(crate::camera::cutoff::CutAway);
        }
        if let Some(face_head) = face_head {
            entity.insert(face_head);
        }
        // An edge pass skins by the same bones as its mesh node.
        if let Some(edge_mesh) = edge_mesh {
            for (at, pass) in edges.into_iter().enumerate() {
                let mut over = commands.spawn((
                    Name::new(format!("{} pass {}", node.name, at + 2)),
                    Transform::default(),
                    Visibility::default(),
                    ChildOf(mesh_entity),
                    Mesh3d(edge_mesh.clone()),
                    PathMaterials {
                        vanilla: Vanilla::Character(pass),
                        instance: None,
                    },
                ));
                if mesh.cut_away {
                    over.insert(crate::camera::cutoff::CutAway);
                }
                if let Some(skin) = &skin {
                    over.insert((skin.clone(), bevy::camera::visibility::DynamicSkinnedMeshBounds));
                }
            }
        }
        if let Some(skin) = skin {
            commands
                .entity(mesh_entity)
                .insert((skin, bevy::camera::visibility::DynamicSkinnedMeshBounds));
        }
    }
    drawn
}

/// A morph node's material parameter as its file gives it: a texture's name, a parameter's vectors (one for a
/// Vector4 parameter), a float.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum MorphValue {
    Texture(String),
    Vectors(Vec<[f32; 4]>),
    Float(f32),
}

/// A morph node's material parameters, or a mesh node's instance's own, by kind and name in lower case.
pub(super) type MorphNodeParameters = paragon_core::rendering::material_instance::Parameters<MorphValue>;

/// The most vectors a morph node's vector parameter is a Vector4 parameter with, its first; one of more is a Vector4
/// array (`Morph::ReadNode`'s `CMP ..., 1` and `JBE` at 0x00588F19).
const MORPH_VECTOR4_MOST: usize = 1;

/// A morph node's material object by kind (`Morph::ReadNode` 0x00588A60): each float a float parameter, each vector
/// list with any vectors a Vector4 parameter or a Vector4 array by its count ([`MORPH_VECTOR4_MOST`]; one with none
/// sets nothing), each texture whose name is not empty a texture parameter (0x0058905E).
pub(super) fn morph_node_parameters(read: paragon_assets::MorphParameters) -> MorphNodeParameters {
    use paragon_core::rendering::material_instance::ParameterKind;
    let mut node = MorphNodeParameters::new();
    for (mut name, value) in read.floats {
        name.make_ascii_lowercase();
        node.insert((ParameterKind::Float, name), MorphValue::Float(value));
    }
    for (mut name, vectors) in read.vectors.into_iter().filter(|(_, v)| !v.is_empty()) {
        let kind = if vectors.len() <= MORPH_VECTOR4_MOST {
            ParameterKind::Vector4
        } else {
            ParameterKind::Vector4Array
        };
        name.make_ascii_lowercase();
        node.insert((kind, name), MorphValue::Vectors(vectors));
    }
    for (mut name, texture) in read.textures.into_iter().filter(|(_, t)| !t.is_empty()) {
        name.make_ascii_lowercase();
        node.insert((ParameterKind::Texture, name), MorphValue::Texture(texture));
    }
    node
}

/// Whether a part's file at a level of detail can be drawn as the game draws it: each of its meshes' materials drawn by
/// a family the vanilla path has (the Ch2 family, Face2.psh, Hair2.psh); a part with one that is not is drawn with its
/// level 0 file at every distance.
pub(super) fn lod_drawable(loader: &mut Loader, file: &str) -> bool {
    let Some(model) = loader.draw_model(file) else {
        return false;
    };
    model.nodes().iter().filter_map(|n| n.mesh.as_ref()).all(|mesh| {
        let lower = ascii_lowercase(&mesh.material);
        let key = lower.strip_suffix(".mao").unwrap_or(&lower);
        loader.object(key).is_none_or(|o| {
            !matches!(o.vertex_shader.as_str(), "char2.vsh" | "hair2.vsh")
                || paragon_core::rendering::material_instance::character_variant(&o.pixel_shader).is_some()
                || matches!(o.pixel_shader.as_str(), "face2.psh" | "hair2.psh")
        })
    })
}

/// What `CAppearance::SetupHeadParts` (0x006BFCD0, core's `setup_head_parts`) sets on the material instance `own` of
/// the mesh node `node`: the tint mask of a call that names the node (`AnimBase::SetTintMask` 0x00A5D210,
/// `mml_tTintMask`) and the colours of each call whose name stands for it (core's `tint_mask_colour_nodes`, 0x00A5D070;
/// `mml_vTintMaskColours` whole, `AnimBase::SetTintMaskColors` 0x00A604A0), a later call's over an earlier's.
/// `has_node` is whether the model has a node of that name. The answer is the mask set, if any, and whether colours
/// were.
fn setup_head_parts_on_node<'a>(
    setup: &'a paragon_core::animation::character::HeadPartsSetup,
    node: &str,
    has_node: impl Fn(&str) -> bool,
    own: &mut Cow<'_, MorphNodeParameters>,
) -> (Option<&'a str>, bool) {
    use paragon_core::animation::character::tint_mask_colour_nodes;
    let mask = setup.masks.iter().rfind(|(name, _)| name.eq_ignore_ascii_case(node));
    if let Some((_, file)) = mask {
        own.to_mut().insert(
            (ParameterKind::Texture, "mml_ttintmask".to_owned()),
            MorphValue::Texture(file.clone()),
        );
    }
    let colours = setup.colours.iter().rfind(|(name, _)| {
        tint_mask_colour_nodes(name, &has_node)
            .iter()
            .any(|n| n.eq_ignore_ascii_case(node))
    });
    if let Some((_, block)) = colours {
        own.to_mut().insert(
            (ParameterKind::Vector4Array, "mml_vtintmaskcolours".to_owned()),
            MorphValue::Vectors(block.to_vec()),
        );
    }
    (mask.map(|(_, file)| file.as_str()), colours.is_some())
}

/// Whether the mesh node `node` is one of a head part's (core's `HEAD_PART_NAMES`, each a numbered run:
/// `tint_mask_colour_nodes`). `has_node` is whether the model has a node of that name.
fn is_head_part_node(node: &str, has_node: impl Fn(&str) -> bool) -> bool {
    use paragon_core::animation::character::{HEAD_PART_NAMES, tint_mask_colour_nodes};
    HEAD_PART_NAMES.iter().any(|part| {
        tint_mask_colour_nodes(part, &has_node)
            .iter()
            .any(|n| n.eq_ignore_ascii_case(node))
    })
}

/// Equipment and skin blocks carry authored colours. The inherited mask is already in draw space.
fn equipment_tint_mask(
    inherited: [Vec4; 10],
    authored: Option<[Vec4; 10]>,
    skin: Option<[[f32; 4]; 4]>,
    vanilla_gamma: bool,
) -> [Vec4; 10] {
    let mut tint = authored.map_or(inherited, |tint| tint_mask_in_mode(tint, vanilla_gamma));
    if let Some(mut block) = skin {
        if !vanilla_gamma {
            for value in &mut block[2..] {
                let colour = Vec4::from_array(*value);
                *value = srgb_to_linear_rgb(colour.truncate()).extend(colour.w).to_array();
            }
        }
        let mut colours = tint.map(|value| value.to_array());
        copy_tint_block_to_tint_mask_colors(&mut colours, block);
        tint = colours.map(Vec4::from_array);
    }
    tint
}

/// Whether an item's tint block tints the mesh node `node`: a block names one mesh. `slot` is the appearance slot of an
/// item that names its block so; an item with none (a weapon's tint) is the whole part's.
fn tint_block_names(slot: Option<usize>, nodes: &[paragon_assets::Node], node: &str) -> bool {
    let Some(slot) = slot else { return true };
    let has = |n: &str| nodes.iter().any(|x| x.name.eq_ignore_ascii_case(n));
    // ApplyMaterialOverrides 0x00A5DEC0 looks the block's name up among the part's nodes (`<chest>` is the first of
    // ArmorM1, RobeM1 and ClothesM1 the model has, the loop 0x00A5DF39..0x00A5DF5E) and tints that node alone, none
    // where it finds none.
    let named = paragon_core::animation::character::tinted_node(slot, has); // 0x00A5DEC0
    named.is_some_and(|n| n.eq_ignore_ascii_case(node))
}

#[cfg(test)]
mod tint_block_tests {
    use super::{equipment_tint_mask, tint_block_names};
    use bevy::prelude::*;

    #[test]
    fn equipment_tint_decodes_authored_rgb_only_in_hdr() {
        let colour = Vec4::new(0.5, 0.25, 1.5, -0.0);
        let authored = [colour; 10];
        let legacy = equipment_tint_mask([Vec4::ZERO; 10], Some(authored), None, true);
        for (actual, authored) in legacy.into_iter().zip(authored) {
            assert_eq!(
                actual.to_array().map(f32::to_bits),
                authored.to_array().map(f32::to_bits)
            );
        }
        let hdr = equipment_tint_mask([Vec4::ZERO; 10], Some(authored), None, false);
        assert_eq!(hdr[..2], authored[..2]);
        for value in &hdr[2..] {
            assert!(
                value
                    .truncate()
                    .abs_diff_eq(Vec3::new(0.21404114, 0.05087609, 2.5371552), 1e-6)
            );
            assert_eq!(value.w.to_bits(), colour.w.to_bits());
        }
    }

    #[test]
    fn skin_tint_decodes_new_colours_without_decoding_the_inherited_mask_again() {
        let inherited = [Vec4::new(0.21404114, 0.25, 0.5, 1.0); 10];
        let skin = [
            [0.0, 0.0, 0.0, -0.0],
            [0.0, 0.0, 0.0, 0.75],
            [0.5, 0.25, 1.0, 0.4],
            [0.25, 0.5, 1.0, 0.8],
        ];
        for vanilla_gamma in [true, false] {
            let tint = equipment_tint_mask(inherited, None, Some(skin), vanilla_gamma);
            assert_eq!(tint[2..8], inherited[2..8]);
            assert_eq!(tint[0].truncate(), inherited[0].truncate());
            assert_eq!(tint[0].w.to_bits(), (-0.0_f32).to_bits());
            assert_eq!(tint[1].w, 0.75);
            let expected = if vanilla_gamma {
                Vec4::from_array(skin[2])
            } else {
                Vec4::new(0.21404114, 0.05087609, 1.0, 0.4)
            };
            assert!(tint[8].abs_diff_eq(expected, 1e-6));
            assert_eq!(tint[9].w, 0.8);
        }
    }

    fn node(name: &str) -> paragon_assets::Node {
        paragon_assets::Node {
            name: name.to_owned(),
            kind: String::new(),
            parent: None,
            translation: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: 1.0,
            bone: None,
            mesh: None,
            trail: None,
        }
    }

    /// ApplyMaterialOverrides (0x00A5DEC0): `<chest>` is the first of ArmorM1, RobeM1 and ClothesM1 the model has.
    #[test]
    fn a_chest_block_tints_the_first_chest_node_the_model_has() {
        let nodes = [node("RobeM1"), node("ClothesM1"), node("GlovesM1")];
        assert!(tint_block_names(Some(0), &nodes, "robem1"));
        assert!(!tint_block_names(Some(0), &nodes, "ClothesM1"));
        assert!(!tint_block_names(Some(0), &nodes, "GlovesM1"));
    }

    /// The exe's lookup finds no node and the block is applied to none: the part is not tinted as a whole.
    #[test]
    fn a_block_whose_node_the_model_lacks_tints_nothing() {
        let nodes = [node("ArmorM1")];
        assert!(!tint_block_names(Some(1), &nodes, "ArmorM1"));
        assert!(!tint_block_names(Some(5), &nodes, "ArmorM1"));
    }

    #[test]
    fn an_item_with_no_slot_tints_the_whole_part() {
        assert!(tint_block_names(None, &[node("Any")], "Any"));
    }
}
