//! Binary NXU streams for the supported PhysX SDK versions.

use std::{borrow::Cow, collections::BTreeMap};

use super::link_actor;
use crate::bytes;
use crate::collision::{Actor, ActorRecord, Kind, Pose, StaticPhysics, StaticShape, TriangleMesh};

pub(super) const BLOCK_MAGIC: u32 = 0x00AB_CDEF;
pub(super) const BLOCK_END: u32 = 0x0123_4567;
pub(super) const BLOCK_HEAD: usize = 16;
const STREAM_HEAD: usize = 19;
const MAX_BINARY_DEPTH: usize = 8;
/// `NX_MF_16_BIT_INDICES`.
pub(super) const MESH_FLAG_16_BIT: u32 = 2;
/// `NX_MESH_DOUBLE_SIDED` in a mesh shape's flags (`NxMeshShapeFlag`, bit 1: the bit `TriangleMeshShape::raycast` tests,
/// PhysXCore.dll 2.8.1.21 0x100F803F).
const MESH_SHAPE_DOUBLE_SIDED: u32 = 2;

#[derive(Clone, Copy, Debug)]
struct BlockTypes {
    sdk: u32,
    shape_desc: u32,
    box_shape: u32,
    sphere: u32,
    capsule: u32,
    mesh: u32,
    actor: u32,
    simple_mesh: u32,
    mesh_desc: u32,
    groups_mask: u32,
}

/// SDK 272 (`0x110`) is the 132 levels with an `.opf`; 281 (`0x119`) is 18 of the 26 core levels without one.
const BLOCK_TYPES: [BlockTypes; 2] = [
    BlockTypes {
        sdk: 272,
        shape_desc: 31,
        box_shape: 32,
        sphere: 34,
        capsule: 35,
        mesh: 38,
        actor: 41,
        simple_mesh: 7,
        mesh_desc: 9,
        groups_mask: 17,
    },
    BlockTypes {
        sdk: 281,
        shape_desc: 32,
        box_shape: 33,
        sphere: 35,
        capsule: 36,
        mesh: 39,
        actor: 42,
        simple_mesh: 7,
        mesh_desc: 9,
        groups_mask: 17,
    },
];

#[derive(Clone, Copy, Debug)]
struct Block {
    kind: u32,
    body: usize,
    end: usize,
}

struct Cursor<'a> {
    bytes: &'a [u8],
    at: usize,
    failed: bool,
}

impl<'a> Cursor<'a> {
    fn new(bytes: &'a [u8], at: usize, end: usize) -> Self {
        Self {
            bytes: &bytes[..end],
            at,
            failed: false,
        }
    }

    fn take_u16(&mut self) -> u16 {
        if let Ok(v) = bytes::u16_at(self.bytes, self.at, "NXU u16") {
            self.at += 2;
            v
        } else {
            self.failed = true;
            0
        }
    }

    fn take_u32(&mut self) -> u32 {
        if let Ok(v) = bytes::u32_at(self.bytes, self.at, "NXU u32") {
            self.at += 4;
            v
        } else {
            self.failed = true;
            0
        }
    }

    fn take_f32(&mut self) -> f32 {
        if let Ok(v) = bytes::f32_at(self.bytes, self.at, "NXU f32") {
            self.at += 4;
            v
        } else {
            self.failed = true;
            0.0
        }
    }

    fn skip(&mut self, count: usize) {
        let remaining = self.bytes.len() - self.at.min(self.bytes.len());
        if count > remaining {
            self.failed = true;
            return;
        }
        self.at += count;
    }

    fn string_bytes(&mut self) -> &'a [u8] {
        let length = self.take_u32() as usize;
        if self.failed || length == 0 {
            return &[];
        }
        let from = self.at;
        let Some(total) = length.checked_add(1) else {
            self.failed = true;
            return &[];
        };
        self.skip(total);
        if self.failed {
            &[]
        } else {
            &self.bytes[from..from + length]
        }
    }

    fn string(&mut self) -> Cow<'a, str> {
        String::from_utf8_lossy(self.string_bytes())
    }

    /// A pose as the binary stream has it: the turn's three rows, each followed by its translation's number.
    fn pose(&mut self) -> Pose {
        let mut pose = Pose::default();
        for row in 0..3 {
            for column in 0..3 {
                pose.rotation[row * 3 + column] = self.take_f32();
            }
            pose.translation[row] = self.take_f32();
        }
        pose
    }
}

