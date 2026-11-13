//! Weapon trails (issue #181), as the engine's `ObjectNodeWeapontrail` makes and draws them (read in the GOG exe):
//!
//! - **The node**: a model's `wtrl` node (the arrow's `Cylinder01`, a sword's `Cylinder04`) with its material object,
//!   `MMHWeapontrailSegmentLength` and `MMHWeapontrailDuration`, as core's model reader gives them (its Node::trail).
//!   Its instance (the blueprint's maker 0x005B1A60) keeps the length (+0x1AC) and Duration x 120, chopped, entries
//!   (+0x1BC), each the trail's two edge points at one time.
//! - **The ribbon**: one strip of twice that many vertices: the edge points in a dynamic stream (+0x1B4), and in a
//!   static one (+0x1B8) each entry's colour white and its uv (i / (entries - 1), 0) and (i / (entries - 1), 1). The
//!   head, entry 0, is u 0.
//! - **Each update** (0x005B0F60): the edge is the node's world place, (0, 0, 0) and (0, 0, length) in the node. On
//!   a reset every entry is the edge. Otherwise, the frame's dt times 120 truncated (`_ftol2`, 0x008E34F0) is how many
//!   entries the history moves down by; those moved in are filled between the last head and the new one (a lerp,
//!   0x005B0DB0; the weapons' curve below), and the head is the edge. Fading, nothing moves: the fade grows by dt,
//!   each entry from the second is lerped by it towards the one before, and at 1 the trail is done. It is drawn
//!   while on or fading.
//! - **Switched** by 0x007E7FC0 for a projectile (a straight trail: +0x1C3 = 0), at its load and its launch on and at
//!   its arrival off (DAOLib dev/EFFECTS.md, "The states"), and by `AnimBaseWield` slot 22 (0x00A676F0) for a
//!   creature's main and off hand weapons (slots 3 and 4; a curved trail, +0x1C3 = 1), which only the script command
//!   `EnableWeaponTrail` calls (0x006A01B0): ability_core turns it on for a melee talent in combat, rules_core off at
//!   the end of a USE_ABILITY command. On: +0x1C0 and the reset +0x1C1 set; off: +0x1C2, fading, from 0. A switch to
//!   what it is already does nothing.
//! - **Its material**: Weapontrail.mat's Pass 0, VFX0.vsh and VFX0.psh (vfx.rs's sprite family) under DAEmtNorm2SC.sta.
//!
//! Not yet: its Pass 1, DistortionWpnTrl.vsh and DistortionGeomVol.psh under Weapontrail.sta, which draws into the
//! distortion mask (DAOLib dev/FRAME_EFFECTS.md).

use crate::render::render_path::AreaLook;
use crate::render::vfx::{EffectLibrary, VfxAssets};
use crate::scripting::{ScriptObject, ScriptWorld};
use crate::world::level::{Install, LevelRoot, MaterialDefinitions};
use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::NoFrustumCulling;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::transform::TransformSystems;

/// The entries a second of a trail's duration keeps, and the rate its history moves at (0x005B1C2F; the update's
/// 120.0 at 0x00AFE6B8).
const RATE: f32 = 120.0;

/// A weapon trail node of a model drawn, and its state (the instance's +0x1AC to +0x1D4).
#[derive(Component, Debug)]
pub struct WeaponTrail {
    material: String,
    /// The edge's length along the node's z (+0x1AC).
    length: f32,
    /// Each entry's two edge points, in the level's space (the game's), the head first (+0x1B0).
    entries: Vec<[Vec3; 2]>,
    /// The model it is a node of, whose turn a curved trail takes (the node's object, +0x154).
    model: Entity,
    on: bool,
    reset: bool,
    fading: bool,
    curved: bool,
    fade: f32,
    /// The model's turn at the last update (+0x1C4).
    turn: Quat,
    /// Its ribbon, once it is first drawn.
    drawn: Option<(Entity, Handle<Mesh>)>,
}

