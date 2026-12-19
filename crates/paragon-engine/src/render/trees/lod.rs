//! Per-instance LOD selection and camera, cutoff, and lighting updates.
use super::wind::WindCounter;
use crate::render::{
    enhancements::{GraphicsEnhancements, LodDistanceMode},
    material::tree::{DaoTree, TreePart},
    render_path::{PathCamera, PathMaterials, Vanilla},
};
use crate::vector::ToCore;
use bevy::{camera::visibility::VisibilitySystems, mesh::MeshTag, prelude::*};
use paragon_core::rendering::tree_lod::{
    ALPHA_REF_SCALE, billboard_weight, cut_alpha, draw_leaf_instance_alpha_ref, lod_factor, lod_tag,
};
use std::sync::Arc;

/// The trees' squared level-of-detail factor, core's (`SpeedTree::s_lodFactorSquared`, 0x00BF73F8).
#[derive(Resource, Default, Deref, DerefMut)]
pub struct TreeLodFactor(pub paragon_core::rendering::tree_lod::TreeLodFactor);

/// Each tree's level of detail kept as the eye moves.
pub struct TreesPlugin;

impl Plugin for TreesPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<WindCounter>()
            .init_resource::<super::TreeLodFactor>()
            .add_systems(
                PostUpdate,
                (apply_tree_camera, tree_levels, tree_cut_fade, tree_billboard_light)
                    .chain()
                    .after(TransformSystems::Propagate)
                    .after(crate::camera::CameraFadeSystems)
                    .before(VisibilitySystems::VisibilityPropagate)
                    .before(bevy::asset::AssetEventSystems),
            );
    }
}

/// SpeedTree's SLodValues (DAOLib dev/TREES.md 3: ctor 0x10024030), as GetLodValues fills it: each
/// part's level of detail (-1 none) and its alpha reference, from 84 (opaque) to 255 (gone), and the
/// billboard's fade, 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct LodValues {
    pub(super) branch: i32,
    pub(super) branch_alpha: f32,
    pub(super) frond: i32,
    pub(super) frond_alpha: f32,
    pub(super) leaves: [i32; 2],
    pub(super) leaf_alphas: [f32; 2],
    pub(super) billboard_fade: f32,
}

impl LodValues {
    fn levels(&self) -> [i32; 4] {
        [self.branch, self.frond, self.leaves[0], self.leaves[1]]
    }

    /// GetLodValues at `lod`, above 0, from the baker's samples: between two samples of the same
    /// levels their alphas and fade go linearly; across a change of level, the nearer sample's.
    fn sample(samples: &[Self], lod: f32) -> Option<LodSample<'_>> {
        let last = samples.len().checked_sub(1)?;
        let s = (lod * samples.len() as f32 - 1.0).clamp(0.0, last as f32);
        let lo = s.floor() as usize;
        let hi = (lo + 1).min(last);
        let (a, b, t) = (&samples[lo], &samples[hi], s - lo as f32);
        Some(if a.levels() == b.levels() {
            LodSample {
                values: a,
                blend: Some((b, t)),
            }
        } else {
            LodSample {
                values: if t < 0.5 { a } else { b },
                blend: None,
            }
        })
    }

    #[cfg(test)]
    pub(super) fn at(samples: &[Self], lod: f32) -> Self {
        let Some(sample) = Self::sample(samples, lod) else {
            return Self::default();
        };
        Self {
            branch_alpha: sample.value(|v| v.branch_alpha),
            frond_alpha: sample.value(|v| v.frond_alpha),
            leaf_alphas: [0, 1].map(|k| sample.value(|v| v.leaf_alphas[k])),
            billboard_fade: sample.value(|v| v.billboard_fade),
            ..*sample.values
        }
    }
}

struct LodSample<'a> {
    values: &'a LodValues,
    blend: Option<(&'a LodValues, f32)>,
}

impl LodSample<'_> {
    /// Interpolate just the channel drawn by the current part.
    fn value(&self, channel: impl Fn(&LodValues) -> f32) -> f32 {
        let a = channel(self.values);
        self.blend.map_or(a, |(b, t)| a + (channel(b) - a) * t)
    }
}

/// Which of an instance's parts an entity draws: the branches, the fronds, one of GetLodValues' two
/// leaf levels, or the billboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum LodSlot {
    Branch,
    Frond,
    Leaf(usize),
    /// The leaves that are meshes, at the same two levels as the cards (0x0052DE10 draws kinds 4 and 8 alike).
    LeafMesh(usize),
    Billboard,
}

impl LodSlot {
    pub(super) fn part(self) -> TreePart {
        match self {
            Self::Branch => TreePart::Branch,
            Self::Frond => TreePart::Frond,
            Self::Leaf(_) => TreePart::Leaf,
            Self::LeafMesh(_) => TreePart::LeafMesh,
            Self::Billboard => TreePart::Billboard,
        }
    }
}

