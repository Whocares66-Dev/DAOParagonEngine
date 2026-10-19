//! A creature's melee ring, as DAOLib's lib-agent-2 read it (dev notes `ring-places` and
//! `ring-centre`, 2026-10-18; `dao/Addresses.h`, "A creature's melee rings kept up to date";
//! `dao/Attack.cpp`, `Rings`): the places round a target that its melee attackers stand on. Every
//! creature has a ring; the attacker asks the target for its place (`MeleeRingSpot`, slot 38,
//! `0x006A8EE0`, then `0x007CC5B0` and the ring's claim `0x007CC2B0`) on every update of its
//! approach, claiming it, and walks to it.
//!
//! Read: a ring has 40 places of 9 degrees (`0x007CB400`), place i from 9i degrees clockwise from
//! +Y, fixed to the world; its radius is the creature's `PerSpace` + 1.2 + 0.1; its centre is the
//! creature's position plus `MeleeRingOffset` (clamped to 0.5) along its facing (`0x006A3060`); a
//! claim releases the attacker's places, tries the place under the attacker's bearing from the
//! centre and then the ones either side of it alternately (-1, +1, -2, +2, ...), takes a run of
//! 1 + 2m free places (m from the attacker's width), a point at the radius `(R - 0.1)` + the
//! attacker's `PerSpace` + its own `MeleeRingOffset` on the ray through the place's middle, writes
//! the attacker over the run and a margin of two places each side. The places the ring's disabled
//! arc (`MeleeRingDisabledStart` and `End`, degrees from the facing) covers are not free.
//!
//! Inferred, each marked: the arc's sense against the place index (lib-agent-2 left it open); the
//! facing vector (the model's +y turned by `facing`); a ring wholly disabled is used with no arc
//! (rings 1 to 9, the dragons', are not made: they need `meleering1` to `9` and the model's nodes);
//! the release when the target dies; the inward retry of the stand point. Not kept: the perceived
//! bodies standing on places, the near-only places (walls and slopes beyond the host's fit test).

use std::collections::HashMap;

use crate::attack::{MELEE_REACH, per_space};
use crate::combat::hostile_to;
use crate::commands::{ATTACK, USE_ABILITY};
use crate::functions::Functions;
use crate::value::OBJECT_INVALID;
use crate::world::World;

/// How near the place the attacker must be, in x and y (the exe's `InMeleeReach`, `0x006A3D00`).
pub const PLACE_REACH: f32 = 1.25;

/// apr_base's number in m2da_base.
const TABLE_APPEARANCE: i32 = 2;
/// The places of a ring and the degrees of each (the table at `0x00B230F8`).
const PLACES: usize = 40;
const STEP: f32 = 9.0;
/// What the ring's radius adds to the personal space (1.2 and the 0.1 `0x007CB400` adds).
const RING_EXTRA: f32 = MELEE_REACH + 0.1;
/// The most `MeleeRingOffset` moves a centre (`0x00C02204`).
const MOST_OFFSET: f32 = 0.5;
/// Places each side of a claimed run that are marked as its margin (the dword at `0x00C111CC`, 1,
/// its loops running to it inclusive).
const MARGIN: i32 = 2;

/// One ring's places: who claims each, and who has it as a margin.
#[derive(Clone, Debug)]
struct Ring {
    claim: [u32; PLACES],
    margin: [u32; PLACES],
}

impl Default for Ring {
    fn default() -> Self {
        Self {
            claim: [OBJECT_INVALID; PLACES],
            margin: [OBJECT_INVALID; PLACES],
        }
    }
}

impl Ring {
    fn empty(&self) -> bool {
        self.claim.iter().all(|c| *c == OBJECT_INVALID)
    }

    fn release(&mut self, attacker: u32) {
        for h in self.claim.iter_mut().chain(self.margin.iter_mut()) {
            if *h == attacker {
                *h = OBJECT_INVALID;
            }
        }
    }

