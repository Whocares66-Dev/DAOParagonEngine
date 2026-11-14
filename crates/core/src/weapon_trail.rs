//! A weapon trail's history, as the engine's `ObjectNodeWeapontrail` keeps it (issue #181; read in the GOG exe):
//!
//! - **The node**: a model's `wtrl` node (the arrow's `Cylinder01`, a sword's `Cylinder04`) with
//!   `MMHWeapontrailSegmentLength` and `MMHWeapontrailDuration`. Its instance (the blueprint's maker 0x005B1A60) keeps the
//!   length (+0x1AC) and Duration x 120, chopped, entries (+0x1BC), each the trail's two edge points at one time.
//! - **Each update** (0x005B0F60): the edge is the node's world place, (0, 0, 0) and (0, 0, length) in the node. On
//!   a reset every entry is the edge. Otherwise, the frame's dt times 120 truncated (`_ftol2`, 0x008E34F0) is how many
//!   entries the history moves down by; those moved in are filled between the last head and the new one
//!   (`Vector3::Lerp` 0x005B0DB0; the weapons' curve below), and the head is the edge. Fading, nothing moves: the fade
//!   grows by dt, each entry from the second is lerped by it towards the one before, and at 1 the trail is done. It is
//!   drawn while on or fading.
//! - **Switched** by 0x007E7FC0 for a projectile (a straight trail: +0x1C3 = 0), at its load and its launch on and at
//!   its arrival off (DAOLib dev/EFFECTS.md, "The states"), and by `AnimBaseWield` slot 22 (0x00A676F0) for a
//!   creature's main and off hand weapons (slots 3 and 4; a curved trail, +0x1C3 = 1), which only the script command
//!   `EnableWeaponTrail` calls (0x006A01B0). On: +0x1C0 and the reset +0x1C1 set; off: +0x1C2, fading, from 0. A switch to
//!   what it is already does nothing.
//!
//! The ribbon drawn from the entries, and its material, are the app's (render/trails.rs).

use crate::math::{Quat, Vec3};

/// The entries a second of a trail's duration keeps, and the rate its history moves at (0x005B1C2F; the update's
/// 120.0 at 0x00AFE6B8).
pub const RATE: f32 = 120.0;

/// A weapon trail node's state (the instance's +0x1AC to +0x1D4).
#[derive(Debug, Clone, PartialEq)]
pub struct WeaponTrail {
    /// The edge's length along the node's z (+0x1AC).
    length: f32,
    /// Each entry's two edge points, in the level's space (the game's), the head first (+0x1B0).
    entries: Vec<[Vec3; 2]>,
    on: bool,
    reset: bool,
    fading: bool,
    curved: bool,
    fade: f32,
    /// The model's turn at the last update (+0x1C4).
    turn: Quat,
}

impl WeaponTrail {
    /// A node of that `MMHWeapontrailDuration` and `MMHWeapontrailSegmentLength`, off.
    pub fn new(duration: f32, segment_length: f32) -> Self {
        // Chopped (the rounding control set at 0x005B1C06, `fistp` 0x005B1C2B), in a double: 0.35 s is 41 entries.
        let count = (f64::from(duration) * f64::from(RATE)) as usize;
        Self {
            length: segment_length,
            entries: vec![[Vec3::ZERO; 2]; count],
            on: false,
            reset: false,
            fading: false,
            curved: false,
            fade: 0.0,
            turn: Quat::IDENTITY,
        }
    }

    /// The edge's length along the node's z (+0x1AC).
    pub fn length(&self) -> f32 {
        self.length
    }

    /// Each entry's two edge points, the head first.
    pub fn entries(&self) -> &[[Vec3; 2]] {
        &self.entries
    }

    /// The entries let go: a trail with nothing to draw it with keeps no history.
    pub fn clear(&mut self) {
        self.entries.clear();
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
    pub fn update(&mut self, a: Vec3, b: Vec3, turn: Quat, dt: f32) {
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
        let half = (a - old[0]) * 0.5;
        let back = (old[0] - half).length();
        // The two edges made unit by `NormalizedOrXAxis`, the calls at 0x005B140D and 0x005B1424.
        let parallel = (b - a)
            .normalized_or_x_axis()
            .dot((old[1] - old[0]).normalized_or_x_axis())
            .abs();
        for j in (1..moved).rev() {
            let t = (moved - j) as f32 / moved as f32;
            let p = old[0].lerp(a, t);
            self.entries[j] = if self.curved {
                // The model's turn slerped (0x004CBC10) gives the edge's way, z (0x004CB6D0), and the edge's foot is
                // pushed along it by a bow: the distance of the lerped point from `half` over `back`, a quarter turn
                // of cosine, times `back` and the edges' turn apart.
                let z = self.turn.slerp(turn, t).rotate(Vec3::Z);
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

    /// Whether it is drawn: while on or fading.
    pub fn drawn_now(&self) -> bool {
        self.on || self.fading
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn trail(entries: usize) -> WeaponTrail {
        WeaponTrail::new(entries as f32 / RATE, 0.03)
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
        // 0.35 as a float is just under, so 41 where a round makes 42 (0x005B1C06).
        assert_eq!(WeaponTrail::new(0.35, 1.0).entries.len(), 41);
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

    /// A curved trail's filled entries stand along the model's turn slerped between the last update's and this one's
    /// (0x004CBC10) and turned onto z (0x004CB6D0): with no turn either time each entry's edge is the node's length along z.
    #[test]
    fn a_curved_trails_filled_edges_stand_along_the_turned_z() {
        let mut t = trail(8);
        t.switch(true, true);
        t.update(Vec3::ZERO, Vec3::Z * 0.03, Quat::IDENTITY, 0.0);
        t.update(
            Vec3::new(4.0, 0.0, 0.0),
            Vec3::new(4.0, 0.0, 0.03),
            Quat::IDENTITY,
            1.0 / 30.0 + 1e-4,
        );
        for entry in &t.entries[1..4] {
            let edge = entry[1] - entry[0];
            assert!((edge - Vec3::Z * 0.03).length() < 1e-6, "{edge:?}");
        }
    }
}
