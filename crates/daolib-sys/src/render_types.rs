//! The rendering formats as the renderer takes them: meshes (`.msh`), model hierarchies (`.mmh`), rooms (`.rml`) and
//! their animation trees (`.anb`), material objects (`.mao`), pictures and cube maps (`.dds`), room layouts
//! (`_ll.mmh`), the material definitions with their states, shaders and draw-order program (`materials.erf`,
//! `states.erf`, `shaders.erf`, `subqueuefiles.erf`), and level layouts (`.arl`). Each is read in Rust by
//! `paragon_formats` and handed out as DAOLib's shim handed it out (native/daolib_shim.cpp, "Meshes" to "Level
//! layouts" and "dl_cube_decode"), names and conversions alike.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicI32, Ordering};
use std::sync::{Arc, Mutex};

use paragon_formats::level::{layout as fmt_level, lights as fmt_lights, room as fmt_room};
use paragon_formats::material_definition::{self as mat, Definition, Kind, Technique};
use paragon_formats::material_state as sta;
use paragon_formats::submission_program as sub;
use paragon_formats::{anb, ctab, dds, erf, mao as fmt_mao, mesh as fmt_mesh, model as fmt_model};

use crate::{Error, Result, mip_skip, profile};

/// A float as C's `%.9g` writes it (the shim's `snprintf`): nine significant digits, which give a float back whole,
/// the trailing zeros dropped, the exponent's form below 1e-4 and from 1e9.
fn g9(value: f32) -> String {
    /// `%.9g`'s precision.
    const DIGITS: i32 = 9;
    let v = f64::from(value);
    if v.is_nan() {
        return if v.is_sign_negative() { "-nan" } else { "nan" }.to_owned();
    }
    if v.is_infinite() {
        return if v.is_sign_negative() { "-inf" } else { "inf" }.to_owned();
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    let scientific = format!("{v:.prec$e}", prec = (DIGITS - 1) as usize);
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trimmed = |s: &str| -> String {
        if s.contains('.') {
            s.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            s.to_owned()
        }
    };
    if (-4..DIGITS).contains(&exponent) {
        let fixed = format!("{v:.prec$}", prec = (DIGITS - 1 - exponent) as usize);
        trimmed(&fixed)
    } else {
        let sign = if exponent < 0 { '-' } else { '+' };
        format!("{}e{sign}{:02}", trimmed(mantissa), exponent.abs())
    }
}

/// Floats as the shim joins them: each `%.9g`, separated by spaces.
fn joined(values: impl IntoIterator<Item = f32>) -> String {
    let mut text = String::new();
    for v in values {
        if !text.is_empty() {
            text.push(' ');
        }
        text.push_str(&g9(v));
    }
    text
}

/// D3DDECLUSAGE: what a vertex element is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Usage {
    Position = 0,
    BlendWeight = 1,
    BlendIndices = 2,
    Normal = 3,
    TexCoord = 5,
    Tangent = 6,
    Binormal = 7,
    Color = 10,
}

impl Usage {
    fn of(self) -> fmt_mesh::Usage {
        match self {
            Self::Position => fmt_mesh::Usage::Position,
            Self::BlendWeight => fmt_mesh::Usage::BlendWeight,
            Self::BlendIndices => fmt_mesh::Usage::BlendIndices,
            Self::Normal => fmt_mesh::Usage::Normal,
            Self::TexCoord => fmt_mesh::Usage::TexCoord,
            Self::Tangent => fmt_mesh::Usage::Tangent,
            Self::Binormal => fmt_mesh::Usage::Binormal,
            Self::Color => fmt_mesh::Usage::Color,
        }
    }
}

/// A model's mesh (`.msh`): its chunks, each with its vertex declaration, vertices and indices.
pub struct Mesh(fmt_mesh::Mesh);

impl Mesh {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Mesh::parse");
        fmt_mesh::read(bytes)
            .map(Self)
            .map_err(|e| Error(format!("not a mesh file: {e}")))
    }

    fn chunk(&self, chunk: u32) -> Option<&fmt_mesh::Chunk> {
        self.0.chunks.get(chunk as usize)
    }

    pub fn chunk_count(&self) -> u32 {
        self.0.chunks.len() as u32
    }

    pub fn chunk_name(&self, chunk: u32) -> String {
        self.chunk(chunk).map_or_default(|c| c.name.clone())
    }

    pub fn vertex_count(&self, chunk: u32) -> u32 {
        self.chunk(chunk).map_or(0, |c| c.vertex_count)
    }

    /// An element's value per vertex as four floats, or None if the chunk has none.
    pub fn floats(&self, chunk: u32, usage: Usage, usage_index: u8) -> Option<Vec<[f32; 4]>> {
        let c = self.chunk(chunk)?;
        let element = c.find(usage.of(), usage_index)?;
        c.floats(element).filter(|v| v.len() == c.vertex_count as usize)
    }

    /// The chunk's box as the file keeps it (the least corner, the most), none where the chunk has none.
    pub fn bounds(&self, chunk: u32) -> Option<([f32; 3], [f32; 3])> {
        self.chunk(chunk)?.bounds.map(|b| (b.box_min, b.box_max))
    }

    /// An element's D3DDECLTYPE, or None if the chunk has none.
    pub fn format(&self, chunk: u32, usage: Usage, usage_index: u8) -> Option<u8> {
        Some(self.chunk(chunk)?.find(usage.of(), usage_index)?.format as u8)
    }

    pub fn blend_indices(&self, chunk: u32) -> Option<Vec<[i16; 4]>> {
        let c = self.chunk(chunk)?;
        let element = c.find(fmt_mesh::Usage::BlendIndices, 0)?;
        c.shorts(element).filter(|v| v.len() == c.vertex_count as usize)
    }

    /// The chunk's triangles, three indices each into its own vertices.
    pub fn indices(&self, chunk: u32) -> Result<Vec<u32>> {
        let c = self
            .chunk(chunk)
            .ok_or_else(|| Error(format!("the mesh has no chunk {chunk}")))?;
        let indices = c.indices();
        if indices.len() == c.index_count as usize {
            Ok(indices)
        } else {
            Err(Error("the chunk's indices stop short".into()))
        }
    }
}

/// A cloth's attachment (core's model::ClothAttachment), as `PhysicsCloth::AttachToShapes` (0x008304F0) reads it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClothAttachment {
    /// MMHClothAttachmentType: 1 in the banners.
    pub kind: u32,
    /// MMHClothAttachmentVertexID, None for the file's null.
    pub vertex: Option<u32>,
    /// MMHClothAttachmentFlagTwoWayAttachment: bit 0 of the flags handed to PhysX.
    pub two_way: bool,
    /// MMHClothAttachmentFlagTearableAttachment: bit 1 of those flags.
    pub tearable: bool,
    /// MMHClothAttachmentShapeName: the object's shape a type-2 or type-3 attachment names, "" for none.
    pub shape: String,
    /// MMHClothAttachmentLocalPos: where in that shape's frame a type-3 vertex is attached, where the file has one.
    pub local_position: Option<[f32; 3]>,
}