struct BinaryReader<'a> {
    stream: &'a [u8],
    out: &'a mut StaticPhysics,
    types: BlockTypes,
    failed: bool,
    mesh_ids: BTreeMap<Cow<'a, str>, i32>,
    actor_records: &'a [ActorRecord],
    next_records: [i32; 2],
}

impl<'a> BinaryReader<'a> {
    fn new(stream: &'a [u8], out: &'a mut StaticPhysics, actor_records: &'a [ActorRecord]) -> Self {
        Self {
            stream,
            out,
            types: BLOCK_TYPES[0],
            failed: false,
            mesh_ids: BTreeMap::new(),
            actor_records,
            next_records: [0; 2],
        }
    }

    fn run(&mut self) -> bool {
        if self.stream.len() < STREAM_HEAD || !self.stream.starts_with(b"NXUSTREAM") {
            return false;
        }
        let sdk = bytes::u32_at(self.stream, 11, "NXU sdk").unwrap_or(0);
        let Some(&found) = BLOCK_TYPES.iter().find(|t| t.sdk == sdk) else {
            return false;
        };
        self.types = found;
        self.visit_children(STREAM_HEAD, self.stream.len(), |r, block| r.visit(block, 0)) && !self.failed
    }

    fn is_head(&self, at: usize) -> bool {
        bytes::u32_at(self.stream, at, "NXU head magic").ok() == Some(BLOCK_MAGIC)
            && bytes::u32_at(self.stream, at + 12, "NXU head end").ok() == Some(BLOCK_END)
    }

    fn visit_children(&mut self, from: usize, end: usize, mut visit: impl FnMut(&mut Self, Block)) -> bool {
        let mut found = false;
        let mut at = from;
        while at + BLOCK_HEAD <= end {
            let search_end = end - BLOCK_HEAD + 1;
            let Some(rel) = self.stream[at..search_end].iter().position(|&b| b == 0xEF) else {
                break;
            };
            at += rel;
            if !self.is_head(at) {
                at += 1;
                continue;
            }
            let length = bytes::u32_at(self.stream, at + 8, "NXU block length").unwrap_or(0) as usize;
            if length < BLOCK_HEAD || length > end - at {
                self.failed = true;
                break;
            }
            let kind = bytes::u32_at(self.stream, at + 4, "NXU block type").unwrap_or(0);
            visit(
                self,
                Block {
                    kind,
                    body: at + BLOCK_HEAD,
                    end: at + length,
                },
            );
            found = true;
            at += length;
        }
        found
    }

    fn visit(&mut self, block: Block, depth: usize) {
        if block.kind == self.types.mesh_desc {
            self.read_mesh(block);
        } else if block.kind == self.types.actor {
            self.read_actor(block);
        } else if depth < MAX_BINARY_DEPTH {
            self.visit_children(block.body, block.end, |r, child| r.visit(child, depth + 1));
        }
    }

    fn read_mesh(&mut self, block: Block) {
        let mut head = Cursor::new(self.stream, block.body, block.end);
        let id = head.string();
        self.failed |= head.failed;
        let mesh_index = self.out.meshes.len();
        self.out.meshes.push(TriangleMesh {
            id: id.as_ref().to_owned(),
            points: Vec::new(),
            triangles: Vec::new(),
        });
        self.mesh_ids.insert(id, mesh_index as i32);
        self.visit_children(block.body, block.end, |r, child| {
            if child.kind == r.types.simple_mesh {
                let ok = r.read_points_and_triangles(child, mesh_index);
                r.failed |= !ok;
            }
        });
    }

    fn read_points_and_triangles(&mut self, block: Block, mesh_index: usize) -> bool {
        let mut c = Cursor::new(self.stream, block.body, block.end);
        let size = block.end - block.body;
        let point_count = c.take_u32() as usize;
        if c.failed || size < 12 || point_count > (size - 12) / 12 {
            return false;
        }
        let mesh = &mut self.out.meshes[mesh_index];
        mesh.points.reserve(point_count);
        for _ in 0..point_count {
            let p = [c.take_f32(), c.take_f32(), c.take_f32()];
            mesh.points.push(p);
        }
        let triangle_count = c.take_u32() as usize;
        let flags = bytes::u32_at(self.stream, block.end - 4, "NXU mesh flags").unwrap_or(0);
        let width: usize = if flags & MESH_FLAG_16_BIT != 0 { 2 } else { 4 };
        let expected = point_count
            .checked_mul(12)
            .and_then(|p| triangle_count.checked_mul(3 * width).and_then(|t| p.checked_add(t)))
            .and_then(|sum| sum.checked_add(12));
        if c.failed || expected != Some(size) {
            return false;
        }
        mesh.triangles.reserve(triangle_count);
        for _ in 0..triangle_count {
            let mut tri = [0u32; 3];
            for idx in &mut tri {
                *idx = if width == 2 {
                    u32::from(c.take_u16())
                } else {
                    c.take_u32()
                };
            }
            mesh.triangles.push(tri);
        }
        !c.failed
    }