impl WeaponTrail {
    pub fn new(node: &daolib_sys::WeaponTrail, model: Entity) -> Self {
        // Chopped (the rounding control set at 0x005B1C06, `fistp` 0x005B1C2B), in a double: 0.35 s is 41 entries.
        let count = (f64::from(node.duration) * f64::from(RATE)) as usize;
        Self {
            material: node.material.clone(),
            length: node.segment_length,
            entries: vec![[Vec3::ZERO; 2]; count],
            model,
            on: false,
            reset: false,
            fading: false,
            curved: false,
            fade: 0.0,
            turn: Quat::IDENTITY,
            drawn: None,
        }
    }

    /// Switched on or off (0x007E7FC0 straight, 0x00A676F0 curved): nothing where it already is.
    pub fn switch(&mut self, on: bool, curved: bool) {
        if self.on == on {
            return;
        }
        self.curved = curved;
        self.on = on;
        self.reset = on;
        self.fading = !on;
        if !on {
            self.fade = 0.0;
        }
    }

    /// One update (0x005B0F60): the edge `a` to `b` and the model's `turn` now, `dt` the frame's time.
    fn update(&mut self, a: Vec3, b: Vec3, turn: Quat, dt: f32) {
        let n = self.entries.len();
        if n == 0 {
            return;
        }
        if self.reset {
            self.entries.fill([a, b]);
            self.reset = false;
            self.turn = turn;
            return;
        }
        if self.fading {
            self.fade += dt;
            self.entries[0] = [a, b];
            let fade = self.fade;
            for i in 1..n {
                let before = self.entries[i - 1];
                let e = &mut self.entries[i];
                *e = [
                    before[0] * fade + e[0] * (1.0 - fade),
                    before[1] * fade + e[1] * (1.0 - fade),
                ];
            }
            if self.fade >= 1.0 {
                self.fading = false;
                self.fade = 0.0;
            }
            self.turn = turn;
            return;
        }
        // `_ftol2` truncates; a negative count is 0.
        // No remainder is carried, so above 120 frames a second nothing moves, as read (0x005B10FC, 0x005B110B-0x005B1127).
        let moved = ((f64::from(dt) * f64::from(RATE)) as i64).clamp(0, n as i64) as usize;
        if moved > 0 && n > moved {
            self.entries.copy_within(0..n - moved, moved);
        }
        let old = self.entries[0];
        // The curve's terms (0x005B12FD..0x005B1466), in the game's world space as the engine has them: half the head's
        // move, the last head less it and its length, and how parallel the new edge is to the last.
        let half = (a - old[0]) / 2.0;
        let back = (old[0] - half).length();
        // The two edges made unit by `NormalizedOrXAxis`, the calls at 0x005B140D and 0x005B1424.
        let parallel = normalized_or_x_axis(b - a)
            .dot(normalized_or_x_axis(old[1] - old[0]))
            .abs();
        for j in (1..moved).rev() {
            let t = (moved - j) as f32 / moved as f32;
            let p = old[0].lerp(a, t);
            self.entries[j] = if self.curved {
                // The model's turn slerped (0x004CBC10) gives the edge's way, z (0x004CB6D0), and the edge's foot is
                // pushed along it by a bow: the distance of the lerped point from `half` over `back`, a quarter turn
                // of cosine, times `back` and the edges' turn apart.
                let z = self.turn.slerp(turn, t) * Vec3::Z;
                // At `back` 0 the engine's reciprocal (rcpss) makes the push NaN; taken as none here.
                let push = if back > 0.0 {
                    let bend = (p - half).length() / back * std::f32::consts::FRAC_PI_2;
                    (0.5 - 0.5 * parallel) * bend.cos() * back * 0.5
                } else {
                    0.0
                };
                let foot = z * push + p;
                [foot, foot + z * self.length]
            } else {
                [p, old[1].lerp(b, t)]
            };
        }
        self.entries[0] = [a, b];
        self.turn = turn;
    }

    fn drawn_now(&self) -> bool {
        self.on || self.fading
    }
}

/// The squared length a vector must pass to be normalised, else it is the X axis: the float at 0x00AF264C (1e-6).
const NORMALIZE_MIN_LENGTH_SQUARED: f32 = 1e-6;