/// A tree's meshes by level of detail, and what GetLodValues gives over its levels, which each of
/// its instances' parts go by.
pub(super) struct TreeLevels {
    pub(super) lods: Vec<LodValues>,
    pub(super) branches: Vec<Option<Handle<Mesh>>>,
    pub(super) fronds: Vec<Option<Handle<Mesh>>>,
    pub(super) leaves: Vec<Option<Handle<Mesh>>>,
    pub(super) leaf_meshes: Vec<Option<Handle<Mesh>>>,
    pub(super) billboard: Option<Handle<Mesh>>,
    /// Whether the cutoff hides it: a tree with collision objects goes into the level's first forest (0x005CBDE0 at
    /// 0x005CC00B, GetNumCollisionObjects > 0; the others into the second, built with +0x2C set), whose draw
    /// (0x005333D0) skips its branches, fronds and leaves while the scene's cutoff value (0x00BF73FC) is below 1.
    pub(super) cut_away: bool,
}

impl TreeLevels {
    pub(super) fn meshes(&self, slot: LodSlot) -> &[Option<Handle<Mesh>>] {
        match slot {
            LodSlot::Branch => &self.branches,
            LodSlot::Frond => &self.fronds,
            LodSlot::Leaf(_) => &self.leaves,
            LodSlot::LeafMesh(_) => &self.leaf_meshes,
            LodSlot::Billboard => std::slice::from_ref(&self.billboard),
        }
    }

    /// What a part draws at an instance's level of detail, and with what: the fronds' and leaves'
    /// alpha reference (0 to 1), or the billboard's fade; none where it is not drawn.
    pub(super) fn part(&self, slot: LodSlot, level: f32) -> Option<(&Handle<Mesh>, f32)> {
        if slot == LodSlot::Billboard {
            // 0x0052CD60: at 0 or below, the billboard alone, wholly in; above, GetLodValues' fade.
            let fade = if level <= 0.0 {
                1.0
            } else {
                LodValues::sample(&self.lods, level).map_or(0.0, |sample| sample.value(|v| v.billboard_fade))
            };
            return (fade > 0.0).then_some((self.billboard.as_ref()?, fade));
        }
        // 0x00536010 draws the geometry only where the level is 0.001 or more.
        if level < 0.001 {
            return None;
        }
        let default = LodValues::default();
        let sample = LodValues::sample(&self.lods, level).unwrap_or(LodSample {
            values: &default,
            blend: None,
        });
        let values = sample.values;
        let meshes = self.meshes(slot);
        let (level, alpha) = match slot {
            LodSlot::Branch => (values.branch, sample.value(|v| v.branch_alpha)),
            // 0x0052CD60 keeps the fronds' level one less than GetLodValues gives, 0 at least.
            LodSlot::Frond => ((values.frond - 1).max(0), sample.value(|v| v.frond_alpha)),
            LodSlot::Leaf(k) | LodSlot::LeafMesh(k) => (values.leaves[k], sample.value(|v| v.leaf_alphas[k])),
            LodSlot::Billboard => return None,
        };
        // 0x00530C20 and 0x0052DE10: a level past the last is the last, one below 0 is not drawn.
        let level = usize::try_from(level).ok()?.min(meshes.len().checked_sub(1)?);
        Some((
            meshes[level].as_ref()?,
            draw_leaf_instance_alpha_ref(alpha) / ALPHA_REF_SCALE,
        ))
    }
}

/// Minimum camera translation (metres, squared) before re-evaluating all SpeedTree LODs.
const TREE_LOD_MOVE_THRESHOLD_SQ: f32 = 0.25 * 0.25;

/// A tree's part of an instance, kept at the instance's level of detail by [`tree_levels`]: its
/// near and far squared (0x0052E260) and its tree's levels.
#[derive(Component)]
pub struct TreeLod {
    pub(super) near2: f32,
    pub(super) far2: f32,
    /// High-16-bit `MeshTag` mask indexing this tree's row in `TREE_INSTANCES` (tint and wind).
    pub(super) wind: u32,
    pub(super) slot: LodSlot,
    pub(super) levels: Arc<TreeLevels>,
}

