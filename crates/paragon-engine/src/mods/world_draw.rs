//! Renders 3D ground decals (authentic DAO `vfx_movetarget.dds` destination star and widened
//! glowing trail rings matching `DAOTurnBased`) plus Gizmo primitives submitted by mods in
//! [`ModWorldDraw`] in game coordinates.

use std::collections::HashMap;
use std::f32::consts::TAU;
use std::sync::{Arc, Weak};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use paragon_plugin::world_draw::{GroundDecalKind, ModWorldDraw, WorldOverlay};

fn rgba_image(width: u32, height: u32, rgba: Vec<u8>) -> Image {
    Image::new(
        Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        rgba,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

use crate::coords::to_bevy;
use crate::movement::ground::{Ground, GroundScene};
use crate::vector::ToGlam;
use crate::world::level::Install;
use crate::world::level::pictures::read_image;

/// Vertical lift in game meters along the terrain normal above the ground surface to avoid clipping/z-fighting.
const GROUND_LIFT_M: f32 = 0.09;

/// Maximum cached ring sample entries retained across frames before pruning inactive entries.
const MAX_RING_CACHE_ENTRIES: usize = 64;

/// Cache key for terrain-projected ring sample points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct RingCacheKey {
    center_bits: [u32; 3],
    radius_bits: u32,
    segments: usize,
}

impl RingCacheKey {
    fn new(center: Vec3, radius: f32, segments: usize) -> Self {
        let bits = |v: f32| if v == 0.0 { 0.0f32.to_bits() } else { v.to_bits() };
        Self {
            center_bits: [bits(center.x), bits(center.y), bits(center.z)],
            radius_bits: bits(radius),
            segments,
        }
    }
}

/// Palette key for pooled ground decal materials (avoids allocating new materials every frame).
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum DecalTone {
    Gold,
    Red,
}

impl DecalTone {
    fn from_color(color: Color) -> Self {
        let s = color.to_srgba();
        if s.red > 0.5 && s.green < 0.45 {
            Self::Red
        } else {
            Self::Gold
        }
    }
}

/// Cached flat unit quad mesh, textures, tinted unlit materials, pooled decal entities, and ring terrain samples.
#[derive(Resource, Default)]
pub(super) struct ModWorldDecalPool {
    initialized: bool,
    quad_mesh: Option<Handle<Mesh>>,
    ring_gold: Option<Handle<StandardMaterial>>,
    ring_red: Option<Handle<StandardMaterial>>,
    target_gold: Option<Handle<StandardMaterial>>,
    target_red: Option<Handle<StandardMaterial>>,
    pool: Vec<Entity>,
    active_count: usize,
    ring_scene: Option<Weak<GroundScene>>,
    ring_cache: HashMap<RingCacheKey, (Vec<Vec3>, u64)>,
    frame: u64,
}

impl ModWorldDecalPool {
    fn sync_ring_scene(&mut self, ground: Option<&Ground>) {
        match ground {
            Some(g) => {
                let same = self
                    .ring_scene
                    .as_ref()
                    .is_some_and(|w| w.strong_count() > 0 && std::ptr::eq(w.as_ptr(), Arc::as_ptr(&g.0)));
                if !same {
                    self.ring_cache.clear();
                    self.ring_scene = Some(Arc::downgrade(&g.0));
                }
            }
            None => {
                if self.ring_scene.is_some() {
                    self.ring_cache.clear();
                    self.ring_scene = None;
                }
            }
        }
    }
}

/// Draws all queued [`ModWorldDraw`] overlays for this frame.
pub(super) fn draw_mod_world_overlays(
    mut commands: Commands,
    draw: Res<ModWorldDraw>,
    mut gizmos: Gizmos,
    mut pool: Local<ModWorldDecalPool>,
    install: Option<Res<Install>>,
    ground: Option<Res<Ground>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut images: ResMut<Assets<Image>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
    mut transforms: Query<(&mut Transform, &mut Visibility, &mut MeshMaterial3d<StandardMaterial>)>,
) {
    let overlays = draw.overlays();
    if overlays.is_empty() && pool.active_count == 0 {
        return;
    }

    let ground_ref = ground.as_deref();
    pool.sync_ring_scene(ground_ref);
    pool.frame = pool.frame.wrapping_add(1);
    let frame = pool.frame;

    let mut decals: Vec<(Vec3, f32, GroundDecalKind, DecalTone)> = Vec::new();
    for overlay in overlays {
        match overlay {
            WorldOverlay::Path { points, color } => {
                if points.len() < 2 {
                    continue;
                }
                let mut prev = sample_surface(ground_ref, points[0].glam(), 0.0).0;
                for pt in &points[1..] {
                    let cur = sample_surface(ground_ref, pt.glam(), 0.0).0;
                    gizmos.line(prev, cur, *color);
                    prev = cur;
                }
            }
            WorldOverlay::Ring { center, radius, color } => {
                draw_ring(
                    &mut gizmos,
                    &mut pool.ring_cache,
                    frame,
                    ground_ref,
                    center.glam(),
                    *radius,
                    28,
                    *color,
                );
            }
            WorldOverlay::Marker { center, radius, color } => {
                let c = center.glam();
                draw_ring(
                    &mut gizmos,
                    &mut pool.ring_cache,
                    frame,
                    ground_ref,
                    c,
                    *radius,
                    24,
                    *color,
                );
                draw_ring(
                    &mut gizmos,
                    &mut pool.ring_cache,
                    frame,
                    ground_ref,
                    c,
                    *radius * 0.45,
                    16,
                    *color,
                );
            }
            WorldOverlay::GroundDecal {
                center,
                radius,
                kind,
                color,
            } => {
                decals.push((center.glam(), *radius, *kind, DecalTone::from_color(*color)));
            }
        }
    }

    if pool.ring_cache.len() > MAX_RING_CACHE_ENTRIES {
        pool.ring_cache.retain(|_, (_, last_frame)| *last_frame == frame);
    }

    if decals.is_empty() && pool.active_count == 0 {
        return;
    }

    if !decals.is_empty() && !pool.initialized {
        init_decal_assets(&mut pool, install.as_deref(), &mut meshes, &mut images, &mut materials);
    }

    if !pool.initialized {
        return;
    }

    let Some(quad_mesh) = pool.quad_mesh.clone() else {
        return;
    };

    // Grow entity pool lazily to match the peak number of ground decals needed.
    while pool.pool.len() < decals.len() {
        let Some(default_mat) = pool.ring_gold.clone() else {
            break;
        };
        let entity = commands
            .spawn((
                Name::new("ModGroundDecal"),
                Mesh3d(quad_mesh.clone()),
                MeshMaterial3d(default_mat),
                Transform::IDENTITY,
                Visibility::Hidden,
                NotShadowCaster,
            ))
            .id();
        pool.pool.push(entity);
    }

    let touch_end = decals.len().max(pool.active_count).min(pool.pool.len());
    for (idx, &entity) in pool.pool[..touch_end].iter().enumerate() {
        let Ok((mut tf, mut vis, mut mat)) = transforms.get_mut(entity) else {
            continue;
        };
        if let Some(&(center_game, radius, kind, tone)) = decals.get(idx) {
            let (pos, rot) = sample_surface(ground_ref, center_game, radius);
            let diameter = radius * 2.0;
            tf.set_if_neq(Transform {
                translation: pos,
                rotation: rot,
                scale: Vec3::new(diameter, 1.0, diameter),
            });
            if let Some(handle) = material_for(&pool, kind, tone)
                && mat.0 != handle
            {
                mat.0 = handle;
            }
            vis.set_if_neq(Visibility::Visible);
        } else {
            vis.set_if_neq(Visibility::Hidden);
        }
    }
    pool.active_count = decals.len().min(pool.pool.len());
}

fn material_for(pool: &ModWorldDecalPool, kind: GroundDecalKind, tone: DecalTone) -> Option<Handle<StandardMaterial>> {
    match (kind, tone) {
        (GroundDecalKind::TrailRing, DecalTone::Gold) => pool.ring_gold.clone(),
        (GroundDecalKind::TrailRing, DecalTone::Red) => pool.ring_red.clone(),
        (GroundDecalKind::MoveTarget, DecalTone::Gold) => pool.target_gold.clone(),
        (GroundDecalKind::MoveTarget, DecalTone::Red) => pool.target_red.clone(),
    }
}

fn init_decal_assets(
    pool: &mut ModWorldDecalPool,
    install: Option<&Install>,
    meshes: &mut Assets<Mesh>,
    images: &mut Assets<Image>,
    materials: &mut Assets<StandardMaterial>,
) {
    pool.initialized = true;
    // Horizontal XZ plane unit quad (1x1 m, facing +Y up in Bevy coordinates).
    pool.quad_mesh = Some(meshes.add(Plane3d::default().mesh().size(1.0, 1.0)));

    let ring_tex = images.add(build_trail_ring_image());
    // Load Dragon Age's actual Movement Indicator (`vfx_movetarget.dds`) when available.
    let target_gold_img = install
        .and_then(|inst| read_image(&inst.0, "vfx_movetarget.dds", true).ok())
        .unwrap_or_else(build_move_target_fallback);
    let target_tex = images.add(target_gold_img);

    let make_mat = |mats: &mut Assets<StandardMaterial>, tex: Handle<Image>, color: Color| {
        mats.add(StandardMaterial {
            base_color: color,
            base_color_texture: Some(tex),
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            depth_bias: 8.0,
            ..default()
        })
    };

    // Gold trail ring: matches `vfx_selparty.dds` warm amber-gold.
    pool.ring_gold = Some(make_mat(
        materials,
        ring_tex.clone(),
        Color::srgba(1.0, 0.82, 0.36, 0.92),
    ));
    // Red trail ring: matches `DAOTurnBased`'s crimson enemy ring past remaining budget.
    pool.ring_red = Some(make_mat(materials, ring_tex, Color::srgba(0.95, 0.17, 0.13, 0.95)));
    // Gold move target: native `vfx_movetarget.dds` is already gold, so white multiplier keeps exact art!
    pool.target_gold = Some(make_mat(
        materials,
        target_tex.clone(),
        Color::srgba(1.0, 0.96, 0.88, 0.96),
    ));
    // Red move target: tint gold `vfx_movetarget.dds` strongly into crimson for unreachable/over-budget!
    pool.target_red = Some(make_mat(materials, target_tex, Color::srgba(1.0, 0.16, 0.12, 0.98)));
}

/// Builds a crisp 128×128 widened glowing ring RGBA texture matching `DAOTurnBased`'s
/// 2×-widened `vfx_selparty` trail dot (bright white-gold ring band with smooth radial falloff).
fn build_trail_ring_image() -> Image {
    let size = 128usize;
    let mut rgba = vec![0u8; size * size * 4];
    let half = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - half) / half;
            let dy = (y as f32 - half) / half;
            let r = dx.hypot(dy);
            // Main glowing ring band around r = 0.68..0.86 (widened 2x per DAOTurnBased tools/reticles.py)
            let dist = (r - 0.74).abs();
            let core = (1.0 - (dist / 0.17).clamp(0.0, 1.0)).powf(1.35);
            let halo = (1.0 - (dist / 0.30).clamp(0.0, 1.0)).powf(2.2) * 0.45;
            let alpha = (core + halo).clamp(0.0, 1.0);
            let lum = (0.72 + 0.28 * core).clamp(0.0, 1.0);
            let idx = (y * size + x) * 4;
            rgba[idx] = (lum * 255.0).round() as u8;
            rgba[idx + 1] = (lum * 255.0).round() as u8;
            rgba[idx + 2] = (lum * 255.0).round() as u8;
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }
    rgba_image(size as u32, size as u32, rgba)
}