/// A cloth node's cloth (core's model::Cloth): the parts of PhysX 2.x's NxClothDesc the simulation uses, with the mesh
/// at rest in the node's frame.
#[derive(Clone, Debug)]
pub struct Cloth {
    /// MMHMaterialObject, the .mao with no extension.
    pub material: String,
    pub stretching_stiffness: f32,
    pub bending_stiffness: f32,
    pub damping: f32,
    pub density: f32,
    pub solver_iterations: u32,
    pub external_acceleration: [f32; 3],
    /// The flag fields as bits, see [`Cloth::GRAVITY`] and the others.
    pub flags: u32,
    pub positions: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
    pub attachments: Vec<ClothAttachment>,
}

impl Cloth {
    pub const GRAVITY: u32 = 1 << 5;
    pub const BENDING: u32 = 1 << 6;
    pub const DAMPING: u32 = 1 << 8;
}

/// A node of a model's tree.
#[derive(Clone, Debug)]
pub struct Node {
    pub name: String,
    pub kind: String,
    pub parent: Option<usize>,
    pub translation: [f32; 3],
    pub rotation: [f32; 4],
    pub scale: f32,
    pub bone: Option<u32>,
    pub mesh: Option<MeshRef>,
    /// A weapon trail node's (wtrl) streak.
    pub trail: Option<WeaponTrail>,
}

/// A weapon trail node's material and how long a streak it draws (core's model::WeaponTrail).
#[derive(Clone, Debug, PartialEq)]
pub struct WeaponTrail {
    /// MMHMaterialObject, the .mao with no extension.
    pub material: String,
    /// MMHWeapontrailSegmentLength: the edge's length along the node's z, in metres.
    pub segment_length: f32,
    /// MMHWeapontrailDuration, in seconds.
    pub duration: f32,
    /// MMHUseVariationTint.
    pub use_variation_tint: bool,
}

/// A mesh node's chunk, material and bones.
#[derive(Clone, Debug)]
pub struct MeshRef {
    pub chunk: String,
    pub material: String,
    pub part: String,
    pub bones_used: Vec<i32>,
    /// MMHMeshCutAway: a mesh the area's cutoff fades and hides (a roof, an upper floor).
    pub cut_away: bool,
    /// MMHUseVariationTint: a visual effect's tint reaches this mesh's material (`Object::SetTint`, 0x00546700).
    pub use_variation_tint: bool,
    /// MMHMeshCastRuntimeShadow (6176): the mesh casts into the sun's shadow maps (`ReadMeshBlueprint` 0x00594F5A into
    /// the blueprint's +0x1A4, the node's casts-shadow slot 0x0055B450; DAOLib #322).
    pub casts_shadow: bool,
}

/// A model's hierarchy (`.mmh`): its nodes, their meshes, trails and cloths, and its bones.
pub struct Model(fmt_model::Hierarchy);

/// The material a node names, as the shim kept one per node: its mesh's, else its trail's, else its cloth's.
fn node_material(node: &fmt_model::Node) -> String {
    if let Some(mesh) = &node.mesh {
        mesh.material.clone()
    } else if let Some(trail) = &node.trail {
        trail.material.clone()
    } else if let Some(cloth) = &node.cloth {
        cloth.material.clone()
    } else {
        String::new()
    }
}

impl Model {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Model::parse");
        fmt_model::read(bytes)
            .map(Self)
            .map_err(|e| Error(format!("not a model hierarchy: {e}")))
    }

    pub fn name(&self) -> String {
        self.0.name.clone()
    }

    /// The .msh the model's chunks are in, as the file names it.
    pub fn mesh_file(&self) -> String {
        self.0.mesh_file.clone()
    }

    /// The nodes in the file's order, each before its children.
    pub fn nodes(&self) -> Vec<Node> {
        self.0
            .nodes
            .iter()
            .map(|n| {
                let mesh = n.mesh.as_ref().map(|m| MeshRef {
                    chunk: m.chunk.clone(),
                    material: m.material.clone(),
                    part: m.part.clone(),
                    bones_used: m.bones_used.clone(),
                    cut_away: m.cut_away,
                    use_variation_tint: m.use_variation_tint,
                    casts_shadow: m.casts_runtime_shadow,
                });
                let trail = n.trail.as_ref().map(|t| WeaponTrail {
                    material: node_material(n),
                    segment_length: t.segment_length,
                    duration: t.duration,
                    use_variation_tint: t.use_variation_tint,
                });
                Node {
                    name: n.name.clone(),
                    kind: n.kind.clone(),
                    parent: n.parent,
                    translation: n.translation,
                    rotation: n.rotation,
                    scale: n.scale.unwrap_or(1.0),
                    bone: n.bone,
                    mesh,
                    trail,
                }
            })
            .collect()
    }

    /// A cloth node's (nclt) cloth: its NxClothDesc, its attachments and its mesh at rest, in the node's frame. None
    /// for a node that is no cloth or whose mesh is not whole.
    pub fn cloth(&self, node: usize) -> Option<Cloth> {
        let n = self.0.nodes.get(node)?;
        let cloth = n.cloth.as_ref()?;
        let rest = cloth.rest.as_ref()?;
        let place = rest.find(fmt_mesh::Usage::Position, 0)?;
        let places = rest.floats(place)?;
        let coords = rest
            .find(fmt_mesh::Usage::TexCoord, 0)
            .and_then(|coord| rest.floats(coord))
            .unwrap_or_default();
        let indices = rest.indices();
        if places.len() != rest.vertex_count as usize || indices.len() != rest.index_count as usize {
            return None;
        }
        let positions = places.iter().map(|p| [p[0], p[1], p[2]]).collect();
        let uvs = (0..places.len())
            .map(|i| coords.get(i).map_or([0.0, 0.0], |t| [t[0], t[1]]))
            .collect();
        let attachments = cloth
            .attachments
            .iter()
            .map(|a| ClothAttachment {
                kind: a.kind,
                vertex: (a.vertex != u32::MAX).then_some(a.vertex),
                two_way: a.two_way,
                tearable: a.tearable,
                shape: a.shape.clone(),
                local_position: a.local_position,
            })
            .collect();
        Some(Cloth {
            material: node_material(n),
            stretching_stiffness: cloth.stretching_stiffness,
            bending_stiffness: cloth.bending_stiffness,
            damping: cloth.damping_coefficient,
            density: cloth.density,
            solver_iterations: cloth.solver_iterations,
            external_acceleration: cloth.external_acceleration,
            flags: cloth.flags,
            positions,
            uvs,
            indices,
            attachments,
        })
    }

    /// Each bone's node, None for a bone no node carries.
    pub fn bones(&self) -> Vec<Option<usize>> {
        self.0.bones().collect()
    }
}

