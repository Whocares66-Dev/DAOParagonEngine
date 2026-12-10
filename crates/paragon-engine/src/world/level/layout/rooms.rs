//! The models and their node trees placed by a level's rooms.

use super::tells_texture_variant;
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::render::state::Sampler;
use crate::world::level::lights::{LevelBody, LevelChoice, ObjectLighting, SceneLights};
use crate::world::level::loader::Loader;
use crate::world::level::{LevelBounds, quat};
use bevy::math::Rect;
use bevy::pbr::Lightmap;
use bevy::prelude::*;
use paragon_assets::Room;

/// The EnvModelCutAwayOverride for which a room's model creation calls `Object::SetEnvModelCutAwayOverride` with false
/// (0x0053A73D): none of the model's meshes cut away.
const ENV_MODEL_CUT_AWAY_NONE: u8 = 1;
/// The EnvModelCutAwayOverride for which it calls it with true (0x0053A745): all of the model's meshes cut away.
const ENV_MODEL_CUT_AWAY_ALL: u8 = 2;

pub(super) struct RoomDraw {
    pub(super) placed_count: usize,
    pub(super) drawn: usize,
    pub(super) ported: usize,
    pub(super) bounds: Option<LevelBounds>,
}

fn room_lighting(scene: &SceneLights, body: LevelBody, override_ambient: Option<Vec3>) -> ObjectLighting {
    let owner_prop = body.owner_prop;
    let LevelChoice { lamps, probe, ambient } = scene.level_choice(body);
    ObjectLighting {
        lamps,
        // ChooseForLevel fills the ambient group only for the prop-class Object flag 0x10000.
        // The whole level's ambient list is scored without a room, distance or size test.
        ambient: if owner_prop {
            override_ambient.unwrap_or(ambient)
        } else {
            Vec3::ZERO
        },
        probe,
        owner_prop,
    }
}

