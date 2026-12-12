use super::{SCENE_GRAVITY_Z, Sheet, Solver};
use crate::vector::{ToCore, ToGlam};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use paragon_assets::{Cloth, Node, PhysicsShape, ShapeKind};
use paragon_core::physics::cloth::{ATTACH_TO_OBJECT, ATTACH_TO_SHAPE, Attachment, external_acceleration, held};

/// How near the top of the sheet a vertex must be to stand for one inside the object's shapes, in metres,
/// and the surface margin for `.phy` shape containment (`AttachToShapes`, 0x008304F0).
const HELD_BAND: f32 = 0.02;

/// One `.phy` shape transformed into a cloth node's local rest frame, for `PhysicsCloth::AttachToShapes` (0x008304F0).
#[derive(Clone, Debug)]
pub struct ClothShape {
    pub name: String,
    pub kind: ShapeKind,
    /// Transforms a point from the cloth node's local rest frame into this shape's local frame.
    pub shape_from_cloth: Mat4,
    pub dimensions: Vec3,
    pub radius: f32,
    pub height: f32,
}

impl ClothShape {
    /// Whether `point_cloth` (in the cloth node's local rest frame) lies inside or on this `.phy` shape.
    pub fn contains(&self, point_cloth: Vec3) -> bool {
        let p = self.shape_from_cloth.transform_point3(point_cloth);
        match self.kind {
            ShapeKind::Sphere => {
                let r = self.radius + HELD_BAND;
                p.length_squared() <= r * r
            }
            ShapeKind::Box => {
                p.x.abs() <= self.dimensions.x + HELD_BAND
                    && p.y.abs() <= self.dimensions.y + HELD_BAND
                    && p.z.abs() <= self.dimensions.z + HELD_BAND
            }
            // PhysX capsules lie along local Y with hemisphere centres at +/- height/2 (`paragon_assets::PhysicsShape`).
            ShapeKind::Capsule => {
                let half_h = self.height * 0.5;
                let dy = p.y - p.y.clamp(-half_h, half_h);
                let r = self.radius + HELD_BAND;
                p.x * p.x + dy * dy + p.z * p.z <= r * r
            }
            ShapeKind::Other => false,
        }
    }
}

fn unit_quat(q: [f32; 4]) -> Quat {
    let quat = Quat::from_xyzw(q[0], q[1], q[2], q[3]);
    if quat.length_squared() > 1e-12 {
        quat.normalize()
    } else {
        Quat::IDENTITY
    }
}

/// Rest-pose model-space matrix of each node in `nodes` (parent before child; falls back to root when parent is out of
/// order or absent).
fn node_rest_matrices(nodes: &[Node]) -> Vec<Mat4> {
    let mut matrices = Vec::with_capacity(nodes.len());
    for node in nodes {
        let local = Mat4::from_scale_rotation_translation(
            Vec3::splat(node.scale),
            unit_quat(node.rotation),
            Vec3::from_array(node.translation),
        );
        let parent = node
            .parent
            .and_then(|p| matrices.get(p).copied())
            .unwrap_or(Mat4::IDENTITY);
        matrices.push(parent * local);
    }
    matrices
}

/// Transforms a model's `.phy` shapes into the local rest frame of its cloth node `cloth_node_index`.
pub fn cloth_shapes_for_node(nodes: &[Node], cloth_node_index: usize, phy: &[PhysicsShape]) -> Vec<ClothShape> {
    if phy.is_empty() || cloth_node_index >= nodes.len() {
        return Vec::new();
    }
    let rest = node_rest_matrices(nodes);
    let cloth_rest = rest[cloth_node_index];
    phy.iter()
        .filter(|s| s.kind != ShapeKind::Other)
        .map(|s| {
            let owner_rest = if s.node.is_empty() {
                Mat4::IDENTITY
            } else {
                nodes
                    .iter()
                    .position(|n| n.name.eq_ignore_ascii_case(&s.node))
                    .map_or(Mat4::IDENTITY, |i| rest[i])
            };
            let shape_local = Mat4::from_rotation_translation(unit_quat(s.rotation), Vec3::from_array(s.position));
            let shape_in_model = owner_rest * shape_local;
            ClothShape {
                name: s.name.clone(),
                kind: s.kind,
                shape_from_cloth: shape_in_model.inverse() * cloth_rest,
                dimensions: Vec3::from_array(s.dimensions),
                radius: s.radius,
                height: s.height,
            }
        })
        .collect()
}