/// A lightmapped part of a placed model.
#[derive(Clone, Debug)]
pub struct LightmapPart {
    pub part: String,
    pub atlas: String,
    /// u and v offset, u and v scale into the atlas.
    pub offset_scale: [f32; 4],
}

/// A model placed in a room.
#[derive(Clone, Debug)]
pub struct Placed {
    pub file: String,
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub scale: f32,
    pub parts: Vec<LightmapPart>,
    /// EnvModelInstanceID (3320, core's level::Placed::instanceId): the name part of its own lightmap where it has no
    /// atlas (DAOLib dev/MATERIALS.md, "The texture variant"); empty where the file gives none.
    pub instance_id: String,
    /// The values its emitters take by name (core's level::Placed::userParams, DAOLib #212), as
    /// "fire" = (1, 1, 1, 1), in the file's order; a name not given is (0, 0, 0, 1).
    pub user_params: Vec<(String, [f32; 4])>,
    /// EnvModelCutAwayOverride (core's level::Placed::cutAwayOverride, DAOLib #241): 0 none, 1 none of its meshes cut
    /// away, 2 all of them and its effects faded by the area's cutoff (DAOLib dev/CAMERA.md, "Object flag 8").
    pub cut_away_override: u8,
    /// EnvModelDefaultAnimation (3504, core's level::Placed::defaultAnimation, DAOLib #262): the node of its blend tree
    /// it plays from the start, a windmill's wheel turning (`fhec_windmillwhl_0.wind`); empty for none.
    pub default_animation: String,
    /// EnvModelBlendTreeName (3505, core's level::Placed::blendTree): that tree, `<this>.anb`, the room's own
    /// ([`RoomAnimTree`]); empty for none.
    pub blend_tree: String,
}

/// A node of a room's animation tree ([`RoomAnimTree::find`]): its clip, Speed and NoLoop.
#[derive(Clone, Debug, PartialEq)]
pub struct RoomAnimNode {
    /// The clip's file, `fhec_windmillwhl_0.wind.ani`.
    pub clip: String,
    pub speed: f32,
    pub no_loop: bool,
}

/// A room's animation tree (`<room>.anb`, XML).
pub struct RoomAnimTree(anb::RoomTree);

impl RoomAnimTree {
    /// A room's animation tree (`<room>.anb` in the level's rim, XML; core's anb::RoomTreeOf, DAOLib #262).
    pub fn parse(xml: &[u8]) -> Result<Self> {
        anb::read_room(xml)
            .map(Self)
            .map_err(|e| Error(format!("not a room animation tree: {e}")))
    }

    /// The node of a name, in any case (core's RoomTree::Find); none for a name no node with a clip has.
    pub fn find(&self, node: &str) -> Option<RoomAnimNode> {
        // The shim took the name as a C string: one with a NUL found nothing.
        if node.contains('\0') {
            return None;
        }
        self.0.find(node).map(|n| RoomAnimNode {
            clip: n.file.clone(),
            speed: n.speed,
            no_loop: n.no_loop,
        })
    }
}

/// A SpeedTree tree or grass placed in a room (core's level::PlacedTree, DAOLib #182), in the
/// room's space.
#[derive(Clone, Copy, Debug)]
pub struct PlacedTree {
    pub at: [f32; 3],
    pub turn: [f32; 4],
    pub scale: f32,
    /// Its model: an index into the level layout's trees ([`LevelLayout::trees`]).
    pub tree: i32,
    /// Red, green, blue, alpha.
    pub tint: [f32; 4],
    /// The engine's step of how far it is drawn, 0 to 3.
    pub draw_distance: i32,
}

/// A room's definition (`.rml`): its place, what it sees and opens onto, and its placed models and trees.
pub struct Room(fmt_room::Room);

impl Room {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Room::parse");
        fmt_room::read(bytes)
            .map(Self)
            .map_err(|e| Error(format!("not a room definition: {e}")))
    }

    /// The room's place and turn (x, y, z, w) in the level.
    pub fn transform(&self) -> ([f32; 3], [f32; 4]) {
        (self.0.at, self.0.turn)
    }

    /// The numbers of the rooms seen from this one.
    pub fn sees(&self) -> Vec<u32> {
        self.0.sees.clone()
    }

    /// The numbers of the rooms it opens onto (EnvRoomConnectivityList, 3099); empty in most levels.
    pub fn connects(&self) -> Vec<u32> {
        self.0.connects.clone()
    }

    /// EnvRoomLightVisList (3164, core's level::Room::lightVis, DAOLib #243): the rooms its lights reach besides its
    /// own; a single -1 reaches all. Empty where the file has none.
    pub fn light_vis(&self) -> Vec<i32> {
        self.0.light_vis.clone()
    }

    pub fn models(&self) -> Vec<Placed> {
        self.0
            .models
            .iter()
            .map(|placed| Placed {
                file: placed.file.clone(),
                at: placed.at,
                turn: placed.turn,
                scale: placed.scale,
                parts: placed
                    .parts
                    .iter()
                    .map(|p| LightmapPart {
                        part: p.part.clone(),
                        atlas: p.atlas.clone(),
                        offset_scale: p.offset_scale,
                    })
                    .collect(),
                instance_id: placed.instance_id.clone(),
                user_params: placed.user_params.iter().map(|p| (p.name.clone(), p.value)).collect(),
                cut_away_override: placed.cut_away_override,
                default_animation: placed.default_animation.clone(),
                blend_tree: placed.blend_tree.clone(),
            })
            .collect()
    }

    /// The room's SpeedTree trees and grass.
    pub fn trees(&self) -> Vec<PlacedTree> {
        self.0
            .trees
            .iter()
            .map(|t| PlacedTree {
                at: t.at,
                turn: t.turn,
                scale: t.scale,
                tree: t.tree,
                tint: t.tint,
                draw_distance: i32::from(t.draw_distance),
            })
            .collect()
    }
}

/// A texture in a material's slot.
#[derive(Clone, Debug)]
pub struct MaoTexture {
    pub slot: String,
    pub resource: String,
    /// RequiresID="true": a texture request, not a texture parameter (the builder's branch at 0x0050789C calls
    /// AddTextureRequest 0x00500DF0, which `paragon_core::rendering::material_instance::add_texture_request` is).
    pub requires_id: bool,
}

/// A material's parameter, as written.
#[derive(Clone, Debug)]
pub struct MaoParameter {
    pub kind: String,
    pub name: String,
    pub value: String,
}

/// A material object (`.mao`, XML): its definition, default semantic, textures and parameters.
pub struct Mao(fmt_mao::MaterialObject);

