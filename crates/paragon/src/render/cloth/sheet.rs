use super::{SCENE_GRAVITY_Z, Sheet, Solver};
use crate::vector::{ToCore, ToGlam};
use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use paragon_assets::Cloth;
use paragon_core::physics::cloth::{Attachment, external_acceleration, held};

/// How near the top of the sheet a vertex must be to stand for one inside the object's shapes, in metres.
const HELD_BAND: f32 = 0.02;

/// What stands for the vertices inside the object's shapes: those within [`HELD_BAND`] of the highest in the game's z
/// (left, see the module).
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
/// [`top_row`] stands in with. A cloth with no attachment is held nowhere.
pub fn held_vertices(rest: &[Vec3], attachments: &[Attachment]) -> Vec<usize> {
    let held = held(attachments, rest.len());
    let mut vertices = held.vertices;
    if held.by_shapes {
        if vertices.is_empty() {
            return super::top_row(rest);
        }
        for vertex in top_row_indices(rest) {
            if !vertices.contains(&vertex) {
                vertices.push(vertex);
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
