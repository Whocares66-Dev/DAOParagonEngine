//! A mesh faded by a camera-side rule: its materials copied at the first fade, the opacity written on the copy, the
//! original given back at 1 (the roofs' and the near fade's, camera/; the open doors', world/doors.rs).

use crate::render::material::{character::DaoCharacter, static_mesh::DaoStatic};
use crate::render::render_path::{PathMaterials, Vanilla};
use crate::render::state::Draw;
pub(crate) use crate::render::state::FadeMode;
use bevy::prelude::*;
use paragon_core::rendering::material_instance::{ModelOpacity, apply_model_opacity, render, set_model_opacity};

/// Marker on a mesh currently faded by a camera-side or LOD rule; its private-copy state lives in
/// [`PathMaterials::override_state`] so fade and glow/darkness overrides compose on a single private clone.
#[derive(Component)]
#[component(storage = "SparseSet")]
pub(crate) struct CameraFaded;

/// Active fade state tracked inside [`MaterialOverride`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ActiveFade {
    pub(crate) mode: FadeMode,
    /// Tint bits on `original` when the fade started, so external in-place tint mutations on `own` (outside
    /// `apply_part_tint`) are never lost when the fade ends.
    pub(crate) snapshot_tint: Option<[u32; 4]>,
}

/// Active glow RGB and/or room-darkness tint state tracked inside [`MaterialOverride`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ActiveTint {
    pub(crate) authored_tint: Vec4,
    pub(crate) glow_rgb: Vec3,
    pub(crate) darkness: f32,
}

/// Private-copy state shared by orthogonal per-mesh material overrides (camera/LOD fade and glow/darkness tint).
///
/// Keeping one `(original, own)` pair on [`PathMaterials`] ensures fade and tint never wrap each other's clones in
/// nested layers, never lose the true authored `original` handle across arbitrary start/end interleavings, and stay
/// consistent immediately within the same frame before deferred `Commands` flush.
#[derive(Clone, Debug)]
pub(crate) struct MaterialOverride {
    pub(crate) original: Vanilla,
    pub(crate) own: Vanilla,
    pub(crate) fade: Option<ActiveFade>,
    pub(crate) tint: Option<ActiveTint>,
    /// Set when an ended fade left `own` with a permanent opacity override (`original` had `misc.x != 1.0`) or
    /// detected an external in-place tint mutation on `own`, so `own` is kept even after `tint` later clears.
    pub(crate) keep_own: bool,
}

/// Whether two [`Vanilla`] material handles refer to the same underlying asset.
pub(crate) fn same_vanilla(a: &Vanilla, b: &Vanilla) -> bool {
    match (a, b) {
        (Vanilla::Static(x), Vanilla::Static(y)) => x == y,
        (Vanilla::Character(x), Vanilla::Character(y)) => x == y,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    }
}

/// Drops any stale [`MaterialOverride`] if an external system replaced `materials.vanilla` underneath it.
pub(crate) fn sanitize_override(materials: &mut PathMaterials) {
    if materials
        .override_state
        .as_deref()
        .is_some_and(|ov| !same_vanilla(&materials.vanilla, &ov.own))
    {
        materials.override_state = None;
    }
}

#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct FadeAssets<'w> {
    statics: ResMut<'w, Assets<DaoStatic>>,
    characters: ResMut<'w, Assets<DaoCharacter>>,
}

/// The mml_fOpacityMultiplier `MaterialStateOverride::End` leaves (the FLD1 at 0x004F3289), whatever the material had.
pub(crate) const ENDED_MULTIPLIER: f32 = 1.0;