/// Procedural fallback compass-star reticle if `vfx_movetarget.dds` cannot be read.
fn build_move_target_fallback() -> Image {
    let size = 128usize;
    let mut rgba = vec![0u8; size * size * 4];
    let half = (size as f32 - 1.0) * 0.5;
    for y in 0..size {
        for x in 0..size {
            let dx = (x as f32 - half) / half;
            let dy = (y as f32 - half) / half;
            let r = dx.hypot(dy);
            let ring = (1.0 - ((r - 0.76).abs() / 0.10).clamp(0.0, 1.0)).powf(1.4);
            let inner = (1.0 - ((r - 0.26).abs() / 0.08).clamp(0.0, 1.0)).powf(1.5);
            let star = if r > 0.22 && r < 0.94 {
                let ax = dx.abs();
                let ay = dy.abs();
                let arm = ax.min(ay);
                let width = (1.0 - r * 0.75) * 0.14;
                (1.0 - (arm / width.max(0.02)).clamp(0.0, 1.0)).powf(1.6)
            } else {
                0.0
            };
            let alpha = (ring + inner * 0.8 + star * 0.95).clamp(0.0, 1.0);
            let idx = (y * size + x) * 4;
            rgba[idx] = 248;
            rgba[idx + 1] = 212;
            rgba[idx + 2] = 112;
            rgba[idx + 3] = (alpha * 255.0).round() as u8;
        }
    }
    rgba_image(size as u32, size as u32, rgba)
}

