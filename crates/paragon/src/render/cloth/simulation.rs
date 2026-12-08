use super::{ClothNode, ClothRandom, LevelClothWind, MAX_TIMESTEP, Sheet, compute, held_vertices, sheet_bounds};
use crate::render::dynamic_mesh::VertexWrites;
use crate::render::render_path::PathCamera;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::LevelRoot;
use bevy::camera::primitives::Frustum;
use bevy::camera::visibility::VisibilitySystems;
use bevy::mesh::VertexAttributeValues;
use bevy::prelude::*;
use bevy::transform::TransformSystems;
use paragon_core::physics::cloth_wind::{GustTrain, cloth_runs, is_near};

pub(super) fn install(app: &mut App) {
    app.add_systems(
        PostUpdate,
        simulate_cloth
            .after(TransformSystems::Propagate)
            .after(VisibilitySystems::UpdateFrusta)
            .after(VisibilitySystems::VisibilityPropagate),
    );
}

/// Upper bound on how much a linear transform can stretch a sphere, including shear from parent transforms.
fn sphere_scale(transform: Mat4) -> f32 {
    let [x, y, z] = [transform.x_axis, transform.y_axis, transform.z_axis].map(Vec4::truncate);
    // Maximum absolute row sum of the Gram matrix bounds its largest eigenvalue.
    let (xy, xz, yz) = (x.dot(y).abs(), x.dot(z).abs(), y.dot(z).abs());
    (x.length_squared() + xy + xz)
        .max(y.length_squared() + xy + yz)
        .max(z.length_squared() + xz + yz)
        .sqrt()
}

pub(super) struct ClothSolveFrame {
    local_from_game: Mat4,
    wind: Vec3,
    steps: u32,
}

#[derive(Default)]
struct ClothScratch {
    active: Vec<Entity>,
    rest: Vec<Vec3>,
}