impl FadeAssets<'_> {
    /// One mesh at `alpha`: its own copies made at the first fade, blended and under the render state `mode` (the
    /// caller's) overrides, mml_fOpacityMultiplier the opacity itself (`SetOpacity` 0x004F43C0 writes it over the
    /// instance's own). A cutoff's `alpha` is one core's `apply_cutoff_to_mesh` fades to, which never ends. A tile's is
    /// [`set_model_opacity`]'s, whose end gives a faded mesh back as a model's does and leaves one never faded. A
    /// model's is [`apply_model_opacity`]'s, and at its end the multiplier 1 and the pass's own state (the original
    /// given back when that is what it has), on a mesh never faded too: `End` (0x004F3200) writes 1 through the
    /// instance's parameter where it has one (`GetFloatParameter` 0x004F2FD0), and a multiplier other than 1 is one its
    /// material gave it.
    pub(crate) fn set(
        &mut self,
        commands: &mut Commands,
        entity: Entity,
        materials: &mut PathMaterials,
        alpha: f32,
        mode: FadeMode,
    ) {
        sanitize_override(materials);
        let alpha = match mode {
            FadeMode::Model => match apply_model_opacity(alpha) {
                ModelOpacity::Faded(alpha) => Some(alpha),
                ModelOpacity::Ended => None,
            },
            FadeMode::Tile { .. } => match set_model_opacity(alpha) {
                ModelOpacity::Faded(alpha) => Some(alpha),
                ModelOpacity::Ended => None,
            },
            // The caller's rule has already chosen to fade (the cutoff's `apply_cutoff_to_mesh`).
            _ => Some(alpha),
        };
        let Some(alpha) = alpha else {
            let has_fade = materials.override_state.as_deref().is_some_and(|ov| ov.fade.is_some());
            if !has_fade {
                // A tile's end is called only on a mesh in mode 5 (0x005CC9A8): one never faded is left as it is.
                if matches!(mode, FadeMode::Tile { .. }) {
                    return;
                }
                // `End` (0x00A61493) is run on every mesh, faded before or not: one whose multiplier is not the one it
                // leaves is given it on a copy of its own, the material being shared.
                let check = materials
                    .override_state
                    .as_deref()
                    .map_or(&materials.vanilla, |ov| &ov.original);
                if !self.ends_as_original(check) {
                    if let Some(ov) = materials.override_state.as_deref_mut() {
                        self.write_vanilla(&ov.own, &ov.original, None, mode);
                        ov.keep_own = true;
                    } else {
                        let original = materials.vanilla.clone();
                        let own = self.own_vanilla(&original);
                        self.write_vanilla(&own, &original, None, mode);
                        materials.vanilla = own;
                    }
                }
                return;
            }

            let mut ov = materials.override_state.take().expect("checked above");
            let active_fade = ov.fade.take().expect("checked above");
            if matches!(active_fade.mode, FadeMode::Model) {
                commands
                    .entity(entity)
                    .try_remove::<crate::render::shadow::FadeoutObject>();
            }
            commands.entity(entity).try_remove::<CameraFaded>();

            let external_tint_mutated =
                ov.tint.is_none() && self.tint_bits(&materials.vanilla) != active_fade.snapshot_tint;
            let ends_orig = self.ends_as_original(&ov.original);
            if ov.tint.is_none() && !ov.keep_own && !external_tint_mutated && ends_orig {
                materials.vanilla = ov.original;
            } else {
                self.write_vanilla(&ov.own, &ov.original, None, mode);
                if !ends_orig || external_tint_mutated {
                    ov.keep_own = true;
                }
                if ov.tint.is_some() {
                    materials.override_state = Some(ov);
                }
            }
            return;
        };

        if let Some(ov) = materials.override_state.as_deref_mut() {
            if let Some(active_fade) = &mut ov.fade {
                self.write_vanilla(&ov.own, &ov.original, Some(alpha), mode);
                if active_fade.mode != mode {
                    if matches!(mode, FadeMode::Model) {
                        commands.entity(entity).try_insert(crate::render::shadow::FadeoutObject);
                    } else if matches!(active_fade.mode, FadeMode::Model) {
                        commands
                            .entity(entity)
                            .try_remove::<crate::render::shadow::FadeoutObject>();
                    }
                    active_fade.mode = mode;
                }
            } else {
                let snapshot_tint = self.tint_bits(&ov.original);
                self.write_vanilla(&ov.own, &ov.original, Some(alpha), mode);
                ov.fade = Some(ActiveFade { mode, snapshot_tint });
                if matches!(mode, FadeMode::Model) {
                    commands.entity(entity).try_insert(crate::render::shadow::FadeoutObject);
                }
                commands.entity(entity).try_insert(CameraFaded);
            }
        } else {
            let original = materials.vanilla.clone();
            let snapshot_tint = self.tint_bits(&original);
            let own = self.own_vanilla(&original);
            self.write_vanilla(&own, &original, Some(alpha), mode);
            materials.vanilla = own.clone();
            materials.override_state = Some(Box::new(MaterialOverride {
                original,
                own,
                fade: Some(ActiveFade { mode, snapshot_tint }),
                tint: None,
                keep_own: false,
            }));
            if matches!(mode, FadeMode::Model) {
                commands.entity(entity).try_insert(crate::render::shadow::FadeoutObject);
            }
            commands.entity(entity).try_insert(CameraFaded);
        }
    }

    /// Restore a cut-away mesh to its original opaque material when the roof cutoff returns to 1.0, preventing
    /// meshes faded to near-zero before hiding from staying transparent when shown again at once (e.g. entering a
    /// conversation, resetting the camera, or finishing a fade in a single step).
    pub(crate) fn restore_cutoff(&mut self, commands: &mut Commands, entity: Entity, materials: &mut PathMaterials) {
        sanitize_override(materials);
        let has_fade = materials.override_state.as_deref().is_some_and(|ov| ov.fade.is_some());
        if !has_fade {
            return;
        }
        let mut ov = materials.override_state.take().expect("checked above");
        let active_fade = ov.fade.take().expect("checked above");
        if matches!(active_fade.mode, FadeMode::Model) {
            commands
                .entity(entity)
                .try_remove::<crate::render::shadow::FadeoutObject>();
        }
        commands.entity(entity).try_remove::<CameraFaded>();

        let external_tint_mutated =
            ov.tint.is_none() && self.tint_bits(&materials.vanilla) != active_fade.snapshot_tint;
        if ov.tint.is_none() && !ov.keep_own && !external_tint_mutated {
            materials.vanilla = ov.original;
        } else {
            self.restore_original_opacity_and_state_vanilla(&ov.own, &ov.original);
            if external_tint_mutated {
                ov.keep_own = true;
            }
            if ov.tint.is_some() {
                materials.override_state = Some(ov);
            }
        }
    }

    fn tint_bits(&self, vanilla: &Vanilla) -> Option<[u32; 4]> {
        match vanilla {
            Vanilla::Static(h) => self.statics.get(h).map(|m| m.params.tint.to_array().map(f32::to_bits)),
            Vanilla::Character(h) => self
                .characters
                .get(h)
                .map(|m| m.params.tint.to_array().map(f32::to_bits)),
            _ => None,
        }
    }

    fn restore_original_opacity_and_state_vanilla(&mut self, target: &Vanilla, original: &Vanilla) {
        match (target, original) {
            (Vanilla::Static(h), Vanilla::Static(o)) => {
                let Some((opacity, state, order)) = self.statics.get(o).map(|m| (m.params.misc.x, m.state, m.order))
                else {
                    return;
                };
                if self.statics.get(h).is_some_and(|m| {
                    m.params.misc.x.to_bits() != opacity.to_bits()
                        || m.state != state
                        || m.order.to_bits() != order.to_bits()
                }) && let Some(mut m) = self.statics.get_mut(h)
                {
                    m.params.misc.x = opacity;
                    m.state = state;
                    m.order = order;
                }
            }
            (Vanilla::Character(h), Vanilla::Character(o)) => {
                let Some((opacity, state, order)) = self.characters.get(o).map(|m| (m.params.misc.x, m.state, m.order))
                else {
                    return;
                };
                if self.characters.get(h).is_some_and(|m| {
                    m.params.misc.x.to_bits() != opacity.to_bits()
                        || m.state != state
                        || m.order.to_bits() != order.to_bits()
                }) && let Some(mut m) = self.characters.get_mut(h)
                {
                    m.params.misc.x = opacity;
                    m.state = state;
                    m.order = order;
                }
            }
            _ => {}
        }
    }

    /// Copies of `original`'s material, a mesh's own to write.
    fn own_vanilla(&mut self, original: &Vanilla) -> Vanilla {
        match original {
            Vanilla::Static(h) => self
                .statics
                .get(h)
                .cloned()
                .map_or(original.clone(), |m| Vanilla::Static(self.statics.add(m))),
            Vanilla::Character(h) => self
                .characters
                .get(h)
                .cloned()
                .map_or(original.clone(), |m| Vanilla::Character(self.characters.add(m))),
            other => other.clone(),
        }
    }

    /// Whether a model's fade's end leaves the original's materials as they are: when the original's multiplier is
    /// already the one `End` leaves. Only a model's fade and a tile's end.
    fn ends_as_original(&self, original: &Vanilla) -> bool {
        let opacity = match original {
            Vanilla::Static(o) => self.statics.get(o).map(|m| m.params.misc.x),
            Vanilla::Character(o) => self.characters.get(o).map(|m| m.params.misc.x),
            _ => None,
        };
        opacity.is_none_or(|x| x == ENDED_MULTIPLIER)
    }

    /// The fade at `alpha` (none: a model's, ended) on `target`, from the original's state: blended while faded, the
    /// original's blending at the end; the opacity [`multiplier`]'s; the draw-group depth bias shifted to the fade
    /// attribute's group while faded and restored on end.
    fn write_vanilla(&mut self, target: &Vanilla, original: &Vanilla, alpha: Option<f32>, mode: FadeMode) {
        let opacity = multiplier(alpha);
        let changed = |held_opacity: f32, held_state, state, held_order: f32, order: f32| {
            held_opacity.to_bits() != opacity.to_bits()
                || held_state != state
                || held_order.to_bits() != order.to_bits()
        };
        match (target, original) {
            (Vanilla::Static(h), Vanilla::Static(o)) => {
                let Some((orig_state, orig_order, orig_orders)) =
                    self.statics.get(o).map(|m| (m.state, m.order, m.orders))
                else {
                    return;
                };
                let state = faded_state(orig_state, alpha, mode);
                let order = if alpha.is_some() {
                    orig_orders.faded_order(orig_order, mode, false)
                } else {
                    orig_order
                };
                if self
                    .statics
                    .get(h)
                    .is_some_and(|m| changed(m.params.misc.x, m.state, state, m.order, order))
                    && let Some(mut m) = self.statics.get_mut(h)
                {
                    m.params.misc.x = opacity;
                    m.state = state;
                    m.order = order;
                }
            }
            (Vanilla::Character(h), Vanilla::Character(o)) => {
                let Some((orig_state, orig_order, orig_orders)) =
                    self.characters.get(o).map(|m| (m.state, m.order, m.orders))
                else {
                    return;
                };
                let state = faded_state(orig_state, alpha, mode);
                let order = if alpha.is_some() {
                    orig_orders.faded_order(orig_order, mode, false)
                } else {
                    orig_order
                };
                if self
                    .characters
                    .get(h)
                    .is_some_and(|m| changed(m.params.misc.x, m.state, state, m.order, order))
                    && let Some(mut m) = self.characters.get_mut(h)
                {
                    m.params.misc.x = opacity;
                    m.state = state;
                    m.order = order;
                }
            }
            _ => {}
        }
    }
}