/// `Vector3::NormalizedOrXAxis` (0x004EDE50): the vector made unit, (1, 0, 0) for one whose squared length is not past
/// `NORMALIZE_MIN_LENGTH_SQUARED`, a length of 0.001 and under. The compare is 0x004EDE8E (FCOM against 0x00AF264C, the
/// jump taken only on greater); the callers are `Quaternion::FromTo` 0x004EDF80 and `UpdateTrail` 0x005B0F60.
fn normalized_or_x_axis(v: Vec3) -> Vec3 {
    if v.length_squared() > NORMALIZE_MIN_LENGTH_SQUARED {
        v.normalize()
    } else {
        Vec3::X
    }
}

/// A weapon trail's ribbon, drawn under the level's root in its space: the trail it is of.
#[derive(Component)]
struct TrailRibbon(Entity);

pub struct TrailsPlugin;

impl Plugin for TrailsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, creatures_trails).add_systems(
            PostUpdate,
            (update_trails, drop_ribbons).after(TransformSystems::Propagate),
        );
    }
}

/// Every weapon trail of a model drawn switched (0x007E7FC0's loop over the model's nodes of type 0x15).
pub fn switch_model(
    model: Entity,
    on: bool,
    curved: bool,
    children: &Query<&Children>,
    trails: &mut Query<&mut WeaponTrail>,
) {
    for node in children.iter_descendants(model) {
        if let Ok(mut trail) = trails.get_mut(node) {
            trail.switch(on, curved);
        }
    }
}

/// A creature's weapon trails as `EnableWeaponTrail` last set them (the creature's +0xB6D), on its weapons in the main
/// and off hand (0x00A676F0: the models in appearance slots 3 and 4).
fn creatures_trails(
    world: Res<ScriptWorld>,
    creatures: Query<(&ScriptObject, &crate::creature::figure::HasFigure)>,
    figures: Query<&crate::world::level::Weapons>,
    children: Query<&Children>,
    mut trails: Query<&mut WeaponTrail>,
) {
    for (object, figure) in &creatures {
        let Ok(weapons) = figures.get(figure.entity()) else {
            continue;
        };
        let Some(on) = world.0.get(object.0).map(|o| o.creature.weapon_trail) else {
            continue;
        };
        for wielded in weapons.0.iter().filter(|w| matches!(w.slot, 3 | 4)) {
            switch_model(wielded.holder, on, true, &children, &mut trails);
        }
    }
}

/// Each trail's update and its ribbon, in the level's space, after the nodes are placed.
#[allow(clippy::too_many_arguments)]
fn update_trails(
    mut commands: Commands,
    time: Res<Time<Virtual>>,
    real: Res<Time<Real>>,
    install: Res<Install>,
    definitions: Res<MaterialDefinitions>,
    look: Res<AreaLook>,
    mut library: ResMut<EffectLibrary>,
    mut assets: VfxAssets,
    mut trails: Query<(Entity, &mut WeaponTrail, &GlobalTransform)>,
    globals: Query<&GlobalTransform>,
    mut visibility: Query<&mut Visibility, With<TrailRibbon>>,
    roots: Query<(Entity, &GlobalTransform), With<LevelRoot>>,
) {
    let Ok((root, root_at)) = roots.single() else {
        return;
    };
    let to_level = root_at.affine().inverse();
    // The animation manager's game clock (0x005B1082, 0x00810340; the owner's flag 0x2000 and double +0x2E8 unset).
    let dt = crate::render::vfx::object_delta(&time, &real, false);
    for (entity, mut trail, at) in &mut trails {
        if !trail.drawn_now() {
            if let Some((ribbon, _)) = trail.drawn
                && let Ok(mut v) = visibility.get_mut(ribbon)
            {
                v.set_if_neq(Visibility::Hidden);
            }
            continue;
        }
        let node = to_level * at.affine();
        let (a, b) = (
            node.transform_point3(Vec3::ZERO),
            node.transform_point3(Vec3::Z * trail.length),
        );
        let turn = globals.get(trail.model).map_or(Quat::IDENTITY, |g| {
            (to_level * g.affine()).to_scale_rotation_translation().1
        });
        trail.update(a, b, turn, dt);
        if trail.entries.len() < 2 {
            continue;
        }
        if trail.drawn.is_none() {
            let Some(material) =
                library.trail_material(&install.0, &definitions.0, &mut assets, &look, &trail.material)
            else {
                trail.entries.clear();
                continue;
            };
            let mesh = assets.meshes.add(ribbon_mesh(trail.entries.len()));
            let ribbon = commands
                .spawn((
                    Name::new(format!("weapon trail {}", trail.material)),
                    TrailRibbon(entity),
                    Mesh3d(mesh.clone()),
                    MeshMaterial3d(material),
                    Transform::IDENTITY,
                    Visibility::default(),
                    NoFrustumCulling,
                    ChildOf(root),
                ))
                .id();
            trail.drawn = Some((ribbon, mesh));
        }
        let Some((ribbon, mesh)) = trail.drawn.clone() else {
            continue;
        };
        if let Ok(mut v) = visibility.get_mut(ribbon) {
            v.set_if_neq(Visibility::Inherited);
        }
        if let Some(mut mesh) = assets.meshes.get_mut(&mesh) {
            let places: Vec<[f32; 3]> = trail.entries.iter().flatten().map(|p| p.to_array()).collect();
            mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, places);
        }
    }
}

