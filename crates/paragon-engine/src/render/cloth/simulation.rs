use super::{ClothNode, ClothRandom, LevelClothWind, MAX_TIMESTEP, Sheet, compute, sheet_bounds};
use crate::render::dynamic_mesh::VertexWrites;
use crate::render::render_path::PathCamera;
use crate::vector::{ToCore, ToGlam};
use crate::world::level::LevelRoot;
use bevy::camera::primitives::Frustum;
use bevy::camera::visibility::VisibilitySystems;
use bevy::math::{Affine3A, Mat3A};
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
fn sphere_scale(matrix: Mat3A) -> f32 {
    let [x, y, z] = [matrix.x_axis, matrix.y_axis, matrix.z_axis];
    // Maximum absolute row sum of the Gram matrix bounds its largest eigenvalue.
    let (xy, xz, yz) = (x.dot(y).abs(), x.dot(z).abs(), y.dot(z).abs());
    (x.length_squared() + xy + xz)
        .max(y.length_squared() + xy + yz)
        .max(z.length_squared() + xz + yz)
        .sqrt()
}

pub(super) struct ClothSolveFrame {
    world_from_node: Affine3A,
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
/// A cloth that runs advances its wind once a frame on the frame's real time, and only when its
/// sheet has vertices (0x00563BF8), and that one wind is the wind of every step the sheet takes in the frame
/// (0x00563C54-0x00563CF2). The wind's clock is the render timer's (`g_graphics->sceneTime` at 0x00563BD8, set from
/// `renderTimer` by `EclipseGame::UpdateRenderTimer` 0x00402690), not the world's: a pause does not stop the gusts and
/// a slowed world does not stretch them.
fn simulate_cloth(
    real: Res<Time<Real>>,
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
    if let Some(frames) = compute_frames.as_mut()
        && !frames.is_empty()
    {
        frames.clear();
    }
    let Ok(root) = roots.single() else {
        return;
    };
    let dt = real.delta_secs();
    let to_game = root.affine().inverse();
    let eye = cameras
        .iter()
        .min_by_key(|(_, _, path_camera)| !path_camera)
        .map(|(eye, frustum, _)| (to_game.transform_point3(eye.translation()).core(), frustum));
    let ClothScratch { active, rest } = &mut *scratch;
    active.clear();
    for (entity, mut cloth, node, shown) in &mut cloths {
        let world_from_node = to_game * node.affine();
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
            let sheet = Sheet::with_local_anchors(rest, &cloth.rest, &cloth.indices, &cloth.held);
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
                    radius * sphere_scale(world_from_node.matrix3),
                )
            } else {
                sheet_bounds(&cloth.sheet.as_ref().expect("sheet").places)
            };
            let far = !is_near(eye_game - centre.core());
            if cloth.far != far {
                cloth.far = far;
            }
            if let Some(frustum) = frustum {
                // The frustum is the world's; the level's root is turned, not scaled, so the radius stands.
                let sphere = bevy::camera::primitives::Sphere {
                    center: root.transform_point(centre).into(),
                    radius,
                };
                let in_view = frustum.intersects_sphere(&sphere, true);
                if cloth.in_view != in_view {
                    cloth.in_view = in_view;
                }
            }
        }
        // A cloth with no indices returns here, its wind not updated nor stepped (`ObjectNodeCloth::Update`
        // 0x00563950: the `numIndices` test before `ClothWind::Update`), so it draws nothing from the shared gusts.
        if cloth.indices.is_empty() {
            continue;
        }
        let runs = cloth_runs(cloth.simulating, shown.get(), cloth.in_view, cloth.far);
        let mut blow = Vec3::ZERO;
        if runs && cloth.wind.is_some() {
            // Keep all shared random draws in the original query order, even with zero substeps.
            let train = cloth.wind.as_mut().expect("checked above");
            train.update(dt, &mut random.0);
            blow = train.get_wind_vector().glam();
        }
        let steps = if runs { physics.substeps } else { 0 };
        if let Some(frames) = compute_frames.as_mut() {
            if let Some(sheet) = &cloth.gpu_sheet {
                sheet.push_update(
                    frames,
                    entity,
                    cloth.mesh.id(),
                    &cloth.solver,
                    world_from_node,
                    blow,
                    steps,
                );
            }
            continue;
        }
        if sheet_born || steps > 0 {
            cloth.solve_frame = Some(ClothSolveFrame {
                world_from_node,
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
            world_from_node,
            wind,
            steps,
        } = self.solve_frame.take().expect("active cloth");
        let sheet = self.sheet.as_mut().expect("sheet");
        for _ in 0..steps {
            sheet.step_in_world(MAX_TIMESTEP, &self.solver, wind, world_from_node);
        }
        Sheet::fill_normals(&sheet.places, &sheet.indices, &mut sheet.normals);
        let local_from_game = world_from_node.inverse();
        let local = local_from_game.matrix3;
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
                .map(|n| local.mul_vec3(*n).normalize_or(Vec3::Y).to_array()),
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

#[cfg(test)]
mod tests {
    use super::super::{ClothPlugin, rest_mesh};
    use super::*;
    use crate::movement::ground::{PhysicsClockSet, PhysicsStep};
    use paragon_assets::Cloth;

    #[test]
    fn cpu_cloth_moves_pinned_vertices_with_a_moved_and_rotated_node() {
        #[derive(Resource, Default)]
        struct Steps(u32);

        let mut app = App::new();
        app.add_plugins((TransformPlugin, ClothPlugin))
            .init_resource::<Time<Real>>()
            .init_resource::<Time<Virtual>>()
            .init_resource::<Assets<Mesh>>()
            .init_resource::<Steps>()
            .add_systems(
                Update,
                (|steps: Res<Steps>, mut physics: ResMut<PhysicsStep>| {
                    physics.substeps = steps.0;
                })
                .after(PhysicsClockSet),
            );
        app.world_mut().spawn((LevelRoot, Transform::IDENTITY));
        app.world_mut().spawn((Camera3d::default(), Transform::IDENTITY));

        let rest = [Vec3::Z, Vec3::X + Vec3::Z, Vec3::Y];
        let cloth = Cloth {
            material: String::new(),
            stretching_stiffness: 1.0,
            bending_stiffness: 0.1,
            damping: 0.0,
            density: 1.0,
            solver_iterations: 5,
            external_acceleration: [0.0; 3],
            flags: Cloth::GRAVITY,
            positions: rest.iter().map(Vec3::to_array).collect(),
            uvs: vec![[0.0, 0.0]; rest.len()],
            indices: vec![0, 1, 2],
            attachments: Vec::new(),
        };
        let held = vec![0, 1];
        let mesh = app.world_mut().resource_mut::<Assets<Mesh>>().add(rest_mesh(&cloth));
        let bone = app.world_mut().spawn(Transform::IDENTITY).id();
        let node = app
            .world_mut()
            .spawn((
                ClothNode::with_shape_held(&cloth, mesh.clone(), held),
                Transform::IDENTITY,
                ChildOf(bone),
                InheritedVisibility::VISIBLE,
            ))
            .id();

        app.world_mut().resource_mut::<Steps>().0 = 1;
        app.update();

        // Translate and rotate the parent bone; pinned vertices must move in world space
        // with the node rather than snapping back to their birth-frame coordinates.
        let moved = Transform {
            translation: Vec3::new(3.5, -1.25, 0.75),
            rotation: Quat::from_rotation_z(0.6),
            scale: Vec3::ONE,
        };
        *app.world_mut().get_mut::<Transform>(bone).unwrap() = moved;
        app.update();

        let cloth_node = app.world().get::<ClothNode>(node).unwrap();
        assert!(cloth_node.gpu_sheet.is_none());
        let sheet = cloth_node.sheet.as_ref().expect("cpu sheet");
        let world_from_node = moved.compute_affine();
        for i in [0, 1] {
            let expected_world = world_from_node.transform_point3(rest[i]);
            assert!(
                sheet.places[i].distance(expected_world) < 1e-5,
                "pinned vertex {i} world pos {:?} must track moved node {:?}",
                sheet.places[i],
                expected_world
            );
        }

        let positions = app
            .world()
            .resource::<Assets<Mesh>>()
            .get(&mesh)
            .unwrap()
            .attribute(Mesh::ATTRIBUTE_POSITION)
            .unwrap()
            .as_float3()
            .unwrap();
        for i in [0, 1] {
            let local = Vec3::from_array(positions[i]);
            assert!(
                local.distance(rest[i]) < 1e-5,
                "pinned vertex {i} mesh-local pos {local:?} must stay at rest {:?}",
                rest[i]
            );
        }
        assert!(
            Vec3::from_array(positions[2]).distance(rest[2]) > 1e-3,
            "unpinned vertex must continue simulating under gravity and motion"
        );
    }
}