impl Mao {
    pub fn parse(text_bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Mao::parse");
        fmt_mao::read(text_bytes)
            .map(Self)
            .map_err(|e| Error(format!("not a material object: {e}")))
    }

    /// The material definition it uses: "Character.mat".
    pub fn material(&self) -> String {
        self.0.material.clone()
    }

    pub fn semantic(&self) -> String {
        self.0.default_semantic.clone()
    }

    pub fn textures(&self) -> Vec<MaoTexture> {
        self.0
            .textures
            .iter()
            .map(|t| MaoTexture {
                slot: t.slot.clone(),
                resource: t.resource.clone(),
                requires_id: t.requires_id,
            })
            .collect()
    }

    /// Each parameter: the element its value was written as, its name, and its value as the numbers in file order
    /// separated by spaces (`%.9g` each; a SoundType its whole number).
    pub fn parameters(&self) -> Vec<MaoParameter> {
        self.0
            .parameters
            .iter()
            .map(|p| MaoParameter {
                kind: p.value.element().to_owned(),
                name: p.name.clone(),
                value: match &p.value {
                    fmt_mao::Value::Float(v) => g9(*v),
                    fmt_mao::Value::Vector4(v) => joined(v.iter().copied()),
                    fmt_mao::Value::Vector4Array(groups) => joined(groups.iter().flatten().copied()),
                    fmt_mao::Value::Matrix4x4(m) => joined(m.iter().copied()),
                    fmt_mao::Value::SoundType(v) => v.to_string(),
                },
            })
            .collect()
    }
}

/// The side the loader's mip skip leaves of a DDS file's largest picture, as `Picture::decode`'s `side_most` (0: the
/// largest, nothing skipped). The block-compressed loader stops dropping while a halved side is not a multiple of 4
/// (0x0084BFA0's loop; an uncompressed file is taken alike, INFERRED: that loader, 0x0084B0xx's variants, is unread).
fn skipped_side(dds: &[u8], skip: u32) -> u32 {
    let word = |at: usize| {
        dds.get(at..at + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let (Some(height), Some(width)) = (word(12), word(16)) else {
        return 0;
    };
    let mut side = height.max(width);
    let (mut h, mut w) = (height, width);
    for _ in 0..skip {
        let (nh, nw) = (h / 2, w / 2);
        if nh == 0 || nw == 0 || nh % 4 != 0 || nw % 4 != 0 {
            break;
        }
        (h, w, side) = (nh, nw, nh.max(nw));
    }
    if (h, w) == (height, width) { 0 } else { side }
}

/// A texture's picture decoded to plain pixels: rows of red, green, blue, alpha from the top.
#[derive(Clone, Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Picture {
    /// Decodes a DDS file's largest picture less the texture quality's mip skip ([`mip_skip`]). With `normals`, a
    /// normal map in the game's layout (x in alpha, y in green) comes out as x, y, z in red, green and blue.
    pub fn decode(dds: &[u8], normals: bool) -> Result<Self> {
        let _phase = profile::phase("core Picture::decode");
        let side = skipped_side(dds, mip_skip());
        let decoded = dds::decode(dds, side).ok_or_else(|| Error("not a DDS file this reads".into()))?;
        let image = if normals { dds::normals(&decoded) } else { decoded };
        Ok(Self {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        })
    }
}

/// A cube map (core's dds::DecodeCube): its largest picture's side, and each face's pictures (red,
/// green, blue, alpha), largest first, in Direct3D's order: +X, -X, +Y, -Y, +Z, -Z.
#[derive(Clone, Debug)]
pub struct Cube {
    pub side: u32,
    pub faces: [Vec<Vec<u8>>; 6],
}

impl Cube {
    pub fn decode(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Cube::decode");
        let cube = dds::decode_cube(bytes).ok_or_else(|| Error("not a cube map this reads".into()))?;
        // As many pictures a face as the face with fewest has.
        let pictures = cube.faces.iter().map(Vec::len).min().unwrap_or(0);
        let side = if pictures == 0 { 0 } else { cube.faces[0][0].width };
        let faces = std::array::from_fn(|face| {
            cube.faces[face][..pictures]
                .iter()
                .map(|image| image.rgba.clone())
                .collect()
        });
        Ok(Self { side, faces })
    }
}

/// A point light of a room's layout, in the layout's space.
#[derive(Clone, Debug)]
pub struct Lamp {
    pub name: String,
    pub at: [f32; 3],
    pub colour: [f32; 3],
    pub radius: f32,
    /// Flicker as the engine's RandomWaveController takes it; a variation of 0 is steady.
    pub variation: f32,
    pub period: f32,
    pub period_delta: f32,
    pub is_static: bool,
    /// What it lights: 2 the level (an _ll layout's lamps), 1 figures alone (an _lc layout's).
    pub affect_domain: u8,
    pub can_be_occluded: bool,
    /// The blueprint's Version: 0 for most; 38 of the 9024 lamps of the install's room layouts are not (Version 1
    /// scores by its brightness, render-32 item 3).
    pub version: u8,
}

/// A light probe of a room's layout.
#[derive(Clone, Debug)]
pub struct Probe {
    pub at: [f32; 3],
    /// Its reflection cube's file.
    pub cube: String,
    /// Red, green and blue 4x4 irradiance matrices; all 0 where never baked.
    pub irradiance: [f32; 48],
}

/// A room's layout (`<level>_<room>_ll.mmh`): its lamps, ambient light and probes.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub lamps: Vec<Lamp>,
    pub ambient: Option<[f32; 3]>,
    pub probes: Vec<Probe>,
}

impl Layout {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core Layout::parse");
        let lights = fmt_lights::read(bytes).map_err(|e| Error(format!("not a GFF4 file: room layout: {e}")))?;
        Ok(Self {
            lamps: lights
                .lamps
                .into_iter()
                .map(|lamp| Lamp {
                    name: lamp.name,
                    at: lamp.at,
                    colour: lamp.colour,
                    radius: lamp.radius,
                    variation: lamp.variation,
                    period: lamp.period,
                    period_delta: lamp.period_delta,
                    is_static: lamp.is_static,
                    affect_domain: lamp.affect_domain,
                    can_be_occluded: lamp.can_be_occluded,
                    version: lamp.version,
                })
                .collect(),
            ambient: lights.ambient.map(|a| a.colour),
            probes: lights
                .probes
                .into_iter()
                .map(|probe| Probe {
                    at: probe.at,
                    cube: probe.cube,
                    irradiance: probe.irradiance,
                })
                .collect(),
        })
    }
}

/// The render states in the engine's order (core's `sta::DeviceState`).
pub const STATE_COUNT: usize = 51;
/// A stage's sampler states (core's `sta::SamplerType`).
pub const SAMPLER_STATE_COUNT: usize = 12;
/// The sampler stages.
pub const SAMPLER_STAGES: usize = 16;