/// Vertices of `cloth` held by `ATTACH_TO_OBJECT` (1) or `ATTACH_TO_SHAPE` (2) attachments against `shapes`
/// (`PhysicsCloth::AttachToShapes`, 0x008304F0).
pub fn shape_held_vertices(cloth: &Cloth, shapes: &[ClothShape]) -> Vec<usize> {
    if shapes.is_empty() || cloth.positions.is_empty() {
        return Vec::new();
    }
    let mut vertices = Vec::new();
    for attachment in &cloth.attachments {
        let match_all = match attachment.kind {
            ATTACH_TO_OBJECT => true,
            ATTACH_TO_SHAPE => false,
            _ => continue,
        };
        for (i, pos) in cloth.positions.iter().enumerate() {
            if vertices.contains(&i) {
                continue;
            }
            let p = Vec3::from_array(*pos);
            let inside = shapes
                .iter()
                .any(|shape| (match_all || shape.name.eq_ignore_ascii_case(&attachment.shape)) && shape.contains(p));
            if inside {
                vertices.push(i);
            }
        }
    }
    vertices
}

/// What stands for the vertices inside the object's shapes when no `.phy` shapes match: those within [`HELD_BAND`] of
/// the highest in the game's z (left, see the module).
pub fn top_row(rest: &[Vec3]) -> Vec<usize> {
    top_row_indices(rest).collect()
}

fn top_row_indices(rest: &[Vec3]) -> impl Iterator<Item = usize> + '_ {
    let top = rest.iter().map(|p| p.z).fold(f32::MIN, f32::max);
    rest.iter()
        .enumerate()
        .filter_map(move |(i, p)| (p.z >= top - HELD_BAND).then_some(i))
}

/// The vertices a cloth at `rest` is held at (`PhysicsCloth::AttachToShapes` 0x008304F0, core's
/// `physics::cloth::held`): the ones its attachments name, and for an attachment to the object's shapes the ones
/// [`top_row`] stands in with when no `.phy` shapes are available. A cloth with no attachment is held nowhere.
pub fn held_vertices(rest: &[Vec3], attachments: &[Attachment]) -> Vec<usize> {
    held_vertices_with_shapes(rest, attachments, &[])
}

/// Like [`held_vertices`], preferring exact `.phy` shape containment (`shape_held`) when non-empty and falling back to
/// [`top_row`] only when the model has no matching `.phy` shapes.
pub(super) fn held_vertices_with_shapes(rest: &[Vec3], attachments: &[Attachment], shape_held: &[usize]) -> Vec<usize> {
    let held = held(attachments, rest.len());
    let mut vertices = held.vertices;
    if held.by_shapes {
        if !shape_held.is_empty() {
            for &vertex in shape_held {
                if vertex < rest.len() && !vertices.contains(&vertex) {
                    vertices.push(vertex);
                }
            }
        } else if vertices.is_empty() {
            return super::top_row(rest);
        } else {
            for vertex in top_row_indices(rest) {
                if !vertices.contains(&vertex) {
                    vertices.push(vertex);
                }
            }
        }
    }
    vertices
}

/// Opposite vertices seen across a triangle mesh edge while building bend constraints.
enum EdgeOpposites {
    One(usize),
    Two(usize, usize),
    Many,
}

impl Sheet {
    /// A sheet at rest over a mesh's places (the game's frame) and triangle indices, holding `held`.
    pub fn new(rest: &[Vec3], indices: &[u32], held: &[usize]) -> Self {
        let mut edges: bevy::platform::collections::HashMap<(usize, usize), EdgeOpposites> =
            bevy::platform::collections::HashMap::with_capacity(indices.len());
        for triangle in indices.as_chunks::<3>().0 {
            let t = [triangle[0] as usize, triangle[1] as usize, triangle[2] as usize];
            for k in 0..3 {
                let (a, b, c) = (t[k], t[(k + 1) % 3], t[(k + 2) % 3]);
                edges
                    .entry((a.min(b), a.max(b)))
                    .and_modify(|seen| {
                        *seen = match *seen {
                            EdgeOpposites::One(first) => EdgeOpposites::Two(first, c),
                            EdgeOpposites::Two(_, _) | EdgeOpposites::Many => EdgeOpposites::Many,
                        };
                    })
                    .or_insert(EdgeOpposites::One(c));
            }
        }
        let mut keys: Vec<_> = edges.keys().copied().collect();
        keys.sort_unstable();
        let length = |a: usize, b: usize| rest[a].distance(rest[b]);
        let stretch = keys.iter().map(|&(a, b)| (a, b, length(a, b))).collect();
        let bend = keys
            .iter()
            .filter_map(|key| match edges[key] {
                EdgeOpposites::Two(c, d) if c != d => Some((c, d, length(c, d))),
                _ => None,
            })
            .collect();
        let mut held_places = vec![None; rest.len()];
        for &i in held {
            if let Some(slot) = held_places.get_mut(i) {
                *slot = Some(rest[i]);
            }
        }
        Self {
            places: rest.to_vec(),
            before: rest.to_vec(),
            held: held_places,
            stretch,
            bend,
            indices: indices.to_vec(),
            normals: vec![Vec3::ZERO; rest.len()],
        }
    }

