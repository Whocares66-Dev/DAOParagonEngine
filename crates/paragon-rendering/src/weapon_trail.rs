//! A weapon trail's history, as the engine's `ObjectNodeWeapontrail` keeps it (issue #181; read in the GOG exe):
//!
//! - **The node**: a model's `wtrl` node (the arrow's `Cylinder01`, a sword's `Cylinder04`) with
//!   `MMHWeapontrailSegmentLength` and `MMHWeapontrailDuration`. Its instance (the blueprint's maker 0x005B1A60) keeps
//!   the length (+0x1AC) and Duration x 120, chopped, entries (+0x1BC), each the trail's two edge points at one time.
//! - **Each update** (0x005B0F60): the edge is the node's world place, (0, 0, 0) and (0, 0, length) in the node. On
//!   a reset every entry is the edge. Otherwise, the frame's dt times 120 truncated (`_ftol2`, 0x008E34F0) is how many
//!   entries the history moves down by; those moved in are filled between the last head and the new one
//!   (`Vector3::Lerp` 0x005B0DB0; the weapons' curve below), and the head is the edge. Fading, nothing moves: the fade
//!   grows by dt, each entry from the second is lerped by it towards the one before, and at 1 the trail is done. It is
//!   drawn while on or fading.
//! - **Switched** by 0x007E7FC0 for a projectile (a straight trail: +0x1C3 = 0), at its load and its launch on and at
//!   its arrival off (DAOLib dev/EFFECTS.md, "The states"), and by `AnimBaseWield` slot 22 (0x00A676F0) for a
//!   creature's main and off hand weapons (slots 3 and 4; a curved trail, +0x1C3 = 1), which only the script command
//!   `EnableWeaponTrail` calls (0x006A01B0). On: +0x1C0 and the reset +0x1C1 set; off: +0x1C2, fading, from 0. A switch
//!   to what it is already does nothing. The command switches the weapons the creature holds as it runs and no other:
//!   the byte it leaves on the creature (+0xB6D) is read by nothing, and a weapon's model loaded afterwards has nodes
//!   of its own, off as their maker leaves them ([`TrailSetting`]).
//!
//! The ribbon drawn from the entries, and its material, are the app's (render/trails.rs).

use paragon_math::math::{Quat, Vec3};

/// The entries a second of a trail's duration keeps, and the rate its history moves at (0x005B1C2F; the update's
/// 120.0 at 0x00AFE6B8).
pub const RATE: f32 = 120.0;

/// A creature's weapon trail setting as the weapons it held were last given it, the host's memory of
/// `CCCreature::ForScript_EnableWeaponTrail` (0x006A01B0).
///
/// The command calls `AnimBaseWield::SetWeaponTrailsEnabled` (0x00A676F0) once, on the weapons in the main and the off
/// hand at that moment, and leaves the setting in the creature's byte +0xB6D, which the constructor clears (the store
/// of 0 beside the creature's other defaults) and nothing reads: a weapon taken up later keeps its own nodes' state,
/// off from their maker (0x005B1900), until the command runs again. Core keeps the setting on the creature; the host
/// hands it to this each frame and switches the held weapons only when it answers.
///
/// Left: a command that asks for what the creature's setting already is. The exe carries it out all the same, on the
/// weapons then held, so it turns on a weapon taken up since the last command; the setting alone does not show such a
/// command was run, and this answers nothing for it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TrailSetting(bool);