/// The ribbon of a trail whose model is gone.
fn drop_ribbons(mut commands: Commands, ribbons: Query<(Entity, &TrailRibbon)>, trails: Query<(), With<WeaponTrail>>) {
    for (entity, ribbon) in &ribbons {
        if !trails.contains(ribbon.0) {
            commands.entity(entity).despawn();
        }
    }
}

/// A ribbon of `count` entries (0x005B1A60's static stream): each entry's two vertices white, at u i / (count - 1)
/// and v 0 and 1; the strip drawn as its quads' triangles.
fn ribbon_mesh(count: usize) -> Mesh {
    let last = (count - 1) as f32;
    let uvs: Vec<[f32; 2]> = (0..count)
        .flat_map(|i| {
            let u = i as f32 / last;
            [[u, 0.0], [u, 1.0]]
        })
        .collect();
    let vertices = count * 2;
    let indices: Vec<u32> = (0..count as u32 - 1)
        .flat_map(|i| {
            let k = i * 2;
            [k, k + 1, k + 2, k + 2, k + 1, k + 3]
        })
        .collect();
    Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default())
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; vertices])
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
        // TEXCOORD0 has only u and v: the frame and the alternate's weight are the declaration's defaults, 0 and 1.
        .with_inserted_attribute(
            crate::render::material::ATTRIBUTE_VFX_FRAME,
            vec![[0.0f32, 1.0]; vertices],
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32; 4]; vertices])
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 0.0, 1.0]; vertices])
        .with_inserted_attribute(Mesh::ATTRIBUTE_TANGENT, vec![[1.0f32, 0.0, 0.0, 1.0]; vertices])
        .with_inserted_indices(Indices::U32(indices))
}

#[cfg(test)]
mod tests {
    use super::*;
    /// 0x004EDE50: a vector whose squared length is not past 1e-6 becomes (1, 0, 0), where a plain normalise keeps its
    /// direction.
    #[test]
    fn unit_falls_back_to_x_up_to_a_length_of_a_thousandth() {
        assert_eq!(normalized_or_x_axis(Vec3::new(0.0, 0.0009, 0.0)), Vec3::X);
        assert_eq!(normalized_or_x_axis(Vec3::ZERO), Vec3::X);
        assert_eq!(normalized_or_x_axis(Vec3::new(0.0, 0.002, 0.0)), Vec3::Y);
    }

    fn trail(entries: usize) -> WeaponTrail {
        WeaponTrail::new(
            &daolib_sys::WeaponTrail {
                material: "weapontrail_arrow".into(),
                segment_length: 0.03,
                duration: entries as f32 / RATE,
                use_variation_tint: false,
            },
            Entity::PLACEHOLDER,
        )
    }

    #[test]
    fn a_switch_resets_on_and_fades_off() {
        let mut t = trail(4);
        t.switch(true, false);
        assert!(t.on && t.reset && !t.fading);
        t.update(Vec3::X, Vec3::Y, Quat::IDENTITY, 0.0);
        assert!(t.entries.iter().all(|e| *e == [Vec3::X, Vec3::Y]));
        t.switch(true, true);
        assert!(!t.curved, "a switch to what it is does nothing");
        t.switch(false, false);
        assert!(!t.on && t.fading && t.fade == 0.0);
    }