/// Samples exact ground height and surface normal at `at` (game coords) so trail rings and destination
/// markers sit flush on top of sloped/bumpy terrain without clipping underneath it.
fn sample_surface(ground: Option<&Ground>, at: Vec3, radius: f32) -> (Vec3, Quat) {
    let Some(ground) = ground else {
        let mut p = at;
        p.z += GROUND_LIFT_M;
        return (to_bevy(p), Quat::IDENTITY);
    };

    let (mut z, normal_game) = match ground.ground_height([at.x, at.y, at.z]) {
        Some(hit) => (hit.point[2], Vec3::from_array(hit.normal)),
        None => (at.z, Vec3::Z),
    };

    // Orient quad to the terrain normal (clamping steep/degenerate edges so decals never flip).
    let bevy_normal = {
        let n = to_bevy(normal_game).normalize_or(Vec3::Y);
        if n.y > 0.35 { n } else { Vec3::Y }
    };

    // For wider decals (e.g., destination compass star), also check 4 cardinal perimeter points so a convex
    // hill crest under the decal lifts the quad clear of the peak instead of letting an arm poke underground.
    if radius > 0.2 {
        let probe_r = radius * 0.65;
        let mut extra_lift = 0.0f32;
        for (dx, dy) in [(probe_r, 0.0), (-probe_r, 0.0), (0.0, probe_r), (0.0, -probe_r)] {
            if let Some(hit) = ground.ground_height([at.x + dx, at.y + dy, z]) {
                // Plane height at (dx, dy) with normal `normal_game`:
                let plane_z = if normal_game.z.abs() > 0.35 {
                    z - (normal_game.x * dx + normal_game.y * dy) / normal_game.z
                } else {
                    z
                };
                let bulge = hit.point[2] - plane_z;
                if bulge > extra_lift && bulge < 0.6 {
                    extra_lift = bulge;
                }
            }
        }
        z += extra_lift;
    }

    let base_bevy = to_bevy(Vec3::new(at.x, at.y, z));
    let pos = base_bevy + bevy_normal * GROUND_LIFT_M;
    let rot = Quat::from_rotation_arc(Vec3::Y, bevy_normal);
    (pos, rot)
}