impl TrailSetting {
    /// The setting to hand the weapons held now, where the creature's `setting` is not the one they were last given;
    /// nothing while it stands.
    pub fn take(&mut self, setting: bool) -> Option<bool> {
        (self.0 != setting).then(|| {
            self.0 = setting;
            setting
        })
    }
}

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

    /// One update, `GraphicsStructures::ObjectNodeWeapontrail::UpdateTrail` (0x005B0F60): the edge `a` to `b` and the
    /// model's `turn` now, `dt` the frame's time.
    ///
    /// - A reset makes every entry the edge and ends (0x005B1088-0x005B10EF).
    /// - Fading (0x005B113E-0x005B12CF): the fade gains `dt`, the head is the edge, and each later entry is the one
    ///   before it, as just made, times the fade plus itself times 1 less the fade; at a fade of 1 or more the fading
    ///   ends and the fade is 0.
    /// - Else the history moves down by `dt` x 120 truncated, from none to all of it (0x005B10F4-0x005B12FA), the
    ///   entries moved in are filled between the last head and the edge, the one nearest the tail first, and the head
    ///   is the edge.
    /// - The turn is kept in every case (0x005B1184, 0x005B1760).
    ///
    /// Left to the caller, the app's render/trails.rs: the edge from the node's world matrix (0x005B0F96-0x005B1056),
    /// the model's turn (0x005B105A), the animation manager's clock as `dt` (0x005B1080), and the entries' upload to
    /// the vertex buffer while on or fading (0x005B1788-0x005B180C; [`Self::drawn_now`]). The exe's `RCPSS`
    /// (0x005B13B5) and `Math::FastSqrt` (0x0052CFF0) are the processor's estimates; the exact reciprocal and root are
    /// used. A `dt` x 120 past an `i32` (`_ftol2`'s 0x80000000, a move of none) needs a frame of 2^31 / 120 seconds and
    /// is not made.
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
            let keep = 1.0 - fade;
            let mut before = [a, b];
            for e in &mut self.entries[1..] {
                *e = [before[0] * fade + e[0] * keep, before[1] * fade + e[1] * keep];
                before = *e;
            }
            if self.fade >= 1.0 {
                self.fading = false;
                self.fade = 0.0;
            }
            self.turn = turn;
            return;
        }
        // `_ftol2` truncates; a negative count is 0. No remainder is carried, so above 120 frames a second nothing
        // moves, as read (0x005B10FC, 0x005B110B-0x005B1127).
        let moved = ((f64::from(dt) * f64::from(RATE)) as i64).clamp(0, n as i64) as usize;
        if moved > 0 && n > moved {
            self.entries.copy_within(0..n - moved, moved);
        }
        if moved > 1 {
            let old = self.entries[0];
            // The share starts at 1/moved, a float, and each entry nearer the tail adds it again, rounded to a float
            // (0x005B12FD-0x005B132F, 0x005B16CD-0x005B16E4): summed, not each made as k/moved.
            let step = 1.0 / moved as f32;
            let mut t = step;
            if self.curved {
                // The curve's terms (0x005B12FD..0x005B1466), in the game's world space as the engine has them: half
                // the head's move, the last head less it and its length, and how parallel the new edge is to the last.
                let half = (a - old[0]) * 0.5;
                let back = (old[0] - half).length();
                // The two edges made unit by `NormalizedOrXAxis`, the calls at 0x005B140D and 0x005B1424.
                let parallel = (b - a)
                    .normalized_or_x_axis()
                    .dot((old[1] - old[0]).normalized_or_x_axis())
                    .abs();
                // The exe's reciprocal of `back` (`RCPSS` with a Newton step, 0x005B13B5-0x005B13FB), taken exactly; at
                // `back` 0 it is infinite and the push NaN, as the exe's.
                let inverse_back = f64::from(1.0 / back);
                let back_f64 = f64::from(back);
                let bow = -f64::from(parallel) * 0.5 + 0.5;
                for entry in self.entries[1..moved].iter_mut().rev() {
                    let p = old[0].lerp(a, t);
                    // The model's turn slerped (0x004CBC10) gives the edge's way, z (0x004CB6D0), and the edge's foot
                    // is pushed along it by a bow: the distance of the lerped point from `half` over `back`, times pi's
                    // float (0x00AF14C8) and a half, its cosine (0x005B1542), times `back` and the edges' turn apart.
                    let z = self.turn.slerp(turn, t).rotate(Vec3::Z);
                    let distance = f64::from((p - half).length());
                    let bend = (distance * inverse_back * f64::from(std::f32::consts::PI) * 0.5) as f32;
                    let cos = f64::from(f64::from(bend).cos() as f32);
                    let push = (bow * (0.5 * (cos * back_f64))) as f32;
                    let foot = z * push + p;
                    *entry = [foot, foot + z * self.length];
                    t += step;
                }
            } else {
                for entry in self.entries[1..moved].iter_mut().rev() {
                    *entry = [old[0].lerp(a, t), old[1].lerp(b, t)];
                    t += step;
                }
            }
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

    /// When EnableWeaponTrail changes a creature's setting, the trails of the weapons it holds then shall be switched,
    /// and a weapon it takes up afterwards shall keep its trail off until the command changes the setting again.
    /// [CCCreature::ForScript_EnableWeaponTrail 0x006A01B0; AnimBaseWield::SetWeaponTrailsEnabled 0x00A676F0; the
    /// creature's +0xB6D is written and never read]
    #[test]
    fn a_trail_is_switched_on_the_weapons_held_when_the_command_runs() {
        let mut setting = TrailSetting::default();
        let mut held = trail(4);
        // A creature the command never ran on: nothing is switched.
        assert_eq!(setting.take(false), None);
        // The command turns the trails on: the weapon held is switched.
        let on = setting.take(true).expect("the command's setting");
        held.switch(on, true);
        assert!(held.drawn_now());
        // A weapon taken up afterwards: the setting stands, so nothing is handed to it and its trail stays off.
        let later = trail(4);
        assert_eq!(setting.take(true), None);
        assert!(!later.drawn_now());
        // The command turns them off: the weapon held then is switched (the first one fades out).
        let off = setting.take(false).expect("the command's setting");
        held.switch(off, true);
        assert!(held.fading && !held.on);
    }

    /// The middle filled foot's z after a fill from a head at (2, 0, 0) to one at (4, 0, 0) whose edge is along x: 0 on
    /// a straight trail, -0.25 on a curved one (the cosine of pi at the middle).
    fn middle_foot_z(t: &mut WeaponTrail) -> f32 {
        t.update(Vec3::X * 2.0, Vec3::X * 2.0 + Vec3::Z, Quat::IDENTITY, 0.0);
        t.update(Vec3::X * 4.0, Vec3::X * 5.0, Quat::IDENTITY, 1.0);
        t.entries()[2][0].z
    }

    /// On: on and reset, not fading: drawn, and the next update makes every entry the edge (0x00A677E2-0x00A677EE).
    #[test]
    fn a_switch_on_resets_and_draws() {
        let mut t = trail(4);
        t.switch(true, true);
        assert!(t.drawn_now());
        t.update(Vec3::X, Vec3::Y, Quat::IDENTITY, 1.0);
        assert!(t.entries().iter().all(|e| *e == [Vec3::X, Vec3::Y]));
    }

    /// Off: fading from 0, drawn until the fade reaches 1 (0x00A677EE-0x00A677F8).
    #[test]
    fn a_switch_off_fades_from_zero() {
        let mut t = trail(4);
        t.switch(true, true);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        t.switch(false, true);
        assert!(t.drawn_now(), "fading is drawn");
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.5);
        assert!(t.drawn_now());
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.5);
        assert!(!t.drawn_now());
    }

    /// A switch to the state a trail is in touches nothing: not its curve, not its fade (0x00A677CC-0x00A677D2).
    #[test]
    fn a_switch_to_the_same_state_does_nothing() {
        let mut t = trail(4);
        t.switch(true, false);
        t.switch(true, true);
        assert_eq!(middle_foot_z(&mut t), 0.0, "still straight");
        t.switch(false, true);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.75);
        t.switch(false, true);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.25);
        assert!(!t.drawn_now(), "the fade went on from 0.75, not from 0");
    }

    /// A trail the weapons' switch turns becomes curved (+0x1C3 = 1 at 0x00A677DB): its fills bow.
    #[test]
    fn the_weapons_switch_makes_a_trail_curved() {
        let mut t = trail(4);
        t.switch(true, true);
        assert!((middle_foot_z(&mut t) + 0.25).abs() < 1e-5);
    }

    /// Off part-way through a fade, on clears the fading and off again starts the fade from 0 (0x00A677F6).
    #[test]
    fn a_fade_restarts_from_zero_after_on_and_off() {
        let mut t = trail(4);
        t.switch(true, true);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        t.switch(false, true);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.75);
        t.switch(true, true);
        // A reset, not a fade: every entry is the edge.
        t.update(Vec3::X, Vec3::X + Vec3::Z, Quat::IDENTITY, 0.0);
        assert!(t.entries().iter().all(|e| *e == [Vec3::X, Vec3::X + Vec3::Z]));
        t.switch(false, true);
        t.update(Vec3::X, Vec3::X + Vec3::Z, Quat::IDENTITY, 0.75);
        assert!(t.drawn_now(), "0.75 from 0, not 1.5");
    }

    /// Duration x 120 truncated (rounding control 0xC00 at 0x005B1C06, `FISTP` at 0x005B1C2B): 0.35 as a float is just
    /// under, so 41 where a round makes 42; 0.5 is 60 exactly.
    /// The edge's length is the blueprint's segment length as given (0x005B1AFE-0x005B1B04).
    /// Every entry's two points start at zero (0x005B1CA3-0x005B1CC9).
    /// A new trail is off and not fading, so not drawn, until a switch turns it on (0x005B1A00).
    #[test]
    fn a_new_trail() {
        assert_eq!(WeaponTrail::new(0.35, 1.0).entries().len(), 41);
        assert_eq!(WeaponTrail::new(0.5, 1.0).entries().len(), (0.5 * RATE) as usize);
        assert_eq!(WeaponTrail::new(0.0, 1.0).entries().len(), 0);
        assert_eq!(WeaponTrail::new(0.5, 0.75).length(), 0.75);
        let mut t = WeaponTrail::new(0.1, 1.0);
        assert!(!t.entries().is_empty());
        assert!(t.entries().iter().all(|e| *e == [Vec3::ZERO; 2]));
        assert!(!t.drawn_now());
        t.switch(false, false);
        assert!(!t.drawn_now(), "a switch off of an off trail does nothing");
        t.switch(true, false);
        assert!(t.drawn_now());
    }

    /// A straight trail's history moves down by dt x 120 truncated and the entries moved in are `Vector3::Lerp`
    /// (0x005B0DB0) of the last head's two points to the edge's (0x005B12DA-0x005B12FA, 0x005B1685-0x005B16C4); with a
    /// move of none the head alone changes.
    #[test]
    fn the_history_moves_by_the_frames_share_of_120_and_is_filled_between_heads() {
        let mut t = trail(8);
        t.switch(true, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        // A thirtieth of a second: four entries in, three between the last head and the new one.
        t.update(
            Vec3::X * 4.0,
            Vec3::X * 4.0 + Vec3::Z,
            Quat::IDENTITY,
            1.0 / 30.0 + 1e-4,
        );
        assert_eq!(xs(&t), vec![4.0, 3.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
        for (j, x) in [(1, 3.0), (2, 2.0), (3, 1.0)] {
            assert_eq!(t.entries()[j], [Vec3::new(x, 0.0, 0.0), Vec3::new(x, 0.0, 1.0)]);
        }
        // Under a 120th nothing moves: the head alone goes.
        t.update(Vec3::X * 5.0, Vec3::X * 5.0 + Vec3::Z, Quat::IDENTITY, 0.005);
        assert_eq!(xs(&t), vec![5.0, 3.0, 2.0, 1.0, 0.0, 0.0, 0.0, 0.0]);
    }

    fn xs(t: &WeaponTrail) -> Vec<f32> {
        t.entries().iter().map(|e| e[0].x).collect()
    }

    /// A reset makes every entry the edge, once: the next update moves the history again (0x005B1088-0x005B10EF).
    #[test]
    fn a_reset_fills_every_entry_with_the_edge_once() {
        let mut t = trail(4);
        t.switch(true, false);
        let (a, b) = (Vec3::new(1.0, 2.0, 3.0), Vec3::new(1.0, 2.0, 4.0));
        t.update(a, b, Quat::IDENTITY, 1.0);
        assert!(
            t.entries().iter().all(|e| *e == [a, b]),
            "a reset moves nothing whatever dt is"
        );
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        assert_eq!(t.entries()[0], [Vec3::ZERO, Vec3::Z]);
        assert_eq!(t.entries()[1], [a, b]);
    }

    /// Fading, the head is the edge and each later entry is lerped by the fade towards the one before it, already
    /// lerped this update (0x005B113E-0x005B12AB).
    #[test]
    fn a_fading_trail_lerps_each_entry_towards_the_one_before_as_updated() {
        let mut t = trail(3);
        t.switch(true, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        t.update(Vec3::X * 4.0, Vec3::X * 4.0 + Vec3::Z, Quat::IDENTITY, 2.5 / RATE);
        assert_eq!(xs(&t), vec![4.0, 2.0, 0.0]);
        t.switch(false, false);
        t.update(Vec3::X * 4.0, Vec3::X * 4.0 + Vec3::Z, Quat::IDENTITY, 0.5);
        // 4 * 0.5 + 2 * 0.5, then 3 * 0.5 + 0 * 0.5: the second takes the first as updated.
        assert_eq!(xs(&t), vec![4.0, 3.0, 1.5]);
        assert_eq!(t.entries()[2][1], Vec3::new(1.5, 0.0, 1.0));
    }

    /// The fade ends at 1 and not below it (0x005B12B3-0x005B12CF).
    #[test]
    fn a_fade_ends_at_one_and_not_below() {
        let mut t = trail(3);
        t.switch(true, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        t.switch(false, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.75);
        assert!(t.drawn_now(), "0.75 fades on");
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.25);
        assert!(!t.drawn_now(), "1 ends it");
    }

    /// The history moves by dt x 120 truncated, at most the entry count and at least none (0x005B10F4-0x005B1127).
    #[test]
    fn the_move_is_clamped_to_the_entries_and_to_none() {
        let mut t = trail(4);
        t.switch(true, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        t.update(Vec3::X * 4.0, Vec3::X * 4.0 + Vec3::Z, Quat::IDENTITY, 1.0);
        assert_eq!(
            xs(&t),
            vec![4.0, 3.0, 2.0, 1.0],
            "120 entries' worth fills all 4 between the heads"
        );
        t.update(Vec3::X * 8.0, Vec3::X * 8.0 + Vec3::Z, Quat::IDENTITY, -1.0);
        assert_eq!(xs(&t), vec![8.0, 3.0, 2.0, 1.0], "a negative dt moves none");
    }

    /// The share starts at 1/moved and each entry nearer the tail adds it again as a float: with 10 moved, the
    /// seventh sum is the float above 0.7, not 7/10's (0x005B12FD-0x005B132F, 0x005B16CD-0x005B16E4).
    #[test]
    fn the_fills_share_is_summed_not_divided() {
        let mut t = trail(10);
        assert_eq!(t.entries().len(), 10);
        t.switch(true, false);
        t.update(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, 0.0);
        t.update(Vec3::X, Vec3::X + Vec3::Z, Quat::IDENTITY, 1.0);
        let step = 1.0_f32 / 10.0;
        let mut share = step;
        for j in (1..10).rev() {
            assert_eq!(
                t.entries()[j],
                [Vec3::ZERO.lerp(Vec3::X, share), Vec3::Z.lerp(Vec3::X + Vec3::Z, share)]
            );
            share += step;
        }
        assert_ne!(t.entries()[3][0].x, 7.0_f32 / 10.0);
    }

    /// A curved trail's foot is the lerped point pushed along the turned z by (0.5 - 0.5 |parallel|) x
    /// cos(|p - half| / back x pi/2) x back x 0.5, with half = (a - old head) / 2 and back = |old head - half|
    /// (0x005B12FD-0x005B1683).
    #[test]
    fn a_curved_trails_foot_is_bowed_along_z() {
        let mut t = trail(4);
        t.switch(true, true);
        t.update(Vec3::X * 2.0, Vec3::X * 2.0 + Vec3::Z, Quat::IDENTITY, 0.0);
        // The new edge along x, the last along z: not parallel at all. half (1, 0, 0), back 1.
        t.update(Vec3::X * 4.0, Vec3::X * 5.0, Quat::IDENTITY, 1.0);
        for (j, share) in [(3, 0.25_f64), (2, 0.5), (1, 0.75)] {
            let p = 2.0 + 2.0 * share;
            let push = 0.5 * ((p - 1.0) * std::f64::consts::FRAC_PI_2).cos() * 0.5;
            let [foot, tip] = t.entries()[j];
            assert!(
                (foot - Vec3::new(p as f32, 0.0, push as f32)).length() < 1e-5,
                "{j}: {foot:?}"
            );
            assert!((tip - foot - Vec3::Z * t.length()).length() < 1e-6, "{j}: {tip:?}");
        }
        assert!(t.entries()[2][0].z < -0.24, "at the middle the cosine is -1");
    }

    /// An edge parallel to the last is not bowed: the factor 0.5 - 0.5 |dot| is 0.
    #[test]
    fn a_parallel_edge_is_not_bowed() {
        let mut t = trail(4);
        t.switch(true, true);
        t.update(Vec3::X * 2.0, Vec3::X * 2.0 + Vec3::Z, Quat::IDENTITY, 0.0);
        t.update(Vec3::X * 4.0, Vec3::X * 4.0 - Vec3::Z, Quat::IDENTITY, 1.0);
        for j in 1..4 {
            assert!(t.entries()[j][0].z.abs() < 1e-6, "{j}: {:?}", t.entries()[j]);
        }
    }

    /// The filled edges stand along the last update's turn slerped to this one's (0x004CBC10) turning z (0x004CB6D0).
    #[test]
    fn a_curved_trails_edges_follow_the_slerped_turn() {
        let turn = Quat::from_rotation_x(1.0);
        let mut t = trail(4);
        t.switch(true, true);
        t.update(Vec3::X * 2.0, Vec3::X * 2.0 + Vec3::Z, Quat::IDENTITY, 0.0);
        t.update(Vec3::X * 4.0, Vec3::X * 5.0, turn, 1.0);
        for (j, share) in [(3, 0.25), (2, 0.5), (1, 0.75)] {
            let [foot, tip] = t.entries()[j];
            let z = Quat::IDENTITY.slerp(turn, share).rotate(Vec3::Z);
            assert!((tip - foot - z * t.length()).length() < 1e-6, "{j}: {:?}", tip - foot);
        }
    }

    /// The head is the edge after the fill and the turn is kept: the next update slerps from it
    /// (0x005B1729-0x005B1782).
    #[test]
    fn the_head_is_the_edge_and_the_turn_is_kept() {
        let turn = Quat::from_rotation_x(1.0);
        let mut t = trail(4);
        t.switch(true, true);
        t.update(Vec3::X * 2.0, Vec3::X * 2.0 + Vec3::Z, turn, 0.0);
        t.update(Vec3::X * 4.0, Vec3::X * 5.0, turn, 1.0);
        assert_eq!(t.entries()[0], [Vec3::X * 4.0, Vec3::X * 5.0]);
        let z = turn.rotate(Vec3::Z);
        for j in 1..4 {
            let [foot, tip] = t.entries()[j];
            assert!((tip - foot - z * t.length()).length() < 1e-6, "{j}: {:?}", tip - foot);
        }
    }

    /// A curved trail's filled entries stand along the model's turn slerped between the last update's and this one's
    /// (0x004CBC10) and turned onto z (0x004CB6D0): with no turn either time each entry's edge is the node's length
    /// along z.
    #[test]
    fn a_curved_trails_filled_edges_stand_along_the_turned_z() {
        let mut t = trail(8);
        t.switch(true, true);
        t.update(Vec3::ZERO, Vec3::Z * 0.03, Quat::IDENTITY, 0.0);
        t.update(
            Vec3::X * 4.0,
            Vec3::X * 4.0 + Vec3::Z * 0.03,
            Quat::IDENTITY,
            1.0 / 30.0 + 1e-4,
        );
        for entry in &t.entries()[1..4] {
            let edge = entry[1] - entry[0];
            assert!((edge - Vec3::Z * 0.03).length() < 1e-6, "{edge:?}");
        }
    }
}
