//! The body tilt of four-legged creatures, corpses and sleepers (issue #72): wolves, dogs, bears
//! and deer lean with the slope they stand on, and a creature that lies dying lies along it.
//! lib-agent-2's reading of the engine (GOG exe): the per-frame routine 0x006A7AE0 over the target
//! 0x006A7520, DAOLib dev/PATHFINDING.md (the tilt section).
//!
//! - **Who:** a creature whose apr_base row has `TerrainFollowPitch` or `TerrainFollowRoll` over 0
//!   (16/4/1 for wolves, dogs, deer; 20/5/1 for bears; 90/90/0 for spiders and rats), with its
//!   `TerrainFollowPrecision`. While it lies dying (the animation rows the engine tests with the
//!   animation table's `State` == 1) the limits become max(limit, 60 degrees) and the precision 1.
//! - **The target:** each ground normal n gives q = ShortestArc(Z, n) * Rz(heading); the pitch is the
//!   elevation of q's forward axis, the roll the twist left once the yaw and pitch are peeled off
//!   (positive pitch nose up, positive roll right side down). Precision 0: the one normal at the
//!   creature. Precision 1: GroundHeight's normals at pos +- facing * PerSpace, from the creature's
//!   height up, the two (pitch, roll) pairs averaged; a missed ray gives 0 and 0. Clamped to the limits.
//! - **What turns:** the model only, about its origin (the feet), pitch then roll after the yaw; the
//!   creature's facing, place and walk are untouched. Here the model's trees hang from a [`Body`] node
//!   under the creature (`spawn_creature`), and that node is turned.
//! - **The slew,** per axis: cur += sign(d) * min(w * k * dt, |d|), w = 180 (1 - t) + 720 t degrees a
//!   second, t = min(|d| / 180, 1); k 0.2 running, 0.8 walking, 1 otherwise.
//!
//! INFERRED, not in the engine's reading: the target is taken every frame (the engine's only when a
//! dirty flag is set) and its rate w with it; the idle rate 0.1 while a root-motion clip plays is not
//! applied (1.0 is); the dying state is Paragon's `Dying` (animation rows 250 and 3), not the table's
//! State of every clip (sleep, wounded on the floor, the death blows are not played yet).

use crate::movement::ground::Ground;
use crate::scripting::death::Dying;
use crate::world::level::{DrawnAs, Install, Walker};
use bevy::platform::collections::HashMap;
use bevy::prelude::*;

/// The limit corpses and sleepers take, degrees.
const LYING: f32 = 60.0;
/// apr_base's worksheet.
const APPEARANCES: i32 = 2;

pub struct TiltPlugin;

impl Plugin for TiltPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, tilt);
    }
}

/// The node under a creature that the model's trees hang from, and its tilt now (degrees).
#[derive(Component, Default)]
pub struct Body {
    pitch: f32,
    roll: f32,
}

/// What an appearance's row gives the tilt.
#[derive(Clone, Copy, Default)]
struct Params {
    pitch: f32,
    roll: f32,
    precision: i32,
    space: f32,
    height: f32,
}

fn params(install: &daolib_sys::Index, row: i32) -> Params {
    let cell = |column: &str| {
        install
            .worksheet_cell(APPEARANCES, row, column)
            .ok()
            .and_then(|c| c.number())
            .unwrap_or(0.0) as f32
    };
    Params {
        pitch: cell("TerrainFollowPitch"),
        roll: cell("TerrainFollowRoll"),
        precision: cell("TerrainFollowPrecision") as i32,
        space: cell("PerSpace"),
        height: cell("Height"),
    }
}

/// The yaw of an orientation in the engine's measure (0x004EE310): degrees, the rotated +Y's bearing.
fn yaw_of(q: Quat) -> f32 {
    let f = q * Vec3::Y;
    (-f.x).atan2(f.y).to_degrees()
}

/// The elevation of the rotated +Y (0x004EE370), degrees.
fn pitch_of(q: Quat) -> f32 {
    let f = q * Vec3::Y;
    f.z.atan2(f.x.hypot(f.y)).to_degrees()
}

/// The twist left about +Y after the yaw and pitch are peeled off (0x004EE420), degrees.
fn roll_of(q: Quat) -> f32 {
    let q1 = Quat::from_rotation_z((-yaw_of(q)).to_radians()) * q;
    let q2 = Quat::from_rotation_x((-pitch_of(q1)).to_radians()) * q1;
    let r = q2 * Vec3::X;
    (-r.z).atan2(r.x).to_degrees()
}

/// The (pitch, roll) a ground normal gives a creature heading `yaw` (radians about z, 0 along +y).
fn sample(normal: Vec3, yaw: f32) -> (f32, f32) {
    let q = Quat::from_rotation_arc(Vec3::Z, normal.normalize_or(Vec3::Z)) * Quat::from_rotation_z(yaw);
    (pitch_of(q), roll_of(q))
}

/// The slew's weight: 180 degrees a second for a small distance, 720 for a half turn or more.
fn weight(distance: f32) -> f32 {
    let t = (distance.abs() / 180.0).min(1.0);
    180.0 * (1.0 - t) + 720.0 * t
}