    /// Free to `attacker`: nobody else's claim or margin (`0x007CAED0`).
    fn free(&self, p: usize, attacker: u32) -> bool {
        [self.claim[p], self.margin[p]]
            .iter()
            .all(|h| *h == OBJECT_INVALID || *h == attacker)
    }
}

/// Every target's ring 0, by target. A ring nobody has claimed is not kept (the exe empties it).
#[derive(Clone, Debug, Default)]
pub struct Rings {
    by_target: HashMap<u32, Ring>,
}

impl Rings {
    /// Lets go of every place the attacker holds, or only on `target`'s ring.
    pub fn release(&mut self, attacker: u32, target: Option<u32>) {
        for (t, ring) in &mut self.by_target {
            if target.is_none_or(|x| x == *t) {
                ring.release(attacker);
            }
        }
        self.by_target.retain(|_, r| !r.empty());
    }

    /// The distinct claimants of `target`'s ring and the bearing of the middle of the first place
    /// each holds, in degrees clockwise from +Y.
    pub fn holders(&self, target: u32) -> Vec<(u32, f32)> {
        let mut out: Vec<(u32, f32)> = Vec::new();
        if let Some(ring) = self.by_target.get(&target) {
            for (i, h) in ring.claim.iter().enumerate() {
                if *h != OBJECT_INVALID && !out.iter().any(|(o, _)| o == h) {
                    out.push((*h, i as f32 * STEP + STEP / 2.0));
                }
            }
        }
        out
    }
}

/// A bearing in degrees clockwise from +Y, in [0, 360).
fn bearing(dx: f32, dy: f32) -> f32 {
    dx.atan2(dy).to_degrees().rem_euclid(360.0)
}

/// A creature's ring-0 data from its appearance: `PerSpace`, `MeleeRingOffset`, the disabled arc.
struct RingData {
    space: f32,
    offset: f32,
    start: f32,
    end: f32,
}

fn ring_data(f: &Functions<'_>, object: u32) -> RingData {
    let appearance = f.world.get(object).map_or(0, |o| o.appearance);
    let float = |column: &str| {
        f.data
            .and_then(|d| d.m2da_float(TABLE_APPEARANCE, column, appearance, ""))
    };
    RingData {
        space: per_space(f, object),
        offset: float("MeleeRingOffset").unwrap_or(0.0).clamp(-MOST_OFFSET, MOST_OFFSET),
        start: float("MeleeRingDisabledStart").unwrap_or(0.0),
        end: float("MeleeRingDisabledEnd").unwrap_or(0.0),
    }
}