pub(super) fn spawn(
    commands: &mut Commands,
    loader: &mut Loader,
    world: Entity,
    rooms: &[(String, Room)],
    ids: &[Option<i32>],
    scene: &SceneLights,
    override_ambient: Option<Vec3>,
    lightmaps: bool,
    lightmap_srgb: bool,
    chunked: bool,
) -> RoomDraw {
    let (mut placed_count, mut drawn, mut ported) = (0usize, 0usize, 0usize);
    let (mut low, mut high) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    // The rooms' animation trees, each read once for the models' default animations (room_anim.rs).
    let mut room_trees = crate::world::room_anim::RoomTrees::default();
    // Each node's entity and place in the level, its parents' composed, for the lamps it is given.
    let mut spawned = Vec::new();
    for ((room_name, room), &room_id) in rooms.iter().zip(ids) {
        let (at, turn) = room.transform();
        let turn = quat(turn);
        let room_matrix = Mat4::from_rotation_translation(turn, Vec3::from_array(at));
        let room_entity = commands
            .spawn((
                Name::new(room_name.clone()),
                Transform {
                    translation: Vec3::from_array(at),
                    rotation: turn,
                    ..default()
                },
                Visibility::default(),
                ChildOf(world),
            ))
            .id();
        if let Some(id) = room_id {
            commands.entity(room_entity).insert(crate::world::rooms::RoomNode(id));
        }

        let models = {
            let _phase = paragon_assets::profile::phase("room.models() (shim)");
            room.models()
        };
        // In chunked exterior terrain levels (`EC::CExteriorChunk::ReadRmlHeader` 0x005CD970), `<chunk>_0.rml` and
        // `<chunk>_1.rml` hold parallel 1-to-1 `EnvRoomModelList` arrays; a model present in detail 0 whose detail 1
        // slot is empty (`ChunkTile::SetDetail` 0x005CCBC0) cross-fades across the 80 m +- 0.5 m tile LOD boundary.
        let coarse_models = chunked
            .then(|| {
                let lower = room_name.to_ascii_lowercase();
                let stem = lower.strip_suffix("_0.rml")?;
                let bytes = loader.install.read(&format!("{stem}_1.rml")).ok()?;
                Some(Room::parse(&bytes).ok()?.models())
            })
            .flatten();
        for (model_index, mut placed) in models.into_iter().enumerate() {
            placed_count += 1;
            // As core's level::InLevel places it, then into Bevy's space: (x, y, z) is (x, z, -y).
            let p = turn * Vec3::from_array(placed.at) + Vec3::from_array(at);
            let p = Vec3::new(p.x, p.z, -p.y);
            (low, high) = (low.min(p), high.max(p));
            // LoadRml (0x005CEA80) skips nameless or missing models and places the rest in list order.
            if placed.file.is_empty() {
                continue;
            }
            let Some(model) = loader.draw_model(&placed.file) else {
                continue;
            };
            let transform = Transform {
                translation: Vec3::from_array(placed.at),
                rotation: quat(placed.turn),
                scale: Vec3::splat(placed.scale),
            };
            let placed_entity = commands
                .spawn((
                    Name::new(placed.file.clone()),
                    transform,
                    Visibility::default(),
                    ChildOf(room_entity),
                ))
                .id();
            if coarse_models
                .as_ref()
                .and_then(|coarse| coarse.get(model_index))
                .is_some_and(|coarse| coarse.file.is_empty())
            {
                let centre = placed.bounds_center.unwrap_or_else(|| room.bounds_center());
                commands
                    .entity(placed_entity)
                    .insert(crate::render::material_fade::ChunkTileModel(
                        paragon_core::rendering::material_instance::TileFadeState::fine_only(
                            centre,
                            placed.bounds_radius,
                        ),
                    ));
            }
            // For a scale other than 1 the game's world bounding sphere (core's `get_world_bounding_sphere`,
            // 0x00545540) takes the stored box, already scaled by SetUniformScale (0x00545330), through the scale
            // again, so its centre is scaled twice and its radius once (an exe fault, read only by culling); Bevy's
            // culling is its own.
            let placed_matrix = room_matrix * transform.to_matrix();
            let nodes = {
                let _phase = paragon_assets::profile::phase("model.nodes() (shim)");
                model.nodes()
            };
            // Room model creation calls Object::SetEnvModelCutAwayOverride (0x00546650) for 1 or 2, setting every
            // mesh's byte and the object's emitter flag. For other values each mesh keeps its own byte.
            let cut_away_override = match placed.cut_away_override {
                ENV_MODEL_CUT_AWAY_NONE => Some(false),
                ENV_MODEL_CUT_AWAY_ALL => Some(true),
                _ => None,
            };
            // The engine's .rml loop has no filter on the model's kind (0x005CEA80): any placed model whose
            // hierarchy has emitters plays them (vfx.rs skips the rest). Not ported: the loop's second list, the
            // .rml's EnvScatterInstanceList (3365, read by World::ReadScatterObject 0x00A288E0 after the 3050 models),
            // which is empty in all 3,526 shipped .rml (dev/exe_ledger.csv, 0x00A288E0).
            commands.entity(placed_entity).insert(crate::render::vfx::RoomEffect {
                model: std::mem::take(&mut placed.file),
                scale: placed.scale,
                params: std::mem::take(&mut placed.user_params),
                cut_away: cut_away_override.unwrap_or(false),
            });
            // The placed model's Object is flagged 0x10000 by any prop-class mesh (`ObjectLighting::owner_prop`).
            let owner_prop = model.owner_prop(loader);
            // Its default animation: its nodes are driven by a player on the placed model's entity.
            let room_animation = crate::world::room_anim::animation_of(loader.install, &placed, &mut room_trees);
            let animated = room_animation.is_some();
            if let Some(found) = room_animation {
                commands
                    .entity(placed_entity)
                    .insert(crate::world::room_anim::RoomAnimation {
                        clip: found.clip,
                        speed: found.speed,
                        looping: !found.no_loop,
                        rest: nodes
                            .iter()
                            .map(|n| (n.name.to_ascii_lowercase(), Vec3::from_array(n.translation)))
                            .collect(),
                    });
            }
            spawned.clear();
            spawned.reserve(nodes.len());
            let tell_meshes = tells_texture_variant(&placed);
            for (index, node) in nodes.iter().enumerate() {
                let local = Transform {
                    translation: Vec3::from_array(node.translation),
                    rotation: quat(node.rotation),
                    scale: Vec3::splat(node.scale),
                };
                let (parent, parent_matrix) = node
                    .parent
                    .and_then(|p| spawned.get(p).copied())
                    .unwrap_or((placed_entity, placed_matrix));
                let matrix = parent_matrix * local.to_matrix();
                let mut entity = commands.spawn((
                    Name::new(node.name.clone()),
                    local,
                    Visibility::default(),
                    ChildOf(parent),
                ));
                if animated {
                    entity.insert(crate::world::room_anim::driven_by(placed_entity, &node.name));
                }
                if let Some(mesh) = &node.mesh
                    && let Some((handle, low, high)) = {
                        let colours = loader.is_water(&mesh.material);
                        loader.chunk(&model.mesh_file, &mesh.chunk, colours)
                    }
                {
                    // A room's model is drawn without a skin.
                    let handle = loader.unskinned(&handle);
                    let cut_away = cut_away_override.unwrap_or(mesh.cut_away);
                    drawn += 1;
                    let lighting_phase = paragon_assets::profile::phase("mesh node lighting");
                    // ChooseForLevel's sphere: the chunk's bounds sphere, its centre put by the
                    // node's matrix and its radius not scaled (lib-agent-2's lvlpick note). The .msh's
                    // MeshBoundsSphere (8019) is the sphere through its box's corners about the box's
                    // centre (core's model::Bounds, DAOLib #208), the box of the chunk's places: the
                    // box of the positions here gives the same sphere.
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let radius = (high - low).length() * 0.5;
                    // The lamps and the probe in the chunk's room: a room's mesh is of the room whose .rml placed it
                    // (`CRoom::TakeInObjects` 0x005D2970 gives each model object of its placements the room,
                    // 0x005D2A24: `Object::SetRoom`, whose nodes keep the room's id), as its layout's lamps are.
                    let lighting = room_lighting(
                        scene,
                        LevelBody {
                            centre,
                            radius,
                            room: room_id,
                            kind: paragon_core::rendering::lights::manager::RENDERABLE_MESH,
                            owner_prop,
                        },
                        override_ambient,
                    );
                    // The first record of the mesh's exact name (0x00548860 compares with 0x004C0DE0, case-sensitive,
                    // in order); a mesh with none keeps its own material. Over the install's 154499 lookups in 6027
                    // rooms the exact and the case-blind find never differ (examples/lightmap_case.rs).
                    let part = lightmaps
                        .then(|| loader.room_lightmap(&placed, mesh, tell_meshes))
                        .flatten();
                    drop(lighting_phase);
                    let materials = loader.materials(&mesh.material, part.as_ref(), &lighting);
                    let is_drawn = loader.is_drawn(&mesh.material);
                    if matches!(materials.vanilla, Vanilla::Static(_)) {
                        ported += 1;
                    }
                    // A distortion material's second pass is a second draw of the mesh. dadefaultsub.sub.xml
                    // (subqueuefiles.erf) orders them: "Distortion_Diffuse" draws class distortion_diffuse `render pass
                    // 1` (the mask) after staticgeomend and before the distortion composite, and TransparentGeometry
                    // draws its `render pass 0` (the blended surface) after it, so the surface lies over the distorted
                    // frame: the distortion child here (the transmissive phase) comes before the blended surface (the
                    // transparent phase), as the game's.
                    let distortion = loader.distortion_over(&mesh.material);
                    // Bevy's lightmap, for the stand-ins; the ported shader reads its own.
                    let lightmap = {
                        let _phase = paragon_assets::profile::phase("mesh node lightmap");
                        part.as_ref().and_then(|part| {
                            loader
                                .image_or_none(&part.atlas, lightmap_srgb, Sampler::LINEAR_CLAMP)
                                .map(|atlas| {
                                    let [u, v, su, sv] = part.offset_scale;
                                    Lightmap {
                                        image: atlas,
                                        uv_rect: Rect::new(u, v, u + su, v + sv),
                                        bicubic_sampling: false,
                                    }
                                })
                        })
                    };
                    if is_drawn {
                        let over_mesh = distortion.as_ref().map(|_| handle.clone());
                        let casts_shadow = paragon_core::rendering::shadow_partition::casts_into_sun_maps(
                            paragon_core::rendering::shadow_partition::CasterSource::Level,
                            mesh.casts_shadow,
                        );
                        crate::render::render_path::insert_rendered_mesh(
                            &mut entity,
                            Mesh3d(handle),
                            materials,
                            lightmap,
                            casts_shadow,
                        );
                        if let Some((distortion, over_mesh)) = distortion.zip(over_mesh) {
                            info!("{}: {} drawn with its distortion pass too", node.name, mesh.material);
                            let parent = entity.id();
                            let mut over = commands.spawn_empty();
                            crate::render::render_path::insert_rendered_mesh(
                                &mut over,
                                (
                                    Name::new(format!("{} distortion", node.name)),
                                    Transform::default(),
                                    Visibility::default(),
                                    ChildOf(parent),
                                    Mesh3d(over_mesh),
                                ),
                                PathMaterials {
                                    vanilla: Vanilla::Distortion(distortion),
                                    instance: None,
                                },
                                None,
                                false,
                            );
                            // The mask is a second draw of the one mesh node, whose cut-away byte is the overridden one.
                            if cut_away {
                                over.insert(crate::camera::cutoff::CutAway);
                            }
                            entity = commands.entity(parent);
                        }
                    } else if let Some(lightmap) = lightmap {
                        entity.insert(crate::render::render_path::PathLightmap(lightmap));
                    }
                    if let Some(id) = room_id {
                        entity.insert(crate::world::rooms::RoomMember(id));
                    }
                    if cut_away {
                        entity.insert(crate::camera::cutoff::CutAway);
                    }
                } else if node.kind == "nclt"
                    && let Some(cloth) = model.source.cloth(index)
                {
                    // A banner or flag: the centre of its rest mesh in the level for the lamps it is given.
                    let (low, high) = cloth.positions.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| {
                        (l.min(Vec3::from_array(*p)), h.max(Vec3::from_array(*p)))
                    });
                    let centre = matrix.transform_point3((low + high) * 0.5);
                    let radius = (high - low).length() * 0.5;
                    let lighting = room_lighting(
                        scene,
                        LevelBody {
                            centre,
                            radius,
                            room: room_id,
                            kind: paragon_core::rendering::lights::manager::RENDERABLE_CLOTH,
                            owner_prop,
                        },
                        override_ambient,
                    );
                    if loader.spawn_cloth(&mut entity, &cloth, &lighting) {
                        drawn += 1;
                        if let Some(id) = room_id {
                            entity.insert(crate::world::rooms::RoomMember(id));
                        }
                    }
                }
                spawned.push((entity.id(), matrix));
            }
        }
    }

    RoomDraw {
        placed_count,
        drawn,
        ported,
        bounds: (placed_count > 0).then_some(LevelBounds { min: low, max: high }),
    }
}