/// `ObjectNodeCloth::Update` (0x00563950) for every cloth: the run gate, the wind, the sheet's steps, the mesh.
///
/// The far flag is measured only when there is a camera and kept otherwise (0x005639EF, 0x00563A0A); the rest of the
/// update goes on either way. The view gate is the culler's (0x00A24930): the sheet's bounding sphere against the
/// camera's frustum, kept likewise where there is none.
///
/// A cloth that runs advances its wind once a frame on the frame's time, and only when its
/// sheet has vertices (0x00563BF8), and that one wind is the wind of every step the sheet takes in the frame
/// (0x00563C54-0x00563CF2).
fn simulate_cloth(
    time: Res<Time>,
    physics: Res<crate::movement::ground::PhysicsStep>,
    wind: Res<LevelClothWind>,
    mut random: ResMut<ClothRandom>,
    cameras: Query<(&GlobalTransform, Option<&Frustum>, Has<PathCamera>), With<Camera3d>>,
    roots: Query<&GlobalTransform, With<LevelRoot>>,
    mut cloths: Query<(Entity, &mut ClothNode, &GlobalTransform, &InheritedVisibility)>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut writes: ResMut<VertexWrites>,
    mut compute_frames: Option<ResMut<compute::ClothComputeFrames>>,
    mut scratch: Local<ClothScratch>,
) {
    if let Some(frames) = compute_frames.as_mut() {
        frames.frames.clear();
    }
    let Ok(root) = roots.single() else {
        return;
    };
    let dt = time.delta_secs();
    let to_game = root.affine().inverse();
    let root_matrix = root.to_matrix();
    let eye = cameras
        .iter()
        .min_by_key(|(_, _, path_camera)| !path_camera)
        .map(|(eye, frustum, _)| (to_game.transform_point3(eye.translation()).core(), frustum));
    let ClothScratch { active, rest } = &mut *scratch;
    active.clear();
    for (entity, mut cloth, node, shown) in &mut cloths {
        let world_from_node = Mat4::from(to_game) * node.to_matrix();
        let sheet_born = cloth.sheet.is_none() && cloth.gpu_sheet.is_none();
        if sheet_born {
            let mesh = if compute_frames.is_some() {
                let Some(mesh) = meshes.get(&cloth.mesh) else { continue };
                Some(mesh)
            } else {
                None
            };
            rest.clear();
            rest.extend(cloth.rest.iter().map(|p| world_from_node.transform_point3(*p)));
            let held = held_vertices(rest, &cloth.attachments);
            let sheet = Sheet::new(rest, &cloth.indices, &held);
            if let Some(mesh) = mesh {
                cloth.gpu_sheet = Some(compute::ClothState::new(&sheet, &cloth.solver, &cloth.rest, mesh));
            } else {
                cloth.sheet = Some(sheet);
            }
            cloth.wind = wind.0.map(GustTrain::new);
        }
        if cloth.rest.is_empty() {
            continue;
        }
        // The camera in the game's frame against the sheet's centre (0x00563A3A-0x00563A73), and the sheet's bounding
        // sphere against the camera's frustum (`IGenericMeshFrustumCuller::TestNode` 0x00A24930, its `TestSphere`).
        if let Some((eye_game, frustum)) = eye {
            let (centre, radius) = if let Some(gpu) = &cloth.gpu_sheet {
                // Use the transformed rest sphere for the host gate. The simulated bounds stay on the GPU.
                let (centre, radius) = gpu.bounds;
                (
                    world_from_node.transform_point3(centre),
                    radius * sphere_scale(world_from_node),
                )
            } else {
                sheet_bounds(&cloth.sheet.as_ref().expect("sheet").places)
            };
            cloth.far = !is_near(eye_game - centre.core());
            if let Some(frustum) = frustum {
                // The frustum is the world's; the level's root is turned, not scaled, so the radius stands.
                let sphere = bevy::camera::primitives::Sphere {
                    center: root.transform_point(centre).into(),
                    radius,
                };
                cloth.in_view = frustum.intersects_sphere(&sphere, true);
            }
        }
        let runs = cloth_runs(cloth.simulating, shown.get(), cloth.in_view, cloth.far);
        let mut blow = Vec3::ZERO;
        if runs {
            // Keep all shared random draws in the original query order, even with zero substeps.
            blow = match cloth.wind.as_mut() {
                Some(train) => {
                    train.update(dt, &mut random.0);
                    train.get_wind_vector().glam()
                }
                _ => Vec3::ZERO,
            };
        }
        let steps = if runs { physics.substeps } else { 0 };
        if let Some(frames) = compute_frames.as_mut() {
            if let Some(sheet) = &cloth.gpu_sheet {
                frames.frames.push((
                    entity,
                    sheet.update(cloth.mesh.id(), &cloth.solver, world_from_node, blow, steps),
                ));
            }
            continue;
        }
        if sheet_born || steps > 0 {
            cloth.solve_frame = Some(ClothSolveFrame {
                local_from_game: node.to_matrix().inverse() * root_matrix,
                wind: blow,
                steps,
            });
            active.push(entity);
        }
    }
    match active.as_slice() {
        [] => return,
        [entity] => cloths.get_mut(*entity).expect("active cloth").1.solve(),
        _ => cloths.par_iter_mut().for_each(|(_, mut cloth, _, _)| {
            if cloth.solve_frame.is_some() {
                cloth.solve();
            }
        }),
    }
    // Mesh writes stay ordered, including when two nodes share a mesh handle.
    let mut solved = cloths.iter_many_mut(active.iter().copied()).matched();
    while let Some((_, mut cloth, _, _)) = solved.fetch_next() {
        let cloth = &mut *cloth;
        writes.write_reusing(&mut meshes, &cloth.mesh, &mut cloth.attributes, None);
    }
}

impl ClothNode {
    fn solve(&mut self) {
        let ClothSolveFrame {
            local_from_game,
            wind,
            steps,
        } = self.solve_frame.take().expect("active cloth");
        let sheet = self.sheet.as_mut().expect("sheet");
        for _ in 0..steps {
            sheet.step(MAX_TIMESTEP, &self.solver, wind);
        }
        Sheet::fill_normals(&sheet.places, &sheet.indices, &mut sheet.normals);
        let local = Mat3::from_mat4(local_from_game);
        let [(_, positions), (_, normals)] = &mut self.attributes;
        fill_cloth_attribute(
            positions,
            sheet
                .places
                .iter()
                .map(|p| local_from_game.transform_point3(*p).to_array()),
        );
        fill_cloth_attribute(
            normals,
            sheet
                .normals
                .iter()
                .map(|n| (local * *n).normalize_or(Vec3::Y).to_array()),
        );
    }
}

fn fill_cloth_attribute(values: &mut VertexAttributeValues, vertices: impl ExactSizeIterator<Item = [f32; 3]>) {
    let VertexAttributeValues::Float32x3(values) = values else {
        *values = VertexAttributeValues::Float32x3(vertices.collect());
        return;
    };
    values.clear();
    values.extend(vertices);
}