/// `MeleeRingSpot`: the place on `target`'s ring for `attacker`, in x and y, claimed when `claim` is
/// set (letting go of its other places first) or only found. `fits` is the host's test of a point
/// (the exe's `0x007CB0E0`: ground the creature may stand on). None where no run of places is free
/// and fits: the approach's -5, `COMMAND_FAILED_NO_SPACE_IN_MELEE_RING`.
pub fn melee_ring_spot(
    f: &mut Functions<'_>,
    attacker: u32,
    target: u32,
    claim: bool,
    fits: &dyn Fn([f32; 2]) -> bool,
) -> Option<[f32; 2]> {
    let (t, a) = (f.world.get(target)?, f.world.get(attacker)?);
    let (target_at, facing, from) = (t.position, t.facing.to_radians(), a.position);
    let (tr, ar) = (ring_data(f, target), ring_data(f, attacker));
    // Inferred: the facing vector is the model's +y turned by the facing.
    let centre = [
        target_at[0] - facing.sin() * tr.offset,
        target_at[1] + facing.cos() * tr.offset,
    ];
    let radius = tr.space + RING_EXTRA;
    // Asking to claim lets go of the attacker's places first (0x007CC060); a find alone ignores
    // its own.
    if claim {
        f.world.melee.release(attacker, None);
    }
    let mut ring = f.world.melee.by_target.get(&target).cloned().unwrap_or_default();
    // The disabled arc: degrees from the facing, the places from start's index for the span.
    // Inferred: the facing's bearing is clockwise from +Y like the places, and the arc runs the
    // same way. A ring wholly disabled is used as though it were not (its rings 1 to 4 are not made).
    let span = (tr.end - tr.start).rem_euclid(360.0);
    let mut disabled = [false; PLACES];
    if span > 0.0 && tr.end - tr.start < 360.0 {
        let face = bearing(-facing.sin(), facing.cos());
        let first = ((face + tr.start).rem_euclid(360.0) / STEP) as usize;
        for k in 0..(span / STEP).ceil() as usize {
            disabled[(first + k) % PLACES] = true;
        }
    }
    // The stand radius and the run's width in places.
    let den = (radius - 0.1) + ar.space + ar.offset;
    let w = ar.space * radius / den;
    let m = (1..PLACES)
        .take_while(|k| 2.0 * radius * ((STEP * *k as f32 - STEP / 2.0) / 2.0).to_radians().sin() <= w)
        .count() as i32;
    let (dx, dy) = (from[0] - centre[0], from[1] - centre[1]);
    let dist = dx.hypot(dy);
    let c0 = (bearing(dx, dy) / STEP) as i32;
    let n_places = PLACES as i32;
    for n in 0..n_places {
        // The place under the attacker, then -1, +1, -2, +2, ...
        let off = if n == 0 {
            0
        } else if n % 2 == 1 {
            -((n + 1) / 2)
        } else {
            n / 2
        };
        let c = (c0 + off).rem_euclid(n_places);
        let run: Vec<usize> = (-m..=m).map(|k| (c + k).rem_euclid(n_places) as usize).collect();
        if !run.iter().all(|&p| !disabled[p] && ring.free(p, attacker)) {
            continue;
        }
        let angle = (c as f32 * STEP + STEP / 2.0).to_radians();
        let at = |r: f32| [centre[0] + angle.sin() * r, centre[1] + angle.cos() * r];
        // The point at the stand radius; inferred: if it does not fit and the attacker is inside the
        // radius, the radius steps inward (at most 0.01 m a step) toward the attacker's.
        let mut point = Some(at(den)).filter(|p| fits(*p));
        if point.is_none() && den > dist {
            let step = ((den - dist) * 0.1).clamp(1e-3, 0.01);
            let mut r = den - step;
            while r >= dist && point.is_none() {
                point = Some(at(r)).filter(|p| fits(*p));
                r -= step;
            }
        }
        let Some(point) = point else {
            continue;
        };
        if claim {
            for &p in &run {
                ring.claim[p] = attacker;
            }
            for k in 1..=MARGIN {
                for side in [-m - k, m + k] {
                    let p = (c + side).rem_euclid(n_places) as usize;
                    if ring.margin[p] == OBJECT_INVALID {
                        ring.margin[p] = attacker;
                    }
                }
            }
            f.world.melee.by_target.insert(target, ring);
        }
        return Some(point);
    }
    None
}

/// `InMeleeReach` (slot 33, `0x006A3D00`): the centres at most both personal spaces and 1.2 m
/// apart, and the attacker within 1.25 m of the place in x and y alone.
pub fn in_melee_reach(f: &Functions<'_>, attacker: u32, target: u32, place: [f32; 2]) -> bool {
    let (Some(a), Some(t)) = (f.world.get(attacker), f.world.get(target)) else {
        return false;
    };
    let (a, t) = (a.position, t.position);
    let centres = ((a[0] - t[0]).powi(2) + (a[1] - t[1]).powi(2) + (a[2] - t[2]).powi(2)).sqrt();
    centres <= crate::attack::reach(f, attacker, target)
        && ((a[0] - place[0]).powi(2) + (a[1] - place[1]).powi(2)).sqrt() <= PLACE_REACH
}