fn draw_ring(
    gizmos: &mut Gizmos,
    ring_cache: &mut HashMap<RingCacheKey, (Vec<Vec3>, u64)>,
    frame: u64,
    ground: Option<&Ground>,
    center_game: Vec3,
    radius: f32,
    segments: usize,
    color: Color,
) {
    if radius <= 0.01 || segments == 0 {
        return;
    }
    let key = RingCacheKey::new(center_game, radius, segments);
    let (points, last_frame) = ring_cache.entry(key).or_insert_with(|| {
        let sampled = (0..segments)
            .map(|i| ring_point(ground, center_game, radius, i, segments))
            .collect();
        (sampled, frame)
    });
    *last_frame = frame;
    if let Some(&first) = points.first() {
        let mut prev = first;
        for &cur in &points[1..] {
            gizmos.line(prev, cur, color);
            prev = cur;
        }
        gizmos.line(prev, first, color);
    }
}

fn ring_point(ground: Option<&Ground>, center_game: Vec3, radius: f32, index: usize, segments: usize) -> Vec3 {
    let angle = TAU * (index as f32) / (segments as f32);
    let p = Vec3::new(
        center_game.x + radius * angle.cos(),
        center_game.y + radius * angle.sin(),
        center_game.z,
    );
    sample_surface(ground, p, 0.0).0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_frames_do_not_dirty_pooled_decals() {
        #[derive(Resource, Default)]
        struct DirtyCounts {
            transform: u32,
            visibility: u32,
            material: u32,
        }

        let mut app = App::new();
        app.add_plugins((AssetPlugin::default(), bevy::gizmos::GizmoPlugin))
            .init_resource::<ModWorldDraw>()
            .init_resource::<DirtyCounts>()
            .init_asset::<Mesh>()
            .init_asset::<bevy::mesh::skinning::SkinnedMeshInverseBindposes>()
            .init_asset::<Image>()
            .init_asset::<StandardMaterial>()
            .add_systems(
                Update,
                (
                    draw_mod_world_overlays,
                    |query: Query<(Ref<Transform>, Ref<Visibility>, Ref<MeshMaterial3d<StandardMaterial>>)>,
                     mut counts: ResMut<DirtyCounts>| {
                        for (tf, vis, mat) in &query {
                            if tf.is_changed() {
                                counts.transform += 1;
                            }
                            if vis.is_changed() {
                                counts.visibility += 1;
                            }
                            if mat.is_changed() {
                                counts.material += 1;
                            }
                        }
                    },
                )
                    .chain(),
            );

        // Submit one decal and run two frames so the pooled entity spawns and becomes visible.
        app.world_mut().resource_mut::<ModWorldDraw>().ground_decal(
            paragon_plugin::prelude::Vec3::new(1.0, 2.0, 0.0),
            0.5,
            GroundDecalKind::TrailRing,
            Color::WHITE,
        );
        app.update();
        app.update();

        let decal = app
            .world_mut()
            .query_filtered::<Entity, With<MeshMaterial3d<StandardMaterial>>>()
            .single(app.world())
            .expect("one pooled decal");
        assert_eq!(app.world().get::<Visibility>(decal), Some(&Visibility::Visible));

        // Clear overlays: one transition frame hides the decal and sets active_count to 0.
        app.world_mut().resource_mut::<ModWorldDraw>().clear();
        app.update();

        assert_eq!(app.world().get::<Visibility>(decal), Some(&Visibility::Hidden));
        let (tf_before, vis_before, mat_before) = {
            let c = app.world().resource::<DirtyCounts>();
            (c.transform, c.visibility, c.material)
        };

        // Subsequent idle frames must touch zero pooled decal entities.
        app.update();
        app.update();
        let c = app.world().resource::<DirtyCounts>();
        assert_eq!(c.transform, tf_before, "idle frames must not dirty Transform");
        assert_eq!(c.visibility, vis_before, "idle frames must not dirty Visibility");
        assert_eq!(c.material, mat_before, "idle frames must not dirty MeshMaterial3d");
    }

    #[test]
    fn ring_cache_invalidates_on_ground_replace_and_normalizes_zero() {
        assert_eq!(
            RingCacheKey::new(Vec3::new(-0.0, 1.0, -0.0), 2.0, 28),
            RingCacheKey::new(Vec3::new(0.0, 1.0, 0.0), 2.0, 28)
        );

        let mut pool = ModWorldDecalPool::default();
        let scene_a = Ground::empty();
        let scene_b = Ground::empty();
        let key = RingCacheKey::new(Vec3::ZERO, 1.5, 28);

        pool.sync_ring_scene(Some(&scene_a));
        pool.ring_cache.insert(key, (vec![Vec3::ZERO], 1));

        // Same scene retains cached ring points.
        pool.sync_ring_scene(Some(&scene_a));
        assert!(pool.ring_cache.contains_key(&key));

        // Replacing Ground clears cached ring points.
        pool.sync_ring_scene(Some(&scene_b));
        assert!(pool.ring_cache.is_empty());

        // Removing Ground also clears cached ring points.
        pool.ring_cache.insert(key, (vec![Vec3::ZERO], 2));
        pool.sync_ring_scene(None);
        assert!(pool.ring_cache.is_empty());
    }
}