const _: () = assert!(STATE_COUNT == sta::DEVICE_STATES);
const _: () = assert!(SAMPLER_STATE_COUNT == sta::SAMPLER_TYPES);
const _: () = assert!(SAMPLER_STAGES == sta::SAMPLER_STAGES);

/// A pass's effective render state (DAOLib #295, `sta::Effective`): the defaults' values with the pass's named ones
/// over them, each in the engine's own code (`sta::DeviceValue`, `sta::SamplerValue`), `None` where nothing sets it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenderState {
    /// By `sta::DeviceState`: 0 ZEnable, 3 ZWriteEnable, 5 SrcBlend, 6 DestBlend, 7 CullMode, 8 ZFunc, 11
    /// AlphaBlendEnable, 32 ColorWriteMask, 33 BlendOp, 47 SeparateAlphaBlendEnable, 48 SrcBlendAlpha, 49
    /// DestBlendAlpha, 50 BlendOpAlpha.
    pub device: [Option<u32>; STATE_COUNT],
    /// By stage, then `sta::SamplerType`: 0 AddressU, 1 AddressV, 2 AddressW, 3 MagFilter, 4 MinFilter, 5 MipFilter.
    pub samplers: [[Option<u32>; SAMPLER_STATE_COUNT]; SAMPLER_STAGES],
}

/// A parameter of a pass, with the definition's default.
#[derive(Clone, Debug)]
pub struct PassParameter {
    pub name: String,
    pub kind: String,
    /// As written ("0 0 1.5 1.5", "Default_Missing"); empty where the definition gives none.
    pub default: String,
    /// What the parameter holds where the material object gives none (ApplyParamDefaults, 0x005028C0): the numbers
    /// separated by spaces, a texture's default name; empty for an internal parameter.
    pub unset: String,
    /// Filled by the engine (a matrix, a shadow map), not by the material.
    pub internal: bool,
    /// For a texture its pass's pixel shader samples, its sampler there; `None` for any other parameter.
    pub sampler: Option<TextureSampler>,
}

/// A texture's sampler in a pass: the unit its pixel shader binds it to (its Stage, else the register its SamplerName
/// has in the shader: `MaterialPass::ResolveParameters` 0x00505150) and that unit's sampler states as the pass's state
/// sets them (core's `sta::Effective`, the state's entries by sampler name placed at the shader's units).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TextureSampler {
    pub unit: u8,
    /// By `sta::SamplerType` (0 AddressU, 1 AddressV, 2 AddressW, 3 MagFilter, 4 MinFilter, 5 MipFilter, 11
    /// BorderColor), each in the engine's code (`sta::SamplerValue`); `None` where nothing sets it.
    pub states: [Option<u32>; SAMPLER_STATE_COUNT],
}

/// The pass a material object draws with: its shaders, render state and parameters.
#[derive(Clone, Debug)]
pub struct Pass {
    pub vertex_shader: String,
    pub pixel_shader: String,
    pub state: String,
    pub render_class: String,
    pub parameters: Vec<PassParameter>,
}

/// A semantic of a material definition as the engine builds it (core's `mat::SemanticState`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SemanticState {
    pub name: String,
    /// The technique it draws with; empty where it draws nothing.
    pub technique: String,
    /// It has a name, a tree that is valid and a technique (`MaterialSemantic::Validate` 0x004F6CD0).
    pub valid: bool,
}

/// An archive opened from the install (core's `erf::Archive`): its directory read whole, an entry's bytes read from
/// the file when asked for.
struct Archive {
    directory: erf::Directory,
    file: Mutex<File>,
}

impl Archive {
    /// The archive at a path; none where it cannot be opened, its directory does not read, or its entries are
    /// enciphered or compressed (core's `Archive::Open` and `Readable`).
    fn open(path: &Path) -> Option<Self> {
        let mut file = File::open(path).ok()?;
        let mut head = Vec::with_capacity(erf::HEADER_SIZE_V22);
        (&mut file)
            .take(erf::HEADER_SIZE_V22 as u64)
            .read_to_end(&mut head)
            .ok()?;
        let header = erf::read_header(&head).ok()?;
        let mut whole = vec![0u8; header.directory_size()?];
        file.seek(SeekFrom::Start(0)).ok()?;
        file.read_exact(&mut whole).ok()?;
        let directory = erf::Directory::read(&whole).ok()?;
        directory.readable().then(|| Self {
            directory,
            file: Mutex::new(file),
        })
    }

    /// An entry's bytes by its name, in any case; none where there is no such entry or its bytes do not read.
    fn read(&self, name: &str) -> Option<Vec<u8>> {
        let entry = self.directory.find(name)?;
        let mut bytes = vec![0u8; usize::try_from(entry.size).ok()?];
        let mut file = self.file.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        file.seek(SeekFrom::Start(u64::from(entry.offset))).ok()?;
        file.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }
}

/// What has been read of an archive by lower-case name (none for a name that was not there or did not parse), kept
/// so an object's pass, group and state share one read.
type Cache<T> = Mutex<HashMap<String, Option<Arc<T>>>>;

/// The cached value of `key`, made by `make` at its first asking.
fn cached<T>(cache: &Cache<T>, key: String, make: impl FnOnce() -> Option<T>) -> Option<Arc<T>> {
    let mut cache = cache.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cache.entry(key).or_insert_with(|| make().map(Arc::new)).clone()
}

/// An install's material definitions (`packages/core/data/materials.erf`), with the render states (`states.erf`), the
/// compiled shaders' constant tables (`shaders.erf`) and the renderer's draw-order program (dadefaultsub in
/// `subqueuefiles.erf`) their passes need.
pub struct Materials {
    archive: Archive,
    /// VideoOptions.GraphicsDetailLevel, 0 to 3: the level SelectTechnique takes its blocks by.
    detail: AtomicI32,
    /// The draw-order program the camera draws through, the fallback where the file is missing or bad.
    program: sub::Program,
    states: Option<Archive>,
    shaders: Option<Archive>,
    definitions: Cache<Definition>,
    state_files: Cache<sta::State>,
    shader_tables: Cache<ctab::Table>,
}

/// Whether a technique's passes load, as MaterialTechnique::ValidatePasses (0x00506E40) asks: each pass's shaders are
/// found as resources by their name and ".fxo" in lower case (a name over 0x20 characters or not a valid resource
/// name finds nothing). A pass with an Effect runs its effect's stages and has no shader. With no `exists`, every
/// technique loads.
fn loads_of<'a>(exists: Option<&'a dyn Fn(&str) -> bool>) -> impl Fn(&Technique) -> bool + 'a {
    move |technique: &Technique| {
        let Some(exists) = exists else { return true };
        let found = |shader: &str| {
            if shader.is_empty() {
                return false;
            }
            let resource = format!("{shader}.fxo");
            if resource.len() > 0x20 || !sta::valid_resource_name(&resource) {
                return false;
            }
            exists(&resource.to_ascii_lowercase())
        };
        technique
            .passes
            .iter()
            .all(|pass| !pass.effect.is_empty() || (found(&pass.vertex_shader) && found(&pass.pixel_shader)))
    }
}