fn step(current: f32, target: f32, w: f32, rate: f32, dt: f32) -> f32 {
    let d = target - current;
    if d.abs() < 1e-6 {
        return target;
    }
    current + d.signum() * (w * rate * dt).min(d.abs())
}

/// The target (pitch, roll) in degrees of a creature at `at` heading `yaw`, clamped to its limits.
fn target(ground: &Ground, p: Params, at: Vec3, yaw: f32, limits: (f32, f32), precision: i32) -> (f32, f32) {
    let (pitch, roll) = match precision {
        0 => ground
            .probe(at.to_array())
            .map_or((0.0, 0.0), |h| sample(Vec3::from_array(h.normal), yaw)),
        1 => {
            let forward = Vec3::new(-yaw.sin(), yaw.cos(), 0.0) * p.space;
            let lift = Vec3::Z * p.height;
            let probes = [at + lift + forward, at + lift - forward].map(|a| ground.probe(a.to_array()));
            match probes {
                [Some(a), Some(b)] => {
                    let (pa, ra) = sample(Vec3::from_array(a.normal), yaw);
                    let (pb, rb) = sample(Vec3::from_array(b.normal), yaw);
                    ((pa + pb) * 0.5, (ra + rb) * 0.5)
                }
                _ => (0.0, 0.0),
            }
        }
        _ => (0.0, 0.0),
    };
    (pitch.clamp(-limits.0, limits.0), roll.clamp(-limits.1, limits.1))
}

#[allow(clippy::type_complexity)]
fn tilt(
    time: Res<Time>,
    install: Option<Res<Install>>,
    ground: Option<Res<Ground>>,
    mut known: Local<HashMap<i32, Params>>,
    mut bodies: Query<(&mut Transform, &mut Body, &ChildOf)>,
    creatures: Query<(&Transform, &DrawnAs, Option<&Walker>, Has<Dying>), Without<Body>>,
) {
    let (Some(install), Some(ground)) = (install, ground) else {
        return;
    };
    if std::env::var_os("PARAGON_NO_TILT").is_some() {
        return;
    }
    let dt = time.delta_secs();
    for (mut at, mut body, parent) in &mut bodies {
        let Ok((place, drawn, walker, lying)) = creatures.get(parent.parent()) else {
            continue;
        };
        let p = *known.entry(drawn.0).or_insert_with(|| params(&install.0, drawn.0));
        let (mut limits, mut precision) = ((p.pitch, p.roll), p.precision);
        if lying {
            limits = (limits.0.max(LYING), limits.1.max(LYING));
            precision = 1;
        }
        let (wanted_pitch, wanted_roll) = if limits.0 > 0.0 || limits.1 > 0.0 {
            let yaw = place.rotation.to_euler(EulerRot::ZXY).0;
            target(&ground, p, place.translation, yaw, limits, precision)
        } else {
            (0.0, 0.0)
        };
        let rate = match walker {
            Some(w) if w.speed > 0.01 && w.running => 0.2,
            Some(w) if w.speed > 0.01 => 0.8,
            _ => 1.0,
        };
        let (w_pitch, w_roll) = (weight(wanted_pitch - body.pitch), weight(wanted_roll - body.roll));
        let (pitch, roll) = (
            step(body.pitch, wanted_pitch, w_pitch, rate, dt),
            step(body.roll, wanted_roll, w_roll, rate, dt),
        );
        if pitch != body.pitch || roll != body.roll {
            body.pitch = pitch;
            body.roll = roll;
            at.rotation = Quat::from_rotation_x(pitch.to_radians()) * Quat::from_rotation_y(roll.to_radians());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_ground_is_level() {
        let (p, r) = sample(Vec3::Z, 0.7);
        assert!(p.abs() < 1e-3 && r.abs() < 1e-3);
    }

    #[test]
    fn a_rise_ahead_is_nose_up() {
        // Heading +y (yaw 0); the ground rises along +y, so its normal leans back (-y).
        let n = Vec3::new(0.0, -0.2, 1.0).normalize();
        let (p, r) = sample(n, 0.0);
        assert!((p - 11.31).abs() < 0.1, "{p}");
        assert!(r.abs() < 1e-3);
    }

    #[test]
    fn lower_on_the_right_is_roll_positive() {
        // The ground falls toward +x (the right of a creature heading +y): the normal leans to +x.
        let n = Vec3::new(0.2, 0.0, 1.0).normalize();
        let (p, r) = sample(n, 0.0);
        assert!((r - 11.31).abs() < 0.1, "{r}");
        assert!(p.abs() < 1e-3);
    }

    #[test]
    fn the_slew_is_capped_by_its_distance() {
        assert_eq!(step(0.0, 1.0, 720.0, 1.0, 1.0), 1.0);
        assert!((step(0.0, 10.0, 180.0, 0.8, 0.01) - 1.44).abs() < 1e-4);
        assert_eq!(weight(180.0), 720.0);
    }
}