/// The state a pass is drawn under with the fade at `alpha` (none: a model's, ended). The pass's own state at the end.
/// While faded, the mode's state, and one that draws nothing where core's [`render`] says the instance's passes are not
/// drawn (`MaterialObjectInstance::Render` 0x004F5840 at an opacity of exactly 0). The fade's override is applied
/// whenever the mesh is faded. A corpse's fade (scripting/death.rs `fade_part`) takes its state here too.
pub(crate) fn faded_state(state: Draw, alpha: Option<f32>, mode: FadeMode) -> Draw {
    match alpha {
        None => state,
        Some(alpha) if render(true, Some(alpha)) => state.faded(mode),
        Some(_) => state.faded(mode).skipped(),
    }
}

/// The mml_fOpacityMultiplier of a mesh faded to `alpha` (none: a model's fade, ended): the alpha itself (`SetOpacity`
/// 0x004F43C0, the model's and the cutoff's alike), [`ENDED_MULTIPLIER`] at a model's end (`ApplyModelOpacity`
/// 0x00A61280) and at a tile's (`ChunkTile::SetModelOpacity` 0x005CC7D0), the only fades that end.
fn multiplier(alpha: Option<f32>) -> f32 {
    alpha.unwrap_or(ENDED_MULTIPLIER)
}

/// A fine-detail-only model placed by an exterior chunk tile (`<level>_<x>_<y>_0.rml` where `<level>_<x>_<y>_1.rml`
/// leaves the slot empty): `EC::ChunkTile` (`0x005CCFE0` `ChooseDetail`, `0x005CCBC0` `SetDetail`, `0x005CD180`
/// `Update`) cross-fades its meshes through `FadeMode::Tile` (`0x005CC7D0` `SetModelOpacity`, `LODFade` attribute
/// `0x20`) across the 80 m +- 0.5 m detail boundary.
#[derive(Component)]
pub(crate) struct ChunkTileModel(pub paragon_core::rendering::material_instance::TileFadeState);

/// Active exterior chunk-tile fade counter (`ChunkManager::activeFades`, `+0x4D0`), incremented on `TileFade::Begin`
/// (`0x005CBC20`) and decremented on `TileFade::End` (`0x005CBD60`).
#[derive(Resource, Default)]
pub(crate) struct ActiveTileFades(pub usize);

fn apply_tile_opacity(
    commands: &mut Commands,
    root: Entity,
    opacity: f32,
    biased: bool,
    children: &Query<&Children>,
    meshes: &mut Query<&mut PathMaterials>,
    assets: &mut FadeAssets,
    pending: &mut std::collections::VecDeque<Entity>,
) {
    pending.clear();
    pending.push_back(root);
    while let Some(node) = pending.pop_front() {
        if let Ok(kids) = children.get(node) {
            pending.extend(kids.iter());
        }
        if let Ok(mut materials) = meshes.get_mut(node) {
            assets.set(commands, node, &mut materials, opacity, FadeMode::Tile { biased });
        }
    }
}

fn scaled_tile_viewer(
    center: [f32; 3],
    viewer: [f32; 3],
    lod_distance: crate::render::enhancements::LodDistanceMode,
) -> [f32; 3] {
    match lod_distance.multiplier() {
        None => center,
        Some(mult) if (mult - 1.0).abs() < f32::EPSILON => viewer,
        Some(mult) => {
            let inv = 1.0 / mult;
            [
                center[0] + (viewer[0] - center[0]) * inv,
                center[1] + (viewer[1] - center[1]) * inv,
                center[2] + (viewer[2] - center[2]) * inv,
            ]
        }
    }
}