/// What a parameter a material object leaves out holds (ApplyParamDefaults 0x005028C0, dev/MATERIALS.md "What an
/// unset parameter holds"): a Float its Default, else 0; a Vector4f its Default's group when it has one, else zeros; a
/// Vector4fArray the Default's groups cut to the Size, else zeros; a Matrix4x4f its Default, else the identity; a
/// texture its Default's name, else nothing. Empty for an internal parameter, which the engine fills.
fn unset_value(p: &mat::Parameter) -> String {
    if p.internal {
        return String::new();
    }
    match p.kind_of() {
        Kind::Texture => p.default_value.clone().unwrap_or_default(),
        Kind::Float => g9(p.float_value()),
        Kind::Vector4 => joined(p.vector4_value()),
        Kind::Vector4Array => joined(p.vector4_array_value().into_iter().flatten()),
        Kind::Matrix => joined(p.matrix_value()),
        Kind::Unknown => String::new(),
    }
}

/// A parameter's type as the pass reports it: a Vector4f with a Size over 1 is an array to the engine (GetType 3,
/// 0x0050F0B0).
fn type_of(p: &mat::Parameter) -> String {
    if !p.internal && p.kind_of() == Kind::Vector4Array {
        "Vector4fArray".to_owned()
    } else {
        p.param_type.clone()
    }
}

fn nul_free(name: &str) -> Result<()> {
    if name.contains('\0') {
        Err(Error("a name with a NUL".into()))
    } else {
        Ok(())
    }
}

impl Materials {
    /// Opens an install's material definitions (packages/core/data/materials.erf).
    pub fn open(game: &Path) -> Result<Self> {
        let _phase = profile::phase("core Materials::open");
        let data: PathBuf = game.join("packages").join("core").join("data");
        let path = data.join("materials.erf");
        let archive =
            Archive::open(&path).ok_or_else(|| Error(format!("no readable materials.erf at {}", path.display())))?;
        // The renderer's program: dadefaultsub, in subqueuefiles.erf (DAOLib dev/EFFECTS.md, "The draw order").
        let program_text =
            Archive::open(&data.join("subqueuefiles.erf")).and_then(|queues| queues.read("dadefaultsub.sub.xml"));
        Ok(Self {
            archive,
            detail: AtomicI32::new(3),
            program: sub::read_or_fallback(program_text.as_deref()).program,
            states: Archive::open(&data.join("states.erf")),
            shaders: Archive::open(&data.join("shaders.erf")),
            definitions: Mutex::default(),
            state_files: Mutex::default(),
            shader_tables: Mutex::default(),
        })
    }

    /// Sets the graphics detail level, 0 to 3 (VideoOptions.GraphicsDetailLevel), the technique of a semantic is
    /// chosen by (3 until set). Shader model 3 is the device's.
    ///
    /// Takes `&self`: the level is held in an atomic, and the technique is chosen at each `pass` (the engine chooses
    /// again when the option changes, `SetGraphicsDetailLevel` 0x00458EB0 -> `MaterialManager::RebindMaterials`
    /// 0x004F7BF0).
    pub fn set_detail(&self, detail: i32) {
        self.detail.store(detail.clamp(0, 3), Ordering::Relaxed);
    }

    /// The level the techniques are chosen by now.
    pub fn detail(&self) -> i32 {
        self.detail.load(Ordering::Relaxed)
    }

    /// A definition by the name an object gives ("Static.mat"; the archive keeps "static.mat.xml"), read once; none
    /// where the archive has none or the text has no Material.
    fn definition_of(&self, name: &str) -> Option<Arc<Definition>> {
        cached(&self.definitions, name.to_ascii_lowercase(), || {
            mat::read(&self.archive.read(&format!("{name}.xml"))?)
        })
    }

    /// The definition the engine draws a material name with (MaterialManager::GetMaterial 0x004F8370, LoadMaterial
    /// 0x004F8150): a name whose ".xml" file name is over 32 characters or has a character outside 0-9 a-z A-Z _ - ( )
    /// . is Default_Missing.mat, and so is one that does not load (0x004F845A), unless it is that already.
    fn definition_or_missing(&self, name: &str) -> Option<Arc<Definition>> {
        let valid = name.len() + 4 <= 32 && sta::valid_resource_name(name);
        if valid && let Some(found) = self.definition_of(name) {
            return Some(found);
        }
        self.definition_of("Default_Missing.mat")
    }

    /// A state file read by the name a pass gives ("Clouds.sta"), as the loader does (0x004FC720): `file_name_for`.
    fn read_state(&self, name: &str) -> Option<Arc<sta::State>> {
        let states = self.states.as_ref()?;
        let file = sta::file_name_for(name);
        cached(&self.state_files, file.to_ascii_lowercase(), || {
            sta::read(&states.read(&file)?)
        })
    }

    /// The constant table of a shader a pass names ("Static1.psh"), read from its compiled file in shaders.erf by the
    /// name the loader gives it (the name and ".fxo"); none where there is none or it has no table.
    fn shader_table(&self, shader: &str) -> Option<Arc<ctab::Table>> {
        let shaders = self.shaders.as_ref()?;
        if shader.is_empty() {
            return None;
        }
        let file = format!("{shader}.fxo");
        if file.len() > 0x20 || !sta::valid_resource_name(&file) {
            return None;
        }
        let file = file.to_ascii_lowercase();
        cached(&self.shader_tables, file.clone(), || ctab::read(&shaders.read(&file)?))
    }

    /// The render state a pass draws under, given its state file's name ("Clouds.sta"): the defaults' values with the
    /// file's over them (core's `sta::Effective`). `None` where the file is not in states.erf.
    ///
    /// The file is found as `MaterialStateManager::Load` (0x004FC720) finds it (core's `sta::FileNameFor`): the name
    /// with ".xml" appended, or DefaultState.sta's file where that is over 0x20 characters or has a character outside
    /// 0-9 a-z A-Z _ - ( ) . (`IsValidResourceName` 0x004F7AA0). A file that is missing or does not parse gives `None`.
    pub fn state(&self, name: &str) -> Option<RenderState> {
        nul_free(name).ok()?;
        let defaults = self.read_state("DefaultState.sta")?;
        let pass = self.read_state(name)?;
        let values = sta::effective(&defaults, &pass, |_| None);
        Some(RenderState {
            device: values.device,
            samplers: values.sampler,
        })
    }