/// Lets go of the places whose holders are gone, dead, or no longer attacking (or using an ability
/// at) the creature whose ring it is, and the rings of creatures gone or dead; the host calls it
/// every frame. The exe releases at the command's end, however it ends (`0x00746A65`, `0x006A3610`,
/// `0x007CC060`); the sweep covers what the host does not end through its own paths, and the
/// target's death (not read in the exe: inferred).
pub fn sweep(world: &mut World) {
    let stale: Vec<u32> = world
        .melee
        .by_target
        .iter()
        .flat_map(|(t, r)| r.claim.iter().map(move |h| (*t, *h)))
        .filter(|(t, h)| {
            *h != OBJECT_INVALID
                && !world.get(*h).is_some_and(|o| {
                    !o.dead
                        && o.current.as_ref().is_some_and(|c| {
                            (c.kind == ATTACK || c.kind == USE_ABILITY) && c.objects.first() == Some(t)
                        })
                })
        })
        .map(|(_, h)| h)
        .collect();
    for h in stale {
        world.melee.release(h, None);
    }
    let gone: Vec<u32> = world
        .melee
        .by_target
        .keys()
        .copied()
        .filter(|t| !world.get(*t).is_some_and(|o| !o.dead))
        .collect();
    for t in gone {
        world.melee.by_target.remove(&t);
    }
}