/// Evaluates one tree part's LOD level for camera position `eye` and optional squared LOD factor `scale`
/// (`None` locks the tree to full detail `level = 1.0`), updating mesh, visibility, and alpha/wind tag
/// only when changed (avoiding spurious change detection).
fn update_tree_part(
    lod: &TreeLod,
    at: &GlobalTransform,
    eye: Vec3,
    scale: Option<f32>,
    mut mesh: Mut<Mesh3d>,
    mut visibility: Mut<Visibility>,
    mut tag: Mut<MeshTag>,
) {
    let level = match scale {
        None => 1.0,
        Some(scale) => {
            let d2 = at.translation().distance_squared(eye);
            let (near2, far2) = (lod.near2 * scale, lod.far2 * scale);
            if far2 > near2 {
                1.0 - ((d2 - near2) / (far2 - near2)).clamp(0.0, 1.0)
            } else if d2 <= near2 {
                1.0
            } else {
                0.0
            }
        }
    };
    match lod.levels.part(lod.slot, level) {
        Some((handle, value)) => {
            if mesh.0 != *handle {
                mesh.0 = handle.clone();
            }
            visibility.set_if_neq(Visibility::Inherited);
            let packed = lod_tag(value) | lod.wind;
            if tag.value != packed {
                tag.value = packed;
            }
        }
        None => {
            visibility.set_if_neq(Visibility::Hidden);
        }
    }
}

/// Each instance's level of detail as the engine takes it each frame (0x00536010): 1 within near, 0 past far,
/// between them `1 - (d² - near²)/(far² - near²)`, `d` the eye's distance from the tree's foot. `near²` and `far²`
/// are multiplied by the squared factor [`apply_tree_camera`] keeps (0x00BF73F8, 0x0052E8F0) and by
/// [`GraphicsEnhancements::lod_distance`]'s squared multiplier (or locked to `level = 1.0` when `LodDistanceMode::Max`).
/// Each part then shows the mesh of its level, or hides itself (`Visibility::Hidden`, skipping both main and shadow
/// passes), and gives the shader its alpha reference or billboard fade via `MeshTag` (`dao_tree.wesl`). Skips steady
/// frames in O(0) when the camera, LOD mode, and LOD factor have not changed and no new trees were spawned.
pub(super) fn tree_levels(
    cameras: Query<&GlobalTransform, With<PathCamera>>,
    factor: Res<TreeLodFactor>,
    enhancements: Option<Res<GraphicsEnhancements>>,
    mut parts: Query<(&TreeLod, &GlobalTransform, &mut Mesh3d, &mut Visibility, &mut MeshTag)>,
    added: Query<Entity, Added<TreeLod>>,
    mut last_eye: Local<Option<Vec3>>,
    mut last_scale_bits: Local<Option<Option<u32>>>,
    mut last_lod_mode: Local<Option<LodDistanceMode>>,
) {
    let lod_mode = enhancements.map_or(LodDistanceMode::X1, |e| e.lod_distance);
    let scale = lod_mode.multiplier().map(|mult| factor.squared * mult * mult);
    let eye = match cameras.iter().next() {
        Some(camera) => camera.translation(),
        None if scale.is_some() => return,
        None => Vec3::ZERO,
    };
    let scale_bits = scale.map(f32::to_bits);
    let mode_changed = *last_lod_mode != Some(lod_mode);
    let factor_changed = *last_scale_bits != Some(scale_bits);
    let camera_moved =
        scale.is_some() && last_eye.is_none_or(|prev| prev.distance_squared(eye) >= TREE_LOD_MOVE_THRESHOLD_SQ);

    if mode_changed || factor_changed || camera_moved {
        *last_lod_mode = Some(lod_mode);
        *last_scale_bits = Some(scale_bits);
        if scale.is_some() {
            *last_eye = Some(eye);
        }
        // Camera/LOD reads are shared; each part writes only its own components.
        parts.par_iter_mut().for_each(|(lod, at, mesh, visibility, tag)| {
            update_tree_part(lod, at, eye, scale, mesh, visibility, tag);
        });
    } else if !added.is_empty() {
        for entity in &added {
            if let Ok((lod, at, mesh, visibility, tag)) = parts.get_mut(entity) {
                update_tree_part(lod, at, eye, scale, mesh, visibility, tag);
            }
        }
    }
}