#[cfg(test)]
mod tests {
    use super::room_lighting;
    use crate::world::level::lights::{LevelBody, LevelLamp, RoomsLights, SceneLights};
    use bevy::platform::collections::HashMap;
    use bevy::prelude::*;
    use paragon_core::rendering::lights::{manager::RENDERABLE_MESH, sun::SceneLayout};

    fn test_lamps() -> Vec<LevelLamp> {
        let static_in_room = |at: Vec3, colour: f32, room: i32| LevelLamp {
            at,
            colour: Vec3::splat(colour),
            radius: 10.0,
            version: 0,
            is_static: true,
            room: Some(room),
            flicker: Default::default(),
        };
        vec![
            static_in_room(Vec3::new(5.0, 0.0, 0.0), 0.2, 1), // 0: dim & far
            static_in_room(Vec3::new(2.0, 0.0, 0.0), 0.7, 1), // 1: top 3 (#3)
            static_in_room(Vec3::new(4.0, 0.0, 0.0), 0.3, 1), // 2: dimmer
            static_in_room(Vec3::new(0.5, 0.0, 0.0), 1.0, 1), // 3: brightest & closest (#1)
            static_in_room(Vec3::new(1.0, 0.0, 0.0), 0.9, 1), // 4: second (#2)
            // Brighter lamps that must still be excluded:
            static_in_room(Vec3::ZERO, 2.0, 3), // 5: unreachable room
            LevelLamp {
                at: Vec3::new(20.0, 0.0, 0.0),
                colour: Vec3::splat(2.0),
                radius: 3.0,
                version: 0,
                is_static: true,
                room: Some(1),
                flicker: Default::default(),
            }, // 6: out of range
            LevelLamp {
                at: Vec3::ZERO,
                colour: Vec3::splat(2.0),
                radius: 10.0,
                version: 0,
                is_static: false,
                room: Some(1),
                flicker: Default::default(),
            }, // 7: dynamic lamp
        ]
    }

    fn scene_at_detail(detail: i32, lamps: &[LevelLamp]) -> SceneLights {
        let light_vis = HashMap::from([(1, vec![2])]);
        SceneLights::new(
            detail,
            SceneLayout::None,
            Vec::new(),
            RoomsLights {
                lamps,
                fills: &[],
                probes: &[],
                ambients: &[],
                light_vis,
            },
        )
    }

    #[test]
    fn room_lighting_keeps_only_ranked_static_lamps_for_graphics_detail() {
        let lamps = test_lamps();
        let body = || LevelBody {
            centre: Vec3::ZERO,
            radius: 1.0,
            room: Some(2),
            kind: RENDERABLE_MESH,
            owner_prop: false,
        };

        for detail in [1, 2, 3] {
            let scene = scene_at_detail(detail, &lamps);
            let lighting = room_lighting(&scene, body(), None);
            assert_eq!(lighting.lamps, vec![1, 3, 4], "detail {detail}");
            assert_eq!(lighting.ambient, Vec3::ZERO);
        }

        let low = scene_at_detail(0, &lamps);
        let lighting = room_lighting(&low, body(), None);
        assert_eq!(lighting.lamps, vec![3], "detail 0 caps static lamps to 1");
    }
}
