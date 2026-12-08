//! A model's node tree spawned: its skeleton, mesh nodes, morph nodes' parameters, levels of detail, head parts
//! and tints.

use crate::convert;
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::world::level::lights::ObjectLighting;
use crate::world::level::loader::Loader;
use crate::world::level::mesh::apply_morph_vertices;
use crate::world::level::quat;
use bevy::mesh::skinning::{SkinnedMesh, SkinnedMeshInverseBindposes};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use paragon_assets::Index;
use paragon_core::animation::character::{is_stump, takes_morph_skin};

/// The bones of a character's skeleton by name in lower case: what its other parts are skinned
/// to; and the vertices a head's morph places again, by mesh node name in lower case.
#[derive(Default)]
pub(super) struct Assembly {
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
    pub(super) heraldry: Option<String>,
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
    let Some(model) = loader.model(file) else {
        return 0;
    };
    let (mesh_file, nodes, bones) = {
        let _phase = paragon_assets::profile::phase("model nodes/bones (shim)");
        (model.mesh_file(), model.nodes(), model.bones())
    };
    // Its crust hooks' ids (MMHNodeCrustHookID), where it has any: what a crust effect's own hooks
    // follow (vfx.rs). The model reader doesn't give them; core's effect reader reads any model.
    let hooks: Vec<Option<u8>> = if nodes.iter().any(|n| n.kind == "crst") {
        loader
            .install
            .read(&format!("{}.mmh", file.to_ascii_lowercase()))
            .and_then(|bytes| paragon_assets::Effect::parse(&bytes))
            .map_or_default(|e| e.items.iter().map(|i| i.crust_hook).collect())
    } else {
        Vec::new()
    };
    // The model's Object is flagged 0x10000 by any prop-class mesh, and the area's ambient reaches all of its meshes.
    let flagged = ObjectLighting {
        lamps: lighting.lamps.clone(),
        ambient: lighting.ambient,
        probe: lighting.probe,
        owner_prop: loader.owner_prop(&nodes),
    };
    let lighting = &flagged;
    let mut rest: Vec<Mat4> = Vec::with_capacity(nodes.len());
    let mut entities: Vec<Entity> = Vec::with_capacity(nodes.len());
    for node in &nodes {
        let local = Transform {
            translation: Vec3::from_array(node.translation),
            rotation: quat(node.rotation),
            scale: Vec3::splat(node.scale),
        };
        let key = node.name.to_ascii_lowercase();
        assembly.written.entry(key.clone()).or_insert_with(|| node.name.clone());
        if let Some(p) = node.parent {
            assembly
                .parent_of
                .entry(key.clone())
                .or_insert_with(|| nodes[p].name.to_ascii_lowercase());
        }
        // The skin is bound to the bones' rest with the morph's offsets (the engine's rest, which
        // its skinning inverts), so an offset moves the pivot a clip turns a bone about, not the
        // vertices at rest: the morph's vertices are already where the face is.
        let bound = Transform {
            translation: local.translation + assembly.offsets.get(&key).copied().unwrap_or_default(),
            ..local
        };
        rest.push(node.parent.map_or(Mat4::IDENTITY, |p| rest[p]) * bound.to_matrix());
        if assembly.lower_head
            && node.bone.is_some()
            && let Some(&shared) = assembly.face_bones.get(&key)
        {
            entities.push(shared);
            continue;
        }
        if !skeleton
            && node.bone.is_some()
            && let Some(&shared) = assembly.bones.get(&key)
        {
            // A head part's bone rests where the head model has it, the morph's offset added.
            if assembly.head_part {
                let posed = Transform {
                    translation: local.translation + assembly.offsets.get(&key).copied().unwrap_or_default(),
                    ..local
                };
                commands.entity(shared).insert(posed);
                assembly.translations.insert(key, posed.translation);
            }
            entities.push(shared);
            continue;
        }
        let up = node.parent.and_then(|p| entities.get(p).copied()).unwrap_or(parent);
        let posed = Transform {
            translation: local.translation + assembly.offsets.get(&key).copied().unwrap_or_default(),
            ..local
        };
        let visibility = if is_stump(&node.name) {
            Visibility::Hidden
        } else {
            Visibility::default()
        };
        let mut entity = commands.spawn((Name::new(node.name.clone()), posed, visibility, ChildOf(up)));
        if let Some(Some(hook)) = hooks.get(entities.len()) {
            entity.insert(crate::creature::model_parts::CrustHook(*hook));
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
            assembly.face_bones.insert(key.clone(), entity.id());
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
            assembly.translations.insert(key.clone(), posed.translation);
            assembly
                .rest
                .insert(key.clone(), *rest.last().expect("this node's rest"));
            assembly.bones.insert(key, entity.id());
        }
        entities.push(entity.id());
    }
    let mut drawn = 0;
    for (i, node) in nodes.iter().enumerate() {
        if node.kind == "nclt"
            && let Some(cloth) = model.cloth(i)
        {
            if loader.spawn_cloth(&mut commands.entity(entities[i]), &cloth, lighting) {
                drawn += 1;
            }
            continue;
        }
        let Some(mesh) = &node.mesh else { continue };
        let Some((mut handle, _, _)) = loader.chunk(&mesh_file, &mesh.chunk, false) else {
            continue;
        };
        // The morph put on the mesh node (`apply_morph`, ObjectNodeMesh::ApplyMorph 0x0055B540, in its mode 0: a figure
        // is spawned anew, not unmorphed): its own parameters on the node's material instance (`apply_material_params`
        // 0x005696E0), and its places for the node where it has them, where they fit its chunk.
        let mut own = MorphNodeParameters::new();
        let takes_vertices = paragon_core::rendering::material_instance::apply_morph(
            true,
            assembly.parameters.get(&node.name.to_ascii_lowercase()),
            assembly
                .places
                .get(&node.name.to_ascii_lowercase())
                .is_some_and(|p| !p.is_empty()),
            Some(&mut own),
            false,
            paragon_core::rendering::material_instance::MORPH_MODE_APPLY,
        );
        // The head's setup on the node's material instance (CAppearance::SetupHeadParts 0x006BFCD0): its tint mask and
        // its tint block's colours, where the setup names the node. The part's own nodes stand for the model's.
        let has_node = |name: &str| nodes.iter().any(|x| x.name.eq_ignore_ascii_case(name));
        let (setup_mask, setup_colours) =
            setup_head_parts_on_node(&assembly.head_setup, &node.name, has_node, &mut own);
        if takes_vertices
            && let Some(original) = loader.meshes.get(&handle)
            && let Some(morphed) = apply_morph_vertices(&assembly.places, &node.name, original)
        {
            handle = loader.meshes.add(morphed);
        }
        // Char2.vsh (the Ch2 family, Character.mat's L2 and L3 semantics) skins by the first two of a vertex's four
        // bones only, their weights over their own sum (char2.vsh.asm lines 47-60: `mad r0.xyz, v3.x, r2, r1` over
        // v3.y's bone, then `rcp` of v3.x + v3.y); Char1.vsh takes all four.
        if mesh.bones_used.is_empty() {
            handle = loader.unskinned(&handle);
        }
        if !mesh.bones_used.is_empty() && loader.skins_two_bones(&mesh.material) {
            handle = loader.two_bone(&handle);
        }
        // A skinned mesh's bounds by its bones as they are posed (DynamicSkinnedMeshBounds, below), not its rest's:
        // with the rest's, a figure lying down (a corpse, the hero abed in a cut) lost its head to the frustum's
        // culling, the head's box standing 1.6 m over the creature's place while the clip had laid it on the floor
        // (#224).
        if !mesh.bones_used.is_empty()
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
            assembly.meshes.push(entities[i]);
        }
        let mut materials = loader.materials(&mesh.material, None, lighting);
        // A part's tint, on its face- and hair-shader surfaces: their colour baked into a texture
        // for the stand-in material both paths draw them with, until those families are ported.
        // The morph's own parameters for the mesh node (`own`, above) come first (its tint array is the toolset's
        // baking of the tint files, alpha's pair the skin's), the part's tint file after.
        let vector = |name: &str| {
            use paragon_core::rendering::material_instance::ParameterKind;
            [ParameterKind::Vector4Array, ParameterKind::Vector4]
                .into_iter()
                .find_map(|kind| match own.get(&(kind, name.to_ascii_lowercase())) {
                    Some(MorphValue::Vectors(v)) => Some(v.as_slice()),
                    _ => None,
                })
        };
        let tint = vector("mml_vTintMaskColours")
            .map(convert::tint_of)
            .or_else(|| assembly.tints.get(&file.to_ascii_lowercase()).copied())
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
                        .get(&node.name.to_ascii_lowercase())
                        .copied()
                        .or_else(|| {
                            vector("g_vFacialHairColour")
                                .and_then(|v| v.first())
                                .map(|v| Vec3::new(v[0], v[1], v[2]))
                        })
                        .unwrap_or(Vec3::ZERO),
                    facial_hair_weights: std::array::from_fn(|i| {
                        vector("g_vFacialHairWeights")
                            .and_then(|v| v.get(i))
                            .map_or(Vec4::ZERO, |v| Vec4::from_array(*v))
                    }),
                    age: std::array::from_fn(|i| {
                        vector("mml_fAgeBlendWeight")
                            .and_then(|v| v.get(i))
                            .map_or(Vec4::ZERO, |v| Vec4::from_array(*v))
                    }),
                    tattoo: {
                        let mut parameters = vector("mml_vTattooParameters").map_or_default(<[_]>::to_vec);
                        if let Some(block) = assembly.tattoo_colours
                            && node.name.eq_ignore_ascii_case("facem1")
                        {
                            paragon_core::animation::character::apply_tattoo_tint_parameters(&mut parameters, block);
                        }
                        std::array::from_fn(|i| parameters.get(i).map_or(Vec4::ZERO, |v| Vec4::from_array(*v)))
                    },
                },
                &own,
                lighting,
            )
        {
            materials.vanilla = Vanilla::Character(tinted);
        } else if let Vanilla::Character(made) = &materials.vanilla
            && let item = assembly.item_tints.get(&file.to_ascii_lowercase()).filter(|_| {
                tint_block_names(
                    assembly.item_slots.get(&file.to_ascii_lowercase()).copied(),
                    &nodes,
                    &node.name,
                )
            })
            && let skin = if takes_morph_skin(&node.name, |n| nodes.iter().any(|x| x.name.eq_ignore_ascii_case(n))) {
                assembly.morph_skin.or(assembly.skin)
            } else {
                assembly.skin
            }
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
            // An item's own tint (its material's .tnt) over the character shader's defaults, the
            // skin's in its alpha slot.
            let mut tint = setup_tint.or(item.copied()).unwrap_or(tinted.params.tint_mask);
            // The tint mask the setup gave the node (AnimBase::SetTintMask 0x00A5D210); a file the install lacks
            // leaves the material's.
            if let Some(mask) = &setup_mask
                && let Some(image) = loader.material_texture(&mesh.material, "mml_ttintmask", mask)
            {
                tinted.tint_mask = image;
            }
            if let Some(skin) = skin {
                use paragon_core::animation::character::{
                    TINT_BLOCK_DEFAULT_COLOUR, TINT_MASK_SKIN_LABELS, copy_tint_block_to_tint_mask_colors,
                };
                let block = TINT_MASK_SKIN_LABELS
                    .map(|label| convert::tint_label(&skin, label).map_or(TINT_BLOCK_DEFAULT_COLOUR, |v| v.to_array()));
                let mut colours = tint.map(|v| v.to_array());
                copy_tint_block_to_tint_mask_colors(&mut colours, block);
                tint = colours.map(Vec4::from_array);
            }
            tinted.params.tint_mask = tint;
            // Read by Weapon1.psh alone (`character_material`); a heraldry row with no texture leaves the material's.
            if let Some(name) = assembly.heraldry.as_deref()
                && let Some(map) = loader.material_texture(&mesh.material, "mml_theraldrymap", name)
            {
                tinted.noise = map;
            }
            materials.vanilla = Vanilla::Character(loader.characters.add(tinted));
        }
        // Face0.psh's self-shadow about the head bone; Face2.psh (`family.x` 1) has none.
        let face_head = match &materials.vanilla {
            Vanilla::Character(h)
                if loader
                    .characters
                    .get(h)
                    .is_some_and(|m| m.params.variant.x == 4.0 && m.params.family.x == 0.0) =>
            {
                assembly
                    .bones
                    .get("head")
                    .map(|&head| crate::render::material::character::FaceHead {
                        head,
                        material: h.clone(),
                    })
            }
            _ => None,
        };
        // HairAlpha.mat's hair cards: passes 2 to 4 are further draws of the mesh (`hair_passes`), a child of the first
        // in its place each.
        let edges = match &materials.vanilla {
            Vanilla::Character(h) => {
                let later = loader.later_passes(&mesh.material);
                loader.hair_passes(h, &later)
            }
            _ => Vec::new(),
        };
        // The families that read the gore map by the model-space places (`creature/gore.rs`): the body's, not the
        // hair's, eyes' or face's (a face reads it by the UV alone).
        if let Vanilla::Character(h) = &materials.vanilla
            && loader
                .characters
                .get(h)
                .is_some_and(|m| !matches!(m.params.variant.x as u8, 3 | 4 | 6 | 7 | 8))
        {
            handle = loader.gore_coordinates(&handle);
        }
        let cut_away = node.mesh.as_ref().is_some_and(|m| m.cut_away);
        let mut entity = commands.entity(entities[i]);
        entity.insert((Mesh3d(handle.clone()), materials));
        if node.mesh.as_ref().is_some_and(|m| {
            paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                paragon_core::rendering::shadow_partition::CasterSource::Model,
                m.casts_shadow,
            )
        }) {
            entity.insert(crate::render::shadow::CastsShadow);
        }
        if cut_away {
            entity.insert(crate::camera::cutoff::CutAway);
        }
        if let Some(face_head) = face_head {
            entity.insert(face_head);
        }
        let edges: Vec<Entity> = edges
            .into_iter()
            .enumerate()
            .map(|(at, pass)| {
                let mut over = commands.spawn((
                    Name::new(format!("{} pass {}", node.name, at + 2)),
                    Transform::default(),
                    Visibility::default(),
                    ChildOf(entities[i]),
                    Mesh3d(handle.clone()),
                    PathMaterials {
                        vanilla: Vanilla::Character(pass),
                        instance: None,
                    },
                ));
                if cut_away {
                    over.insert(crate::camera::cutoff::CutAway);
                }
                over.id()
            })
            .collect();
        if mesh.bones_used.is_empty() {
            continue;
        }
        let (mut joints, mut inverse) = (Vec::new(), Vec::new());
        for &bone in &mesh.bones_used {
            let joint = usize::try_from(bone)
                .ok()
                .and_then(|b| bones.get(b).copied().flatten())
                .unwrap_or(i);
            joints.push(entities[joint]);
            inverse.push(rest[joint].inverse() * rest[i]);
        }
        let skin = SkinnedMesh {
            inverse_bindposes: bindposes.add(SkinnedMeshInverseBindposes::from(inverse)),
            joints,
        };
        // The edges' draw skins by the same bones: its place is the mesh node's own.
        for drawn_as in std::iter::once(entities[i]).chain(edges) {
            commands
                .entity(drawn_as)
                .insert((skin.clone(), bevy::camera::visibility::DynamicSkinnedMeshBounds));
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
pub(super) fn morph_node_parameters(read: &paragon_assets::MorphParameters) -> MorphNodeParameters {
    use paragon_core::rendering::material_instance::ParameterKind;
    let mut node = MorphNodeParameters::new();
    for (name, value) in &read.floats {
        node.insert(
            (ParameterKind::Float, name.to_ascii_lowercase()),
            MorphValue::Float(*value),
        );
    }
    for (name, vectors) in read.vectors.iter().filter(|(_, v)| !v.is_empty()) {
        let kind = if vectors.len() <= MORPH_VECTOR4_MOST {
            ParameterKind::Vector4
        } else {
            ParameterKind::Vector4Array
        };
        node.insert((kind, name.to_ascii_lowercase()), MorphValue::Vectors(vectors.clone()));
    }
    for (name, texture) in read.textures.iter().filter(|(_, t)| !t.is_empty()) {
        node.insert(
            (ParameterKind::Texture, name.to_ascii_lowercase()),
            MorphValue::Texture(texture.clone()),
        );
    }
    node
}

/// Whether a part's file at a level of detail can be drawn as the game draws it: each of its meshes' materials drawn by
/// a family the vanilla path has (the Ch2 family, Face2.psh, Hair2.psh); a part with one that is not is drawn with its
/// level 0 file at every distance.
pub(super) fn lod_drawable(loader: &mut Loader, file: &str) -> bool {
    let Some(model) = loader.model(file) else {
        return false;
    };
    model.nodes().iter().filter_map(|n| n.mesh.as_ref()).all(|mesh| {
        let lower = mesh.material.to_ascii_lowercase();
        let key = lower.strip_suffix(".mao").unwrap_or(&lower).to_owned();
        loader.object(&key).is_none_or(|o| {
            !matches!(o.vertex_shader.as_str(), "char2.vsh" | "hair2.vsh")
                || paragon_core::rendering::material_instance::character_variant(&o.pixel_shader).is_some()
                || matches!(o.pixel_shader.as_str(), "face2.psh" | "hair2.psh")
        })
    })
}

/// Each mesh of a part's files with the levels of detail it is drawn at: a level's own file where it was spawned
/// (`files`, level 0's first), else level 0's; none of them at a level its holder does not draw the part at
/// (`undrawn`, where `lod_file` answers no file: 0x00A67BE0's -1).
pub(super) fn lod_masks(
    install: &Index,
    undrawn: &paragon_core::rendering::model_node::LodUndrawn,
    model: &str,
    files: Vec<(String, Vec<Entity>)>,
) -> Vec<(Entity, u8)> {
    let chosen: Vec<(usize, usize)> = [0, 2, 3]
        .into_iter()
        .filter_map(|lod| {
            let file = crate::creature::character::lod_file(install, undrawn, model, lod)?;
            Some((lod, files.iter().position(|(f, _)| *f == file).unwrap_or(0)))
        })
        .collect();
    files
        .into_iter()
        .enumerate()
        .flat_map(|(at, (_, meshes))| {
            let levels = chosen.iter().filter(|(_, c)| *c == at).fold(0u8, |m, (lod, _)| {
                m | paragon_core::rendering::model_node::level_bit(*lod)
            });
            meshes.into_iter().map(move |mesh| (mesh, levels))
        })
        .collect()
}

/// What `CAppearance::SetupHeadParts` (0x006BFCD0, core's `setup_head_parts`) sets on the material instance `own` of
/// the mesh node `node`: the tint mask of a call that names the node (`AnimBase::SetTintMask` 0x00A5D210,
/// `mml_tTintMask`) and the colours of each call whose name stands for it (core's `tint_mask_colour_nodes`, 0x00A5D070;
/// `mml_vTintMaskColours` whole, `AnimBase::SetTintMaskColors` 0x00A604A0), a later call's over an earlier's.
/// `has_node` is whether the model has a node of that name. The answer is the mask set, if any, and whether colours
/// were.
fn setup_head_parts_on_node(
    setup: &paragon_core::animation::character::HeadPartsSetup,
    node: &str,
    has_node: impl Fn(&str) -> bool,
    own: &mut MorphNodeParameters,
) -> (Option<String>, bool) {
    use paragon_core::animation::character::tint_mask_colour_nodes;
    use paragon_core::rendering::material_instance::ParameterKind;
    let mut mask = None;
    for (name, file) in &setup.masks {
        if name.eq_ignore_ascii_case(node) {
            own.insert(
                (ParameterKind::Texture, "mml_ttintmask".to_owned()),
                MorphValue::Texture(file.clone()),
            );
            mask = Some(file.clone());
        }
    }
    let mut colours = false;
    for (name, block) in &setup.colours {
        if tint_mask_colour_nodes(name, &has_node)
            .iter()
            .any(|n| n.eq_ignore_ascii_case(node))
        {
            own.insert(
                (ParameterKind::Vector4Array, "mml_vtintmaskcolours".to_owned()),
                MorphValue::Vectors(block.to_vec()),
            );
            colours = true;
        }
    }
    (mask, colours)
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
    use super::tint_block_names;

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