    fn read_actor(&mut self, block: Block) {
        let mut c = Cursor::new(self.stream, block.body, block.end);
        let mut actor = Actor {
            id: c.string().into_owned(),
            ..Actor::default()
        };
        let user_props = c.string();
        actor.has_body = c.take_u32() != 0;
        actor.name = c.string().into_owned();
        actor.global_pose = c.pose();
        // A quaternion (0, 0, 0, 1) in every actor, the density, the flags.
        c.skip(16 + 4 + 4);
        actor.group = c.take_u32();
        self.failed |= c.failed;
        self.visit_children(block.body, block.end, |r, child| {
            if let Some(kind) = r.kind_of_block(child.kind) {
                let shape = r.read_shape(child, kind);
                actor.shapes.push(shape);
            } else {
                r.failed = true;
            }
        });
        link_actor(&mut actor, self.actor_records, &user_props, &mut self.next_records);
        self.out.actors.push(actor);
    }

    fn kind_of_block(&self, kind: u32) -> Option<Kind> {
        if kind == self.types.box_shape {
            Some(Kind::Box)
        } else if kind == self.types.sphere {
            Some(Kind::Sphere)
        } else if kind == self.types.capsule {
            Some(Kind::Capsule)
        } else if kind == self.types.mesh {
            Some(Kind::Mesh)
        } else {
            None
        }
    }

    fn read_shape(&mut self, block: Block, kind: Kind) -> StaticShape {
        let mut shape = StaticShape {
            kind,
            ..StaticShape::default()
        };
        let mut c = Cursor::new(self.stream, block.body, block.end);
        match kind {
            Kind::Box => {
                shape.dimensions = [c.take_f32(), c.take_f32(), c.take_f32()];
            }
            Kind::Sphere => {
                shape.radius = c.take_f32();
            }
            Kind::Capsule => {
                shape.radius = c.take_f32();
                shape.height = c.take_f32();
            }
            _ => {
                let mesh_name = c.string();
                shape.mesh = self.mesh_ids.get(mesh_name.as_ref()).copied().unwrap_or(-1);
                // The shape's mesh flags, then its paging mode (`NxTriangleMeshShapeDesc::meshFlags`).
                shape.double_sided = c.take_u32() & MESH_SHAPE_DOUBLE_SIDED != 0;
            }
        }
        self.failed |= c.failed;
        self.visit_children(block.body, block.end, |r, child| {
            if child.kind == r.types.shape_desc {
                r.read_shape_desc(child, &mut shape);
            }
        });
        shape
    }

    fn read_shape_desc(&mut self, block: Block, shape: &mut StaticShape) {
        let mut c = Cursor::new(self.stream, block.body, block.end);
        c.string_bytes(); // Shape user properties are unused.
        shape.name = c.string().into_owned();
        shape.local_pose = c.pose();
        // A quaternion (0, 0, 0, 1) in every shape, then the shape flags.
        c.skip(16);
        shape.flags = c.take_u32();
        shape.group = c.take_u32();
        self.failed |= c.failed;
        self.visit_children(block.body, block.end, |r, child| {
            if child.kind == r.types.groups_mask {
                let mut mask = Cursor::new(r.stream, child.body, child.end);
                for bits in &mut shape.groups_mask {
                    *bits = mask.take_u32();
                }
                r.failed |= mask.failed;
            }
        });
    }
}

pub(super) fn read_binary(stream: &[u8], out: &mut StaticPhysics) {
    let mut read = StaticPhysics::default();
    if !BinaryReader::new(stream, &mut read, &out.actor_records).run() {
        return;
    }
    out.meshes = read.meshes;
    out.actors = read.actors;
    out.binary = true;
}