/// `GetCreaturesInMeleeRing`: the creatures holding places on `owner`'s ring 0 whose places lie from
/// `start` to `end` degrees (inferred: the places' own bearing, clockwise from +Y; both equal, or
/// 360 or more apart, is all of the ring), the hostile ones only where asked.
pub fn creatures_in_ring(world: &World, owner: u32, start: f32, end: f32, hostile_only: bool, ring: i32) -> Vec<u32> {
    if ring != 0 {
        return Vec::new();
    }
    let all = start == end || (end - start).abs() >= 360.0;
    let span = (end - start).rem_euclid(360.0);
    world
        .melee
        .holders(owner)
        .into_iter()
        .filter(|(_, a)| all || (a - start).rem_euclid(360.0) <= span)
        .map(|(h, _)| h)
        .filter(|&h| !hostile_only || hostile_to(world, owner, h))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::CommandData;
    use crate::world::ObjectType;

    fn creature(world: &mut World, at: [f32; 3]) -> u32 {
        world.add(ObjectType::Creature, "c", "c", 1, at)
    }

    fn spot(world: &mut World, a: u32, t: u32, fits: &dyn Fn([f32; 2]) -> bool) -> Option<[f32; 2]> {
        melee_ring_spot(&mut Functions::new(world), a, t, true, fits)
    }

    fn apart(a: [f32; 2], b: [f32; 2]) -> f32 {
        ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
    }

    /// Several attackers on one target get distinct places on its ring, spaced apart, at the stand
    /// radius (0.35 + 1.2 + 0.35 = 1.9 m for two humanoids).
    #[test]
    fn attackers_get_distinct_places() {
        let mut world = World::default();
        let target = creature(&mut world, [0.0, 0.0, 0.0]);
        let mut spots = Vec::new();
        for _ in 0..6 {
            // All starting at the same point, as the wolves do.
            let a = creature(&mut world, [5.0, 0.0, 0.0]);
            spots.push(spot(&mut world, a, target, &|_| true).unwrap());
        }
        for (i, s) in spots.iter().enumerate() {
            assert!((apart(*s, [0.0, 0.0]) - 1.9).abs() < 1e-3);
            for t in &spots[i + 1..] {
                // A run of three places, 27 degrees at 1.9 m: at least 0.8 m between middles.
                assert!(apart(*s, *t) >= 0.85, "{s:?} {t:?}");
            }
        }
    }

    /// The first attacker takes the place under its bearing; the next, the nearest free one.
    #[test]
    fn the_place_is_under_the_attacker() {
        let mut world = World::default();
        let target = creature(&mut world, [0.0, 0.0, 0.0]);
        let a = creature(&mut world, [0.0, 5.0, 0.0]);
        let b = creature(&mut world, [0.0, 5.0, 0.0]);
        let first = spot(&mut world, a, target, &|_| true).unwrap();
        // North: place 0 (0 to 9 degrees), its middle at 4.5 degrees.
        assert!(first[0] > 0.0 && first[1] > 1.8, "{first:?}");
        let second = spot(&mut world, b, target, &|_| true).unwrap();
        // Place 0 held with its run of 3 (39, 0, 1) and a margin of two each side: the next free
        // place is 4 away on the -1 side first (35: counter-clockwise).
        assert!(second[0] < 0.0, "{second:?}");
    }

    /// A claim lets go of the old place; a released place is reused; a find alone claims nothing.
    #[test]
    fn places_are_released_and_reused() {
        let mut world = World::default();
        let target = creature(&mut world, [0.0, 0.0, 0.0]);
        let a = creature(&mut world, [5.0, 0.0, 0.0]);
        let b = creature(&mut world, [5.0, 0.0, 0.0]);
        let first = spot(&mut world, a, target, &|_| true).unwrap();
        let again = spot(&mut world, a, target, &|_| true).unwrap();
        assert_eq!(first, again);
        let second = spot(&mut world, b, target, &|_| true).unwrap();
        assert_ne!(first, second);
        assert_eq!(world.melee.holders(target).len(), 2);
        world.melee.release(a, Some(target));
        assert_eq!(world.melee.holders(target).len(), 1);
        let found = melee_ring_spot(&mut Functions::new(&mut world), a, target, false, &|_| true).unwrap();
        assert_eq!(found, first);
        assert_eq!(world.melee.holders(target).len(), 1);
        let c = creature(&mut world, [5.0, 0.0, 0.0]);
        assert_eq!(spot(&mut world, c, target, &|_| true).unwrap(), first);
        world.melee.release(b, None);
        world.melee.release(c, None);
        assert!(world.melee.holders(target).is_empty());
    }

    /// No room: a ring where no point fits, or every run is held, gives none.
    #[test]
    fn no_room_gives_none() {
        let mut world = World::default();
        let target = creature(&mut world, [0.0, 0.0, 0.0]);
        let a = creature(&mut world, [5.0, 0.0, 0.0]);
        assert_eq!(spot(&mut world, a, target, &|_| false), None);
        let mut held = 0;
        loop {
            let c = creature(&mut world, [5.0, 0.0, 0.0]);
            if spot(&mut world, c, target, &|_| true).is_none() {
                break;
            }
            held += 1;
            assert!(held < 100);
        }
        // 40 places, 3 for a run and 4 of margin shared: 5 to 8 attackers.
        assert!((5..=8).contains(&held), "{held}");
    }

    /// Reach: centres within both spaces and 1.2, and within 1.25 of the place.
    #[test]
    fn reach_needs_the_place() {
        let mut world = World::default();
        let target = creature(&mut world, [0.0, 0.0, 0.0]);
        let a = creature(&mut world, [1.5, 0.0, 0.0]);
        let b = creature(&mut world, [2.0, 0.0, 0.0]);
        let f = Functions::new(&mut world);
        assert!(in_melee_reach(&f, a, target, [1.55, 0.0]));
        assert!(!in_melee_reach(&f, a, target, [-1.55, 0.0]));
        assert!(!in_melee_reach(&f, b, target, [2.0, 0.0]));
    }

    /// The sweep lets go of a holder that no longer attacks the ring's owner, or is dead.
    #[test]
    fn the_sweep_releases_the_idle() {
        let mut world = World::default();
        let target = creature(&mut world, [0.0, 0.0, 0.0]);
        let a = creature(&mut world, [5.0, 0.0, 0.0]);
        let b = creature(&mut world, [5.0, 0.0, 0.0]);
        for x in [a, b] {
            spot(&mut world, x, target, &|_| true).unwrap();
            let c = CommandData {
                kind: ATTACK,
                objects: vec![target],
                ..Default::default()
            };
            world.get_mut(x).unwrap().current = Some(c);
        }
        sweep(&mut world);
        assert_eq!(world.melee.holders(target).len(), 2);
        assert_eq!(creatures_in_ring(&world, target, 0.0, 0.0, false, 0).len(), 2);
        world.get_mut(a).unwrap().dead = true;
        world.get_mut(b).unwrap().current = None;
        sweep(&mut world);
        assert!(world.melee.holders(target).is_empty());
    }
}