    /// Whether the install has the material definition ("Water.mat") and it parses; a pass that fails where this is
    /// true has no technique the engine draws.
    pub fn has_definition(&self, definition: &str) -> bool {
        nul_free(definition).is_ok() && self.definition_of(definition).is_some()
    }

    /// The renderer's draw-order program's groups (dadefaultsub), by id, in the order they are drawn.
    pub fn draw_groups(&self) -> Vec<String> {
        self.program.groups.iter().map(|g| g.id.clone()).collect()
    }

    /// The index in [`Self::draw_groups`] of the group the program draws a material object of this definition and
    /// semantic ("" for the definition's default) in, or `None` where no group takes it.
    pub fn draw_group(&self, definition: &str, semantic: &str) -> Option<usize> {
        nul_free(definition).ok()?;
        nul_free(semantic).ok()?;
        let def = self.definition_or_missing(definition)?;
        // The semantic the object is drawn with, as `pass_at` takes it.
        let chosen = (!semantic.is_empty())
            .then(|| def.semantic_named(semantic))
            .flatten()
            .or_else(|| def.default_semantic())?;
        // The node the program classifies: the semantic's RenderClass (a list of categories, split on commas and
        // spaces as ParseMaterialCategories does, 0x004F6B40), the material's and the semantic's names.
        let node = sub::Node {
            material: definition.to_owned(),
            semantic: chosen.name.clone(),
            semantics: def.semantics.iter().map(|s| s.name.clone()).collect(),
            categories: chosen
                .render_class
                .split([',', ' '])
                .filter(|token| !token.is_empty())
                .filter_map(sub::category_mask)
                .fold(0, |mask, category| mask | category),
            ..sub::Node::default()
        };
        self.program.classify(&node).last().map(|placed| placed.group)
    }

    /// The pass of a definition ("Static.mat") and semantic ("" for "Default") of the technique the engine draws.
    pub fn pass(&self, definition: &str, semantic: &str) -> Result<Pass> {
        self.pass_at(definition, semantic, 0)
    }

    /// The pass at `index` of the same technique, in the order the definition draws them (a distortion material's
    /// second is its distortion pass). Every technique is taken to load its shaders ([`Self::pass_loaded`]).
    pub fn pass_at(&self, definition: &str, semantic: &str, index: u32) -> Result<Pass> {
        self.pass_loaded(definition, semantic, index, None)
    }

    /// [`Self::pass_at`] where a technique whose shaders `exists` does not find (each pass's two, by their resource's
    /// name in lower case, "static1.vsh.fxo") is passed over for the next block, as `ValidatePasses` 0x00506E40 does
    /// (core's `SelectTechnique` with its `TechniqueLoads`); the defaults are those of the techniques that load.
    pub fn pass_loaded(
        &self,
        definition: &str,
        semantic: &str,
        index: u32,
        exists: Option<&dyn Fn(&str) -> bool>,
    ) -> Result<Pass> {
        nul_free(definition)?;
        nul_free(semantic)?;
        let loads = loads_of(exists);
        let file = format!("{definition}.xml");
        let def = self
            .definition_or_missing(definition)
            .ok_or_else(|| Error(format!("no definition {file}")))?;
        // A .mao's DefaultSemantic is taken only where the material has a semantic of that name (FindSemantic,
        // 0x00503140: last to first, without case); otherwise, or where none is named, the material's own default
        // (the one named exactly "Default", else the first: AddSemantic 0x00503520). dev/MATERIALS.md, "Semantics".
        let named = (!semantic.is_empty()).then(|| def.semantic_named(semantic)).flatten();
        let wanted = if named.is_some() { semantic } else { "" };
        let chosen = named
            .or_else(|| def.default_semantic())
            .ok_or_else(|| Error(format!("no semantic in {file}")))?;
        let detail = self.detail();
        // The technique the engine draws (SelectTechnique, core #298): shader model 3, the graphics detail.
        let pass = mat::select_technique(&def, wanted, detail, true, &loads)
            .and_then(|technique| technique.passes.get(index as usize))
            .ok_or_else(|| Error(format!("no technique with pass {index} in {file} {}", chosen.name)))?;
        // The internal parameters of the pass, which the engine fills.
        let mut parameters: Vec<PassParameter> = pass
            .parameters
            .iter()
            .filter(|p| p.internal)
            .map(|p| PassParameter {
                name: p.name.clone(),
                kind: type_of(p),
                default: p.default_value.clone().unwrap_or_default(),
                unset: String::new(),
                internal: true,
                sampler: None,
            })
            .collect();
        // What an object leaves out holds the first fill of ApplyMaterialDefaults (0x00502BB0): it walks every
        // semantic of the definition from the last, each one's chosen technique, each pass from the last, and
        // ApplyParamDefaults (0x005028C0) fills a name and kind once (core's Defaults).
        parameters.extend(
            mat::defaults(&def, detail, true, &loads)
                .into_iter()
                .map(|p| PassParameter {
                    name: p.name.clone(),
                    kind: type_of(p),
                    default: p.default_value.clone().unwrap_or_default(),
                    unset: unset_value(p),
                    internal: false,
                    sampler: None,
                }),
        );
        // Each texture's sampler. MaterialPass::ResolveParameters (0x00505150) binds a texture parameter of the pass to
        // a unit of its pixel shader: its Stage where one is written, else the register the shader gives its
        // SamplerName (0x005056A5), and drops it where the shader has none. The pass's state then sets that unit's
        // sampler: the defaults' stage entries with the pass's own over them, an entry naming a sampler placed at the
        // unit the shader gives the name (MaterialState::ApplyState 0x004FBFF0, 0x004FC113-0x004FC19C).
        let table = self.shader_table(&pass.pixel_shader);
        let units = |name: &str| -> Option<i32> {
            table.as_ref()?.constants.iter().find_map(|constant| {
                (constant.set == ctab::RegisterSet::Sampler && constant.name == name)
                    .then_some(i32::from(constant.index))
            })
        };
        let values = match (self.read_state("DefaultState.sta"), self.read_state(&pass.state)) {
            (Some(defaults), Some(state)) => Some(sta::effective(&defaults, &state, units)),
            _ => None,
        };
        for param in &mut parameters {
            let Some(own) = Definition::parameter_in(pass, &param.name) else {
                continue;
            };
            if own.kind_of() != Kind::Texture {
                continue;
            }
            let Some(unit) = own.stage_number().or_else(|| units(&own.sampler)) else {
                continue;
            };
            let Ok(stage) = usize::try_from(unit) else { continue };
            if stage >= SAMPLER_STAGES {
                continue;
            }
            param.sampler = Some(TextureSampler {
                unit: stage as u8,
                states: values
                    .as_ref()
                    .map_or([None; SAMPLER_STATE_COUNT], |v| v.sampler[stage]),
            });
        }
        Ok(Pass {
            vertex_shader: pass.vertex_shader.clone(),
            pixel_shader: pass.pixel_shader.clone(),
            state: pass.state.clone(),
            render_class: chosen.render_class.clone(),
            parameters,
        })
    }