/// `EC::CExteriorChunk::Update` (`0x005CE410`) -> `EC::ChunkTile::Update` (`0x005CD180`): updates every exterior
/// chunk-tile model against `ChunkManager::streamPoint` (`LayoutOrigin` in gameplay, or the scene camera's position in
/// level space when standalone), scaled by [`crate::render::enhancements::GraphicsEnhancements::lod_distance`], and
/// drives `FadeMode::Tile` (`SetModelOpacity` `0x005CC7D0`).
pub(crate) fn update_chunk_tiles(
    mut commands: Commands,
    frame_time: Option<Res<Time<crate::frame::Frame>>>,
    time: Option<Res<Time>>,
    layout_origin: Option<Res<paragon_core::game::performing::LayoutOrigin>>,
    enhancements: Option<Res<crate::render::enhancements::GraphicsEnhancements>>,
    roots: Query<&GlobalTransform, With<crate::world::level::LevelRoot>>,
    cameras: Query<&GlobalTransform, With<crate::render::render_path::PathCamera>>,
    children: Query<&Children>,
    mut tiles: Query<(Entity, &mut ChunkTileModel, &mut Visibility)>,
    mut meshes: Query<&mut PathMaterials>,
    assets: Option<FadeAssets>,
    mut active_fades: ResMut<ActiveTileFades>,
    mut pending: Local<std::collections::VecDeque<Entity>>,
) {
    if tiles.is_empty() {
        if active_fades.0 != 0 {
            active_fades.0 = 0;
        }
        return;
    }
    let Some(mut assets) = assets else {
        return;
    };
    let Some(pos) = layout_origin
        .and_then(|o| o.0)
        .map(paragon_core::math::Vec3::to_array)
        .or_else(|| {
            let root = roots.single().ok()?;
            let camera = cameras.iter().next()?;
            Some(
                root.affine()
                    .inverse()
                    .transform_point3(camera.translation())
                    .to_array(),
            )
        })
    else {
        return;
    };
    let lod_distance = enhancements.map_or(crate::render::enhancements::LodDistanceMode::X1, |e| e.lod_distance);
    let dt = frame_time
        .map(|t| t.delta_secs())
        .or_else(|| time.map(|t| t.delta_secs()))
        .unwrap_or(0.0)
        .min(0.1);
    for (entity, mut tile, mut visibility) in &mut tiles {
        use paragon_core::rendering::material_instance::TileStep;
        let effective_pos = scaled_tile_viewer(tile.0.bounds.center, pos, lod_distance);
        match tile.0.update(dt, effective_pos, &mut active_fades.0) {
            TileStep::Unchanged | TileStep::StartedFade => {}
            TileStep::CrossFade { current, previous } => {
                let (opacity, biased) = if current.0 == 0 {
                    (current.1, current.2)
                } else {
                    (previous.1, previous.2)
                };
                if *visibility != Visibility::Inherited {
                    *visibility = Visibility::Inherited;
                }
                apply_tile_opacity(
                    &mut commands,
                    entity,
                    opacity,
                    biased,
                    &children,
                    &mut meshes,
                    &mut assets,
                    &mut pending,
                );
            }
            TileStep::Settled { active_detail } => {
                apply_tile_opacity(
                    &mut commands,
                    entity,
                    1.0,
                    false,
                    &children,
                    &mut meshes,
                    &mut assets,
                    &mut pending,
                );
                let wanted = if active_detail == 0 {
                    Visibility::Inherited
                } else {
                    Visibility::Hidden
                };
                if *visibility != wanted {
                    *visibility = wanted;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::material::static_mesh::DaoStaticParams;
    use crate::render::state::Draw;
    use bevy::ecs::system::RunSystemOnce;
    use bevy::render::render_resource::BlendFactor;
    use paragon_core::rendering::material_instance::{MODEL_OPACITY_FLOOR, MODEL_OPACITY_FULL};

    fn world() -> World {
        let mut world = World::new();
        world.init_resource::<Assets<DaoStatic>>();
        world.init_resource::<Assets<DaoCharacter>>();
        world
    }

    /// A static material whose own mml_fOpacityMultiplier is `opacity`.
    fn material(world: &mut World, opacity: f32) -> Handle<DaoStatic> {
        world.resource_mut::<Assets<DaoStatic>>().add(DaoStatic {
            origin: None,
            params: DaoStaticParams {
                misc: Vec4::new(opacity, 1.0, 0.0, 0.0),
                ..default()
            },
            instances: default(),
            decal: default(),
            lightmap: default(),
            normal_map: default(),
            specular_mask: default(),
            emissive_mask: default(),
            reflection: default(),
            relief_map: default(),
            state: Draw::opaque(),
            order: -26_000.0,
            orders: crate::render::state::GroupOrders {
                base: -26_000.0,
                cutoff: -19_000.0,
                fadeout: -12_000.0,
                pre_emitter: -13_000.0,
                lod_fade: -8_000.0,
            },
        })
    }

    /// A world of one mesh whose material's own mml_fOpacityMultiplier is `opacity`: the world, the material and the
    /// mesh.
    fn one_mesh(opacity: f32) -> (World, Handle<DaoStatic>, Entity) {
        let mut world = world();
        let material = material(&mut world, opacity);
        let part = mesh(&mut world, &material);
        (world, material, part)
    }

    fn mesh(world: &mut World, material: &Handle<DaoStatic>) -> Entity {
        world
            .spawn(PathMaterials::new(Vanilla::Static(material.clone()), None))
            .id()
    }

    fn fade(world: &mut World, mesh: Entity, alpha: f32, mode: FadeMode) {
        world
            .run_system_once(
                move |mut commands: Commands, mut assets: FadeAssets, mut meshes: Query<&mut PathMaterials>| {
                    let mut materials = meshes.get_mut(mesh).unwrap();
                    assets.set(&mut commands, mesh, &mut materials, alpha, mode);
                },
            )
            .unwrap();
    }

    fn handle(world: &World, mesh: Entity) -> Handle<DaoStatic> {
        match &world.get::<PathMaterials>(mesh).unwrap().vanilla {
            Vanilla::Static(h) => h.clone(),
            _ => panic!("a static mesh"),
        }
    }

    /// The multiplier and the state the mesh is drawn with.
    fn drawn(world: &World, mesh: Entity) -> (f32, Draw) {
        let m = world.resource::<Assets<DaoStatic>>().get(&handle(world, mesh)).unwrap();
        (m.params.misc.x, m.state)
    }

    #[test]
    fn a_repeated_fade_marks_the_asset_only_if_its_state_changes() {
        type Events = Messages<AssetEvent<DaoStatic>>;
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, AssetPlugin::default()))
            .init_asset::<DaoStatic>()
            .init_asset::<DaoCharacter>();
        let original = material(app.world_mut(), 1.0);
        let mesh = mesh(app.world_mut(), &original);
        fade(app.world_mut(), mesh, 0.5, FadeMode::Cutoff);
        app.update();

        let mut cursor = app.world().resource::<Events>().get_cursor_current();
        fade(app.world_mut(), mesh, 0.5, FadeMode::Cutoff);
        app.update();
        assert_eq!(cursor.read(app.world().resource::<Events>()).count(), 0);

        fade(app.world_mut(), mesh, 0.5, FadeMode::Tile { biased: false });
        app.update();
        let id = handle(app.world(), mesh).id();
        assert_eq!(
            cursor
                .read(app.world().resource::<Events>())
                .copied()
                .collect::<Vec<_>>(),
            [AssetEvent::Modified { id }],
        );
        assert!(!drawn(app.world(), mesh).1.depth_write);
    }

    fn own(world: &World, material: &Handle<DaoStatic>) -> f32 {
        world
            .resource::<Assets<DaoStatic>>()
            .get(material)
            .unwrap()
            .params
            .misc
            .x
    }

    /// 0x004F43C0 writes the opacity over the instance's multiplier: a material whose own is 0.5, given 0.25, is drawn
    /// at 0.25, not 0.125; the material it shares with others keeps its 0.5.
    #[test]
    fn a_model_below_one_is_drawn_at_the_opacity_itself_not_times_its_own() {
        let (mut world, material, part) = one_mesh(0.5);
        fade(&mut world, part, 0.25, FadeMode::Model);
        assert_eq!(apply_model_opacity(0.25), ModelOpacity::Faded(0.25));
        assert_eq!(drawn(&world, part).0, 0.25);
        assert_eq!(own(&world, &material), 0.5);
    }

    /// Mode 4's states (0x00A613B1-0x00A613CB): blend on, SRCALPHA over INVSRCALPHA; the depth test and write
    /// untouched.
    #[test]
    fn a_faded_model_blends_over_its_pass_with_its_depth_left() {
        let (mut world, _, part) = one_mesh(1.0);
        fade(&mut world, part, 0.5, FadeMode::Model);
        let (_, state) = drawn(&world, part);
        let blend = state.blend.expect("blended");
        assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha);
        assert_eq!(blend.color.dst_factor, BlendFactor::OneMinusSrcAlpha);
        assert!(state.depth_test && state.depth_write);
        assert_eq!(state.depth_compare, Draw::opaque().depth_compare);
        assert_eq!(state.cull, Draw::opaque().cull);
    }

    /// 0x00A612D3-0x00A612E0: below 0 is 0, faded to a multiplier of 0.
    #[test]
    fn an_opacity_below_zero_is_drawn_as_zero() {
        assert_eq!(apply_model_opacity(-0.5), ModelOpacity::Faded(MODEL_OPACITY_FLOOR));
        let (mut world, _, part) = one_mesh(1.0);
        fade(&mut world, part, -0.5, FadeMode::Model);
        let (opacity, state) = drawn(&world, part);
        assert_eq!(opacity, MODEL_OPACITY_FLOOR);
        assert!(state.blend.is_some());
    }

    /// The FCOMP at 0x00A61346: 1 or more ends the fade (End 0x004F3200): multiplier 1, the pass's own state.
    #[test]
    fn an_opacity_of_one_or_more_ends_the_fade() {
        assert_eq!(apply_model_opacity(0.999), ModelOpacity::Faded(0.999));
        assert_eq!(apply_model_opacity(MODEL_OPACITY_FULL), ModelOpacity::Ended);
        assert_eq!(apply_model_opacity(2.0), ModelOpacity::Ended);
        for given in [MODEL_OPACITY_FULL, 2.0] {
            let (mut world, _, part) = one_mesh(1.0);
            fade(&mut world, part, 0.5, FadeMode::Model);
            fade(&mut world, part, given, FadeMode::Model);
            assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
            assert!(world.get::<CameraFaded>(part).is_none());
        }
    }

    /// End writes 1.0 (0x004F3289), not the material's own: a material whose own multiplier is 0.5, faded and brought
    /// back, is drawn at 1.
    #[test]
    fn the_end_leaves_the_multiplier_at_one_whatever_the_material_had() {
        let (mut world, material, part) = one_mesh(0.5);
        fade(&mut world, part, 0.25, FadeMode::Model);
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
        assert_eq!(own(&world, &material), 0.5);
    }

    /// The exe ends every mesh on every opacity of 1 it is given, faded before or not (End 0x004F3200 needs no fade
    /// before it): a mesh never faded, whose own multiplier is 0.5, given 1 is drawn at 1 under its own state.
    #[test]
    fn a_mesh_never_faded_given_one_is_drawn_at_one() {
        let (mut world, _, part) = one_mesh(0.5);
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
    }

    /// End's write of 1.0 (0x004F3289) over a multiplier already 1 changes nothing: a mesh never faded whose material
    /// is at 1 keeps the material it shares, unblended, and is not marked faded; a NaN given does the same.
    #[test]
    fn a_mesh_never_faded_already_at_one_keeps_its_shared_material() {
        for given in [MODEL_OPACITY_FULL, 3.0, f32::NAN] {
            let (mut world, material, part) = one_mesh(1.0);
            fade(&mut world, part, given, FadeMode::Model);
            assert_eq!(handle(&world, part), material);
            assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
            assert!(world.get::<CameraFaded>(part).is_none());
        }
    }

    /// The end on a mesh never faded writes its own instance only (slot 0x18, 0x00A6148B): the material it shares with
    /// others keeps its 0.5, and a fade after it is the opacity itself again, blended.
    #[test]
    fn the_end_on_a_mesh_never_faded_leaves_the_shared_material_and_fades_again() {
        let (mut world, material, part) = one_mesh(0.5);
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(own(&world, &material), 0.5);
        fade(&mut world, part, 0.25, FadeMode::Model);
        assert_eq!(drawn(&world, part), (0.25, Draw::opaque().faded(FadeMode::Model)));
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
        assert_eq!(own(&world, &material), 0.5);
    }

    /// A NaN is not clamped (unordered FCOM at 0x00A612D5) and takes the end (unordered FCOMP at 0x00A61346).
    #[test]
    fn a_nan_opacity_ends_the_fade() {
        assert_eq!(apply_model_opacity(f32::NAN), ModelOpacity::Ended);
        let (mut world, _, part) = one_mesh(1.0);
        fade(&mut world, part, 0.5, FadeMode::Model);
        fade(&mut world, part, f32::NAN, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
    }

    /// Already in mode 4, `SetMaterialOpacity` succeeds (0x00A61395): the multiplier is the new opacity, still blended.
    #[test]
    fn a_fade_again_rewrites_the_opacity_and_stays_blended() {
        let (mut world, _, part) = one_mesh(0.5);
        fade(&mut world, part, 0.75, FadeMode::Model);
        fade(&mut world, part, 0.25, FadeMode::Model);
        let (opacity, state) = drawn(&world, part);
        assert_eq!(opacity, 0.25);
        assert_eq!(state, Draw::opaque().faded(FadeMode::Model));
    }

    /// The loop over every mesh (0x00A61371-0x00A6143A): two meshes sharing one material are each drawn at the opacity,
    /// each on its own copy, the shared material untouched.
    #[test]
    fn every_mesh_of_a_model_is_given_the_same_opacity() {
        let mut world = world();
        let material = material(&mut world, 1.0);
        let parts = [mesh(&mut world, &material), mesh(&mut world, &material)];
        for part in parts {
            fade(&mut world, part, 0.25, FadeMode::Model);
        }
        for part in parts {
            assert_eq!(drawn(&world, part).0, 0.25);
        }
        assert_ne!(handle(&world, parts[0]), handle(&world, parts[1]));
        assert_eq!(own(&world, &material), 1.0);
    }

    /// `ApplyCutoffToMesh` 0x00466930 -> `SetOpacity` 0x004F43C0: a roof whose material's own multiplier is 0.5, cut
    /// off to 0.25, is drawn at 0.25, not 0.125; the material it shares keeps its 0.5.
    #[test]
    fn a_roof_cut_off_is_drawn_at_the_cutoff_itself_not_times_its_own() {
        let (mut world, material, part) = one_mesh(0.5);
        fade(&mut world, part, 0.25, FadeMode::Cutoff);
        assert_eq!(drawn(&world, part).0, 0.25);
        assert_eq!(own(&world, &material), 0.5);
    }

    /// Mode 0 entered from idle (0x004669C5-0x004669F6): blend on, SRCALPHA over INVSRCALPHA; the depth test and write
    /// as the pass has them.
    #[test]
    fn a_roof_cut_off_blends_over_its_pass_with_its_depth_left() {
        let (mut world, _, part) = one_mesh(1.0);
        fade(&mut world, part, 0.5, FadeMode::Cutoff);
        let (_, state) = drawn(&world, part);
        let blend = state.blend.expect("blended");
        assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha);
        assert_eq!(blend.color.dst_factor, BlendFactor::OneMinusSrcAlpha);
        assert!(state.depth_test && state.depth_write);
        assert_eq!(state, Draw::opaque().faded(FadeMode::Cutoff));
    }

    /// Already in mode 0, `SetMaterialOpacity` succeeds (0x004669B8): the multiplier is the new cutoff on the same
    /// copy, still blended.
    #[test]
    fn a_roof_cut_off_again_rewrites_the_opacity_on_its_own_copy() {
        let (mut world, material, part) = one_mesh(1.0);
        fade(&mut world, part, 0.75, FadeMode::Cutoff);
        let first = handle(&world, part);
        fade(&mut world, part, 0.25, FadeMode::Cutoff);
        assert_eq!(handle(&world, part), first);
        assert_eq!(drawn(&world, part), (0.25, Draw::opaque().faded(FadeMode::Cutoff)));
        assert_eq!(own(&world, &material), 1.0);
    }

    /// Mode 5 from idle (0x005CC8BC-0x005CC906): blended SRCALPHA over INVSRCALPHA, depth test on, depth write off, the
    /// bias -0.00001 (0x00AF2668) with the flag and 0 without; the multiplier the opacity itself, the shared material
    /// keeping its own.
    #[test]
    fn a_faded_tile_blends_unwritten_at_the_opacity_itself_biased_by_its_flag() {
        for biased in [true, false] {
            let (mut world, material, part) = one_mesh(0.5);
            fade(&mut world, part, 0.25, FadeMode::Tile { biased });
            let (opacity, state) = drawn(&world, part);
            assert_eq!(opacity, 0.25);
            let blend = state.blend.expect("blended");
            assert_eq!(blend.color.src_factor, BlendFactor::SrcAlpha);
            assert_eq!(blend.color.dst_factor, BlendFactor::OneMinusSrcAlpha);
            assert!(state.depth_test);
            assert!(!state.depth_write);
            let bias = if biased { (-0.00001f32).to_bits() } else { 0 };
            assert_eq!(state.depth_bias, bias);
            assert_eq!(own(&world, &material), 0.5);
        }
    }

    /// 0x005CC894: an opacity away from 1 is not clamped, so 0 is written as 0. `MaterialObjectInstance::Render`
    /// 0x004F5840 then draws none of the faded instance's passes at exactly 0 (0x004F58E8): the state writes neither
    /// colour nor depth.
    #[test]
    fn a_tile_faded_to_zero_draws_nothing() {
        let (mut world, _, part) = one_mesh(1.0);
        fade(&mut world, part, 0.0, FadeMode::Tile { biased: false });
        assert_eq!(
            drawn(&world, part),
            (0.0, Draw::opaque().faded(FadeMode::Tile { biased: false }).skipped())
        );
    }

    /// `MaterialObjectInstance::Render` 0x004F5840: a model faded to 0 (below 0 too, raised to it by 0x00A612E0) draws
    /// nothing, where its pass would have written depth. At a small opacity above 0 it is drawn, and faded back up it
    /// draws again.
    #[test]
    fn a_model_faded_to_zero_draws_nothing_until_faded_up() {
        let (mut world, _, part) = one_mesh(1.0);
        for zero in [0.0, -0.5] {
            fade(&mut world, part, zero, FadeMode::Model);
            let (_, state) = drawn(&world, part);
            assert_eq!(state, Draw::opaque().faded(FadeMode::Model).skipped());
            assert!(!state.depth_write && state.color_write_mask == 0);
        }
        fade(&mut world, part, 0.01, FadeMode::Model);
        assert_eq!(drawn(&world, part), (0.01, Draw::opaque().faded(FadeMode::Model)));
        fade(&mut world, part, 0.0, FadeMode::Model);
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
    }

    /// The unordered FCOMP at 0x005CC81E: a NaN fades the tile rather than ending it, the mesh blended under mode 5.
    #[test]
    fn a_nan_fades_a_tile_rather_than_ending_it() {
        let (mut world, _, part) = one_mesh(1.0);
        fade(&mut world, part, f32::NAN, FadeMode::Tile { biased: true });
        let (opacity, state) = drawn(&world, part);
        assert!(opacity.is_nan());
        assert_eq!(state, Draw::opaque().faded(FadeMode::Tile { biased: true }));
        assert!(world.get::<CameraFaded>(part).is_some());
    }

    /// Already in mode 5, `SetMaterialOpacity` succeeds (0x005CC8AD): the new opacity on the same copy, still blended.
    #[test]
    fn a_tile_faded_again_rewrites_the_opacity_on_its_own_copy() {
        let (mut world, material, part) = one_mesh(1.0);
        let mode = FadeMode::Tile { biased: true };
        fade(&mut world, part, 0.75, mode);
        let first = handle(&world, part);
        fade(&mut world, part, 0.25, mode);
        assert_eq!(handle(&world, part), first);
        assert_eq!(drawn(&world, part), (0.25, Draw::opaque().faded(mode)));
        assert_eq!(own(&world, &material), 1.0);
    }

    /// The end (0x005CC9A8-0x005CC9AF) on a mesh in mode 5: `End` gives the pass's own state and a multiplier of 1, at
    /// 1 and within 0.001 of it alike.
    #[test]
    fn a_faded_tile_given_one_ends_its_fade() {
        for given in [1.0, 0.9995, 1.0005] {
            let (mut world, material, part) = one_mesh(1.0);
            fade(&mut world, part, 0.5, FadeMode::Tile { biased: true });
            fade(&mut world, part, given, FadeMode::Tile { biased: false });
            assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
            assert_eq!(handle(&world, part), material);
            assert!(world.get::<CameraFaded>(part).is_none());
        }
    }

    /// `End` is called only on an override in mode 5 (0x005CC9A8): a mesh never faded, whose own multiplier is 0.5,
    /// given 1 keeps its shared material at 0.5, unlike a model's end, which writes 1 on every mesh.
    #[test]
    fn a_tile_never_faded_given_one_is_left_as_it_is() {
        let (mut world, material, part) = one_mesh(0.5);
        fade(&mut world, part, 1.0, FadeMode::Tile { biased: false });
        assert_eq!(handle(&world, part), material);
        assert_eq!(drawn(&world, part), (0.5, Draw::opaque()));
        assert!(world.get::<CameraFaded>(part).is_none());
    }

    /// A placeable starting in an unseen room (`tint.w = 1.0`) that enters a model LOD fade (`alpha = 0.0`), has its
    /// room darkness cleared in place on `faded.own` (`tint.w = 0.0`), and then finishes fading in (`alpha = 1.0`)
    /// keeps the cleared tint instead of reverting to the stale dark `original` handle.
    #[test]
    fn ending_model_fade_preserves_in_place_tint_updates_from_room_darkness_or_glow() {
        let (mut world, original, part) = one_mesh(1.0);
        world
            .resource_mut::<Assets<DaoStatic>>()
            .get_mut(&original)
            .unwrap()
            .params
            .tint = Vec4::new(0.0, 0.0, 0.0, 1.0);

        // Placeable is outside LOD band while still in an unseen room.
        fade(&mut world, part, 0.0, FadeMode::Model);
        let faded_handle = handle(&world, part);
        assert_ne!(faded_handle, original);

        // Room becomes visible: tint_placeables updates the bound material's tint alpha to 0.0 in place.
        world
            .resource_mut::<Assets<DaoStatic>>()
            .get_mut(&faded_handle)
            .unwrap()
            .params
            .tint = Vec4::ZERO;

        // Placeable finishes LOD fade-in: opacity and render state restore without restoring stale tint.w = 1.0.
        fade(&mut world, part, 1.0, FadeMode::Model);
        assert!(world.get::<CameraFaded>(part).is_none());
        assert_eq!(drawn(&world, part), (ENDED_MULTIPLIER, Draw::opaque()));
        let tint = world
            .resource::<Assets<DaoStatic>>()
            .get(&handle(&world, part))
            .unwrap()
            .params
            .tint;
        assert_eq!(tint, Vec4::ZERO);
    }

    /// When a cut-away room mesh's own fade copy was not mutated in place, `restore_cutoff` still rejoins the shared
    /// `original` handle (preserving room-level darkness updates made to `original` while faded).
    #[test]
    fn restore_cutoff_rejoins_original_when_fade_copy_tint_is_unchanged() {
        let (mut world, original, part) = one_mesh(0.5);
        fade(&mut world, part, 0.25, FadeMode::Cutoff);
        // Simulate apply_rooms updating the room's shared original material while the roof was faded.
        world
            .resource_mut::<Assets<DaoStatic>>()
            .get_mut(&original)
            .unwrap()
            .params
            .tint = Vec4::new(0.0, 0.0, 0.0, 0.7);
        world
            .run_system_once(
                move |mut commands: Commands, mut assets: FadeAssets, mut meshes: Query<&mut PathMaterials>| {
                    let mut materials = meshes.get_mut(part).unwrap();
                    assets.restore_cutoff(&mut commands, part, &mut materials);
                },
            )
            .unwrap();
        assert!(world.get::<CameraFaded>(part).is_none());
        assert_eq!(handle(&world, part), original);
        assert_eq!(
            world
                .resource::<Assets<DaoStatic>>()
                .get(&handle(&world, part))
                .unwrap()
                .params
                .tint,
            Vec4::new(0.0, 0.0, 0.0, 0.7)
        );
    }

    #[test]
    fn fade_modes_shift_draw_group_order_and_toggle_fadeout_shadow_exclusion() {
        let (mut world, _, part) = one_mesh(1.0);
        let order_of = |w: &World| w.resource::<Assets<DaoStatic>>().get(&handle(w, part)).unwrap().order;
        assert_eq!(order_of(&world), -26_000.0);

        fade(&mut world, part, 0.5, FadeMode::Cutoff);
        assert_eq!(order_of(&world), -19_000.0);
        assert!(world.get::<crate::render::shadow::FadeoutObject>(part).is_none());

        fade(&mut world, part, 0.5, FadeMode::Model);
        assert_eq!(order_of(&world), -12_000.0);
        assert!(world.get::<crate::render::shadow::FadeoutObject>(part).is_some());

        fade(&mut world, part, 0.5, FadeMode::Tile { biased: false });
        assert_eq!(order_of(&world), -8_000.0);
        assert!(world.get::<crate::render::shadow::FadeoutObject>(part).is_none());

        fade(&mut world, part, 1.0, FadeMode::Tile { biased: false });
        assert_eq!(order_of(&world), -26_000.0);
        assert!(world.get::<CameraFaded>(part).is_none());
    }

    #[test]
    fn update_chunk_tiles_fades_fine_only_models_across_detail_boundary() {
        let mut app = App::new();
        app.init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<ActiveTileFades>()
            .init_resource::<Time>()
            .insert_resource(paragon_core::game::performing::LayoutOrigin(Some(
                paragon_core::math::Vec3::ZERO,
            )))
            .add_systems(Update, update_chunk_tiles);

        let shared = material(app.world_mut(), 1.0);
        let tile = app
            .world_mut()
            .spawn((
                ChunkTileModel(paragon_core::rendering::material_instance::TileFadeState::fine_only(
                    [0.0, 0.0, 0.0],
                    4.0,
                )),
                Visibility::Inherited,
            ))
            .id();
        let child_mesh = app
            .world_mut()
            .spawn((ChildOf(tile), PathMaterials::new(Vanilla::Static(shared.clone()), None)))
            .id();

        // Initial update at 0 m (< 80 m): settles immediately to fine detail (detail 0), shown, unblended.
        app.update();
        assert_eq!(*app.world().get::<Visibility>(tile).unwrap(), Visibility::Inherited);
        assert_eq!(handle(app.world(), child_mesh), shared);
        assert_eq!(app.world().resource::<ActiveTileFades>().0, 0);

        // Move streamPoint past 80.4 m (to 82 m): begins 0.1 s cross-fade (`TILE_FADE_SECONDS`, 0x00AFFE84) into coarse.
        app.world_mut()
            .resource_mut::<paragon_core::game::performing::LayoutOrigin>()
            .0 = Some(paragon_core::math::Vec3::new(82.0, 0.0, 0.0));
        app.update();
        assert_eq!(app.world().resource::<ActiveTileFades>().0, 1);

        // Advance 75 ms (fraction = 0.75 -> opacity = 2 * (1 - 0.75) = 0.5).
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(75));
        app.update();
        let (opacity, state) = drawn(app.world(), child_mesh);
        assert!(
            (opacity - 0.5).abs() < 1e-5,
            "expected mid-fade opacity 0.5, got {opacity}"
        );
        assert!(!state.depth_write && state.blend.is_some());
        assert_eq!(
            app.world()
                .resource::<Assets<DaoStatic>>()
                .get(&handle(app.world(), child_mesh))
                .unwrap()
                .order,
            -8_000.0,
            "LODFade (0x20) routes tile fade into TransparentGeometry order"
        );

        // Advance another 30 ms past 0.1 s: fade ends, shared material restored, tile hidden.
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(30));
        app.update();
        assert_eq!(app.world().resource::<ActiveTileFades>().0, 0);
        assert_eq!(*app.world().get::<Visibility>(tile).unwrap(), Visibility::Hidden);
        assert_eq!(handle(app.world(), child_mesh), shared);

        // Move streamPoint back inside 79.5 m (to 70 m): PlaceModel(..., flag = 0) restores fine detail visible.
        app.world_mut()
            .resource_mut::<paragon_core::game::performing::LayoutOrigin>()
            .0 = Some(paragon_core::math::Vec3::new(70.0, 0.0, 0.0));
        app.update();
        assert_eq!(app.world().resource::<ActiveTileFades>().0, 0);
        assert_eq!(*app.world().get::<Visibility>(tile).unwrap(), Visibility::Inherited);
        assert_eq!(drawn(app.world(), child_mesh), (ENDED_MULTIPLIER, Draw::opaque()));
    }

    #[test]
    fn update_chunk_tiles_scales_detail_boundary_and_updates_live_with_lod_distance_mode() {
        use crate::render::enhancements::{GraphicsEnhancements, LodDistanceMode};

        let mut app = App::new();
        app.init_resource::<Assets<DaoStatic>>()
            .init_resource::<Assets<DaoCharacter>>()
            .init_resource::<ActiveTileFades>()
            .init_resource::<Time>()
            .insert_resource(GraphicsEnhancements {
                lod_distance: LodDistanceMode::X2,
                ..default()
            })
            .insert_resource(paragon_core::game::performing::LayoutOrigin(Some(
                paragon_core::math::Vec3::new(150.0, 0.0, 0.0),
            )))
            .add_systems(Update, update_chunk_tiles);

        let shared = material(app.world_mut(), 1.0);
        let tile = app
            .world_mut()
            .spawn((
                ChunkTileModel(paragon_core::rendering::material_instance::TileFadeState::fine_only(
                    [0.0, 0.0, 0.0],
                    4.0,
                )),
                Visibility::Inherited,
            ))
            .id();
        app.world_mut()
            .spawn((ChildOf(tile), PathMaterials::new(Vanilla::Static(shared), None)));

        // 2x (160 m boundary): at 150 m the fine-only tile stays visible.
        app.update();
        assert_eq!(*app.world().get::<Visibility>(tile).unwrap(), Visibility::Inherited);

        // Drop live to 1x (80 m boundary): 150 m begins fading out and settles hidden after 0.1 s.
        app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X1;
        app.update();
        assert_eq!(app.world().resource::<ActiveTileFades>().0, 1);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(120));
        app.update();
        assert_eq!(app.world().resource::<ActiveTileFades>().0, 0);
        assert_eq!(*app.world().get::<Visibility>(tile).unwrap(), Visibility::Hidden);

        // Move far out to 1000 m and switch live to Max: restores fine-only tile visible immediately.
        app.world_mut()
            .resource_mut::<paragon_core::game::performing::LayoutOrigin>()
            .0 = Some(paragon_core::math::Vec3::new(1000.0, 0.0, 0.0));
        app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::Max;
        app.update();
        assert_eq!(*app.world().get::<Visibility>(tile).unwrap(), Visibility::Inherited);

        // Switch live to 4x (320 m boundary) at 1000 m: fades out and hides again.
        app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X4;
        app.update();
        assert_eq!(app.world().resource::<ActiveTileFades>().0, 1);
        app.world_mut()
            .resource_mut::<Time>()
            .advance_by(std::time::Duration::from_millis(120));
        app.update();
        assert_eq!(*app.world().get::<Visibility>(tile).unwrap(), Visibility::Hidden);

        // Move to 600 m and switch live to 8x (640 m boundary): visible again.
        app.world_mut()
            .resource_mut::<paragon_core::game::performing::LayoutOrigin>()
            .0 = Some(paragon_core::math::Vec3::new(600.0, 0.0, 0.0));
        app.world_mut().resource_mut::<GraphicsEnhancements>().lod_distance = LodDistanceMode::X8;
        app.update();
        assert_eq!(*app.world().get::<Visibility>(tile).unwrap(), Visibility::Inherited);
    }

    fn character_material(world: &mut World, opacity: f32, tint: Vec4) -> Handle<DaoCharacter> {
        use crate::render::material::character::DaoCharacterParams;
        world.resource_mut::<Assets<DaoCharacter>>().add(DaoCharacter {
            origin: None,
            params: DaoCharacterParams {
                misc: Vec4::new(opacity, 1.0, 0.0, 0.0),
                tint,
                ..default()
            },
            decal: default(),
            tint_mask: default(),
            normal_map: default(),
            specular_mask: default(),
            noise: default(),
            reflection: default(),
            emissive: default(),
            emotions_mask0: default(),
            emotions_mask1: default(),
            emotions_normal: default(),
            age_normal: default(),
            brow_stubble: default(),
            brow_stubble_normal: default(),
            gore: default(),
            remote_decal: default(),
            state: Draw::opaque(),
            order: -18_000.0,
            orders: crate::render::state::GroupOrders {
                base: -18_000.0,
                cutoff: -19_000.0,
                fadeout: -12_000.0,
                pre_emitter: -13_000.0,
                lod_fade: -8_000.0,
            },
            after_opaque: false,
        })
    }

    fn tint_part(world: &mut World, mesh: Entity, update: crate::render::glow::PartTintUpdate) {
        world
            .run_system_once(
                move |mut meshes: Query<&mut PathMaterials>,
                      mut instances: ResMut<crate::render::material::static_mesh::StaticInstances>,
                      mut statics: ResMut<Assets<DaoStatic>>,
                      mut characters: ResMut<Assets<DaoCharacter>>| {
                    let mut materials = meshes.get_mut(mesh).unwrap();
                    crate::render::glow::apply_part_tint(
                        &mut materials,
                        &mut instances,
                        &mut statics,
                        &mut characters,
                        update,
                    );
                },
            )
            .unwrap();
    }

    fn char_drawn(world: &World, mesh: Entity) -> (Handle<DaoCharacter>, f32, Draw, Vec4) {
        let Vanilla::Character(h) = &world.get::<PathMaterials>(mesh).unwrap().vanilla else {
            panic!("a character mesh");
        };
        let m = world.resource::<Assets<DaoCharacter>>().get(h).unwrap();
        (h.clone(), m.params.misc.x, m.state, m.params.tint)
    }

    /// Regression for translucent/invisible creatures when Tab highlight or mouse hover runs while a creature is
    /// faded (e.g. >60m LOD band at alpha 0.0 or mid-fade at 0.35), then the fade finishes at 1.0 before the glow
    /// clears: fade and glow must share one private clone and restore the true opaque `original` handle.
    #[test]
    fn fade_then_glow_then_fade_end_then_glow_end_restores_opaque_original() {
        use crate::render::glow::{PartTintUpdate, compose_tint};
        use crate::render::material::static_mesh::StaticInstances;

        for start_alpha in [0.0, 0.35] {
            let mut world = world();
            world.init_resource::<StaticInstances>();
            let authored = Vec4::new(0.1, 0.0, 0.0, 0.0);
            let orig = character_material(&mut world, 1.0, authored);
            let part = world
                .spawn(PathMaterials::new(Vanilla::Character(orig.clone()), None))
                .id();

            // 1. Creature fades out / enters LOD fade band.
            fade(&mut world, part, start_alpha, FadeMode::Model);
            let (faded_handle, op, state, _) = char_drawn(&world, part);
            assert_ne!(faded_handle, orig);
            assert_eq!(op, start_alpha);
            assert!(state.blend.is_some());
            assert_eq!(
                world.get::<PathMaterials>(part).unwrap().original_character(),
                Some(&orig)
            );

            // 2. Player holds Tab or hovers creature while still faded: must reuse the single private clone.
            let glow_rgb = Vec3::new(0.47, 0.39, 0.2);
            tint_part(&mut world, part, PartTintUpdate::Glow(glow_rgb));
            let (glow_handle, op, state, tint) = char_drawn(&world, part);
            assert_eq!(glow_handle, faded_handle, "fade and glow must share one private clone");
            assert_eq!(op, start_alpha);
            assert!(state.blend.is_some());
            assert_eq!(tint, compose_tint(authored, glow_rgb, 0.0));

            // 3. Creature walks in range and finishes fade-in while still glowing.
            fade(&mut world, part, 1.0, FadeMode::Model);
            assert!(world.get::<CameraFaded>(part).is_none());
            let (post_fade_handle, op, state, tint) = char_drawn(&world, part);
            assert_eq!(post_fade_handle, faded_handle);
            assert_eq!(op, ENDED_MULTIPLIER);
            assert_eq!(state, Draw::opaque());
            assert_eq!(tint, compose_tint(authored, glow_rgb, 0.0));

            // 4. Player releases Tab / unhovers: must restore the true opaque original, never a stale faded copy.
            tint_part(&mut world, part, PartTintUpdate::Glow(Vec3::ZERO));
            let (final_handle, op, state, tint) = char_drawn(&world, part);
            assert_eq!(final_handle, orig);
            assert_eq!(op, 1.0);
            assert_eq!(state, Draw::opaque());
            assert_eq!(tint, authored);
            assert!(world.get::<PathMaterials>(part).unwrap().override_state.is_none());
            assert_eq!(world.get::<PathMaterials>(part).unwrap().original_character(), None);
        }
    }

    /// Reverse interleaving: glow starts before fade, then glow clears while still faded, then fade finishes.
    #[test]
    fn glow_then_fade_then_glow_end_then_fade_end_clears_glow_and_restores_original() {
        use crate::render::glow::{PartTintUpdate, compose_tint};
        use crate::render::material::static_mesh::StaticInstances;

        let mut world = world();
        world.init_resource::<StaticInstances>();
        let authored = Vec4::new(0.05, 0.1, 0.0, 0.0);
        let orig = character_material(&mut world, 1.0, authored);
        let part = world
            .spawn(PathMaterials::new(Vanilla::Character(orig.clone()), None))
            .id();

        let glow_rgb = Vec3::new(0.51, 0.16, 0.16);
        tint_part(&mut world, part, PartTintUpdate::Glow(glow_rgb));
        let (glow_handle, op, state, tint) = char_drawn(&world, part);
        assert_ne!(glow_handle, orig);
        assert_eq!(op, 1.0);
        assert_eq!(state, Draw::opaque());
        assert_eq!(tint, compose_tint(authored, glow_rgb, 0.0));
        assert_eq!(
            world.get::<PathMaterials>(part).unwrap().original_character(),
            Some(&orig)
        );

        fade(&mut world, part, 0.35, FadeMode::Model);
        let (faded_handle, op, state, tint) = char_drawn(&world, part);
        assert_eq!(faded_handle, glow_handle, "fade must reuse glow's private clone");
        assert_eq!(op, 0.35);
        assert_eq!(state, Draw::opaque().faded(FadeMode::Model));
        assert_eq!(tint, compose_tint(authored, glow_rgb, 0.0));

        // Glow clears while still faded: tint reverts to authored immediately while fade stays active.
        tint_part(&mut world, part, PartTintUpdate::Glow(Vec3::ZERO));
        let (still_faded, op, state, tint) = char_drawn(&world, part);
        assert_eq!(still_faded, glow_handle);
        assert_eq!(op, 0.35);
        assert_eq!(state, Draw::opaque().faded(FadeMode::Model));
        assert_eq!(tint, authored);

        // Fade finishes: original handle restored.
        fade(&mut world, part, 1.0, FadeMode::Model);
        let (final_handle, op, state, tint) = char_drawn(&world, part);
        assert_eq!(final_handle, orig);
        assert_eq!(op, 1.0);
        assert_eq!(state, Draw::opaque());
        assert_eq!(tint, authored);
        assert!(world.get::<PathMaterials>(part).unwrap().override_state.is_none());
    }

    /// Cutoff fade + room darkness interleaving and non-1.0 original opacity under glow both preserve invariants.
    #[test]
    fn cutoff_with_darkness_and_non_unit_original_opacity_under_glow_compose_cleanly() {
        use crate::render::glow::{PartTintUpdate, compose_tint};
        use crate::render::material::static_mesh::StaticInstances;

        // 1. Cutoff fade + darkness: restore_cutoff while darkened keeps darkness, then clearing darkness restores original.
        let (mut world, orig, part) = one_mesh(1.0);
        world.init_resource::<StaticInstances>();
        fade(&mut world, part, 0.4, FadeMode::Cutoff);
        tint_part(&mut world, part, PartTintUpdate::Darkness(0.6));
        world
            .run_system_once(
                move |mut commands: Commands, mut assets: FadeAssets, mut meshes: Query<&mut PathMaterials>| {
                    let mut materials = meshes.get_mut(part).unwrap();
                    assets.restore_cutoff(&mut commands, part, &mut materials);
                },
            )
            .unwrap();
        assert!(world.get::<CameraFaded>(part).is_none());
        assert_eq!(drawn(&world, part), (1.0, Draw::opaque()));
        assert_eq!(
            world
                .resource::<Assets<DaoStatic>>()
                .get(&handle(&world, part))
                .unwrap()
                .params
                .tint,
            compose_tint(Vec4::ZERO, Vec3::ZERO, 0.6)
        );
        tint_part(&mut world, part, PartTintUpdate::Darkness(0.0));
        assert_eq!(handle(&world, part), orig);
        assert_eq!(drawn(&world, part), (1.0, Draw::opaque()));

        // 2. Original with misc.x = 0.5 faded + glowed: ending fade sets ended multiplier 1.0 and keeps own after glow clears.
        let (mut world, orig_half, part_half) = one_mesh(0.5);
        world.init_resource::<StaticInstances>();
        fade(&mut world, part_half, 0.25, FadeMode::Model);
        tint_part(&mut world, part_half, PartTintUpdate::Glow(Vec3::new(0.3, 0.2, 0.1)));
        fade(&mut world, part_half, 1.0, FadeMode::Model);
        assert_eq!(drawn(&world, part_half), (ENDED_MULTIPLIER, Draw::opaque()));
        tint_part(&mut world, part_half, PartTintUpdate::Glow(Vec3::ZERO));
        assert_ne!(handle(&world, part_half), orig_half);
        assert_eq!(drawn(&world, part_half), (ENDED_MULTIPLIER, Draw::opaque()));
        assert_eq!(own(&world, &orig_half), 0.5);
    }
}