    #[test]
    fn a_durations_entries_are_chopped() {
        let node = daolib_sys::WeaponTrail {
            material: String::new(),
            segment_length: 1.0,
            duration: 0.35,
            use_variation_tint: false,
        };
        // 0.35 as a float is just under, so 41 where a round makes 42 (0x005B1C06).
        assert_eq!(WeaponTrail::new(&node, Entity::PLACEHOLDER).entries.len(), 41);
    }

    #[test]
    fn the_history_moves_by_the_frames_share_of_120_and_is_filled_between_heads() {
        let mut t = trail(8);
        t.switch(true, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        // A thirtieth of a second: four entries in, three between the last head and the new one.
        t.update(
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 1.0),
            Quat::IDENTITY,
            1.0 / 30.0 + 1e-4,
        );
        let xs: Vec<f32> = t.entries.iter().map(|e| e[0].x).collect();
        assert_eq!(xs, vec![4.0, 3.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        // Under a 120th nothing moves: the head alone goes.
        t.update(
            Vec3::new(5.0, 0.0, 0.0),
            Vec3::new(5.0, 0.0, 1.0),
            Quat::IDENTITY,
            0.005,
        );
        assert_eq!(t.entries[0][0].x, 5.0);
        assert_eq!(t.entries[1][0].x, 3.0);
    }

    #[test]
    fn a_fading_trail_closes_on_its_head_and_ends_at_one() {
        let mut t = trail(3);
        t.switch(true, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        t.entries[2] = [Vec3::X * 2.0, Vec3::X * 2.0 + Vec3::Z];
        t.switch(false, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.5);
        assert_eq!(t.entries[2][0].x, 1.0);
        assert!(t.fading);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.5);
        assert!(!t.fading && !t.drawn_now());
    }

    /// 0x005B0DB0: each component is a times (1 - t) plus b times t, each term rounded to a float.
    #[test]
    fn vector3_lerp_weighs_each_end_by_its_share() {
        let (a, b, t) = (Vec3::new(3.0, -1.5, 0.2), Vec3::new(7.0, 2.25, -0.6), 0.3f32);
        let s = 1.0f32 - t;
        let want = Vec3::new(a.x * s + b.x * t, a.y * s + b.y * t, a.z * s + b.z * t);
        assert_eq!(a.lerp(b, t), want);
        // Not a + (b - a) * t: with a large a, at t = 1 that loses b, where the exe's form keeps it.
        let (a, b) = (Vec3::splat(1e8), Vec3::ONE);
        assert_eq!(a + (b - a) * 1.0, Vec3::ZERO);
        assert_eq!(a.lerp(b, 1.0), Vec3::ONE);
    }

    /// 0x005B0DB0: t 0 gives a and t 1 gives b, exactly.
    #[test]
    fn vector3_lerp_is_exact_at_its_ends() {
        let (a, b) = (Vec3::new(0.1, 1e8, -3.7), Vec3::new(1e-3, 1.0, 9.9));
        assert_eq!(a.lerp(b, 0.0), a);
        assert_eq!(a.lerp(b, 1.0), b);
        assert_eq!(b.lerp(a, 1.0), a);
    }

    /// 0x005B0DB0: t is not clamped, so past either end the line goes on.
    #[test]
    fn vector3_lerp_extrapolates_past_its_ends() {
        let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(2.0, 4.0, 7.0));
        assert_eq!(a.lerp(b, 2.0), Vec3::new(3.0, 6.0, 11.0));
        assert_eq!(a.lerp(b, -1.0), Vec3::new(0.0, 0.0, -1.0));
    }

    /// 0x005B0DB0: each output component comes from that component of a and b alone.
    #[test]
    fn vector3_lerp_keeps_its_components_apart() {
        let base = Vec3::new(1.0, 2.0, 3.0).lerp(Vec3::new(5.0, 6.0, 7.0), 0.25);
        let moved = Vec3::new(1.0, 100.0, 3.0).lerp(Vec3::new(5.0, -50.0, 7.0), 0.25);
        assert_eq!((moved.x, moved.z), (base.x, base.z));
        assert_eq!(base, Vec3::new(2.0, 3.0, 4.0));
    }
}