/// Updates each billboard material's `sun_color.w` from [`billboard_weight`] when the camera direction
/// changes or new tree materials are added (ignoring `AssetEvent::Modified` so our own `get_mut` does
/// not trigger a redundant full scan on the next frame).
pub(super) fn tree_billboard_light(
    cameras: Query<&GlobalTransform, With<PathCamera>>,
    mut materials: ResMut<Assets<DaoTree>>,
    events: Option<Res<Messages<AssetEvent<DaoTree>>>>,
    mut event_cursor: Local<bevy::ecs::message::MessageCursor<AssetEvent<DaoTree>>>,
    mut last_back: Local<Option<Vec2>>,
    mut stale: Local<Vec<(AssetId<DaoTree>, f32)>>,
) {
    let Some(camera) = cameras.iter().next() else {
        return;
    };
    // Bevy's (x, y, z) is the game's (x, -z, y), the game being Z up; the material's sun_direction is the way the
    // light travels, the game's L toward the sun, and SetCameraAndLodFactor (0x0052E8F0) passes view.row2 = -forward.
    let back = -*camera.forward();
    // Only the horizontal components enter billboard_weight. Drain all events so Added events do not leak across frames.
    let horizontal = back.xz();
    let material_added = events.as_deref().map_or_else(
        || materials.is_changed(),
        |events| {
            let mut added = false;
            for event in event_cursor.read(events) {
                if matches!(event, AssetEvent::Added { .. }) {
                    added = true;
                }
            }
            added
        },
    );
    if *last_back == Some(horizontal) && !material_added {
        return;
    }
    *last_back = Some(horizontal);
    let back = crate::coords::to_game(back).core();
    stale.extend(
        materials
            .iter()
            .filter(|(_, m)| m.params.variant.x == TreePart::Billboard as u8 as f32)
            .filter_map(|(id, m)| {
                let weight = billboard_weight((-crate::coords::to_game(m.params.sun_direction.xyz())).core(), back);
                ((m.params.sun_color.w - weight).abs() > 1e-4).then_some((id, weight))
            }),
    );
    for (id, weight) in stale.drain(..) {
        if let Some(mut m) = materials.get_mut(id) {
            m.params.sun_color.w = weight;
        }
    }
}

/// Dims the trees the cutoff keeps out of the first forest's draw (0x005333D0): the game collects them (`Cull`
/// 0x00536200, the list 0x00C316F8) and draws them in the main view's FadingSpeedTrees group
/// (`SOSMRenderFadedSpeedTrees::Execute` 0x0046F590 -> `DrawFadedInstances` 0x00534CF0, far to near, kinds 1, 2, 4, 8)
/// with `g_fAlphaMultiplier` [`cut_alpha`] and the material in the transparent class, so the branches, fronds, leaf
/// cards and leaf meshes, whose pixel shaders write their alpha by it, show as ghosts: each kind's draw turns on its
/// material's fade override (`SetMaterialOpacity` mode 2, 0x00534D86 and on), which `SpeedTreeModel::CreateMaterials`
/// (0x0052D870) gave all four, the branch's too, blending SRCALPHA over INVSRCALPHA with no depth write
/// (render/state.rs's `FadeMode::Tree`, whatever SPT_Branch.sta says). The billboards are not faded:
/// `DrawFadedInstances` selects only kinds 1, 2, 4 and 8 (`SelectKind` 0x0052DD60 at 0x00534D63, 0x00534D9F,
/// 0x00534DDB, 0x00534E17), and CreateMaterials overrides only those four materials. The multiplier dims the draw
/// through that override: SRCBLEND SRCALPHA over DESTBLEND INVSRCALPHA (0x0052DC1A, 0x0052DC25) weights each pixel by
/// the alpha its shader writes.
pub(super) fn tree_cut_fade(
    cutoff: Res<crate::camera::cutoff::SceneCutoff>,
    added: Query<(), Added<TreeLod>>,
    trees: Query<(&TreeLod, &PathMaterials)>,
    mut vanilla: ResMut<Assets<DaoTree>>,
) {
    if !cutoff.is_changed() && added.is_empty() {
        return;
    }
    let alpha = cut_alpha(cutoff.0);
    for (lod, materials) in &trees {
        if !lod.levels.cut_away || lod.slot == LodSlot::Billboard {
            continue;
        }
        if let Vanilla::Tree(handle) = &materials.vanilla
            && vanilla.get(handle).is_some_and(|m| m.params.variant.w != alpha)
            && let Some(mut m) = vanilla.get_mut(handle)
        {
            m.params.variant.w = alpha;
        }
    }
}

/// Supply the path camera and applied graphics detail to core's `TreeLodFactor` before selecting tree meshes.
fn apply_tree_camera(
    cameras: Query<&Projection, With<PathCamera>>,
    mode: Option<Res<State<paragon_core::gui::GameMode>>>,
    quality: Option<Res<crate::render::shadow::Quality>>,
    mut factor: ResMut<TreeLodFactor>,
) {
    if let Some(quality) = quality {
        let detail = lod_factor(quality.0.detail());
        if factor.detail != detail {
            factor.detail = detail;
        }
    }
    let fov = cameras.iter().next().and_then(|projection| match projection {
        Projection::Perspective(p) => Some(p.fov),
        _ => None,
    });
    let mode = mode.map_or(paragon_core::gui::GameMode::Invalid, |m| *m.get());
    if factor.bypass_change_detection().set_camera_and_lod_factor(fov, mode) {
        factor.set_changed();
    }
}