    /// Whether the engine takes a definition as valid (`Material::Validate` 0x00503240): it has a valid semantic. A
    /// material object of one that is not draws Default_Miss01.mao in its place (`SetMaterialObject` 0x004F49B0). A
    /// definition the install lacks is Default_Missing.mat's. `exists` as in [`Self::pass_loaded`].
    pub fn valid(&self, definition: &str, exists: Option<&dyn Fn(&str) -> bool>) -> bool {
        if nul_free(definition).is_err() {
            return false;
        }
        self.definition_or_missing(definition)
            .is_some_and(|def| mat::valid(&def, self.detail(), true, loads_of(exists)))
    }

    /// Every semantic of a definition in file order, as the engine built them (core's `mat::Semantics`).
    pub fn semantics(&self, definition: &str, exists: Option<&dyn Fn(&str) -> bool>) -> Result<Vec<SemanticState>> {
        nul_free(definition)?;
        let def = self
            .definition_or_missing(definition)
            .ok_or_else(|| Error(format!("no definition {definition}")))?;
        Ok(mat::semantics(&def, self.detail(), true, loads_of(exists))
            .into_iter()
            .map(|s| SemanticState {
                name: s.semantic.name.clone(),
                technique: s.technique.map_or_default(|t| t.name.clone()),
                valid: s.valid,
            })
            .collect())
    }
}

/// A frame buffer effect a level turns on, with its parameters' values.
#[derive(Clone, Debug)]
pub struct FrameEffect {
    /// "da_bloom", "da_hsvmatrix", "da_fade", "da_dof".
    pub name: String,
    pub parameters: Vec<(String, f32)>,
}

impl FrameEffect {
    pub fn parameter(&self, name: &str) -> Option<f32> {
        self.parameters
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| *v)
    }
}

/// A level's layout (`<level>.arl`): its sun, sky dome, frame buffer effects and atmosphere.
#[derive(Clone, Debug, Default)]
pub struct LevelLayout {
    pub sky_dome: String,
    /// The area's wind file (a .wnd, EnvAreaGlobalwindResRef); empty for none.
    pub wind: String,
    /// The way the sun's light travels, in the level's space; zero where there is no sun.
    pub sun_direction: [f32; 3],
    /// rgba, all 0 where the level has no sun.
    pub sun_colour: [f32; 4],
    /// The sun's colour on figures (EnvAreaSunlightColorChar), where the file gives one.
    pub sun_colour_char: Option<[f32; 4]>,
    pub effects: Vec<FrameEffect>,
    /// The atmosphere's values by field name: "AtmoFogColor", "AtmoFogIntensity", ...
    pub atmosphere: Vec<(String, Vec<f32>)>,
    /// The level's SpeedTree files (`.spt`, as the layout names them); a room's trees count in
    /// this order.
    pub trees: Vec<String>,
    /// Their tint, rgba (EnvTreeColorLevelTint).
    pub tree_tint: [f32; 4],
    /// The level's rooms: each its number (the one a room's `sees`, a placeable's RoomIDs and a collision actor's
    /// room use) and its definition's name with no extension.
    pub rooms: Vec<(i32, String)>,
    /// A chunked (terrain) area: EnvAreaChunkIsChunk (3122), the engine's ChunkManager +0x7C, which
    /// chooses GroundHeight's mask (lib-agent-2).
    pub chunked: bool,
    /// The cutoff system's: EnvAreaCutoffHeight (3129), which of the explore camera's heights the roofs fade
    /// above, and EnvAreaCutoffSystemEnabled (3134), where the file gives them.
    pub cutoff_height: Option<i32>,
    pub cutoff_enabled: Option<bool>,
    /// EnvAreaSunlightCanBeOccludedChar (3148), where the file gives it: whether a figure's share of the sun
    /// follows the light subset of the cell it stands on.
    pub sun_occluded_char: Option<bool>,
    /// LvlLightSubsetList (3800): each subset's entries as written, which the walk grid's
    /// [`Grid::light_subsets`](crate::Grid::light_subsets) index.
    pub light_subsets: Vec<Vec<u32>>,
}

impl LevelLayout {
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let _phase = profile::phase("core LevelLayout::parse");
        let layout = fmt_level::read(bytes).map_err(|e| Error(format!("not a level layout: {e}")))?;
        Ok(Self {
            sky_dome: layout.sky_dome,
            wind: layout.global_wind,
            sun_direction: layout.sun_direction,
            sun_colour: layout.sun_colour,
            sun_colour_char: layout.sun_colour_on_characters,
            effects: layout
                .effects
                .into_iter()
                .map(|effect| FrameEffect {
                    parameters: effect.parameters.iter().map(|p| (p.name.clone(), p.first())).collect(),
                    name: effect.name,
                })
                .collect(),
            // The atmosphere's values, then the clouds' (CloudDensity, ...): one list, the names differ.
            atmosphere: layout
                .atmosphere
                .into_iter()
                .chain(layout.clouds)
                .map(|value| (value.name, value.floats))
                .collect(),
            trees: layout.trees,
            tree_tint: layout.tree_tint,
            rooms: layout.rooms.into_iter().map(|room| (room.id, room.file)).collect(),
            chunked: layout.chunks.is_some(),
            cutoff_height: layout.cutoff_height,
            cutoff_enabled: layout.cutoff_enabled,
            sun_occluded_char: layout.sun_occluded_on_characters,
            light_subsets: layout.light_subsets,
        })
    }

    /// An atmosphere value's floats, by field name.
    pub fn atmosphere(&self, name: &str) -> Option<&[f32]> {
        self.atmosphere
            .iter()
            .find(|(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_slice())
    }

    pub fn effect(&self, name: &str) -> Option<&FrameEffect> {
        self.effects.iter().find(|e| e.name.eq_ignore_ascii_case(name))
    }
}

#[cfg(test)]
mod tests {
    use super::g9;

    #[test]
    fn floats_are_written_as_printf_g9() {
        assert_eq!(g9(0.0), "0");
        assert_eq!(g9(-0.0), "-0");
        assert_eq!(g9(1.0), "1");
        assert_eq!(g9(1.5), "1.5");
        assert_eq!(g9(-2.25), "-2.25");
        assert_eq!(g9(0.1), "0.100000001");
        assert_eq!(g9(10000.0), "10000");
        assert_eq!(g9(123_456_790.0), "123456792");
        assert_eq!(g9(1e9), "1e+09");
        assert_eq!(g9(0.0001), "9.99999975e-05");
        assert_eq!(g9(0.001), "0.00100000005");
        assert_eq!(g9(1e-5), "9.99999975e-06");
        assert_eq!(g9(f32::INFINITY), "inf");
    }
}