    /// The vertex normals of the sheet as it lies, area weighted.
    #[cfg(test)]
    pub fn normals(&self) -> Vec<Vec3> {
        let mut normals = vec![Vec3::ZERO; self.places.len()];
        Self::fill_normals(&self.places, &self.indices, &mut normals);
        normals
    }

    pub(super) fn fill_normals(places: &[Vec3], indices: &[u32], normals: &mut [Vec3]) {
        normals.fill(Vec3::ZERO);
        for t in indices.as_chunks::<3>().0 {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let n = (places[b] - places[a]).cross(places[c] - places[a]);
            normals[a] += n;
            normals[b] += n;
            normals[c] += n;
        }
        for n in normals {
            *n = n.normalize_or(Vec3::Z);
        }
    }

    /// One step: verlet over gravity and the cloth's external acceleration, which is the wind's vector, the same on
    /// every vertex, in place of the file's (core's `physics::cloth::external_acceleration`), damping per step, then
    /// the constraints `iterations` times with the held vertices fixed.
    pub fn step(&mut self, dt: f32, solver: &Solver, wind: Vec3) {
        let mut accel = external_acceleration(solver.external.core(), Some(wind.core())).glam();
        if solver.gravity {
            accel += Vec3::new(0.0, 0.0, SCENE_GRAVITY_Z);
        }
        let keep = if solver.damped { 1.0 - solver.damping } else { 1.0 };
        let accel_step = accel * dt * dt;
        for ((place, before), held) in self.places.iter_mut().zip(&mut self.before).zip(&self.held) {
            if let Some(at) = *held {
                *place = at;
                *before = at;
                continue;
            }
            let now = *place;
            *place = now + (now - *before) * keep + accel_step;
            *before = now;
        }
        for _ in 0..solver.iterations {
            self.relax(solver.stretch, false);
            if solver.bending {
                self.relax(solver.bend, true);
            }
        }
    }

    fn relax(&mut self, stiffness: f32, bending: bool) {
        let Self {
            places,
            held,
            stretch,
            bend,
            ..
        } = self;
        let list = if bending { bend } else { stretch };
        for &(a, b, length) in list.iter() {
            let delta = places[b] - places[a];
            let dist_sq = delta.length_squared();
            if dist_sq < 1e-12 {
                continue;
            }
            let distance = dist_sq.sqrt();
            let correction = delta * ((distance - length) / distance * stiffness);
            let (wa, wb) = (held[a].is_none(), held[b].is_none());
            match (wa, wb) {
                (true, true) => {
                    places[a] += correction * 0.5;
                    places[b] -= correction * 0.5;
                }
                (true, false) => places[a] += correction,
                (false, true) => places[b] -= correction,
                (false, false) => {}
            }
        }
    }
}

/// The cloth's mesh at rest, in the node's frame: positions, normals, texture coordinates twice (the second the
/// lightmap set the shaders' layout has) and a tangent frame the Cloth1 shader does not read (the game leaves it zero).
pub fn rest_mesh(cloth: &Cloth) -> Mesh {
    let rest: Vec<Vec3> = cloth.positions.iter().map(|p| Vec3::from_array(*p)).collect();
    let mut normals = vec![Vec3::ZERO; rest.len()];
    Sheet::fill_normals(&rest, &cloth.indices, &mut normals);
    let tangents: Vec<[f32; 4]> = normals
        .iter()
        .map(|n| n.any_orthonormal_vector().extend(1.0).to_array())
        .collect();
    let normals: Vec<[f32; 3]> = normals.iter().map(bevy::math::Vec3::to_array).collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, cloth.positions.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, tangents)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, cloth.uvs.clone())
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, cloth.uvs.clone())
        .with_inserted_indices(Indices::U32(cloth.indices.clone()))
}
